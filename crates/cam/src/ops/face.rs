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
//! past it.
//!
//! **Linking** (`links`, Fusion's Linking and Leads & Transitions): from
//! one row to the next the tool stays down and moves over by the
//! transition (a straight line, or Smooth: a half circle outside the
//! stock), unless asked to retract or the way is longer than the
//! stay-down distance; then it lifts out (by the lead out, after the
//! extension before retract), goes over at the retract height and comes
//! down again (by the lead in: a quarter circle in the row's upright
//! plane).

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
    /// How the rows link up.
    #[serde(default)]
    pub links: FaceLinks,
}

/// How a facing's rows link up (Fusion's Linking and Leads & Transitions).
/// The default is a straight line down the side with no leads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FaceLinks {
    /// Go up to the retract height between rows (Fusion's Keep Tool Down off).
    #[serde(default)]
    pub retract: bool,
    /// Stay down only when the way to the next row is at most this long (mm).
    #[serde(default)]
    pub stay_down_max: Option<f64>,
    #[serde(default)]
    pub transition: Transition,
    /// A quarter circle down into the first cut, of this radius (mm).
    #[serde(default)]
    pub lead_in: Option<f64>,
    /// A quarter circle up out of the last cut, of this radius (mm).
    #[serde(default)]
    pub lead_out: Option<f64>,
    /// Run on by the tool's radius before lifting out.
    #[serde(default)]
    pub extend_before_retract: bool,
}

/// How the tool moves over to the next row while it stays down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    /// Straight across, at the cutting height.
    #[default]
    StraightLine,
    /// The shortest way: straight across.
    ShortestPath,
    /// A half circle outside the stock.
    Smooth,
    /// Lifted 1 mm clear of the cut.
    NoContact,
}

/// How far a no-contact transition lifts (mm).
const LIFT: f64 = 1.0;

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
    let l = &op.links;
    for v in [l.stay_down_max, l.lead_in, l.lead_out].into_iter().flatten() {
        if !(v.is_finite() && v >= 0.0) {
            return Err(CamError::new("The stay-down distance and the lead radii must be zero or more."));
        }
    }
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
    // Rows from edge to edge with the tool center on each edge, no more
    // than the stepover apart; the rows start and end clear of the area.
    let rows = ((y1 - y0) / s - 1e-9).ceil().max(0.0) as usize + 1;
    let (left, right) = (x0 - r - RUN_OUT, x1 + r + RUN_OUT);
    let row_spans: Vec<(f64, Vec<(f64, f64)>)> = (0..rows)
        .map(|i| if rows == 1 { (y0 + y1) / 2.0 } else { y0 + (y1 - y0) * i as f64 / (rows - 1) as f64 })
        .map(|y| (y, if op.regions.is_empty() { vec![(left, right)] } else { spans(&op.regions, y, left, right, r) }))
        .filter(|(_, sp)| !sp.is_empty())
        .collect();
    if row_spans.is_empty() {
        return Err(CamError::new("The stock contours leave nothing to face."));
    }
    let mut b = PathBuilder::new();
    for (k, &z) in levels.iter().enumerate() {
        // Each level starts where the last ended, so that the rows are
        // walked back the other way.
        let order: Vec<&(f64, Vec<(f64, f64)>)> = if k % 2 == 0 { row_spans.iter().collect() } else { row_spans.iter().rev().collect() };
        let mut cuts: Vec<(f64, f64, f64)> = Vec::new();
        for (i, (y, sp)) in order.into_iter().enumerate() {
            if i % 2 == 0 {
                cuts.extend(sp.iter().map(|&(a, e)| (a, e, *y)));
            } else {
                cuts.extend(sp.iter().rev().map(|&(a, e)| (e, a, *y)));
            }
        }
        for (i, &(a, e, y)) in cuts.iter().enumerate() {
            let dir = if e >= a { 1.0 } else { -1.0 };
            match i.checked_sub(1).and_then(|p| cuts.get(p)) {
                None => {
                    let p0 = [a - dir * l.lead_in.unwrap_or(0.0), y];
                    b.retract_to(p0, op.heights.clearance);
                    b.rapid([p0[0], p0[1], op.heights.retract]);
                    come_down(&mut b, op, [a, y], dir, z);
                }
                Some(&(pa, pe, py)) => {
                    let pdir = if pe >= pa { 1.0 } else { -1.0 };
                    let way = (a - pe).hypot(y - py);
                    let stay = (py - y).abs() > 1e-9 && !l.retract && l.stay_down_max.is_none_or(|m| way <= m + 1e-9);
                    if stay {
                        transition(&mut b, op, [pe, py], [a, y], pdir, z);
                    } else {
                        lift_out(&mut b, op, [pe, py], pdir, z, r);
                        let here = b.at().unwrap_or_default();
                        let p0 = [a - dir * l.lead_in.unwrap_or(0.0), y];
                        b.rapid([here[0], here[1], op.heights.retract]);
                        b.rapid([p0[0], p0[1], op.heights.retract]);
                        come_down(&mut b, op, [a, y], dir, z);
                    }
                }
            }
            b.line([e, y, z], op.cutting.feed);
        }
        if let Some(&(a, e, y)) = cuts.last() {
            lift_out(&mut b, op, [e, y], if e >= a { 1.0 } else { -1.0 }, z, r);
        }
        let end = b.at().unwrap_or_default();
        b.rapid([end[0], end[1], op.heights.clearance]);
    }
    Ok(b.finish())
}

/// Down from the retract height to the start of a cut at `at` going `dir` along X: straight
/// down at the plunge feed, or by a quarter circle in the row's upright plane.
fn come_down(b: &mut PathBuilder, op: &FaceOp, at: [f64; 2], dir: f64, z: f64) {
    match op.links.lead_in.filter(|r| *r > 1e-9) {
        Some(r) => {
            b.line([at[0] - dir * r, at[1], z + r], op.cutting.plunge_feed);
            let from = b.begin_link();
            for i in 1..=8 {
                let t = std::f64::consts::FRAC_PI_2 * i as f64 / 8.0;
                b.line([at[0] - dir * r * t.cos(), at[1], z + r - r * t.sin()], op.cutting.feed);
            }
            b.end_link(from);
        }
        None => b.line([at[0], at[1], z], op.cutting.plunge_feed),
    }
}

/// Out of a cut that ended at `at` going `dir` along X: on by the tool's radius when asked,
/// then up by a quarter circle when there is a lead out.
fn lift_out(b: &mut PathBuilder, op: &FaceOp, at: [f64; 2], dir: f64, z: f64, radius: f64) {
    let from = b.begin_link();
    let x = if op.links.extend_before_retract {
        let x = at[0] + dir * radius;
        b.line([x, at[1], z], op.cutting.feed);
        x
    } else {
        at[0]
    };
    if let Some(r) = op.links.lead_out.filter(|r| *r > 1e-9) {
        for i in 1..=8 {
            let t = std::f64::consts::FRAC_PI_2 * i as f64 / 8.0;
            b.line([x + dir * r * t.sin(), at[1], z + r - r * t.cos()], op.cutting.feed);
        }
    }
    b.end_link(from);
}

/// From the end of one row at `from` (cut going `dir` along X) over to the start of the next at
/// `to`, staying down.
fn transition(b: &mut PathBuilder, op: &FaceOp, from: [f64; 2], to: [f64; 2], dir: f64, z: f64) {
    let start = b.begin_link();
    transition_moves(b, op, from, to, dir, z);
    b.end_link(start);
}

fn transition_moves(b: &mut PathBuilder, op: &FaceOp, from: [f64; 2], to: [f64; 2], dir: f64, z: f64) {
    let feed = op.cutting.feed;
    match op.links.transition {
        Transition::StraightLine | Transition::ShortestPath => b.line([to[0], to[1], z], feed),
        Transition::NoContact => {
            b.line([from[0], from[1], z + LIFT], feed);
            b.line([to[0], to[1], z + LIFT], feed);
            b.line([to[0], to[1], z], op.cutting.plunge_feed);
        }
        Transition::Smooth => {
            // Out to the farther of the two ends, a half circle round, and back in.
            let x = if dir > 0.0 { from[0].max(to[0]) } else { from[0].min(to[0]) };
            if (x - from[0]).abs() > 1e-9 {
                b.line([x, from[1], z], feed);
            }
            let center = [x, (from[1] + to[1]) / 2.0];
            b.arc([x, to[1], z], center, (dir > 0.0) == (to[1] > from[1]), feed);
            if (x - to[0]).abs() > 1e-9 {
                b.line([to[0], to[1], z], feed);
            }
        }
    }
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
            links: FaceLinks::default(),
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
            links: FaceLinks::default(),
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

    /// Fusion's Smooth transition: the rows join by half circles outside the stock, and the
    /// vertical leads come down into the first row and up out of the last.
    #[test]
    fn smooth_transitions_turn_by_half_circles_and_the_leads_are_quarter_circles() {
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
            links: FaceLinks { transition: Transition::Smooth, lead_in: Some(2.0), lead_out: Some(2.0), ..FaceLinks::default() },
        };
        let p = face(&op, &tool).unwrap();
        let arcs: Vec<_> = p.moves.iter().filter(|m| matches!(m, Move::Arc { .. })).collect();
        // Five rows, four half circles: at x = 106 the first turns up on the outside.
        assert_eq!(arcs.len(), 4);
        // The half circles and the leads are links, the rows are not.
        assert!(p.links.iter().filter(|i| matches!(p.moves[**i], Move::Arc { .. })).count() == 4);
        assert!(
            p.moves
                .iter()
                .enumerate()
                .filter(|(_, m)| matches!(m, Move::Line { to, .. } if to[0] == 106.0 && to[1] == 0.0))
                .all(|(i, _)| !p.links.contains(&i))
        );
        assert!(matches!(arcs[0], Move::Arc { to, center, .. } if to[0] == 106.0 && to[1] == 5.0 && center[1] == 2.5));
        // The lead in: down to 2 mm over the cut, 2 mm before the row, then curving into it.
        assert!(p.moves.iter().any(|m| matches!(m, Move::Line { to, .. } if to[0] == -8.0 && to[2] == 2.0)));
        // No move rapids into the cut.
        assert!(p.moves.iter().all(|m| !matches!(m, Move::Rapid { to } if to[2] < 2.9)));
    }
}
