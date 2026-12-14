// SPDX-License-Identifier: MIT
//! What scallop and pencil finishing share (PureCAD's CAM roadmap, phase
//! 2): the cutter dropped at the nodes of a grid, and distances measured
//! along the surface the tool's tip rides on.
//!
//! **Resting heights.** At each node the tool (grown by the stock to
//! leave) is dropped with the exact drop-cutter of [`super::surface`]; the
//! node keeps the tip's height and the surface's normal at the contact, or
//! the floor where nothing is under the tool.
//!
//! **Distances along the surface.** From some nodes (the seeds, each with
//! a distance of its own) the shortest way to every node inside the
//! boundary is found over the grid (Dijkstra), each step to one of the
//! sixteen nodes round a node (the eight next to it and the eight a
//! knight's move away) as long as the straight line in 3D between the two
//! tips. A way over a plane is then within 2.6 % of the straight line on
//! it (the steps' directions are at most 13.3 degrees apart), and exact
//! along the grid's rows, columns and diagonals.
//!
//! **Levels.** The places where the distance is a given value are found
//! as the edges of the area where it is at least that much (the contours
//! of [`super::zlevel::free_chains`]), the distance taken bilinearly
//! between the nodes.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::path::Area;
use super::raster::Probe;
use super::surface::Contact;
use super::zlevel::{Chain, Grid, free_chains};
use crate::CamError;

/// The most nodes a scallop or pencil grid may have: each is a drop of the
/// tool.
pub(crate) const MAX_NODES: usize = 4_000_000;

/// The tool dropped at a grid's nodes.
pub(crate) struct DropGrid {
    pub grid: Grid,
    /// The tip's height (stock to leave included), the floor where nothing
    /// is under the tool.
    pub z: Vec<f64>,
    /// Where the tool rests on the bodies, the contact; none on the floor.
    pub contact: Vec<Option<Contact>>,
    /// Whether the node is inside the boundary.
    pub inside: Vec<bool>,
}

impl DropGrid {
    /// The tool dropped at every node of a grid `h` apart over the box
    /// `[min, max]`.
    pub(crate) fn new(probe: &Probe, area: &Area, min: [f64; 2], max: [f64; 2], h: f64) -> Result<DropGrid, CamError> {
        let grid = Grid::covering(min, max, h)?;
        if grid.nx * grid.ny > MAX_NODES {
            return Err(CamError::new("The area is too large for this stepover and tolerance: raise them or pick a smaller boundary."));
        }
        let nodes = grid.nodes();
        let mut z = Vec::with_capacity(nodes.len());
        let mut contact = Vec::with_capacity(nodes.len());
        let mut inside = Vec::with_capacity(nodes.len());
        for xy in nodes {
            let (tip, c) = drop_at(probe, xy);
            z.push(tip);
            contact.push(c);
            inside.push(area.contains(xy));
        }
        Ok(DropGrid { grid, z, contact, inside })
    }

    pub(crate) fn index(&self, i: usize, j: usize) -> usize {
        j * self.grid.nx + i
    }

    /// The tip's place at a node.
    pub(crate) fn tip(&self, k: usize) -> [f64; 3] {
        let (i, j) = (k % self.grid.nx, k / self.grid.nx);
        let p = self.grid.node(i, j);
        [p[0], p[1], self.z[k]]
    }
}

/// The tip's height at `xy` (stock to leave included) and the contact; the
/// floor and none where nothing is under the tool.
pub(crate) fn drop_at(probe: &Probe, xy: [f64; 2]) -> (f64, Option<Contact>) {
    match probe.surface.drop_cutter(&probe.cutter, xy) {
        Some(c) if c.z + probe.lift > probe.floor => (c.z + probe.lift, Some(c)),
        _ => (probe.floor, None),
    }
}

/// The steps of the distance search: the eight nodes next to a node and
/// the eight a knight's move away.
const STEPS: [(i64, i64); 16] =
    [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1), (2, 1), (2, -1), (-2, 1), (-2, -1), (1, 2), (1, -2), (-1, 2), (-1, -2)];

/// The shortest distance along the tips' surface from the seeds (node,
/// distance) to every node inside the boundary (see the module
/// documentation); infinite where no way reaches.
pub(crate) fn distances(g: &DropGrid, seeds: &[(usize, f64)]) -> Vec<f64> {
    let n = g.z.len();
    let mut dist = vec![f64::INFINITY; n];
    // Distances are never negative, so their bits sort as they do.
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
    for &(k, d) in seeds {
        if k < n && d.is_finite() && d >= 0.0 && d < dist[k] {
            dist[k] = d;
            heap.push(Reverse((d.to_bits(), k)));
        }
    }
    let (nx, ny) = (g.grid.nx as i64, g.grid.ny as i64);
    let h = g.grid.h;
    while let Some(Reverse((bits, k))) = heap.pop() {
        let d = f64::from_bits(bits);
        if d > dist[k] {
            continue;
        }
        let (i, j) = ((k as i64) % nx, (k as i64) / nx);
        for (di, dj) in STEPS {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= nx || b >= ny {
                continue;
            }
            let m = (b * nx + a) as usize;
            if !g.inside[m] {
                continue;
            }
            let dz = g.z[m] - g.z[k];
            let step = ((di * di + dj * dj) as f64 * h * h + dz * dz).sqrt();
            let next = d + step;
            if next < dist[m] {
                dist[m] = next;
                heap.push(Reverse((next.to_bits(), m)));
            }
        }
    }
    dist
}

/// A field on the grid's nodes taken bilinearly between them.
pub(crate) fn bilinear(grid: &Grid, field: &[f64], p: [f64; 2]) -> f64 {
    let fx = ((p[0] - grid.x0) / grid.h).clamp(0.0, (grid.nx - 1) as f64);
    let fy = ((p[1] - grid.y0) / grid.h).clamp(0.0, (grid.ny - 1) as f64);
    let i = (fx.floor() as usize).min(grid.nx.saturating_sub(2));
    let j = (fy.floor() as usize).min(grid.ny.saturating_sub(2));
    let (tx, ty) = (fx - i as f64, fy - j as f64);
    let at = |a: usize, b: usize| field.get(b * grid.nx + a).copied().unwrap_or(f64::INFINITY);
    let v00 = at(i, j);
    let v10 = at(i + 1, j);
    let v01 = at(i, j + 1);
    let v11 = at(i + 1, j + 1);
    // Where a corner is out of reach the nearest corner's value stands.
    if !(v00.is_finite() && v10.is_finite() && v01.is_finite() && v11.is_finite()) {
        let ni = if tx < 0.5 { i } else { i + 1 };
        let nj = if ty < 0.5 { j } else { j + 1 };
        return at(ni, nj);
    }
    v00 * (1.0 - tx) * (1.0 - ty) + v10 * tx * (1.0 - ty) + v01 * (1.0 - tx) * ty + v11 * tx * ty
}

/// The places where `field` is `level`: the edges of the area where it is
/// at least that much (free) and the boundary holds, keeping that area on
/// their left.
pub(crate) fn level_chains(g: &DropGrid, area: &Area, field: &[f64], level: f64) -> Vec<Chain> {
    let blocked: Vec<bool> = field.iter().zip(&g.inside).map(|(&d, &inside)| !inside || !(d >= level)).collect();
    let is_blocked = |p: [f64; 2]| !area.contains(p) || !(bilinear(&g.grid, field, p) >= level);
    free_chains(&g.grid, &blocked, &is_blocked, g.grid.h * 1e-4)
}
