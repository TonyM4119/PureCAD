// SPDX-License-Identifier: MIT
//! The tilted work frame: its checks, its transforms, its Euler angles and toolpaths taken back
//! into the setup's work coordinates. Every expected value is worked out by hand in the comments.

use super::*;
use crate::toolpath::{CycleKind, DrillCycle, Dwell, Move, Toolpath};

fn near(a: P3, b: P3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

/// The front face's frame: the tool comes from -Y (its axis, tip to spindle, along -Y), work X
/// stays X, so Y = Z × X = (0, -1, 0) × (1, 0, 0) = (0, 0, 1): up. Its origin at (0, -20, -10).
fn front() -> Frame3 {
    Frame3::new([0.0, -20.0, -10.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]).unwrap()
}

#[test]
fn a_frame_makes_x_square_to_z_and_y_from_both() {
    // X given leaning into Z: (1, 0, 1) less its part along Z (0, 0, 1) is (1, 0, 0).
    let f = Frame3::new([0.0; 3], [0.0, 0.0, 2.0], [1.0, 0.0, 1.0]).unwrap();
    assert_eq!(f.axes, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    assert!(f.is_identity());
    assert!(WorkFrame::SETUP.checked().unwrap().is_identity());
    assert_eq!(front().axes, [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
    assert!(!front().is_upright());
}

#[test]
fn a_frame_refuses_what_is_not_one() {
    let x = [1.0, 0.0, 0.0];
    assert!(Frame3::new([0.0; 3], [0.0; 3], x).unwrap_err().message.contains("no direction"));
    assert!(Frame3::new([0.0; 3], [2.0, 0.0, 0.0], x).unwrap_err().message.contains("runs along its Z"));
    assert!(Frame3::new([0.0; 3], [f64::NAN, 0.0, 1.0], x).unwrap_err().message.contains("numbers"));
    assert!(Frame3::new([0.0; 3], [0.0, 0.0, f64::INFINITY], x).is_err());
    assert!(Frame3::new([1e6, 0.0, 0.0], [0.0, 0.0, 1.0], x).unwrap_err().message.contains("100 m"));
    assert!(Frame3::new([0.0; 3], [0.0, 0.0, 1e-300], x).is_err());
}

#[test]
fn points_go_out_to_the_setup_and_back() {
    let f = front();
    // (2, 3, 4) in the frame: origin + 2 X + 3 Y + 4 Z = (0, -20, -10) + (2, 0, 0) + (0, 0, 3)
    // + (0, -4, 0) = (2, -24, -7).
    assert!(near(f.to_parent([2.0, 3.0, 4.0]), [2.0, -24.0, -7.0]));
    assert!(near(f.to_local([2.0, -24.0, -7.0]), [2.0, 3.0, 4.0]));
    assert!(near(f.dir_to_parent([0.0, 0.0, 1.0]), [0.0, -1.0, 0.0]));
    assert!(near(f.dir_to_local([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]));
    // The box 0..10 x -20..0 x -10..0 in the frame: X 0..10; Y is setup Z less -10: 0..10; Z is
    // -(setup Y less -20): -20..0.
    let (lo, hi) = f.box_to_local([0.0, -20.0, -10.0], [10.0, 0.0, 0.0]);
    assert!(near(lo, [0.0, 0.0, -20.0]) && near(hi, [10.0, 10.0, 0.0]), "{lo:?} {hi:?}");
}

#[test]
fn a_frame_is_placed_in_the_model_through_the_setup() {
    // The setup's work X is model Y, Y is model -X, Z model Z, its origin at model (100, 0, 0).
    let setup_axes = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let (axes, origin) = front().placed_in(setup_axes, [100.0, 0.0, 0.0]);
    // The frame's X (work X) is model Y; its Y (work Z) model Z; its Z (work -Y) model +X.
    assert!(near(axes[0], [0.0, 1.0, 0.0]) && near(axes[1], [0.0, 0.0, 1.0]) && near(axes[2], [1.0, 0.0, 0.0]));
    // Its origin, work (0, -20, -10): model (100, 0, 0) - 20 (-1, 0, 0) - 10 (0, 0, 1).
    assert!(near(origin, [120.0, 0.0, -10.0]));
    assert!(near(Frame3::along(axes, origin), [0.0, -10.0, 120.0]));
}

/// The ZXZ angles put together again: Rz(a) Rx(b) Rz(c), whose columns are the frame's axes.
fn from_euler(e: [f64; 3]) -> [P3; 3] {
    let r = |k: usize, d: f64| crate::kinematics::rotation(k, d);
    let m = crate::kinematics::mat_mul(&crate::kinematics::mat_mul(&r(2, e[0]), &r(0, e[1])), &r(2, e[2]));
    [[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]]
}

#[test]
fn euler_angles_name_the_frame() {
    // Rx(90) turns Y to Z and Z to -Y: the front frame.
    assert_eq!(front().euler_zxz(), [0.0, 90.0, 0.0]);
    // The tool from +X, work X along Y: Rz(90) Rx(90) turns Z to Rz(90) (0, -1, 0) = (1, 0, 0)
    // and X to (0, 1, 0).
    let side = Frame3::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    assert_eq!(side.euler_zxz(), [90.0, 90.0, 0.0]);
    // Upright, turned 30 degrees about Z: all in the first angle.
    let (s, c) = 30f64.to_radians().sin_cos();
    let turned = Frame3::new([0.0; 3], [0.0, 0.0, 1.0], [c, s, 0.0]).unwrap();
    assert_eq!(turned.euler_zxz(), [30.0, 0.0, 0.0]);
    // Upside down about X: b = 180, X stays X so a = 0.
    let over = Frame3::new([0.0; 3], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]).unwrap();
    assert_eq!(over.euler_zxz(), [0.0, 180.0, 0.0]);
    // Any frame comes back from its angles.
    for (z, x) in [([1.0, 2.0, 3.0], [0.0, 1.0, 0.0]), ([-1.0, 0.5, -0.2], [0.3, 0.0, 1.0]), ([0.0, -1.0, 1.0], [-1.0, 0.0, 0.0])] {
        let f = Frame3::new([0.0; 3], z, x).unwrap();
        let back = from_euler(f.euler_zxz());
        for k in 0..3 {
            assert!((0..3).all(|i| (back[k][i] - f.axes[k][i]).abs() < 1e-9), "{z:?} {x:?}: {back:?} vs {:?}", f.axes);
        }
    }
}

#[test]
fn a_tilted_toolpath_comes_back_as_lines_on_the_arc() {
    let f = front();
    let path = Toolpath {
        moves: vec![
            Move::Rapid { to: [5.0, 0.0, 5.0] },
            Move::Line { to: [5.0, 0.0, -1.0], feed: 200.0 },
            // Half a turn about (0, 0) in the frame's XY at Z -1, radius 5.
            Move::Arc { to: [-5.0, 0.0, -1.0], center: [0.0, 0.0], ccw: true, feed: 600.0 },
            Move::Rapid { to: [-5.0, 0.0, 5.0] },
        ],
        dwells: vec![Dwell { after: 3, seconds: 1.0 }],
        links: vec![2],
        ..Toolpath::default()
    };
    let out = f.toolpath_to_parent(&path, 0.01);
    // Every move ends where the frame puts it; the arc is lines, its end the arc's end.
    assert_eq!(out.moves[0], Move::Rapid { to: f.to_parent([5.0, 0.0, 5.0]) });
    let last = out.moves.len() - 1;
    assert_eq!(out.moves[last], Move::Rapid { to: f.to_parent([-5.0, 0.0, 5.0]) });
    assert!(near(out.moves[last - 1].to(), f.to_parent([-5.0, 0.0, -1.0])));
    // The centre (0, 0, -1) of the frame is setup (0, -19, -10); the arc in the frame's XY is in
    // the setup's XZ plane at Y -19, 5 from the centre.
    let centre = f.to_parent([0.0, 0.0, -1.0]);
    assert!(near(centre, [0.0, -19.0, -10.0]));
    let arc = &out.moves[2..last];
    // A half turn of radius 5 within 0.01: steps of 2 acos(1 - 0.01 / 5) = 0.1265 rad, 25 of them.
    assert_eq!(arc.len(), 25);
    for m in arc {
        let Move::Line { to, feed } = *m else { panic!("{m:?}") };
        assert_eq!(feed, 600.0);
        assert!((to[1] + 19.0).abs() < 1e-9);
        assert!(((to[0] - centre[0]).hypot(to[2] - centre[2]) - 5.0).abs() < 1e-9);
    }
    // The arc's lines are its link; the dwell follows the last move.
    assert_eq!(out.links, (2..last).collect::<Vec<_>>());
    assert_eq!(out.dwells, vec![Dwell { after: last, seconds: 1.0 }]);
    assert!(out.cycles.is_empty());
}

#[test]
fn an_upright_frame_keeps_arcs_and_cycles() {
    // Turned 90 degrees about Z (X along setup Y), moved to (10, 20, 3).
    let f = Frame3::new([10.0, 20.0, 3.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]).unwrap();
    assert!(f.is_upright());
    let path = Toolpath {
        moves: vec![
            Move::Rapid { to: [4.0, 0.0, 5.0] },
            Move::Arc { to: [0.0, 4.0, 5.0], center: [0.0, 0.0], ccw: true, feed: 500.0 },
            Move::Rapid { to: [0.0, 4.0, 2.0] },
            Move::Line { to: [0.0, 4.0, -3.0], feed: 100.0 },
            Move::Rapid { to: [0.0, 4.0, 5.0] },
        ],
        cycles: vec![DrillCycle {
            first: 2,
            count: 3,
            kind: CycleKind::Drill,
            holes: vec![[0.0, 4.0]],
            clearance: 5.0,
            retract: 2.0,
            bottom: -3.0,
            peck: 0.0,
            feed: 100.0,
            dwell: 0.0,
        }],
        ..Toolpath::default()
    };
    let out = f.toolpath_to_parent(&path, 0.01);
    // The frame's (x, y) is setup (10 - y, 20 + x): (4, 0) -> (10, 24), (0, 4) -> (6, 20), the
    // centre (0, 0) -> (10, 20); Z rises by 3. A quarter turn counter-clockwise stays one.
    assert_eq!(out.moves[0], Move::Rapid { to: [10.0, 24.0, 8.0] });
    assert_eq!(out.moves[1], Move::Arc { to: [6.0, 20.0, 8.0], center: [10.0, 20.0], ccw: true, feed: 500.0 });
    assert_eq!(out.moves.len(), 5);
    let c = &out.cycles[0];
    assert_eq!((c.first, c.count), (2, 3));
    assert_eq!(c.holes, vec![[6.0, 20.0]]);
    assert_eq!((c.clearance, c.retract, c.bottom), (8.0, 5.0, 0.0));
}

#[test]
fn the_default_x_is_across_the_tool() {
    assert_eq!(default_x([0.0, -1.0, 0.0]), [1.0, 0.0, 0.0]);
    assert_eq!(default_x([-3.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    assert_eq!(default_x([f64::NAN, 0.0, 0.0]), [1.0, 0.0, 0.0]);
}
