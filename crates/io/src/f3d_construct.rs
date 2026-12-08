//! A Fusion design's construction planes and axes rebuilt as PureCAD's
//! ([`solidcraft_f3d::construct`]): each made the way Fusion made it where that puts it where the
//! file does, else kept where the file puts it. Then the sketches drawn on a construction plane
//! sit on it, and a mirror across one or a pattern about a construction axis uses it, where that
//! still builds the same model.

use std::collections::HashMap;

use solidcraft_doc::construct::{AxisDef, ConstructGeom, GeoRef};
use solidcraft_doc::{Document, Expr, FeatureId, FeatureKind, PatternKind, PlaneRef};
use solidcraft_f3d::construct::{self as fc, AxisBase, Construct, ConstructKind, PlaneBase, PlaneDef};
use solidcraft_f3d::extrude::{Feature, Layout, MirrorPlane};
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Vec3};

use crate::f3d_sketches::Unit;

fn v(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

fn a(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

/// The construction plane or axis made here for the Fusion one at timeline place `index`.
fn made(doc: &Document, place: &HashMap<u64, i64>, index: i64) -> Option<u64> {
    place
        .iter()
        .filter(|(_, i)| **i == index)
        .map(|(id, _)| *id)
        .find(|id| doc.feature(*id).is_some_and(|f| matches!(f.kind, FeatureKind::ConstructionPlane { .. } | FeatureKind::ConstructionAxis { .. })))
}

/// Where the file puts a construction feature, as a PureCAD feature.
fn fixed(c: &Construct) -> Option<FeatureKind> {
    match &c.kind {
        ConstructKind::Plane { origin, normal, axes, .. } => {
            let plane = match axes {
                Some((x, y)) => Plane::new(v(*origin), v(*x), v(*y)),
                None => Plane::from_normal(v(*origin), v(*normal)),
            }?;
            Some(FeatureKind::ConstructionPlane { plane: PlaneRef::Custom { plane } })
        }
        ConstructKind::Axis { origin, direction, .. } => {
            let far = [origin[0] + direction[0] * 10.0, origin[1] + direction[1] * 10.0, origin[2] + direction[2] * 10.0];
            let def = AxisDef::TwoPoints { a: GeoRef::Point { p: v(*origin) }, b: GeoRef::Point { p: v(far) } };
            Some(FeatureKind::ConstructionAxis { def })
        }
    }
}

fn plane_base(doc: &Document, place: &HashMap<u64, i64>, b: &PlaneBase) -> Option<PlaneRef> {
    Some(match b {
        PlaneBase::Origin(name) => PlaneRef::Origin { name: name.clone() },
        PlaneBase::Construction(i) => PlaneRef::Construction { feature: FeatureId(made(doc, place, *i)?), placement: None },
        PlaneBase::Face { at, plane: Some((o, n)) } => {
            PlaneRef::Face { plane: Plane::from_normal(v(*o), v(*n))?, at: v(*at), name: None, anchor: None }
        }
        PlaneBase::Face { plane: None, .. } => return None,
    })
}

fn geo_plane(doc: &Document, place: &HashMap<u64, i64>, b: &PlaneBase) -> Option<GeoRef> {
    Some(match b {
        PlaneBase::Face { at, .. } => GeoRef::Face { at: v(*at), name: None },
        other => GeoRef::Plane { plane: plane_base(doc, place, other)? },
    })
}

/// The ways to make a construction feature as Fusion did, most likely first, and last where the
/// file puts it: the caller keeps the first that comes out where the file has it. A sign the file
/// does not settle (an offset from a face, an angle with no plane named) is tried both ways.
fn candidates(doc: &mut Document, c: &Construct, all: &[Construct], place: &HashMap<u64, i64>, unit: &Unit) -> Vec<FeatureKind> {
    let mut out = Vec::new();
    match &c.kind {
        ConstructKind::Plane { def, .. } => match def {
            PlaneDef::Offset { base, distance, expression } => {
                if let Some(base) = plane_base(doc, place, base) {
                    let typed = unit.fusion(expression.as_deref()).filter(|e| {
                        crate::f3d_sketches::model_param_valued(doc, e, "mm", *distance).inspect(|n| drop(doc.remove_param(n))).is_some()
                    });
                    let first = typed.map_or_else(|| Expr::from(unit.length(*distance).as_str()), |e| Expr::from(e.as_str()));
                    out.push(FeatureKind::ConstructionPlane { plane: PlaneRef::Offset { base: Box::new(base.clone()), distance: first } });
                    out.push(FeatureKind::ConstructionPlane {
                        plane: PlaneRef::Offset { base: Box::new(base), distance: Expr::from(unit.length(-distance).as_str()) },
                    });
                }
            }
            PlaneDef::AtAngle { base, axis, angle, expression } => {
                let (origin, dir, line) = match axis {
                    AxisBase::Origin(o) => {
                        let d = match o.as_str() {
                            "X" => [1.0, 0.0, 0.0],
                            "Y" => [0.0, 1.0, 0.0],
                            _ => [0.0, 0.0, 1.0],
                        };
                        ([0.0; 3], d, None)
                    }
                    AxisBase::Construction(i) => {
                        let found = all.iter().find(|k| k.index == Some(*i)).and_then(|k| match &k.kind {
                            ConstructKind::Axis { origin, direction, .. } => Some((*origin, *direction, k.name.clone())),
                            _ => None,
                        });
                        match found {
                            Some((o, d, name)) if made(doc, place, *i).is_some() => {
                                (o, d, Some(Box::new(GeoRef::Axis { name: name.as_str().into() })))
                            }
                            _ => return fixed(c).into_iter().collect(),
                        }
                    }
                };
                let bases: Vec<PlaneRef> = match base {
                    Some(b) => plane_base(doc, place, b).into_iter().collect(),
                    None => ["XY", "XZ", "YZ"].iter().map(|n| PlaneRef::Origin { name: (*n).to_string() }).collect(),
                };
                let typed = unit
                    .fusion(expression.as_deref())
                    .filter(|e| crate::f3d_sketches::model_param_valued(doc, e, "deg", *angle).inspect(|n| drop(doc.remove_param(n))).is_some());
                for b in bases {
                    for sign in [1.0, -1.0] {
                        let angle = match (&typed, sign > 0.0) {
                            (Some(e), true) => Expr::from(e.as_str()),
                            _ => Expr::from(format!("{} deg", (sign * angle.to_degrees() * 1e9).round() / 1e9).as_str()),
                        };
                        out.push(FeatureKind::ConstructionPlane {
                            plane: PlaneRef::AtAngle {
                                base: Box::new(b.clone()),
                                axis_origin: solidcraft_doc::point_expr(v(origin)),
                                axis_dir: v(dir),
                                angle,
                                line: line.clone(),
                                direction_only: false,
                                pivot: None,
                                through_axis: true,
                            },
                        });
                    }
                }
            }
            PlaneDef::Midplane { a, b } => {
                if let (Some(a), Some(b)) = (geo_plane(doc, place, a), geo_plane(doc, place, b)) {
                    out.push(FeatureKind::ConstructionPlane { plane: PlaneRef::Midplane { a: Box::new(a), b: Box::new(b), old_frame: false } });
                }
            }
            PlaneDef::Fixed => {}
        },
        ConstructKind::Axis { def, .. } => match def {
            fc::AxisDef::ThroughFace { at } => {
                out.push(FeatureKind::ConstructionAxis { def: AxisDef::ThroughFace { face: GeoRef::Face { at: v(*at), name: None } } })
            }
            fc::AxisDef::TwoPlanes { a, b } => {
                if let (Some(a), Some(b)) = (geo_plane(doc, place, a), geo_plane(doc, place, b)) {
                    out.push(FeatureKind::ConstructionAxis { def: AxisDef::TwoPlanes { a, b } });
                }
            }
            fc::AxisDef::NormalToFace { face, point } => out.push(FeatureKind::ConstructionAxis {
                def: AxisDef::NormalToFace { face: GeoRef::Face { at: v(*face), name: None }, point: GeoRef::Vertex { at: v(*point), edges: None } },
            }),
            fc::AxisDef::TwoPoints { a, b } => out.push(FeatureKind::ConstructionAxis {
                def: AxisDef::TwoPoints { a: GeoRef::Vertex { at: v(*a), edges: None }, b: GeoRef::Vertex { at: v(*b), edges: None } },
            }),
            fc::AxisDef::Edge { at } => {
                out.push(FeatureKind::ConstructionAxis { def: AxisDef::Edge { edge: GeoRef::Edge { at: v(*at), name: None } } })
            }
            fc::AxisDef::Fixed => {}
        },
    }
    out.extend(fixed(c));
    out
}

/// Adds a construction feature where the file puts it, so it never stops the rebuild; [`settle`]
/// then makes it the way Fusion did where that comes out the same.
pub(crate) fn add(doc: &mut Document, c: &Construct) -> Result<u64, String> {
    let kind = fixed(c).ok_or_else(|| format!("{}: where it is was not found", c.name))?;
    doc.add_feature(kind, Some(&c.name)).map_err(|e| format!("{}: {e}", c.name))
}

/// Whether the construction feature `id` came out where the file puts `c`.
fn in_place(state: &solidcraft_doc::ModelState, id: u64, c: &Construct) -> bool {
    let Some(got) = state.construct.iter().find(|k| k.feature == id) else { return false };
    match (&got.geom, &c.kind) {
        (ConstructGeom::Plane(p), ConstructKind::Plane { origin, normal, .. }) => fc::same_plane((a(p.origin), a(p.normal())), (*origin, *normal)),
        (ConstructGeom::Axis { origin: o, dir }, ConstructKind::Axis { origin, direction, .. }) => {
            fc::same_line((a(*o), a(*dir)), (*origin, *direction))
        }
        _ => false,
    }
}

fn evaluated(doc: &Document) -> (solidcraft_doc::Model, bool) {
    let mut model = solidcraft_doc::Model::new();
    model.evaluate(doc);
    let ok = model.results.iter().all(|r| r.error.is_none());
    (model, ok)
}

/// The construction features settled where the file puts them, then the sketches on them, the
/// mirrors across them and the patterns about them linked to them. `matches` says whether a
/// design still builds the file's model; a link that changes it is left out (the sketch, mirror
/// or pattern stays where it was), and the second value says so.
pub(crate) fn settle(
    doc: Document,
    features: &[Feature],
    ids: &HashMap<i64, u64>,
    unit: &Unit,
    matches: &dyn Fn(&Document) -> bool,
) -> (Document, Option<String>) {
    let constructs: Vec<&Construct> = features
        .iter()
        .filter_map(|f| match f {
            Feature::Construct(c) => Some(c),
            _ => None,
        })
        .collect();
    if constructs.is_empty() {
        return (doc, None);
    }
    let all: Vec<Construct> = constructs.iter().map(|c| (*c).clone()).collect();
    let id_of = |doc: &Document, c: &Construct| {
        doc.features
            .iter()
            .find(|f| f.name == c.name && matches!(f.kind, FeatureKind::ConstructionPlane { .. } | FeatureKind::ConstructionAxis { .. }))
            .map(|f| f.id)
    };
    let mut doc = doc;
    // Each, in timeline order, made the first way that comes out where the file has it (the last
    // way, where the file puts it, always does).
    for c in &constructs {
        let Some(id) = id_of(&doc, c) else { continue };
        let place: HashMap<u64, i64> =
            doc.features.iter().filter_map(|f| all.iter().find(|k| k.name == f.name).and_then(|k| k.index).map(|i| (f.id, i))).collect();
        let mut trial = doc.clone();
        let kinds = candidates(&mut trial, c, &all, &place, unit);
        let keep = trial.clone();
        // A face it is made from is named, as PureCAD names a picked face, so it is found again
        // when the body changes (a bigger disc moves its side face off the point picked).
        let (before, _) = evaluated(&keep);
        let st = before.state();
        for mut kind in kinds {
            match &mut kind {
                FeatureKind::ConstructionPlane { plane } => plane.name_picks(&st),
                FeatureKind::ConstructionAxis { def } => def.refs_mut().into_iter().for_each(|r| r.name_picks(&st)),
                _ => {}
            }
            let mut attempt = keep.clone();
            if let Some(f) = attempt.feature_mut(id) {
                f.kind = kind;
            }
            let (model, _) = evaluated(&attempt);
            let clean = model.results.iter().all(|r| r.id != id || r.error.is_none());
            if clean && in_place(&model.state(), id, c) {
                doc = attempt;
                break;
            }
        }
    }
    // The links.
    let (model, _) = evaluated(&doc);
    let state = model.state();
    let mut linked = doc.clone();
    for c in &constructs {
        let Some(id) = id_of(&doc, c) else { continue };
        if !in_place(&state, id, c) {
            continue;
        }
        let plane = state.construct.iter().find(|k| k.feature == id).and_then(|k| match &k.geom {
            ConstructGeom::Plane(p) => Some(*p),
            _ => None,
        });
        for s in &c.sketches {
            let Some(&sketch) = ids.get(s) else { continue };
            let Some(PlaneRef::Custom { plane: drawn }) = linked.feature(sketch).and_then(|f| match &f.kind {
                FeatureKind::Sketch { plane, .. } => Some(plane.clone()),
                _ => None,
            }) else {
                continue;
            };
            let Some(p) = plane else { continue };
            let frame = |q: &Plane| [a(q.origin), a(q.x), a(q.y)];
            let fits = fc::same_frame(frame(&p), frame(&drawn));
            // A plane kept where the file puts it takes the sketch's own frame, so the sketch
            // stays where it is drawn.
            let fixed_here = matches!(linked.feature(id).map(|f| &f.kind), Some(FeatureKind::ConstructionPlane { plane: PlaneRef::Custom { .. } }));
            if !fits && !(fixed_here && fc::same_plane((a(p.origin), a(p.normal())), (a(drawn.origin), a(drawn.normal())))) {
                continue;
            }
            if !fits && let Some(f) = linked.feature_mut(id) {
                f.kind = FeatureKind::ConstructionPlane { plane: PlaneRef::Custom { plane: drawn } };
            }
            if let Some(FeatureKind::Sketch { plane, .. }) = linked.feature_mut(sketch).map(|f| &mut f.kind) {
                *plane = PlaneRef::Construction { feature: FeatureId(id), placement: None };
            }
        }
    }
    for f in features {
        let Feature::Pattern(p) = f else { continue };
        let on = match &p.layout {
            Layout::Mirror { on: MirrorPlane::Construction(Some(i)), .. } | Layout::Circular { on: Some(i), .. } => *i,
            _ => continue,
        };
        let Some(c) = constructs.iter().find(|c| c.index == Some(on)) else { continue };
        let Some(id) = id_of(&doc, c).filter(|id| in_place(&state, *id, c)) else { continue };
        let Some(feature) = linked.features.iter_mut().find(|x| x.name == p.name) else { continue };
        match &mut feature.kind {
            FeatureKind::Mirror { plane, .. } => *plane = PlaneRef::Construction { feature: FeatureId(id), placement: None },
            FeatureKind::Pattern { pattern: PatternKind::Circular { axis_feature, .. }, .. } => *axis_feature = Some(c.name.as_str().into()),
            _ => {}
        }
    }
    if linked == doc {
        return (doc, None);
    }
    let (_, ok) = evaluated(&linked);
    if ok && matches(&linked) {
        return (linked, None);
    }
    (doc, Some("construction planes and axes came in, but what uses them stayed fixed: linked to them, it did not rebuild the same".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidcraft_f3d::construct::AxisDef as FusionAxis;

    fn plane(name: &str, index: i64, def: PlaneDef, origin: [f64; 3], normal: [f64; 3]) -> Construct {
        Construct {
            name: name.into(),
            index: Some(index),
            kind: ConstructKind::Plane { def, origin, normal, axes: None },
            sketches: Vec::new(),
            wants_history: false,
        }
    }

    /// Construction planes built here as Fusion describes them, each settled the way Fusion made
    /// it: an offset from XY, and a plane at 30° about X that names no plane to start from (the
    /// one through X it turns from is found by where the file puts it).
    #[test]
    fn construction_planes_settle_the_way_fusion_made_them() {
        let (s, c) = (0.5, 3f64.sqrt() / 2.0);
        let constructs = [
            plane(
                "Plane1",
                0,
                PlaneDef::Offset { base: PlaneBase::Origin("XY".into()), distance: 50.8, expression: None },
                [0.0, 0.0, 50.8],
                [0.0, 0.0, 1.0],
            ),
            plane(
                "Plane2",
                1,
                PlaneDef::AtAngle { base: None, axis: AxisBase::Origin("X".into()), angle: std::f64::consts::FRAC_PI_6, expression: None },
                [0.0; 3],
                [0.0, -s, c],
            ),
        ];
        let features: Vec<Feature> = constructs.iter().cloned().map(Feature::Construct).collect();
        let mut doc = Document::new("built here");
        for k in &constructs {
            add(&mut doc, k).unwrap_or_else(|e| panic!("{e}"));
        }
        let unit = Unit::of(Some("mm"));
        let (doc, warning) = settle(doc, &features, &HashMap::new(), &unit, &|_| true);
        assert_eq!(warning, None);
        let kinds: Vec<&FeatureKind> = doc.features.iter().map(|f| &f.kind).collect();
        assert!(matches!(kinds[0], FeatureKind::ConstructionPlane { plane: PlaneRef::Offset { .. } }), "{:?}", kinds[0]);
        assert!(matches!(kinds[1], FeatureKind::ConstructionPlane { plane: PlaneRef::AtAngle { .. } }), "{:?}", kinds[1]);
        let (model, ok) = evaluated(&doc);
        assert!(ok);
        let state = model.state();
        for (f, k) in doc.features.iter().zip(&constructs) {
            assert!(in_place(&state, f.id, k), "{} is not where the file puts it", k.name);
        }
    }

    /// A plane whose making names something not here (a construction plane that is missing)
    /// stays where the file puts it.
    #[test]
    fn a_plane_that_cannot_be_made_as_fusion_did_stays_where_the_file_puts_it() {
        let k = plane(
            "Plane1",
            0,
            PlaneDef::Offset { base: PlaneBase::Construction(7), distance: 10.0, expression: None },
            [0.0, 0.0, 10.0],
            [0.0, 0.0, 1.0],
        );
        let mut doc = Document::new("built here");
        add(&mut doc, &k).unwrap_or_else(|e| panic!("{e}"));
        let (doc, _) = settle(doc, &[Feature::Construct(k.clone())], &HashMap::new(), &Unit::of(Some("mm")), &|_| true);
        assert!(matches!(doc.features[0].kind, FeatureKind::ConstructionPlane { plane: PlaneRef::Custom { .. } }));
        let (model, _) = evaluated(&doc);
        assert!(in_place(&model.state(), doc.features[0].id, &k));
        // An axis kept the same way lies on the file's line.
        let axis = Construct {
            name: "Axis1".into(),
            index: Some(1),
            kind: ConstructKind::Axis { def: FusionAxis::Fixed, origin: [1.0, 2.0, 0.0], direction: [0.0, 0.0, 1.0] },
            sketches: Vec::new(),
            wants_history: false,
        };
        let mut doc = Document::new("built here");
        let id = add(&mut doc, &axis).unwrap_or_else(|e| panic!("{e}"));
        let (model, ok) = evaluated(&doc);
        assert!(ok && in_place(&model.state(), id, &axis));
    }
}
