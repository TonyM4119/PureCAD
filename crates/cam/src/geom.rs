// SPDX-License-Identifier: MIT
//! Planar outlines of lines and arcs, the input of the 2.5-axis
//! operations: a vertex's `bulge` makes the segment from it to the next
//! vertex an arc (`tan(sweep / 4)`, positive counter-clockwise; zero is a
//! line), the form the offsets work in (cavalier_contours), so that arcs
//! stay arcs through the tool radius compensation and come out of the
//! post-processors as G2 and G3.

use cavalier_contours::core::math::Vector2;
use cavalier_contours::polyline::{PlineOrientation, PlineSource, PlineSourceMut, PlineVertex, Polyline, seg_arc_radius_and_center};
use serde::{Deserialize, Serialize};

/// Positions closer than this are the same (mm).
pub const POS_EPS: f64 = 1e-6;

/// A vertex of an outline: its position and the bulge of the segment that
/// starts at it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub x: f64,
    pub y: f64,
    /// `tan(sweep / 4)` of the arc to the next vertex: positive
    /// counter-clockwise, zero for a line; at most 1 in size (a half circle).
    #[serde(default)]
    pub bulge: f64,
}

impl Vertex {
    pub fn new(x: f64, y: f64, bulge: f64) -> Self {
        Vertex { x, y, bulge }
    }

    pub fn line(x: f64, y: f64) -> Self {
        Vertex { x, y, bulge: 0.0 }
    }

    pub fn pos(&self) -> [f64; 2] {
        [self.x, self.y]
    }
}

fn closed_by_default() -> bool {
    true
}

/// An outline in the plane of the operation, in the work coordinates (mm).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contour {
    pub vertices: Vec<Vertex>,
    /// A closed outline joins its last vertex to the first (by the last
    /// vertex's bulge).
    #[serde(default = "closed_by_default")]
    pub closed: bool,
}

impl Contour {
    pub fn closed(vertices: Vec<Vertex>) -> Self {
        Contour { vertices, closed: true }
    }

    pub fn open(vertices: Vec<Vertex>) -> Self {
        Contour { vertices, closed: false }
    }

    /// A closed polygon through `points`.
    pub fn polygon(points: &[[f64; 2]]) -> Self {
        Contour::closed(points.iter().map(|p| Vertex::line(p[0], p[1])).collect())
    }

    /// The rectangle between two corners, counter-clockwise.
    pub fn rectangle(min: [f64; 2], max: [f64; 2]) -> Self {
        Contour::polygon(&[[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]]])
    }

    /// A circle, counter-clockwise, as two half circles starting on its
    /// right (+X) side.
    pub fn circle(center: [f64; 2], radius: f64) -> Self {
        Contour::closed(vec![Vertex::new(center[0] + radius, center[1], 1.0), Vertex::new(center[0] - radius, center[1], 1.0)])
    }

    /// The signed area: positive for a counter-clockwise outline, zero for
    /// an open one.
    pub fn area(&self) -> f64 {
        if !self.closed {
            return 0.0;
        }
        self.to_pline().area()
    }

    pub fn is_ccw(&self) -> bool {
        self.closed && self.to_pline().orientation() == PlineOrientation::CounterClockwise
    }

    /// The same outline run the other way.
    pub fn reversed(&self) -> Contour {
        let mut p = self.to_pline();
        p.invert_direction_mut();
        Contour::from_pline(&p)
    }

    /// The outline counter-clockwise (`ccw`) or clockwise.
    pub fn oriented(&self, ccw: bool) -> Contour {
        if self.is_ccw() == ccw { self.clone() } else { self.reversed() }
    }

    /// The length of the outline's path.
    pub fn length(&self) -> f64 {
        self.to_pline().path_length()
    }

    /// Checks what the operations need: at least two vertices (three for a
    /// line-only closed outline), finite numbers, bulges within a half
    /// circle, no zero-length segments. The message says what is wrong in
    /// words.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.vertices.len();
        if n < 2 {
            return Err("An outline needs at least two points.".into());
        }
        if self.vertices.iter().any(|v| !(v.x.is_finite() && v.y.is_finite() && v.bulge.is_finite())) {
            return Err("An outline has a point that is not a number.".into());
        }
        if self.vertices.iter().any(|v| v.bulge.abs() > 1.0 + 1e-9) {
            return Err("An outline has an arc of more than half a circle; split it in two.".into());
        }
        let segments = if self.closed { n } else { n - 1 };
        for i in 0..segments {
            let a = self.vertices[i];
            let b = self.vertices[(i + 1) % n];
            if (a.x - b.x).hypot(a.y - b.y) <= POS_EPS {
                return Err("An outline has two points on top of each other.".into());
            }
        }
        if self.closed && self.area().abs() <= POS_EPS {
            return Err("A closed outline encloses no area.".into());
        }
        Ok(())
    }

    pub(crate) fn to_pline(&self) -> Polyline<f64> {
        let mut p = if self.closed { Polyline::new_closed() } else { Polyline::new() };
        for v in &self.vertices {
            p.add(v.x, v.y, v.bulge);
        }
        p
    }

    pub(crate) fn from_pline(p: &Polyline<f64>) -> Contour {
        Contour { vertices: p.iter_vertexes().map(|v| Vertex::new(v.x, v.y, v.bulge)).collect(), closed: p.is_closed() }
    }

    /// The closed outline started again at its point closest to `at`
    /// (a new vertex there when it is inside a segment).
    pub fn started_near(&self, at: [f64; 2]) -> Contour {
        if !self.closed || self.vertices.len() < 2 {
            return self.clone();
        }
        let p = self.to_pline();
        let Some(closest) = p.closest_point(Vector2::new(at[0], at[1]), POS_EPS) else {
            return self.clone();
        };
        match p.rotate_start(closest.seg_start_index, closest.seg_point, POS_EPS) {
            Some(r) => Contour::from_pline(&r),
            None => self.clone(),
        }
    }

    /// Whether `at` is inside the closed outline (by its winding number).
    pub fn contains(&self, at: [f64; 2]) -> bool {
        self.closed && self.to_pline().winding_number(Vector2::new(at[0], at[1])) != 0
    }

    /// The segments in order: `(start, end, arc)`, `arc` the center and
    /// whether it runs counter-clockwise.
    pub fn segments(&self) -> Vec<Segment> {
        let n = self.vertices.len();
        let count = if self.closed { n } else { n.saturating_sub(1) };
        (0..count).map(|i| segment(self.vertices[i], self.vertices[(i + 1) % n])).collect()
    }
}

/// A segment of an outline: a line, or an arc about `center`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: [f64; 2],
    pub end: [f64; 2],
    /// The arc's center and direction (`true`: counter-clockwise).
    pub arc: Option<([f64; 2], bool)>,
}

/// The segment from `a` to `b` by `a`'s bulge.
pub fn segment(a: Vertex, b: Vertex) -> Segment {
    let start = a.pos();
    let end = b.pos();
    if a.bulge.abs() < 1e-12 || (a.x - b.x).hypot(a.y - b.y) <= POS_EPS {
        return Segment { start, end, arc: None };
    }
    let (_, c) = seg_arc_radius_and_center(PlineVertex::new(a.x, a.y, a.bulge), PlineVertex::new(b.x, b.y, b.bulge));
    Segment { start, end, arc: Some(([c.x, c.y], a.bulge > 0.0)) }
}

/// A planar region: an outer outline with islands (holes) inside it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub outer: Contour,
    #[serde(default)]
    pub islands: Vec<Contour>,
}

impl Region {
    pub fn new(outer: Contour, islands: Vec<Contour>) -> Self {
        Region { outer, islands }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.outer.closed || self.islands.iter().any(|i| !i.closed) {
            return Err("A region's outlines must be closed.".into());
        }
        self.outer.validate()?;
        for island in &self.islands {
            island.validate()?;
        }
        Ok(())
    }
}

impl Contour {
    /// A point just inside the closed outline: beside the middle of its first segment, on the
    /// side the outline winds round.
    pub fn inner_point(&self) -> Option<[f64; 2]> {
        if !self.closed || self.vertices.len() < 2 {
            return None;
        }
        let (a, b) = (self.vertices[0], self.vertices[1]);
        let (v1, v2) = (PlineVertex::new(a.x, a.y, a.bulge), PlineVertex::new(b.x, b.y, b.bulge));
        let m = cavalier_contours::polyline::seg_midpoint(v1, v2);
        let t = cavalier_contours::polyline::seg_tangent_vector(v1, v2, m);
        let len = t.x.hypot(t.y);
        if len < 1e-12 {
            return None;
        }
        // The inside of a counter-clockwise outline is on its left.
        let s = if self.is_ccw() { 1.0 } else { -1.0 } * 1e-3 / len;
        Some([m.x - t.y * s, m.y + t.x * s])
    }

    /// The open outline moved `distance` to its left (negative: its right), its ends kept square:
    /// where the tool's centre runs to cut one side of an open chain. `None` when nothing is left.
    pub fn offset_open(&self, distance: f64) -> Option<Contour> {
        if self.closed || self.vertices.len() < 2 {
            return None;
        }
        if distance.abs() < POS_EPS {
            return Some(self.clone());
        }
        let p = self.to_pline();
        let out = cavalier_contours::polyline::PlineSource::parallel_offset(&p, distance);
        // The longest piece, when a tight bend splits it.
        out.iter().max_by(|a, b| a.path_length().total_cmp(&b.path_length())).map(Contour::from_pline)
    }

    /// The open outline carried on in straight lines `start` before its start and `end` past its
    /// end, each along `dirs` (unit directions away from the outline at that end).
    pub fn extended(&self, start: (f64, [f64; 2]), end: (f64, [f64; 2])) -> Contour {
        if self.closed || self.vertices.len() < 2 {
            return self.clone();
        }
        let mut v = self.vertices.clone();
        if start.0 > POS_EPS {
            let s = v[0].pos();
            v.insert(0, Vertex::line(s[0] + start.1[0] * start.0, s[1] + start.1[1] * start.0));
        }
        if end.0 > POS_EPS {
            let n = v.len();
            if let Some(last) = v.get_mut(n - 1) {
                last.bulge = 0.0;
            }
            let e = v[n - 1].pos();
            v.push(Vertex::line(e[0] + end.1[0] * end.0, e[1] + end.1[1] * end.0));
        }
        Contour::open(v)
    }

    /// The unit directions away from the open outline at its start and its end, along it.
    pub fn end_directions(&self) -> Option<([f64; 2], [f64; 2])> {
        let n = self.vertices.len();
        if self.closed || n < 2 {
            return None;
        }
        let unit = |v: Vector2<f64>| {
            let l = v.x.hypot(v.y);
            (l > 1e-12).then(|| [v.x / l, v.y / l])
        };
        let (a, b) = (self.vertices[0], self.vertices[1]);
        let (v1, v2) = (PlineVertex::new(a.x, a.y, a.bulge), PlineVertex::new(b.x, b.y, b.bulge));
        let ts = cavalier_contours::polyline::seg_tangent_vector(v1, v2, v1.pos());
        let (c, d) = (self.vertices[n - 2], self.vertices[n - 1]);
        let (w1, w2) = (PlineVertex::new(c.x, c.y, c.bulge), PlineVertex::new(d.x, d.y, d.bulge));
        let te = cavalier_contours::polyline::seg_tangent_vector(w1, w2, w2.pos());
        Some((unit(Vector2::new(-ts.x, -ts.y))?, unit(te)?))
    }
}

/// The union of closed outlines as outlines that don't overlap: those that touch or overlap
/// are joined into one (counter-clockwise), and the gaps they close round come back clockwise.
/// Outlines that only share an edge are joined too: each is grown a hair (`JOIN`) first and the
/// result shrunk back.
pub fn union(outlines: &[Contour]) -> Vec<Contour> {
    use cavalier_contours::polyline::{BooleanOp, BooleanResultInfo, PlineSource};
    const JOIN: f64 = 1e-4;
    // The offset of a closed outline to its left (inward for counter-clockwise), the biggest piece.
    let offset = |p: &Polyline<f64>, d: f64| -> Option<Polyline<f64>> {
        p.parallel_offset(d).into_iter().max_by(|a, b| a.area().abs().total_cmp(&b.area().abs()))
    };
    let mut acc: Vec<Polyline<f64>> = Vec::new();
    let mut gaps: Vec<Polyline<f64>> = Vec::new();
    for c in outlines.iter().filter(|c| c.closed && c.vertices.len() >= 2) {
        let Some(mut merged) = offset(&c.oriented(true).to_pline(), -JOIN) else { continue };
        let mut i = 0;
        while i < acc.len() {
            let r = acc[i].boolean(&merged, BooleanOp::Or);
            if r.pos_plines.len() == 1 && !matches!(r.result_info, BooleanResultInfo::Disjoint) {
                merged = r.pos_plines.into_iter().next().map_or(merged, |p| p.pline);
                gaps.extend(r.neg_plines.into_iter().map(|p| p.pline));
                acc.swap_remove(i);
                i = 0;
                continue;
            }
            i += 1;
        }
        acc.push(merged);
    }
    // Back by the hair, to the left: inward for an outline, and a clockwise gap opened out again
    // (corners a gap closed round keep a hair's round).
    let back = |p: &Polyline<f64>, d: f64| offset(p, d).map(|q| Contour::from_pline(&q.remove_redundant(POS_EPS).unwrap_or(q)));
    let outers: Vec<Contour> = acc.iter().filter_map(|p| back(p, JOIN)).map(|o| o.oriented(true)).collect();
    // A gap one of the outlines lies in is no gap.
    let gaps = gaps
        .iter()
        .map(|g| Contour::from_pline(g).oriented(false).to_pline())
        .filter_map(|g| back(&g, JOIN))
        .filter(|g| g.inner_point().is_some_and(|p| !outlines.iter().any(|o| o.contains(p))))
        .map(|g| g.oriented(false));
    outers.into_iter().chain(gaps).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_outlines_join_and_a_closed_round_gap_stays_a_hole() {
        // Two squares side by side join into one 20 x 10 outline.
        let joined = union(&[Contour::rectangle([0.0, 0.0], [10.0, 10.0]), Contour::rectangle([10.0, 0.0], [20.0, 10.0])]);
        assert_eq!(joined.len(), 1);
        assert!((joined[0].area() - 200.0).abs() < 1e-6);
        // A ring of four bars round a 10 x 10 gap: one outline and the gap as a hole.
        let bars = [
            Contour::rectangle([0.0, 0.0], [30.0, 10.0]),
            Contour::rectangle([0.0, 20.0], [30.0, 30.0]),
            Contour::rectangle([0.0, 10.0], [10.0, 20.0]),
            Contour::rectangle([20.0, 10.0], [30.0, 20.0]),
        ];
        let ring = union(&bars);
        assert_eq!(ring.iter().filter(|c| c.is_ccw()).count(), 1);
        let holes: Vec<_> = ring.iter().filter(|c| !c.is_ccw()).collect();
        assert_eq!(holes.len(), 1);
        assert!((holes[0].area().abs() - 100.0).abs() < 1e-6);
        // With the gap filled there is no hole.
        let mut filled = bars.to_vec();
        filled.push(Contour::rectangle([10.0, 10.0], [20.0, 20.0]));
        assert!(union(&filled).iter().all(Contour::is_ccw));
    }

    #[test]
    fn an_open_outline_moves_to_its_left_and_carries_on_past_its_ends() {
        let line = Contour::open(vec![Vertex::line(0.0, 0.0), Vertex::line(10.0, 0.0)]);
        let left = line.offset_open(3.0).unwrap_or_else(|| line.clone());
        assert!(left.vertices.iter().all(|v| (v.y - 3.0).abs() < 1e-9));
        let right = line.offset_open(-3.0).unwrap_or_else(|| line.clone());
        assert!(right.vertices.iter().all(|v| (v.y + 3.0).abs() < 1e-9));
        let (s, e) = line.end_directions().unwrap_or(([0.0; 2], [0.0; 2]));
        assert_eq!((s, e), ([-1.0, 0.0], [1.0, 0.0]));
        let long = line.extended((2.0, s), (5.0, e));
        assert_eq!(long.vertices.first().map(Vertex::pos), Some([-2.0, 0.0]));
        assert_eq!(long.vertices.last().map(Vertex::pos), Some([15.0, 0.0]));
    }

    #[test]
    fn a_point_just_inside_lies_inside() {
        let square = Contour::rectangle([0.0, 0.0], [10.0, 10.0]);
        for c in [square.clone(), square.reversed(), Contour::circle([5.0, 5.0], 4.0)] {
            assert!(c.inner_point().is_some_and(|p| c.contains(p)));
        }
    }

    #[test]
    fn rectangle_is_counter_clockwise_with_its_area() {
        let r = Contour::rectangle([0.0, 0.0], [20.0, 10.0]);
        assert!(r.is_ccw());
        assert!((r.area() - 200.0).abs() < 1e-9);
        assert!((r.reversed().area() + 200.0).abs() < 1e-9);
        assert!(!r.reversed().is_ccw());
    }

    #[test]
    fn circle_has_two_counter_clockwise_half_arcs() {
        let c = Contour::circle([5.0, 5.0], 2.0);
        let segs = c.segments();
        assert_eq!(segs.len(), 2);
        for s in &segs {
            let (center, ccw) = s.arc.expect("an arc");
            assert!(ccw);
            assert!((center[0] - 5.0).abs() < 1e-9 && (center[1] - 5.0).abs() < 1e-9);
        }
        assert!((c.area() - std::f64::consts::PI * 4.0).abs() < 1e-9);
    }

    #[test]
    fn started_near_rotates_to_the_closest_point() {
        let r = Contour::rectangle([0.0, 0.0], [10.0, 10.0]);
        let s = r.started_near([12.0, 5.0]);
        assert_eq!(s.vertices[0].pos(), [10.0, 5.0]);
        assert_eq!(s.vertices.len(), 5);
        assert!((s.area() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn validation_says_what_is_wrong() {
        assert!(Contour::polygon(&[[0.0, 0.0]]).validate().is_err());
        assert!(Contour::polygon(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).validate().is_err());
        let big_arc = Contour::closed(vec![Vertex::new(0.0, 0.0, 2.0), Vertex::new(1.0, 0.0, 0.0)]);
        assert!(big_arc.validate().unwrap_err().contains("half a circle"));
        assert!(Contour::circle([0.0, 0.0], 1.0).validate().is_ok());
        let region = Region::new(Contour::rectangle([0.0, 0.0], [1.0, 1.0]), vec![Contour::open(vec![])]);
        assert!(region.validate().is_err());
    }

    #[test]
    fn contains_uses_the_winding_number() {
        let r = Contour::rectangle([0.0, 0.0], [10.0, 10.0]);
        assert!(r.contains([5.0, 5.0]));
        assert!(r.reversed().contains([5.0, 5.0]));
        assert!(!r.contains([15.0, 5.0]));
    }
}
