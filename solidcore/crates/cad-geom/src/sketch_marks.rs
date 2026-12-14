//! The maths of marks a sketch view draws beside its curves: where a mark goes and which way it
//! points. Plain values in, plain values out; the view chooses what to draw.

use cad_values::Vec2;

use crate::vec_geom::Vec2Geom;

/// A distance drawn as one leader from one line to the other: the arrow's tip, the end it starts
/// from and the unit direction it points in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leader {
    /// The end the leader starts from.
    pub tail: Vec2,
    /// The arrow's tip.
    pub tip: Vec2,
    /// The unit direction from `tail` to `tip`.
    pub toward: Vec2,
}

/// An offset distance's two arrow tips `a` and `b`, on a linear dimension whose foot is `p0` and
/// whose direction is `dir`, as one leader. The tip nearer the foot along `dir` is on the measured
/// line; the leader points at it when `to_measured_line`, else away from it. `None` where the tips
/// coincide.
pub fn offset_leader(
    a: Vec2,
    b: Vec2,
    p0: Vec2,
    dir: Vec2,
    to_measured_line: bool,
) -> Option<Leader> {
    let (on_line, off_line) = if (a - p0).dot(dir) <= (b - p0).dot(dir) {
        (a, b)
    } else {
        (b, a)
    };
    let (tip, tail) = if to_measured_line {
        (on_line, off_line)
    } else {
        (off_line, on_line)
    };
    let toward = (tip - tail).normalized()?;
    Some(Leader { tail, tip, toward })
}

/// Where a square mark of side `size` goes beside the segment from `a` to `b`: off its middle, a
/// little to its left and along it, then slid further along it, a mark's width a step, up to eight
/// times, while it would overlap a mark already at one of `taken`. A segment of no length keeps
/// the mark at its middle.
pub fn mark_beside_segment(a: Vec2, b: Vec2, size: f64, taken: &[Vec2]) -> Vec2 {
    let t = (b - a).normalized().unwrap_or(Vec2::ZERO);
    let side = t.perp();
    let mid = a + (b - a) * 0.5;
    let mut at = mid + side * (size * 0.9) + t * (size * 1.2);
    for _ in 0..8 {
        if !taken.iter().any(|q| q.dist(at) < size + 1.0) {
            break;
        }
        at = at + t * (size + 2.0);
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leader_points_at_the_measured_line_or_away() {
        let (p0, dir) = (Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0));
        let (a, b) = (Vec2::new(5.0, 2.0), Vec2::new(1.0, 2.0));
        let to = offset_leader(a, b, p0, dir, true).expect("a leader");
        assert_eq!((to.tip, to.tail), (b, a));
        assert_eq!(to.toward, Vec2::new(-1.0, 0.0));
        let away = offset_leader(a, b, p0, dir, false).expect("a leader");
        assert_eq!((away.tip, away.tail), (a, b));
        assert_eq!(away.toward, Vec2::new(1.0, 0.0));
        assert!(offset_leader(a, a, p0, dir, true).is_none());
    }

    #[test]
    fn a_mark_sits_beside_the_middle_and_slides_past_marks_there() {
        let (a, b) = (Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0));
        let first = mark_beside_segment(a, b, 10.0, &[]);
        assert_eq!(first, Vec2::new(62.0, 9.0));
        let slid = mark_beside_segment(a, b, 10.0, &[first]);
        assert_eq!(slid, Vec2::new(74.0, 9.0));
        assert_eq!(mark_beside_segment(a, a, 10.0, &[a]), a);
    }
}
