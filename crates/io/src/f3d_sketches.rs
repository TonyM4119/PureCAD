//! A Fusion design's sketches as PureCAD sketch features ([`solidcraft_f3d::sketch`]): each on its
//! plane, with Fusion's lines, arcs and circles, construction curves as construction. They come in
//! beside the design's bodies, as a FreeCAD file's sketches do ([`crate::native_cad_sketches`]).

use std::collections::HashMap;

use solidcraft_doc::sketch::{CurveKind, Sketch};
use solidcraft_doc::{Document, FeatureKind, PlaneRef};
use solidcraft_f3d::sketch::{Shape, Sketch as F3dSketch};
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Vec2, Vec3};

use crate::NativeDesign;

/// Sketches read at most, and curves at most in one sketch.
const MAX_SKETCHES: usize = 2000;
const MAX_CURVES: usize = 20_000;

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
            Ok(()) => {}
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

fn add(doc: &mut Document, s: &F3dSketch) -> Result<(), String> {
    let v = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    let (origin, x, y) = (v(s.origin), v(s.x), v(s.y));
    let plane = Plane::new(origin, x, y).ok_or("a degenerate plane")?;
    let near = |a: Vec3, b: Vec3| (a - b).len() < 1e-9;
    let plane_ref = if near(plane.origin, Plane::XY.origin) && near(plane.x, Plane::XY.x) && near(plane.y, Plane::XY.y) {
        PlaneRef::Origin { name: "XY".into() }
    } else {
        PlaneRef::Custom { plane }
    };
    let sketch = build(s)?;
    let kind = FeatureKind::Sketch { plane: plane_ref, sketch };
    // Fusion names may repeat across components; PureCAD's sketches may not.
    let name = if doc.name_clash(&kind, &s.name) { solidcraft_doc::copy_name(&s.name, |n| doc.name_clash(&kind, n)) } else { s.name.clone() };
    doc.add_feature(kind, Some(&name)).map(|_| ()).map_err(|e| e.to_string())
}

/// The sketch's curves on shared points: an end two curves meet at is one point.
fn build(s: &F3dSketch) -> Result<Sketch, String> {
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
    }
    Ok(sk)
}
