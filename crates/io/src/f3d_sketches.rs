//! A Fusion design's sketches as PureCAD sketch features ([`solidcraft_f3d::sketch`]): each on its
//! plane, with Fusion's lines, arcs and circles, construction curves as construction. They come in
//! beside the design's bodies, as a FreeCAD file's sketches do ([`crate::native_cad_sketches`]).
//!
//! Fusion's constraints and driving dimensions come over where PureCAD has the same one: each is
//! kept only when the sketch still solves with it, loses a degree of freedom and keeps every point
//! where Fusion put it. A dimension's value is measured on the geometry, so it is Fusion's to the
//! precision of the file; its parameter's name and expression are not read yet.

use std::collections::{HashMap, HashSet};

use solidcraft_doc::sketch::{ConstraintKind, CurveKind, Sketch};
use solidcraft_doc::{Document, FeatureKind, PlaneRef};
use solidcraft_f3d::sketch::{Constraint, Entity, Shape, Sketch as F3dSketch};
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Vec2, Vec3};

use crate::NativeDesign;

/// Sketches read at most, and curves and constraints at most in one sketch.
const MAX_SKETCHES: usize = 2000;
const MAX_CURVES: usize = 20_000;
const MAX_CONSTRAINTS: usize = 2000;
/// A solve may move a point this far (mm) and still keep Fusion's geometry: a tenth of a
/// micrometre, as a solve through a distance or a midpoint lands to within its tolerance.
const KEPT: f64 = 1e-4;

/// The unit a dimension's parameter is written in: the Fusion design's own.
pub(crate) struct Unit {
    name: &'static str,
    /// Millimetres in one.
    mm: f64,
    /// The design's user parameters (Fusion's, brought in), which a dimension's or a feature's
    /// expression as typed in Fusion may use.
    pub(crate) params: HashSet<String>,
}

impl Unit {
    pub(crate) fn of(design: Option<&str>) -> Unit {
        match design {
            Some("in") => Unit { name: "in", mm: 25.4, params: HashSet::new() },
            Some("ft") => Unit { name: "ft", mm: 304.8, params: HashSet::new() },
            Some("cm") => Unit { name: "cm", mm: 10.0, params: HashSet::new() },
            Some("m") => Unit { name: "m", mm: 1000.0, params: HashSet::new() },
            _ => Unit { name: "mm", mm: 1.0, params: HashSet::new() },
        }
    }

    /// Fusion's expression for a value, when it uses one of the design's user parameters
    /// (`width / 2`), so the value keeps following it: every name in it is a parameter, a unit
    /// or a function. The caller still checks it gives the value.
    pub(crate) fn fusion(&self, expression: Option<&str>) -> Option<String> {
        const WORDS: &[&str] = &[
            "mm", "cm", "m", "um", "km", "in", "inch", "ft", "foot", "yd", "mi", "deg", "rad", "sqrt", "sin", "cos", "tan", "asin", "acos", "atan",
            "abs", "min", "max", "floor", "ceil", "round", "exp", "ln", "log", "pi", "PI",
        ];
        let e = expression?.trim();
        if e.is_empty() || e.len() > 500 {
            return None;
        }
        let names: Vec<&str> = e
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| w.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_'))
            .collect();
        let uses = names.iter().any(|n| self.params.contains(*n));
        let known = names.iter().all(|n| self.params.contains(*n) || WORDS.contains(n));
        (uses && known).then(|| e.to_string())
    }

    /// A length (mm) as a parameter's expression, to the nano-unit.
    pub(crate) fn length(&self, mm: f64) -> String {
        format!("{} {}", round(mm / self.mm), self.name)
    }
}

/// The sketches of a Fusion design, as a design of sketch features in its root component.
pub fn f3d_sketches(bytes: &[u8], file: &str) -> Result<NativeDesign, String> {
    sketches_with_ids(bytes, file).map(|(design, _)| design)
}

/// [`f3d_sketches`], with the feature each sketch became, by its place in Fusion's timeline.
pub(crate) fn sketches_with_ids(bytes: &[u8], file: &str) -> Result<(NativeDesign, HashMap<i64, u64>), String> {
    sketches_projected(bytes, file).map(|(design, ids, _, _)| (design, ids))
}

/// [`sketches_with_ids`], with each sketch's curves projected from the model (by feature, the
/// curves' ids): they come in fixed and bound profiles, for the caller to link. Also each sketch drawn
/// on a body's face, with a point on that face (mm), for the caller to attach.
#[allow(clippy::type_complexity)]
pub(crate) fn sketches_projected(
    bytes: &[u8],
    file: &str,
) -> Result<(NativeDesign, HashMap<i64, u64>, HashMap<u64, Vec<String>>, HashMap<u64, Vec3>), String> {
    let name = std::path::Path::new(file).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| file.to_string());
    let unit = Unit::of(solidcraft_f3d::design_units(bytes, &name).as_deref());
    let read =
        solidcraft_kernel::guard("Fusion sketches", || solidcraft_f3d::read_sketches(bytes, &name).map_err(solidcraft_kernel::KernelError::Invalid))
            .map_err(|e| e.to_string())?;
    let mut doc = Document::new("Fusion");
    let mut warnings = Vec::new();
    // Fusion's user parameters, by name, before the sketches that use them.
    let mut unit = unit;
    for p in solidcraft_f3d::read_parameters(bytes, &name).unwrap_or_default().iter().take(1000) {
        let unit_name = (!p.unit.is_empty() && p.unit != "Text").then_some(p.unit.as_str());
        match doc.add_user_param(&p.name, &p.expression, unit_name, (!p.comment.is_empty()).then_some(p.comment.as_str())) {
            Ok(()) => {
                unit.params.insert(p.name.clone());
            }
            Err(e) => warnings.push(format!("parameter {}: not brought in: {e}", p.name)),
        }
    }
    let mut ids = HashMap::new();
    let mut projected = HashMap::new();
    let mut faces = HashMap::new();
    for s in read.iter().take(MAX_SKETCHES) {
        if !s.left_out.is_empty() {
            warnings.push(format!("{}: {} curves were left out ({})", s.name, s.left_out.len(), kinds(&s.left_out)));
        }
        match add(&mut doc, s, &unit) {
            Ok((kept, total, id, references, dropped)) => {
                if let Some(index) = s.index {
                    ids.insert(index, id);
                }
                if !references.is_empty() {
                    projected.insert(id, references);
                }
                if let Some(p) = s.on_face.then(|| face_point(s)).flatten() {
                    faces.insert(id, Vec3::new(p[0], p[1], p[2]));
                }
                if kept < total || !dropped.is_empty() {
                    let why = if dropped.is_empty() { String::new() } else { format!(" (left out: {})", dropped.join("; ")) };
                    warnings.push(format!("{}: {kept} of its {total} constraints and dimensions came over{why}", s.name));
                }
            }
            Err(e) => warnings.push(format!("{}: not imported: {e}", s.name)),
        }
    }
    if read.len() > MAX_SKETCHES {
        warnings.push(format!("only the first {MAX_SKETCHES} of the design's {} sketches were imported", read.len()));
    }
    Ok((NativeDesign { doc, warnings }, ids, projected, faces))
}

/// The kinds left out, each once, in the order first met.
fn kinds(left_out: &[String]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for k in left_out {
        if !seen.contains(&k.as_str()) {
            seen.push(k);
        }
    }
    seen.join(", ")
}

/// Adds the sketch → (constraints kept, constraints read, its feature, the ids of its curves
/// projected from the model).
/// A point on the face a sketch is drawn on (mm): the file's, else a point of its first drawn
/// curve, which lies on the face it is drawn on.
fn face_point(s: &F3dSketch) -> Option<[f64; 3]> {
    if let Some(p) = s.face_point {
        return Some(p);
    }
    let p = s
        .curves
        .iter()
        .filter(|c| !c.construction && !c.reference)
        .map(|c| match c.shape {
            Shape::Line { a, .. } | Shape::Arc { a, .. } => a,
            Shape::Circle { c, .. } => c,
        })
        .next()?;
    Some([0, 1, 2].map(|i| s.origin[i] + s.x[i] * p[0] + s.y[i] * p[1]))
}

fn add(doc: &mut Document, s: &F3dSketch, unit: &Unit) -> Result<(usize, usize, u64, Vec<String>, Vec<String>), String> {
    let v = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    let (origin, x, y) = (v(s.origin), v(s.x), v(s.y));
    let plane = Plane::new(origin, x, y).ok_or("a degenerate plane")?;
    let near = |a: Vec3, b: Vec3| (a - b).len() < 1e-9;
    let plane_ref = if near(plane.origin, Plane::XY.origin) && near(plane.x, Plane::XY.x) && near(plane.y, Plane::XY.y) {
        PlaneRef::Origin { name: "XY".into() }
    } else {
        PlaneRef::Custom { plane }
    };
    // Fusion's offsets as PureCAD's own (one driving distance), on a copy of the design's
    // parameters; where one does not fit, the sketch is built again with linked distances.
    let mut trial = doc.clone();
    let (sketch, kept, total, mut dropped, references) = match build(s, &mut trial, unit, true) {
        Ok(built) => {
            *doc = trial;
            built
        }
        Err(e) => {
            let mut built = build(s, doc, unit, false)?;
            // Why an offset stayed linked distances, for the import's message.
            built.3.push(format!("an offset stayed separate curves: {e}"));
            built
        }
    };
    dropped.retain(|d| !d.is_empty());
    let kind = FeatureKind::Sketch { plane: plane_ref, sketch };
    // Fusion names may repeat across components; PureCAD's sketches may not.
    let base = s.name.clone();
    let name = if doc.name_clash(&kind, &base, 0) { solidcraft_doc::copy_name(&base, |n| doc.name_clash(&kind, n, 0)) } else { base };
    let id = doc.add_feature(kind, Some(&name)).map_err(|e| e.to_string())?;
    Ok((kept, total, id, references, dropped))
}

/// The sketch's curves on shared points (an end two curves meet at is one point), and the
/// constraints it keeps → (sketch, constraints kept, constraints read). With `native`, each of
/// Fusion's offsets becomes a PureCAD offset of its source curves ([`native_offset`]), or the
/// build fails so the caller builds again without.
fn build(s: &F3dSketch, doc: &mut Document, unit: &Unit, native: bool) -> Result<(Sketch, usize, usize, Vec<String>, Vec<String>), String> {
    if s.curves.len() > MAX_CURVES {
        return Err(format!("{} curves, more than {MAX_CURVES}", s.curves.len()));
    }
    let mut sk = Sketch::new();
    // Point 0 is the sketch's origin.
    let mut points: HashMap<(i64, i64), usize> = HashMap::from([((0, 0), 0)]);
    let mut point = |sk: &mut Sketch, p: [f64; 2]| -> Result<usize, String> {
        if !(p[0].is_finite() && p[1].is_finite()) {
            return Err("a point that is not a number".into());
        }
        // One micrometre's grid: Fusion stores shared ends as one point, so equal to the bit.
        let key = ((p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64);
        if let Some(i) = points.get(&key) {
            return Ok(*i);
        }
        let i = sk.add_point(Vec2::new(p[0], p[1]), None).map_err(|e| e.to_string())?;
        points.insert(key, i);
        Ok(i)
    };
    let mut plans = if native { offset_plans(s) } else { Vec::new() };
    for plan in &mut plans {
        plan.expression = offset_expression(s, unit);
    }
    let outputs: HashSet<usize> = plans.iter().filter(|p| !p.lines).flat_map(|p| p.outputs.iter().copied()).collect();
    let mut curve_of: Vec<usize> = Vec::with_capacity(s.curves.len());
    for (index, c) in s.curves.iter().enumerate() {
        // An offset's output comes from the offset itself.
        if outputs.contains(&index) {
            curve_of.push(usize::MAX);
            continue;
        }
        let kind = match c.shape {
            Shape::Line { a, b } => CurveKind::Line { a: point(&mut sk, a)?, b: point(&mut sk, b)? },
            Shape::Circle { c, r } => CurveKind::Circle { c: point(&mut sk, c)?, r },
            Shape::Arc { c, a, b } => CurveKind::Arc { c: point(&mut sk, c)?, a: point(&mut sk, a)?, b: point(&mut sk, b)? },
        };
        let i = sk.add_curve(kind, None).map_err(|e| e.to_string())?;
        if let Some(curve) = sk.curves.get_mut(i) {
            curve.construction = c.construction;
        }
        curve_of.push(i);
    }

    for plan in &plans {
        if plan.lines {
            polygon_offset(&mut sk, doc, plan, &curve_of, unit)?;
        } else {
            native_offset(&mut sk, doc, s, plan, &mut curve_of, unit)?;
        }
    }

    // The curves projected from the model, by id.
    let references: Vec<String> = s
        .curves
        .iter()
        .zip(&curve_of)
        .filter(|(c, i)| c.reference && **i != usize::MAX)
        .filter_map(|(_, i)| sk.curves.get(*i).map(|c| c.id.clone()))
        .collect();

    // Constraints: the first of each one's readings that the sketch keeps.
    let geometry = sk.clone();
    let mut dof = solidcraft_doc::sketch::solve(&mut sk.clone()).dof;
    let mut kept = 0;
    let mut total = 0;
    let mut dropped: Vec<String> = Vec::new();
    for (ki, k) in s.constraints.iter().enumerate().take(MAX_CONSTRAINTS) {
        // An offset made a PureCAD offset, with its distance: kept.
        if plans.iter().any(|p| p.constraint == ki) {
            total += 1;
            kept += 1;
            continue;
        }
        if !plans.is_empty() && k.kind == "SketchOffsetCurvesDimension" {
            continue;
        }
        let mut held = Vec::with_capacity(k.entities.len());
        let before = sk.points.len();
        for e in &k.entities {
            held.push(match *e {
                Entity::Point(p) => Held::Point(point(&mut sk, p)?),
                Entity::Curve(i) => curve_of.get(i).filter(|c| **c != usize::MAX).map_or(Held::Other, |c| Held::Curve(*c)),
                Entity::Other => Held::Other,
            });
        }
        // A point the constraint brought (a sketch point on no curve) adds two freedoms.
        if sk.points.len() > before {
            dof = solidcraft_doc::sketch::solve(&mut sk.clone()).dof;
        }
        // Fusion's offset: one constraint over the curves and their offsets, and a dimension
        // ([`offset`] holds both).
        if k.kind == "SketchOffsetCurvesDimension" {
            continue;
        }
        if k.kind == "OffsetConstraint" {
            total += 1;
            if offset(&mut sk, doc, &held, &mut dof, &geometry, unit)? {
                kept += 1;
            }
            continue;
        }
        if !k.driving {
            // Temporary while the reader is new: a driven dimension is not brought in; named.
            let what: String = held
                .iter()
                .map(|h| match h {
                    Held::Point(_) => 'P',
                    Held::Curve(_) => 'C',
                    Held::Other => '?',
                })
                .collect();
            dropped.push(format!("driven {} {what}", k.kind.trim_start_matches("Sketch").trim_end_matches("Dimension")));
            continue;
        }
        let readings = readings(k, &held, &sk);
        let Some(readings) = readings else { continue };
        total += 1;
        let tried = readings.len();
        let mut done = false;
        let mut why = String::new();
        let expr = unit.fusion(k.expression.as_deref());
        for candidate in readings {
            if let Some((d, _)) = try_add_with(&mut sk, doc, candidate, dof, &geometry, expr.clone(), &mut why, unit)? {
                dof = d;
                kept += 1;
                done = true;
                break;
            }
        }
        if !done {
            // Temporary while the reader is new: what was dropped, for the sketch's name.
            let what: String = held
                .iter()
                .map(|h| match h {
                    Held::Point(_) => 'P',
                    Held::Curve(_) => 'C',
                    Held::Other => '?',
                })
                .collect();
            let kind = k.kind.trim_start_matches("Sketch").trim_end_matches("Constraint").trim_end_matches("Dimension");
            let o = k.orientation.as_deref().map_or("", |o| {
                if o.starts_with('H') {
                    " h"
                } else if o.starts_with('V') {
                    " v"
                } else {
                    " a"
                }
            });
            // Where its points are (inches), and a curve's ends.
            let inch = |p: usize| sk.points.get(p).map_or(String::from("?"), |pt| format!("({:.2},{:.2})", pt.pos.x / 25.4, pt.pos.y / 25.4));
            let at: Vec<String> = held
                .iter()
                .map(|h| match *h {
                    Held::Point(p) => inch(p),
                    Held::Curve(c) => match sk.curves.get(c).map(|c| &c.kind) {
                        Some(CurveKind::Line { a, b }) => format!("{}-{}", inch(*a), inch(*b)),
                        _ => "curve".into(),
                    },
                    Held::Other => "?".into(),
                })
                .collect();
            dropped.push(format!("{kind} {what}{o} {tried} {why} {}", at.join(" ")));
        }
    }
    Ok((sk, kept, total, dropped, references))
}

/// A constraint's entity in the sketch being built.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Point(usize),
    Curve(usize),
    Other,
}

/// The PureCAD constraints a Fusion constraint may be, the likeliest first; `None` for one that
/// needs nothing (two ends already one point) or that PureCAD has no constraint for, `Some` of
/// an empty list for one whose entities were not all read (counted as not kept).
fn readings(k: &Constraint, held: &[Held], sk: &Sketch) -> Option<Vec<ConstraintKind>> {
    use ConstraintKind as K;
    use Held::{Curve as C, Point as P};
    let pos = |p: usize| sk.points.get(p).map(|pt| pt.pos);
    let line = |l: usize| match sk.curves.get(l).map(|c| &c.kind) {
        Some(CurveKind::Line { a, b }) => Some((*a, *b)),
        _ => None,
    };
    let dir = |l: usize| -> Option<Vec2> {
        let (a, b) = line(l)?;
        let (pa, pb) = (pos(a)?, pos(b)?);
        Some(Vec2::new(pb.x - pa.x, pb.y - pa.y))
    };
    let radius = |c: usize| -> Option<f64> {
        match sk.curves.get(c).map(|c| &c.kind) {
            Some(CurveKind::Circle { r, .. }) => Some(*r),
            Some(CurveKind::Arc { c, a, .. }) => Some(pos(*a)?.dist(pos(*c)?)),
            _ => None,
        }
    };
    let point_line = |p: usize, l: usize| -> Option<f64> {
        let (a, _) = line(l)?;
        let (d, pa, pp) = (dir(l)?, pos(a)?, pos(p)?);
        let len = (d.x * d.x + d.y * d.y).sqrt();
        (len > 1e-12).then(|| ((pp.x - pa.x) * d.y - (pp.y - pa.y) * d.x).abs() / len)
    };
    let all = |v: Option<Vec<ConstraintKind>>| Some(v.unwrap_or_default());
    let kind = k.kind.as_str();
    match (kind, held) {
        ("CoincidentConstraint", [P(p), P(q)]) => (p != q).then(|| vec![K::Coincident { p: *p, q: *q }]),
        ("CoincidentConstraint", [P(p), C(c)] | [C(c), P(p)]) => Some(vec![K::PointOnCurve { p: *p, c: *c }]),
        ("HorizontalConstraint", [C(l)]) => Some(vec![K::Horizontal { l: *l }]),
        ("VerticalConstraint", [C(l)]) => Some(vec![K::Vertical { l: *l }]),
        ("HorizontalPointsConstraint", [P(p), P(q)]) => Some(vec![K::HorizontalPoints { p: *p, q: *q }]),
        ("VerticalPointsConstraint", [P(p), P(q)]) => Some(vec![K::VerticalPoints { p: *p, q: *q }]),
        ("ParallelConstraint", [C(a), C(b)]) => Some(vec![K::Parallel { a: *a, b: *b }]),
        ("PerpendicularConstraint", [C(a), C(b)]) => Some(vec![K::Perpendicular { a: *a, b: *b }]),
        ("CollinearConstraint", [C(a), C(b)]) => Some(vec![K::Collinear { a: *a, b: *b }]),
        ("TangentConstraint", [C(a), C(b)]) => Some(vec![K::Tangent { a: *a, b: *b }]),
        ("EqualConstraint", [C(a), C(b)]) => Some(vec![K::Equal { a: *a, b: *b }]),
        ("ConcentricConstraint", [C(a), C(b)]) => Some(vec![K::Concentric { a: *a, b: *b }]),
        ("MidPointConstraint", [P(p), C(l)] | [C(l), P(p)]) => Some(vec![K::Midpoint { p: *p, l: *l }]),
        ("SymmetryConstraint", [P(p), P(q), C(l)]) => Some(vec![K::Symmetric { p: *p, q: *q, l: *l }]),
        ("SymmetryConstraint", [C(a), C(b), C(l)]) => Some(vec![K::SymmetricLines { a: *a, b: *b, l: *l }]),
        ("SketchLinearDimension", [P(p), P(q)]) => all((|| {
            let (a, b) = (pos(*p)?, pos(*q)?);
            Some(match k.orientation.as_deref() {
                Some("HorizontalDimensionOrientation") => {
                    vec![K::DistanceX { p: *p, q: *q, value: b.x - a.x }, K::DistanceX { p: *q, q: *p, value: a.x - b.x }]
                }
                Some("VerticalDimensionOrientation") => {
                    vec![K::DistanceY { p: *p, q: *q, value: b.y - a.y }, K::DistanceY { p: *q, q: *p, value: a.y - b.y }]
                }
                // Aligned, or no orientation stored: the distance, or, between points level with
                // (or above) each other, the horizontal (vertical) distance Fusion shows.
                _ => {
                    let mut v = vec![K::Distance { p: *p, q: *q, value: a.dist(b) }];
                    if (b.y - a.y).abs() < KEPT {
                        v.push(K::DistanceX { p: *p, q: *q, value: b.x - a.x });
                        v.push(K::DistanceX { p: *q, q: *p, value: a.x - b.x });
                    }
                    if (b.x - a.x).abs() < KEPT {
                        v.push(K::DistanceY { p: *p, q: *q, value: b.y - a.y });
                        v.push(K::DistanceY { p: *q, q: *p, value: a.y - b.y });
                    }
                    v
                }
            })
        })()),
        ("SketchOffsetDimension", [C(a), C(b)]) => all((|| {
            let (pa, _) = line(*a)?;
            let (pb, _) = line(*b)?;
            Some(vec![
                K::PointLineDistance { p: pa, l: *b, value: point_line(pa, *b)? },
                K::PointLineDistance { p: pb, l: *a, value: point_line(pb, *a)? },
            ])
        })()),
        ("SketchOffsetDimension", [P(p), C(l)] | [C(l), P(p)]) => {
            all(point_line(*p, *l).map(|value| vec![K::PointLineDistance { p: *p, l: *l, value }]))
        }
        ("SketchLinearDimension" | "UntypedDimension", [C(l)]) => all((|| {
            let d = dir(*l)?;
            Some(vec![K::Length { l: *l, value: (d.x * d.x + d.y * d.y).sqrt() }])
        })()),
        ("SketchRadialDimension", [C(c)]) => all(radius(*c).map(|value| vec![K::Radius { c: *c, value }])),
        ("SketchDiameterDimension", [C(c)]) => all(radius(*c).map(|r| vec![K::Diameter { c: *c, value: 2.0 * r }])),
        ("SketchAngularDimension", [C(a), C(b)]) => all((|| {
            let (da, db) = (dir(*a)?, dir(*b)?);
            let turn = da.angle_between(db);
            let other = std::f64::consts::PI - turn;
            Some([turn, other].into_iter().flat_map(|value| [false, true].map(|flip| K::Angle { a: *a, b: *b, value, flip })).collect())
        })()),
        // A constraint whose entities were not all read: counted, not kept.
        (_, held) if held.contains(&Held::Other) => Some(Vec::new()),
        _ if kind.ends_with("Dimension") || kind.ends_with("Constraint") => Some(Vec::new()),
        _ => None,
    }
}

/// Fusion's offset of curves: each offset line parallel to the line it was offset from, at one
/// distance, which every pair shares (the first pair's parameter; the others are that parameter),
/// so changing it moves all of them, as in Fusion. Lines only (an offset arc or circle is left
/// as drawn) → whether a distance was kept.
fn offset(sk: &mut Sketch, doc: &mut Document, held: &[Held], dof: &mut usize, geometry: &Sketch, unit: &Unit) -> Result<bool, String> {
    let pos = |sk: &Sketch, p: usize| sk.points.get(p).map(|pt| pt.pos);
    let line = |sk: &Sketch, l: usize| match sk.curves.get(l).map(|c| &c.kind) {
        Some(CurveKind::Line { a, b }) => Some((*a, *b)),
        _ => None,
    };
    let lines: Vec<usize> =
        held.iter().filter_map(|h| if let Held::Curve(c) = h { Some(*c) } else { None }).filter(|c| line(sk, *c).is_some()).collect();
    // The distance from line `a`'s first point to line `b`, when the two are parallel.
    let apart = |sk: &Sketch, a: usize, b: usize| -> Option<(usize, f64)> {
        let (a0, a1) = line(sk, a)?;
        let (b0, b1) = line(sk, b)?;
        let (pa0, pa1, pb0, pb1) = (pos(sk, a0)?, pos(sk, a1)?, pos(sk, b0)?, pos(sk, b1)?);
        let (da, db) = (Vec2::new(pa1.x - pa0.x, pa1.y - pa0.y), Vec2::new(pb1.x - pb0.x, pb1.y - pb0.y));
        let (la, lb) = ((da.x * da.x + da.y * da.y).sqrt(), (db.x * db.x + db.y * db.y).sqrt());
        if la < 1e-9 || lb < 1e-9 || (da.x * db.y - da.y * db.x).abs() > 1e-9 * la * lb {
            return None;
        }
        let d = ((pa0.x - pb0.x) * db.y - (pa0.y - pb0.y) * db.x).abs() / lb;
        (d > KEPT).then_some((a0, d))
    };
    let mut pairs: Vec<(usize, usize, usize, f64)> = Vec::new();
    for (i, &a) in lines.iter().enumerate() {
        for &b in &lines[i + 1..] {
            if let Some((p, d)) = apart(sk, a, b) {
                pairs.push((a, b, p, d));
            }
        }
    }
    // The offset is the nearest distance between them; farther parallel pairs are across it.
    let Some(d) = pairs.iter().map(|p| p.3).reduce(f64::min) else { return Ok(false) };
    let mut shared: Option<String> = None;
    for (a, b, p, gap) in pairs {
        if (gap - d).abs() > KEPT {
            continue;
        }
        let mut why = String::new();
        if let Some((left, _)) = try_add_with(sk, doc, ConstraintKind::Parallel { a, b }, *dof, geometry, None, &mut why, unit)? {
            *dof = left;
        }
        let expr = shared.clone().unwrap_or_else(|| unit.length(d));
        if let Some((left, param)) =
            try_add_with(sk, doc, ConstraintKind::PointLineDistance { p, l: b, value: d }, *dof, geometry, Some(expr), &mut why, unit)?
        {
            *dof = left;
            if shared.is_none() {
                shared = param;
            }
        }
    }
    Ok(shared.is_some())
}

/// [`try_add`], with a dimension's parameter written as `expr` (another parameter's name, say)
/// instead of its value → the degrees of freedom left and the dimension's parameter.
fn try_add_with(
    sk: &mut Sketch,
    doc: &mut Document,
    k: ConstraintKind,
    dof: usize,
    geometry: &Sketch,
    expr: Option<String>,
    why: &mut String,
    unit: &Unit,
) -> Result<Option<(usize, Option<String>)>, String> {
    if k.value().is_some_and(|v| !v.is_finite()) {
        return Ok(None);
    }
    let param = match k.value() {
        Some(v) => {
            let (e, kind) = if k.is_angle() { (format!("{} deg", round(v.to_degrees())), "deg") } else { (unit.length(v), "mm") };
            // Another expression (a parameter's name, Fusion's `width / 2`) only where it gives
            // the value: else the value.
            let given = expr.and_then(|x| model_param_valued(doc, &x, kind, v));
            match given {
                Some(name) => Some(name),
                None => Some(doc.new_model_param(&e, kind).map_err(|e| e.to_string())?),
            }
        }
        None => None,
    };
    let undo = |doc: &mut Document, param: &Option<String>| {
        if let Some(p) = param {
            let _ = doc.remove_param(p);
        }
    };
    let mut trial = sk.clone();
    if trial.add_constraint(k, param.clone()).is_err() {
        undo(doc, &param);
        *why = "refused".into();
        return Ok(None);
    }
    let rep = solidcraft_doc::sketch::solve(&mut trial);
    let most = trial.points.iter().zip(&geometry.points).map(|(a, b)| a.pos.dist(b.pos)).fold(0.0, f64::max);
    let moved = most > KEPT;
    // Temporary while the reader is new: why the last reading was not kept, for the report.
    *why = if !rep.ok() {
        "unsolved".into()
    } else if rep.dof >= dof {
        "redundant".into()
    } else {
        format!("moved {most:.1e}")
    };
    if rep.ok() && rep.dof < dof && !moved {
        *sk = trial;
        return Ok(Some((rep.dof, param)));
    }
    undo(doc, &param);
    Ok(None)
}

/// A model parameter written as `expr`, when it parses and gives `value` (mm or radians) → its
/// name; else none is left behind.
pub(crate) fn model_param_valued(doc: &mut Document, expr: &str, kind: &str, value: f64) -> Option<String> {
    model_param_exact(doc, expr, kind, value).or_else(|| {
        // An inward offset is `-border` in Fusion and a distance with a side here: the
        // expression without its sign, when that gives the distance.
        let unsigned = expr.trim().strip_prefix('-')?.trim();
        model_param_exact(doc, unsigned, kind, value)
    })
}

fn model_param_exact(doc: &mut Document, expr: &str, kind: &str, value: f64) -> Option<String> {
    if expr.trim().is_empty() {
        return None;
    }
    let name = doc.new_model_param(expr, kind).ok()?;
    let got = doc.param_values().0.get(&name).map(|v| v.v);
    if got.is_some_and(|g| (g - value).abs() <= 1e-6 * value.abs().max(1.0)) {
        return Some(name);
    }
    let _ = doc.remove_param(&name);
    None
}

/// A value as a parameter's expression writes it: to the nanometre (or nano-degree).
fn round(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

/// One of Fusion's offsets: its constraint, the curves it was made from and the curves it made
/// (indices of the Fusion sketch's curves).
struct OffsetPlan {
    constraint: usize,
    sources: Vec<usize>,
    outputs: Vec<usize>,
    /// Every curve a line: Fusion's output lines are kept and become the offset's
    /// ([`polygon_offset`]); otherwise the offset makes its own curves ([`native_offset`]).
    lines: bool,
    /// The offset distance's expression as typed in Fusion, when it uses a user parameter.
    expression: Option<String>,
}

/// The expression of the sketch's offset distance as typed in Fusion (`border`), when it uses a
/// user parameter: the first offset dimension's.
fn offset_expression(s: &F3dSketch, unit: &Unit) -> Option<String> {
    s.constraints.iter().filter(|k| k.kind == "SketchOffsetCurvesDimension").find_map(|k| unit.fusion(k.expression.as_deref()))
}

/// Fusion's offsets, each split into its sources and its outputs: the offset's curves fall into
/// connected loops (curves that share ends), and the source is the loop the sketch's other
/// constraints and dimensions hold most (an output carries the offset, and at most a few
/// constraints such as a midpoint on it).
fn offset_plans(s: &F3dSketch) -> Vec<OffsetPlan> {
    let offsetting = |k: &Constraint| k.kind == "OffsetConstraint" || k.kind == "SketchOffsetCurvesDimension";
    let curves_of =
        |k: &Constraint| -> Vec<usize> { k.entities.iter().filter_map(|e| if let Entity::Curve(c) = e { Some(*c) } else { None }).collect() };
    let mut uses: HashMap<usize, usize> = HashMap::new();
    for c in s.constraints.iter().filter(|k| !offsetting(k)).flat_map(curves_of) {
        *uses.entry(c).or_default() += 1;
    }
    let ends = |c: usize| -> Option<[[f64; 2]; 2]> {
        match s.curves.get(c)?.shape {
            Shape::Line { a, b } | Shape::Arc { a, b, .. } => Some([a, b]),
            Shape::Circle { .. } => None,
        }
    };
    let meet = |p: [f64; 2], q: [f64; 2]| Vec2::new(p[0], p[1]).dist(Vec2::new(q[0], q[1])) < KEPT;
    s.constraints
        .iter()
        .enumerate()
        .filter(|(_, k)| k.kind == "OffsetConstraint")
        .filter_map(|(i, k)| {
            // The loops: grown from each curve not yet placed, through shared ends.
            let curves = curves_of(k);
            let mut loops: Vec<Vec<usize>> = Vec::new();
            let mut placed: HashSet<usize> = HashSet::new();
            for &c in &curves {
                if !placed.insert(c) {
                    continue;
                }
                let mut group = vec![c];
                let mut grew = true;
                while grew {
                    grew = false;
                    for &d in &curves {
                        if placed.contains(&d) {
                            continue;
                        }
                        let touches = group.iter().any(|g| match (ends(*g), ends(d)) {
                            (Some(x), Some(y)) => x.iter().any(|p| y.iter().any(|q| meet(*p, *q))),
                            _ => false,
                        });
                        if touches {
                            placed.insert(d);
                            group.push(d);
                            grew = true;
                        }
                    }
                }
                loops.push(group);
            }
            if loops.len() != 2 {
                return None;
            }
            let held = |l: &Vec<usize>| l.iter().map(|c| uses.get(c).copied().unwrap_or(0)).sum::<usize>();
            let (a, b) = (loops.swap_remove(0), loops.swap_remove(0));
            let (sources, outputs) = if held(&a) >= held(&b) { (a, b) } else { (b, a) };
            let lines = curves.iter().all(|c| matches!(s.curves.get(*c).map(|c| c.shape), Some(Shape::Line { .. })));
            Some(OffsetPlan { constraint: i, sources, outputs, lines, expression: None })
        })
        .collect()
}

/// The ends of a line or an arc of the sketch.
fn ends(sk: &Sketch, c: usize) -> Option<(usize, usize)> {
    match sk.curves.get(c).map(|c| &c.kind) {
        Some(CurveKind::Line { a, b } | CurveKind::Arc { a, b, .. }) => Some((*a, *b)),
        _ => None,
    }
}

/// A PureCAD offset of the plan's source loop that lands on Fusion's output curves, with one
/// driving distance, as the sketch's Offset makes; each Fusion output curve maps to the offset's
/// curve on it. An error where it does not fit (an open or non-convex chain, another shape).
fn native_offset(sk: &mut Sketch, doc: &mut Document, s: &F3dSketch, plan: &OffsetPlan, curve_of: &mut [usize], unit: &Unit) -> Result<(), String> {
    // The source loop, walked: each curve with whether it runs from its start.
    let pool: Vec<usize> = plan.sources.iter().filter_map(|i| curve_of.get(*i).copied()).filter(|c| *c != usize::MAX).collect();
    let first = *pool.first().ok_or("no source curves")?;
    let (start, mut end) = ends(sk, first).ok_or("a source that is not a line or an arc")?;
    let mut order = vec![(first, true)];
    let mut used: HashSet<usize> = HashSet::from([first]);
    while end != start {
        let next = pool.iter().filter(|c| !used.contains(*c)).find_map(|&c| {
            let (a, b) = ends(sk, c)?;
            if a == end {
                Some((c, true, b))
            } else if b == end {
                Some((c, false, a))
            } else {
                None
            }
        });
        let (c, forward, to) = next.ok_or("the source curves do not close a loop")?;
        order.push((c, forward));
        used.insert(c);
        end = to;
    }
    if used.len() != pool.len() {
        return Err("the source curves are more than one loop".into());
    }
    let sources: Vec<(String, bool)> =
        order.iter().map(|(c, f)| sk.curves.get(*c).map(|cu| (cu.id.clone(), *f))).collect::<Option<_>>().ok_or("a source curve vanished")?;
    // Fusion's output curves' ends, and the distance: an output end's distance to the nearest
    // source line.
    let output_ends: Vec<[f64; 2]> = plan
        .outputs
        .iter()
        .filter_map(|o| s.curves.get(*o))
        .flat_map(|c| match c.shape {
            Shape::Line { a, b } | Shape::Arc { a, b, .. } => vec![a, b],
            Shape::Circle { .. } => vec![],
        })
        .collect();
    let first_end = *output_ends.first().ok_or("an offset of circles")?;
    let distance = order
        .iter()
        .filter_map(|(c, _)| {
            let (a, b) = ends(sk, *c)?;
            let (pa, pb) = (sk.point(a)?, sk.point(b)?);
            let (dx, dy) = (pb.x - pa.x, pb.y - pa.y);
            let len = (dx * dx + dy * dy).sqrt();
            (len > 1e-9).then(|| ((first_end[0] - pa.x) * dy - (first_end[1] - pa.y) * dx).abs() / len)
        })
        .reduce(f64::min)
        .filter(|d| *d > KEPT)
        .ok_or("no offset distance")?;
    let on = |p: [f64; 2], q: Vec2| Vec2::new(p[0], p[1]).dist(q) < KEPT * 10.0;
    for d in [distance, -distance] {
        let mut trial = sk.clone();
        let Ok(created) = trial.add_convex_offset(sources.clone(), d) else { continue };
        let made: Vec<usize> = created.curves.iter().filter_map(|id| trial.curve_index(id)).collect();
        let made_points: Vec<Vec2> = made.iter().filter_map(|c| ends(&trial, *c)).flat_map(|(a, b)| [a, b]).filter_map(|p| trial.point(p)).collect();
        if !output_ends.iter().all(|p| made_points.iter().any(|q| on(*p, *q))) {
            continue;
        }
        // Each Fusion output curve: the offset's curve with the same ends.
        for o in &plan.outputs {
            let Some(Shape::Line { a, b } | Shape::Arc { a, b, .. }) = s.curves.get(*o).map(|c| c.shape) else { continue };
            let found = made.iter().copied().find(|c| {
                ends(&trial, *c)
                    .and_then(|(x, y)| Some((trial.point(x)?, trial.point(y)?)))
                    .is_some_and(|(x, y)| (on(a, x) && on(b, y)) || (on(a, y) && on(b, x)))
            });
            if let (Some(slot), Some(c)) = (curve_of.get_mut(*o), found) {
                *slot = c;
            }
        }
        let output = created.curves.first().cloned().ok_or("the offset made no curves")?;
        let param = match model_param_valued(doc, &offset_expression(s, unit).unwrap_or_default(), "mm", distance) {
            Some(p) => p,
            None => doc.new_model_param(&unit.length(distance), "mm").map_err(|e| e.to_string())?,
        };
        trial
            .add_constraint(ConstraintKind::OffsetDistance { output, value: distance, reverse: d < 0.0 }, Some(param.clone()))
            .map_err(|e| e.to_string())?;
        let before = trial.clone();
        let rep = solidcraft_doc::sketch::solve(&mut trial);
        let moved = trial.points.iter().zip(&before.points).any(|(a, b)| a.pos.dist(b.pos) > KEPT);
        if !rep.ok() || moved {
            let _ = doc.remove_param(&param);
            return Err("the offset does not solve where Fusion has it".into());
        }
        *sk = trial;
        return Ok(());
    }
    Err("no offset of the sources lands on Fusion's".into())
}

/// Fusion's offset of a loop of lines as a PureCAD offset of it, as the sketch's Offset makes one
/// with sharp corners: each of Fusion's output lines parallel to its source line, all of them one
/// offset chain at one driving distance. An error where the lines do not pair up at one distance
/// on one side.
fn polygon_offset(sk: &mut Sketch, doc: &mut Document, plan: &OffsetPlan, curve_of: &[usize], unit: &Unit) -> Result<(), String> {
    let at = |list: &[usize]| -> Vec<usize> { list.iter().filter_map(|i| curve_of.get(*i).copied()).filter(|c| *c != usize::MAX).collect() };
    let order = walk(sk, &at(&plan.sources))?;
    let mut free: Vec<usize> = at(&plan.outputs);
    if free.len() != order.len() {
        return Err("the offset's lines do not pair up with its sources".into());
    }
    // Each source, walked, and its output: the parallel line beside it; the side (left of the
    // walk, positive) and distance must be the same for all.
    let mut pairs: Vec<(usize, bool, usize)> = Vec::new();
    let mut signed: Option<f64> = None;
    for &(c, forward) in &order {
        let (a, b) = ends(sk, c).ok_or("a source that is not a line")?;
        let (pa, pb) = if forward { (sk.point(a), sk.point(b)) } else { (sk.point(b), sk.point(a)) };
        let (pa, pb) = (pa.ok_or("a missing point")?, pb.ok_or("a missing point")?);
        let (dx, dy) = (pb.x - pa.x, pb.y - pa.y);
        let len = Vec2::new(dx, dy).len();
        if len < 1e-9 {
            return Err("a source line of no length".into());
        }
        let found = free.iter().enumerate().find_map(|(k, &o)| {
            let (oa, ob) = ends(sk, o)?;
            let (qa, qb) = (sk.point(oa)?, sk.point(ob)?);
            let (ex, ey) = (qb.x - qa.x, qb.y - qa.y);
            let parallel = (dx * ey - dy * ex).abs() <= 1e-9 * len * Vec2::new(ex, ey).len();
            // Left of the walk is positive.
            let side = (dx * (qa.y - pa.y) - dy * (qa.x - pa.x)) / len;
            (parallel && side.abs() > KEPT && signed.is_none_or(|d| (d - side).abs() < KEPT)).then_some((k, side))
        });
        let (k, side) = found.ok_or("an offset line without its source beside it")?;
        signed.get_or_insert(side);
        pairs.push((c, forward, free.remove(k)));
    }
    let d = signed.ok_or("no offset distance")?;
    let id = |sk: &Sketch, c: usize| sk.curves.get(c).map(|cu| cu.id.clone());
    let sources: Vec<(String, bool)> = pairs.iter().map(|(c, f, _)| id(sk, *c).map(|i| (i, *f))).collect::<Option<_>>().ok_or("a curve vanished")?;
    let outputs: Vec<String> = pairs.iter().map(|(_, _, o)| id(sk, *o)).collect::<Option<_>>().ok_or("a curve vanished")?;
    let before = sk.clone();
    let mut trial = sk.clone();
    for (c, _, o) in &pairs {
        trial.add_constraint(ConstraintKind::Parallel { a: *c, b: *o }, None).map_err(|e| e.to_string())?;
    }
    trial.offsets.push(solidcraft_doc::sketch::OffsetChain {
        sources,
        outputs: outputs.clone(),
        distance: d,
        closed: true,
        free_ends: false,
        topology: None,
    });
    trial.refresh_offsets().map_err(|e| e.to_string())?;
    let output = outputs.first().cloned().ok_or("the offset has no lines")?;
    let param = match model_param_valued(doc, &plan.expression.clone().unwrap_or_default(), "mm", d.abs()) {
        Some(p) => p,
        None => doc.new_model_param(&unit.length(d.abs()), "mm").map_err(|e| e.to_string())?,
    };
    trial
        .add_constraint(ConstraintKind::OffsetDistance { output, value: d.abs(), reverse: d < 0.0 }, Some(param.clone()))
        .map_err(|e| e.to_string())?;
    let rep = solidcraft_doc::sketch::solve(&mut trial);
    let moved = trial.points.iter().zip(&before.points).any(|(a, b)| a.pos.dist(b.pos) > KEPT);
    if !rep.ok() || moved {
        let _ = doc.remove_param(&param);
        return Err(format!("the offset does not solve where Fusion has it ({})", if rep.ok() { "it moves the lines" } else { "unsolved" }));
    }
    *sk = trial;
    Ok(())
}

/// A closed loop of the sketch's lines and arcs, walked: each curve with whether it runs from
/// its start.
fn walk(sk: &Sketch, pool: &[usize]) -> Result<Vec<(usize, bool)>, String> {
    let first = *pool.first().ok_or("no source curves")?;
    let (start, mut end) = ends(sk, first).ok_or("a source that is not a line or an arc")?;
    let mut order = vec![(first, true)];
    let mut used: HashSet<usize> = HashSet::from([first]);
    while end != start {
        let next = pool.iter().filter(|c| !used.contains(*c)).find_map(|&c| {
            let (a, b) = ends(sk, c)?;
            if a == end {
                Some((c, true, b))
            } else if b == end {
                Some((c, false, a))
            } else {
                None
            }
        });
        let (c, forward, to) = next.ok_or("the source curves do not close a loop")?;
        order.push((c, forward));
        used.insert(c);
        end = to;
    }
    if used.len() != pool.len() {
        return Err("the source curves are more than one loop".into());
    }
    Ok(order)
}
