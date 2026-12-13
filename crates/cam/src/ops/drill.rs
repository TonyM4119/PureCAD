// SPDX-License-Identifier: MIT
//! Drilling: straight down at points, in pecks when asked. The moves are
//! written out here, so that the checks and the simulation see them and
//! every controller can run them; the toolpath also records them as one
//! drilling cycle, which a post-processor writes as a canned cycle (G81,
//! G83, G73) where the controller has one and the settings ask for it
//! (docs/cam.md, "Canned drilling cycles").

use serde::{Deserialize, Serialize};

use super::{Depths, Heights};
use crate::CamError;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{CycleKind, DrillCycle, Dwell, PathBuilder, Toolpath};

/// A drilling operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrillOp {
    /// The hole centers.
    pub points: Vec<[f64; 2]>,
    /// From the top to the bottom of the hole (the tip's Z);
    /// `step_down` is the peck depth when `peck`.
    pub depths: Depths,
    pub heights: Heights,
    /// Pecks of `depths.step_down`, back up to the retract height between
    /// them to clear the chips.
    #[serde(default)]
    pub peck: bool,
    /// With `peck`: back off a little after each peck to break the chip
    /// instead of going out of the hole.
    #[serde(default)]
    pub chip_break: bool,
    /// Whether a post-processor may write the holes as a canned cycle
    /// (when its settings ask for cycles and the controller has them).
    #[serde(default = "yes")]
    pub canned_cycle: bool,
    pub cutting: Cutting,
    /// What the tool does in each hole: drilling (with `peck` and
    /// `chip_break`), a dwell at the bottom, tapping or boring.
    #[serde(default)]
    pub cycle: HoleCycle,
    /// With `peck` (MitCad H2a): each peck after the first this much
    /// shorter, down to `min_peck`. The pecks then differ, which a canned
    /// cycle's one peck depth can't say: the moves are written.
    #[serde(default)]
    pub peck_reduction: f64,
    #[serde(default)]
    pub min_peck: f64,
}

/// The shortest peck there is (mm), whatever the minimum asked.
pub const SHORTEST_PECK: f64 = 0.05;

/// The depths each peck goes to with a reduction (MitCad H2a): the first
/// `step_down` below the top, each next `reduction` shorter but no shorter
/// than `min_peck` (nor [`SHORTEST_PECK`]), the last at the bottom.
pub fn reduced_levels(depths: &Depths, reduction: f64, min_peck: f64) -> Result<Vec<f64>, CamError> {
    if !(depths.step_down.is_finite() && depths.step_down > 0.0) {
        return Err(CamError::new("The peck depth must be more than zero."));
    }
    if !(reduction.is_finite() && reduction >= 0.0 && min_peck.is_finite() && min_peck >= 0.0) {
        return Err(CamError::new("The pecking depth reduction and the minimum pecking depth must be zero or more."));
    }
    if depths.bottom >= depths.top {
        return Err(CamError::new("The bottom must be below the top."));
    }
    let shortest = min_peck.max(SHORTEST_PECK);
    if (depths.top - depths.bottom) / shortest > 100_000.0 {
        return Err(CamError::new("The minimum pecking depth is too small for the hole's depth."));
    }
    let mut peck = depths.step_down.max(shortest);
    let mut z = depths.top;
    let mut levels = Vec::new();
    loop {
        z -= peck;
        if z <= depths.bottom + 1e-9 {
            levels.push(depths.bottom);
            return Ok(levels);
        }
        levels.push(z);
        peck = (peck - reduction).max(shortest);
    }
}

/// What a hole operation does in each hole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoleCycle {
    /// Drilling, in one go or in pecks.
    #[default]
    Drill,
    /// Down in one go and a pause at the bottom (G82): spot drilling,
    /// counterbores and countersinks, a clean floor.
    Dwell { seconds: f64 },
    /// Tapping (G84, or G74 left-hand): down at the spindle speed times
    /// the pitch, the spindle reversed at the bottom, out at the same
    /// feed. Only as the controller's own cycle.
    Tap {
        /// The thread's pitch (mm per turn).
        pitch: f64,
        #[serde(default)]
        left_hand: bool,
    },
    /// Boring or reaming: fed in and fed out at the plunge feed (G85), with
    /// a pause at the bottom when `dwell` is more than zero (G89).
    Bore {
        #[serde(default)]
        dwell: f64,
    },
}

impl HoleCycle {
    fn validate(&self) -> Result<(), CamError> {
        let ok_dwell = |s: f64| s.is_finite() && (0.0..=300.0).contains(&s);
        match *self {
            HoleCycle::Drill => Ok(()),
            HoleCycle::Dwell { seconds } if !(ok_dwell(seconds) && seconds > 0.0) => {
                Err(CamError::new("The dwell must be more than zero and at most 300 seconds."))
            }
            HoleCycle::Tap { pitch, .. } if !(pitch.is_finite() && (0.05..=10.0).contains(&pitch)) => {
                Err(CamError::new("The thread's pitch must be 0.05 to 10 mm."))
            }
            HoleCycle::Bore { dwell } if !ok_dwell(dwell) => Err(CamError::new("The dwell must be 0 to 300 seconds.")),
            _ => Ok(()),
        }
    }
}

fn yes() -> bool {
    true
}

/// How far a chip-breaking peck backs off (mm).
pub const CHIP_BREAK: f64 = 0.5;

/// The toolpath of a drilling operation (plunges at the plunge feed).
pub fn drill(op: &DrillOp, tool: &Tool) -> Result<Toolpath, CamError> {
    tool.validate().map_err(CamError::new)?;
    op.cutting.validate().map_err(CamError::new)?;
    op.heights.validate(op.depths.top)?;
    if op.points.is_empty() {
        return Err(CamError::new("The drilling has no holes."));
    }
    if op.points.iter().any(|p| !(p[0].is_finite() && p[1].is_finite())) {
        return Err(CamError::new("A hole's position is not a number."));
    }
    if op.depths.top - op.depths.bottom > tool.flute_length + 1e-9 {
        return Err(CamError::new("The hole is deeper than the tool's flutes are long."));
    }
    op.cycle.validate()?;
    if !matches!(op.cycle, HoleCycle::Drill) {
        return holes(op);
    }
    let reduced = op.peck && op.peck_reduction > 0.0;
    let levels = if reduced {
        reduced_levels(&op.depths, op.peck_reduction, op.min_peck)?
    } else if op.peck {
        op.depths.levels()?
    } else {
        if op.depths.bottom >= op.depths.top {
            return Err(CamError::new("The bottom must be below the top."));
        }
        vec![op.depths.bottom]
    };
    let feed = op.cutting.plunge_feed;
    let chip_break = op.peck && op.chip_break;
    let mut b = PathBuilder::new();
    let mut order: Vec<[f64; 2]> = Vec::new();
    // Nearest hole next.
    let mut left: Vec<[f64; 2]> = op.points.clone();
    let mut at = [0.0, 0.0];
    while !left.is_empty() {
        let i = (0..left.len())
            .min_by(|&a, &c| {
                let da = (left[a][0] - at[0]).hypot(left[a][1] - at[1]);
                let dc = (left[c][0] - at[0]).hypot(left[c][1] - at[1]);
                da.total_cmp(&dc)
            })
            .unwrap_or_default();
        let p = left.remove(i);
        order.push(p);
        b.retract_to(p, op.heights.clearance);
        b.rapid([p[0], p[1], op.heights.retract]);
        let mut done = op.heights.retract;
        for (k, &z) in levels.iter().enumerate() {
            if chip_break {
                // Straight on from where the last peck backed off to.
                b.line([p[0], p[1], z], feed);
                if k + 1 < levels.len() {
                    b.rapid([p[0], p[1], (z + CHIP_BREAK).min(op.heights.retract)]);
                }
                continue;
            }
            if done < op.heights.retract {
                // Back into the hole fast to just above where the last
                // peck ended.
                b.rapid([p[0], p[1], (done + 0.5).min(op.heights.retract)]);
            }
            b.line([p[0], p[1], z], feed);
            done = z;
            b.rapid([p[0], p[1], op.heights.retract]);
        }
        if chip_break {
            b.rapid([p[0], p[1], op.heights.retract]);
        }
        at = p;
    }
    let end = b.at().unwrap_or_default();
    b.rapid([end[0], end[1], op.heights.clearance]);
    let mut path = b.finish();
    // Pecks of differing depths have no canned cycle (MitCad H2a).
    if op.canned_cycle && !reduced {
        // Everything after the first rapid (to above the first hole at the
        // clearance height) is the cycle.
        let kind = match (op.peck, chip_break) {
            (false, _) => CycleKind::Drill,
            (true, false) => CycleKind::Peck,
            (true, true) => CycleKind::ChipBreak,
        };
        let peck = if op.peck { (op.depths.top - op.depths.bottom) / levels.len() as f64 } else { 0.0 };
        path.cycles.push(DrillCycle {
            first: 1,
            count: path.moves.len() - 1,
            kind,
            holes: order,
            clearance: op.heights.clearance,
            retract: op.heights.retract,
            bottom: op.depths.bottom,
            peck,
            feed,
            dwell: 0.0,
        });
    }
    Ok(path)
}

/// The nearest hole next, from the origin.
fn nearest_first(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut left: Vec<[f64; 2]> = points.to_vec();
    let mut order = Vec::with_capacity(left.len());
    let mut at = [0.0, 0.0];
    while !left.is_empty() {
        let i = (0..left.len())
            .min_by(|&a, &c| {
                let da = super::path::dist2(left[a], at);
                let dc = super::path::dist2(left[c], at);
                da.total_cmp(&dc)
            })
            .unwrap_or_default();
        at = left.remove(i);
        order.push(at);
    }
    order
}

/// The holes of a dwell, tapping or boring cycle: each from the retract
/// height straight down to the bottom, a pause there when the cycle has
/// one, and back up to the retract height, fed out where the cycle feeds
/// out (tapping, boring) and fast otherwise.
fn holes(op: &DrillOp) -> Result<Toolpath, CamError> {
    let (kind, feed, dwell, feed_out) = match op.cycle {
        HoleCycle::Drill => (CycleKind::Drill, op.cutting.plunge_feed, 0.0, false),
        HoleCycle::Dwell { seconds } => (CycleKind::Dwell, op.cutting.plunge_feed, seconds, false),
        HoleCycle::Tap { pitch, left_hand } => {
            let rpm = op.cutting.spindle_rpm;
            if rpm <= 0.0 {
                return Err(CamError::new("Tapping needs a spindle speed: the feed is the speed times the pitch."));
            }
            (if left_hand { CycleKind::TapLeft } else { CycleKind::Tap }, rpm * pitch, 0.0, true)
        }
        HoleCycle::Bore { dwell } if dwell > 0.0 => (CycleKind::BoreDwell, op.cutting.plunge_feed, dwell, true),
        HoleCycle::Bore { .. } => (CycleKind::Bore, op.cutting.plunge_feed, 0.0, true),
    };
    let order = nearest_first(&op.points);
    let (top, bottom) = (op.heights.retract, op.depths.bottom);
    let mut b = PathBuilder::new();
    let mut dwells = Vec::new();
    for p in &order {
        b.retract_to(*p, op.heights.clearance);
        b.rapid([p[0], p[1], top]);
        b.line([p[0], p[1], bottom], feed);
        if dwell > 0.0 {
            dwells.push((b.len() - 1, dwell));
        }
        if feed_out {
            b.line([p[0], p[1], top], feed);
        } else {
            b.rapid([p[0], p[1], top]);
        }
    }
    let end = b.at().unwrap_or_default();
    b.rapid([end[0], end[1], op.heights.clearance]);
    let mut path = b.finish();
    path.dwells = dwells.into_iter().map(|(after, seconds)| Dwell { after, seconds }).collect();
    // Tapping runs only as the controller's cycle, so it is always recorded.
    if op.canned_cycle || kind.cycle_only() {
        path.cycles.push(DrillCycle {
            first: 1,
            count: path.moves.len() - 1,
            kind,
            holes: order,
            clearance: op.heights.clearance,
            retract: op.heights.retract,
            bottom,
            peck: 0.0,
            feed,
            dwell,
        });
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn op(peck: bool) -> DrillOp {
        DrillOp {
            points: vec![[30.0, 0.0], [10.0, 0.0]],
            depths: Depths { top: 0.0, bottom: -9.0, step_down: 3.0 },
            heights: Heights { clearance: 10.0, retract: 2.0 },
            peck,
            chip_break: false,
            canned_cycle: true,
            cutting: Cutting { spindle_rpm: 3000.0, feed: 200.0, plunge_feed: 150.0 },
            cycle: HoleCycle::Drill,
            peck_reduction: 0.0,
            min_peck: 0.0,
        }
    }

    #[test]
    fn holes_are_drilled_nearest_first_in_one_go() {
        let mut t = Tool::flat_end_mill(5, 5.0);
        t.shape = crate::tool::ToolShape::Drill { point_angle: 118.0 };
        let p = drill(&op(false), &t).unwrap();
        let cuts: Vec<[f64; 3]> = p.moves.iter().filter(|m| matches!(m, Move::Line { .. })).map(|m| m.to()).collect();
        assert_eq!(cuts, vec![[10.0, 0.0, -9.0], [30.0, 0.0, -9.0]]);
        assert_eq!(p.moves.last().unwrap().to()[2], 10.0);
    }

    #[test]
    fn pecks_retract_and_come_back_above_the_last_depth() {
        let t = Tool::flat_end_mill(5, 5.0);
        let p = drill(&op(true), &t).unwrap();
        let first_hole: Vec<Move> = p.moves.iter().take(9).cloned().collect();
        assert_eq!(
            first_hole,
            vec![
                Move::Rapid { to: [10.0, 0.0, 10.0] },
                Move::Rapid { to: [10.0, 0.0, 2.0] },
                Move::Line { to: [10.0, 0.0, -3.0], feed: 150.0 },
                Move::Rapid { to: [10.0, 0.0, 2.0] },
                Move::Rapid { to: [10.0, 0.0, -2.5] },
                Move::Line { to: [10.0, 0.0, -6.0], feed: 150.0 },
                Move::Rapid { to: [10.0, 0.0, 2.0] },
                Move::Rapid { to: [10.0, 0.0, -5.5] },
                Move::Line { to: [10.0, 0.0, -9.0], feed: 150.0 },
            ]
        );
    }

    #[test]
    fn a_hole_deeper_than_the_flutes_is_refused() {
        let mut t = Tool::flat_end_mill(5, 2.0);
        t.flute_length = 5.0;
        assert!(drill(&op(false), &t).is_err());
    }

    #[test]
    fn chip_breaking_pecks_back_off_a_little_and_the_holes_are_one_cycle() {
        let t = Tool::flat_end_mill(5, 5.0);
        let mut o = op(true);
        o.chip_break = true;
        let p = drill(&o, &t).unwrap();
        let first_hole: Vec<[f64; 3]> = p.moves.iter().take(8).map(|m| m.to()).collect();
        assert_eq!(
            first_hole,
            vec![
                [10.0, 0.0, 10.0],
                [10.0, 0.0, 2.0],
                [10.0, 0.0, -3.0],
                [10.0, 0.0, -2.5],
                [10.0, 0.0, -6.0],
                [10.0, 0.0, -5.5],
                [10.0, 0.0, -9.0],
                [10.0, 0.0, 2.0],
            ]
        );
        assert_eq!(
            p.cycles,
            vec![DrillCycle {
                first: 1,
                count: p.moves.len() - 1,
                kind: CycleKind::ChipBreak,
                holes: vec![[10.0, 0.0], [30.0, 0.0]],
                clearance: 10.0,
                retract: 2.0,
                bottom: -9.0,
                peck: 3.0,
                feed: 150.0,
                dwell: 0.0,
            }]
        );
        assert_eq!(drill(&op(false), &t).unwrap().cycles[0].kind, CycleKind::Drill);
        assert_eq!(drill(&op(true), &t).unwrap().cycles[0].kind, CycleKind::Peck);
        o.canned_cycle = false;
        assert!(drill(&o, &t).unwrap().cycles.is_empty());
    }

    fn tool() -> Tool {
        Tool::flat_end_mill(5, 5.0)
    }

    #[test]
    fn a_tap_feeds_in_and_out_at_the_speed_times_the_pitch() {
        let mut o = op(false);
        o.cutting.spindle_rpm = 500.0;
        o.cycle = HoleCycle::Tap { pitch: 1.0, left_hand: false };
        let p = drill(&o, &tool()).unwrap();
        let first: Vec<Move> = p.moves.iter().take(4).cloned().collect();
        assert_eq!(
            first,
            vec![
                Move::Rapid { to: [10.0, 0.0, 10.0] },
                Move::Rapid { to: [10.0, 0.0, 2.0] },
                Move::Line { to: [10.0, 0.0, -9.0], feed: 500.0 },
                Move::Line { to: [10.0, 0.0, 2.0], feed: 500.0 },
            ]
        );
        assert_eq!(p.cycles[0].kind, CycleKind::Tap);
        assert_eq!(p.cycles[0].feed, 500.0);
        // Tapping is always recorded as the cycle: it runs no other way.
        o.canned_cycle = false;
        o.cycle = HoleCycle::Tap { pitch: 1.25, left_hand: true };
        let p = drill(&o, &tool()).unwrap();
        assert_eq!(p.cycles[0].kind, CycleKind::TapLeft);
        assert_eq!(p.cycles[0].feed, 625.0);
        // No speed, no pitch: refused.
        o.cutting.spindle_rpm = 0.0;
        assert!(drill(&o, &tool()).is_err());
        o.cutting.spindle_rpm = 500.0;
        o.cycle = HoleCycle::Tap { pitch: 0.0, left_hand: false };
        assert!(drill(&o, &tool()).is_err());
    }

    #[test]
    fn a_dwell_or_a_bore_pauses_at_the_bottom_of_each_hole() {
        let mut o = op(false);
        o.cycle = HoleCycle::Dwell { seconds: 0.5 };
        let p = drill(&o, &tool()).unwrap();
        // The pause follows the move to the bottom of each hole; the tool
        // comes out fast.
        let bottoms: Vec<usize> = p.dwells.iter().map(|d| d.after).collect();
        assert_eq!(bottoms, vec![2, 7]);
        assert!(p.dwells.iter().all(|d| d.seconds == 0.5));
        assert_eq!(p.moves[2], Move::Line { to: [10.0, 0.0, -9.0], feed: 150.0 });
        assert_eq!(p.moves[3], Move::Rapid { to: [10.0, 0.0, 2.0] });
        assert_eq!((p.cycles[0].kind, p.cycles[0].dwell), (CycleKind::Dwell, 0.5));
        // 1 s of pauses on top of the moves' time.
        let plain = drill(&op(false), &tool()).unwrap();
        assert!((p.duration(1000.0) - plain.duration(1000.0) - 1.0 / 60.0).abs() < 1e-3);
        // A bore feeds out; with a dwell it is G89, without G85.
        o.cycle = HoleCycle::Bore { dwell: 0.0 };
        let p = drill(&o, &tool()).unwrap();
        assert_eq!(p.moves[3], Move::Line { to: [10.0, 0.0, 2.0], feed: 150.0 });
        assert!(p.dwells.is_empty());
        assert_eq!(p.cycles[0].kind, CycleKind::Bore);
        o.cycle = HoleCycle::Bore { dwell: 1.0 };
        assert_eq!(drill(&o, &tool()).unwrap().cycles[0].kind, CycleKind::BoreDwell);
        o.cycle = HoleCycle::Dwell { seconds: 0.0 };
        assert!(drill(&o, &tool()).is_err());
    }
}

#[cfg(test)]
mod reduced_tests {
    use super::*;

    #[test]
    fn pecks_get_shorter_by_the_reduction_down_to_the_minimum() {
        // 3 mm first, 1 mm shorter each time, never under 1 mm, to 10 mm deep.
        let d = Depths { top: 0.0, bottom: -10.0, step_down: 3.0 };
        assert_eq!(reduced_levels(&d, 1.0, 1.0).unwrap(), vec![-3.0, -5.0, -6.0, -7.0, -8.0, -9.0, -10.0]);
        assert!(reduced_levels(&d, -1.0, 1.0).is_err());
        assert!(reduced_levels(&Depths { top: 0.0, bottom: -10_000.0, step_down: 1.0 }, 1.0, 0.0).is_err());
    }
}
