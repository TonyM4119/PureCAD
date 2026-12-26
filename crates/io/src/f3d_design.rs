//! A Fusion design's history rebuilt as PureCAD features: its sketches ([`crate::f3d_sketches`])
//! the extrusions and revolves that use them and the fillets and chamfers on their bodies
//! ([`solidcraft_f3d::extrude`]), each an editable feature. The rebuild is kept only when it builds the file's own bodies (the volume, extent
//! and centroid of each, as a FreeCAD rebuild is checked); else the caller imports the bodies
//! as they are.
//!
//! The file names how many of a sketch's profiles an extrusion uses, not which: each choice is
//! built and the one that makes the file's bodies is kept, as is the direction where the file
//! does not give it and the sides of an uneven chamfer.

use std::collections::HashMap;

use solidcraft_doc::{
    AxisRef, Dir, Direction, Document, Expr, Extent, ExtrudeConvention, FeatureId, FeatureKind, Operation, PatternKind, PlaneRef, Position,
    ProfileSel, SketchId,
};
use solidcraft_f3d::extrude::{
    Copies, Edges, Extent as F3dExtent, Extrude, Feature, Hole, Layout, MirrorPlane, Move, Operation as F3dOperation, Pattern, Shell, Side, Size,
    ThinSide as F3dThinSide, TurnAngle, TurnAxis,
};
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Vec3};

use crate::NativeDesign;
use crate::f3d_sketches::Unit;

/// Choices built at most for one design (profile picks and directions together).
const MAX_CHOICES: usize = 64;
/// Bodies made at most: more and the rebuild is not tried.
const MAX_BODIES: usize = 50;

/// One way to build a feature: an extrusion's profiles and, where the file does not say, its
/// way; for a fillet or chamfer, an uneven chamfer's sides swapped from the file's.
#[derive(Clone)]
struct Choice {
    profiles: ProfileSel,
    against: bool,
    /// The other reading of a sign the file's encoding leaves uncertain: an extrusion's taper,
    /// its thin wall's side and its start offset.
    flip: bool,
}

/// The design rebuilt from its history, with the bodies named as in the file; the error says
/// why it was not.
pub fn f3d_design(bytes: &[u8], file: &str) -> Result<NativeDesign, String> {
    let name = std::path::Path::new(file).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| file.to_string());
    let features =
        solidcraft_kernel::guard("Fusion features", || solidcraft_f3d::read_features(bytes, &name).map_err(solidcraft_kernel::KernelError::Invalid))
            .map_err(|e| e.to_string())?;
    // A design of sketches only, with no body: its sketches, and no body made from whatever the
    // file still keeps (a sketch's filled profiles, a deleted body's blob).
    if features.iter().all(|f| matches!(f, Feature::Construct(_))) {
        // A body the timeline does not make is never dropped: the caller imports the file's
        // bodies as they are.
        if crate::step_import_feature_named(bytes, file, crate::StepNames::Solid).is_ok_and(|f| !f.import.bodies.is_empty()) {
            return Err("the design's timeline holds no feature that makes its bodies".into());
        }
        let (mut sketches, ids, _, _) = crate::f3d_sketches::sketches_projected(bytes, file)?;
        if sketches.doc.features.is_empty() {
            return Err("the design has no sketch or feature to rebuild".into());
        }
        let unit = Unit::of(solidcraft_f3d::design_units(bytes, &name).as_deref());
        let all: Vec<_> = features
            .iter()
            .filter_map(|f| match f {
                Feature::Construct(c) => Some(c.clone()),
                _ => None,
            })
            .collect();
        let mut place: HashMap<u64, i64> = ids.iter().map(|(index, id)| (*id, *index)).collect();
        for c in &all {
            if let (Ok(id), Some(index)) = (crate::f3d_construct::add(&mut sketches.doc, c), c.index) {
                place.insert(id, index);
            }
        }
        if sketches.doc.features.iter().all(|f| place.contains_key(&f.id)) {
            sketches.doc.features.sort_by_key(|f| place.get(&f.id).copied().unwrap_or(i64::MAX));
        }
        let (doc, warning) = crate::f3d_construct::settle(sketches.doc, &features, &ids, &unit, &|_| true);
        sketches.doc = doc;
        sketches.warnings.extend(warning);
        return Ok(sketches);
    }
    let new_bodies = features.iter().filter(|f| matches!(f, Feature::Extrude(e) if e.operation == F3dOperation::NewBody)).count();
    if new_bodies == 0 || new_bodies > MAX_BODIES {
        return Err(format!("{new_bodies} extrusions make a new body (1 to {MAX_BODIES} are rebuilt)"));
    }
    let mut unit = Unit::of(solidcraft_f3d::design_units(bytes, &name).as_deref());
    let (sketches, ids, projected, faces) = crate::f3d_sketches::sketches_projected(bytes, file)?;
    // Fusion's user parameters, brought in with the sketches: an extrusion's distance may use them.
    unit.params = sketches.doc.params.iter().filter(|p| !p.model).map(|p| p.name.clone()).collect();

    // The file's own bodies, to compare with.
    let file_solids = crate::step_import_feature_named(bytes, file, crate::StepNames::Solid).map_err(|e| e.to_string())?;
    let skip = match &file_solids.kind {
        FeatureKind::Import { skip, .. } => skip.clone(),
        _ => Vec::new(),
    };
    let (theirs, their_names): (Vec<_>, Vec<String>) = file_solids
        .import
        .bodies
        .iter()
        .zip(0u64..)
        .filter(|(_, i)| !skip.contains(i))
        .map(|(b, i)| (b.body.clone(), file_solids.body_names.get(i as usize).cloned().unwrap_or_else(|| format!("Body{}", i + 1))))
        .unzip();

    // Each extrusion's choices, from its sketch's profiles (the sketches stand on fixed planes:
    // the extrusions do not change them).
    let mut model = solidcraft_doc::Model::new();
    model.evaluate(&sketches.doc);
    let state = model.state();
    let mut choices: Vec<Vec<Choice>> = Vec::new();
    // Each revolve's axis, found once in the solved sketches.
    let mut axes: HashMap<String, AxisRef> = HashMap::new();
    for f in &features {
        if let Feature::Extrude(e) = f
            && let Some(t) = &e.turn
        {
            let sketch = *ids.get(&e.sketch).ok_or_else(|| format!("{}: its sketch was not imported", e.name))?;
            axes.insert(e.name.clone(), turn_axis(&state, &t.axis, sketch, &ids).ok_or_else(|| format!("{}: its axis line was not found", e.name))?);
        }
    }
    for f in &features {
        let e = match f {
            Feature::Extrude(e) => e,
            Feature::Edges(t) => {
                let uneven = t.groups.iter().any(|g| matches!(g.size, Size::TwoDistances(..) | Size::DistanceAngle(..)));
                let ways: &[bool] = if uneven { &[false, true] } else { &[false] };
                choices.push(ways.iter().map(|&against| Choice { profiles: ProfileSel::All, against, flip: false }).collect());
                continue;
            }
            // A hole is tried drilling the other way too: which way the file's face points is
            // read from the history.
            Feature::Hole(_) => {
                choices.push([false, true].iter().map(|&against| Choice { profiles: ProfileSel::All, against, flip: false }).collect());
                continue;
            }
            Feature::Pattern(_) | Feature::Move(_) | Feature::Shell(_) | Feature::Construct(_) => {
                choices.push(vec![Choice { profiles: ProfileSel::All, against: false, flip: false }]);
                continue;
            }
        };
        let sketch = *ids.get(&e.sketch).ok_or_else(|| format!("{}: its sketch was not imported", e.name))?;
        let ss = state.sketch(sketch).ok_or_else(|| format!("{}: its sketch did not solve", e.name))?;
        let n = ss.profiles.len();
        if n == 0 {
            return Err(format!("{}: its sketch has no closed profile", e.name));
        }
        let picks: Vec<ProfileSel> = if e.profiles == 0 || e.profiles >= n {
            vec![ProfileSel::All]
        } else {
            combinations(n, e.profiles, MAX_CHOICES + 1)
                .iter()
                .filter_map(|indices| solidcraft_doc::capture_profile_selection(ss, indices).ok())
                .collect()
        };
        // A one-sided extrusion is tried the way the file gives too: what the decoding reads as
        // its direction is not certain (a cut through all from a sketch on a face). A revolve
        // short of a whole turn is tried both ways round, a two-sided one with its sides swapped.
        let ways: &[bool] = match e.turn.as_ref().map(|t| t.angle) {
            Some(TurnAngle::One(a)) if a < std::f64::consts::TAU - 1e-9 => &[false, true],
            Some(TurnAngle::Two(..)) => &[false, true],
            Some(_) => &[false],
            None if matches!(e.extent, F3dExtent::One { .. }) => &[false, true],
            None => &[false],
        };
        let uncertain = e.taper.is_some() || e.start_offset.is_some() || e.thin.is_some_and(|t| t.side != F3dThinSide::Center);
        let flips: &[bool] = if uncertain { &[false, true] } else { &[false] };
        let list: Vec<Choice> = picks
            .iter()
            .flat_map(|p| ways.iter().flat_map(move |&against| flips.iter().map(move |&flip| Choice { profiles: p.clone(), against, flip })))
            .collect();
        if list.is_empty() {
            return Err(format!("{}: its profiles could not be picked", e.name));
        }
        choices.push(list);
    }
    let ways = |free: &dyn Fn(usize) -> bool| {
        choices.iter().enumerate().filter(|(i, _)| free(*i)).try_fold(1usize, |acc, (_, c)| acc.checked_mul(c.len()).filter(|t| *t <= MAX_CHOICES))
    };
    // With too many combinations, each hole's way is found on its own (the way that drills into
    // the body), so only the other features' choices are combined.
    let one_by_one = ways(&|_| true).is_none();
    let free = |i: usize| !(one_by_one && matches!(features.get(i), Some(Feature::Hole(_))));
    let total = ways(&free);
    let Some(total) = total else {
        return Err(format!("the extrusions' profiles could be picked in more than {MAX_CHOICES} ways"));
    };

    // Each combination of choices, until one builds the file's bodies.
    let temp = |i: usize| format!("Body{}", i + 1);
    let mut last_why = String::new();
    for n in 0..total {
        let mut rest = n;
        let mut picked: Vec<&Choice> = Vec::with_capacity(choices.len());
        for (i, c) in choices.iter().enumerate() {
            let Some(first) = c.first() else { continue };
            if free(i) {
                picked.push(c.get(rest % c.len()).unwrap_or(first));
                rest /= c.len();
            } else {
                picked.push(first);
            }
        }
        if one_by_one {
            picked = drill_ways(&sketches.doc, &features, &choices, picked, &ids, &axes, &unit, &temp);
        }
        let doc = match build(&sketches.doc, &features, &picked, &ids, &axes, &unit, &temp, &HashMap::new()) {
            Ok(doc) => doc,
            Err(e) => {
                last_why = e;
                continue;
            }
        };
        let mut model = solidcraft_doc::Model::new();
        model.evaluate(&doc);
        if let Some(r) = model.results.iter().find(|r| r.error.is_some()) {
            last_why = format!("{}: {}", r.name, r.error.clone().unwrap_or_default());
            continue;
        }
        let state = model.state();
        let bodies = &state.bodies;
        let rebuilt: Vec<_> = bodies.iter().map(|b| b.body.clone()).collect();
        match crate::native_cad::match_against(&rebuilt, &theirs) {
            Ok(matched) => {
                // The bodies named as in the file: built again with those names.
                let names: Vec<String> = (0..new_bodies)
                    .map(|i| bodies.iter().zip(&matched).find(|(b, _)| b.name == temp(i)).map_or_else(|| temp(i), |(_, m)| their_names[*m].clone()))
                    .collect();
                let named = |i: usize| names.get(i).cloned().unwrap_or_else(|| temp(i));
                // The bodies a mirror or pattern makes, named as in the file too: each such
                // feature's bodies, in the order it makes them.
                let mut copies: HashMap<String, Vec<String>> = HashMap::new();
                for f in &features {
                    let Feature::Pattern(p) = f else { continue };
                    let Some(made) = doc.features.iter().find(|x| x.name == p.name).map(|x| x.id) else { continue };
                    let names: Vec<String> =
                        bodies.iter().zip(&matched).filter(|(b, _)| b.feature == made).map(|(_, m)| their_names[*m].clone()).collect();
                    if !names.is_empty() {
                        copies.insert(p.name.clone(), names);
                    }
                }
                let doc = match build(&sketches.doc, &features, &picked, &ids, &axes, &unit, &named, &copies) {
                    // A name that does not take (one the file gives two bodies, say) leaves the
                    // copies named as PureCAD names them.
                    Ok(d) if same_bodies(&d, &theirs) => d,
                    _ => build(&sketches.doc, &features, &picked, &ids, &axes, &unit, &named, &HashMap::new())?,
                };
                // The construction planes and axes where the file puts them, and what is drawn on
                // them or made about them linked to them where that builds the same bodies.
                let same = |d: &Document| same_bodies(d, &theirs);
                let (doc, construct_warning) = crate::f3d_construct::settle(doc, &features, &ids, &unit, &same);
                // The curves Fusion projected from a face, linked to that face so they follow
                // the model: kept only when the design still builds the same bodies with them.
                let mut warnings = sketches.warnings;
                warnings.extend(construct_warning);
                // The sketches drawn on a body's face, attached to it so they follow the face
                // when the body changes: kept where each still sits where it is drawn and the
                // design builds the same bodies.
                let doc = if faces.is_empty() {
                    doc
                } else {
                    let mut on = doc.clone();
                    // (Each face is named once the design is in the one it is opened into, where
                    // features take their final ids: a face's name holds its feature's id.)
                    for (id, at) in &faces {
                        if let Some(FeatureKind::Sketch { plane, .. }) = on.feature_mut(*id).map(|f| &mut f.kind)
                            && let PlaneRef::Custom { plane: drawn } = plane
                        {
                            *plane = PlaneRef::Face { plane: *drawn, at: *at, name: None, anchor: None, centred: false };
                        }
                    }
                    let mut model = solidcraft_doc::Model::new();
                    model.evaluate(&on);
                    let still = model.results.iter().filter(|r| faces.contains_key(&r.id)).all(|r| r.error.is_none() && r.warning.is_none());
                    if still && same_bodies(&on, &theirs) {
                        on
                    } else {
                        warnings.push("the sketches drawn on a body's face came in fixed where they are: attached to their faces, they did not rebuild the same".into());
                        doc
                    }
                };
                if !projected.is_empty() {
                    let mut linked = doc.clone();
                    link_projections(&mut linked, &features, &projected, &ids);
                    let mut model = solidcraft_doc::Model::new();
                    model.evaluate(&linked);
                    let bodies: Vec<_> = model.state().bodies.iter().map(|b| b.body.clone()).collect();
                    if model.results.iter().all(|r| r.error.is_none()) && crate::native_cad::match_against(&bodies, &theirs).is_ok() {
                        return Ok(NativeDesign { doc: linked, warnings });
                    }
                    warnings.push("projected geometry came in fixed: linked to the model, it did not rebuild the same".into());
                }
                return Ok(NativeDesign { doc, warnings });
            }
            Err(e) => last_why = e,
        }
    }
    Err(format!("no choice of the extrusions' profiles builds the file's bodies ({last_why})"))
}

/// Whether `doc` builds without error the bodies of the file.
fn same_bodies(doc: &Document, theirs: &[solidcraft_doc::kernel::Body]) -> bool {
    let mut model = solidcraft_doc::Model::new();
    model.evaluate(doc);
    let bodies: Vec<_> = model.state().bodies.iter().map(|b| b.body.clone()).collect();
    model.results.iter().all(|r| r.error.is_none()) && crate::native_cad::match_against(&bodies, theirs).is_ok()
}

/// Each hole's way, chosen on its own: of the ways it can go, the one that leaves the least
/// material once it is drilled (a hole pointed out of its face drills nothing). The features
/// before it keep their picks; the whole design is still checked against the file's bodies.
#[allow(clippy::too_many_arguments)]
fn drill_ways<'a>(
    sketches: &Document,
    features: &[Feature],
    choices: &'a [Vec<Choice>],
    mut picked: Vec<&'a Choice>,
    ids: &HashMap<i64, u64>,
    axes: &HashMap<String, AxisRef>,
    unit: &Unit,
    name: &dyn Fn(usize) -> String,
) -> Vec<&'a Choice> {
    for (i, f) in features.iter().enumerate() {
        let (Feature::Hole(_), Some(ways)) = (f, choices.get(i)) else { continue };
        let mut best: Option<(f64, &'a Choice)> = None;
        for way in ways {
            if let Some(slot) = picked.get_mut(i) {
                *slot = way;
            }
            let (Some(upto), Some(chosen)) = (features.get(..=i), picked.get(..=i)) else { break };
            let Ok(doc) = build(sketches, upto, chosen, ids, axes, unit, name, &HashMap::new()) else { continue };
            let mut model = solidcraft_doc::Model::new();
            model.evaluate(&doc);
            if model.results.iter().any(|r| r.error.is_some()) {
                continue;
            }
            let volume: f64 = model.state().bodies.iter().filter_map(|b| solidcraft_doc::kernel::measure(&b.body).ok()).map(|m| m.volume).sum();
            if best.is_none_or(|(least, _)| volume < least - 1e-9 * least.abs().max(1.0)) {
                best = Some((volume, way));
            }
        }
        if let (Some(slot), Some(way)) = (picked.get_mut(i), best.map(|(_, w)| w).or_else(|| ways.first())) {
            *slot = way;
        }
    }
    picked
}

/// The sketches' design with the features added, each as `picked` chooses; the `i`th new body
/// named `name(i)`, and the bodies a mirror or pattern makes named as `copies` says.
#[allow(clippy::too_many_arguments)]
fn build(
    sketches: &Document,
    features: &[Feature],
    picked: &[&Choice],
    ids: &HashMap<i64, u64>,
    axes: &HashMap<String, AxisRef>,
    unit: &Unit,
    name: &dyn Fn(usize) -> String,
    copies: &HashMap<String, Vec<String>>,
) -> Result<Document, String> {
    let mut doc = sketches.clone();
    let mut made = 0usize;
    let mut last: Option<String> = None;
    // The body each extrusion made or changed, by its timeline place.
    let mut body_of: HashMap<i64, String> = HashMap::new();
    // Each feature's place in Fusion's timeline, by its id here: the sketches are made first,
    // and the timeline is put in Fusion's order at the end.
    let mut place: HashMap<u64, i64> = ids.iter().map(|(index, id)| (*id, *index)).collect();
    for (f, choice) in features.iter().zip(picked) {
        let e = match f {
            Feature::Extrude(e) => e,
            Feature::Edges(t) => {
                let added = edges(&mut doc, t, choice.against, &body_of, last.as_deref(), unit)?;
                if let Some(index) = t.index {
                    place.extend(added.into_iter().map(|id| (id, index)));
                }
                continue;
            }
            Feature::Pattern(p) => {
                let id = pattern(&mut doc, p, &place, &body_of, last.as_deref(), unit)?;
                // The bodies it makes named as in the file.
                if let (Some(names), Some(f)) = (copies.get(&p.name), doc.feature_mut(id)) {
                    f.body_names = names.clone();
                }
                if let Some(index) = p.index {
                    place.insert(id, index);
                }
                continue;
            }
            Feature::Shell(sh) => {
                let id = shell(&mut doc, sh, last.clone(), unit)?;
                if let Some(index) = sh.index {
                    place.insert(id, index);
                    if let Some(body) = &last {
                        body_of.insert(index, body.clone());
                    }
                }
                continue;
            }
            Feature::Hole(h) => {
                let id = hole(&mut doc, h, choice.against, unit)?;
                if let Some(index) = h.index {
                    place.insert(id, index);
                    if let Some(body) = &last {
                        body_of.insert(index, body.clone());
                    }
                }
                continue;
            }
            Feature::Construct(c) => {
                let id = crate::f3d_construct::add(&mut doc, c)?;
                if let Some(index) = c.index {
                    place.insert(id, index);
                }
                continue;
            }
            Feature::Move(m) => {
                let id = move_bodies(&mut doc, m, &place, &body_of, unit)?;
                if let Some(index) = m.index {
                    place.insert(id, index);
                }
                continue;
            }
        };
        let sketch = *ids.get(&e.sketch).ok_or_else(|| format!("{}: its sketch was not imported", e.name))?;
        let (operation, targets, body) = match (e.operation, &last) {
            (F3dOperation::NewBody, _) => {
                let body = name(made);
                made += 1;
                (Operation::NewBody, Vec::new(), Some(body))
            }
            (_, None) => return Err(format!("{}: nothing to act on", e.name)),
            (op, Some(target)) => {
                let operation = match op {
                    F3dOperation::Join => Operation::Join,
                    F3dOperation::Cut => Operation::Cut,
                    _ => Operation::Intersect,
                };
                (operation, vec![target.as_str().into()], None)
            }
        };
        let kind = match &e.turn {
            None => {
                let mut ext = extent(&e.extent, choice.against, unit, &expressions(&mut doc, e, unit));
                let sign = if choice.flip { -1.0 } else { 1.0 };
                ext.taper = e.taper.map(|a| Expr::from(format!("{} deg", round(sign * a.to_degrees())).as_str()));
                ext.start_offset = e.start_offset.map(|mm| Expr::from(unit.length(sign * mm).as_str()));
                let thin = match e.thin {
                    Some(t) => {
                        let curves: Vec<String> = doc
                            .sketch(sketch)
                            .map_err(|err| format!("{}: {err}", e.name))?
                            .curves
                            .iter()
                            .filter(|c| !c.construction)
                            .map(|c| c.id.clone())
                            .collect();
                        let side = match (t.side, choice.flip) {
                            (F3dThinSide::Center, _) => solidcraft_doc::ThinSide::Center,
                            (F3dThinSide::One, false) | (F3dThinSide::Two, true) => solidcraft_doc::ThinSide::Inside,
                            _ => solidcraft_doc::ThinSide::Outside,
                        };
                        Some(solidcraft_doc::ThinWall {
                            curves,
                            thickness: Expr::from(unit.length(t.thickness).as_str()),
                            side,
                            thickness2: None,
                            whole_curves: false,
                            outline: false,
                        })
                    }
                    None => None,
                };
                FeatureKind::Extrude {
                    sketch: SketchId(sketch),
                    profiles: choice.profiles.clone(),
                    extent: ext,
                    operation,
                    targets,
                    target_features: Vec::new(),
                    thin,
                }
            }
            Some(t) => {
                let axis = axes.get(&e.name).cloned().ok_or_else(|| format!("{}: its axis was not found", e.name))?;
                let typed = angle_expressions(&mut doc, e, unit);
                let angle = |i: usize, radians: f64| {
                    typed[i].as_deref().map_or_else(|| Expr::from(format!("{} deg", round(radians.to_degrees())).as_str()), Expr::from)
                };
                // The other way round: nothing on the first side, the angle on the second.
                let (angle, angle2, symmetric) = match (t.angle, choice.against) {
                    (TurnAngle::One(a), false) => (angle(0, a), None, false),
                    (TurnAngle::One(a), true) => (Expr::from("0 deg"), Some(angle(0, a)), false),
                    (TurnAngle::Symmetric(a), _) => (angle(0, a), None, true),
                    (TurnAngle::Two(a, b), false) => (angle(0, a), Some(angle(1, b)), false),
                    (TurnAngle::Two(a, b), true) => (angle(1, b), Some(angle(0, a)), false),
                };
                FeatureKind::Revolve {
                    sketch: SketchId(sketch),
                    profiles: choice.profiles.clone(),
                    axis,
                    angle,
                    operation,
                    targets,
                    target_features: Vec::new(),
                    angle2,
                    symmetric,
                    convention: solidcraft_doc::RevolveConvention::SketchNormal,
                    join_profile_arcs: false,
                    join_profile_curves: false,
                    to: None,
                    to_ref: None,
                }
            }
        };
        let id = doc.add_feature(kind, Some(&e.name)).map_err(|err| format!("{}: {err}", e.name))?;
        if let Some(body) = body {
            if let Some(f) = doc.feature_mut(id) {
                f.body_names = vec![body.clone()];
            }
            last = Some(body);
        }
        if let (Some(index), Some(body)) = (e.index, &last) {
            body_of.insert(index, body.clone());
        }
        if let Some(index) = e.index {
            place.insert(id, index);
        }
    }
    // Fusion's order; a feature with no place keeps its own (a stable sort).
    if doc.features.iter().all(|f| place.contains_key(&f.id)) {
        doc.features.sort_by_key(|f| place.get(&f.id).copied().unwrap_or(i64::MAX));
    }
    Ok(doc)
}

/// Each sketch's curves projected from the model, as one link to the face the sketch is on, so
/// they follow it (and what is dimensioned to them follows too). Only where they make closed
/// loops (a face's outline, as Fusion projects a face): others stay fixed. The face is found
/// through a point just inside the outline's leftmost line, on the body the features before the
/// sketch made last.
fn link_projections(doc: &mut Document, features: &[Feature], projected: &HashMap<u64, Vec<String>>, ids: &HashMap<i64, u64>) {
    use solidcraft_doc::sketch::{CurveKind, Link, LinkKind, LinkSource};
    // The body each extrusion made or changed, by timeline place, named as `doc` names it.
    let mut made: Vec<(i64, String)> = Vec::new();
    for f in features {
        if let Feature::Extrude(e) = f
            && let Some(index) = e.index
            && let Some(name) = doc.features.iter().find(|x| x.name == e.name).and_then(|x| {
                x.body_names.first().cloned().or_else(|| match &x.kind {
                    FeatureKind::Extrude { targets, .. } | FeatureKind::Revolve { targets, .. } => targets.first().map(|t| t.to_string()),
                    _ => None,
                })
            })
        {
            made.push((index, name));
        }
    }
    for (sketch_id, curves) in projected {
        let Some(index) = ids.iter().find(|(_, id)| *id == sketch_id).map(|(i, _)| *i) else { continue };
        let Some(body) = made.iter().filter(|(i, _)| *i < index).max_by_key(|(i, _)| *i).map(|(_, b)| b.clone()) else { continue };
        let Some(f) = doc.feature_mut(*sketch_id) else { continue };
        let FeatureKind::Sketch { plane, sketch } = &mut f.kind else { continue };
        let (origin, x, y) = match plane {
            PlaneRef::Custom { plane } => (plane.origin, plane.x, plane.y),
            PlaneRef::Origin { .. } => continue,
            _ => continue,
        };
        let indices: Vec<usize> = curves.iter().filter_map(|id| sketch.curve_index(id)).collect();
        if indices.len() != curves.len() {
            continue;
        }
        // Closed loops: every end shared by exactly two of the curves.
        let mut ends: HashMap<usize, usize> = HashMap::new();
        let mut other = false;
        for &ci in &indices {
            match sketch.curves.get(ci).map(|c| &c.kind) {
                Some(CurveKind::Line { a, b }) | Some(CurveKind::Arc { a, b, .. }) => {
                    *ends.entry(*a).or_default() += 1;
                    *ends.entry(*b).or_default() += 1;
                }
                Some(CurveKind::Circle { .. }) => {}
                _ => other = true,
            }
        }
        if other || ends.values().any(|n| *n != 2) {
            continue;
        }
        // A point just inside the leftmost line, on the face.
        let point = |i: usize| sketch.point(i);
        let leftmost = indices
            .iter()
            .filter_map(|&ci| match sketch.curves.get(ci).map(|c| &c.kind) {
                Some(CurveKind::Line { a, b }) => Some((point(*a)?, point(*b)?)),
                _ => None,
            })
            .min_by(|p, q| ((p.0.x + p.1.x) / 2.0).total_cmp(&((q.0.x + q.1.x) / 2.0)));
        let Some((a, b)) = leftmost else { continue };
        let at = origin + x * ((a.x + b.x) / 2.0 + 0.01) + y * ((a.y + b.y) / 2.0);
        let Ok(id) = sketch.fresh("j") else { continue };
        sketch.links.push(Link::new(id.clone(), LinkKind::Project, LinkSource::Face { body, at }));
        for &ci in &indices {
            let pts: Vec<usize> = match sketch.curves.get(ci).map(|c| &c.kind) {
                Some(CurveKind::Line { a, b }) => vec![*a, *b],
                Some(CurveKind::Arc { c, a, b }) => vec![*c, *a, *b],
                Some(CurveKind::Circle { c, .. }) => vec![*c],
                _ => Vec::new(),
            };
            // They stay as imported: drawn curves, as in Fusion, so they bound profiles.
            if let Some(c) = sketch.curves.get_mut(ci) {
                c.link = Some(id.clone());
            }
            for p in pts {
                if let Some(sp) = sketch.points.get_mut(p) {
                    sp.fixed = true;
                    sp.link = Some(id.clone());
                }
            }
        }
    }
}

/// A pattern or mirror of features (the ones made here for the Fusion features it names) or of
/// bodies (the ones the features that made them made, else the last body made).
fn pattern(
    doc: &mut Document,
    p: &Pattern,
    place: &HashMap<u64, i64>,
    body_of: &HashMap<i64, String>,
    last: Option<&str>,
    unit: &Unit,
) -> Result<u64, String> {
    let length = |mm: f64| Expr::from(unit.length(mm).as_str());
    let number = |n: u32| Expr::from(n.to_string().as_str());
    let dir = |v: [f64; 3]| Dir(Vec3::new(v[0], v[1], v[2]));
    let (features, bodies) = match &p.copies {
        Copies::Features(indices) => {
            let mut features: Vec<(i64, u64)> = place.iter().filter(|(_, i)| indices.contains(i)).map(|(id, i)| (*i, *id)).collect();
            // Every Fusion feature it copies must have been made here, in timeline order.
            if indices.iter().any(|i| !features.iter().any(|(j, _)| j == i)) {
                return Err(format!("{}: it copies a feature that was not rebuilt", p.name));
            }
            features.sort();
            (features.into_iter().map(|(_, id)| FeatureId(id)).collect(), Vec::new())
        }
        Copies::Bodies(producers) => {
            let bodies = producers
                .iter()
                .map(|p| p.and_then(|i| body_of.get(&i)).map(String::as_str).or(last).map(Into::into))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("{}: a body it copies was not found", p.name))?;
            (Vec::new(), bodies)
        }
    };
    let pattern = |kind: PatternKind| FeatureKind::Pattern {
        body_name_template: None,
        body_name_start: None,
        features: features.clone(),
        pattern: kind,
        faces: Vec::new(),
        faces_body: None,
        bodies: bodies.clone(),
        placements: Vec::new(),
        components: Vec::new(),
        occurrences: Vec::new(),
        seeds: Vec::new(),
        join: false,
        blend_copies_together: false,
    };
    let kind = match &p.layout {
        Layout::Rectangular { one, two } => pattern(PatternKind::Rectangular {
            dir1: dir(one.0),
            count1: number(one.1),
            spacing1: length(one.2),
            dir2: two.map(|t| dir(t.0)),
            count2: two.map(|t| number(t.1)),
            spacing2: two.map(|t| length(t.2)),
            alignment: Default::default(),
            alignment2: Default::default(),
            reversed: false,
            reversed2: false,
            distance1: Default::default(),
            distance2: Default::default(),
            extent1: None,
            extent2: None,
            copy_at_end1: false,
            copy_at_end2: false,
            spacing_list1: Vec::new(),
            spacing_list2: Vec::new(),
            reference1: None,
            reference2: None,
            skip: Vec::new(),
            skip_members: Vec::new(),
        }),
        Layout::Circular { origin, axis, count, angle, .. } => pattern(PatternKind::Circular {
            origin: solidcraft_doc::point_expr(Vec3::new(origin[0], origin[1], origin[2])),
            axis: dir(*axis),
            count: number(*count),
            angle: Expr::from(format!("{} deg", round(angle.to_degrees())).as_str()),
            alignment: Default::default(),
            reversed: false,
            axis_ref: None,
            axis_feature: None,
            skip: Vec::new(),
            skip_members: Vec::new(),
        }),
        Layout::Mirror { origin, normal, combine, on } => {
            let plane = Plane::from_normal(Vec3::new(origin[0], origin[1], origin[2]), Vec3::new(normal[0], normal[1], normal[2]))
                .ok_or_else(|| format!("{}: a degenerate mirror plane", p.name))?;
            // The same thing Fusion mirrors in: the origin plane, or the body's face (found again
            // on each rebuild, so the mirror follows it), else the plane where it is.
            let plane = match on {
                MirrorPlane::Origin(name) => PlaneRef::Origin { name: name.clone() },
                MirrorPlane::Face { at } => PlaneRef::Face { plane, at: Vec3::new(at[0], at[1], at[2]), name: None, anchor: None, centred: false },
                MirrorPlane::Construction(_) => PlaneRef::Custom { plane },
            };
            FeatureKind::Mirror { features, plane, bodies, combine: *combine, placements: Vec::new() }
        }
    };
    doc.add_feature(kind, Some(&p.name)).map_err(|err| format!("{}: {err}", p.name))
}

/// A move of bodies: each the body the feature that made it made (for a pattern or mirror, the
/// bodies it made here).
fn move_bodies(doc: &mut Document, m: &Move, place: &HashMap<u64, i64>, body_of: &HashMap<i64, String>, unit: &Unit) -> Result<u64, String> {
    let length = |mm: f64| Expr::from(unit.length(mm).as_str());
    let mut bodies: Vec<String> = Vec::new();
    let mut state = None;
    for producer in &m.bodies {
        let producer = producer.ok_or_else(|| format!("{}: a body it moves was not found", m.name))?;
        if let Some(b) = body_of.get(&producer) {
            bodies.push(b.clone());
            continue;
        }
        // A body a pattern or mirror made: the bodies its feature here made.
        let made: Vec<u64> = place.iter().filter(|(_, i)| **i == producer).map(|(id, _)| *id).collect();
        let state = state.get_or_insert_with(|| {
            let mut model = solidcraft_doc::Model::new();
            model.evaluate(doc);
            model.state().bodies.iter().map(|b| (b.feature, b.name.clone())).collect::<Vec<_>>()
        });
        let named: Vec<String> = state.iter().filter(|(f, _)| made.contains(f)).map(|(_, n)| n.clone()).collect();
        if named.is_empty() {
            return Err(format!("{}: a body it moves was not found", m.name));
        }
        bodies.extend(named);
    }
    bodies.dedup();
    let (rotate_axis, angle) = match m.turn {
        Some((axis, a)) => (Some(Dir(Vec3::new(axis[0], axis[1], axis[2]))), Some(Expr::from(format!("{} deg", round(a.to_degrees())).as_str()))),
        None => (None, None),
    };
    let kind = FeatureKind::Move {
        bodies: bodies.iter().map(|b| b.as_str().into()).collect(),
        body_features: Vec::new(),
        translate: [length(m.translate[0]), length(m.translate[1]), length(m.translate[2])],
        rotate_axis,
        rotate_about: None,
        origin: m.turn.map(|_| solidcraft_doc::point_expr(Vec3::new(0.0, 0.0, 0.0))),
        angle,
        copy: m.copy,
        carry: Vec::new(),
        leave: Vec::new(),
        copy_frames: Vec::new(),
        follows_bodies: None,
    };
    doc.add_feature(kind, Some(&m.name)).map_err(|err| format!("{}: {err}", m.name))
}

/// A fillet or chamfer: one feature for each of its edge groups, on the body the edges are on
/// (the one the feature that made it made, else the last body made). `swap`: an uneven
/// chamfer's sides the other way from the file's.
fn edges(doc: &mut Document, t: &Edges, swap: bool, body_of: &HashMap<i64, String>, last: Option<&str>, unit: &Unit) -> Result<Vec<u64>, String> {
    let mut added = Vec::new();
    let length = |mm: f64| Expr::from(unit.length(mm).as_str());
    for (i, g) in t.groups.iter().enumerate() {
        let body = g.producer.and_then(|p| body_of.get(&p)).map(String::as_str).or(last).ok_or_else(|| format!("{}: no body to act on", t.name))?;
        let points = g.edges.iter().map(|p| Position(Vec3::new(p[0], p[1], p[2]))).collect();
        let kind = match g.size {
            Size::Radius(r) => FeatureKind::Fillet {
                faces: Vec::new(),
                edge_radii: Vec::new(),
                edges: points,
                radius: length(r),
                body: Some(body.into()),
                style: Default::default(),
                fit: Default::default(),
                corner: Default::default(),
                setbacks: Vec::new(),
                turn: Default::default(),
                tangent_chain: g.tangent_chain,
                // The imported design is checked against the file's own solids; roll past is how
                // the import's fillets were built when those checks were set.
                overflow: solidcraft_doc::FilletOverflow::RollPast,
                saved_radii: Vec::new(),
            },
            size => {
                let (distance, distance2, angle) = match size {
                    Size::TwoDistances(a, b) => (length(a), Some(length(b)), None),
                    Size::DistanceAngle(d, a) => (length(d), None, Some(Expr::from(format!("{} deg", round(a.to_degrees())).as_str()))),
                    Size::Distance(d) | Size::Radius(d) => (length(d), None, None),
                };
                FeatureKind::Chamfer {
                    edges: points,
                    distance,
                    distance2,
                    angle,
                    flip: g.flipped != swap,
                    body: Some(body.into()),
                    tangent_chain: g.tangent_chain,
                    // As the import built chamfers before v0.68 (SolidCraft's new `exact`
                    // measure changes only knife edges); the owner decides if it should change.
                    measure: solidcraft_doc::ChamferMeasure::AsBefore,
                    // Mitred corners, as every chamfer before v0.70's option.
                    corner: solidcraft_doc::ChamferCorner::Mitre,
                    // Cutting past the far edge, as every chamfer before v0.71's option.
                    overflow: solidcraft_doc::FilletOverflow::RollPast,
                }
            }
        };
        let label = if t.groups.len() > 1 { format!("{} {}", t.name, i + 1) } else { t.name.clone() };
        added.push(doc.add_feature(kind, Some(&label)).map_err(|err| format!("{label}: {err}"))?);
    }
    Ok(added)
}

/// To a billionth: what the file's floating point leaves past it is noise.
fn round(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

/// An extrusion's distances as typed in Fusion (`border / 2`), first side then second, where
/// one uses a user parameter and gives the distance.
fn expressions(doc: &mut Document, e: &Extrude, unit: &Unit) -> [Option<String>; 2] {
    let mm = |s: Side| match s {
        Side::Distance(mm) => Some(mm),
        _ => None,
    };
    let sides = match e.extent {
        F3dExtent::One { side, .. } | F3dExtent::Symmetric { side, .. } => [mm(side), None],
        F3dExtent::Two { one, two } => [mm(one), mm(two)],
    };
    let mut out = [None, None];
    for (i, slot) in out.iter_mut().enumerate() {
        let (Some(value), Some(expr)) = (sides[i], unit.fusion(e.expressions[i].as_deref())) else { continue };
        // A trial parameter only: kept out of the design.
        if let Some(name) = crate::f3d_sketches::model_param_valued(doc, &expr, "mm", value) {
            let _ = doc.remove_param(&name);
            *slot = Some(expr);
        }
    }
    out
}

/// A shell of the body made last (where it opens no face, that body named).
fn shell(doc: &mut Document, sh: &Shell, body: Option<String>, unit: &Unit) -> Result<u64, String> {
    let thickness = match unit
        .fusion(sh.expression.as_deref())
        .filter(|x| crate::f3d_sketches::model_param_valued(doc, x, "mm", sh.thickness).map(|name| doc.remove_param(&name)).is_some())
    {
        Some(x) => Expr::from(x.as_str()),
        None => Expr::from(unit.length(sh.thickness).as_str()),
    };
    let kind = FeatureKind::Shell {
        faces: sh.faces.iter().map(|p| solidcraft_doc::FacePick(Vec3::new(p[0], p[1], p[2]))).collect(),
        thickness,
        body: if sh.faces.is_empty() { body.map(solidcraft_doc::BodyName::from) } else { None },
        direction: if sh.outside { "outside".into() } else { String::new() },
        tangent_chain: sh.tangent_chain,
    };
    doc.add_feature(kind, Some(&sh.name)).map_err(|e| format!("{}: {e}", sh.name))
}

/// A simple hole, drilled the way the file gives (or the other way: `against`).
fn hole(doc: &mut Document, h: &Hole, against: bool, unit: &Unit) -> Result<u64, String> {
    let typed = |doc: &mut Document, i: usize, mm: f64| -> Expr {
        match unit
            .fusion(h.expressions[i].as_deref())
            .filter(|x| crate::f3d_sketches::model_param_valued(doc, x, "mm", mm).map(|name| doc.remove_param(&name)).is_some())
        {
            Some(x) => Expr::from(x.as_str()),
            None => Expr::from(unit.length(mm).as_str()),
        }
    };
    let diameter = typed(doc, 0, h.diameter);
    let depth = h.depth.map(|d| typed(doc, 1, d));
    let way = if against { -1.0 } else { 1.0 };
    let d = Vec3::new(h.direction[0] * way, h.direction[1] * way, h.direction[2] * way);
    let kind = FeatureKind::Hole {
        position: solidcraft_doc::FacePick(Vec3::new(h.at[0], h.at[1], h.at[2])),
        at: None,
        direction: solidcraft_doc::dir_expr(d),
        from_position: false,
        position_in_component: false,
        mirror_outward: false,
        diameter,
        depth,
        hole: {
            let tip = h.tip.map(|a| Expr::from(format!("{} deg", round(a.to_degrees())).as_str()));
            match (h.seat, tip) {
                (solidcraft_f3d::extrude::Seat::None, Some(tip_angle)) => solidcraft_doc::HoleKind::Drilled { tip_angle },
                (solidcraft_f3d::extrude::Seat::None, None) => solidcraft_doc::HoleKind::Simple,
                (solidcraft_f3d::extrude::Seat::Counterbore { diameter, depth }, tip_angle) => solidcraft_doc::HoleKind::Counterbore {
                    cb_diameter: Expr::from(unit.length(diameter).as_str()),
                    cb_depth: Expr::from(unit.length(depth).as_str()),
                    tip_angle,
                    bridge: None,
                },
                (solidcraft_f3d::extrude::Seat::Countersink { diameter, angle }, tip_angle) => solidcraft_doc::HoleKind::Countersink {
                    cs_diameter: Expr::from(unit.length(diameter).as_str()),
                    cs_angle: Expr::from(format!("{} deg", round(angle.to_degrees())).as_str()),
                    tip_angle,
                    head_clearance: None,
                },
            }
        },
        points: None,
        auto_thread_diameter: false,
        saved_drill_for: None,
        thread: None,
        thread_depth: None,
        hand: Default::default(),
        thread_class: None,
        modeled: false,
        ease_out: None,
        face_as_drawn: false,
        to: None,
        to_ref: None,
        clearance: None,
        half_turn_flanks: false,
        drilled_then_sized: false,
        references: Vec::new(),
        old_surface_start: false,
        measure_from: Default::default(),
        hardware: None,
        far: None,
    };
    doc.add_feature(kind, Some(&h.name)).map_err(|e| format!("{}: {e}", h.name))
}

/// A revolve's angles as typed in Fusion, where they give its angles here.
fn angle_expressions(doc: &mut Document, e: &Extrude, unit: &Unit) -> [Option<String>; 2] {
    let angles = match e.turn.as_ref().map(|t| t.angle) {
        Some(TurnAngle::One(a) | TurnAngle::Symmetric(a)) => [Some(a), None],
        Some(TurnAngle::Two(a, b)) => [Some(a), Some(b)],
        None => [None, None],
    };
    let mut out = [None, None];
    for (i, slot) in out.iter_mut().enumerate() {
        let (Some(value), Some(expr)) = (angles[i], unit.fusion(e.expressions[i].as_deref())) else { continue };
        if let Some(name) = crate::f3d_sketches::model_param_valued(doc, &expr, "deg", value) {
            let _ = doc.remove_param(&name);
            *slot = Some(expr);
        }
    }
    out
}

/// A revolve's axis here: an origin axis, or the line of a sketch whose ends are the file's
/// (the profile's own sketch's line, or another sketch's).
fn turn_axis(state: &solidcraft_doc::ModelState, axis: &TurnAxis, sketch: u64, ids: &HashMap<i64, u64>) -> Option<AxisRef> {
    let (owner, a, b) = match axis {
        TurnAxis::Origin(o) => return Some(AxisRef::World { axis: o.clone() }),
        TurnAxis::Line { sketch: at, a, b } => (*ids.get(at)?, *a, *b),
    };
    let ss = state.sketch(owner)?;
    let near = |p: Vec3, q: [f64; 3]| (p.x - q[0]).abs() < 1e-3 && (p.y - q[1]).abs() < 1e-3 && (p.z - q[2]).abs() < 1e-3;
    let curve = ss.sketch.curves.iter().find(|c| match c.kind {
        solidcraft_sketch::CurveKind::Line { a: i, b: j } => {
            let (Some(p), Some(q)) = (ss.sketch.points.get(i), ss.sketch.points.get(j)) else { return false };
            let (p, q) = (ss.plane.to_world(p.pos), ss.plane.to_world(q.pos));
            (near(p, a) && near(q, b)) || (near(p, b) && near(q, a))
        }
        _ => false,
    })?;
    Some(AxisRef::SketchLine { curve: curve.id.clone(), sketch: (owner != sketch).then_some(owner) })
}

fn extent(e: &F3dExtent, against: bool, unit: &Unit, typed: &[Option<String>; 2]) -> Extent {
    let length = |mm: f64| Expr::from(unit.length(mm).as_str());
    let side = |i: usize, mm: f64| typed[i].as_deref().map_or_else(|| length(mm), Expr::from);
    let split = |s: &Side| match s {
        Side::Distance(mm) => (Some(*mm), false),
        Side::ThroughAll | Side::ToObject => (None, true),
    };
    let (direction, (first, through), second, convention) = match e {
        F3dExtent::One { side, positive } => {
            let forward = positive.unwrap_or(true) != against;
            (if forward { Direction::Positive } else { Direction::Negative }, split(side), None, ExtrudeConvention::LegacyPerSide)
        }
        F3dExtent::Two { one, two } => {
            let (a, b) = (split(one), split(two));
            // Through all both ways is a symmetric through all here.
            if a.1 && b.1 {
                (Direction::Symmetric, a, None, ExtrudeConvention::TotalDistance)
            } else {
                (Direction::Positive, a, b.0, ExtrudeConvention::LegacyPerSide)
            }
        }
        F3dExtent::Symmetric { side, whole } => {
            (Direction::Symmetric, split(side), None, if *whole { ExtrudeConvention::TotalDistance } else { ExtrudeConvention::LegacyPerSide })
        }
    };
    // A second side through all with a first side of a distance.
    let through2 = matches!(e, F3dExtent::Two { one: Side::Distance(_), two: Side::ThroughAll | Side::ToObject });
    Extent {
        distance: first.map_or_else(|| length(10.0), |mm| side(0, mm)),
        convention,
        direction,
        distance2: second.map(|mm| side(1, mm)),
        start_offset: None,
        symmetric_offset: false,
        through_all: through,
        taper: None,
        taper2: None,
        to: None,
        to2_ref: None,
        to_next: false,
        to_offset: None,
        from: None,
        second_follows_first: false,
        through_all_to_corner: through,
        through_all_by_direction: false,
        corner: None,
        to_body_apart: false,
        through_all2: through2,
        to2: None,
        to_offset2: None,
        from_level: false,
        pick_clamped: false,
        from_curved_level: false,
        picked_placements: Vec::new(),
        one_sided_direction: None,
        to_ref: None,
        from_ref: None,
        extend_to_face: false,
        to_snapped_face: false,
    }
}

/// The `k`-element subsets of `0..n`, in order, at most `cap` of them.
fn combinations(n: usize, k: usize, cap: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut pick: Vec<usize> = (0..k).collect();
    if k == 0 || k > n {
        return out;
    }
    loop {
        out.push(pick.clone());
        if out.len() >= cap {
            return out;
        }
        // The rightmost index that can still move up.
        let Some(i) = (0..k).rev().find(|&i| pick[i] < n - k + i) else { return out };
        pick[i] += 1;
        for j in i + 1..k {
            pick[j] = pick[j - 1] + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::combinations;

    #[test]
    fn combinations_are_every_subset_once() {
        assert_eq!(combinations(4, 2, 100), vec![vec![0, 1], vec![0, 2], vec![0, 3], vec![1, 2], vec![1, 3], vec![2, 3]]);
        assert_eq!(combinations(3, 3, 100), vec![vec![0, 1, 2]]);
        assert_eq!(combinations(5, 2, 3).len(), 3);
        assert!(combinations(2, 3, 100).is_empty());
    }
}
