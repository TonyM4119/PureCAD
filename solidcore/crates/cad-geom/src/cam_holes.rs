// SPDX-License-Identifier: MIT
//! Holes for CAM hole selection, from the cylindrical faces of a part.
//!
//! Adapted from `MitCad` 0.88.0's hole selection (H1a, `core/model/src/document/cam/holes.rs`,
//! MIT; <https://github.com/mitcad/Mitcad>): every cylindrical face whose axis lies along the
//! setup's Z is a wall; a wall whose material lies outside it (its normal pointing at the axis)
//! is a hole's, else a boss's. Coaxial walls meeting end to end (a counterbore over its hole) are
//! one hole with steps, its diameter the smallest. The caller asks the kernel for the faces, their
//! boxes and a normal; the maths is here.

use cad_values::Vec3;

use crate::{Aabb3, UnitVec3};

/// Lengths within this (mm) are the same: the axes of one hole, ends that meet, diameters.
pub const SAME: f64 = 1e-3;
/// An axis this close to the work Z (the cosine of 0.1 degree) is along it.
pub const ALONG_Z: f64 = 0.999_998_5;

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A setup's work frame: its origin and its X, Y and Z axes, in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkFrame {
    /// The work origin (model mm).
    pub origin: [f64; 3],
    /// The work X, Y and Z axes as model directions.
    pub axes: [[f64; 3]; 3],
}

impl WorkFrame {
    /// A model point in work coordinates.
    pub fn to_work(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [
            p[0] - self.origin[0],
            p[1] - self.origin[1],
            p[2] - self.origin[2],
        ];
        [
            dot(d, self.axes[0]),
            dot(d, self.axes[1]),
            dot(d, self.axes[2]),
        ]
    }
}

/// A cylindrical face as the kernel gives it: its axis and radius, and its box.
#[derive(Clone, Copy, Debug)]
pub struct CylinderFace {
    /// A point on its axis.
    pub origin: Vec3,
    /// Its axis.
    pub axis: UnitVec3,
    /// Its radius (mm).
    pub radius: f64,
    /// The face's box (model mm).
    pub bounds: Aabb3,
}

/// A point on the face to ask the kernel's normal at (the wall at the middle of the face's box,
/// out from the axis toward the box's middle, or along any direction square to the axis when the
/// box is centred on it), and the way out from the axis there.
pub fn probe(face: &CylinderFace) -> Option<(Vec3, Vec3)> {
    let o = arr(face.origin);
    let a = arr(face.axis.vec());
    let (lo, hi) = (arr(face.bounds.min), arr(face.bounds.max));
    let mid = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let d = [mid[0] - o[0], mid[1] - o[1], mid[2] - o[2]];
    let along = dot(d, a);
    let foot = [
        o[0] + a[0] * along,
        o[1] + a[1] * along,
        o[2] + a[2] * along,
    ];
    let mut out = [mid[0] - foot[0], mid[1] - foot[1], mid[2] - foot[2]];
    let mut len = dot(out, out).sqrt();
    if len < face.radius * 1e-3 {
        // Any direction square to the axis.
        let seed = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        out = [
            a[1] * seed[2] - a[2] * seed[1],
            a[2] * seed[0] - a[0] * seed[2],
            a[0] * seed[1] - a[1] * seed[0],
        ];
        len = dot(out, out).sqrt();
    }
    if !(len.is_finite() && len > 0.0 && face.radius.is_finite() && face.radius > 0.0) {
        return None;
    }
    let u = [out[0] / len, out[1] / len, out[2] / len];
    let at = [
        foot[0] + u[0] * face.radius,
        foot[1] + u[1] * face.radius,
        foot[2] + u[2] * face.radius,
    ];
    Some((Vec3::from(at), Vec3::from(u)))
}

/// Whether a wall is a hole's: its normal (out of the material) points back at the axis.
pub fn is_hole(out_from_axis: Vec3, normal: Vec3) -> bool {
    dot(arr(out_from_axis), arr(normal)) < 0.0
}

/// One wall in work coordinates: its axis's X and Y, its radius and its Z range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    /// Its axis's work X and Y.
    pub center: [f64; 2],
    /// Its radius (mm).
    pub radius: f64,
    /// Its lowest and highest work Z.
    pub z: [f64; 2],
}

/// The wall of `face` in the work frame; none when its axis does not lie along the work Z.
pub fn wall(frame: &WorkFrame, face: &CylinderFace) -> Option<Wall> {
    let a = arr(face.axis.vec());
    if dot(a, frame.axes[2]).abs() < ALONG_Z {
        return None;
    }
    let c = frame.to_work(arr(face.origin));
    let (lo, hi) = (arr(face.bounds.min), arr(face.bounds.max));
    let mut z = [f64::INFINITY, f64::NEG_INFINITY];
    for i in 0..8 {
        let p = [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ];
        let w = frame.to_work(p);
        z = [z[0].min(w[2]), z[1].max(w[2])];
    }
    // A box is a little loose round a tilted face; along Z it is the face's span.
    (z[0].is_finite() && z[1] > z[0]).then_some(Wall {
        center: [c[0], c[1]],
        radius: face.radius,
        z,
    })
}

/// A hole: its axis's work X and Y, its smallest diameter, its top and bottom, and how many walls
/// (steps) it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// Its axis's work X and Y.
    pub center: [f64; 2],
    /// Its smallest diameter (mm).
    pub diameter: f64,
    /// Its top's work Z.
    pub top: f64,
    /// Its bottom's work Z.
    pub bottom: f64,
    /// How many walls it has (2 for a counterbored hole).
    pub steps: usize,
}

/// The holes the walls make: coaxial walls that meet end to end are one hole. In the order of
/// their first wall.
pub fn holes(walls: &[Wall]) -> Vec<Hole> {
    let mut left: Vec<Wall> = walls.to_vec();
    let mut out = Vec::new();
    while let Some(first) = left.first().copied() {
        left.remove(0);
        let mut h = Hole {
            center: first.center,
            diameter: 2.0 * first.radius,
            top: first.z[1],
            bottom: first.z[0],
            steps: 1,
        };
        // Grow it by every coaxial wall that touches what it has so far.
        loop {
            let near = |w: &Wall| {
                let dx = w.center[0] - h.center[0];
                let dy = w.center[1] - h.center[1];
                (dx * dx + dy * dy).sqrt() < SAME
                    && w.z[0] <= h.top + SAME
                    && w.z[1] >= h.bottom - SAME
            };
            let Some(i) = left.iter().position(near) else {
                break;
            };
            let w = left.remove(i);
            h.diameter = h.diameter.min(2.0 * w.radius);
            h.top = h.top.max(w.z[1]);
            h.bottom = h.bottom.min(w.z[0]);
            h.steps += 1;
        }
        out.push(h);
    }
    out
}

/// A body's mesh in work coordinates, for CAM's 3D toolpaths and stock comparison (`PureCAD`'s
/// one mesh exception for model decisions): each position put in the work frame.
pub fn work_points(frame: &WorkFrame, positions: &[Vec3]) -> Vec<[f64; 3]> {
    positions
        .iter()
        .map(|p| frame.to_work([p.x, p.y, p.z]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> WorkFrame {
        WorkFrame {
            origin: [0.0; 3],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    fn face(c: [f64; 2], r: f64, z: [f64; 2]) -> CylinderFace {
        CylinderFace {
            origin: Vec3::from([c[0], c[1], 0.0]),
            axis: UnitVec3::new(Vec3::from([0.0, 0.0, 1.0])).unwrap(),
            radius: r,
            bounds: Aabb3 {
                min: Vec3::from([c[0] - r, c[1] - r, z[0]]),
                max: Vec3::from([c[0] + r, c[1] + r, z[1]]),
            },
        }
    }

    #[test]
    fn a_counterbore_over_its_hole_is_one_hole_of_the_smaller_diameter() {
        let f = frame();
        // A 6 mm hole from -10 to -4 under an 11 mm counterbore from -4 to 0, and a 5 mm hole.
        let walls: Vec<Wall> = [
            face([10.0, 10.0], 3.0, [-10.0, -4.0]),
            face([30.0, 10.0], 2.5, [-10.0, 0.0]),
            face([10.0, 10.0], 5.5, [-4.0, 0.0]),
        ]
        .iter()
        .filter_map(|x| wall(&f, x))
        .collect();
        let hs = holes(&walls);
        assert_eq!(hs.len(), 2);
        assert_eq!(
            hs[0],
            Hole {
                center: [10.0, 10.0],
                diameter: 6.0,
                top: 0.0,
                bottom: -10.0,
                steps: 2
            }
        );
        assert_eq!(hs[1].diameter, 5.0);
    }

    #[test]
    fn a_tilted_axis_is_no_wall_and_the_probe_sits_on_the_wall() {
        let mut tilted = face([0.0, 0.0], 3.0, [-5.0, 0.0]);
        tilted.axis = UnitVec3::new(Vec3::from([1.0, 0.0, 0.0])).unwrap();
        assert!(wall(&frame(), &tilted).is_none());
        let (p, out) = probe(&face([0.0, 0.0], 3.0, [-5.0, 0.0])).unwrap();
        let (p, out) = (arr(p), arr(out));
        assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 3.0).abs() < 1e-12);
        assert!((p[2] + 2.5).abs() < 1e-12);
        // A normal pointing back at the axis: a hole; away: a boss.
        assert!(is_hole(
            Vec3::from(out),
            Vec3::from([-out[0], -out[1], 0.0])
        ));
        assert!(!is_hole(Vec3::from(out), Vec3::from(out)));
    }
}
