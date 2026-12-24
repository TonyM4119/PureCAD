// SPDX-License-Identifier: MIT
//! Tilted work frames for multi-axis milling (PureCAD's CAM roadmap, phase 6, 3+2 indexed
//! machining).
//!
//! An operation may carry its own tool orientation, a [`WorkFrame`]: an origin and the
//! directions of its X and Z axes, given in the setup's work coordinates (the program's). Its
//! toolpath is made in that frame as if the frame were the setup's (the 2D and 3D strategies run
//! unchanged, the tool along the frame's Z), and [`Frame3`] takes the moves back into the
//! setup's work coordinates for the checks, the view and the simulation, or out to a post
//! processor's tilted work plane ([`Frame3::euler_zxz`]).
//!
//! Directions are unit vectors and the frame is right-handed: Y is Z × X. Angles are degrees.

use serde::{Deserialize, Serialize};

use crate::CamError;
use crate::toolpath::{DrillCycle, Dwell, Move, P3, Toolpath, move_points};

/// The largest coordinate a frame's origin may have (mm): 100 m.
const MAX_COORD: f64 = 100_000.0;

/// How far from one a dot product may be for two unit directions to be the same.
const SAME_DIRECTION: f64 = 1e-12;

/// An operation's tool orientation as saved: its origin and its Z (the tool axis, from the tip
/// up the tool) and X directions, in the setup's work coordinates. X need not be square to Z:
/// it is made so ([`Frame3::new`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkFrame {
    #[serde(default)]
    pub origin: P3,
    pub z: P3,
    pub x: P3,
}

impl WorkFrame {
    /// The setup's own frame: no tilt.
    pub const SETUP: WorkFrame = WorkFrame { origin: [0.0; 3], z: [0.0, 0.0, 1.0], x: [1.0, 0.0, 0.0] };

    /// The checked frame, or why it cannot be one.
    pub fn checked(&self) -> Result<Frame3, CamError> {
        Frame3::new(self.origin, self.z, self.x)
    }
}

/// A right-handed frame with unit axes square to each other, placed in its parent (the setup's
/// work coordinates): `axes` are its X, Y and Z as parent directions, `origin` its origin as a
/// parent point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame3 {
    pub origin: P3,
    pub axes: [P3; 3],
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: P3) -> Option<P3> {
    let n = dot(v, v).sqrt();
    (n.is_finite() && n > 1e-9).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

/// `s0 a + s1 b + s2 c`.
fn combine(a: P3, b: P3, c: P3, s: P3) -> P3 {
    std::array::from_fn(|k| s[0] * a[k] + s[1] * b[k] + s[2] * c[k])
}

impl Frame3 {
    /// The setup's own frame.
    pub const IDENTITY: Frame3 = Frame3 { origin: [0.0; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };

    /// The frame at `origin` with its Z along `z` and its X along `x` made square to Z (the part
    /// of `x` along Z taken off). Refused in words when a number is not finite, the origin is
    /// beyond 100 m, a direction has no length or X runs along Z.
    pub fn new(origin: P3, z: P3, x: P3) -> Result<Frame3, CamError> {
        if !origin.iter().chain(&z).chain(&x).all(|v| v.is_finite()) {
            return Err(CamError::new("The tool orientation must be numbers."));
        }
        if origin.iter().any(|v| v.abs() > MAX_COORD) {
            return Err(CamError::new("The tool orientation's origin must be within 100 m of the setup's origin."));
        }
        let z = unit(z).ok_or_else(|| CamError::new("The tool orientation's Z axis has no direction."))?;
        let k = dot(x, z);
        let x = unit([x[0] - k * z[0], x[1] - k * z[1], x[2] - k * z[2]])
            .ok_or_else(|| CamError::new("The tool orientation's X axis runs along its Z axis: give an X axis across the tool."))?;
        // Made square again: the cross of two unit vectors square to each other is a unit vector.
        let y = cross(z, x);
        Ok(Frame3 { origin, axes: [x, y, z] })
    }

    /// Whether the frame is the setup's own (no tilt, no shift), to the last bits.
    pub fn is_identity(&self) -> bool {
        *self == Frame3::IDENTITY
    }

    /// Whether the frame's Z is the parent's +Z: its moves stay in the parent's XY planes and its
    /// arcs stay arcs there.
    pub fn is_upright(&self) -> bool {
        self.axes[2][2] >= 1.0 - SAME_DIRECTION
    }

    /// A frame point in the parent.
    pub fn to_parent(&self, p: P3) -> P3 {
        let [x, y, z] = self.axes;
        let d = combine(x, y, z, p);
        [self.origin[0] + d[0], self.origin[1] + d[1], self.origin[2] + d[2]]
    }

    /// A frame direction in the parent.
    pub fn dir_to_parent(&self, d: P3) -> P3 {
        let [x, y, z] = self.axes;
        combine(x, y, z, d)
    }

    /// A parent point in the frame.
    pub fn to_local(&self, p: P3) -> P3 {
        let d = [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]];
        [dot(d, self.axes[0]), dot(d, self.axes[1]), dot(d, self.axes[2])]
    }

    /// A parent direction in the frame.
    pub fn dir_to_local(&self, d: P3) -> P3 {
        [dot(d, self.axes[0]), dot(d, self.axes[1]), dot(d, self.axes[2])]
    }

    /// The box round a parent box's eight corners, in the frame (a tilted box's enclosing box).
    pub fn box_to_local(&self, lo: P3, hi: P3) -> (P3, P3) {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for i in 0..8 {
            let c = [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
            let l = self.to_local(c);
            for k in 0..3 {
                min[k] = min[k].min(l[k]);
                max[k] = max[k].max(l[k]);
            }
        }
        (min, max)
    }

    /// The frame placed in the parent's own parent: `parent_axes` and `parent_origin` place the
    /// parent there (the setup's work axes and origin in the model). Gives this frame's axes and
    /// origin in that outer space.
    pub fn placed_in(&self, parent_axes: [P3; 3], parent_origin: P3) -> ([P3; 3], P3) {
        let [px, py, pz] = parent_axes;
        let axes = self.axes.map(|a| combine(px, py, pz, a));
        let o = combine(px, py, pz, self.origin);
        (axes, [parent_origin[0] + o[0], parent_origin[1] + o[1], parent_origin[2] + o[2]])
    }

    /// `p`'s coordinates along `axes` measured from the outer space's origin: the offset to take
    /// off a box measured that way to have it from the frame's origin.
    pub fn along(axes: [P3; 3], p: P3) -> P3 {
        [dot(p, axes[0]), dot(p, axes[1]), dot(p, axes[2])]
    }

    /// The frame composed with a rotation `r` of the parent about its origin (a row-major 3 × 3
    /// matrix: a parent point `p` goes to `r p`): this frame as the rotated parent sees it.
    pub fn rotated(&self, r: &[[f64; 3]; 3]) -> Frame3 {
        let apply = |v: P3| -> P3 { std::array::from_fn(|i| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2]) };
        Frame3 { origin: apply(self.origin), axes: self.axes.map(apply) }
    }

    /// The ZXZ Euler angles (degrees) that turn the parent's axes into the frame's: about Z by
    /// the first, then about the turned X by the second, then about the turned Z by the third,
    /// the form of a tilted work plane's I, J and K words (G68.2). The second is from 0 to 180;
    /// when it is 0 or 180 the third is 0 and the first takes the whole turn about Z.
    pub fn euler_zxz(&self) -> [f64; 3] {
        let [x, y, z] = self.axes;
        // z = (sin a sin b, -cos a sin b, cos b); the Z row is (sin b sin c, sin b cos c, cos b).
        let b = z[2].clamp(-1.0, 1.0).acos();
        let sb = (z[0] * z[0] + z[1] * z[1]).sqrt();
        let (a, c) = if sb > 1e-9 {
            (z[0].atan2(-z[1]), x[2].atan2(y[2]))
        } else {
            // About Z only (b = 0), or turned over about X (b = 180): x = (cos a, sin a, 0).
            (x[1].atan2(x[0]), 0.0)
        };
        [clean_degrees(a.to_degrees()), clean_degrees(b.to_degrees()), clean_degrees(c.to_degrees())]
    }

    /// The toolpath's moves in the parent: lines, rapids and arcs moved there. Arcs stay arcs
    /// when the frame is upright ([`Frame3::is_upright`]); otherwise they become lines within
    /// `tolerance` (mm), as do helices. A drilling cycle is kept only when the frame is upright
    /// (its holes are then still on a plane the tool looks down on); its moves are always there.
    /// Dwells and links follow their moves.
    pub fn toolpath_to_parent(&self, path: &Toolpath, tolerance: f64) -> Toolpath {
        let upright = self.is_upright();
        let mut moves = Vec::with_capacity(path.moves.len());
        // The index in `moves` of the last move each of the path's moves became.
        let mut last_of = Vec::with_capacity(path.moves.len());
        let mut first_of = Vec::with_capacity(path.moves.len());
        let mut at: Option<P3> = None;
        for m in &path.moves {
            first_of.push(moves.len());
            match *m {
                Move::Rapid { to } => moves.push(Move::Rapid { to: self.to_parent(to) }),
                Move::Line { to, feed } => moves.push(Move::Line { to: self.to_parent(to), feed }),
                Move::Arc { to, center, ccw, feed } => {
                    if upright {
                        let c = self.to_parent([center[0], center[1], 0.0]);
                        moves.push(Move::Arc { to: self.to_parent(to), center: [c[0], c[1]], ccw, feed });
                    } else {
                        // An arc's start is the move before's end; a first move that is an arc
                        // has none, and stands for its end.
                        let points = match at {
                            Some(from) => move_points(from, m, tolerance),
                            None => vec![to],
                        };
                        for p in points {
                            moves.push(Move::Line { to: self.to_parent(p), feed });
                        }
                    }
                }
            }
            last_of.push(moves.len().saturating_sub(1));
            at = Some(m.to());
        }
        let cycles = if upright {
            path.cycles
                .iter()
                .filter_map(|c| {
                    let first = *first_of.get(c.first)?;
                    let end = *last_of.get((c.first + c.count).checked_sub(1)?)?;
                    let holes = c
                        .holes
                        .iter()
                        .map(|h| {
                            let p = self.to_parent([h[0], h[1], 0.0]);
                            [p[0], p[1]]
                        })
                        .collect();
                    let lift = self.origin[2];
                    Some(DrillCycle {
                        first,
                        count: end + 1 - first,
                        holes,
                        clearance: c.clearance + lift,
                        retract: c.retract + lift,
                        bottom: c.bottom + lift,
                        ..c.clone()
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let dwells = path.dwells.iter().filter_map(|d| last_of.get(d.after).map(|&after| Dwell { after, seconds: d.seconds })).collect();
        let mut links = Vec::new();
        for &l in &path.links {
            if let (Some(&a), Some(&b)) = (first_of.get(l), last_of.get(l)) {
                links.extend(a..=b);
            }
        }
        Toolpath { moves, cycles, dwells, links }
    }
}

/// The X a tool orientation takes when none is given: the setup's X, or its Y when the tool axis
/// `z` runs (nearly) along X.
pub fn default_x(z: P3) -> P3 {
    match unit(z) {
        Some(u) if u[0].abs() > 0.999 => [0.0, 1.0, 0.0],
        _ => [1.0, 0.0, 0.0],
    }
}

/// Degrees with the rounding noise of the trigonometry taken off: within 1e-9 of a whole
/// thousandth it is that thousandth, and never -0.
fn clean_degrees(d: f64) -> f64 {
    let r = (d * 1000.0).round() / 1000.0;
    let v = if (d - r).abs() < 1e-9 { r } else { d };
    if v == 0.0 { 0.0 } else { v }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;
