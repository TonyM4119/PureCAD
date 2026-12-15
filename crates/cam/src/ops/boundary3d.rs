// SPDX-License-Identifier: MIT
//! Machining boundaries of the 3D operations (PureCAD's CAM roadmap, phase
//! 2): the outline of the bodies seen from above (their silhouette), and a
//! boundary moved in or out for the tool's containment.
//!
//! - **Silhouette:** the places in XY over which some triangle of the
//!   bodies lies, found on a grid and their edges by bisection to a
//!   thousandth of its step (the contours of [`super::zlevel`]), drawn
//!   within the tolerance. Of several outlines the one with the largest
//!   area is the boundary, with the holes inside it.
//! - **Containment:** the boundary grown (or shrunk, with a negative
//!   distance) by the tool's radius and any further offset; of the pieces a
//!   shrinking leaves, the largest.

use cavalier_contours::shape_algorithms::ShapeOffsetOptions;

use super::pocket::{is_empty, region_shape};
use super::roughing::{outline, regions_of};
use super::surface::{Surface, SurfaceCutter};
use super::zlevel::{Grid, free_chains, simplified_loop};
use crate::CamError;
use crate::geom::Region;

/// The most nodes of a silhouette's grid.
const MAX_NODES: usize = 4_000_000;

/// The bodies' outline seen from above, within `tolerance` (mm).
pub fn silhouette(surface: &Surface, tolerance: f64) -> Result<Region, CamError> {
    if !(tolerance.is_finite() && tolerance > 0.0) {
        return Err(CamError::new("The tolerance must be more than zero."));
    }
    let (min, max) = surface.bounds();
    let size = (max[0] - min[0]).max(max[1] - min[1]);
    // A cell's diagonal within a few tolerances, and at most 2000 across.
    let h = (tolerance * 4.0).max(size / 2000.0).max(1e-3);
    let grid = Grid::covering([min[0], min[1]], [max[0], max[1]], h)?;
    if grid.nx * grid.ny > MAX_NODES {
        return Err(CamError::new("The bodies are too large for a silhouette at this tolerance."));
    }
    let probe = SurfaceCutter::flat(1e-6);
    let covered = |p: [f64; 2]| surface.drop_cutter(&probe, p).is_some();
    let blocked: Vec<bool> = grid.nodes().into_iter().map(|p| !covered(p)).collect();
    let is_blocked = |p: [f64; 2]| !covered(p);
    let loops: Vec<cavalier_contours::polyline::Polyline<f64>> = free_chains(&grid, &blocked, &is_blocked, h * 1e-3)
        .into_iter()
        .filter(|c| c.closed)
        .filter_map(|c| outline(&c.points, &simplified_loop(&c.points, tolerance)))
        .map(|c| c.to_pline())
        .collect();
    let shape = cavalier_contours::shape_algorithms::Shape::from_plines(loops);
    regions_of(&shape)
        .into_iter()
        .max_by(|a, b| a.outer.area().abs().total_cmp(&b.outer.area().abs()))
        .ok_or_else(|| CamError::new("The bodies have no outline seen from above."))
}

/// The region grown by `distance` (mm; shrunk when negative); of the pieces
/// left, the largest.
pub fn offset_region(region: &Region, distance: f64) -> Result<Region, CamError> {
    region.validate().map_err(CamError::new)?;
    if !distance.is_finite() || distance.abs() > 10_000.0 {
        return Err(CamError::new("The boundary's offset must be a number within 10 m."));
    }
    if distance.abs() < 1e-9 {
        return Ok(region.clone());
    }
    let moved = region_shape(region).parallel_offset(-distance, &ShapeOffsetOptions::default());
    if is_empty(&moved) {
        return Err(CamError::new("The boundary has no room left for the tool."));
    }
    regions_of(&moved)
        .into_iter()
        .max_by(|a, b| a.outer.area().abs().total_cmp(&b.outer.area().abs()))
        .ok_or_else(|| CamError::new("The boundary has no room left for the tool."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::TriMesh;
    use crate::geom::Contour;
    use crate::ops::path::Area;

    #[test]
    fn the_silhouette_of_a_frame_is_its_outline_with_its_hole() {
        // A square frame seen from above: 0 to 30 outside, 10 to 20 inside, at
        // Z 0 (eight triangles round the hole).
        let p = |x: f64, y: f64| [x, y, 0.0];
        let quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| [[a, b, c], [a, c, d]];
        let mut tris = Vec::new();
        tris.extend(quad(p(0.0, 0.0), p(30.0, 0.0), p(30.0, 10.0), p(0.0, 10.0)));
        tris.extend(quad(p(0.0, 20.0), p(30.0, 20.0), p(30.0, 30.0), p(0.0, 30.0)));
        tris.extend(quad(p(0.0, 10.0), p(10.0, 10.0), p(10.0, 20.0), p(0.0, 20.0)));
        tris.extend(quad(p(20.0, 10.0), p(30.0, 10.0), p(30.0, 20.0), p(20.0, 20.0)));
        let mut mesh = TriMesh::default();
        for t in &tris {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend_from_slice(t);
            mesh.triangles.push([base, base + 1, base + 2]);
        }
        let surface = Surface::new(&mesh).unwrap();
        let region = silhouette(&surface, 0.01).unwrap();
        assert_eq!(region.islands.len(), 1);
        assert!((region.outer.area().abs() - 900.0).abs() < 1.0, "{}", region.outer.area());
        assert!((region.islands[0].area().abs() - 100.0).abs() < 1.0, "{}", region.islands[0].area());
        let area = Area::of_region(&region);
        assert!(area.contains([5.0, 5.0]) && !area.contains([15.0, 15.0]) && !area.contains([31.0, 5.0]));
    }

    #[test]
    fn a_boundary_moves_out_and_in_by_the_distance() {
        let square = Region::new(Contour::rectangle([0.0, 0.0], [20.0, 10.0]), Vec::new());
        // In by 3: 14 by 4.
        let inside = offset_region(&square, -3.0).unwrap();
        assert!((inside.outer.area().abs() - 56.0).abs() < 1e-6);
        // Out by 3: the square grown with rounded corners, 26 x 16 less the
        // corners' squares plus their quarter circles.
        let outside = offset_region(&square, 3.0).unwrap();
        let want = 26.0 * 16.0 - 4.0 * 9.0 + std::f64::consts::PI * 9.0;
        assert!((outside.outer.area().abs() - want).abs() < 1e-6, "{}", outside.outer.area());
        assert!(offset_region(&square, -6.0).is_err(), "no room");
        assert!(offset_region(&square, f64::NAN).is_err());
        assert_eq!(offset_region(&square, 0.0).unwrap(), square);
    }
}
