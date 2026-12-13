// SPDX-License-Identifier: MIT
//! Trace and Slot (PureCAD's CAM roadmap, phase 1), both built on the
//! contour's passes, entries, leads and tabs:
//!
//! - Trace runs the tool along outlines, open or closed, with its center
//!   on them or beside them on the left or the right of the way they run;
//!   any tool shape, so a V-bit along a sketch engraves it.
//! - Slot cuts slots drawn as their outline (two sides and two half-circle
//!   ends, straight or bent round an arc) or as their center line, down
//!   the middle at the tool's width, ramping in along the slot; a slot
//!   wider than the tool then has its walls cut inside the outline.

use cavalier_contours::polyline::PlineSource;
use serde::{Deserialize, Serialize};

use super::contour::{ContourOp, Lead, Side, Tabs, contour};
use super::entry::Entry;
use super::{Depths, Direction, Heights};
use crate::CamError;
use crate::geom::{Contour, Vertex, segment};
use crate::tool::{Cutting, Tool, ToolShape};
use crate::toolpath::Toolpath;

/// Where the tool runs on a traced outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceSide {
    /// The tool's center on the outline.
    #[default]
    Center,
    /// Beside it on the left of the way the outline runs, its edge on it.
    Left,
    /// Beside it on the right.
    Right,
}

/// A trace operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceOp {
    pub contours: Vec<Contour>,
    #[serde(default)]
    pub side: TraceSide,
    /// From the outlines' height down to the cut's floor.
    pub depths: Depths,
    pub heights: Heights,
    pub cutting: Cutting,
    #[serde(default)]
    pub entry: Entry,
    /// An open outline cut back and forth, one way on each depth.
    #[serde(default)]
    pub both_ways: bool,
    #[serde(default)]
    pub lead: Option<Lead>,
    #[serde(default)]
    pub tabs: Option<Tabs>,
}

/// The tool as a flat end mill of the same size, for the contour's checks:
/// on the line the tool's center is all that matters.
fn as_flat(tool: &Tool) -> Tool {
    Tool { shape: ToolShape::FlatEndMill, ..tool.clone() }
}

/// `c` moved `d` to the left of the way it runs (to the right when `d` is
/// negative): the pieces the offset leaves.
fn beside(c: &Contour, d: f64) -> Vec<Contour> {
    c.to_pline().parallel_offset(d).iter().filter(|p| p.vertex_count() > 1 && p.path_length() > 1e-3).map(Contour::from_pline).collect()
}

/// The toolpath of a trace operation.
pub fn trace(op: &TraceOp, tool: &Tool) -> Result<Toolpath, CamError> {
    if op.contours.is_empty() {
        return Err(CamError::new("The trace has no outlines."));
    }
    let r = tool.radius();
    let mut contours = Vec::new();
    for c in &op.contours {
        c.validate().map_err(CamError::new)?;
        match op.side {
            TraceSide::Center => contours.push(c.clone()),
            TraceSide::Left => contours.extend(beside(c, r)),
            TraceSide::Right => contours.extend(beside(c, -r)),
        }
    }
    if contours.is_empty() {
        return Err(CamError::new("The tool does not fit beside the outlines on that side."));
    }
    let c = ContourOp {
        contours,
        side: Side::On,
        direction: Direction::Climb,
        depths: op.depths,
        heights: op.heights,
        stock_to_leave: 0.0,
        cutting: op.cutting,
        entry: op.entry,
        tabs: op.tabs,
        lead: op.lead,
        links: Default::default(),
        starts: Vec::new(),
        both_ways: op.both_ways,
        overlap: 0.0,
    };
    contour(&c, &as_flat(tool))
}

/// A slot operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotOp {
    /// Each slot's closed outline, or an open center line (a slot as wide
    /// as the tool).
    pub slots: Vec<Contour>,
    pub depths: Depths,
    pub heights: Heights,
    pub cutting: Cutting,
    /// How the tool goes into each pass; a ramp along the slot by default.
    #[serde(default = "slot_entry")]
    pub entry: Entry,
    /// Material left on the walls of a slot wider than the tool (mm).
    #[serde(default)]
    pub stock_to_leave: f64,
}

fn slot_entry() -> Entry {
    Entry::Ramp { angle: 3.0 }
}

/// A slot's center line and width, from its outline: two sides and two
/// half-circle ends of the same radius, in any order round the outline.
pub fn slot_center(outline: &Contour) -> Result<(Contour, f64), CamError> {
    let not_a_slot = || CamError::new("An outline is not a slot: it needs two sides and two half-circle ends.");
    // A sketch's arcs come in quarters, and a side may come in pieces: joined first, from where
    // a side meets an end (pieces are not joined across the outline's start).
    let n = outline.vertices.len();
    let seam = (0..n).find(|&k| outline.vertices[(k + n - 1) % n].bulge == 0.0 && outline.vertices[k].bulge != 0.0).unwrap_or(0);
    let mut turned = outline.clone();
    turned.vertices.rotate_left(seam);
    let joined = turned.to_pline().remove_redundant(crate::geom::POS_EPS).map(|p| Contour::from_pline(&p));
    let v = &joined.as_ref().unwrap_or(&turned).vertices;
    if !outline.closed || v.len() != 4 {
        return Err(not_a_slot());
    }
    let half = |k: usize| (v[k].bulge.abs() - 1.0).abs() < 1e-6;
    // The ends are segments 1 and 3 counted from `i`.
    let i = (0..4).find(|&i| half((i + 1) % 4) && half((i + 3) % 4) && !half(i) && !half((i + 2) % 4)).ok_or_else(not_a_slot)?;
    let seg = |k: usize| segment(v[k % 4], v[(k + 1) % 4]);
    let (end_b, end_a) = (seg(i + 1), seg(i + 3));
    let (Some((cb, _)), Some((ca, _))) = (end_b.arc, end_a.arc) else {
        return Err(not_a_slot());
    };
    let rb = super::path::dist2(end_b.start, cb);
    let ra = super::path::dist2(end_a.start, ca);
    if (ra - rb).abs() > 1e-6 * ra.max(1.0) {
        return Err(CamError::new("A slot's two ends are not the same size."));
    }
    // The side from end A to end B runs as the center line does: a line,
    // or an arc of the same sweep.
    let center = Contour::open(vec![Vertex::new(ca[0], ca[1], v[i].bulge), Vertex::line(cb[0], cb[1])]);
    Ok((center, 2.0 * ra))
}

/// The toolpath of a slot operation.
pub fn slot(op: &SlotOp, tool: &Tool) -> Result<Toolpath, CamError> {
    if op.slots.is_empty() {
        return Err(CamError::new("The slot operation has no slots."));
    }
    let mut out = Toolpath::default();
    for s in &op.slots {
        s.validate().map_err(CamError::new)?;
        let (center, width) = if s.closed { slot_center(s)? } else { (s.clone(), tool.diameter) };
        if tool.diameter > width + 1e-6 {
            return Err(CamError::new("The tool is wider than a slot."));
        }
        let mut path = contour(
            &ContourOp {
                contours: vec![center],
                side: Side::On,
                direction: Direction::Climb,
                depths: op.depths,
                heights: op.heights,
                stock_to_leave: 0.0,
                cutting: op.cutting,
                entry: op.entry,
                tabs: None,
                lead: None,
                links: Default::default(),
                starts: Vec::new(),
                both_ways: true,
                overlap: 0.0,
            },
            tool,
        )?;
        // Wider than the tool: the walls inside the outline, at each depth.
        if s.closed && width - tool.diameter > 2.0 * op.stock_to_leave + 1e-3 {
            let walls = ContourOp {
                contours: vec![s.clone()],
                side: Side::Inside,
                direction: Direction::Climb,
                depths: op.depths,
                heights: op.heights,
                stock_to_leave: op.stock_to_leave,
                cutting: op.cutting,
                entry: Entry::Plunge,
                tabs: None,
                lead: None,
                links: Default::default(),
                starts: Vec::new(),
                both_ways: false,
                overlap: 0.0,
            };
            path.moves.extend(contour(&walls, tool)?.moves);
        }
        out.moves.extend(path.moves);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::Move;

    fn cutting() -> Cutting {
        Cutting { spindle_rpm: 12000.0, feed: 800.0, plunge_feed: 200.0 }
    }

    fn depths() -> Depths {
        Depths { top: 0.0, bottom: -2.0, step_down: 2.0 }
    }

    fn heights() -> Heights {
        Heights { clearance: 10.0, retract: 2.0 }
    }

    /// The cutting moves' ends at the floor.
    fn floor(p: &Toolpath) -> Vec<[f64; 2]> {
        p.moves.iter().filter(|m| !matches!(m, Move::Rapid { .. })).map(Move::to).filter(|t| t[2] == -2.0).map(|t| [t[0], t[1]]).collect()
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> Contour {
        Contour::open(vec![Vertex::line(a[0], a[1]), Vertex::line(b[0], b[1])])
    }

    fn op(c: Contour, side: TraceSide) -> TraceOp {
        TraceOp {
            contours: vec![c],
            side,
            depths: depths(),
            heights: heights(),
            cutting: cutting(),
            entry: Entry::Plunge,
            both_ways: false,
            lead: None,
            tabs: None,
        }
    }

    #[test]
    fn a_trace_runs_on_the_line_or_a_tool_radius_to_its_left_or_right() {
        // Along X from (0, 0) to (50, 0) with a 6 mm tool.
        let c = line([0.0, 0.0], [50.0, 0.0]);
        let on = floor(&trace(&op(c.clone(), TraceSide::Center), &Tool::flat_end_mill(1, 6.0)).unwrap());
        assert_eq!(on, vec![[0.0, 0.0], [50.0, 0.0]]);
        let left = floor(&trace(&op(c.clone(), TraceSide::Left), &Tool::flat_end_mill(1, 6.0)).unwrap());
        assert!(left.iter().all(|p| (p[1] - 3.0).abs() < 1e-9), "{left:?}");
        let right = floor(&trace(&op(c, TraceSide::Right), &Tool::flat_end_mill(1, 6.0)).unwrap());
        assert!(right.iter().all(|p| (p[1] + 3.0).abs() < 1e-9), "{right:?}");
    }

    #[test]
    fn a_v_bit_engraves_along_the_line() {
        let mut v = Tool::flat_end_mill(2, 6.0);
        v.shape = ToolShape::VBit { angle: 60.0, tip_diameter: 0.2 };
        let mut o = op(line([0.0, 0.0], [20.0, 10.0]), TraceSide::Center);
        o.depths = Depths { top: 0.0, bottom: -0.5, step_down: 1.0 };
        let p = trace(&o, &v).unwrap();
        let (min, _) = p.bounds().unwrap();
        assert_eq!(min[2], -0.5);
    }

    /// A slot from (10, 10) to (40, 10), 8 mm wide.
    fn straight_slot() -> Contour {
        Contour::closed(vec![Vertex::line(10.0, 6.0), Vertex::new(40.0, 6.0, 1.0), Vertex::line(40.0, 14.0), Vertex::new(10.0, 14.0, 1.0)])
    }

    #[test]
    fn a_slots_center_line_runs_between_its_round_ends() {
        let (c, w) = slot_center(&straight_slot()).unwrap();
        assert_eq!(w, 8.0);
        assert_eq!(c.vertices.len(), 2);
        let ends = [c.vertices[0].pos(), c.vertices[1].pos()];
        assert!(ends.contains(&[10.0, 10.0]) && ends.contains(&[40.0, 10.0]), "{ends:?}");
        assert_eq!(c.vertices[0].bulge, 0.0);
        // A bent slot: the inner and outer arcs about (0, 0), radii 18 and
        // 22, a quarter turn; the ends 2 mm in radius at 20 mm.
        let q = (std::f64::consts::PI / 8.0).tan();
        let bent =
            Contour::closed(vec![Vertex::new(18.0, 0.0, -1.0), Vertex::new(22.0, 0.0, q), Vertex::new(0.0, 22.0, -1.0), Vertex::new(0.0, 18.0, -q)]);
        let (c, w) = slot_center(&bent).unwrap();
        assert!((w - 4.0).abs() < 1e-9);
        // From one end's center to the other's, along the 20 mm arc.
        let s = crate::geom::segment(c.vertices[0], c.vertices[1]);
        let (center, _) = s.arc.unwrap();
        assert!(center[0].abs() < 1e-9 && center[1].abs() < 1e-9);
        assert!((s.start[0].hypot(s.start[1]) - 20.0).abs() < 1e-9);
        // As a sketch gives it: each end in four quarters, a side in two, starting inside an end.
        let q = (std::f64::consts::PI / 16.0).tan();
        let d = 4.0 * std::f64::consts::FRAC_1_SQRT_2;
        let pieces = Contour::closed(vec![
            Vertex::new(40.0 + d, 10.0 - d, q),
            Vertex::new(44.0, 10.0, q),
            Vertex::new(40.0 + d, 10.0 + d, q),
            Vertex::line(40.0, 14.0),
            Vertex::line(25.0, 14.0),
            Vertex::new(10.0, 14.0, q),
            Vertex::new(10.0 - d, 10.0 + d, q),
            Vertex::new(6.0, 10.0, q),
            Vertex::new(10.0 - d, 10.0 - d, q),
            Vertex::line(10.0, 6.0),
            Vertex::new(40.0, 6.0, q),
        ]);
        let (c, w) = slot_center(&pieces).unwrap();
        assert!((w - 8.0).abs() < 1e-9, "{w}");
        let ends = [c.vertices[0].pos(), c.vertices[1].pos()];
        let near = |p: [f64; 2], x: f64| (p[0] - x).abs() < 1e-9 && (p[1] - 10.0).abs() < 1e-9;
        assert!(ends.iter().any(|p| near(*p, 10.0)) && ends.iter().any(|p| near(*p, 40.0)), "{ends:?}");
        // A rectangle or a circle is no slot.
        assert!(slot_center(&Contour::rectangle([0.0, 0.0], [10.0, 5.0])).is_err());
        assert!(slot_center(&Contour::circle([0.0, 0.0], 5.0)).is_err());
    }

    fn slot_op(slots: Vec<Contour>) -> SlotOp {
        SlotOp { slots, depths: depths(), heights: heights(), cutting: cutting(), entry: Entry::Plunge, stock_to_leave: 0.0 }
    }

    #[test]
    fn a_slot_as_wide_as_the_tool_is_one_cut_down_the_middle() {
        let p = slot(&slot_op(vec![straight_slot()]), &Tool::flat_end_mill(1, 8.0)).unwrap();
        let f = floor(&p);
        assert!(f.iter().all(|q| (q[1] - 10.0).abs() < 1e-9), "{f:?}");
        assert!(f.contains(&[10.0, 10.0]) && f.contains(&[40.0, 10.0]));
        // A tool wider than the slot is refused.
        assert!(slot(&slot_op(vec![straight_slot()]), &Tool::flat_end_mill(1, 10.0)).is_err());
    }

    #[test]
    fn a_slot_wider_than_the_tool_has_its_walls_cut_after_the_middle() {
        let p = slot(&slot_op(vec![straight_slot()]), &Tool::flat_end_mill(1, 6.0)).unwrap();
        let f = floor(&p);
        // The walls pass a tool radius in from the outline: y 9 and 11,
        // round ends of 1 mm.
        assert!(f.iter().any(|q| (q[1] - 9.0).abs() < 1e-9));
        assert!(f.iter().any(|q| (q[1] - 11.0).abs() < 1e-9));
        assert!(f.iter().all(|q| q[1] >= 9.0 - 1e-9 && q[1] <= 11.0 + 1e-9 && q[0] >= 9.0 - 1e-9 && q[0] <= 41.0 + 1e-9), "{f:?}");
    }
}
