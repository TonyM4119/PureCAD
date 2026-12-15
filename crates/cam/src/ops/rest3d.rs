// SPDX-License-Identifier: MIT
//! 3D rest machining (PureCAD's CAM roadmap, phase 2): a 3D operation cuts
//! only where material is left, measured on the height-map stock of the
//! simulation ([`crate::stock`]).
//!
//! - **What is left** is the stock as the earlier operations left it (the
//!   caller sweeps their toolpaths over the stock), or as a reference tool
//!   would leave the bodies if it finished them exactly
//!   ([`left_by_tool`]): that tool dropped onto the surface along every
//!   row of the stock's grid and swept from node to node.
//! - **The rest** ([`rest_only`]): the operation's own toolpath is swept
//!   over that stock in order, its fed moves in pieces at most half the
//!   tool's radius long; a piece is cut when it takes more than the
//!   threshold off somewhere (what its own earlier passes took counts),
//!   and with it the piece before and after it on the same cut so that
//!   the tool comes in and goes out along the surface. Between the pieces
//!   cut the tool goes up to the retract height and comes down at the
//!   plunge feed.

use super::Heights;
use super::surface::{Surface, SurfaceCutter};
use super::zlevel::travel;
use crate::CamError;
use crate::stock::{Cutter, HeightMap};
use crate::tool::{Cutting, Tool};
use crate::toolpath::{Move, P3, PathBuilder, Toolpath};

/// The most pieces a toolpath is cut into for rest machining.
const MAX_PIECES: usize = 20_000_000;

/// The stock a reference tool leaves when it finishes the bodies exactly
/// from `stock` (see the module documentation); `stock_to_leave` keeps it
/// that far off them.
pub fn left_by_tool(surface: &Surface, reference: &Tool, stock: &HeightMap, stock_to_leave: f64) -> Result<HeightMap, CamError> {
    let drop = SurfaceCutter::of_tool(reference)?;
    if !(stock_to_leave.is_finite() && stock_to_leave >= 0.0) {
        return Err(CamError::new("The stock to leave must be zero or more."));
    }
    let grown = drop.grown(stock_to_leave);
    let sweep = Cutter::of(reference);
    let mut map = stock.clone();
    let g = map.grid;
    for j in 0..g.ny {
        let y = g.y(j);
        let mut last: Option<P3> = None;
        for i in 0..g.nx {
            let x = g.x(i);
            // Where nothing is under it the tool goes down to the stock's
            // bottom.
            let z = surface.drop_cutter(&grown, [x, y]).map_or(map.bottom, |c| (c.z + stock_to_leave).max(map.bottom));
            let at = [x, y, z];
            map.cut_line(&sweep, last.unwrap_or(at), at);
            last = Some(at);
        }
    }
    Ok(map)
}

/// A piece of a fed move: from, to and its feed; an arc kept whole.
#[derive(Clone, Debug)]
struct Piece {
    from: P3,
    m: Move,
    /// The piece follows the one before it without a rapid between.
    joined: bool,
    cut: bool,
}

/// The toolpath cut down to where it takes more than `threshold` off the
/// stock (see the module documentation).
pub fn rest_only(
    path: &Toolpath,
    stock: &HeightMap,
    tool: &Tool,
    heights: &Heights,
    cutting: &Cutting,
    threshold: f64,
) -> Result<Toolpath, CamError> {
    tool.validate().map_err(CamError::new)?;
    cutting.validate().map_err(CamError::new)?;
    if !(threshold.is_finite() && threshold >= 0.0) {
        return Err(CamError::new("The rest material threshold must be zero or more."));
    }
    let cutter = Cutter::of(tool);
    let longest = (tool.radius() / 2.0).max(stock.grid.step[0].min(stock.grid.step[1]));
    let mut map = stock.clone();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at: Option<P3> = None;
    let mut joined = false;
    for m in &path.moves {
        let Some(from) = at else {
            at = Some(m.to());
            continue;
        };
        match *m {
            Move::Rapid { to } => {
                // The rapids are the operation's own way between cuts; they
                // are made again between the pieces kept.
                joined = false;
                at = Some(to);
            }
            Move::Line { to, feed } => {
                let length = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
                let n = ((length / longest).ceil() as usize).max(1);
                if pieces.len() + n > MAX_PIECES {
                    return Err(CamError::new("The toolpath is too long for rest machining."));
                }
                let mut a = from;
                for k in 1..=n {
                    let s = k as f64 / n as f64;
                    let b: P3 = std::array::from_fn(|c| from[c] + (to[c] - from[c]) * s);
                    let removal = map.cut_line(&cutter, a, b);
                    pieces.push(Piece { from: a, m: Move::Line { to: b, feed }, joined, cut: removal.cut(threshold) });
                    joined = true;
                    a = b;
                }
                at = Some(to);
            }
            Move::Arc { .. } => {
                let cut = map.cut_move(&cutter, from, m).iter().any(|r| r.cut(threshold));
                pieces.push(Piece { from, m: *m, joined, cut });
                joined = true;
                at = Some(m.to());
            }
        }
    }
    // The piece before and after each piece cut, on the same cut.
    let cut: Vec<bool> = (0..pieces.len())
        .map(|k| pieces[k].cut || (pieces[k].joined && k > 0 && pieces[k - 1].cut) || pieces.get(k + 1).is_some_and(|next| next.joined && next.cut))
        .collect();
    let mut b = PathBuilder::new();
    let mut on = false;
    for (k, p) in pieces.iter().enumerate() {
        if !cut[k] {
            on = false;
            continue;
        }
        if !(on && p.joined) {
            let xy = [p.from[0], p.from[1]];
            if b.at().is_none() {
                travel(&mut b, xy, heights.clearance);
            }
            travel(&mut b, xy, heights.retract);
            b.line(p.from, cutting.plunge_feed);
        }
        match p.m {
            Move::Line { to, feed } => b.line(to, feed),
            Move::Arc { to, center, ccw, feed } => b.arc(to, center, ccw, feed),
            Move::Rapid { to } => b.rapid(to),
        }
        on = true;
    }
    let Some(end) = b.at() else {
        return Err(CamError::new("No material is left for the operation to cut."));
    };
    b.rapid([end[0], end[1], heights.clearance]);
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::raster::tests::{ball, cutting};
    use crate::ops::raster::{RasterOp, raster};
    use crate::stock::Grid;

    fn plane() -> Surface {
        let mut mesh = crate::collision::TriMesh::default();
        mesh.vertices = vec![[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 40.0, 0.0], [0.0, 40.0, 0.0]];
        mesh.triangles = vec![[0, 1, 2], [0, 2, 3]];
        Surface::new(&mesh).unwrap()
    }

    fn heights() -> Heights {
        Heights { clearance: 30.0, retract: 20.0 }
    }

    fn finishing(surface: &Surface, tool: &Tool) -> Toolpath {
        let op = RasterOp {
            boundary: None,
            angle: 0.0,
            stepover: Some(1.0),
            max_slope: None,
            top: 10.0,
            bottom: -5.0,
            heights: heights(),
            stock_to_leave: 0.0,
            cutting: cutting(),
            tolerance: Some(0.01),
            contact_boundary: None,
        };
        raster(&op, surface, tool).unwrap()
    }

    fn cut_points(p: &Toolpath) -> Vec<P3> {
        p.moves.iter().filter_map(|m| if let Move::Line { to, .. } = m { Some(*to) } else { None }).collect()
    }

    #[test]
    fn only_the_material_left_on_a_finished_plane_is_cut_again() {
        let surface = plane();
        let tool = ball(1, 4.0);
        // The plane already finished, but for a strip 1 mm high from X 10 to
        // 12.
        let mut stock = HeightMap::flat(Grid::covering([0.0, 0.0], [40.0, 40.0], 0.25), -5.0, 0.0);
        for j in 0..stock.grid.ny {
            for i in 0..stock.grid.nx {
                if (10.0..=12.0).contains(&stock.grid.x(i)) {
                    let k = stock.grid.index(i, j);
                    stock.z[k] = 1.0;
                }
            }
        }
        let path = finishing(&surface, &tool);
        let rest = rest_only(&path, &stock, &tool, &heights(), &cutting(), 0.01).unwrap();
        let points = cut_points(&rest);
        assert!(!points.is_empty());
        // The ball reaches the strip from 2 mm either side, and a piece (at
        // most 1 mm) comes in and goes out with it.
        for q in &points {
            assert!(q[0] > 10.0 - 2.0 - 2.0 - 1e-6 && q[0] < 12.0 + 2.0 + 2.0 + 1e-6, "{q:?} cuts nothing");
        }
        assert!(points.iter().any(|q| (q[0] - 11.0).abs() < 0.6), "the strip itself is cut");
        assert!(rest.cut_length() < path.cut_length() / 2.0, "less than the whole finishing");
        // A finished plane leaves nothing.
        let done = HeightMap::flat(stock.grid, -5.0, 0.0);
        assert!(rest_only(&path, &done, &tool, &heights(), &cutting(), 0.01).is_err());
    }

    #[test]
    fn a_smaller_ball_cuts_only_what_a_larger_one_left_in_a_groove() {
        // A groove of planes 30 degrees from level along X at y = 20. A ball
        // of radius 5 resting in it touches each plane 5 sin 30 = 2.5 mm from
        // the groove's line: beyond that it finished the planes.
        let t = 30f64.to_radians().tan();
        let mut mesh = crate::collision::TriMesh::default();
        for &x in &[0.0, 40.0] {
            for &y in &[0.0, 20.0, 40.0] {
                mesh.vertices.push([x, y, (y - 20.0f64).abs() * t]);
            }
        }
        mesh.triangles = vec![[0, 3, 4], [0, 4, 1], [1, 4, 5], [1, 5, 2]];
        let surface = Surface::new(&mesh).unwrap();
        let stock = HeightMap::flat(Grid::covering([0.0, 0.0], [40.0, 40.0], 0.2), -5.0, 15.0);
        let left = left_by_tool(&surface, &ball(9, 10.0), &stock, 0.0).unwrap();
        // Over the groove's line the large ball's tip stood 5 / cos 30 - 5
        // above it.
        let lowest = left.height_at(20.0, 20.0).unwrap();
        assert!((lowest - (5.0 / 30f64.to_radians().cos() - 5.0)).abs() < 0.01, "{lowest}");
        // On the planes far from the groove the stock is the plane.
        assert!((left.height_at(20.0, 30.0).unwrap() - 10.0 * t).abs() < 0.01);
        let small = ball(1, 2.0);
        let path = finishing(&surface, &small);
        let rest = rest_only(&path, &left, &small, &heights(), &cutting(), 0.01).unwrap();
        let points = cut_points(&rest);
        assert!(points.iter().any(|q| (q[1] - 20.0).abs() < 0.5), "the groove's line is cut");
        for q in &points {
            // 2.5 mm of rest either side, the small ball's radius and a
            // piece (half a millimetre) in and out.
            assert!((q[1] - 20.0).abs() < 2.5 + 1.0 + 1.0, "{q:?} is on a finished plane");
        }
    }

    #[test]
    fn rest_refuses_bad_input() {
        let surface = plane();
        let tool = ball(1, 4.0);
        let stock = HeightMap::flat(Grid::covering([0.0, 0.0], [40.0, 40.0], 0.5), -5.0, 1.0);
        let path = finishing(&surface, &tool);
        assert!(rest_only(&path, &stock, &tool, &heights(), &cutting(), f64::NAN).is_err());
        assert!(rest_only(&path, &stock, &tool, &heights(), &cutting(), -1.0).is_err());
        assert!(left_by_tool(&surface, &tool, &stock, -1.0).is_err());
        let mut drill = tool.clone();
        drill.shape = crate::tool::ToolShape::Drill { point_angle: 118.0 };
        assert!(left_by_tool(&surface, &drill, &stock, 0.0).is_err());
    }
}
