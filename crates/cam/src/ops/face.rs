// SPDX-License-Identifier: MIT
//! Facing: the stock's top is flattened down to a height by rows back and
//! forth along X across a rectangle, the turns outside it; or, when
//! asked, adaptively by loops from the outside in (`adaptive`).
//!
//! **Stock contours** (`regions`, Fusion's Stock Contours): only where
//! there is material to face. The rows then cover the regions, and along
//! a row the tool cuts only where it is over one (its center within its
//! radius of it), running 1 mm past each end. Over a gap wider than the
//! tool's radius it goes up to the retract height and comes down again
//! past it; a row whose first cut starts more than two stepovers from
//! where the last row ended is reached the same way.

use serde::{Deserialize, Serialize};

use super::adaptive::{Adaptive, adaptive_face};
use super::path::{inside_region, region_distance};
use super::{Depths, Direction, Heights, check_mill};
use crate::CamError;
use crate::geom::Region;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// A facing operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceOp {
    /// The corners of the area to face (usually the stock's outline).
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub depths: Depths,
    pub heights: Heights,
    /// The distance between rows (mm), at most the diameter; `None`: 60 %
    /// of the diameter.
    #[serde(default)]
    pub stepover: Option<f64>,
    pub cutting: Cutting,
    /// The way round the adaptive loops (the rows go both ways).
    #[serde(default)]
    pub direction: Direction,
    /// Clear by loops from the outside in that keep the engagement within
    /// a limit, instead of the rows.
    #[serde(default)]
    pub adaptive: Option<Adaptive>,
    /// Where the material to face is (Fusion's Stock Contours); none: the
    /// whole rectangle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
}

/// How far past the material a row's cut starts and ends (mm).
const RUN_OUT: f64 = 1.0;

/// The stretches of the row at `y` from `left` to `right` where a tool of
/// radius `r` is over a region: (start, end) in X, each run out past the
/// material, the ones closer than the radius joined.
fn spans(regions: &[Region], y: f64, left: f64, right: f64, r: f64) -> Vec<(f64, f64)> {
    let over = |x: f64| regions.iter().any(|g| inside_region(g, [x, y]) || region_distance(g, [x, y]) < r);
    // Where `over` changes between a and b (a's value differs from b's).
    let edge = |mut a: f64, mut b: f64| {
        let at_a = over(a);
        for _ in 0..40 {
            let m = (a + b) / 2.0;
            if over(m) == at_a {
                a = m;
            } else {
                b = m;
            }
        }
        (a + b) / 2.0
    };
    let step = (r / 4.0).clamp(0.05, 2.0);
    let n = (((right - left) / step).ceil() as usize).clamp(1, 1 << 20);
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut start: Option<f64> = None;
    let mut last = left;
    let mut was = false;
    for i in 0..=n {
        let x = left + (right - left) * i as f64 / n as f64;
        let now = over(x);
        if now != was {
            let e = if i == 0 { x } else { edge(last, x) };
            if now {
                start = Some(e);
            } else if let Some(a) = start.take() {
                out.push((a - RUN_OUT, e + RUN_OUT));
            }
        }
        was = now;
        last = x;
    }
    if let Some(a) = start {
        out.push((a - RUN_OUT, right));
    }
    // A gap narrower than the radius is cut across rather than jumped.
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for (a, b) in out {
        match joined.last_mut() {
            Some(prev) if a - prev.1 < r => prev.1 = prev.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    joined
}

/// The toolpath of a facing operation.
pub fn face(op: &FaceOp, tool: &Tool) -> Result<Toolpath, CamError> {
    if let Some(a) = &op.adaptive {
        return adaptive_face(op, tool, a);
    }
    check_mill(tool, &op.cutting, &op.depths)?;
    op.heights.validate(op.depths.top)?;
    let levels = op.depths.levels()?;
    let s = op.stepover.unwrap_or(tool.diameter * 0.6);
    if !(s.is_finite() && s > 0.0 && s <= tool.diameter + 1e-9) {
        return Err(CamError::new("The stepover must be more than zero and not more than the tool's diameter."));
    }
    let (mut x0, mut x1) = (op.min[0].min(op.max[0]), op.min[0].max(op.max[0]));
    let (mut y0, mut y1) = (op.min[1].min(op.max[1]), op.min[1].max(op.max[1]));
    if !op.regions.is_empty() {
        for g in &op.regions {
            g.validate().map_err(CamError::new)?;
        }
        // The rows cover the stock contours.
        let points = op.regions.iter().flat_map(|g| g.outer.segments()).flat_map(|seg| [seg.start, seg.end]);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in points {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        if !lo[0].is_finite() {
            return Err(CamError::new("The stock contours are empty."));
        }
        (x0, x1, y0, y1) = (lo[0], hi[0], lo[1], hi[1]);
    }
    if x1 - x0 <= 0.0 || y1 - y0 <= 0.0 {
        return Err(CamError::new("The area to face is empty."));
    }
    let r = tool.radius();
    if !op.regions.is_empty() {
        return face_regions(op, tool, &levels, s, [x0, x1, y0, y1]);
    }
    // Rows from edge to edge with the tool center on each edge, no more
    // than the stepover apart; the rows start and end clear of the area.
    let rows = ((y1 - y0) / s - 1e-9).ceil().max(0.0) as usize + 1;
    let ys: Vec<f64> = (0..rows).map(|i| if rows == 1 { (y0 + y1) / 2.0 } else { y0 + (y1 - y0) * i as f64 / (rows - 1) as f64 }).collect();
    let (left, right) = (x0 - r - 1.0, x1 + r + 1.0);
    let mut b = PathBuilder::new();
    for (k, &z) in levels.iter().enumerate() {
        // Each level starts where the last ended, so that the rows are
        // walked back the other way.
        let rows_here: Vec<f64> = if k % 2 == 0 { ys.clone() } else { ys.iter().rev().copied().collect() };
        let mut forward = true;
        let start = [left, rows_here[0]];
        b.retract_to(start, op.heights.clearance);
        b.rapid([start[0], start[1], op.heights.retract]);
        b.line([start[0], start[1], z], op.cutting.plunge_feed);
        for (i, &y) in rows_here.iter().enumerate() {
            let here = b.at().unwrap_or_default();
            if i > 0 {
                b.line([here[0], y, z], op.cutting.feed);
            }
            b.line([if forward { right } else { left }, y, z], op.cutting.feed);
            forward = !forward;
        }
        let end = b.at().unwrap_or_default();
        b.rapid([end[0], end[1], op.heights.clearance]);
    }
    Ok(b.finish())
}

/// Facing only over the stock contours: each row cut where the tool is over one.
fn face_regions(op: &FaceOp, tool: &Tool, levels: &[f64], s: f64, [x0, x1, y0, y1]: [f64; 4]) -> Result<Toolpath, CamError> {
    let r = tool.radius();
    let rows = ((y1 - y0) / s - 1e-9).ceil().max(0.0) as usize + 1;
    let (left, right) = (x0 - r - RUN_OUT, x1 + r + RUN_OUT);
    let row_spans: Vec<(f64, Vec<(f64, f64)>)> = (0..rows)
        .map(|i| if rows == 1 { (y0 + y1) / 2.0 } else { y0 + (y1 - y0) * i as f64 / (rows - 1) as f64 })
        .map(|y| (y, spans(&op.regions, y, left, right, r)))
        .filter(|(_, sp)| !sp.is_empty())
        .collect();
    if row_spans.is_empty() {
        return Err(CamError::new("The stock contours leave nothing to face."));
    }
    let mut b = PathBuilder::new();
    for (k, &z) in levels.iter().enumerate() {
        let order: Vec<&(f64, Vec<(f64, f64)>)> = if k % 2 == 0 { row_spans.iter().collect() } else { row_spans.iter().rev().collect() };
        let mut forward = true;
        let mut down = false;
        for (y, sp) in order {
            let cuts: Vec<(f64, f64)> = if forward { sp.clone() } else { sp.iter().rev().map(|&(a, b)| (b, a)).collect() };
            for (a, e) in cuts {
                let here = b.at();
                let near = here.is_some_and(|h| down && (h[0] - a).hypot(h[1] - y) <= 2.0 * s + 1e-9);
                if near {
                    b.line([a, *y, z], op.cutting.feed);
                } else {
                    if down && let Some(h) = here {
                        b.rapid([h[0], h[1], op.heights.retract]);
                        b.rapid([a, *y, op.heights.retract]);
                    } else {
                        b.retract_to([a, *y], op.heights.clearance);
                        b.rapid([a, *y, op.heights.retract]);
                    }
                    b.line([a, *y, z], op.cutting.plunge_feed);
                    down = true;
                }
                b.line([e, *y, z], op.cutting.feed);
            }
            forward = !forward;
        }
        let end = b.at().unwrap_or_default();
        b.rapid([end[0], end[1], op.heights.clearance]);
    }
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    #[test]
    fn rows_cover_the_area_and_turn_outside_it() {
        let tool = Tool::flat_end_mill(1, 10.0);
        let op = FaceOp {
            min: [0.0, 0.0],
            max: [100.0, 20.0],
            depths: Depths { top: 1.0, bottom: 0.0, step_down: 1.0 },
            heights: Heights { clearance: 10.0, retract: 3.0 },
            stepover: None,
            cutting: Cutting { spindle_rpm: 12000.0, feed: 2000.0, plunge_feed: 500.0 },
            direction: Direction::Climb,
            adaptive: None,
            regions: Vec::new(),
        };
        let p = face(&op, &tool).unwrap();
        let rows: Vec<f64> = p
            .moves
            .iter()
            .filter_map(|m| match m {
                Move::Line { to, .. } if to[0] == 106.0 || to[0] == -6.0 => Some(to[1]),
                _ => None,
            })
            .collect();
        // 20 mm at a 6 mm stepover: five rows 5 mm apart (the plunge, then
        // each row's step over and cut).
        assert_eq!(rows, vec![0.0, 0.0, 5.0, 5.0, 10.0, 10.0, 15.0, 15.0, 20.0, 20.0]);
        assert!(p.moves.iter().all(|m| m.to()[2] >= 0.0));
    }

    /// Over a frame (a square with a square hole), the rows cut the frame and jump the hole: the
    /// tool never cuts with its center deeper in the hole than its radius.
    #[test]
    fn stock_contours_face_only_where_the_material_is() {
        use crate::geom::Contour;
        let tool = Tool::flat_end_mill(1, 10.0);
        let frame = Region::new(Contour::rectangle([0.0, 0.0], [100.0, 100.0]), vec![Contour::rectangle([30.0, 30.0], [70.0, 70.0]).reversed()]);
        let op = FaceOp {
            min: [0.0, 0.0],
            max: [100.0, 100.0],
            depths: Depths { top: 1.0, bottom: 0.0, step_down: 1.0 },
            heights: Heights { clearance: 10.0, retract: 3.0 },
            stepover: None,
            cutting: Cutting { spindle_rpm: 12000.0, feed: 2000.0, plunge_feed: 500.0 },
            direction: Direction::Climb,
            adaptive: None,
            regions: vec![frame],
        };
        let p = face(&op, &tool).unwrap();
        let mut from = p.moves[0].to();
        let mut cut_in_hole = false;
        let mut jumps = 0;
        for m in &p.moves {
            let to = m.to();
            if let Move::Line { .. } = m
                && from[2] < 0.5
                && to[2] < 0.5
            {
                // Sample the cutting move: no point deeper than the radius in the hole.
                for k in 0..=20 {
                    let t = k as f64 / 20.0;
                    let (x, y) = (from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t);
                    if x > 36.5 && x < 63.5 && y > 36.5 && y < 63.5 {
                        cut_in_hole = true;
                    }
                }
            }
            if let Move::Rapid { .. } = m
                && to[2] == 3.0
                && from[2] < 0.5
            {
                jumps += 1;
            }
            from = to;
        }
        assert!(!cut_in_hole);
        assert!(jumps > 0, "the rows across the hole jump it");
        // The frame's bands are still faced: a cut runs along y = 10 from one side to the other.
        assert!(p.moves.iter().any(|m| matches!(m, Move::Line { to, .. } if to[2] == 0.0 && to[0] > 100.0)));
    }
}
