//! A Fusion design's construction planes and axes, as the design's timeline holds them: what
//! each is made from (an origin plane or axis, another construction plane or axis, a face of a
//! body) and where the file says it is. In millimetres and radians.
//!
//! What PureCAD cannot make the same way is kept where the file puts it ([`PlaneDef::Fixed`],
//! [`AxisDef::Fixed`]): a construction feature never stops the rebuild. The caller checks what it
//! builds against where the file puts it, and uses the fixed copy where the two differ.

use mitcad_f3d::design::ir::{ConstructionAxisDetail, ConstructionPlaneDetail, Definition, Detail, Dump, Reference};

/// Millimetres in one of the file's units (cm).
const MM: f64 = 10.0;

/// A construction plane or axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Construct {
    pub name: String,
    /// Its place in the timeline, by which sketches, mirrors, patterns and other construction
    /// features name it.
    pub index: Option<i64>,
    pub kind: ConstructKind,
    /// The timeline places of the sketches drawn on it (a plane's).
    pub sketches: Vec<i64>,
    /// It is made from a face the first look (without the body's history) did not place.
    pub wants_history: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConstructKind {
    /// A plane: how it is made, and where the file puts it: its origin, unit normal and, where
    /// the file gives them, its unit x and y directions (mm).
    Plane { def: PlaneDef, origin: [f64; 3], normal: [f64; 3], axes: Option<([f64; 3], [f64; 3])> },
    /// An axis: how it is made, and the line the file puts it on: a point (mm) and a unit
    /// direction.
    Axis { def: AxisDef, origin: [f64; 3], direction: [f64; 3] },
}

/// A plane a construction plane is made from.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaneBase {
    /// `XY`, `XZ` or `YZ`.
    Origin(String),
    /// Another construction plane, by its timeline place.
    Construction(i64),
    /// A planar face of a body: a point on it, and the plane it lies in (origin and unit normal,
    /// mm) where the file gives it.
    Face { at: [f64; 3], plane: Option<([f64; 3], [f64; 3])> },
}

/// A line a construction plane turns about.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisBase {
    /// `X`, `Y` or `Z`.
    Origin(String),
    /// A construction axis, by its timeline place.
    Construction(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaneDef {
    /// Off a plane along its normal (mm, signed), with the distance as typed in Fusion.
    Offset { base: PlaneBase, distance: f64, expression: Option<String> },
    /// Turned about a line by an angle (radians, signed) from a plane through it (`None`: the
    /// file names no plane), with the angle as typed in Fusion.
    AtAngle { base: Option<PlaneBase>, axis: AxisBase, angle: f64, expression: Option<String> },
    /// Halfway between two planes.
    Midplane { a: PlaneBase, b: PlaneBase },
    /// Kept where the file puts it.
    Fixed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AxisDef {
    /// The axis of a cylinder, cone or torus face, through a point on it (mm).
    ThroughFace { at: [f64; 3] },
    /// Where two planes meet.
    TwoPlanes { a: PlaneBase, b: PlaneBase },
    /// Square to a face (a point on it, mm) through a point (mm).
    NormalToFace { face: [f64; 3], point: [f64; 3] },
    /// Through two points (mm): a body's corners, where the file names them.
    TwoPoints { a: [f64; 3], b: [f64; 3] },
    /// Along a body's straight edge, through a point on it (mm).
    Edge { at: [f64; 3] },
    /// Kept where the file puts it.
    Fixed,
}

/// The construction feature of a timeline item, or `None` for one that is not a construction
/// plane or axis or whose place the file does not give.
pub fn construct(detail: &Detail, name: &str, index: Option<i64>) -> Option<Construct> {
    let mut wants_history = false;
    let kind = match detail {
        Detail::ConstructionPlane(p) => plane(p, &mut wants_history)?,
        Detail::ConstructionAxis(a) => axis(a, &mut wants_history)?,
        _ => return None,
    };
    Some(Construct { name: name.to_string(), index, kind, sketches: Vec::new(), wants_history })
}

/// Each construction plane's sketches: the sketches whose plane is that construction plane.
pub fn attach_sketches(dump: &Dump, constructs: &mut [&mut Construct]) {
    let items = dump.timeline.as_ref().and_then(|t| t.items.as_deref()).unwrap_or(&[]);
    for item in items.iter().filter(|i| i.is_rolled_back != Some(true) && i.is_suppressed != Some(true)) {
        let (Some(Detail::Sketch(s)), Some(sketch)) = (&item.detail, item.index) else { continue };
        let Some(Reference::ConstructionPlane(c)) = s.reference_plane.as_ref() else { continue };
        let Some(on) = c.timeline_index.flatten() else { continue };
        for k in constructs.iter_mut() {
            if k.index == Some(on) && matches!(k.kind, ConstructKind::Plane { .. }) {
                k.sketches.push(sketch);
            }
        }
    }
}

fn plane(p: &ConstructionPlaneDetail, wants_history: &mut bool) -> Option<ConstructKind> {
    let g = p.geometry.as_ref()?;
    let origin = g.origin?.map(|v| v * MM);
    let normal = unit(g.normal?)?;
    let axes = match (g.u_direction.and_then(unit), g.v_direction.and_then(unit)) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let def = p.definition.as_ref().map_or(PlaneDef::Fixed, |d| plane_def(d, wants_history));
    Some(ConstructKind::Plane { def, origin, normal, axes })
}

fn plane_def(d: &Definition, wants_history: &mut bool) -> PlaneDef {
    let other = |k: &str| d.other.get(k).and_then(|v| v.as_object()).map(|m| Reference::from_map(m.clone()));
    let mut base = |r: Option<Reference>| plane_base(r.as_ref(), wants_history);
    match d.definition_type.as_deref() {
        Some("ConstructionPlaneOffsetDefinition") => {
            let (Some(b), Some(offset)) = (base(d.planar_entity.clone()), value(d.offset.as_ref())) else { return PlaneDef::Fixed };
            PlaneDef::Offset { base: b, distance: offset * MM, expression: typed(d.offset.as_ref()) }
        }
        Some("ConstructionPlaneAtAngleDefinition") => {
            let Some(axis) = other("linearEntity").as_ref().and_then(axis_base) else { return PlaneDef::Fixed };
            let Some(angle) = value(d.angle.as_ref()) else { return PlaneDef::Fixed };
            let b = match d.planar_entity.clone() {
                Some(r) => match base(Some(r)) {
                    Some(b) => Some(b),
                    None => return PlaneDef::Fixed,
                },
                None => None,
            };
            PlaneDef::AtAngle { base: b, axis, angle, expression: typed(d.angle.as_ref()) }
        }
        Some("ConstructionPlaneMidplaneDefinition") => match (base(other("planarEntityOne")), base(other("planarEntityTwo"))) {
            (Some(a), Some(b)) => PlaneDef::Midplane { a, b },
            _ => PlaneDef::Fixed,
        },
        _ => PlaneDef::Fixed,
    }
}

fn axis(a: &ConstructionAxisDetail, wants_history: &mut bool) -> Option<ConstructKind> {
    let g = a.geometry.as_ref()?;
    let (origin, direction) = match (g.origin, g.direction, g.start_point, g.end_point) {
        (Some(o), Some(d), _, _) => (o, d),
        (_, _, Some(s), Some(e)) => (s, [e[0] - s[0], e[1] - s[1], e[2] - s[2]]),
        _ => return None,
    };
    let origin = origin.map(|v| v * MM);
    let direction = unit(direction)?;
    let def = a.definition.as_ref().map_or(AxisDef::Fixed, |d| {
        let other = |k: &str| d.other.get(k).and_then(|v| v.as_object()).map(|m| Reference::from_map(m.clone()));
        match d.definition_type.as_deref() {
            Some("ConstructionAxisCircularFaceDefinition") => match other("circularFace") {
                Some(Reference::Face(f)) => match f.point_on_face.or(f.point) {
                    Some(p) => AxisDef::ThroughFace { at: p.map(|v| v * MM) },
                    None => {
                        *wants_history = true;
                        AxisDef::Fixed
                    }
                },
                _ => AxisDef::Fixed,
            },
            Some("ConstructionAxisEdgeDefinition") => match other("edgeEntity") {
                Some(Reference::Edge(e)) => match e.mid_point.or(e.point) {
                    Some(p) => AxisDef::Edge { at: p.map(|v| v * MM) },
                    None => {
                        *wants_history = true;
                        AxisDef::Fixed
                    }
                },
                _ => AxisDef::Fixed,
            },
            Some("ConstructionAxisTwoPointDefinition") => {
                match (other("pointEntityOne").and_then(|r| point_of(&r)), other("pointEntityTwo").and_then(|r| point_of(&r))) {
                    (Some(a), Some(b)) => AxisDef::TwoPoints { a, b },
                    _ => AxisDef::Fixed,
                }
            }
            Some(kind @ ("ConstructionAxisNormalToFaceAtPointDefinition" | "ConstructionAxisPerpendicularAtPointDefinition")) => {
                let face = match other("face") {
                    Some(Reference::Face(f)) => f.point_on_face.or(f.point).map(|p| p.map(|v| v * MM)),
                    _ => None,
                };
                let point = if kind == "ConstructionAxisPerpendicularAtPointDefinition" {
                    d.other.get("point").and_then(|v| serde_json::from_value::<[f64; 3]>(v.clone()).ok()).map(|p| p.map(|v| v * MM))
                } else {
                    other("pointEntity").and_then(|r| point_of(&r))
                };
                match (face, point) {
                    (Some(face), Some(point)) => AxisDef::NormalToFace { face, point },
                    (None, _) => {
                        *wants_history = true;
                        AxisDef::Fixed
                    }
                    _ => AxisDef::Fixed,
                }
            }
            Some("ConstructionAxisTwoPlaneDefinition") => {
                match (plane_base(other("planarEntityOne").as_ref(), wants_history), plane_base(other("planarEntityTwo").as_ref(), wants_history)) {
                    (Some(a), Some(b)) => AxisDef::TwoPlanes { a, b },
                    _ => AxisDef::Fixed,
                }
            }
            _ => AxisDef::Fixed,
        }
    });
    Some(ConstructKind::Axis { def, origin, direction })
}

/// An origin plane, a construction plane or a planar face.
fn plane_base(r: Option<&Reference>, wants_history: &mut bool) -> Option<PlaneBase> {
    match r? {
        Reference::ConstructionPlane(c) => match c.origin.clone().flatten().as_deref() {
            Some(o @ ("XY" | "XZ" | "YZ")) => Some(PlaneBase::Origin(o.to_string())),
            Some(_) => None,
            None => c.timeline_index.flatten().map(PlaneBase::Construction),
        },
        Reference::Face(f) => {
            let plane = f.geometry.as_ref().and_then(|g| Some((g.origin?.map(|v| v * MM), unit(g.normal?)?)));
            match f.point_on_face.or(f.point) {
                Some(p) => Some(PlaneBase::Face { at: p.map(|v| v * MM), plane }),
                None => {
                    *wants_history = true;
                    None
                }
            }
        }
        _ => None,
    }
}

/// Where a point the file names is (mm): a body's corner, or a point on a face or edge.
fn point_of(r: &Reference) -> Option<[f64; 3]> {
    let p = match r {
        Reference::Vertex(f) | Reference::Edge(f) | Reference::Face(f) => f.point.or(f.point_on_face).or(f.mid_point)?,
        _ => return None,
    };
    Some(p.map(|v| v * MM))
}

/// An origin axis or a construction axis.
fn axis_base(r: &Reference) -> Option<AxisBase> {
    match r {
        Reference::ConstructionAxis(c) => match c.origin.clone().flatten().as_deref() {
            Some(o @ ("X" | "Y" | "Z")) => Some(AxisBase::Origin(o.to_string())),
            Some(_) => None,
            None => c.timeline_index.flatten().map(AxisBase::Construction),
        },
        _ => None,
    }
}

/// Two planes are the same plane facing the same way: `a` and `b` are each an origin and a unit
/// normal (mm).
pub fn same_plane(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    dot(a.1, b.1) > 1.0 - 1e-9 && dot(sub(b.0, a.0), a.1).abs() < 1e-6
}

/// Two planes are the same plane, facing either way.
pub fn coplanar(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    dot(a.1, b.1).abs() > 1.0 - 1e-9 && dot(sub(b.0, a.0), a.1).abs() < 1e-6
}

/// Two frames are the same: the same origin and the same x and y directions.
pub fn same_frame(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> bool {
    let near = |p: [f64; 3], q: [f64; 3], tol: f64| sub(p, q).iter().all(|v| v.abs() < tol);
    near(a[0], b[0], 1e-6) && near(a[1], b[1], 1e-9) && near(a[2], b[2], 1e-9)
}

/// Two lines are the same line (each a point, mm, and a direction), running either way.
pub fn same_line(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    let (Some(da), Some(db)) = (unit(a.1), unit(b.1)) else { return false };
    let (a, b) = ((a.0, da), (b.0, db));
    let off = sub(b.0, a.0);
    let along = dot(off, a.1);
    let across = sub(off, a.1.map(|v| v * along));
    dot(a.1, b.1).abs() > 1.0 - 1e-9 && dot(across, across).sqrt() < 1e-6
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(v, v).sqrt();
    (l.is_finite() && l > 1e-12).then(|| v.map(|x| x / l))
}

/// A parameter's value, in the file's units (cm, rad).
fn value(r: Option<&Reference>) -> Option<f64> {
    match r? {
        Reference::Parameter(p) => p.value.filter(|v| v.is_finite()),
        _ => None,
    }
}

/// A parameter's expression as typed in Fusion.
fn typed(r: Option<&Reference>) -> Option<String> {
    match r? {
        Reference::Parameter(p) => p.expression.clone(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mitcad_f3d::design::ir::Dump;

    /// A timeline built here (Mitcad's own published layout, cm and radians), not one Fusion
    /// wrote: an offset plane with a sketch on it, an axis through a cylinder's face, a plane at
    /// an angle about X, and a midplane between a face and the XZ plane.
    fn timeline() -> Dump {
        let json = r#"{"timeline": {"items": [
            {"index": 0, "name": "Plane1", "objectType": "ConstructionPlane", "detail": {
                "definition": {"_type": "ConstructionPlaneOffsetDefinition",
                    "planarEntity": {"kind": "construction_plane", "origin": "XY"},
                    "offset": {"kind": "parameter", "value": 5.08, "expression": "2 in"}},
                "geometry": {"origin": [0, 0, 5.08], "normal": [0, 0, 1], "uDirection": [1, 0, 0], "vDirection": [0, 1, 0]}}},
            {"index": 1, "name": "Sketch1", "objectType": "Sketch", "detail": {
                "referencePlane": {"kind": "construction_plane", "timeline_index": 0}}},
            {"index": 2, "name": "Axis1", "objectType": "ConstructionAxis", "detail": {
                "definition": {"_type": "ConstructionAxisCircularFaceDefinition",
                    "circularFace": {"kind": "face", "point_on_face": [5, 0, 1]}},
                "geometry": {"origin": [0, 0, 0], "direction": [0, 0, 2]}}},
            {"index": 3, "name": "Plane2", "objectType": "ConstructionPlane", "detail": {
                "definition": {"_type": "ConstructionPlaneAtAngleDefinition",
                    "linearEntity": {"kind": "construction_axis", "origin": "X"},
                    "angle": {"kind": "parameter", "value": 0.5235987755982988, "expression": "30 deg"}},
                "geometry": {"origin": [0, 0, 0], "normal": [0, -0.5, 0.8660254037844386]}}},
            {"index": 4, "name": "Plane3", "objectType": "ConstructionPlane", "detail": {
                "definition": {"_type": "ConstructionPlaneMidplaneDefinition",
                    "planarEntityOne": {"kind": "face", "point_on_face": [0, 4, 1], "geometry": {"origin": [0, 4, 0], "normal": [0, 1, 0]}},
                    "planarEntityTwo": {"kind": "construction_plane", "origin": "XZ"}},
                "geometry": {"origin": [0, 2, 0], "normal": [0, 1, 0]}}}
        ]}}"#;
        Dump::from_json(json).unwrap_or_else(|e| panic!("{e}"))
    }

    fn constructs() -> Vec<Construct> {
        crate::extrude::features(&timeline())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter_map(|f| match f {
                crate::extrude::Feature::Construct(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn construction_features_are_read_as_fusion_made_them_in_millimetres() {
        let c = constructs();
        assert_eq!(c.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Plane1", "Axis1", "Plane2", "Plane3"]);
        let ConstructKind::Plane { def, origin, normal, axes } = &c[0].kind else { panic!("{:?}", c[0].kind) };
        assert_eq!(def, &PlaneDef::Offset { base: PlaneBase::Origin("XY".into()), distance: 50.8, expression: Some("2 in".into()) });
        assert_eq!((*origin, *normal, *axes), ([0.0, 0.0, 50.8], [0.0, 0.0, 1.0], Some(([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]))));
        // The sketch drawn on it is named by its place in the timeline.
        assert_eq!(c[0].sketches, [1]);
        let ConstructKind::Axis { def, origin, direction } = &c[1].kind else { panic!("{:?}", c[1].kind) };
        assert_eq!(def, &AxisDef::ThroughFace { at: [50.0, 0.0, 10.0] });
        assert_eq!((*origin, *direction), ([0.0; 3], [0.0, 0.0, 1.0]));
        let ConstructKind::Plane { def: PlaneDef::AtAngle { base, axis, angle, expression }, .. } = &c[2].kind else { panic!("{:?}", c[2].kind) };
        assert_eq!((base, axis, expression.as_deref()), (&None, &AxisBase::Origin("X".into()), Some("30 deg")));
        assert!((angle - std::f64::consts::FRAC_PI_6).abs() < 1e-12);
        let ConstructKind::Plane { def, .. } = &c[3].kind else { panic!("{:?}", c[3].kind) };
        assert_eq!(
            def,
            &PlaneDef::Midplane {
                a: PlaneBase::Face { at: [0.0, 40.0, 10.0], plane: Some(([0.0, 40.0, 0.0], [0.0, 1.0, 0.0])) },
                b: PlaneBase::Origin("XZ".into()),
            }
        );
        assert!(c.iter().all(|c| !c.wants_history));
    }

    #[test]
    fn the_other_axis_methods_are_read_too() {
        let json = r#"{"timeline": {"items": [
            {"index": 0, "name": "Axis1", "objectType": "ConstructionAxis", "detail": {
                "definition": {"_type": "ConstructionAxisEdgeDefinition", "edgeEntity": {"kind": "edge", "mid_point": [1, 0, 0.5]}},
                "geometry": {"origin": [1, 0, 0], "direction": [0, 0, 1]}}},
            {"index": 1, "name": "Axis2", "objectType": "ConstructionAxis", "detail": {
                "definition": {"_type": "ConstructionAxisTwoPointDefinition",
                    "pointEntityOne": {"kind": "vertex", "point": [0, 0, 0]}, "pointEntityTwo": {"kind": "vertex", "point": [1, 1, 0]}},
                "geometry": {"origin": [0, 0, 0], "direction": [1, 1, 0]}}},
            {"index": 2, "name": "Axis3", "objectType": "ConstructionAxis", "detail": {
                "definition": {"_type": "ConstructionAxisPerpendicularAtPointDefinition",
                    "face": {"kind": "face", "point_on_face": [0.2, 0.3, 1]}, "point": [0.5, 0.5, 1]},
                "geometry": {"origin": [0.5, 0.5, 1], "direction": [0, 0, 1]}}}
        ]}}"#;
        let dump = Dump::from_json(json).unwrap_or_else(|e| panic!("{e}"));
        let defs: Vec<AxisDef> = crate::extrude::features(&dump)
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter_map(|f| match f {
                crate::extrude::Feature::Construct(Construct { kind: ConstructKind::Axis { def, .. }, .. }) => Some(def),
                _ => None,
            })
            .collect();
        assert_eq!(
            defs,
            [
                AxisDef::Edge { at: [10.0, 0.0, 5.0] },
                AxisDef::TwoPoints { a: [0.0; 3], b: [10.0, 10.0, 0.0] },
                AxisDef::NormalToFace { face: [2.0, 3.0, 10.0], point: [5.0, 5.0, 10.0] },
            ]
        );
    }

    #[test]
    fn a_face_the_first_look_does_not_place_waits_for_the_history() {
        let json = r#"{"timeline": {"items": [
            {"index": 0, "name": "Axis1", "objectType": "ConstructionAxis", "detail": {
                "definition": {"_type": "ConstructionAxisCircularFaceDefinition", "circularFace": {"kind": "face"}},
                "geometry": {"origin": [0, 0, 0], "direction": [0, 0, 1]}}}
        ]}}"#;
        let dump = Dump::from_json(json).unwrap_or_else(|e| panic!("{e}"));
        let Some(crate::extrude::Feature::Construct(c)) = crate::extrude::features(&dump).unwrap_or_else(|e| panic!("{e}")).pop() else {
            panic!("no axis")
        };
        // Kept where the file puts it meanwhile, and marked to be read again with the history.
        assert!(c.wants_history);
        assert!(matches!(c.kind, ConstructKind::Axis { def: AxisDef::Fixed, .. }));
    }

    #[test]
    fn a_feature_with_no_place_in_the_file_is_left_out() {
        let json = r#"{"timeline": {"items": [
            {"index": 0, "name": "Plane1", "objectType": "ConstructionPlane", "detail": {"definition": {"_type": "ConstructionPlaneOffsetDefinition"}}}
        ]}}"#;
        let dump = Dump::from_json(json).unwrap_or_else(|e| panic!("{e}"));
        assert!(crate::extrude::features(&dump).unwrap_or_else(|e| panic!("{e}")).is_empty());
    }

    #[test]
    fn planes_and_lines_compare_by_where_they_are() {
        let z = [0.0, 0.0, 1.0];
        assert!(same_plane(([0.0, 0.0, 5.0], z), ([3.0, -2.0, 5.0], z)));
        assert!(!same_plane(([0.0, 0.0, 5.0], z), ([0.0, 0.0, 5.0], [0.0, 0.0, -1.0])));
        assert!(coplanar(([0.0, 0.0, 5.0], z), ([1.0, 1.0, 5.0], [0.0, 0.0, -1.0])));
        assert!(!coplanar(([0.0, 0.0, 5.0], z), ([0.0, 0.0, 5.1], z)));
        assert!(same_line(([0.0, 0.0, 0.0], z), ([0.0, 0.0, 9.0], [0.0, 0.0, -1.0])));
        assert!(!same_line(([0.0, 0.0, 0.0], z), ([1.0, 0.0, 9.0], z)));
        let f = [[0.0, 0.0, 5.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert!(same_frame(f, f));
        assert!(!same_frame(f, [[0.0, 0.0, 5.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]]));
    }
}
