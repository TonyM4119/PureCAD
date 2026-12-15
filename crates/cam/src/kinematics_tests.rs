// SPDX-License-Identifier: MIT
//! Rotary angles for a tool direction: reachable, unreachable, within and beyond the limits.
//! Every expected angle is worked out by hand in the comments.

use super::*;

fn axis(name: RotaryName, on: Carrier, min: f64, max: f64) -> RotaryAxis {
    RotaryAxis { name, on, min, max, reversed: false }
}

/// A trunnion: A tilts the table about X, carrying C, which turns it about Z.
fn trunnion(a: (f64, f64), c: (f64, f64)) -> Kinematics {
    Kinematics { axes: vec![axis(RotaryName::A, Carrier::Table, a.0, a.1), axis(RotaryName::C, Carrier::Table, c.0, c.1)] }
}

fn near(a: P3, b: P3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

/// Every solution points the tool where it was asked.
fn all_point(kin: &Kinematics, tool: P3) -> Vec<Vec<f64>> {
    let found = kin.solve(tool).unwrap();
    for s in &found {
        assert!(near(kin.tool_direction(&s.angles), tool), "{:?} points {:?}, not {tool:?}", s.angles, kin.tool_direction(&s.angles));
    }
    found.into_iter().map(|s| s.angles).collect()
}

#[test]
fn an_upright_tool_needs_no_turn() {
    // Z is Z with A at 0; C then turns nothing (any C does: 0, and 360 and -360 within limits).
    let kin = trunnion((-120.0, 120.0), (-360.0, 360.0));
    let found = all_point(&kin, [0.0, 0.0, 1.0]);
    assert_eq!(found[0], vec![0.0, 0.0]);
    assert_eq!(found.len(), 3);
}

#[test]
fn a_trunnion_turns_the_front_face_up_with_the_least_tilt() {
    // The tool along -Y (the front face). A at -90 alone: Rx(-90) (0, -1, 0) = (0, -cos(-90),
    // -sin(-90)) = (0, 0, 1). Or C at 180 first, (0, 1, 0), then A at +90: (0, cos 90, sin 90).
    // Both tilt 90; the first turns C less.
    let kin = trunnion((-120.0, 120.0), (-360.0, 360.0));
    let found = all_point(&kin, [0.0, -1.0, 0.0]);
    assert_eq!(found[0], vec![-90.0, 0.0]);
    assert!(found.contains(&vec![90.0, 180.0]) && found.contains(&vec![90.0, -180.0]));
    // A that only tilts one way (-30 to 120): the second, C at -180 before 180 (equal turns,
    // the lower angle first).
    let one_way = trunnion((-30.0, 120.0), (-360.0, 360.0));
    assert_eq!(one_way.best([0.0, -1.0, 0.0]).unwrap().angles, vec![90.0, -180.0]);
}

#[test]
fn a_compound_angle_on_a_trunnion() {
    // The tool tilted 30 degrees from Z toward +X: t = (sin 30, 0, cos 30) = (0.5, 0, 0.866).
    // A leaves X as it is, so C must take t's X to 0: Rz(c) t = (0.5 cos c, 0.5 sin c, 0.866),
    // c = 90 or -90. With c = 90, (0, 0.5, 0.866); Rx(a) (0, y, z) = (0, y cos a - z sin a,
    // y sin a + z cos a) has Y 0 when tan a = 0.5 / 0.866: a = 30, and Z = 0.25 + 0.75 = 1. With
    // c = -90, a = -30. Both tilt 30 and turn 90: the lower angles first.
    let kin = trunnion((-120.0, 120.0), (-360.0, 360.0));
    let (s, c) = 30f64.to_radians().sin_cos();
    let found = all_point(&kin, [s, 0.0, c]);
    assert_eq!(found[0], vec![-30.0, -90.0]);
    assert!(found.contains(&vec![30.0, 90.0]));
}

#[test]
fn a_head_table_machine_tilts_the_head_first() {
    // B tilts the head about Y, C turns the table. The tool along (sin 45, 0, cos 45): Ry(45) Z =
    // (sin 45, 0, cos 45), so B 45 with C 0; or B -45 with C 180 (the part turned half round).
    let kin = Kinematics { axes: vec![axis(RotaryName::B, Carrier::Head, -110.0, 110.0), axis(RotaryName::C, Carrier::Table, -360.0, 360.0)] };
    assert_eq!(kin.validate().unwrap(), Layout::HeadTable);
    let (s, c) = 45f64.to_radians().sin_cos();
    let found = all_point(&kin, [s, 0.0, c]);
    assert_eq!(found[0], vec![45.0, 0.0]);
    assert!(found.contains(&vec![-45.0, 180.0]));
}

#[test]
fn a_head_head_machine() {
    // C over B, both in the head: the tool along -X. Ry(-90) Z = (-1, 0, 0): B -90, C 0; or C
    // 180 turning Ry(90) Z = (1, 0, 0) to (-1, 0, 0).
    let kin = Kinematics { axes: vec![axis(RotaryName::C, Carrier::Head, -360.0, 360.0), axis(RotaryName::B, Carrier::Head, -100.0, 100.0)] };
    assert_eq!(kin.validate().unwrap(), Layout::HeadHead);
    let found = all_point(&kin, [-1.0, 0.0, 0.0]);
    assert_eq!(found[0], vec![0.0, -90.0]);
    assert!(found.contains(&vec![180.0, 90.0]));
}

#[test]
fn a_fourth_axis_reaches_only_its_own_plane() {
    // A on the table: the front face as on the trunnion, A -90.
    let kin = Kinematics { axes: vec![axis(RotaryName::A, Carrier::Table, -180.0, 180.0)] };
    assert_eq!(kin.validate().unwrap(), Layout::FourthAxis);
    assert_eq!(all_point(&kin, [0.0, -1.0, 0.0])[0], vec![-90.0]);
    // From +X: about X nothing turns X toward Z.
    let e = kin.solve([1.0, 0.0, 0.0]).unwrap_err();
    assert_eq!(e.message, "The machine's A cannot point the tool along (1, 0, 0): pick an orientation its rotary axes reach.");
}

#[test]
fn an_orientation_beyond_the_limits_says_which_axis() {
    // C fixed at 0 and A from -30: the front face needs A -90 with C 0, or C 180 with A 90.
    // A -90 is 60 beyond A's travel, C 180 is 180 beyond C's: the nearer is named.
    let kin = trunnion((-30.0, 120.0), (0.0, 0.0));
    let e = kin.solve([0.0, -1.0, 0.0]).unwrap_err();
    assert_eq!(e.message, "The tool orientation (0, -1, 0) is beyond the machine's rotary limits: it needs A at -90 but A goes from -30 to 120.");
    // Tilted past what A can: the tool pointing down.
    let flat = trunnion((-90.0, 90.0), (-360.0, 360.0));
    assert!(flat.solve([0.0, 0.0, -1.0]).unwrap_err().message.contains("beyond the machine's rotary limits"));
}

#[test]
fn a_reversed_axis_writes_the_other_sign() {
    // As the trunnion, A's positive way reversed: the front face's A -90 is written A 90.
    let mut kin = trunnion((-30.0, 120.0), (-360.0, 360.0));
    kin.axes[0].reversed = true;
    assert_eq!(kin.best([0.0, -1.0, 0.0]).unwrap().angles, vec![90.0, 0.0]);
    assert!(near(kin.tool_direction(&[90.0, 0.0]), [0.0, -1.0, 0.0]));
}

#[test]
fn machines_that_are_not_one_are_refused() {
    let a = axis(RotaryName::A, Carrier::Table, -90.0, 90.0);
    assert!(Kinematics { axes: vec![] }.validate().unwrap_err().message.contains("no rotary axes"));
    assert!(Kinematics { axes: vec![a, a] }.validate().unwrap_err().message.contains("two A axes"));
    assert!(Kinematics { axes: vec![a, a, a] }.validate().is_err());
    let backwards = RotaryAxis { min: 10.0, max: -10.0, ..a };
    assert!(Kinematics { axes: vec![backwards] }.validate().unwrap_err().message.contains("above its highest"));
    let nan = RotaryAxis { min: f64::NAN, ..a };
    assert!(Kinematics { axes: vec![nan] }.validate().is_err());
    let huge = RotaryAxis { max: 1e9, ..a };
    assert!(Kinematics { axes: vec![huge] }.validate().is_err());
    let kin = trunnion((-90.0, 90.0), (-360.0, 360.0));
    assert!(kin.solve([0.0, 0.0, 0.0]).is_err());
    assert!(kin.solve([f64::NAN, 0.0, 1.0]).is_err());
}

#[test]
fn kinematics_read_from_json() {
    let kin: Kinematics = serde_json::from_value(serde_json::json!({ "axes": [
        { "name": "A", "on": "table", "min": -30, "max": 120 },
        { "name": "C", "min": -360, "max": 360, "reversed": true }
    ]}))
    .unwrap();
    assert_eq!(kin.axes[1].on, Carrier::Table);
    assert!(kin.axes[1].reversed && !kin.axes[0].reversed);
}
