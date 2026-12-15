// SPDX-License-Identifier: MIT
//! 2D Chamfer (PureCAD's CAM roadmap, phase 1): a V-bit or chamfer mill
//! run once round the top edges of outlines, its flank on the chamfer.
//!
//! The tool's cone makes the half of its included angle `a` with the
//! upright, and its tip has a radius `t` (a flat tip; 0 for a point). For
//! a chamfer `w` wide across the top at that angle, the flank runs from
//! the top `w` in from the edge down to the wall `w / tan(a)` below the
//! top. With the tip a further `o` below that (the tip offset, so the
//! edge's corner is cut clean), the tool's center is `t + o tan(a)` off
//! the edge on the waste side and its tip `w / tan(a) + o` below the top;
//! the cone is `t + w + o tan(a)` in radius at the top, which must be
//! within the tool's.

use serde::{Deserialize, Serialize};

use super::contour::{ContourOp, Side, contour};
use super::entry::Entry;
use super::{Depths, Direction, Heights};
use crate::CamError;
use crate::geom::Contour;
use crate::tool::{Cutting, Tool, ToolShape};
use crate::toolpath::Toolpath;

/// A 2D chamfer operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChamferOp {
    pub contours: Vec<Contour>,
    /// Outside the outlines (a part's edges) or inside them (a pocket's
    /// or a hole's).
    pub side: Side,
    /// The chamfer's width across the top (mm).
    pub width: f64,
    /// How far the tip goes below the chamfer's lower edge (mm).
    #[serde(default)]
    pub tip_offset: f64,
    /// The Z of the edges' top.
    pub top: f64,
    pub heights: Heights,
    pub cutting: Cutting,
    #[serde(default)]
    pub direction: Direction,
}

/// The tool center's distance from the edge and the tip's depth below the
/// top: `(offset, depth)`.
pub fn chamfer_placement(op: &ChamferOp, tool: &Tool) -> Result<(f64, f64), CamError> {
    let ToolShape::VBit { angle, tip_diameter } = tool.shape else {
        return Err(CamError::new("A chamfer needs a V-bit or chamfer mill."));
    };
    if !(angle.is_finite() && angle > 0.0 && angle < 180.0) {
        return Err(CamError::new("The tool's angle must be more than 0 and less than 180 degrees."));
    }
    if !(op.width.is_finite() && op.width > 0.0) {
        return Err(CamError::new("The chamfer's width must be more than zero."));
    }
    if !(op.tip_offset.is_finite() && op.tip_offset >= 0.0) {
        return Err(CamError::new("The tip offset must be zero or more."));
    }
    let tan = (angle.to_radians() / 2.0).tan();
    let tip = tip_diameter.max(0.0) / 2.0;
    let offset = tip + op.tip_offset * tan;
    let depth = op.width / tan + op.tip_offset;
    if tip + op.width + op.tip_offset * tan > tool.radius() + 1e-9 {
        return Err(CamError::new("The chamfer is wider than the tool's cone reaches."));
    }
    Ok((offset, depth))
}

/// The toolpath of a 2D chamfer.
pub fn chamfer(op: &ChamferOp, tool: &Tool) -> Result<Toolpath, CamError> {
    if op.side == Side::On {
        return Err(CamError::new("A chamfer is cut outside or inside the outlines."));
    }
    let (offset, depth) = chamfer_placement(op, tool)?;
    // The contour places the tool center `radius + stock to leave` off the
    // outline: a flat stand-in of the tool's size and a stock to leave that
    // brings it to the chamfer's offset. With no offset at all the center
    // runs on the edges, each the way climb milling takes it.
    let flat = Tool { shape: ToolShape::FlatEndMill, ..tool.clone() };
    let (side, contours, stock_to_leave) = if offset < 1e-6 {
        let ccw = op.side == Side::Inside;
        let ccw = if op.direction == Direction::Climb { ccw } else { !ccw };
        (Side::On, op.contours.iter().map(|c| c.oriented(ccw)).collect(), 0.0)
    } else {
        (op.side, op.contours.clone(), offset - flat.radius())
    };
    let c = ContourOp {
        contours,
        side,
        direction: if side == Side::On { Direction::Climb } else { op.direction },
        depths: Depths { top: op.top, bottom: op.top - depth, step_down: depth + 1.0 },
        heights: op.heights,
        stock_to_leave,
        cutting: op.cutting,
        entry: Entry::Plunge,
        tabs: None,
        lead: None,
        links: Default::default(),
        starts: Vec::new(),
        both_ways: false,
        overlap: 0.0,
    };
    contour(&c, &flat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn v_bit(angle: f64, tip: f64) -> Tool {
        let mut t = Tool::flat_end_mill(4, 12.0);
        t.shape = ToolShape::VBit { angle, tip_diameter: tip };
        t
    }

    fn op(side: Side, width: f64, tip_offset: f64) -> ChamferOp {
        ChamferOp {
            contours: vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])],
            side,
            width,
            tip_offset,
            top: 0.0,
            heights: Heights { clearance: 10.0, retract: 2.0 },
            cutting: Cutting { spindle_rpm: 12000.0, feed: 800.0, plunge_feed: 200.0 },
            direction: Direction::Climb,
        }
    }

    #[test]
    fn a_90_degree_bit_places_its_tip_by_the_width_and_the_tip_offset() {
        // 90 degrees: tan 45 = 1. A 1 mm chamfer with a 0.5 mm tip offset
        // and a sharp point: the center 0.5 mm off the edge, the tip 1.5 mm
        // down.
        let (o, d) = chamfer_placement(&op(Side::Outside, 1.0, 0.5), &v_bit(90.0, 0.0)).unwrap();
        assert!((o - 0.5).abs() < 1e-12 && (d - 1.5).abs() < 1e-12);
        // A 60 degree bit with a 0.2 mm flat: tan 30 = 0.57735; the tip
        // 1 / 0.57735 = 1.732 mm below the top, the center 0.1 mm off.
        let (o, d) = chamfer_placement(&op(Side::Outside, 1.0, 0.0), &v_bit(60.0, 0.2)).unwrap();
        assert!((o - 0.1).abs() < 1e-12 && (d - 3f64.sqrt()).abs() < 1e-9);
        // Wider than the cone reaches (6 mm at the top) is refused, and an
        // end mill is no chamfer tool.
        assert!(chamfer_placement(&op(Side::Outside, 7.0, 0.0), &v_bit(90.0, 0.0)).is_err());
        assert!(chamfer_placement(&op(Side::Outside, 1.0, 0.0), &Tool::flat_end_mill(1, 6.0)).is_err());
    }

    #[test]
    fn the_chamfer_runs_once_round_the_edge_at_the_tips_depth() {
        let p = chamfer(&op(Side::Outside, 1.0, 0.5), &v_bit(90.0, 0.0)).unwrap();
        let cuts: Vec<[f64; 3]> = p.moves.iter().filter(|m| !matches!(m, Move::Rapid { .. })).map(Move::to).collect();
        assert!(cuts.iter().all(|c| (c[2] + 1.5).abs() < 1e-9), "{cuts:?}");
        // Half a millimetre outside the rectangle.
        let (min, max) = p.bounds().unwrap();
        assert!((min[0] + 0.5).abs() < 1e-6 && (max[0] - 40.5).abs() < 1e-6, "{min:?} {max:?}");
        // Inside: half a millimetre in.
        let p = chamfer(&op(Side::Inside, 1.0, 0.5), &v_bit(90.0, 0.0)).unwrap();
        let (min, max) = p.bounds().unwrap();
        assert!((min[0] - 0.5).abs() < 1e-6 && (max[1] - 19.5).abs() < 1e-6, "{min:?} {max:?}");
        // No offset: the point on the edge, clockwise round the outside.
        let p = chamfer(&op(Side::Outside, 1.0, 0.0), &v_bit(90.0, 0.0)).unwrap();
        let (min, max) = p.bounds().unwrap();
        assert!(min[0].abs() < 1e-9 && (max[0] - 40.0).abs() < 1e-9);
        assert!((min[2] + 1.0).abs() < 1e-9);
    }
}
