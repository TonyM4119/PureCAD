// SPDX-License-Identifier: MIT
//! Scallop finishing (PureCAD's CAM roadmap, phase 2): passes a constant
//! distance apart measured along the surface, on shallow and steep areas
//! alike, so that the ridges a ball leaves between passes are the same
//! height everywhere.
//!
//! - The tool is dropped at the nodes of a grid over the boundary (see
//!   [`super::surface_grid`]); the distance of each node from the
//!   boundary is measured along the surface the tool's tip rides on,
//!   starting from the nodes next to the boundary at their distance from
//!   it in XY.
//! - The passes are the places where that distance is a whole number of
//!   stepovers: the first on the boundary, then inward, each a closed loop
//!   (or several where the area splits), from the outside in.
//! - Along each pass the tool is dropped again between the loop's points
//!   as raster finishing does, so the path is within the tolerance of the
//!   surface.
//! - **Direction:** climb runs the loops counter-clockwise seen from
//!   above, conventional clockwise.
//! - Between loops the tool goes up to the retract height and comes down
//!   at the plunge feed.
//!
//! On a wall that is nearly vertical the passes, found from a grid in XY,
//! crowd into the cells at its foot and top; steep and shallow finishing
//! cuts such walls with waterlines.

use serde::{Deserialize, Serialize};

use super::path::{Area, region_distance};
use super::raster::{Point, Probe, contact_area};
use super::surface::{Surface, SurfaceCutter};
use super::surface_grid::{DropGrid, distances, level_chains};
use super::zlevel::{TOLERANCE, check_surface_op, grid_step, travel};
use super::{Direction, Heights};
use crate::CamError;
use crate::geom::{Contour, Region};
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// The most passes a scallop finishing may have.
const MAX_PASSES: usize = 20_000;

/// A scallop finishing operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScallopOp {
    /// Where the tool's center goes; the box round the bodies when none.
    #[serde(default)]
    pub boundary: Option<Region>,
    /// The distance between passes along the surface (mm), at most the
    /// tool's diameter; a tenth of the diameter when none.
    #[serde(default)]
    pub stepover: Option<f64>,
    /// The stock's top: the retract height is above it.
    pub top: f64,
    /// The lowest the tip goes, where nothing is under the tool.
    pub bottom: f64,
    pub heights: Heights,
    #[serde(default)]
    pub stock_to_leave: f64,
    #[serde(default)]
    pub direction: Direction,
    pub cutting: Cutting,
    /// How far the path may be from the exact one (mm); 0.01 when none.
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// Cut only where the tool touches the surface inside this region (a
    /// contact-point boundary); everywhere when none.
    #[serde(default)]
    pub contact_boundary: Option<Region>,
}

/// The boundary given, or the box round the bodies.
pub(crate) fn boundary_or_box(boundary: &Option<Region>, surface: &Surface) -> Result<Region, CamError> {
    match boundary {
        Some(region) => {
            region.validate().map_err(CamError::new)?;
            Ok(region.clone())
        }
        None => {
            let (min, max) = surface.bounds();
            Ok(Region::new(Contour::rectangle([min[0], min[1]], [max[0], max[1]]), Vec::new()))
        }
    }
}

/// The 3D points of a loop or a chain of points in XY, the tool dropped at
/// them and between them within the tolerance.
pub(crate) fn dropped_along(probe: &Probe, xy: &[[f64; 2]], closed: bool) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    let n = xy.len();
    let segments = if closed { n } else { n.saturating_sub(1) };
    for k in 0..segments {
        let (a, b) = (xy[k], xy[(k + 1) % n]);
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
            continue;
        }
        let profile = probe.profile(a, b);
        let skip = usize::from(!out.is_empty());
        out.extend(profile.into_iter().skip(skip));
    }
    if out.is_empty()
        && let Some(&p) = xy.first()
    {
        out.push(probe.at(p, 0.0));
    }
    out
}

/// Cuts a run of points: from where the tool is up to the retract height,
/// across, down at the plunge feed and along at the feed.
pub(crate) fn cut_run(b: &mut PathBuilder, run: &[Point], heights: &Heights, cutting: &Cutting) {
    let Some(start) = run.first() else { return };
    if b.at().is_none() {
        travel(b, start.xy, heights.clearance);
    }
    travel(b, start.xy, heights.retract);
    b.line([start.xy[0], start.xy[1], start.z], cutting.plunge_feed);
    for p in &run[1..] {
        b.line([p.xy[0], p.xy[1], p.z], cutting.feed);
    }
}

/// Takes the nodes steeper than `max_slope` out of the grid's area, but for
/// those within `overlap` (mm) of a node that is not; which were taken out.
fn shallow_only(g: &mut DropGrid, max_slope: Option<f64>, overlap: f64) -> Vec<bool> {
    let n = g.z.len();
    let Some(limit) = max_slope else { return vec![false; n] };
    let steep: Vec<bool> = g.contact.iter().map(|c| c.is_some_and(|c| c.slope() > limit + 1e-9)).collect();
    let mut near = vec![false; n];
    let mut front: Vec<usize> = Vec::new();
    for k in 0..n {
        if g.inside[k] && !steep[k] {
            near[k] = true;
            front.push(k);
        }
    }
    // Grown a node at a time, as far as the overlap reaches.
    let rings = if overlap > 0.0 { (overlap / g.grid.h).ceil().min(10_000.0) as usize } else { 0 };
    let (nx, ny) = (g.grid.nx as i64, g.grid.ny as i64);
    for _ in 0..rings {
        let mut next = Vec::new();
        for &k in &front {
            let (i, j) = ((k as i64) % nx, (k as i64) / nx);
            for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i + di, j + dj);
                if a < 0 || b < 0 || a >= nx || b >= ny {
                    continue;
                }
                let m = (b * nx + a) as usize;
                if g.inside[m] && !near[m] {
                    near[m] = true;
                    next.push(m);
                }
            }
        }
        front = next;
    }
    let mut out = vec![false; n];
    for k in 0..n {
        if g.inside[k] && !near[k] {
            g.inside[k] = false;
            out[k] = true;
        }
    }
    out
}

/// How far a node next to the boundary is from it along the surface: its
/// distance in XY, longer by the surface's slope straight away from the
/// boundary (the gradient of the tips' heights from the contact's normal).
fn seed_distance(boundary: &Region, g: &DropGrid, k: usize) -> f64 {
    let p = g.grid.node(k % g.grid.nx, k / g.grid.nx);
    let d = region_distance(boundary, p);
    let Some(c) = g.contact[k] else { return d };
    if c.normal[2] < 1e-6 {
        return d;
    }
    let e = (g.grid.h * 1e-3).max(1e-9);
    let ux = region_distance(boundary, [p[0] + e, p[1]]) - region_distance(boundary, [p[0] - e, p[1]]);
    let uy = region_distance(boundary, [p[0], p[1] + e]) - region_distance(boundary, [p[0], p[1] - e]);
    let len = ux.hypot(uy);
    if len < 1e-12 {
        return d;
    }
    let rise = -(c.normal[0] * ux + c.normal[1] * uy) / (len * c.normal[2]);
    d * (1.0 + rise * rise).sqrt()
}

/// The toolpath of a scallop finishing.
pub fn scallop(op: &ScallopOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    scallop_within(op, surface, tool, None, 0.0)
}

/// A scallop finishing of only the areas at most `max_slope` steep (steep
/// and shallow's shallow passes), grown by `overlap` (mm) into the steeper
/// ones: the passes start from the edge of that area as from a boundary
/// (the distance from it taken as half a grid step at the nodes next to
/// it).
pub(crate) fn scallop_within(op: &ScallopOp, surface: &Surface, tool: &Tool, max_slope: Option<f64>, overlap: f64) -> Result<Toolpath, CamError> {
    let cutter = SurfaceCutter::of_tool(tool)?;
    op.cutting.validate().map_err(CamError::new)?;
    op.heights.validate(op.top)?;
    if !(op.bottom.is_finite() && op.bottom <= op.top) {
        return Err(CamError::new("The bottom must be below the top."));
    }
    let tolerance = op.tolerance.unwrap_or(TOLERANCE);
    check_surface_op(surface, tolerance, op.stock_to_leave, op.heights.retract)?;
    let stepover = op.stepover.unwrap_or(tool.diameter * 0.1);
    if !(stepover.is_finite() && stepover > 0.0 && stepover <= tool.diameter + 1e-9) {
        return Err(CamError::new("The stepover must be more than zero and at most the tool's diameter."));
    }
    let boundary = boundary_or_box(&op.boundary, surface)?;
    let area = Area::of_region(&boundary);
    let Some((min, max)) = area.bounds() else {
        return Err(CamError::new("The boundary is empty."));
    };
    let contact = contact_area(&op.contact_boundary)?;
    let probe = Probe {
        surface,
        cutter: cutter.grown(op.stock_to_leave),
        lift: op.stock_to_leave,
        floor: op.bottom,
        max_slope: None,
        tolerance,
        spacing: (cutter.radius / 4.0).clamp(1e-3, 1.0),
        contact: contact.as_ref(),
    };
    // Nodes close enough that the levels fall a few cells apart.
    let h = (stepover / 3.0).min(grid_step(cutter.radius, tolerance)).max(1e-3);
    let mut g = DropGrid::new(&probe, &area, min, max, h)?;
    let excluded = shallow_only(&mut g, max_slope, overlap);
    // The seeds: the nodes inside next to one outside, at their distance
    // from the boundary. Outside, the distance counts as negative, so the
    // first level lies on the boundary.
    let (nx, ny) = (g.grid.nx, g.grid.ny);
    let mut seeds = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let k = g.index(i, j);
            if !g.inside[k] {
                continue;
            }
            let edge = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].iter().any(|&(di, dj)| {
                let (a, b) = (i as i64 + di, j as i64 + dj);
                a < 0 || b < 0 || a >= nx as i64 || b >= ny as i64 || !g.inside[g.index(a as usize, b as usize)]
            });
            let by_slope = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].iter().any(|&(di, dj)| {
                let (a, b) = (i as i64 + di, j as i64 + dj);
                a >= 0 && b >= 0 && a < nx as i64 && b < ny as i64 && excluded[g.index(a as usize, b as usize)]
            });
            if by_slope {
                seeds.push((k, h / 2.0));
            } else if edge {
                seeds.push((k, seed_distance(&boundary, &g, k)));
            }
        }
    }
    let mut field = distances(&g, &seeds);
    for (k, d) in field.iter_mut().enumerate() {
        if excluded[k] {
            *d = -h / 2.0;
        } else if !g.inside[k] {
            let (i, j) = (k % nx, k / nx);
            *d = -region_distance(&boundary, g.grid.node(i, j));
        }
    }
    let deepest = field.iter().zip(&g.inside).filter(|(d, inside)| **inside && d.is_finite()).map(|(d, _)| *d).fold(0.0, f64::max);
    let levels = (deepest / stepover).floor() as usize + 1;
    if levels > MAX_PASSES {
        return Err(CamError::new("The area is too wide for the stepover."));
    }
    let mut b = PathBuilder::new();
    for k in 0..levels {
        let level = k as f64 * stepover;
        for chain in level_chains(&g, &area, &field, level) {
            let mut xy = chain.points;
            if op.direction == Direction::Conventional {
                xy.reverse();
            }
            let mut run = dropped_along(&probe, &xy, chain.closed);
            if chain.closed
                && let Some(&first) = run.first()
            {
                run.push(first);
            }
            if run.len() >= 2 {
                cut_run(&mut b, &run, &op.heights, &op.cutting);
            }
        }
    }
    let Some(end) = b.at() else {
        return Err(CamError::new("The scallop finishing has nothing to cut within its boundary."));
    };
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::TriMesh;
    use crate::ops::raster::tests::{ball, cutting};
    use crate::toolpath::{Move, P3};

    /// The plane z = slope * x over [-5, 45] x [-5, 45], two triangles.
    fn ramp(slope: f64) -> Surface {
        let z = |x: f64| slope * x;
        let mut mesh = TriMesh::default();
        mesh.vertices = vec![[-5.0, -5.0, z(-5.0)], [45.0, -5.0, z(45.0)], [45.0, 45.0, z(45.0)], [-5.0, 45.0, z(-5.0)]];
        mesh.triangles = vec![[0, 1, 2], [0, 2, 3]];
        Surface::new(&mesh).unwrap()
    }

    fn op(boundary: Region, stepover: f64) -> ScallopOp {
        ScallopOp {
            boundary: Some(boundary),
            stepover: Some(stepover),
            top: 50.0,
            bottom: -20.0,
            heights: Heights { clearance: 70.0, retract: 60.0 },
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
            tolerance: Some(0.01),
            contact_boundary: None,
        }
    }

    /// The fed moves' end points.
    fn cuts(p: &Toolpath) -> Vec<P3> {
        p.moves.iter().filter_map(|m| if let Move::Line { to, .. } = m { Some(*to) } else { None }).collect()
    }

    #[test]
    fn on_a_flat_plane_the_passes_step_in_from_the_boundary_a_stepover_at_a_time() {
        let surface = ramp(0.0);
        let tool = ball(1, 6.0);
        let boundary = Region::new(Contour::rectangle([0.0, 0.0], [20.0, 10.0]), Vec::new());
        let p = scallop(&op(boundary, 1.0), &surface, &tool).unwrap();
        let points = cuts(&p);
        assert!(!points.is_empty());
        // Every point on the plane, inside the boundary, and a whole number of
        // stepovers from its edge (within the grid's precision).
        for q in &points {
            assert!(q[2].abs() < 1e-9, "{q:?}");
            let d = q[0].min(20.0 - q[0]).min(q[1]).min(10.0 - q[1]);
            assert!(d > -1e-6, "{q:?} leaves the boundary");
            assert!((d - d.round()).abs() < 0.03, "{q:?} is {d} from the edge");
        }
        // Loops at 0, 1, ... 5 stepovers in: the last ones collapse to a line.
        for level in 0..5 {
            assert!(
                points.iter().any(|q| (q[0].min(20.0 - q[0]).min(q[1]).min(10.0 - q[1]) - level as f64).abs() < 0.03),
                "no pass {level} stepovers in"
            );
        }
    }

    #[test]
    fn on_a_slope_the_passes_are_a_stepover_apart_along_it() {
        // 45 degrees: a stepover of 2 along the slope is 2 cos 45 in X.
        let surface = ramp(1.0);
        let tool = ball(1, 6.0);
        let boundary = Region::new(Contour::rectangle([0.0, 0.0], [20.0, 40.0]), Vec::new());
        let p = scallop(&op(boundary, 2.0), &surface, &tool).unwrap();
        // The middle band, nearer the edges at X 0 and 20 than those at Y 0 and 40,
        // and short of the middle line, where the passes from either side meet.
        let xs: Vec<f64> = cuts(&p).iter().filter(|q| (q[1] - 20.0).abs() < 1.0 && q[0] < 9.0).map(|q| q[0]).collect();
        assert!(!xs.is_empty());
        let step = 2.0 * std::f64::consts::FRAC_1_SQRT_2;
        for x in &xs {
            let k = x / step;
            assert!((k - k.round()).abs() < 0.05, "x {x} is {k} stepovers along the slope from the edge");
        }
        // The tip on the plane: a ball on a 45 degree plane rests with its tip
        // r (sqrt 2 - 1) above it.
        for q in cuts(&p) {
            let lift = 3.0 * (std::f64::consts::SQRT_2 - 1.0);
            assert!((q[2] - q[0] - lift).abs() < 1e-6, "{q:?}");
        }
    }

    #[test]
    fn climb_and_conventional_run_the_loops_opposite_ways() {
        let surface = ramp(0.0);
        let tool = ball(1, 6.0);
        let boundary = Region::new(Contour::rectangle([0.0, 0.0], [20.0, 10.0]), Vec::new());
        let signed_area = |p: &Toolpath| {
            let pts = cuts(p);
            pts.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>()
        };
        let climb = scallop(&op(boundary.clone(), 2.0), &surface, &tool).unwrap();
        let conventional = scallop(&ScallopOp { direction: Direction::Conventional, ..op(boundary, 2.0) }, &surface, &tool).unwrap();
        assert!(signed_area(&climb) > 0.0, "counter-clockwise");
        assert!(signed_area(&conventional) < 0.0, "clockwise");
    }

    #[test]
    fn scallop_refuses_what_it_cannot_cut() {
        let surface = ramp(0.0);
        let boundary = Region::new(Contour::rectangle([0.0, 0.0], [20.0, 10.0]), Vec::new());
        let tool = ball(1, 6.0);
        assert!(scallop(&op(boundary.clone(), 0.0), &surface, &tool).is_err());
        assert!(scallop(&op(boundary.clone(), 7.0), &surface, &tool).is_err());
        assert!(scallop(&op(boundary.clone(), f64::NAN), &surface, &tool).is_err());
        let mut drill = tool.clone();
        drill.shape = crate::tool::ToolShape::Drill { point_angle: 118.0 };
        assert!(scallop(&op(boundary.clone(), 1.0), &surface, &drill).is_err());
        // The bodies reach the retract height.
        let mut low = op(boundary, 1.0);
        low.heights.retract = -1.0;
        assert!(scallop(&low, &surface, &tool).is_err());
    }
}
