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
//!   threshold angle, raster passes (or scallop passes, PureCAD) on the
//!   areas at most that steep, the shallow passes running on `overlap` mm
//!   into the steep areas so that the two meet without a ridge between.
//! - **Radial** (PureCAD): the rays from a start angle to an end angle
//!   (degrees from X, counter-clockwise), the whole circle by default.
//! - **Contact-point boundaries** (PureCAD): with `contact_boundary`, only
//!   the stretches where the tool touches the surface inside it are cut.
//!
//! The tool is dropped grown by the stock to leave and raised by it, and
//! runs at the bottom where nothing is under it, as in raster finishing.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use super::path::dist2;
use super::raster::{Point, Probe, RasterOp, contact_area, raster, raster_with, runs};
use super::scallop::{ScallopOp, scallop_within};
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
    /// Radial: the first ray (degrees from X, counter-clockwise).
    #[serde(default)]
    pub start_angle: f64,
    /// Radial: the last ray; a whole turn from the first when none.
    #[serde(default)]
    pub end_angle: Option<f64>,
    /// Cut only where the tool touches the surface inside this region.
    #[serde(default)]
    pub contact_boundary: Option<Region>,
    /// Cut only where the tool's center is inside this region.
    #[serde(default)]
    pub boundary: Option<Region>,
}

/// Leaves out the points whose center is outside the boundary.
fn within(points: &mut [Point], area: Option<&super::path::Area>) {
    if let Some(area) = area {
        for p in points.iter_mut() {
            p.keep &= area.contains(p.xy);
        }
    }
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

fn round<'a>(op: &RoundFinishOp, surface: &'a Surface, tool: &Tool, contact: Option<&'a super::path::Area>) -> Result<Round<'a>, CamError> {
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
    let far = corners.iter().map(|c| dist2(*c, center)).fold(0.0, f64::max);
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
        contact,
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
    let area = contact_area(&op.contact_boundary)?;
    let inside = contact_area(&op.boundary)?;
    let r = round(op, surface, tool, area.as_ref())?;
    let start = op.start_angle;
    let end = op.end_angle.unwrap_or(start + 360.0);
    if !(start.is_finite() && end.is_finite() && end > start && end - start <= 360.0 + 1e-9) {
        return Err(CamError::new("The end angle must be after the start angle and at most a turn from it."));
    }
    let span = (end - start).to_radians();
    let whole = span >= TAU - 1e-9;
    // As many rays as keep them a stepover apart at the outer radius; round
    // a whole turn an even number, so that the passes go out and in by
    // turns, and over part of one both its edges.
    let mut n = ((span * r.outer / r.stepover) - 1e-9).ceil().max(if whole { 4.0 } else { 1.0 }) as usize;
    if whole {
        n += n % 2;
    }
    let rays = if whole { n } else { n + 1 };
    let mut b = PathBuilder::new();
    for k in 0..rays {
        let a = start.to_radians() + span * k as f64 / n as f64;
        let (s, c) = a.sin_cos();
        let near = [r.center[0] + r.inner * c, r.center[1] + r.inner * s];
        let far = [r.center[0] + r.outer * c, r.center[1] + r.outer * s];
        let (from, to) = if k % 2 == 0 { (near, far) } else { (far, near) };
        let mut points = r.probe.profile(from, to);
        within(&mut points, inside.as_ref());
        cut_runs(&mut b, runs(&points, r.tolerance), op);
    }
    finish_path(b, op, "radial finishing")
}

/// The toolpath of a spiral finishing.
pub fn spiral(op: &RoundFinishOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    let area = contact_area(&op.contact_boundary)?;
    let inside = contact_area(&op.boundary)?;
    let r = round(op, surface, tool, area.as_ref())?;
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
            along += dist2(xy, p);
        }
        prev = Some(xy);
        let mut p = r.probe.at(xy, along);
        p.keep &= inside.as_ref().is_none_or(|a| a.contains(xy));
        points.push(p);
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
    /// How far the shallow passes run on into the steep areas (mm).
    #[serde(default)]
    pub overlap: f64,
    /// Scallop passes on the shallow areas instead of parallel ones.
    #[serde(default)]
    pub shallow_scallop: bool,
    /// Cut only where the tool touches the surface inside this region (the
    /// shallow passes; the waterlines keep to `boundary`).
    #[serde(default)]
    pub contact_boundary: Option<Region>,
}

/// Puts a toolpath's moves after another's, its link moves still marked.
pub(crate) fn append(out: &mut Toolpath, p: Toolpath) {
    let base = out.moves.len();
    out.links.extend(p.links.iter().map(|k| k + base));
    out.moves.extend(p.moves);
}

/// The toolpath of a steep and shallow finishing: the walls first, then the
/// shallow areas.
pub fn steep_and_shallow(op: &SteepShallowOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    if !(op.threshold.is_finite() && op.threshold > 0.0 && op.threshold < 90.0) {
        return Err(CamError::new("The threshold angle must be more than 0 and less than 90 degrees."));
    }
    if !(op.overlap.is_finite() && op.overlap >= 0.0 && op.overlap <= 1000.0) {
        return Err(CamError::new("The overlap must be from 0 to 1000 mm."));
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
        contact_boundary: op.contact_boundary.clone(),
    };
    let mut out = Toolpath::default();
    // Either part may find nothing on a part that is all walls or all flat.
    let walls = waterline(&steep, surface, tool);
    let floors = if op.shallow_scallop {
        let scallops = ScallopOp {
            boundary: op.boundary.clone(),
            stepover: op.stepover,
            top: op.depths.top,
            bottom: op.depths.bottom,
            heights: op.heights,
            stock_to_leave: op.stock_to_leave,
            direction: op.direction,
            cutting: op.cutting,
            tolerance: op.tolerance,
            contact_boundary: op.contact_boundary.clone(),
        };
        scallop_within(&scallops, surface, tool, Some(op.threshold), op.overlap)
    } else {
        raster_with(&shallow, surface, tool, op.overlap)
    };
    match (walls, floors) {
        (Err(e), Err(_)) => return Err(e),
        (walls, floors) => {
            for p in [walls, floors].into_iter().flatten() {
                append(&mut out, p);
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
            start_angle: 0.0,
            end_angle: None,
            contact_boundary: None,
            boundary: None,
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
            contact_boundary: None,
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
            overlap: 0.0,
            shallow_scallop: false,
            contact_boundary: None,
        };
        let p = steep_and_shallow(&ss, &s, &ball(1, 6.0)).unwrap();
        assert!(p.moves.len() > 100);
        assert!(steep_and_shallow(&SteepShallowOp { threshold: 90.0, ..ss.clone() }, &s, &ball(1, 6.0)).is_err());
        assert!(steep_and_shallow(&SteepShallowOp { overlap: -1.0, ..ss.clone() }, &s, &ball(1, 6.0)).is_err());
        // Scallop passes on the shallow areas work too.
        let scallops = steep_and_shallow(&SteepShallowOp { shallow_scallop: true, ..ss.clone() }, &s, &ball(1, 6.0)).unwrap();
        assert!(scallops.moves.len() > 100);
    }

    #[test]
    fn steep_and_shallow_passes_meet_at_the_threshold_and_overlap_past_it() {
        let s = dome();
        let shallow = RasterOp {
            boundary: None,
            angle: 0.0,
            stepover: Some(1.0),
            max_slope: Some(45.0),
            top: 22.0,
            bottom: 0.5,
            heights: Heights { clearance: 30.0, retract: 25.0 },
            stock_to_leave: 0.0,
            cutting: cutting(),
            tolerance: None,
            contact_boundary: None,
        };
        // Along the pass through the dome's middle (Y 0), above the floor, the
        // farthest the passes reach.
        let reach = |p: &Toolpath| {
            p.moves
                .iter()
                .filter(|m| matches!(m, Move::Line { .. }))
                .map(Move::to)
                .filter(|t| t[2] > 3.0 && t[1].abs() < 0.5)
                .map(|t| t[0].abs())
                .fold(0.0, f64::max)
        };
        // A ball of 3 on the sphere of 20 touches it 45 degrees steep with its
        // center 23 sin 45 from the axis.
        let at_threshold = reach(&raster(&shallow, &s, &ball(1, 6.0)).unwrap());
        assert!((at_threshold - 23.0 * 45f64.to_radians().sin()).abs() < 0.3, "{at_threshold}");
        // With 2 mm of overlap they run on 2 mm (to the last point dropped
        // within it: the points are at most a quarter of the radius apart).
        let wide = reach(&raster_with(&shallow, &s, &ball(1, 6.0), 2.0).unwrap());
        assert!(wide <= at_threshold + 2.0 + 1e-6 && wide >= at_threshold + 2.0 - 0.76, "{wide} from {at_threshold}");
        // Steep and shallow joins the waterlines and the passes, each part's
        // link moves still marked on its own moves.
        let ss = SteepShallowOp {
            boundary: None,
            threshold: 45.0,
            angle: 0.0,
            stepover: Some(1.0),
            depths: Depths { top: 22.0, bottom: 0.5, step_down: 1.0 },
            heights: shallow.heights,
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
            tolerance: None,
            overlap: 2.0,
            shallow_scallop: false,
            contact_boundary: None,
        };
        let joined = steep_and_shallow(&ss, &s, &ball(1, 6.0)).unwrap();
        let walls = waterline(
            &WaterlineOp {
                boundary: None,
                depths: ss.depths,
                heights: ss.heights,
                min_slope: Some(45.0),
                stock_to_leave: 0.0,
                direction: Direction::Climb,
                cutting: cutting(),
                tolerance: None,
            },
            &s,
            &ball(1, 6.0),
        )
        .unwrap();
        let floors = raster_with(&shallow, &s, &ball(1, 6.0), 2.0).unwrap();
        assert_eq!(joined.moves.len(), walls.moves.len() + floors.moves.len());
        let mut links = walls.links.clone();
        links.extend(floors.links.iter().map(|k| k + walls.moves.len()));
        assert_eq!(joined.links, links);
    }

    #[test]
    fn radial_keeps_to_its_angles_and_a_contact_boundary() {
        let s = dome();
        // A quarter turn, from 0 to 90 degrees.
        let quarter = radial(&RoundFinishOp { end_angle: Some(90.0), ..op() }, &s, &ball(1, 6.0)).unwrap();
        let cuts: Vec<[f64; 3]> = quarter.moves.iter().filter(|m| matches!(m, Move::Line { .. })).map(Move::to).collect();
        assert!(!cuts.is_empty());
        assert!(cuts.iter().all(|c| c[0] >= -1e-6 && c[1] >= -1e-6), "inside the quarter");
        // Rays on both edges of the quarter.
        assert!(cuts.iter().any(|c| c[1].abs() < 1e-6 && c[0] > 10.0));
        assert!(cuts.iter().any(|c| c[0].abs() < 1e-6 && c[1] > 10.0));
        assert!(radial(&RoundFinishOp { end_angle: Some(-10.0), ..op() }, &s, &ball(1, 6.0)).is_err());
        // A contact-point boundary of radius 10 round the axis: the ball touches
        // the sphere 20 / 23 of the way from the axis out to its center.
        let disc = Region::new(crate::geom::Contour::circle([0.0, 0.0], 10.0), Vec::new());
        let inner = radial(&RoundFinishOp { contact_boundary: Some(disc), ..op() }, &s, &ball(1, 6.0)).unwrap();
        for m in inner.moves.iter().filter(|m| matches!(m, Move::Line { .. })) {
            let t = m.to();
            assert!(t[0].hypot(t[1]) * 20.0 / 23.0 <= 10.0 + 0.3, "{t:?} touches outside the boundary");
        }
        assert!(inner.moves.iter().any(|m| matches!(m, Move::Line { to, .. } if to[0].hypot(to[1]) > 10.5)), "the center goes past the boundary");
    }
}
