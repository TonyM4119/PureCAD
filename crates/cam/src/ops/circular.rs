// SPDX-License-Identifier: MIT
//! Round features milled by circles and helices (PureCAD's CAM roadmap,
//! phase 1): boring a hole larger than the tool down a helix, circular
//! pockets and bosses by circular passes, and thread milling.
//!
//! Every pass is a whole circle written as two half circles, so that no
//! controller has to tell a whole turn from no move at all. The tool runs
//! counter-clockwise inside a hole and clockwise round a boss, which is
//! climb milling for a clockwise spindle (M3); conventional reverses it.

use serde::{Deserialize, Serialize};

use super::path::dist2;
use super::{Depths, Direction, Heights, check_mill};
use crate::CamError;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// A round feature: a hole, a boss or a thread, by its center and diameter
/// (mm).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Circle {
    pub center: [f64; 2],
    pub diameter: f64,
}

fn check_circles(circles: &[Circle]) -> Result<(), CamError> {
    if circles.is_empty() {
        return Err(CamError::new("The operation has no circles."));
    }
    for c in circles {
        if !(c.center[0].is_finite() && c.center[1].is_finite() && c.diameter.is_finite() && c.diameter > 0.0) {
            return Err(CamError::new("A circle's center or diameter is not a number above zero."));
        }
    }
    Ok(())
}

/// The circles nearest first, from the origin.
fn nearest_first(circles: &[Circle]) -> Vec<Circle> {
    let mut left = circles.to_vec();
    let mut out = Vec::with_capacity(left.len());
    let mut at = [0.0, 0.0];
    while !left.is_empty() {
        let i = (0..left.len())
            .min_by(|&a, &b| {
                let da = dist2(left[a].center, at);
                let db = dist2(left[b].center, at);
                da.total_cmp(&db)
            })
            .unwrap_or_default();
        let c = left.remove(i);
        at = c.center;
        out.push(c);
    }
    out
}

/// The point at angle 0 (on +X) of the circle of `radius` about `c`,
/// where every pass starts and ends.
fn on(c: [f64; 2], radius: f64, z: f64) -> [f64; 3] {
    [c[0] + radius, c[1], z]
}

/// From the point at angle 0 of the circle (where the tool is), `turns`
/// whole turns from `z0` to `z1` (a helix when they differ), in half
/// circles, ending at angle 0 again.
fn turns(b: &mut PathBuilder, c: [f64; 2], radius: f64, z0: f64, z1: f64, turns: usize, ccw: bool, feed: f64) {
    let halves = 2 * turns.max(1);
    for k in 1..=halves {
        let z = z0 + (z1 - z0) * k as f64 / halves as f64;
        // Exactly opposite, not through sin and cos.
        let x = if k % 2 == 1 { c[0] - radius } else { c[0] + radius };
        b.arc([x, c[1], z], c, ccw, feed);
    }
}

/// Boring: a hole larger than the tool cut down a helix to the bottom,
/// then once round at the bottom to leave a flat floor and a true wall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoreOp {
    pub holes: Vec<Circle>,
    /// From the hole's top to its bottom; `step_down` is unused.
    pub depths: Depths,
    /// How far the helix goes down in one turn (mm).
    pub pitch: f64,
    pub heights: Heights,
    /// Material left on the wall (mm).
    #[serde(default)]
    pub stock_to_leave: f64,
    #[serde(default)]
    pub direction: Direction,
    pub cutting: Cutting,
}

/// The most whole turns a helix or a set of passes may take (a hostile pitch or stepover must not
/// make millions of moves).
const MAX_TURNS: f64 = 100_000.0;

/// The tool center's radius in a hole of `diameter`.
fn inside_radius(diameter: f64, tool: &Tool, stock_to_leave: f64) -> Result<f64, CamError> {
    let r = diameter / 2.0 - tool.radius() - stock_to_leave;
    if r < 0.01 {
        return Err(CamError::new("The tool is too big for a hole: pick a smaller tool or drill the hole."));
    }
    Ok(r)
}

/// The toolpath of a boring operation.
pub fn bore(op: &BoreOp, tool: &Tool) -> Result<Toolpath, CamError> {
    check_mill(tool, &op.cutting, &op.depths)?;
    op.heights.validate(op.depths.top)?;
    check_circles(&op.holes)?;
    if !(op.pitch.is_finite() && op.pitch > 0.0) {
        return Err(CamError::new("The helix pitch must be more than zero."));
    }
    if !(op.stock_to_leave.is_finite() && op.stock_to_leave >= 0.0) {
        return Err(CamError::new("The stock to leave must be zero or more."));
    }
    let (top, bottom) = (op.depths.top, op.depths.bottom);
    if bottom >= top {
        return Err(CamError::new("The bottom must be below the top."));
    }
    let turns_down = ((top - bottom) / op.pitch - 1e-9).ceil().max(1.0);
    if turns_down > MAX_TURNS {
        return Err(CamError::new("The helix pitch is too small for the hole's depth."));
    }
    let n = turns_down as usize;
    let ccw = op.direction == Direction::Climb;
    let feed = op.cutting.feed;
    let mut b = PathBuilder::new();
    for h in nearest_first(&op.holes) {
        let r = inside_radius(h.diameter, tool, op.stock_to_leave)?;
        let c = h.center;
        b.retract_to(c, op.heights.clearance);
        b.rapid([c[0], c[1], op.heights.retract]);
        // Out to the wall at the top, down the helix, once round flat.
        b.line(on(c, r, top), op.cutting.plunge_feed);
        turns(&mut b, c, r, top, bottom, n, ccw, feed);
        turns(&mut b, c, r, bottom, bottom, 1, ccw, feed);
        // Off the wall before going up.
        b.line([c[0], c[1], bottom], feed);
        b.rapid([c[0], c[1], op.heights.retract]);
    }
    let end = b.at().unwrap_or_default();
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

/// Circular pockets (holes) or bosses cut by whole circles, level by
/// level: a pocket from the middle out, a boss from its stock in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CircularOp {
    pub circles: Vec<Circle>,
    /// Bosses (material inside the circles stays) rather than pockets.
    #[serde(default)]
    pub boss: bool,
    /// A boss's stock: the diameter the first pass starts from (mm); none:
    /// two tool diameters wider than the boss.
    #[serde(default)]
    pub stock_diameter: Option<f64>,
    pub depths: Depths,
    /// The distance between passes (mm); none: 40 % of the tool's diameter.
    #[serde(default)]
    pub stepover: Option<f64>,
    pub heights: Heights,
    #[serde(default)]
    pub stock_to_leave: f64,
    #[serde(default)]
    pub direction: Direction,
    pub cutting: Cutting,
}

/// Radii from `from` to `to` (either way) in steps of at most `step`, both
/// ends included, the steps equal.
fn radii(from: f64, to: f64, step: f64) -> Vec<f64> {
    let n = (((to - from).abs() / step) - 1e-9).ceil().max(0.0) as usize;
    if n == 0 {
        return vec![to];
    }
    (0..=n).map(|k| from + (to - from) * k as f64 / n as f64).collect()
}

/// The toolpath of a circular operation.
pub fn circular(op: &CircularOp, tool: &Tool) -> Result<Toolpath, CamError> {
    check_mill(tool, &op.cutting, &op.depths)?;
    op.heights.validate(op.depths.top)?;
    check_circles(&op.circles)?;
    if !(op.stock_to_leave.is_finite() && op.stock_to_leave >= 0.0) {
        return Err(CamError::new("The stock to leave must be zero or more."));
    }
    let step = op.stepover.unwrap_or(tool.diameter * 0.4);
    if !(step.is_finite() && step > 0.0 && step <= tool.diameter) {
        return Err(CamError::new("The stepover must be more than zero and at most the tool's diameter."));
    }
    let levels = op.depths.levels()?;
    let widest = op.circles.iter().map(|c| c.diameter).fold(0.0, f64::max) + op.stock_diameter.unwrap_or(0.0);
    if (widest / step).ceil() * levels.len() as f64 * op.circles.len() as f64 > MAX_TURNS * 10.0 {
        return Err(CamError::new("The stepover and step down are too small for the circles: too many passes."));
    }
    let feed = op.cutting.feed;
    let plunge = op.cutting.plunge_feed;
    let rt = tool.radius();
    let mut b = PathBuilder::new();
    for f in nearest_first(&op.circles) {
        let c = f.center;
        if op.boss {
            // Clockwise round a boss is climb.
            let ccw = op.direction == Direction::Conventional;
            let last = f.diameter / 2.0 + rt + op.stock_to_leave;
            let stock = op.stock_diameter.unwrap_or(f.diameter + 4.0 * rt);
            if !(stock.is_finite() && stock > f.diameter) {
                return Err(CamError::new("A boss's stock must be wider than the boss."));
            }
            // The first pass takes a stepover off the stock; the tool comes
            // down clear of it.
            let first = (stock / 2.0 + rt - step).max(last);
            let outside = stock / 2.0 + rt + 1.0;
            for &z in &levels {
                b.retract_to([c[0] + outside, c[1]], op.heights.clearance);
                b.rapid([c[0] + outside, c[1], op.heights.retract]);
                b.line([c[0] + outside, c[1], z], plunge);
                for r in radii(first, last, step) {
                    b.line(on(c, r, z), feed);
                    turns(&mut b, c, r, z, z, 1, ccw, feed);
                }
                b.line([c[0] + outside, c[1], z], feed);
                b.rapid([c[0] + outside, c[1], op.heights.retract]);
            }
        } else {
            let ccw = op.direction == Direction::Climb;
            let last = inside_radius(f.diameter, tool, op.stock_to_leave)?;
            // The innermost circle, at most a stepover from the middle: the
            // tool goes down a helix on it (half the tool's diameter a turn).
            let all = radii(0.0, last, step);
            let rings: Vec<f64> = all.into_iter().filter(|r| *r > 1e-3).collect();
            let inner = rings.first().copied().unwrap_or(last);
            let pitch = tool.diameter * 0.5;
            b.retract_to(c, op.heights.clearance);
            b.rapid([c[0], c[1], op.heights.retract]);
            b.line(on(c, inner, op.depths.top), plunge);
            let mut z_was = op.depths.top;
            for &z in &levels {
                b.line(on(c, inner, z_was), feed);
                let n = (((z_was - z) / pitch) - 1e-9).ceil().max(1.0) as usize;
                turns(&mut b, c, inner, z_was, z, n, ccw, plunge);
                for &r in &rings {
                    b.line(on(c, r, z), feed);
                    turns(&mut b, c, r, z, z, 1, ccw, feed);
                }
                z_was = z;
            }
            b.line([c[0], c[1], z_was], feed);
            b.rapid([c[0], c[1], op.heights.retract]);
        }
    }
    let end = b.at().unwrap_or_default();
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

/// Thread milling with a single-point thread mill: one turn of a helix
/// per pitch along the thread's length.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadOp {
    /// The threads' centers and nominal (major) diameters.
    pub threads: Vec<Circle>,
    /// A thread inside a hole (a nut) rather than on a stud.
    pub internal: bool,
    /// The distance from one thread to the next (mm).
    pub pitch: f64,
    #[serde(default)]
    pub left_hand: bool,
    /// The thread runs from `top` down to `bottom`; `step_down` is unused.
    pub depths: Depths,
    pub heights: Heights,
    pub cutting: Cutting,
}

/// How deep an ISO metric thread is cut on a stud, from its major diameter
/// (ISO 724: the minor diameter is the major less 1.22687 pitches).
const EXTERNAL_DEPTH: f64 = 1.22687 / 2.0;
/// An ISO metric nut's minor diameter is the major less 1.08253 pitches.
const INTERNAL_MINOR: f64 = 1.08253;

/// The toolpath of a thread milling operation. Inside a hole the tool's
/// tip reaches the major diameter; on a stud it reaches the minor. The
/// tool goes round counter-clockwise in a hole and clockwise on a stud
/// (climb): a right-hand thread inside is cut from the bottom up, on a
/// stud from the top down; a left-hand thread the other way.
pub fn thread_mill(op: &ThreadOp, tool: &Tool) -> Result<Toolpath, CamError> {
    tool.validate().map_err(CamError::new)?;
    op.cutting.validate().map_err(CamError::new)?;
    op.heights.validate(op.depths.top)?;
    check_circles(&op.threads)?;
    if !(op.pitch.is_finite() && (0.1..=10.0).contains(&op.pitch)) {
        return Err(CamError::new("The thread's pitch must be 0.1 to 10 mm."));
    }
    let (top, bottom) = (op.depths.top, op.depths.bottom);
    if !(top.is_finite() && bottom.is_finite() && bottom < top) {
        return Err(CamError::new("The bottom must be below the top."));
    }
    if top - bottom > tool.length + 1e-9 {
        return Err(CamError::new("The thread is deeper than the tool sticks out of its holder."));
    }
    let turns_up = ((top - bottom) / op.pitch - 1e-9).ceil().max(1.0);
    if turns_up * op.threads.len() as f64 > MAX_TURNS {
        return Err(CamError::new("The thread is too long for its pitch: too many turns."));
    }
    let n = turns_up as usize;
    let feed = op.cutting.feed;
    let rt = tool.radius();
    let mut b = PathBuilder::new();
    for t in nearest_first(&op.threads) {
        let c = t.center;
        if op.internal {
            if tool.diameter >= t.diameter - INTERNAL_MINOR * op.pitch {
                return Err(CamError::new("The thread mill does not fit through the hole's minor diameter."));
            }
            let r = t.diameter / 2.0 - rt;
            // Up from the bottom for a right-hand thread, down for a left.
            let (z0, z1) = if op.left_hand { (top, top - n as f64 * op.pitch) } else { (bottom, bottom + n as f64 * op.pitch) };
            b.retract_to(c, op.heights.clearance);
            b.rapid([c[0], c[1], op.heights.retract]);
            b.line([c[0], c[1], z0], op.cutting.plunge_feed);
            // In on a half circle that meets the thread's circle along it.
            let half = [c[0] + r / 2.0, c[1]];
            b.arc(on(c, r, z0), half, true, feed);
            turns(&mut b, c, r, z0, z1, n, true, feed);
            b.arc([c[0], c[1], z1], half, true, feed);
            b.rapid([c[0], c[1], op.heights.retract]);
        } else {
            let r = t.diameter / 2.0 - EXTERNAL_DEPTH * op.pitch + rt;
            let (z0, z1) = if op.left_hand { (bottom, bottom + n as f64 * op.pitch) } else { (top, top - n as f64 * op.pitch) };
            // Down beside the stud, clear of it, then straight in.
            let away = [c[0] + t.diameter / 2.0 + rt + 1.0, c[1]];
            b.retract_to(away, op.heights.clearance);
            b.rapid([away[0], away[1], op.heights.retract]);
            b.line([away[0], away[1], z0], op.cutting.plunge_feed);
            b.line(on(c, r, z0), feed);
            turns(&mut b, c, r, z0, z1, n, false, feed);
            b.line([away[0], away[1], z1], feed);
            b.rapid([away[0], away[1], op.heights.retract]);
        }
    }
    let end = b.at().unwrap_or_default();
    b.rapid([end[0], end[1], op.heights.clearance]);
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn cutting() -> Cutting {
        Cutting { spindle_rpm: 12000.0, feed: 800.0, plunge_feed: 200.0 }
    }

    fn heights() -> Heights {
        Heights { clearance: 10.0, retract: 2.0 }
    }

    /// The tool center's distance from `c` at every move's end that is
    /// below `z`.
    fn radii_below(p: &Toolpath, c: [f64; 2], z: f64) -> Vec<f64> {
        p.moves.iter().map(Move::to).filter(|t| t[2] < z).map(|t| (t[0] - c[0]).hypot(t[1] - c[1])).collect()
    }

    #[test]
    fn a_pitch_or_stepover_too_small_for_the_depth_is_refused() {
        let op = BoreOp {
            holes: vec![Circle { center: [0.0, 0.0], diameter: 20.0 }],
            depths: Depths { top: 0.0, bottom: -1000.0, step_down: 1.0 },
            pitch: 0.001,
            heights: heights(),
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
        };
        let mut long = Tool::flat_end_mill(1, 6.0);
        long.flute_length = 1100.0;
        long.length = 1200.0;
        assert!(bore(&op, &long).is_err());
        let c = CircularOp {
            circles: vec![Circle { center: [0.0, 0.0], diameter: 2000.0 }],
            boss: false,
            stock_diameter: None,
            depths: Depths { top: 0.0, bottom: -1000.0, step_down: 0.01 },
            stepover: Some(0.01),
            heights: heights(),
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
        };
        assert!(circular(&c, &long).is_err());
    }

    #[test]
    fn a_bore_goes_down_a_helix_on_the_wall_and_once_round_flat() {
        // A 20 mm hole, 10 mm deep, with a 6 mm end mill, 2 mm a turn:
        // the tool center 7 mm from the middle, five turns down.
        let op = BoreOp {
            holes: vec![Circle { center: [50.0, 30.0], diameter: 20.0 }],
            depths: Depths { top: 0.0, bottom: -10.0, step_down: 1.0 },
            pitch: 2.0,
            heights: heights(),
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
        };
        let p = bore(&op, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let arcs: Vec<&Move> = p.moves.iter().filter(|m| matches!(m, Move::Arc { .. })).collect();
        // Five turns and one flat, in half circles, all counter-clockwise.
        assert_eq!(arcs.len(), 12);
        assert!(arcs.iter().all(|m| matches!(m, Move::Arc { ccw: true, center: [50.0, 30.0], .. })));
        for r in radii_below(&p, [50.0, 30.0], 0.0) {
            assert!((r - 7.0).abs() < 1e-9 || r < 1e-9, "{r}");
        }
        // Each half turn 1 mm lower, then the flat turn at the bottom.
        let zs: Vec<f64> = arcs.iter().map(|m| m.to()[2]).collect();
        assert_eq!(zs, vec![-1.0, -2.0, -3.0, -4.0, -5.0, -6.0, -7.0, -8.0, -9.0, -10.0, -10.0, -10.0]);
        // Conventional runs clockwise; a tool as big as the hole is refused.
        let p = bore(&BoreOp { direction: Direction::Conventional, ..op.clone() }, &Tool::flat_end_mill(1, 6.0)).unwrap();
        assert!(p.moves.iter().any(|m| matches!(m, Move::Arc { ccw: false, .. })));
        assert!(bore(&op, &Tool::flat_end_mill(1, 20.0)).is_err());
        assert!(bore(&BoreOp { pitch: 0.0, ..op }, &Tool::flat_end_mill(1, 6.0)).is_err());
    }

    #[test]
    fn a_circular_pocket_steps_out_from_the_middle_to_the_wall() {
        // A 30 mm pocket with a 6 mm tool: the wall pass at 12 mm, in
        // stepovers of at most 2.4 mm: 12 / 5 = 2.4 mm apart.
        let op = CircularOp {
            circles: vec![Circle { center: [0.0, 0.0], diameter: 30.0 }],
            boss: false,
            stock_diameter: None,
            depths: Depths { top: 0.0, bottom: -4.0, step_down: 2.0 },
            stepover: None,
            heights: heights(),
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
        };
        let p = circular(&op, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let mut flat: Vec<f64> = Vec::new();
        let mut at = [0.0f64; 3];
        for m in &p.moves {
            if let Move::Arc { to, center, .. } = *m
                && (to[2] - at[2]).abs() < 1e-12
                && to[2] == -2.0
            {
                flat.push(((to[0] - center[0]).hypot(to[1] - center[1]) * 1e6).round() / 1e6);
            }
            at = m.to();
        }
        flat.dedup();
        assert_eq!(flat, vec![2.4, 4.8, 7.2, 9.6, 12.0]);
        // The deepest move is the floor; nothing goes past the wall.
        let (min, max) = p.bounds().unwrap();
        assert_eq!(min[2], -4.0);
        assert!(max[0] <= 12.0 + 1e-9 && min[0] >= -12.0 - 1e-9);
    }

    #[test]
    fn a_boss_is_cut_from_its_stock_inwards_clockwise() {
        // A 20 mm boss in 30 mm stock, 6 mm tool: from 15 + 3 - 2.4 =
        // 15.6 mm down to 10 + 3 = 13 mm.
        let op = CircularOp {
            circles: vec![Circle { center: [0.0, 0.0], diameter: 20.0 }],
            boss: true,
            stock_diameter: Some(30.0),
            depths: Depths { top: 0.0, bottom: -3.0, step_down: 3.0 },
            stepover: None,
            heights: heights(),
            stock_to_leave: 0.0,
            direction: Direction::Climb,
            cutting: cutting(),
        };
        let p = circular(&op, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let rs: Vec<f64> = p
            .moves
            .iter()
            .filter_map(|m| match *m {
                Move::Arc { to, center, ccw, .. } => {
                    assert!(!ccw);
                    Some(((to[0] - center[0]).hypot(to[1] - center[1]) * 1e6).round() / 1e6)
                }
                _ => None,
            })
            .collect();
        assert_eq!(rs.first().copied(), Some(15.6));
        assert_eq!(rs.last().copied(), Some(13.0));
        assert!(rs.windows(2).all(|w| w[1] <= w[0]));
    }

    #[test]
    fn an_internal_thread_climbs_up_one_pitch_a_turn_inside_the_major_diameter() {
        // M10 x 1.5, 9 mm deep, with a 6 mm thread mill: the tip at the
        // major diameter, so the center 2 mm out; six turns up from -9.
        let op = ThreadOp {
            threads: vec![Circle { center: [0.0, 0.0], diameter: 10.0 }],
            internal: true,
            pitch: 1.5,
            left_hand: false,
            depths: Depths { top: 0.0, bottom: -9.0, step_down: 1.0 },
            heights: heights(),
            cutting: cutting(),
        };
        let p = thread_mill(&op, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let helix: Vec<&Move> = p.moves.iter().filter(|m| matches!(m, Move::Arc { center: [0.0, 0.0], .. })).collect();
        assert_eq!(helix.len(), 12);
        assert!(helix.iter().all(|m| matches!(m, Move::Arc { ccw: true, .. })));
        assert_eq!(helix[0].to(), [-2.0, 0.0, -8.25]);
        assert_eq!(helix[11].to(), [2.0, 0.0, 0.0]);
        // The lead in and out are half circles of half the radius.
        assert!(p.moves.iter().any(|m| matches!(m, Move::Arc { center: [1.0, 0.0], .. })));
        // Left-hand: down from the top.
        let p = thread_mill(&ThreadOp { left_hand: true, ..op.clone() }, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let first = p.moves.iter().find(|m| matches!(m, Move::Arc { center: [0.0, 0.0], .. })).unwrap();
        assert_eq!(first.to()[2], -0.75);
        // A tool wider than the minor diameter (10 - 1.62 mm) cannot go in.
        assert!(thread_mill(&op, &Tool::flat_end_mill(1, 8.5)).is_err());
    }

    #[test]
    fn an_external_thread_runs_clockwise_down_at_the_minor_diameter() {
        // M10 x 1.5 on a stud, 6 mm tool: the minor diameter 10 - 1.84 mm,
        // the center 3 mm outside it.
        let op = ThreadOp {
            threads: vec![Circle { center: [0.0, 0.0], diameter: 10.0 }],
            internal: false,
            pitch: 1.5,
            left_hand: false,
            depths: Depths { top: 0.0, bottom: -6.0, step_down: 1.0 },
            heights: heights(),
            cutting: cutting(),
        };
        let p = thread_mill(&op, &Tool::flat_end_mill(1, 6.0)).unwrap();
        let r = 5.0 - EXTERNAL_DEPTH * 1.5 + 3.0;
        for m in p.moves.iter().filter(|m| matches!(m, Move::Arc { .. })) {
            let Move::Arc { to, ccw, .. } = *m else { continue };
            assert!(!ccw);
            assert!((to[0].hypot(to[1]) - r).abs() < 1e-9);
        }
        let zs: Vec<f64> = p.moves.iter().filter(|m| matches!(m, Move::Arc { .. })).map(|m| m.to()[2]).collect();
        assert_eq!(zs.first().copied(), Some(-0.75));
        assert_eq!(zs.last().copied(), Some(-6.0));
    }
}
