// SPDX-License-Identifier: MIT
//! More 3D finishing (PureCAD's CAM roadmap, phase 2), all on the exact
//! drop-cutter of [`super::surface`]:
//!
//! - **Radial:** passes along rays out from a center, back and forth, the
//!   rays as far apart at the outer radius as the stepover; for round and
//!   domed parts.
//! - **Spiral:** one pass round and out from a center, the turns a
//!   stepover apart (an Archimedean spiral), the points close enough that
//!   the chords stay within the tolerance of the spiral.
//! - **Horizontal:** the flat floors only: raster passes where the surface
//!   under the tool is level (within half a degree).
//! - **Steep and Shallow:** waterline levels on the walls steeper than a
//!   threshold angle, raster passes on the areas at most that steep.
//!
//! The tool is dropped grown by the stock to leave and raised by it, and
//! runs at the bottom where nothing is under it, as in raster finishing.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use super::raster::{Point, Probe, RasterOp, raster, runs};
use super::surface::{Surface, SurfaceCutter};
use super::waterline::{WaterlineOp, waterline};
use super::zlevel::{TOLERANCE, check_slope, check_surface_op, travel};
use super::{Depths, Direction, Heights};
use crate::CamError;
use crate::geom::Region;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// A radial or spiral finishing operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoundFinishOp {
    /// The center of the rays or the spiral; the middle of the bodies' box
    /// when none.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// From this far out (mm)...
    #[serde(default)]
    pub inner_radius: f64,
    /// ...to this far; to the corners of the bodies' box when none.
    #[serde(default)]
    pub outer_radius: Option<f64>,
    /// Between rays at the outer radius, or between turns (mm); a tenth of
    /// the tool's diameter when none.
    #[serde(default)]
    pub stepover: Option<f64>,
    /// Cut only where the surface is at most this steep (degrees).
    #[serde(default)]
    pub max_slope: Option<f64>,
    pub top: f64,
    pub bottom: f64,
    pub heights: Heights,
    #[serde(default)]
    pub stock_to_leave: f64,
    pub cutting: Cutting,
    #[serde(default)]
    pub tolerance: Option<f64>,
}

/// What a round finishing needs worked out: the cutter, the center, the
/// radii and the stepover.
struct Round<'a> {
    probe: Probe<'a>,
    center: [f64; 2],
    inner: f64,
    outer: f64,
    stepover: f64,
    tolerance: f64,
}

fn round<'a>(op: &RoundFinishOp, surface: &'a Surface, tool: &Tool) -> Result<Round<'a>, CamError> {
    let cutter = SurfaceCutter::of_tool(tool)?;
    op.cutting.validate().map_err(CamError::new)?;
    op.heights.validate(op.top)?;
    if !(op.bottom.is_finite() && op.bottom <= op.top) {
        return Err(CamError::new("The bottom must be below the top."));
    }
    let tolerance = op.tolerance.unwrap_or(TOLERANCE);
    check_surface_op(surface, tolerance, op.stock_to_leave, op.heights.retract)?;
    check_slope(op.max_slope)?;
    let stepover = op.stepover.unwrap_or(tool.diameter * 0.1);
    if !(stepover.is_finite() && stepover > 0.0 && stepover <= tool.diameter + 1e-9) {
        return Err(CamError::new("The stepover must be more than zero and at most the tool's diameter."));
    }
    let (min, max) = surface.bounds();
    let center = op.center.unwrap_or([(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0]);
    if !(center[0].is_finite() && center[1].is_finite()) {
        return Err(CamError::new("The center must be numbers."));
    }
    let corners = [[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]]];
    let far = corners.iter().map(|c| (c[0] - center[0]).hypot(c[1] - center[1])).fold(0.0, f64::max);
    let outer = op.outer_radius.unwrap_or(far);
    let inner = op.inner_radius;
    if !(inner.is_finite() && inner >= 0.0 && outer.is_finite() && outer > inner) {
        return Err(CamError::new("The outer radius must be more than the inner, which must be zero or more."));
    }
    if (outer - inner) / stepover > 100_000.0 || TAU * outer / stepover > 100_000.0 {
        return Err(CamError::new("The area is too wide for the stepover."));
    }
    let probe = Probe {
        surface,
        cutter: cutter.grown(op.stock_to_leave),
        lift: op.stock_to_leave,
        floor: op.bottom,
        max_slope: op.max_slope,
        tolerance,
        spacing: (cutter.radius / 4.0).clamp(1e-3, 1.0),
    };
    Ok(Round { probe, center, inner, outer, stepover, tolerance })
}

/// Cuts each run of points, going up to the retract height between runs
/// and coming down at the plunge feed.
fn cut_runs(b: &mut PathBuilder, all: Vec<Vec<Point>>, op: &RoundFinishOp) {
    for run in all {
        let Some(start) = run.first() else { continue };
        if b.at().is_none() {
            travel(b, start.xy, op.heights.clearance);
        }
        travel(b, start.xy, op.heights.retract);
        b.line([start.xy[0], start.xy[1], start.z], op.cutting.plunge_feed);
        for p in &run[1..] {
            b.line([p.xy[0], p.xy[1], p.z], op.cutting.feed);
        }
    }
}

fn finish_path(b: PathBuilder, op: &RoundFinishOp, what: &str) -> Result<Toolpath, CamError> {
    let mut b = b;
    let Some(end) = b.at() else {
        return Err(CamError::new(format!("The {what} has nothing to cut.")));
    };
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

/// The toolpath of a radial finishing.
pub fn radial(op: &RoundFinishOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    let r = round(op, surface, tool)?;
    // As many rays as keep them a stepover apart at the outer radius, an
    // even number so that the passes go out and in by turns.
    let mut n = ((TAU * r.outer / r.stepover) - 1e-9).ceil().max(4.0) as usize;
    n += n % 2;
    let mut b = PathBuilder::new();
    for k in 0..n {
        let a = TAU * k as f64 / n as f64;
        let (s, c) = a.sin_cos();
        let near = [r.center[0] + r.inner * c, r.center[1] + r.inner * s];
        let far = [r.center[0] + r.outer * c, r.center[1] + r.outer * s];
        let (from, to) = if k % 2 == 0 { (near, far) } else { (far, near) };
        cut_runs(&mut b, runs(&r.probe.profile(from, to), r.tolerance), op);
    }
    finish_path(b, op, "radial finishing")
}

/// The toolpath of a spiral finishing.
pub fn spiral(op: &RoundFinishOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    let r = round(op, surface, tool)?;
    // The spiral r = inner + stepover * angle / 2 pi; its points at most the
    // probe's spacing apart along it, and close enough in angle that a chord
    // sags at most the tolerance at the outer radius.
    let turns = (r.outer - r.inner) / r.stepover;
    let sag_step = 2.0 * (1.0 - r.tolerance / r.outer).clamp(-1.0, 1.0).acos();
    let mut points: Vec<Point> = Vec::new();
    let mut angle = 0.0f64;
    let end = turns * TAU;
    let mut along = 0.0;
    let mut prev: Option<[f64; 2]> = None;
    while angle <= end + 1e-12 {
        let radius = r.inner + r.stepover * angle / TAU;
        let xy = [r.center[0] + radius * angle.cos(), r.center[1] + radius * angle.sin()];
        if let Some(p) = prev {
            along += (xy[0] - p[0]).hypot(xy[1] - p[1]);
        }
        prev = Some(xy);
        points.push(r.probe.at(xy, along));
        let by_length = r.probe.spacing / radius.max(r.probe.spacing);
        let step = by_length.min(sag_step).clamp(1e-4, PI / 8.0);
        if angle >= end {
            break;
        }
        angle = (angle + step).min(end);
    }
    // The stretches cut, all their points kept (the spiral curves).
    let mut all = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for p in points {
        if p.keep {
            run.push(p);
        } else if run.len() >= 2 {
            all.push(std::mem::take(&mut run));
        } else {
            run.clear();
        }
    }
    if run.len() >= 2 {
        all.push(run);
    }
    let mut b = PathBuilder::new();
    cut_runs(&mut b, all, op);
    finish_path(b, op, "spiral finishing")
}

/// How level a surface counts as flat for horizontal finishing (degrees).
pub const LEVEL: f64 = 0.5;

/// The toolpath of a horizontal finishing: a raster finishing of the flat
/// floors only (the surface at most [`LEVEL`] degrees from level).
pub fn horizontal(op: &RasterOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    raster(&RasterOp { max_slope: Some(LEVEL), ..op.clone() }, surface, tool)
}

/// A steep and shallow finishing operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SteepShallowOp {
    #[serde(default)]
    pub boundary: Option<Region>,
    /// Steeper than this is a wall, cut by waterline; at most this steep
    /// is cut by raster passes (degrees from the horizontal).
    pub threshold: f64,
    /// The raster passes' direction (degrees from X).
    #[serde(default)]
    pub angle: f64,
    /// Between raster passes (mm); a tenth of the tool's diameter when none.
    #[serde(default)]
    pub stepover: Option<f64>,
    /// The waterline levels from the top down to the bottom, `step_down`
    /// apart.
    pub depths: Depths,
    pub heights: Heights,
    #[serde(default)]
    pub stock_to_leave: f64,
    #[serde(default)]
    pub direction: Direction,
    pub cutting: Cutting,
    #[serde(default)]
    pub tolerance: Option<f64>,
}

/// The toolpath of a steep and shallow finishing: the walls first, then the
/// shallow areas.
pub fn steep_and_shallow(op: &SteepShallowOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    if !(op.threshold.is_finite() && op.threshold > 0.0 && op.threshold < 90.0) {
        return Err(CamError::new("The threshold angle must be more than 0 and less than 90 degrees."));
    }
    let steep = WaterlineOp {
        boundary: op.boundary.clone(),
        depths: op.depths,
        heights: op.heights,
        min_slope: Some(op.threshold),
        stock_to_leave: op.stock_to_leave,
        direction: op.direction,
        cutting: op.cutting,
        tolerance: op.tolerance,
    };
    let shallow = RasterOp {
        boundary: op.boundary.clone(),
        angle: op.angle,
        stepover: op.stepover,
        max_slope: Some(op.threshold),
        top: op.depths.top,
        bottom: op.depths.bottom,
        heights: op.heights,
        stock_to_leave: op.stock_to_leave,
        cutting: op.cutting,
        tolerance: op.tolerance,
    };
    let mut out = Toolpath::default();
    // Either part may find nothing on a part that is all walls or all flat.
    let walls = waterline(&steep, surface, tool);
    let floors = raster(&shallow, surface, tool);
    match (walls, floors) {
        (Err(e), Err(_)) => return Err(e),
        (walls, floors) => {
            for p in [walls, floors].into_iter().flatten() {
                out.moves.extend(p.moves);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::raster::tests::{ball, cutting, hemisphere};
    use crate::toolpath::Move;

    /// A hemisphere of 20 mm on the origin, its top at Z 20.
    fn dome() -> Surface {
        let phis: Vec<f64> = (0..=24).map(|k| (PI / 2.0) * k as f64 / 24.0).collect();
        Surface::new(&hemisphere([0.0, 0.0, 0.0], 20.0, &phis, 96)).unwrap()
    }

    fn op() -> RoundFinishOp {
        RoundFinishOp {
            center: Some([0.0, 0.0]),
            inner_radius: 0.0,
            outer_radius: Some(18.0),
            stepover: Some(2.0),
            max_slope: None,
            top: 22.0,
            bottom: 0.0,
            heights: Heights { clearance: 30.0, retract: 25.0 },
            stock_to_leave: 0.0,
            cutting: cutting(),
            tolerance: None,
        }
    }

    /// A ball's center rides 3 mm (its radius) off the dome: its tip, 3 mm
    /// below the center, is on the sphere of 23 mm less 3 mm straight down.
    fn on_dome(p: [f64; 3]) -> bool {
        let r = p[0].hypot(p[1]);
        let center_z = p[2] + 3.0;
        let d = r.hypot(center_z);
        // The facets lie inside the true sphere by their sag.
        (d - 23.0).abs() < 0.1
    }

    #[test]
    fn radial_passes_run_out_and_in_along_rays_on_the_dome() {
        let s = dome();
        let p = radial(&op(), &s, &ball(1, 6.0)).unwrap();
        let cuts: Vec<[f64; 3]> = p.moves.iter().filter(|m| matches!(m, Move::Line { .. })).map(Move::to).collect();
        assert!(cuts.len() > 100);
        for c in &cuts {
            assert!(c[0].hypot(c[1]) <= 18.0 + 1e-6, "{c:?}");
            assert!(on_dome(*c), "{c:?}");
        }
        // 2 pi 18 / 2 = 56.5: 58 rays, even.
        let rays = cuts.iter().filter(|c| (c[0].hypot(c[1]) - 18.0).abs() < 1e-6).count();
        assert!(rays >= 57, "{rays}");
    }

    #[test]
    fn a_spiral_winds_out_a_stepover_a_turn_on_the_dome() {
        let s = dome();
        let p = spiral(&op(), &s, &ball(1, 6.0)).unwrap();
        let cuts: Vec<[f64; 3]> = p.moves.iter().filter(|m| matches!(m, Move::Line { .. })).map(Move::to).collect();
        assert!(cuts.iter().all(|c| on_dome(*c)));
        // Nine turns: out from the middle to 18 mm.
        let last = cuts.last().unwrap();
        assert!((last[0].hypot(last[1]) - 18.0).abs() < 1e-6, "{last:?}");
        let radii: Vec<f64> = cuts.iter().map(|c| c[0].hypot(c[1])).collect();
        assert!(radii.windows(2).all(|w| w[1] >= w[0] - 1e-9));
        // No chord strays: each step is short.
        assert!(cuts.windows(2).all(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) <= 0.8));
    }

    #[test]
    fn horizontal_and_steep_and_shallow_split_the_work_by_slope() {
        let s = dome();
        // Round the dome is the floor at Z 0: horizontal cuts only there
        // and over the dome's flat top.
        let r = RasterOp {
            boundary: None,
            angle: 0.0,
            stepover: Some(2.0),
            max_slope: None,
            top: 22.0,
            bottom: 0.0,
            heights: Heights { clearance: 30.0, retract: 25.0 },
            stock_to_leave: 0.0,
            cutting: cutting(),
            tolerance: None,
        };
        let p = horizontal(&r, &s, &ball(1, 6.0)).unwrap();
        for m in p.moves.iter().filter(|m| matches!(m, Move::Line { .. })) {
            let t = m.to();
            // On the floor, or near the top of the dome where it is level.
            assert!(t[2].abs() < 1e-6 || t[0].hypot(t[1]) < 3.0, "{t:?}");
        }
        let ss = SteepShallowOp {
            boundary: None,
            threshold: 45.0,
            angle: 0.0,
            stepover: Some(2.0),
            depths: Depths { top: 22.0, bottom: 0.5, step_down: 2.0 },
            heights: Heights { clearance: 30.0, retract: 25.0 },
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
            tolerance: None,
        };
        let p = steep_and_shallow(&ss, &s, &ball(1, 6.0)).unwrap();
        assert!(p.moves.len() > 100);
        assert!(steep_and_shallow(&SteepShallowOp { threshold: 90.0, ..ss }, &s, &ball(1, 6.0)).is_err());
    }
}
