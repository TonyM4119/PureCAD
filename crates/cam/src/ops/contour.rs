// SPDX-License-Identifier: MIT
//! Contour (profile): the tool runs along outlines, beside them or on
//! them, in passes down to the floor. The tool radius compensation is
//! done here: the toolpath is the tool center's (G40 in the program), so
//! every controller cuts the same and the checks see the real path.

use cavalier_contours::polyline::{PlineSource, Polyline};
use cavalier_contours::shape_algorithms::{Shape, ShapeOffsetOptions};
use serde::{Deserialize, Serialize};

use super::entry::{Entry, EntrySpace, enter};
use super::path::{self, Path};
use super::{Depths, Direction, Heights, check_mill};
use crate::CamError;
use crate::geom::Contour;
use crate::tool::{Cutting, Tool};
use crate::toolpath::{PathBuilder, Toolpath};

/// Which side of the outlines the tool cuts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Outside the closed outlines: cutting a part out.
    Outside,
    /// Inside a closed outline: a hole or an opening.
    Inside,
    /// The tool center on the line (engraving, open outlines).
    On,
}

/// A contour operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContourOp {
    /// The outlines; open ones only with [`Side::On`]. Closed outlines cut
    /// outside one another must not overlap.
    pub contours: Vec<Contour>,
    pub side: Side,
    #[serde(default)]
    pub direction: Direction,
    pub depths: Depths,
    pub heights: Heights,
    /// Material left on the walls for a finishing pass (mm).
    #[serde(default)]
    pub stock_to_leave: f64,
    pub cutting: Cutting,
    /// How the tool goes down at the start of each pass.
    #[serde(default)]
    pub entry: Entry,
    /// Holding tabs: bridges of material left standing on the outlines,
    /// so that a part cut out stays in the stock.
    #[serde(default)]
    pub tabs: Option<Tabs>,
    /// Arcs into and out of the cut, on the waste side, so that the tool
    /// meets the wall tangentially and leaves no mark where it starts.
    /// Closed outlines cut outside or inside only.
    #[serde(default)]
    pub lead: Option<Lead>,
    /// How the cuts link up (PureCAD): the lead out, a vertical lead in,
    /// their feeds and staying down between passes.
    #[serde(default)]
    pub links: ContourLinks,
    /// Preferred lead-in positions (Fusion's): a closed outline starts at its point closest to
    /// the nearest of these. None: each outline starts where it is nearest the tool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<[f64; 2]>,
    /// Fusion's Both Ways: an open outline is cut back and forth, one way on each depth. Off:
    /// always the same way, the tool going back through the air between depths.
    #[serde(default)]
    pub both_ways: bool,
    /// Fusion's Finishing Overlap: a closed outline is cut on past its start by this much (mm)
    /// before the lead out, so the mark where the tool came in is cut over.
    #[serde(default)]
    pub overlap: f64,
}

/// The lead out of a contour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LeadOut {
    /// The lead in mirrored (or none when there is no lead in).
    #[default]
    Same,
    /// None: the tool leaves the wall where the cut ends.
    Off,
    /// A lead of its own.
    Own(Lead),
}

/// How a contour's cuts link up (PureCAD, as Fusion's Linking tab has it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContourLinks {
    #[serde(default)]
    pub lead_out: LeadOut,
    /// A quarter circle of this radius (mm) in the upright plane down into
    /// the lead in, when the tool plunges: it reaches the depth moving
    /// along the cut rather than straight down.
    #[serde(default)]
    pub vertical_radius: Option<f64>,
    /// Feeds of the lead in, the lead out and the ramps (mm/min); none: the
    /// cutting feed, and the plunge feed for the ramps.
    #[serde(default)]
    pub lead_in_feed: Option<f64>,
    #[serde(default)]
    pub lead_out_feed: Option<f64>,
    #[serde(default)]
    pub ramp_feed: Option<f64>,
    /// Stay down between the passes of one outline: lift this much (mm)
    /// over the cut just made and go back to the lead in along the leads
    /// (over cut material only) instead of up to the retract height.
    #[serde(default)]
    pub keep_down: Option<f64>,
    /// Fusion's Maximum Stay-Down Distance: with `keep_down`, the tool stays down only when the
    /// way back over the cut is no longer than this (mm); none: however long.
    #[serde(default)]
    pub stay_down_max: Option<f64>,
}

impl ContourLinks {
    pub fn validate(&self) -> Result<(), CamError> {
        let positive = |v: Option<f64>| v.is_none_or(|v| v.is_finite() && v > 0.0);
        if !positive(self.vertical_radius) || !positive(self.lead_in_feed) || !positive(self.lead_out_feed) || !positive(self.ramp_feed) {
            return Err(CamError::new("The vertical lead radius and the lead and ramp feeds must be more than zero."));
        }
        if self.stay_down_max.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
            return Err(CamError::new("The maximum stay-down distance must be zero or more."));
        }
        if self.keep_down.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
            return Err(CamError::new("The lift height must be zero or more."));
        }
        if let LeadOut::Own(l) = self.lead_out {
            l.validate()?;
        }
        Ok(())
    }
}

/// Where the tabs go along each outline.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum TabLayout {
    /// This many tabs on each outline, evenly spaced.
    Count { count: u32 },
    /// A tab about every `spacing` mm along each outline, at least one.
    Spacing { spacing: f64 },
}

/// Holding tabs of a contour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tabs {
    pub layout: TabLayout,
    /// The width of the material left standing, along the outline (mm).
    pub width: f64,
    /// How high the tabs stand above the bottom of the cut (mm).
    pub height: f64,
}

impl Tabs {
    pub fn validate(&self, depths: &Depths) -> Result<(), CamError> {
        match self.layout {
            TabLayout::Count { count: 0 } => {
                return Err(CamError::new("Give at least one tab."));
            }
            TabLayout::Spacing { spacing } if !(spacing.is_finite() && spacing > 0.0) => {
                return Err(CamError::new("The spacing of the tabs must be more than zero."));
            }
            _ => {}
        }
        if !(self.width.is_finite() && self.width > 0.0) {
            return Err(CamError::new("The tabs must be wider than zero."));
        }
        if !(self.height.is_finite() && self.height > 0.0) {
            return Err(CamError::new("The tabs must be higher than zero."));
        }
        if self.height >= depths.top - depths.bottom {
            return Err(CamError::new("The tabs must be lower than the cut is deep."));
        }
        Ok(())
    }
}

/// Lead in and out: a straight line of `length` square to the outline,
/// then a quarter circle of `radius` (the tool center's) into the cut;
/// the same mirrored out of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lead {
    pub radius: f64,
    #[serde(default)]
    pub length: f64,
    /// How far round the arc turns (degrees; PureCAD): a quarter circle by default.
    #[serde(default = "quarter_turn")]
    pub sweep: f64,
    /// The straight part square to the arc where it starts (along the arc's radius, so at a
    /// quarter turn it runs alongside the cut) rather than running on along the arc (PureCAD).
    #[serde(default)]
    pub perpendicular: bool,
}

fn quarter_turn() -> f64 {
    90.0
}

impl Lead {
    /// A quarter circle of `radius` after a straight `length`, along the arc.
    pub fn new(radius: f64, length: f64) -> Lead {
        Lead { radius, length, sweep: 90.0, perpendicular: false }
    }
}

impl Lead {
    pub fn validate(&self) -> Result<(), CamError> {
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Err(CamError::new("The lead radius must be more than zero."));
        }
        if !(self.sweep.is_finite() && self.sweep > 0.0 && self.sweep <= 180.0) {
            return Err(CamError::new("The lead's sweep angle must be more than 0 and at most 180 degrees."));
        }
        if !(self.length.is_finite() && self.length >= 0.0) {
            return Err(CamError::new("The lead length must be zero or more."));
        }
        Ok(())
    }
}

/// The tool center's loops of a contour operation at one depth, in
/// cutting order and direction.
pub fn contour_loops(op: &ContourOp, tool: &Tool) -> Result<Vec<Contour>, CamError> {
    if op.contours.is_empty() {
        return Err(CamError::new("The contour has no outlines."));
    }
    for c in &op.contours {
        c.validate().map_err(CamError::new)?;
        if !c.closed && op.side != Side::On {
            return Err(CamError::new("An open outline can only be cut with the tool on the line."));
        }
    }
    if !(op.stock_to_leave.is_finite() && op.stock_to_leave > -tool.radius()) {
        return Err(CamError::new("The stock to leave must not be more negative than the tool's radius."));
    }
    let d = tool.radius() + op.stock_to_leave;
    let mut loops: Vec<Contour> = match op.side {
        Side::On => op.contours.clone(),
        Side::Outside => {
            let shape = Shape::from_plines(op.contours.iter().map(|c| c.oriented(true).to_pline()));
            // The material grows by `d`: the loops run round it the way
            // that leaves it on their right (climb).
            shape_loops(&shape.parallel_offset(-d, &ShapeOffsetOptions::default()), true)
        }
        Side::Inside => {
            let mut all = Vec::new();
            for c in &op.contours {
                let shape = Shape::from_plines([c.oriented(true).to_pline()]);
                let found = shape_loops(&shape.parallel_offset(d, &ShapeOffsetOptions::default()), false);
                if found.is_empty() {
                    return Err(CamError::new("The tool does not fit inside an outline."));
                }
                all.extend(found);
            }
            all
        }
    };
    if op.direction == Direction::Conventional {
        loops = loops.iter().map(Contour::reversed).collect();
    }
    Ok(loops)
}

/// The outlines of an offset shape, reversed when `reverse`. An outline
/// that shrank to a point is left out; one that shrank to a line is kept
/// (the tool running along it clears the middle).
pub(crate) fn shape_loops(shape: &Shape<f64>, reverse: bool) -> Vec<Contour> {
    shape
        .ccw_plines
        .iter()
        .chain(shape.cw_plines.iter())
        .filter(|p| p.polyline.vertex_count() > 1 && p.polyline.path_length() > 1e-3)
        .map(|p| pline_contour(&p.polyline, reverse))
        .collect()
}

fn pline_contour(p: &Polyline<f64>, reverse: bool) -> Contour {
    let c = Contour::from_pline(p);
    if reverse && p.vertex_count() > 1 { c.reversed() } else { c }
}

/// The toolpath of a contour operation.
pub fn contour(op: &ContourOp, tool: &Tool) -> Result<Toolpath, CamError> {
    check_mill(tool, &op.cutting, &op.depths)?;
    op.heights.validate(op.depths.top)?;
    let levels = op.depths.levels()?;
    let loops = contour_loops(op, tool)?;
    op.entry.validate()?;
    if let Some(t) = &op.tabs {
        t.validate(&op.depths)?;
    }
    if let Some(l) = &op.lead {
        l.validate()?;
    }
    op.links.validate()?;
    if !(op.overlap.is_finite() && op.overlap >= 0.0) {
        return Err(CamError::new("The finishing overlap must be zero or more."));
    }
    let d = tool.radius() + op.stock_to_leave;
    let feed = op.cutting.feed;
    let plunge = op.cutting.plunge_feed;
    let fits = |c: [f64; 2], radius: f64| clear_of_outlines(op, d, c, radius);
    let space = EntrySpace { helix_fits: &fits, min_ramp: tool.radius() };
    let tab_top = op.tabs.map(|t| op.depths.bottom + t.height);
    let mut b = PathBuilder::new();
    let mut remaining: Vec<Contour> = loops;
    let mut at = [0.0, 0.0];
    while !remaining.is_empty() {
        // The nearest outline next, started where it is nearest.
        let (i, _) = remaining
            .iter()
            .enumerate()
            .map(|(i, c)| (i, distance_to(c, at)))
            .fold((0, f64::INFINITY), |best, x| if x.1 < best.1 { x } else { best });
        let c = remaining.remove(i);
        let c = if c.closed {
            // The preferred lead-in position nearest this outline, else where the tool is.
            let prefer = op.starts.iter().copied().map(|p| (p, distance_to(&c, p))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| p);
            match prefer {
                Some(p) => c.started_near(p),
                None => started_at_corner(&c, at),
            }
        } else {
            // An open outline keeps its own way, as Fusion's chain does: its side (and so its
            // leads) and its climbing depend on it, so it is never turned round to start at the
            // nearer end.
            c
        };
        let lead_out = match op.links.lead_out {
            LeadOut::Same => op.lead,
            LeadOut::Off => None,
            LeadOut::Own(l) => Some(l),
        };
        let conventional = op.direction == Direction::Conventional;
        let (c, lead) = if (op.lead.is_some() || lead_out.is_some()) && c.closed && op.side != Side::On {
            // Where the tool is nearest, or else at the middle of the
            // longest side where the leads fit (not into a corner).
            let step = (d * 0.05).clamp(0.005, 0.1);
            let clear = |p: &Option<Path>| p.as_ref().is_none_or(|p| p.samples(step).iter().all(|&q| fits(q, 0.0)));
            let whole = Path::of(&c);
            let mut middles: Vec<(f64, [f64; 2])> = Vec::new();
            let mut along = 0.0;
            for &len in &whole.lens {
                if let Some(m) = whole.point_at(along + len / 2.0) {
                    middles.push((len, m));
                }
                along += len;
            }
            middles.sort_by(|a, b| b.0.total_cmp(&a.0));
            let found = std::iter::once(c.clone()).chain(middles.iter().map(|(_, m)| c.started_near(*m))).find_map(|cand| {
                let p = overlapped(&cand, op.overlap);
                let lead_in = op.lead.map(|l| leads(&p, &l, conventional).0);
                let out = lead_out.map(|l| leads(&p, &l, conventional).1);
                (clear(&lead_in) && clear(&out)).then_some((cand, lead_in, out))
            });
            match found {
                Some((cand, lead_in, out)) => (cand, Some((lead_in, out))),
                None => {
                    return Err(CamError::new("A lead in or out runs into the part; make its radius or length smaller."));
                }
            }
        } else if (op.lead.is_some() || lead_out.is_some()) && !c.closed {
            // An open outline's leads, on the waste side, as Fusion's (where they go, not checked).
            let p = Path::of(&c);
            (c, Some((op.lead.map(|l| leads(&p, &l, conventional).0), lead_out.map(|l| leads(&p, &l, conventional).1))))
        } else {
            (c, None)
        };
        let mut lead_in = lead.as_ref().and_then(|l| l.0.clone());
        let mut lead_out_path = lead.as_ref().and_then(|l| l.1.clone());
        let mut cut = overlapped(&c, op.overlap);
        // Both Ways: an open outline turns round on each depth (its tabs lie the same both ways).
        let turns = !c.closed && op.both_ways;
        let mut conv = conventional;
        let spans = match &op.tabs {
            Some(t) => tab_spans(&cut, t, tool.diameter)?,
            None => Vec::new(),
        };
        // Where the tool comes down: before the lead in, or behind it for a vertical lead.
        let entry_at = |lead_in: &Option<Path>, cut: &Path| {
            let start = lead_in.as_ref().and_then(Path::start).or_else(|| cut.start()).unwrap_or([0.0, 0.0]);
            let vertical = match (lead_in, op.links.vertical_radius, op.entry) {
                (Some(li), Some(r), Entry::Plunge) => {
                    let t = li.tangent_at(0.0);
                    let p0 = [start[0] - r * t[0], start[1] - r * t[1]];
                    // An open outline's vertical lead is not checked, as its leads are not.
                    (!c.closed || fits(p0, 0.0)).then_some((r, t, p0))
                }
                _ => None,
            };
            (start, vertical, vertical.map_or(start, |v| v.2))
        };
        let (mut start, mut vertical, mut approach) = entry_at(&lead_in, &cut);
        let lead_in_feed = op.links.lead_in_feed.unwrap_or(feed);
        let lead_out_feed = op.links.lead_out_feed.unwrap_or(feed);
        let entry_feed = match op.entry {
            Entry::Plunge => plunge,
            _ => op.links.ramp_feed.unwrap_or(plunge),
        };
        b.retract_to(approach, op.heights.clearance);
        b.rapid([approach[0], approach[1], op.heights.retract]);
        let mut top = op.depths.top;
        for (k, &z) in levels.iter().enumerate() {
            let mut stayed_down = false;
            if k > 0 {
                // The cut just made, and its leads, before this depth's are worked out.
                let (was_cut, was_out) = (cut.clone(), lead_out_path.clone());
                if turns {
                    cut = cut.reversed();
                    conv = !conv;
                    if lead.is_some() {
                        lead_in = op.lead.map(|l| leads(&cut, &l, conv).0);
                        lead_out_path = lead_out.map(|l| leads(&cut, &l, conv).1);
                    }
                    (start, vertical, approach) = entry_at(&lead_in, &cut);
                }
                // The way back over the cut, and whether it is short enough to stay down for.
                let length = |p: &Option<Path>| p.as_ref().map_or(0.0, |p| p.lens.iter().sum::<f64>());
                let back = length(&was_out) + if !c.closed && !turns { length(&Some(was_cut.clone())) } else { 0.0 } + length(&lead_in);
                let keep_down = op.links.keep_down.filter(|_| op.links.stay_down_max.is_none_or(|max| back <= max + 1e-9));
                match keep_down {
                    Some(lift) => {
                        // Up a little and back over what was just cut: the lead out backwards,
                        // the cut backwards when the next depth starts where this one did, and
                        // the next lead in backwards.
                        let here = b.at().unwrap_or_default();
                        let up = (top + lift).min(op.heights.retract);
                        b.rapid([here[0], here[1], up]);
                        if let Some(out) = &was_out {
                            out.reversed().cut(&mut b, up, up, feed);
                        }
                        if !c.closed && !turns {
                            was_cut.reversed().cut(&mut b, up, up, feed);
                        }
                        if let Some(li) = &lead_in {
                            li.reversed().cut(&mut b, up, up, feed);
                        }
                        stayed_down = true;
                    }
                    // Up to the retract height and back to the start of the lead in through the
                    // air, as Fusion's, on every depth after the first.
                    None => b.retract_to(approach, op.heights.retract),
                }
            }
            let with_tabs = tab_top.is_some_and(|t| z < t - 1e-9) && !spans.is_empty();
            // A ramp stops short of the first tab.
            let ramp_along = if with_tabs { cut.slice(0.0, spans[0].0) } else { cut.clone() };
            let entry_path = match &lead_in {
                Some(lead_in) => lead_in.joined(&ramp_along),
                None => ramp_along,
            };
            match vertical {
                Some((r, t, p0)) if !stayed_down => {
                    // Down behind the lead in, then a quarter circle into it.
                    b.line([p0[0], p0[1], z + r], plunge);
                    let from = b.begin_link();
                    for i in 1..=8 {
                        let a = std::f64::consts::FRAC_PI_2 * i as f64 / 8.0;
                        let s = -r * a.cos();
                        b.line([start[0] + s * t[0], start[1] + s * t[1], z + r - r * a.sin()], lead_in_feed);
                    }
                    b.end_link(from);
                }
                _ => {
                    enter(&mut b, &op.entry, &entry_path, top, z, entry_feed, &space);
                }
            }
            if let Some(lead_in) = &lead_in {
                let from = b.begin_link();
                lead_in.cut(&mut b, z, z, lead_in_feed);
                b.end_link(from);
            }
            match tab_top {
                Some(t) if with_tabs => cut_with_tabs(&mut b, &cut, &spans, z, t, feed, plunge),
                _ => cut.cut(&mut b, z, z, feed),
            }
            if let Some(out) = &lead_out_path {
                let from = b.begin_link();
                out.cut(&mut b, z, z, lead_out_feed);
                // Fusion's vertical lead out, the lead in's quarter circle mirrored: on along the
                // lead out's end and up by the vertical radius, before the tool leaves. Not where
                // the tool stays down for the next depth (it goes back over the lead out).
                let last = k + 1 == levels.len();
                if let Some((r, _, _)) = vertical
                    && (last || op.links.keep_down.is_none())
                    && let Some(e) = out.end()
                {
                    let t = out.tangent_at(out.length());
                    for i in 1..=8 {
                        let a = std::f64::consts::FRAC_PI_2 * i as f64 / 8.0;
                        let s = r * a.sin();
                        b.line([e[0] + s * t[0], e[1] + s * t[1], z + r - r * a.cos()], lead_out_feed);
                    }
                }
                b.end_link(from);
            }
            top = z;
        }
        let end = b.at().unwrap_or_default();
        b.rapid([end[0], end[1], op.heights.clearance]);
        at = [end[0], end[1]];
    }
    Ok(b.finish())
}

/// Whether the tool center at `p` with a circle of `radius` round it
/// keeps `d` from the outlines on the side the operation cuts.
fn clear_of_outlines(op: &ContourOp, d: f64, p: [f64; 2], radius: f64) -> bool {
    let inside = op.contours.iter().any(|c| c.closed && c.contains(p));
    let side_ok = match op.side {
        Side::On => return false,
        Side::Outside => !inside,
        Side::Inside => inside,
    };
    side_ok && path::distance_to(&op.contours, p) >= d + radius - 1e-6
}

/// The lead in (ending at the start of `cut`) and the lead out (starting
/// at its end), on the side away from the part: the left of the travel
/// for climb milling, the right for conventional.
/// A closed outline started at its corner (the join between two of its pieces) nearest `at`, as
/// Fusion starts one: the tool comes in at the end of a piece, not partway round an arc. Of
/// corners as near, the one an arc starts from (so the lead in meets the straight piece before
/// it).
fn started_at_corner(c: &Contour, at: [f64; 2]) -> Contour {
    if !c.closed || c.vertices.len() < 2 {
        return c.clone();
    }
    let d = |v: &crate::geom::Vertex| (v.x - at[0]).hypot(v.y - at[1]);
    let best = c.vertices.iter().map(d).fold(f64::INFINITY, f64::min);
    let near: Vec<usize> = (0..c.vertices.len()).filter(|&i| d(&c.vertices[i]) <= best + 1e-6).collect();
    let k = near.iter().copied().find(|&i| c.vertices[i].bulge.abs() > 1e-12).or_else(|| near.first().copied()).unwrap_or(0);
    let mut out = c.clone();
    out.vertices.rotate_left(k);
    out
}

/// The cut along `c`: a closed outline round to its start, then on by `overlap` (Fusion's
/// Finishing Overlap, at most once more round).
fn overlapped(c: &Contour, overlap: f64) -> Path {
    let p = Path::of(c);
    if !c.closed || overlap <= 1e-9 {
        return p;
    }
    let more = p.slice(0.0, overlap.min(p.length()));
    let mut out = p.joined(&more);
    // The overlap carried on along the straight piece it ends on: one move, not two.
    let k = p.segs.len();
    if k >= 1 && out.segs.len() > k {
        let (a, b) = (out.segs[k - 1], out.segs[k]);
        let (u, v) = ([a.end[0] - a.start[0], a.end[1] - a.start[1]], [b.end[0] - b.start[0], b.end[1] - b.start[1]]);
        let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        let in_line = a.arc.is_none() && b.arc.is_none() && (u[0] * v[1] - u[1] * v[0]).abs() <= 1e-9 * lu * lv && u[0] * v[0] + u[1] * v[1] > 0.0;
        if in_line {
            out.segs[k - 1].end = b.end;
            out.lens[k - 1] += out.lens[k];
            out.segs.remove(k);
            out.lens.remove(k);
        }
    }
    out
}

fn leads(cut: &Path, lead: &Lead, conventional: bool) -> (Path, Path) {
    let waste = |t: [f64; 2]| {
        if conventional { [t[1], -t[0]] } else { [-t[1], t[0]] }
    };
    let r = lead.radius;
    let start = cut.start().unwrap_or([0.0, 0.0]);
    let t = cut.tangent_at(0.0);
    let w = waste(t);
    // The arc turns about a center on the waste side; it runs
    // counter-clockwise when the waste is on the left.
    let ccw = !conventional;
    // `v` turned by `deg` degrees counter-clockwise.
    let turn = |v: [f64; 2], deg: f64| {
        let (sn, cs) = deg.to_radians().sin_cos();
        [v[0] * cs - v[1] * sn, v[0] * sn + v[1] * cs]
    };
    // The arc's sweep, turned back from the cut's start (forward from its end for the lead out).
    let back = if ccw { -lead.sweep } else { lead.sweep };
    let c = [start[0] + r * w[0], start[1] + r * w[1]];
    let ra = turn([start[0] - c[0], start[1] - c[1]], back);
    let a = [c[0] + ra[0], c[1] + ra[1]];
    // The straight part runs into the arc along its end, or square to it: along its radius.
    let along_in = if lead.perpendicular { [ra[0] / r, ra[1] / r] } else { turn(t, back) };
    let p0 = [a[0] - lead.length * along_in[0], a[1] - lead.length * along_in[1]];
    let mut lead_in = Path::default();
    lead_in.line(p0, a);
    lead_in.arc(a, start, c, ccw);
    let end = cut.end().unwrap_or(start);
    let te = cut.tangent_at(cut.length());
    let we = waste(te);
    let ce = [end[0] + r * we[0], end[1] + r * we[1]];
    let rb = turn([end[0] - ce[0], end[1] - ce[1]], -back);
    let bq = [ce[0] + rb[0], ce[1] + rb[1]];
    let along_out = if lead.perpendicular { [-rb[0] / r, -rb[1] / r] } else { turn(te, -back) };
    let p1 = [bq[0] + lead.length * along_out[0], bq[1] + lead.length * along_out[1]];
    let mut lead_out = Path::default();
    lead_out.arc(end, bq, ce, ccw);
    lead_out.line(bq, p1);
    (lead_in, lead_out)
}

/// Where the tool runs over the tabs along `cut`: `(from, to)` lengths,
/// each the tab's width plus the tool's diameter, centered on the tabs.
pub(crate) fn tab_spans(cut: &Path, tabs: &Tabs, diameter: f64) -> Result<Vec<(f64, f64)>, CamError> {
    let total = cut.length();
    let n = match tabs.layout {
        TabLayout::Count { count } => count as usize,
        TabLayout::Spacing { spacing } => ((total / spacing).round() as usize).max(1),
    };
    let span = tabs.width + diameter;
    if n as f64 * span >= total - 1e-9 {
        return Err(CamError::new("The tabs do not fit along an outline; use fewer or narrower tabs."));
    }
    Ok((0..n)
        .map(|k| {
            let mid = (k as f64 + 0.5) * total / n as f64;
            (mid - span / 2.0, mid + span / 2.0)
        })
        .collect())
}

/// Cuts along `cut` at `z`, up to `tab_top` over the tabs: straight up at
/// the feed before each, straight down at the plunge feed after it.
fn cut_with_tabs(b: &mut PathBuilder, cut: &Path, spans: &[(f64, f64)], z: f64, tab_top: f64, feed: f64, plunge: f64) {
    let mut from = 0.0;
    for &(a, e) in spans {
        cut.slice(from, a).cut(b, z, z, feed);
        let p = cut.point_at(a).unwrap_or_default();
        b.line([p[0], p[1], tab_top], feed);
        cut.slice(a, e).cut(b, tab_top, tab_top, feed);
        let q = cut.point_at(e).unwrap_or_default();
        b.line([q[0], q[1], z], plunge);
        from = e;
    }
    cut.slice(from, cut.length()).cut(b, z, z, feed);
}

fn distance_to(c: &Contour, at: [f64; 2]) -> f64 {
    if c.closed {
        let s = c.started_near(at).vertices[0].pos();
        (s[0] - at[0]).hypot(s[1] - at[1])
    } else {
        let a = c.vertices[0].pos();
        let b = c.vertices[c.vertices.len() - 1].pos();
        (a[0] - at[0]).hypot(a[1] - at[1]).min((b[0] - at[0]).hypot(b[1] - at[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn op(contours: Vec<Contour>, side: Side) -> ContourOp {
        ContourOp {
            starts: Vec::new(),
            both_ways: false,
            overlap: 0.0,
            contours,
            side,
            direction: Direction::Climb,
            depths: Depths { top: 0.0, bottom: -6.0, step_down: 3.0 },
            heights: Heights { clearance: 10.0, retract: 2.0 },
            stock_to_leave: 0.0,
            cutting: Cutting { spindle_rpm: 18000.0, feed: 1000.0, plunge_feed: 300.0 },
            entry: Entry::Plunge,
            tabs: None,
            lead: None,
            links: ContourLinks::default(),
        }
    }

    /// A preferred lead-in position starts each closed outline at its point nearest it.
    #[test]
    fn a_preferred_lead_in_position_starts_the_outline_there() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])], Side::Outside);
        o.starts = vec![[20.0, 30.0]];
        let first = cut_points(&contour(&o, &tool).unwrap(), -0.5)[0];
        assert!((first[0] - 20.0).abs() < 1e-6 && (first[1] - 23.0).abs() < 1e-6, "{first:?}");
        o.starts = vec![[50.0, 10.0]];
        let first = cut_points(&contour(&o, &tool).unwrap(), -0.5)[0];
        assert!((first[0] - 43.0).abs() < 1e-6 && (first[1] - 10.0).abs() < 1e-6, "{first:?}");
    }

    /// Points along every move below `z_above`, arcs and lines sampled
    /// finely.
    fn cut_points(p: &Toolpath, z_above: f64) -> Vec<[f64; 3]> {
        let mut out = Vec::new();
        let mut at = [0.0, 0.0, 100.0];
        for m in &p.moves {
            match m {
                Move::Rapid { .. } => {}
                // Points on the arc itself (a chord between them would
                // stray inside it).
                Move::Arc { .. } => out.extend(crate::toolpath::move_points(at, m, 1e-7).into_iter().filter(|q| q[2] < z_above)),
                Move::Line { to, .. } => {
                    let n = ((to[0] - at[0]).hypot(to[1] - at[1]) / 0.05).ceil().max(1.0) as usize;
                    for k in 0..=n {
                        let t = k as f64 / n as f64;
                        let s = [at[0] + (to[0] - at[0]) * t, at[1] + (to[1] - at[1]) * t, at[2] + (to[2] - at[2]) * t];
                        if s[2] < z_above {
                            out.push(s);
                        }
                    }
                }
            }
            at = m.to();
        }
        out
    }

    /// No point of the cut below the top comes closer to the outlines
    /// than the tool's radius (1e-6 mm allowed), on the waste side.
    fn assert_no_gouge(o: &ContourOp, tool: &Tool, p: &Toolpath) {
        let pts = cut_points(p, o.depths.top);
        assert!(!pts.is_empty());
        for q in pts {
            let d = path::distance_to(&o.contours, [q[0], q[1]]);
            assert!(d >= tool.radius() + o.stock_to_leave - 1e-6, "the tool comes {d} from the outline at {q:?}");
            let inside = o.contours.iter().any(|c| c.contains([q[0], q[1]]));
            assert_eq!(inside, o.side == Side::Inside, "on the wrong side at {q:?}");
        }
    }

    #[test]
    fn tabs_stand_where_asked_and_the_passes_rise_over_them() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])], Side::Outside);
        o.depths = Depths { top: 0.0, bottom: -6.0, step_down: 2.0 };
        o.tabs = Some(Tabs { layout: TabLayout::Count { count: 4 }, width: 4.0, height: 1.5 });
        let p = contour(&o, &tool).unwrap();
        assert_no_gouge(&o, &tool, &p);
        // The loop: 40x20 grown by 3 with round corners.
        let total = 120.0 + std::f64::consts::TAU * 3.0;
        let lp = Path::of(&contour_loops(&o, &tool).unwrap()[0]);
        assert!((lp.length() - total).abs() < 1e-9);
        // The passes at -2 and -4 are above the tabs' top (-4.5), only the
        // last rises: four times to -4.5.
        let tops: Vec<[f64; 3]> = p
            .moves
            .iter()
            .filter_map(|m| match m {
                Move::Line { to, feed } if *feed == 1000.0 && (to[2] + 4.5).abs() < 1e-12 => Some(*to),
                _ => None,
            })
            .collect();
        assert!(tops.len() >= 4, "{tops:?}");
        // Over each tab the tool stays at the tab's top for the tab's width
        // plus the diameter, centered at a quarter of the loop apart.
        let mut at: [f64; 3] = [0.0; 3];
        let mut over = 0.0;
        let mut rises = 0;
        for m in &p.moves {
            let to = m.to();
            if (at[2] + 4.5).abs() < 1e-12 && (to[2] + 4.5).abs() < 1e-12 {
                over += crate::toolpath::move_length(at, m);
            }
            if (at[2] + 6.0).abs() < 1e-12 && (to[2] + 4.5).abs() < 1e-12 {
                rises += 1;
            }
            at = to;
        }
        assert_eq!(rises, 4);
        assert!((over - 4.0 * 10.0).abs() < 1e-5, "{over}");
        // Nothing of the last pass runs at the bottom inside a tab's span.
        let spans = tab_spans(&lp, o.tabs.as_ref().unwrap(), 6.0).unwrap();
        for (a, e) in &spans {
            assert!((e - a - 10.0).abs() < 1e-12);
        }
        assert!((spans[1].0 + 5.0 - 1.5 * total / 4.0).abs() < 1e-9);
    }

    #[test]
    fn tabs_by_spacing_and_tabs_that_do_not_fit() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let lp = Path::of(&Contour::rectangle([0.0, 0.0], [100.0, 50.0]));
        let t = Tabs { layout: TabLayout::Spacing { spacing: 70.0 }, width: 5.0, height: 1.0 };
        assert_eq!(tab_spans(&lp, &t, tool.diameter).unwrap().len(), 4);
        let crowded = Tabs { layout: TabLayout::Count { count: 30 }, ..t };
        assert!(tab_spans(&lp, &crowded, tool.diameter).is_err());
        let d = Depths { top: 0.0, bottom: -3.0, step_down: 1.0 };
        assert!(Tabs { height: 3.0, ..t }.validate(&d).is_err());
        assert!(t.validate(&d).is_ok());
    }

    #[test]
    fn lead_arcs_are_tangent_to_the_cut_and_on_the_waste_side() {
        let tool = Tool::flat_end_mill(1, 6.0);
        for side in [Side::Outside, Side::Inside] {
            for direction in [Direction::Climb, Direction::Conventional] {
                let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 30.0])], side);
                o.direction = direction;
                o.lead = Some(Lead::new(2.0, 1.0));
                let loops = contour_loops(&o, &tool).unwrap();
                let cut = Path::of(&loops[0].started_near([20.0, -10.0]));
                let (lead_in, lead_out) = leads(&cut, o.lead.as_ref().unwrap(), direction == Direction::Conventional);
                // The arcs end and start on the cut, going its way there.
                assert_eq!(lead_in.end(), cut.start());
                assert_eq!(lead_out.start(), cut.end());
                let t_in = lead_in.tangent_at(lead_in.length());
                let t_cut = cut.tangent_at(0.0);
                assert!((t_in[0] - t_cut[0]).abs() < 1e-9 && (t_in[1] - t_cut[1]).abs() < 1e-9);
                let t_out = lead_out.tangent_at(0.0);
                let t_end = cut.tangent_at(cut.length());
                assert!((t_out[0] - t_end[0]).abs() < 1e-9 && (t_out[1] - t_end[1]).abs() < 1e-9);
                // A quarter circle of the radius and the straight length.
                assert!((lead_in.length() - (std::f64::consts::PI + 1.0)).abs() < 1e-9);
                let p = contour(&o, &tool).unwrap();
                assert_no_gouge(&o, &tool, &p);
                // Another sweep: the arc that much of a circle, still tangent to the cut.
                let wide = Lead { sweep: 45.0, ..Lead::new(2.0, 1.0) };
                let (lead_in, lead_out) = leads(&cut, &wide, direction == Direction::Conventional);
                assert!((lead_in.length() - (std::f64::consts::PI / 2.0 + 1.0)).abs() < 1e-9);
                assert!((lead_out.length() - (std::f64::consts::PI / 2.0 + 1.0)).abs() < 1e-9);
                let t_in = lead_in.tangent_at(lead_in.length());
                assert!((t_in[0] - t_cut[0]).abs() < 1e-9 && (t_in[1] - t_cut[1]).abs() < 1e-9);
            }
        }
        assert!(Lead { sweep: 0.0, ..Lead::new(2.0, 1.0) }.validate().is_err());
        assert!(Lead { sweep: 200.0, ..Lead::new(2.0, 1.0) }.validate().is_err());
    }

    #[test]
    fn a_lead_into_the_part_is_refused() {
        let tool = Tool::flat_end_mill(1, 6.0);
        // The tool center runs round a circle of radius 5: a lead arc of
        // radius 6 cannot stay inside it.
        let mut o = op(vec![Contour::circle([0.0, 0.0], 8.0)], Side::Inside);
        o.lead = Some(Lead::new(6.0, 0.0));
        assert!(contour(&o, &tool).unwrap_err().message.contains("lead"));
    }

    #[test]
    fn a_helix_entry_outside_and_a_ramp_on_an_open_line_keep_off_the_part() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])], Side::Outside);
        o.entry = Entry::Helix { radius: 2.0, angle: 5.0 };
        let p = contour(&o, &tool).unwrap();
        assert_no_gouge(&o, &tool, &p);
        let helix_turns = p
            .moves
            .iter()
            .filter(|m| matches!(m, Move::Arc { to, center, .. } if ((center[0] - to[0]).hypot(center[1] - to[1]) - 2.0).abs() < 1e-9))
            .count();
        assert!(helix_turns >= 4, "{helix_turns}");
        // No straight plunge into uncut material: below the top, or below what the last depth
        // cut (the tool comes back down into its own helix there after retracting).
        let mut deepest = 0.0_f64;
        assert!(!p.moves.windows(2).any(|w| {
            let (a, b) = (w[0].to(), w[1].to());
            let bad = matches!(w[1], Move::Line { .. }) && a[0] == b[0] && a[1] == b[1] && b[2] < deepest - 1e-9 && b[2] < a[2];
            deepest = deepest.min(b[2]);
            bad
        }));
        let mut on = op(vec![Contour::open(vec![crate::geom::Vertex::line(0.0, 0.0), crate::geom::Vertex::line(30.0, 0.0)])], Side::On);
        on.entry = Entry::Helix { radius: 2.0, angle: 5.0 };
        let q = contour(&on, &tool).unwrap();
        // On the line a helix would cut beside it: the ramp runs along it.
        assert!(q.moves.iter().all(|m| m.to()[1] == 0.0));
        assert!(q.moves.iter().any(|m| matches!(m, Move::Line { to, feed } if *feed == 300.0 && to[0] > 1.0)));
    }

    #[test]
    fn outside_of_a_square_is_offset_by_the_radius_with_round_corners_clockwise() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let loops = contour_loops(&op(vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])], Side::Outside), &tool).unwrap();
        assert_eq!(loops.len(), 1);
        let l = &loops[0];
        assert!(!l.is_ccw(), "climb outside runs clockwise");
        // The square grown by 3 with quarter circles: 40x20 + perimeter*3 + pi*9.
        let expected = 800.0 + 120.0 * 3.0 + std::f64::consts::PI * 9.0;
        assert!((l.area().abs() - expected).abs() < 1e-6, "{}", l.area());
        assert_eq!(l.segments().iter().filter(|s| s.arc.is_some()).count(), 4);
    }

    #[test]
    fn inside_of_a_circle_shrinks_by_the_radius_counter_clockwise() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::circle([0.0, 0.0], 10.0)], Side::Inside);
        let loops = contour_loops(&o, &tool).unwrap();
        assert_eq!(loops.len(), 1);
        assert!(loops[0].is_ccw(), "climb inside runs counter-clockwise");
        assert!((loops[0].area() - std::f64::consts::PI * 49.0).abs() < 1e-6);
        o.direction = Direction::Conventional;
        assert!(!contour_loops(&o, &tool).unwrap()[0].is_ccw());
        o.stock_to_leave = 0.5;
        assert!((contour_loops(&o, &tool).unwrap()[0].area().abs() - std::f64::consts::PI * 6.5 * 6.5).abs() < 1e-6);
    }

    #[test]
    fn a_tool_too_big_for_the_hole_is_refused() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let e = contour(&op(vec![Contour::circle([0.0, 0.0], 2.0)], Side::Inside), &tool).unwrap_err();
        assert_eq!(e.message, "The tool does not fit inside an outline.");
    }

    #[test]
    fn outlines_close_together_do_not_gouge_each_other() {
        // Two squares 2 mm apart, a 6 mm tool outside both: the offsets
        // meet and become one loop round both.
        let tool = Tool::flat_end_mill(1, 6.0);
        let a = Contour::rectangle([0.0, 0.0], [10.0, 10.0]);
        let b = Contour::rectangle([12.0, 0.0], [22.0, 10.0]);
        let loops = contour_loops(&op(vec![a.clone(), b.clone()], Side::Outside), &tool).unwrap();
        assert_eq!(loops.len(), 1);
        for s in loops[0].segments() {
            for c in [&a, &b] {
                assert!(!c.contains(s.start));
            }
        }
    }

    #[test]
    fn passes_go_down_in_steps_and_end_at_the_clearance() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let p = contour(&op(vec![Contour::rectangle([0.0, 0.0], [40.0, 20.0])], Side::Outside), &tool).unwrap();
        assert!(matches!(p.moves[0], Move::Rapid { to } if to[2] == 10.0));
        let plunges: Vec<f64> = p
            .moves
            .iter()
            .filter_map(|m| match m {
                Move::Line { to, feed } if *feed == 300.0 => Some(to[2]),
                _ => None,
            })
            .collect();
        assert_eq!(plunges, vec![-3.0, -6.0]);
        assert_eq!(p.moves.last().unwrap().to()[2], 10.0);
        let (min, max) = p.bounds().unwrap();
        assert!((min[0] + 3.0).abs() < 1e-6 && (max[0] - 43.0).abs() < 1e-6);
        assert_eq!(min[2], -6.0);
    }

    #[test]
    fn an_open_outline_is_cut_one_way_or_both_ways() {
        let tool = Tool::flat_end_mill(1, 3.0);
        let line = Contour::open(vec![crate::geom::Vertex::line(0.0, 0.0), crate::geom::Vertex::line(30.0, 0.0)]);
        let cuts = |o: &ContourOp| -> Vec<[f64; 3]> {
            let p = contour(o, &tool).unwrap();
            p.moves.iter().filter(|m| matches!(m, Move::Line { feed, .. } if *feed == 1000.0)).map(|m| m.to()).collect()
        };
        // One way, as Fusion's with Both Ways off: back to the start through the air.
        let mut o = op(vec![line.clone()], Side::On);
        assert_eq!(cuts(&o), vec![[30.0, 0.0, -3.0], [30.0, 0.0, -6.0]]);
        let p = contour(&o, &tool).unwrap();
        let ups = p.moves.iter().filter(|m| matches!(m, Move::Rapid { to } if (to[2] - 2.0).abs() < 1e-9)).count();
        assert!(ups >= 2, "up to the retract height between the depths");
        o.both_ways = true;
        assert_eq!(cuts(&o), vec![[30.0, 0.0, -3.0], [0.0, 0.0, -6.0]]);
        // Its own way even when the tool starts nearer its end, as Fusion's chain.
        let back = Contour::open(vec![crate::geom::Vertex::line(30.0, 0.0), crate::geom::Vertex::line(0.0, 0.0)]);
        assert_eq!(cuts(&op(vec![back], Side::On)), vec![[0.0, 0.0, -3.0], [0.0, 0.0, -6.0]]);
        // Leads at both ends of an open outline, on each depth.
        o.both_ways = false;
        o.lead = Some(Lead::new(1.0, 1.0));
        let led = contour(&o, &tool).unwrap();
        assert!(led.moves.iter().filter(|m| matches!(m, Move::Arc { .. })).count() >= 4);
        assert!(contour(&op(vec![line], Side::Outside), &tool).is_err());
    }

    #[test]
    fn a_ball_end_mill_is_refused() {
        let mut tool = Tool::flat_end_mill(1, 6.0);
        tool.shape = crate::tool::ToolShape::BallEndMill;
        assert!(contour(&op(vec![Contour::rectangle([0.0, 0.0], [10.0, 10.0])], Side::Outside), &tool).is_err());
    }

    #[test]
    fn lead_feeds_lead_out_vertical_lead_and_staying_down() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 30.0])], Side::Outside);
        o.lead = Some(Lead::new(3.0, 2.0));
        o.links = ContourLinks {
            lead_out: LeadOut::Off,
            vertical_radius: Some(2.0),
            lead_in_feed: Some(400.0),
            keep_down: Some(1.0),
            ..Default::default()
        };
        let p = contour(&o, &tool).unwrap();
        let feeds: Vec<f64> = p
            .moves
            .iter()
            .filter_map(|m| match m {
                Move::Line { feed, .. } | Move::Arc { feed, .. } => Some(*feed),
                Move::Rapid { .. } => None,
            })
            .collect();
        assert!(feeds.contains(&400.0), "the lead in at its own feed");
        // Two levels and staying down: the tool never goes back up to the retract height (2)
        // between them, only to 1 over the first level (-3 + 1).
        let rapids_up: Vec<f64> = p.moves.iter().filter_map(|m| if let Move::Rapid { to } = m { Some(to[2]) } else { None }).collect();
        assert!(rapids_up.iter().any(|z| (z + 2.0).abs() < 1e-9), "{rapids_up:?}");
        // The vertical lead: the first cut move goes down to 2 over the first level (-3 + 2)
        // behind the lead in.
        let first_line = p.moves.iter().find_map(|m| if let Move::Line { to, .. } = m { Some(*to) } else { None }).unwrap();
        assert!((first_line[2] + 1.0).abs() < 1e-9, "{first_line:?}");
        // A way back longer than the maximum stay-down distance: up to the retract height.
        o.links.stay_down_max = Some(0.5);
        let far = contour(&o, &tool).unwrap();
        let at_retract = |t: &Toolpath| t.moves.iter().filter(|m| matches!(m, Move::Rapid { to } if (to[2] - 2.0).abs() < 1e-9)).count();
        assert!(at_retract(&far) > at_retract(&p), "{} vs {}", at_retract(&far), at_retract(&p));
        o.links.stay_down_max = None;
        o.links.lead_in_feed = Some(-1.0);
        assert!(contour(&o, &tool).is_err());
    }

    #[test]
    fn a_closed_outline_starts_at_its_nearest_corner_and_overlaps_its_start() {
        // A rounded corner at the origin, as an outside profile's tool path has: of the two
        // joins as near the origin, the one the arc starts from, as Fusion picks.
        use crate::geom::Vertex;
        let t = (std::f64::consts::FRAC_PI_8).tan();
        let c = Contour {
            vertices: vec![
                Vertex { x: 0.0, y: -3.0, bulge: -t },
                Vertex { x: -3.0, y: 0.0, bulge: 0.0 },
                Vertex { x: -3.0, y: 30.0, bulge: 0.0 },
                Vertex { x: 40.0, y: 30.0, bulge: 0.0 },
                Vertex { x: 40.0, y: -3.0, bulge: 0.0 },
            ],
            closed: true,
        };
        let mut turned = c.clone();
        turned.vertices.rotate_left(2);
        let s = started_at_corner(&turned, [0.0, 0.0]);
        assert_eq!((s.vertices[0].x, s.vertices[0].y), (0.0, -3.0));
        // Finishing Overlap: round to the start, then 5 mm more along the first pieces.
        let whole = Path::of(&s).length();
        let p = overlapped(&s, 5.0);
        assert!((p.length() - whole - 5.0).abs() < 1e-9, "{} vs {}", p.length(), whole);
        assert!((overlapped(&s, 0.0).length() - whole).abs() < 1e-9);
    }

    #[test]
    fn a_perpendicular_lead_runs_along_the_arc_radius() {
        // A quarter-turn arc with the straight part square to it: the straight part runs
        // alongside the cut, offset by the radius, as the lead is mirrored at the exit.
        let mut cut = Path::default();
        cut.line([10.0, 0.0], [0.0, 0.0]);
        let lead = Lead { radius: 1.0, length: 5.0, sweep: 90.0, perpendicular: true };
        let (lead_in, lead_out) = leads(&cut, &lead, false);
        let (s, e) = (lead_in.start().unwrap_or_default(), lead_out.end().unwrap_or_default());
        let a = lead_in.segs[0].end;
        assert!((a[0] - 11.0).abs() < 1e-9 && (a[1] + 1.0).abs() < 1e-9, "{a:?}");
        assert!((s[0] - 6.0).abs() < 1e-9 && (s[1] + 1.0).abs() < 1e-9, "{s:?}");
        assert!((e[0] - 4.0).abs() < 1e-9 && (e[1] + 1.0).abs() < 1e-9, "{e:?}");
        assert_eq!(lead_in.start(), Some(s));
        assert_eq!(lead_out.start(), cut.end());
    }

    #[test]
    fn the_vertical_lead_out_mirrors_the_lead_in_on_every_depth() {
        let tool = Tool::flat_end_mill(1, 6.0);
        let mut o = op(vec![Contour::rectangle([0.0, 0.0], [40.0, 30.0])], Side::Outside);
        o.lead = Some(Lead::new(3.0, 2.0));
        o.links = ContourLinks { lead_out: LeadOut::Same, vertical_radius: Some(2.0), ..Default::default() };
        let p = contour(&o, &tool).unwrap();
        // Before each rapid up after a cut, the tool has climbed out by the vertical radius
        // (2 over each level, -3 and -6), feeding as Fusion's vertical lead out.
        let mut climbs = Vec::new();
        for w in p.moves.windows(2) {
            if let (Move::Line { to, .. }, Move::Rapid { to: up }) = (w[0], w[1])
                && up[2] > to[2]
            {
                climbs.push((to[2] * 1000.0).round() as i64);
            }
        }
        assert_eq!(climbs, vec![-1000, -4000], "{climbs:?}");
    }
}
