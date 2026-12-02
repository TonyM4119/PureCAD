//! A Fusion design's sketches as PureCAD sketch features ([`solidcraft_f3d::sketch`]): each on its
//! plane, with Fusion's lines, arcs and circles, construction curves as construction. They come in
//! beside the design's bodies, as a FreeCAD file's sketches do ([`crate::native_cad_sketches`]).
//!
//! Fusion's constraints and driving dimensions come over where PureCAD has the same one: each is
//! kept only when the sketch still solves with it, loses a degree of freedom and keeps every point
//! where Fusion put it. A dimension's value is measured on the geometry, so it is Fusion's to the
//! precision of the file; its parameter's name and expression are not read yet.

use std::collections::HashMap;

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

/// The sketches of a Fusion design, as a design of sketch features in its root component.
pub fn f3d_sketches(bytes: &[u8], file: &str) -> Result<NativeDesign, String> {
    let name = std::path::Path::new(file).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| file.to_string());
    let read =
        solidcraft_kernel::guard("Fusion sketches", || solidcraft_f3d::read_sketches(bytes, &name).map_err(solidcraft_kernel::KernelError::Invalid))
            .map_err(|e| e.to_string())?;
    let mut doc = Document::new("Fusion");
    let mut warnings = Vec::new();
    for s in read.iter().take(MAX_SKETCHES) {
        if !s.left_out.is_empty() {
            warnings.push(format!("{}: {} curves were left out ({})", s.name, s.left_out.len(), kinds(&s.left_out)));
        }
        match add(&mut doc, s) {
            Ok((kept, total)) if kept < total => warnings.push(format!("{}: {kept} of its {total} constraints and dimensions came over", s.name)),
            Ok(_) => {}
            Err(e) => warnings.push(format!("{}: not imported: {e}", s.name)),
        }
    }
    if read.len() > MAX_SKETCHES {
        warnings.push(format!("only the first {MAX_SKETCHES} of the design's {} sketches were imported", read.len()));
    }
    Ok(NativeDesign { doc, warnings })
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

/// Adds the sketch → (constraints kept, constraints read).
fn add(doc: &mut Document, s: &F3dSketch) -> Result<(usize, usize), String> {
    let v = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    let (origin, x, y) = (v(s.origin), v(s.x), v(s.y));
    let plane = Plane::new(origin, x, y).ok_or("a degenerate plane")?;
    let near = |a: Vec3, b: Vec3| (a - b).len() < 1e-9;
    let plane_ref = if near(plane.origin, Plane::XY.origin) && near(plane.x, Plane::XY.x) && near(plane.y, Plane::XY.y) {
        PlaneRef::Origin { name: "XY".into() }
    } else {
        PlaneRef::Custom { plane }
    };
    let (sketch, kept, total, dropped) = build(s, doc)?;
    let kind = FeatureKind::Sketch { plane: plane_ref, sketch };
    // Fusion names may repeat across components; PureCAD's sketches may not.
    // Temporary while the reader is new: the dropped constraints in the name, for a report.
    let base = if dropped.is_empty() { s.name.clone() } else { format!("{} [dropped {}]", s.name, dropped.join("; ")) };
    let name = if doc.name_clash(&kind, &base) { solidcraft_doc::copy_name(&base, |n| doc.name_clash(&kind, n)) } else { base };
    doc.add_feature(kind, Some(&name)).map_err(|e| e.to_string())?;
    Ok((kept, total))
}

/// The sketch's curves on shared points (an end two curves meet at is one point), and the
/// constraints it keeps → (sketch, constraints kept, constraints read).
fn build(s: &F3dSketch, doc: &mut Document) -> Result<(Sketch, usize, usize, Vec<String>), String> {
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
    let mut curve_of: Vec<usize> = Vec::with_capacity(s.curves.len());
    for c in &s.curves {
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

    // Constraints: the first of each one's readings that the sketch keeps.
    let geometry = sk.clone();
    let mut dof = solidcraft_doc::sketch::solve(&mut sk.clone()).dof;
    let mut kept = 0;
    let mut total = 0;
    let mut dropped: Vec<String> = Vec::new();
    for k in s.constraints.iter().take(MAX_CONSTRAINTS) {
        let mut held = Vec::with_capacity(k.entities.len());
        let before = sk.points.len();
        for e in &k.entities {
            held.push(match *e {
                Entity::Point(p) => Held::Point(point(&mut sk, p)?),
                Entity::Curve(i) => curve_of.get(i).map_or(Held::Other, |c| Held::Curve(*c)),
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
            if offset(&mut sk, doc, &held, &mut dof, &geometry)? {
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
        for candidate in readings {
            if let Some((d, _)) = try_add_with(&mut sk, doc, candidate, dof, &geometry, None, &mut why)? {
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
    Ok((sk, kept, total, dropped))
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
            let turn = (da.x * db.y - da.y * db.x).atan2(da.x * db.x + da.y * db.y).abs();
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
fn offset(sk: &mut Sketch, doc: &mut Document, held: &[Held], dof: &mut usize, geometry: &Sketch) -> Result<bool, String> {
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
        if let Some((left, _)) = try_add_with(sk, doc, ConstraintKind::Parallel { a, b }, *dof, geometry, None, &mut why)? {
            *dof = left;
        }
        let expr = shared.clone().unwrap_or_else(|| format!("{} mm", round(d)));
        if let Some((left, param)) =
            try_add_with(sk, doc, ConstraintKind::PointLineDistance { p, l: b, value: d }, *dof, geometry, Some(expr), &mut why)?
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
) -> Result<Option<(usize, Option<String>)>, String> {
    if k.value().is_some_and(|v| !v.is_finite()) {
        return Ok(None);
    }
    let param = match k.value() {
        Some(v) => {
            let (e, unit) = if k.is_angle() { (format!("{} deg", round(v.to_degrees())), "deg") } else { (format!("{} mm", round(v)), "mm") };
            Some(doc.new_model_param(&expr.unwrap_or(e), unit).map_err(|e| e.to_string())?)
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

/// A value as a parameter's expression writes it: to the nanometre (or nano-degree).
fn round(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}
