// SPDX-License-Identifier: MIT
//! 3+2 indexed machining in the posts: the golden G-code below is written by hand, each value
//! derived in the comments from the program and the machine's rotary axes.

use super::*;
use crate::frame::WorkFrame;
use crate::kinematics::{Carrier, Kinematics, RotaryAxis, RotaryName};
use crate::machine::{Bounds, Spindle};
use crate::program::ProgramOp;
use crate::toolpath::Toolpath;

/// The front face of a block: the tool comes from -Y (Z along -Y, X along X, so the frame's Y is
/// setup Z), the frame's origin at setup (0, -20, -10).
const FRONT: WorkFrame = WorkFrame { origin: [0.0, -20.0, -10.0], z: [0.0, -1.0, 0.0], x: [1.0, 0.0, 0.0] };

/// The right face: the tool from +X, X along Y (Y then setup Z), origin at (30, 0, -10).
const RIGHT: WorkFrame = WorkFrame { origin: [30.0, 0.0, -10.0], z: [1.0, 0.0, 0.0], x: [0.0, 1.0, 0.0] };

/// One pass along the frame's X at 1 mm deep: down at the frame's origin, 10 mm along, up.
fn pass() -> Toolpath {
    Toolpath {
        moves: vec![
            Move::Rapid { to: [0.0, 0.0, 5.0] },
            Move::Line { to: [0.0, 0.0, -1.0], feed: 200.0 },
            Move::Line { to: [10.0, 0.0, -1.0], feed: 600.0 },
            Move::Rapid { to: [10.0, 0.0, 5.0] },
        ],
        ..Toolpath::default()
    }
}

fn op(name: &str, orientation: Option<WorkFrame>) -> ProgramOp {
    ProgramOp {
        name: name.into(),
        tool: Tool::flat_end_mill(1, 6.0),
        spindle_rpm: 10000.0,
        spindle: SpindleDirection::Cw,
        coolant: Coolant::Off,
        toolpath: pass(),
        copy: None,
        orientation,
    }
}

fn program(ops: Vec<ProgramOp>) -> Program {
    let mut p = Program::new("Block", 15.0);
    p.operations = ops;
    p
}

fn axis(name: RotaryName, on: Carrier, min: f64, max: f64) -> RotaryAxis {
    RotaryAxis { name, on, min, max, reversed: false }
}

/// A five-axis mill: A tilts the table about X (-120 to 120), carrying C (-360 to 360).
fn trunnion() -> Kinematics {
    Kinematics { axes: vec![axis(RotaryName::A, Carrier::Table, -120.0, 120.0), axis(RotaryName::C, Carrier::Table, -360.0, 360.0)] }
}

/// A machine that adds nothing to the program but its rotary axes: no spin-up wait, no park,
/// the operator changes tools.
fn mill(kinematics: Option<Kinematics>) -> Machine {
    Machine {
        name: "Five-axis".into(),
        controller: "fanuc".into(),
        travel: Bounds { min: [-500.0, -500.0, -500.0], max: [500.0, 500.0, 0.0] },
        spindle: Spindle { min_rpm: 100.0, max_rpm: 20000.0, spin_up_seconds: 0.0, nose_diameter: 50.0, nose_length: 80.0 },
        max_feed: 10000.0,
        rapid_feed: 20000.0,
        zones: vec![],
        tool_changer: ToolChanger::Manual,
        park: None,
        lathe: None,
        kinematics,
    }
}

const NOTICE_PARENS: &str = "\
(WARNING: PureCAD CAM is highly experimental.)
(Treat this machine code with caution. Check every toolpath)
(in a simulator, then run it first without stock, at a low)
(feed, with a hand on the emergency stop, before cutting.)
";

/// Fanuc on its tilted work plane. The trunnion points the tool along -Y with A -90 and C 0
/// (Rx(-90) (0, -1, 0) = (0, 0, 1); the other way, C 180 and A 90, turns C more). The frame's
/// ZXZ angles: Z = (0, -1, 0) is Rx(90)'s Z, X stays X: I0 J90 K0. The moves are the frame's own
/// numbers; after the plane the position is not known, so the first rapid goes down (along the
/// frame's Z) first, then across.
#[test]
fn fanuc_writes_an_indexed_operation_on_the_tilted_work_plane() {
    let g = post(&program(vec![op("Front face", Some(FRONT))]), &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap();
    let expected = format!(
        "%\nO0001\n{NOTICE_PARENS}\
(Block)
(T1 6 mm flat end mill, D6 mm)
G17 G40 G49 G80 G90 G94
G21
G54
G0 Z15.
(Front face)
T1 M6
G43 H1
G0 Z15.
S10000 M3
(Indexed 3+2: A-90. C0., untested on a machine)
G91 G28 Z0
G90
G0 A-90. C0.
G68.2 X0. Y-20. Z-10. I0. J90. K0.
G43 H1
G0 Z5.
G0 X0. Y0.
G1 Z-1. F200.
G1 X10. F600.
G0 Z5.
G91 G28 Z0
G90
G69
G0 A0. C0.
M5
G0 Z15.
G91 G28 Z0
G90
M30
%
"
    );
    assert_eq!(g, expected);
}

/// grbl has no tilted work plane: rotated coordinates. The table's turn Rx(-90) takes a setup
/// point (x, y, z) to (x, z, -y): the frame's origin (0, -20, -10) to (0, -10, 20), its X to X,
/// its Y (setup Z) to Y, its Z (setup -Y) to Z. So a frame point (x, y, z) is written
/// (x, y - 10, z + 20): (0, 0, 5) as (0, -10, 25), (0, 0, -1) as (0, -10, 19), (10, 0, -1) as
/// (10, -10, 19). The retract is Z to machine zero (G53).
#[test]
fn grbl_writes_an_indexed_operation_in_rotated_coordinates() {
    let g = post(&program(vec![op("Front face", Some(FRONT))]), &Grbl, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap();
    let expected = format!(
        "{NOTICE_PARENS}\
(Block)
(T1 6 mm flat end mill, D6 mm)
G90 G94 G17
G21
G54
G0 Z15
(Front face)
(Tool 1: 6 mm flat end mill)
G0 Z15
S10000 M3
(Indexed 3+2: A-90 C0, untested on a machine)
G53 G0 Z0
G0 A-90 C0
G0 Z25
G0 X0 Y-10
G1 Z19 F200
G1 X10 F600
G0 Z25
G53 G0 Z0
G0 A0 C0
M5
G0 Z15
M30
"
    );
    assert_eq!(g, expected);
    // Asked for rotated coordinates, Fanuc writes the same moves, with its own words.
    let rotated = PostSettings { work_plane: WorkPlane::Rotated, ..PostSettings::default() };
    let f = post(&program(vec![op("Front face", Some(FRONT))]), &Fanuc, &rotated, Some(&mill(Some(trunnion())))).unwrap();
    assert!(f.contains("\nG0 A-90. C0.\nG0 Z25.\nG0 X0. Y-10.\nG1 Z19. F200.\nG1 X10. F600.\n"), "{f}");
    assert!(!f.contains("G68.2"));
}

/// Two faces with one tool: from the front straight to the right face, then back to zero.
/// The right face's tool along +X: C turns it to -Y or +Y, A then up: (A -90, C -90) or
/// (A 90, C 90), equal turns, the lower angles first. Rz(-90) (1, 0, 0) = (0, -1, 0), then
/// Rx(-90) makes it (0, 0, 1). Its ZXZ angles: Rz(90) Rx(90) has Z (1, 0, 0) and X (0, 1, 0):
/// I90 J90 K0. A third operation on the same face turns nothing.
#[test]
fn indexed_operations_turn_from_one_face_to_the_next() {
    let ops = vec![op("Front face", Some(FRONT)), op("Right face", Some(RIGHT)), op("Right face again", Some(RIGHT))];
    let g = post(&program(ops), &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap();
    let expected = "\
G1 X10. F600.
G0 Z5.
(Right face)
(Indexed 3+2: A-90. C-90., untested on a machine)
G91 G28 Z0
G90
G69
G0 A-90. C-90.
G68.2 X30. Y0. Z-10. I90. J90. K0.
G43 H1
G0 Z5.
G0 X0. Y0.
G1 Z-1. F200.
G1 X10. F600.
G0 Z5.
(Right face again)
G0 X0.
G1 Z-1. F200.
G1 X10. F600.
G0 Z5.
G91 G28 Z0
G90
G69
G0 A0. C0.
M5
";
    assert!(g.contains(expected), "{g}");
    assert_eq!(g.matches("G68.2").count(), 2);
}

/// A tool change leaves the orientation first: the axes back to zero before the change.
#[test]
fn a_tool_change_goes_back_to_zero_first() {
    let mut second = op("Top", None);
    second.tool = Tool::flat_end_mill(2, 3.0);
    let g = post(&program(vec![op("Front face", Some(FRONT)), second]), &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap();
    assert!(g.contains("G0 Z5.\nG91 G28 Z0\nG90\nG69\nG0 A0. C0.\n(Top)\nM5\nG0 Z15.\nT2 M6\n"), "{g}");
}

/// Without a tilt the output is the 3-axis program's, to the byte: no orientation, the setup's
/// own frame given as one, and with or without the machine's rotary axes.
#[test]
fn three_axis_output_is_unchanged() {
    let plain = post(&super::tests::program(), &Fanuc, &PostSettings::default(), None).unwrap();
    let mut same = super::tests::program();
    for o in &mut same.operations {
        o.orientation = Some(WorkFrame::SETUP);
    }
    assert_eq!(post(&same, &Fanuc, &PostSettings::default(), None).unwrap(), plain);
    assert_eq!(post(&super::tests::program(), &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap(), plain);
    // The machine a setup posts for when it knows only the rotary axes adds nothing either.
    let only = Machine::rotary_only(trunnion());
    assert_eq!(post(&super::tests::program(), &Fanuc, &PostSettings::default(), Some(&only)).unwrap(), plain);
    assert!(post(&program(vec![op("Front face", Some(FRONT))]), &Fanuc, &PostSettings::default(), Some(&only)).unwrap().contains("G68.2"));
    for d in dialects() {
        // The same text, or the same refusal (Carvera has no flood coolant).
        let a = post(&super::tests::program(), d.as_ref(), &PostSettings::default(), None);
        assert_eq!(post(&same, d.as_ref(), &PostSettings::default(), Some(&mill(Some(trunnion())))), a, "{}", d.id());
    }
}

/// An upright frame (turned about Z, moved) needs no rotary axis: its moves are only moved. The
/// frame turned 90 degrees (X along setup Y, so Y along setup -X) at (50, 0, 0): a frame point
/// (x, y, z) is setup (50 - y, x, z); the pass's (10, 0, -1) is (50, 10, -1).
#[test]
fn an_upright_frame_only_moves_the_moves() {
    let turned = WorkFrame { origin: [50.0, 0.0, 0.0], z: [0.0, 0.0, 1.0], x: [0.0, 1.0, 0.0] };
    let g = post(&program(vec![op("Turned", Some(turned))]), &Grbl, &PostSettings::default(), None).unwrap();
    assert!(g.contains("\nG0 X50 Y0\nG0 Z5\nG1 Z-1 F200\nG1 Y10 F600\nG0 Z5\n"), "{g}");
    assert!(!g.contains(" A") && !g.contains("G53"));
}

#[test]
fn what_cannot_be_written_is_refused_in_words() {
    let front = program(vec![op("Front face", Some(FRONT))]);
    let e = post(&front, &Fanuc, &PostSettings::default(), None).unwrap_err();
    assert_eq!(e.message, "Front face: its tool is tilted, and the machine has no rotary axes: give the setup's machine its rotary axes.");
    let e = post(&front, &Fanuc, &PostSettings::default(), Some(&mill(None))).unwrap_err();
    assert!(e.message.contains("no rotary axes"));
    let plane = PostSettings { work_plane: WorkPlane::TiltedPlane, ..PostSettings::default() };
    let e = post(&front, &Grbl, &plane, Some(&mill(Some(trunnion())))).unwrap_err();
    assert_eq!(e.message, "Front face: grbl has no tilted work plane (G68.2): write rotated coordinates instead.");
    // A head that tilts: rotated coordinates cannot say where its pivot puts the tip.
    let head = Kinematics { axes: vec![axis(RotaryName::B, Carrier::Head, -90.0, 90.0), axis(RotaryName::C, Carrier::Table, -360.0, 360.0)] };
    let e = post(&front, &Grbl, &PostSettings::default(), Some(&mill(Some(head.clone())))).unwrap_err();
    assert!(e.message.starts_with("Front face: rotated coordinates need the rotary axes on the table"), "{}", e.message);
    // Fanuc writes it on its tilted work plane. B tilts the head only in the XZ plane, so C
    // turns the part first: the front face to -X needs C -90 (Rz(-90) (0, -1, 0) = (-1, 0, 0))
    // with Ry(-90) Z = (-1, 0, 0), B -90; or C 90 with B 90. Equal turns: the lower angles.
    let f = post(&front, &Fanuc, &PostSettings::default(), Some(&mill(Some(head)))).unwrap();
    assert!(f.contains("\nG0 B-90. C-90.\nG68.2 X0. Y-20. Z-10. I0. J90. K0.\n"), "{f}");
    // Beyond the limits, with the operation's name.
    let short = Kinematics { axes: vec![axis(RotaryName::A, Carrier::Table, -30.0, 30.0), axis(RotaryName::C, Carrier::Table, -360.0, 360.0)] };
    let e = post(&front, &Fanuc, &PostSettings::default(), Some(&mill(Some(short)))).unwrap_err();
    assert!(
        e.message.starts_with("Front face: The tool orientation (0, -1, 0) is beyond the machine's rotary limits: it needs A at"),
        "{}",
        e.message
    );
    // A frame that is not one.
    let bad = program(vec![op("Bad", Some(WorkFrame { origin: [0.0; 3], z: [1.0, 0.0, 0.0], x: [2.0, 0.0, 0.0] }))]);
    assert!(post(&bad, &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap_err().message.starts_with("Bad: "));
    // A pattern's copy of a tilted operation.
    let mut copied = op("Copy", Some(FRONT));
    copied.copy = Some(crate::pattern::ProgramCopy { work_offset: 2, shift: [10.0, 0.0] });
    let e = post(&program(vec![copied]), &Fanuc, &PostSettings::default(), Some(&mill(Some(trunnion())))).unwrap_err();
    assert!(e.message.contains("pattern"), "{}", e.message);
}

#[test]
fn settings_read_the_work_plane() {
    let s: PostSettings = serde_json::from_value(serde_json::json!({ "work_plane": "rotated" })).unwrap();
    assert_eq!(s.work_plane, WorkPlane::Rotated);
    assert!(serde_json::to_value(PostSettings::default()).unwrap().get("work_plane").is_none());
}
