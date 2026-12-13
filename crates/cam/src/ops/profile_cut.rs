// SPDX-License-Identifier: MIT
//! Profile cutting for laser, plasma and waterjet machines (PureCAD's CAM
//! roadmap, phase 4): sheet parts cut through along their outlines by a
//! beam or jet as wide as the kerf.
//!
//! - **Kerf:** the beam's center runs half the kerf off each outline on
//!   the waste side: outside a part's outer outline, inside its holes.
//! - **Cut order:** every part's holes before its outline (a part cut free
//!   first may shift), the parts smallest first, each the nearest next.
//! - **Direction:** clockwise round a part and counter-clockwise round a
//!   hole, so the part is always on the right of the travel: the side a
//!   plasma torch swirling clockwise cuts squarest.
//! - **Pierce and leads:** the cut starts at the middle of an outline's
//!   longest piece; the beam pierces the lead-in length off it on the
//!   waste side and comes in square to it. A hole too small for the lead
//!   is pierced at its middle. After going round, the beam leaves square
//!   to the outline by the lead-out length.
//! - **Heights:** Z is the torch's (or nozzle's) height over the sheet:
//!   it pierces at the pierce height, waits the pierce delay, drops to the
//!   cut height, and goes up to the clearance height between cuts.

use cavalier_contours::polyline::PlineSource;
use serde::{Deserialize, Serialize};

use crate::CamError;
use crate::geom::{Contour, Region, Segment};
use crate::toolpath::{Dwell, PathBuilder, Toolpath};

/// A profile cutting operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileCutOp {
    /// The parts: each one's outer outline and its holes.
    pub parts: Vec<Region>,
    /// The width the beam or jet cuts (mm).
    pub kerf: f64,
    /// How far off the outline the beam pierces, on the waste side (mm).
    pub lead_in: f64,
    /// How far it runs off the outline at the end of a cut (mm).
    #[serde(default)]
    pub lead_out: f64,
    /// The torch's height over the sheet while it pierces (mm).
    pub pierce_height: f64,
    /// While it cuts (mm).
    pub cut_height: f64,
    /// Between cuts (mm).
    pub clearance: f64,
    /// The wait after the pierce starts, before the torch moves (s).
    #[serde(default)]
    pub pierce_delay: f64,
    /// The cutting feed (mm/min).
    pub feed: f64,
}

/// One cut: its path (the beam's center), where it pierces, and where it
/// leaves.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub path: Contour,
    pub pierce: [f64; 2],
    pub exit: [f64; 2],
    /// A hole's cut (inside a part), not a part's outline.
    pub hole: bool,
}

fn check(op: &ProfileCutOp) -> Result<(), CamError> {
    let ok = |v: f64| v.is_finite() && v >= 0.0;
    if op.parts.is_empty() {
        return Err(CamError::new("The profile cut has no parts."));
    }
    if !(ok(op.kerf) && op.kerf < 50.0) {
        return Err(CamError::new("The kerf must be 0 to 50 mm."));
    }
    if !(ok(op.lead_in) && ok(op.lead_out)) {
        return Err(CamError::new("The leads must be zero or longer."));
    }
    if !(ok(op.cut_height) && op.pierce_height.is_finite() && op.pierce_height >= op.cut_height) {
        return Err(CamError::new("The pierce height must be at or over the cut height, which must be zero or more."));
    }
    if !(op.clearance.is_finite() && op.clearance >= op.pierce_height) {
        return Err(CamError::new("The clearance height must be at or over the pierce height."));
    }
    if !(ok(op.pierce_delay) && op.pierce_delay <= 60.0) {
        return Err(CamError::new("The pierce delay must be 0 to 60 seconds."));
    }
    if !(op.feed.is_finite() && op.feed > 0.0) {
        return Err(CamError::new("The feed must be more than zero."));
    }
    for p in &op.parts {
        p.validate().map_err(CamError::new)?;
    }
    Ok(())
}

/// `c` offset by `d` to the left of its travel (to the right when `d` is
/// negative), the longest piece of what is left.
fn offset(c: &Contour, d: f64) -> Option<Contour> {
    if d.abs() < 1e-12 {
        return Some(c.clone());
    }
    c.to_pline()
        .parallel_offset(d)
        .iter()
        .filter(|p| p.is_closed() && p.vertex_count() > 1)
        .max_by(|a, b| a.area().abs().total_cmp(&b.area().abs()))
        .map(Contour::from_pline)
}

/// The unit direction a segment leaves its start in.
fn tangent(s: &Segment) -> [f64; 2] {
    let t = match s.arc {
        // Square to the radius, the way the arc turns.
        Some((c, ccw)) => {
            let r = [s.start[0] - c[0], s.start[1] - c[1]];
            if ccw { [-r[1], r[0]] } else { [r[1], -r[0]] }
        }
        None => [s.end[0] - s.start[0], s.end[1] - s.start[1]],
    };
    let n = t[0].hypot(t[1]);
    if n > 0.0 { [t[0] / n, t[1] / n] } else { [1.0, 0.0] }
}

/// The unit direction a segment arrives at its end in.
fn tangent_at_end(s: &Segment) -> [f64; 2] {
    let reversed = Segment { start: s.end, end: s.start, arc: s.arc.map(|(c, ccw)| (c, !ccw)) };
    let t = tangent(&reversed);
    [-t[0], -t[1]]
}

/// The middle of the outline's longest piece.
fn middle_of_longest(c: &Contour) -> [f64; 2] {
    let mut best = (0.0, c.vertices.first().map_or([0.0, 0.0], |v| v.pos()));
    for s in c.segments() {
        let len = super::path::seg_length(&s);
        if len > best.0 {
            let mid = match s.arc {
                Some((center, ccw)) => {
                    let a0 = (s.start[1] - center[1]).atan2(s.start[0] - center[0]);
                    let sweep = crate::toolpath::arc_sweep(s.start, s.end, center, ccw);
                    let r = (s.start[0] - center[0]).hypot(s.start[1] - center[1]);
                    let a = a0 + sweep / 2.0;
                    [center[0] + r * a.cos(), center[1] + r * a.sin()]
                }
                None => [(s.start[0] + s.end[0]) / 2.0, (s.start[1] + s.end[1]) / 2.0],
            };
            best = (len, mid);
        }
    }
    best.1
}

/// A cut along `path` (already on the beam's side and running the right
/// way), the waste on its left; `center`: where a hole too small for the
/// lead is pierced.
fn cut_of(path: Contour, op: &ProfileCutOp, hole: bool, center: [f64; 2]) -> Cut {
    let path = path.started_near(middle_of_longest(&path));
    let segs = path.segments();
    let (first, last) = (segs.first().copied(), segs.last().copied());
    let start = path.vertices.first().map_or([0.0, 0.0], |v| v.pos());
    let left = |t: [f64; 2]| [-t[1], t[0]];
    let pierce = first.map_or(start, |s| {
        let n = left(tangent(&s));
        [start[0] + op.lead_in * n[0], start[1] + op.lead_in * n[1]]
    });
    // A hole: the pierce must stay inside it, clear of the far side.
    let pierce = if hole && !path.contains(pierce) && op.lead_in > 0.0 { center } else { pierce };
    let exit = last.map_or(start, |s| {
        let n = left(tangent_at_end(&s));
        [start[0] + op.lead_out * n[0], start[1] + op.lead_out * n[1]]
    });
    let exit = if hole && !path.contains(exit) && op.lead_out > 0.0 { center } else { exit };
    Cut { path, pierce, exit, hole }
}

/// The cuts in the order they are made (see the module documentation).
pub fn profile_cuts(op: &ProfileCutOp) -> Result<Vec<Cut>, CamError> {
    check(op)?;
    let k = op.kerf / 2.0;
    let mut parts: Vec<&Region> = op.parts.iter().collect();
    parts.sort_by(|a, b| a.outer.area().abs().total_cmp(&b.outer.area().abs()));
    let mut out = Vec::new();
    let mut at = [0.0, 0.0];
    for part in parts {
        // Holes: counter-clockwise, the beam half the kerf inside each.
        let mut holes: Vec<Cut> = Vec::new();
        for h in &part.islands {
            let ccw = h.oriented(true);
            let Some(path) = offset(&ccw, k) else {
                return Err(CamError::new("A hole is narrower than the kerf."));
            };
            let b = h.to_pline().extents();
            let center = b.map_or(at, |b| [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0]);
            holes.push(cut_of(path, op, true, center));
        }
        while !holes.is_empty() {
            let i = (0..holes.len())
                .min_by(|&a, &b| {
                    let da = (holes[a].pierce[0] - at[0]).hypot(holes[a].pierce[1] - at[1]);
                    let db = (holes[b].pierce[0] - at[0]).hypot(holes[b].pierce[1] - at[1]);
                    da.total_cmp(&db)
                })
                .unwrap_or_default();
            let c = holes.remove(i);
            at = c.exit;
            out.push(c);
        }
        // The outline: clockwise, half the kerf outside.
        let ccw = part.outer.oriented(true);
        let Some(grown) = offset(&ccw, -k) else {
            return Err(CamError::new("A part's outline could not be offset by the kerf."));
        };
        let c = cut_of(grown.reversed(), op, false, at);
        at = c.exit;
        out.push(c);
    }
    Ok(out)
}

/// The toolpath of a profile cutting operation.
pub fn profile_cut(op: &ProfileCutOp) -> Result<Toolpath, CamError> {
    let cuts = profile_cuts(op)?;
    let mut b = PathBuilder::new();
    let mut dwells = Vec::new();
    for c in &cuts {
        b.retract_to(c.pierce, op.clearance);
        b.rapid([c.pierce[0], c.pierce[1], op.pierce_height]);
        if op.pierce_delay > 0.0 {
            dwells.push(Dwell { after: b.len() - 1, seconds: op.pierce_delay });
        }
        b.line([c.pierce[0], c.pierce[1], op.cut_height], op.feed);
        let start = c.path.vertices.first().map_or(c.pierce, |v| v.pos());
        b.line([start[0], start[1], op.cut_height], op.feed);
        b.follow(&c.path, op.cut_height, op.feed);
        b.line([c.exit[0], c.exit[1], op.cut_height], op.feed);
        b.rapid([c.exit[0], c.exit[1], op.clearance]);
    }
    let mut path = b.finish();
    path.dwells = dwells;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn op(parts: Vec<Region>) -> ProfileCutOp {
        ProfileCutOp {
            parts,
            kerf: 1.5,
            lead_in: 3.0,
            lead_out: 1.0,
            pierce_height: 3.8,
            cut_height: 1.5,
            clearance: 10.0,
            pierce_delay: 0.5,
            feed: 2000.0,
        }
    }

    /// A 100 x 50 plate with a 20 mm hole at (25, 25), and a 10 mm square
    /// part beside it.
    fn parts() -> Vec<Region> {
        vec![
            Region::new(Contour::rectangle([0.0, 0.0], [100.0, 50.0]), vec![Contour::circle([25.0, 25.0], 10.0)]),
            Region::new(Contour::rectangle([120.0, 0.0], [130.0, 10.0]), Vec::new()),
        ]
    }

    #[test]
    fn holes_come_before_their_part_and_small_parts_first() {
        let cuts = profile_cuts(&op(parts())).unwrap();
        assert_eq!(cuts.iter().map(|c| c.hole).collect::<Vec<_>>(), vec![false, true, false]);
        // The small square first, grown by half the kerf.
        let first: Vec<[f64; 2]> = cuts[0].path.vertices.iter().map(|v| v.pos()).collect();
        // Every point 0.75 mm off the square, its corners rounded.
        for p in &first {
            let dx = (120.0 - p[0]).max(p[0] - 130.0).max(0.0);
            let dy = (0.0 - p[1]).max(p[1] - 10.0).max(0.0);
            assert!((dx.hypot(dy) - 0.75).abs() < 1e-9, "{first:?}");
        }
        // The hole's beam 0.75 mm inside it, counter-clockwise.
        let hole = &cuts[1].path;
        assert!(hole.is_ccw());
        for v in &hole.vertices {
            assert!(((v.x - 25.0).hypot(v.y - 25.0) - 9.25).abs() < 1e-9);
        }
        // The plate's outline clockwise, 0.75 mm outside.
        assert!(!cuts[2].path.is_ccw());
        // Its corners rounded by 0.75 mm: the box less four corners' (1 - pi / 4) r^2.
        let area = 101.5 * 51.5 - (4.0 - std::f64::consts::PI) * 0.75 * 0.75;
        assert!((cuts[2].path.area().abs() - area).abs() < 1e-6);
    }

    #[test]
    fn the_beam_pierces_on_the_waste_side_square_to_the_middle_of_the_longest_side() {
        let cuts = profile_cuts(&op(parts())).unwrap();
        // The plate: its longest sides are 101.5 long (y -0.75 and 50.75);
        // the pierce 3 mm outside the middle of one.
        let plate = &cuts[2];
        let start = plate.path.vertices[0].pos();
        assert!((start[0] - 50.0).abs() < 1e-9, "{start:?}");
        let d = (plate.pierce[0] - start[0]).hypot(plate.pierce[1] - start[1]);
        assert!((d - 3.0).abs() < 1e-9);
        assert!(plate.pierce[1] < -0.75 || plate.pierce[1] > 50.75, "{:?}", plate.pierce);
        // The hole: pierced 3 mm inside its cut, toward its middle.
        let hole = &cuts[1];
        let r = (hole.pierce[0] - 25.0).hypot(hole.pierce[1] - 25.0);
        assert!((r - 6.25).abs() < 1e-9, "{r}");
        // A hole smaller than the lead is pierced at its middle.
        let small = vec![Region::new(Contour::rectangle([0.0, 0.0], [40.0, 40.0]), vec![Contour::circle([20.0, 20.0], 2.0)])];
        let cuts = profile_cuts(&op(small)).unwrap();
        assert_eq!(cuts[0].pierce, [20.0, 20.0]);
    }

    #[test]
    fn the_torch_pierces_high_waits_and_cuts_low() {
        let p = profile_cut(&op(parts())).unwrap();
        // Three cuts, each pierced at 3.8 mm with a 0.5 s wait.
        assert_eq!(p.dwells.len(), 3);
        for d in &p.dwells {
            assert_eq!(p.moves[d.after].to()[2], 3.8);
            assert_eq!(d.seconds, 0.5);
        }
        // Every cutting move at the cut height but the drop from the pierce.
        let lines: Vec<&Move> = p.moves.iter().filter(|m| !matches!(m, Move::Rapid { .. })).collect();
        assert!(lines.iter().all(|m| m.to()[2] == 1.5));
        assert!(profile_cut(&ProfileCutOp { pierce_height: 1.0, ..op(parts()) }).is_err());
        assert!(profile_cut(&ProfileCutOp { kerf: -1.0, ..op(parts()) }).is_err());
    }
}
