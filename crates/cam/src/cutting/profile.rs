// SPDX-License-Identifier: MIT
//! A 2D Profile cut planned outline by outline (see the module
//! documentation of [`crate::cutting`]).
//!
//! - **Direction:** a part's outer outline clockwise and its holes
//!   counter-clockwise, so the part is always on the right of the travel
//!   and the waste on the left: the side a plasma torch swirling clockwise
//!   cuts squarest, and the side G41 puts the beam on.
//! - **Start:** the middle of the outline's longest piece, away from the
//!   corners.
//! - **Leads:** on the waste side. A line square to the outline, or at 45
//!   degrees to it leaning along the cut; an arc is a quarter circle
//!   meeting the outline along it, after a straight piece square to the
//!   outline. The lead in is made long enough to pierce the pierce
//!   clearance away from the outline. A hole too small for its lead in is
//!   pierced at its middle and entered along a line; too small for its
//!   lead out, the beam leaves where the cut ends.

use std::f64::consts::FRAC_1_SQRT_2;

use cavalier_contours::polyline::PlineSource;

use super::{Compensation, CutLead, CuttingOp, LeadKind, cut_order};
use crate::CamError;
use crate::geom::{Contour, Segment};
use crate::ops::path::Path;
use crate::ops::profile_cut::{middle_of_longest, offset};
use crate::toolpath::{Dwell, PathBuilder, Toolpath};

/// One outline's cut, in the order the head runs it: from the pierce
/// along the lead in to the outline's start, round it, and along the lead
/// out to where the beam goes off.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedCut {
    /// The part (index into [`CuttingOp::parts`]) the outline belongs to.
    pub part: usize,
    /// A hole of the part, not its outer outline.
    pub hole: bool,
    pub pierce: [f64; 2],
    pub lead_in: Vec<Segment>,
    /// The outline as the head runs it (closed, from its start).
    pub path: Contour,
    pub lead_out: Vec<Segment>,
    pub exit: [f64; 2],
    /// The feed of the lead in, the outline and the lead out (mm/min).
    pub feed: f64,
    /// A small hole, cut at the slower feed (the torch's height control
    /// stays off).
    pub small: bool,
}

/// The waste side of a travel direction: its left.
fn left(t: [f64; 2]) -> [f64; 2] {
    [-t[1], t[0]]
}

fn at(p: [f64; 2], d: [f64; 2], k: f64) -> [f64; 2] {
    [p[0] + d[0] * k, p[1] + d[1] * k]
}

fn line(a: [f64; 2], b: [f64; 2]) -> Segment {
    Segment { start: a, end: b, arc: None }
}

/// The lead into `s` (the cut leaving it along `t`): its pieces from the
/// pierce, and the points it passes through (to check it fits a hole).
fn lead_in(lead: &CutLead, clearance: f64, s: [f64; 2], t: [f64; 2]) -> (Vec<Segment>, Vec<[f64; 2]>) {
    let n = left(t);
    match lead.kind {
        LeadKind::None => (Vec::new(), Vec::new()),
        LeadKind::Line if lead.perpendicular => {
            let l = lead.length.max(clearance);
            if l <= 1e-9 {
                return (Vec::new(), Vec::new());
            }
            let p = at(s, n, l);
            (vec![line(p, s)], vec![p])
        }
        LeadKind::Line => {
            let l = lead.length.max(clearance / FRAC_1_SQRT_2);
            if l <= 1e-9 {
                return (Vec::new(), Vec::new());
            }
            let d = [(n[0] - t[0]) * FRAC_1_SQRT_2, (n[1] - t[1]) * FRAC_1_SQRT_2];
            let p = at(s, d, l);
            (vec![line(p, s)], vec![p])
        }
        LeadKind::Arc => {
            let r = lead.radius;
            let c = at(s, n, r);
            let a = at(c, t, -r);
            let l = lead.length.max(clearance - r).max(0.0);
            let p = at(a, n, l);
            let mid = at(c, [-(t[0] + n[0]) * FRAC_1_SQRT_2, -(t[1] + n[1]) * FRAC_1_SQRT_2], r);
            let mut segs = Vec::new();
            if l > 1e-9 {
                segs.push(line(p, a));
            }
            segs.push(Segment { start: a, end: s, arc: Some((c, true)) });
            (segs, vec![p, a, mid])
        }
    }
}

/// The lead out of `e` (the cut arriving along `t`): its pieces to the
/// exit, and the points it passes through.
fn lead_out(lead: &CutLead, e: [f64; 2], t: [f64; 2]) -> (Vec<Segment>, Vec<[f64; 2]>) {
    let n = left(t);
    match lead.kind {
        LeadKind::None => (Vec::new(), Vec::new()),
        LeadKind::Line if lead.length <= 1e-9 => (Vec::new(), Vec::new()),
        LeadKind::Line => {
            let d = if lead.perpendicular { n } else { [(n[0] + t[0]) * FRAC_1_SQRT_2, (n[1] + t[1]) * FRAC_1_SQRT_2] };
            let x = at(e, d, lead.length);
            (vec![line(e, x)], vec![x])
        }
        LeadKind::Arc => {
            let r = lead.radius;
            let c = at(e, n, r);
            let b = at(c, t, r);
            let mid = at(c, [(t[0] - n[0]) * FRAC_1_SQRT_2, (t[1] - n[1]) * FRAC_1_SQRT_2], r);
            let mut segs = vec![Segment { start: e, end: b, arc: Some((c, true)) }];
            let mut pts = vec![b, mid];
            if lead.length > 1e-9 {
                let x = at(b, n, lead.length);
                segs.push(line(b, x));
                pts.push(x);
            }
            (segs, pts)
        }
    }
}

fn middle(c: &Contour) -> Option<[f64; 2]> {
    let b = c.to_pline().extents()?;
    Some([(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0])
}

fn width(c: &Contour) -> f64 {
    c.to_pline().extents().map_or(f64::INFINITY, |b| (b.max_x - b.min_x).max(b.max_y - b.min_y))
}

/// Every outline's cut with the beam `k` off it, in the parts' order.
fn cuts(op: &CuttingOp, k: f64) -> Result<Vec<PlannedCut>, CamError> {
    let mut out = Vec::new();
    for (part, region) in op.parts.iter().enumerate() {
        let mut loops: Vec<(&Contour, bool)> = region.islands.iter().map(|h| (h, true)).collect();
        loops.push((&region.outer, false));
        for (nominal, hole) in loops {
            let ccw = nominal.oriented(true);
            // Waste on the left: a hole counter-clockwise with the beam
            // inside it, an outer outline clockwise with the beam outside.
            let path = if hole {
                offset(&ccw, k).ok_or_else(|| CamError::new("A hole is too small for the kerf."))?
            } else {
                offset(&ccw, -k).ok_or_else(|| CamError::new("A part's outline could not be offset by the kerf."))?.reversed()
            };
            let path = path.started_near(middle_of_longest(&path));
            let along = Path::of(&path);
            let s = path.vertices.first().map_or([0.0, 0.0], |v| v.pos());
            let t0 = along.tangent_at(0.0);
            let t1 = along.tangent_at(along.length());
            let (mut lead_in, pts_in) = lead_in(&op.lead_in, op.pierce_clearance, s, t0);
            let (mut lead_out, pts_out) = lead_out(&op.lead_out, s, t1);
            if hole && !pts_in.iter().all(|&p| path.contains(p)) {
                lead_in = match middle(nominal) {
                    Some(m) if path.contains(m) => vec![line(m, s)],
                    _ => Vec::new(),
                };
            }
            if hole && !pts_out.iter().all(|&p| path.contains(p)) {
                lead_out = Vec::new();
            }
            let pierce = lead_in.first().map_or(s, |g| g.start);
            let exit = lead_out.last().map_or(s, |g| g.end);
            let small = hole && op.small_holes.is_some_and(|sh| width(nominal) <= sh.diameter + 1e-9);
            let feed = match op.small_holes {
                Some(sh) if small => op.tool.feed * sh.feed_percent / 100.0,
                _ => op.tool.feed,
            };
            out.push(PlannedCut { part, hole, pierce, lead_in, path, lead_out, exit, feed, small });
        }
    }
    Ok(out)
}

/// Half the kerf, or nothing with the compensation off.
fn beam_offset(op: &CuttingOp) -> f64 {
    if op.compensation == Compensation::Off { 0.0 } else { op.tool.kerf / 2.0 }
}

/// The cuts in the order they are made, as the beam's center runs them.
pub fn plan(op: &CuttingOp) -> Result<Vec<PlannedCut>, CamError> {
    op.validate()?;
    let beam = cuts(op, beam_offset(op))?;
    let keys: Vec<(&Contour, [f64; 2], [f64; 2])> = beam.iter().map(|c| (&c.path, c.pierce, c.exit)).collect();
    let order = cut_order(&keys, op.start);
    Ok(order.into_iter().filter_map(|i| beam.get(i).cloned()).collect())
}

/// The cuts as the program writes them, in the same order as [`plan`]:
/// the beam's path, or the outlines themselves when the controller
/// offsets them by the kerf.
pub fn programmed(op: &CuttingOp) -> Result<Vec<PlannedCut>, CamError> {
    op.validate()?;
    let beam = cuts(op, beam_offset(op))?;
    let keys: Vec<(&Contour, [f64; 2], [f64; 2])> = beam.iter().map(|c| (&c.path, c.pierce, c.exit)).collect();
    let order = cut_order(&keys, op.start);
    let written = if op.compensation == Compensation::Control { cuts(op, 0.0)? } else { beam };
    Ok(order.into_iter().filter_map(|i| written.get(i).cloned()).collect())
}

/// The toolpath of a 2D Profile cut, as the beam's center runs it: Z is
/// the head's height over the sheet. Each cut: across at the clearance
/// height, down to the pierce height, the pierce time, down to the cut
/// height, the lead in, the outline, the lead out (the leads are links),
/// and up again.
pub fn cutting_toolpath(op: &CuttingOp) -> Result<Toolpath, CamError> {
    let cuts = plan(op)?;
    let t = &op.tool;
    let mut b = PathBuilder::new();
    let mut dwells = Vec::new();
    for c in &cuts {
        b.retract_to(c.pierce, op.clearance);
        b.rapid([c.pierce[0], c.pierce[1], t.pierce_height]);
        if t.pierce_time > 0.0 && !b.is_empty() {
            dwells.push(Dwell { after: b.len() - 1, seconds: t.pierce_time });
        }
        b.line([c.pierce[0], c.pierce[1], t.cut_height], c.feed);
        let link = b.begin_link();
        for s in &c.lead_in {
            b.segment(s, [s.end[0], s.end[1], t.cut_height], c.feed);
        }
        b.end_link(link);
        b.follow(&c.path, t.cut_height, c.feed);
        let link = b.begin_link();
        for s in &c.lead_out {
            b.segment(s, [s.end[0], s.end[1], t.cut_height], c.feed);
        }
        b.end_link(link);
        b.rapid([c.exit[0], c.exit[1], op.clearance]);
    }
    let mut path = b.finish();
    path.dwells = dwells;
    Ok(path)
}
