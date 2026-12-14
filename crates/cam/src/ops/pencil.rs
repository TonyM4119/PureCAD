// SPDX-License-Identifier: MIT
//! Pencil finishing (PureCAD's CAM roadmap, phase 2): passes along the
//! inside corners and fillets the tool cannot roll through, where it
//! touches two surfaces at once, to clean up what the larger passes left
//! there.
//!
//! - The tool is dropped at the nodes of a grid over the boundary (see
//!   [`super::surface_grid`]), the nodes a quarter of its radius apart at
//!   most.
//! - Between two nodes next to each other the tool touches two surfaces
//!   when the surfaces' normals at its two contacts turn by more than
//!   180 degrees less the bitangency angle (two surfaces meeting at that
//!   angle or less are a corner), and the corner is inside the part (a
//!   valley: the tip dropped half way is lower than half way between the
//!   two). Over an outside edge the tool rolls round and the normal turns
//!   at most a quarter of a radian between nodes, so outside edges are not
//!   corners for bitangency angles up to 165 degrees.
//! - The place between the two nodes where the contact jumps from one
//!   surface to the other is found by bisection; the places in the cells
//!   of the grid are joined into chains, and the tool is dropped along
//!   them within the tolerance.
//! - **Number of stepovers:** more passes either side of each corner, a
//!   stepover apart measured along the surface, the farthest first; they
//!   are loops round the corner's chain.
//! - The chains are cut nearest first; between them the tool goes up to
//!   the retract height.

use serde::{Deserialize, Serialize};

use super::path::Area;
use super::raster::{Point, Probe, contact_area};
use super::scallop::{boundary_or_box, cut_run, dropped_along};
use super::surface::{Surface, SurfaceCutter};
use super::surface_grid::{DropGrid, distances, drop_at, level_chains};
use super::zlevel::{TOLERANCE, check_surface_op, grid_step};
use super::{Direction, Heights};
use crate::CamError;
use crate::geom::Region;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// A pencil finishing operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PencilOp {
    /// Where the tool's center goes; the box round the bodies when none.
    #[serde(default)]
    pub boundary: Option<Region>,
    /// Two surfaces meeting at this angle or less are a corner the tool
    /// cleans (degrees, between 90 and 175); 160 when none.
    #[serde(default)]
    pub bitangency_angle: Option<f64>,
    /// More passes either side of each corner (0: the corner alone).
    #[serde(default)]
    pub stepovers: u32,
    /// The distance between those passes (mm); a tenth of the tool's
    /// diameter when none.
    #[serde(default)]
    pub stepover: Option<f64>,
    pub top: f64,
    pub bottom: f64,
    pub heights: Heights,
    #[serde(default)]
    pub stock_to_leave: f64,
    #[serde(default)]
    pub direction: Direction,
    pub cutting: Cutting,
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// Cut only where the tool touches the surface inside this region (a
    /// contact-point boundary); everywhere when none.
    #[serde(default)]
    pub contact_boundary: Option<Region>,
}

/// The default bitangency angle (degrees).
pub const BITANGENCY: f64 = 160.0;

/// The most stepovers either side of a corner.
const MAX_STEPOVERS: u32 = 100;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A corner found on an edge of the grid: its place, and the edge's nodes.
struct Crease {
    xy: [f64; 2],
    nodes: [usize; 2],
}

/// The corners between the grid's nodes (see the module documentation),
/// keyed by the grid's edge they are on.
fn creases(g: &DropGrid, probe: &Probe, min_turn: f64) -> (Vec<Crease>, std::collections::BTreeMap<(u8, usize, usize), usize>) {
    let mut out = Vec::new();
    let mut keys = std::collections::BTreeMap::new();
    let cos_turn = min_turn.to_radians().cos();
    let (nx, ny) = (g.grid.nx, g.grid.ny);
    for j in 0..ny {
        for i in 0..nx {
            for kind in 0u8..2 {
                let (i1, j1) = if kind == 0 { (i + 1, j) } else { (i, j + 1) };
                if i1 >= nx || j1 >= ny {
                    continue;
                }
                let (a, b) = (g.index(i, j), g.index(i1, j1));
                if !(g.inside[a] && g.inside[b]) {
                    continue;
                }
                let (Some(ca), Some(cb)) = (g.contact[a], g.contact[b]) else { continue };
                if dot(ca.normal, cb.normal) > cos_turn {
                    continue;
                }
                let (pa, pb) = (g.grid.node(i, j), g.grid.node(i1, j1));
                let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                let (zm, cm) = drop_at(probe, mid);
                if cm.is_none() || zm >= (g.z[a] + g.z[b]) / 2.0 - 1e-9 {
                    continue;
                }
                // Where the contact jumps from a's surface to b's.
                let (mut lo, mut hi) = (0.0f64, 1.0f64);
                for _ in 0..48 {
                    let t = (lo + hi) / 2.0;
                    let p = [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t];
                    let Some(c) = drop_at(probe, p).1 else { break };
                    if dot(c.normal, ca.normal) >= dot(c.normal, cb.normal) {
                        lo = t;
                    } else {
                        hi = t;
                    }
                }
                let t = (lo + hi) / 2.0;
                keys.insert((kind, i, j), out.len());
                out.push(Crease { xy: [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t], nodes: [a, b] });
            }
        }
    }
    (out, keys)
}

/// The corners joined cell by cell into chains of places (each a list of
/// indices into `creases`), and whether each closes on itself.
fn chains(creases: &[Crease], keys: &std::collections::BTreeMap<(u8, usize, usize), usize>, nx: usize, ny: usize) -> Vec<(Vec<usize>, bool)> {
    let n = creases.len();
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    let d = |a: usize, b: usize| (creases[a].xy[0] - creases[b].xy[0]).hypot(creases[a].xy[1] - creases[b].xy[1]);
    for j in 0..ny.saturating_sub(1) {
        for i in 0..nx.saturating_sub(1) {
            let mut here: Vec<usize> = [(0u8, i, j), (1, i + 1, j), (0, i, j + 1), (1, i, j)].iter().filter_map(|k| keys.get(k).copied()).collect();
            // Two places in a cell are one piece of a corner; of more, the
            // nearest two by turns.
            while here.len() >= 2 {
                let mut best = (0, 1, f64::INFINITY);
                for x in 0..here.len() {
                    for y in x + 1..here.len() {
                        let dist = d(here[x], here[y]);
                        if dist < best.2 {
                            best = (x, y, dist);
                        }
                    }
                }
                let (a, b) = (here[best.0], here[best.1]);
                if !next[a].contains(&b) {
                    next[a].push(b);
                    next[b].push(a);
                }
                here.remove(best.1);
                here.remove(best.0);
            }
        }
    }
    let mut used: std::collections::BTreeSet<(usize, usize)> = std::collections::BTreeSet::new();
    let edge = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut out = Vec::new();
    let walk = |start: usize, first: usize, used: &mut std::collections::BTreeSet<(usize, usize)>| {
        let mut chain = vec![start, first];
        used.insert(edge(start, first));
        let mut at = first;
        let mut closed = false;
        while next[at].len() == 2 {
            let Some(&to) = next[at].iter().find(|&&t| !used.contains(&edge(at, t))) else {
                closed = next[at].contains(&start) && chain.len() > 2;
                break;
            };
            used.insert(edge(at, to));
            if to == start {
                closed = true;
                break;
            }
            chain.push(to);
            at = to;
        }
        (chain, closed)
    };
    // From the ends and the forks first, then the loops.
    let pairs: Vec<(usize, usize)> = next.iter().enumerate().flat_map(|(s, ts)| ts.iter().map(move |&t| (s, t))).collect();
    let ends = pairs.iter().filter(|(s, _)| next[*s].len() != 2);
    let rest = pairs.iter().filter(|(s, _)| next[*s].len() == 2);
    for &(s, t) in ends.chain(rest) {
        if !used.contains(&edge(s, t)) {
            out.push(walk(s, t, &mut used));
        }
    }
    out
}

/// The toolpath of a pencil finishing.
pub fn pencil(op: &PencilOp, surface: &Surface, tool: &Tool) -> Result<Toolpath, CamError> {
    let cutter = SurfaceCutter::of_tool(tool)?;
    op.cutting.validate().map_err(CamError::new)?;
    op.heights.validate(op.top)?;
    if !(op.bottom.is_finite() && op.bottom <= op.top) {
        return Err(CamError::new("The bottom must be below the top."));
    }
    let tolerance = op.tolerance.unwrap_or(TOLERANCE);
    check_surface_op(surface, tolerance, op.stock_to_leave, op.heights.retract)?;
    let bitangency = op.bitangency_angle.unwrap_or(BITANGENCY);
    if !(bitangency.is_finite() && (90.0..=175.0).contains(&bitangency)) {
        return Err(CamError::new("The bitangency angle must be from 90 to 175 degrees."));
    }
    if op.stepovers > MAX_STEPOVERS {
        return Err(CamError::new("A pencil finishing has at most 100 stepovers either side."));
    }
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
    let mut h = grid_step(cutter.radius, tolerance).min(cutter.radius / 4.0);
    if op.stepovers > 0 {
        h = h.min(stepover / 3.0);
    }
    let g = DropGrid::new(&probe, &area, min, max, h.max(1e-3))?;
    let (found, keys) = creases(&g, &probe, 180.0 - bitangency);
    if found.is_empty() {
        return Err(CamError::new("The pencil finishing found no corner to clean within its boundary."));
    }
    let mut b = PathBuilder::new();
    // The passes either side, the farthest first: loops round the band of
    // the surface within so many stepovers of the corners.
    if op.stepovers > 0 {
        let mut seeds = Vec::new();
        for c in &found {
            let (zc, _) = drop_at(&probe, c.xy);
            for &k in &c.nodes {
                let t = g.tip(k);
                seeds.push((k, ((t[0] - c.xy[0]).powi(2) + (t[1] - c.xy[1]).powi(2) + (t[2] - zc).powi(2)).sqrt()));
            }
        }
        let near: Vec<f64> = distances(&g, &seeds).into_iter().map(|d| -d).collect();
        for k in (1..=op.stepovers).rev() {
            for chain in level_chains(&g, &area, &near, -(k as f64) * stepover) {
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
    }
    // The corners themselves, nearest first.
    let mut todo: Vec<(Vec<[f64; 2]>, bool)> =
        chains(&found, &keys, g.grid.nx, g.grid.ny).into_iter().map(|(c, closed)| (c.iter().map(|&k| found[k].xy).collect(), closed)).collect();
    while !todo.is_empty() {
        let here = b.at().map_or([min[0], min[1]], |p| [p[0], p[1]]);
        let dist = |p: [f64; 2]| (p[0] - here[0]).hypot(p[1] - here[1]);
        let mut best = (0, false, f64::INFINITY);
        for (k, (xy, _)) in todo.iter().enumerate() {
            if let (Some(&s), Some(&e)) = (xy.first(), xy.last()) {
                if dist(s) < best.2 {
                    best = (k, false, dist(s));
                }
                if dist(e) < best.2 {
                    best = (k, true, dist(e));
                }
            }
        }
        let (mut xy, closed) = todo.swap_remove(best.0);
        if best.1 {
            xy.reverse();
        }
        let mut run: Vec<Point> = dropped_along(&probe, &xy, closed);
        if closed && let Some(&first) = run.first() {
            run.push(first);
        }
        if run.len() >= 2 {
            cut_run(&mut b, &run, &op.heights, &op.cutting);
        }
    }
    let Some(end) = b.at() else {
        return Err(CamError::new("The pencil finishing found no corner to clean within its boundary."));
    };
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::TriMesh;
    use crate::geom::Contour;
    use crate::ops::raster::tests::{ball, cutting};
    use crate::toolpath::{Move, P3};

    /// A V groove along X at y = 0.37: two planes rising at `deg` degrees
    /// either side of it, over x 0 to 40 and y -19.63 to 20.37. `up`: a
    /// ridge instead.
    fn groove(deg: f64, up: bool) -> Surface {
        let t = deg.to_radians().tan() * if up { -1.0 } else { 1.0 };
        let y0 = 0.37;
        let z = |y: f64| (y - y0).abs() * t;
        let mut mesh = TriMesh::default();
        for &x in &[0.0, 40.0] {
            for &y in &[y0 - 20.0, y0, y0 + 20.0] {
                mesh.vertices.push([x, y, z(y)]);
            }
        }
        mesh.triangles = vec![[0, 3, 4], [0, 4, 1], [1, 4, 5], [1, 5, 2]];
        Surface::new(&mesh).unwrap()
    }

    fn op() -> PencilOp {
        PencilOp {
            boundary: Some(Region::new(Contour::rectangle([5.0, -10.0], [35.0, 10.0]), Vec::new())),
            bitangency_angle: None,
            stepovers: 0,
            stepover: Some(0.5),
            top: 20.0,
            bottom: -10.0,
            heights: Heights { clearance: 40.0, retract: 30.0 },
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
            tolerance: Some(0.01),
            contact_boundary: None,
        }
    }

    fn cuts(p: &Toolpath) -> Vec<P3> {
        p.moves.iter().filter_map(|m| if let Move::Line { to, .. } = m { Some(*to) } else { None }).collect()
    }

    #[test]
    fn the_pencil_pass_runs_along_the_bottom_of_a_groove_touching_both_sides() {
        // Planes 30 degrees from level meet at 120 degrees. A ball of radius 3
        // touching both rests with its center 3 / cos 30 above the groove's
        // bottom: its tip 3 / cos 30 - 3 above it.
        let surface = groove(30.0, false);
        let p = pencil(&op(), &surface, &ball(1, 6.0)).unwrap();
        let points = cuts(&p);
        let tip = 3.0 / 30f64.to_radians().cos() - 3.0;
        assert!(points.len() >= 2);
        for q in &points {
            assert!((q[1] - 0.37).abs() < 1e-6, "{q:?} leaves the groove");
            assert!((q[2] - tip).abs() < 1e-9, "{q:?}: the tip should be at {tip}");
        }
        // Along the boundary's length.
        let (lo, hi) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        assert!(lo < 5.5 && hi > 34.5, "{lo} to {hi}");
    }

    #[test]
    fn a_ridge_a_plane_and_a_corner_wider_than_the_bitangency_angle_have_no_pencil_pass() {
        let tool = ball(1, 6.0);
        assert!(pencil(&op(), &groove(30.0, true), &tool).is_err(), "a ridge is no corner");
        assert!(pencil(&op(), &groove(0.0, false), &tool).is_err(), "a plane is no corner");
        // 5 degrees either side: the planes meet at 170 degrees, more than 160.
        assert!(pencil(&op(), &groove(5.0, false), &tool).is_err());
        // But a bitangency angle of 175 takes it.
        assert!(pencil(&PencilOp { bitangency_angle: Some(175.0), ..op() }, &groove(5.0, false), &tool).is_ok());
    }

    #[test]
    fn stepovers_add_passes_either_side_a_stepover_apart_along_the_surface() {
        let surface = groove(30.0, false);
        let p = pencil(&PencilOp { stepovers: 2, stepover: Some(1.0), ..op() }, &surface, &ball(1, 6.0)).unwrap();
        // In the middle of the groove's length, the passes cross at the groove
        // and one and two stepovers away along the tips' plane, which rises at
        // 30 degrees: k cos 30 across in Y.
        let ys: Vec<f64> = cuts(&p).iter().filter(|q| (q[0] - 20.0).abs() < 2.0).map(|q| (q[1] - 0.37).abs()).collect();
        let step = 30f64.to_radians().cos();
        for k in 0..=2 {
            assert!(ys.iter().any(|y| (y - k as f64 * step).abs() < 0.06), "no pass {k} stepovers out: {ys:?}");
        }
    }

    #[test]
    fn pencil_refuses_bad_input() {
        let surface = groove(30.0, false);
        let tool = ball(1, 6.0);
        assert!(pencil(&PencilOp { bitangency_angle: Some(60.0), ..op() }, &surface, &tool).is_err());
        assert!(pencil(&PencilOp { bitangency_angle: Some(f64::NAN), ..op() }, &surface, &tool).is_err());
        assert!(pencil(&PencilOp { stepovers: 1000, ..op() }, &surface, &tool).is_err());
        assert!(pencil(&PencilOp { stepover: Some(-1.0), ..op() }, &surface, &tool).is_err());
    }
}
