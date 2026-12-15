//! 3+2 indexed machining through the commands: a tool orientation on an operation, the setup's
//! rotary axes, the toolpath made in the tilted frame, Generate, Simulate, the post and the
//! rotary angles, on a 100 x 60 x 10 block whose front face is faced from the front.

use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> String {
    match s.execute(id, &params) {
        Ok(v) => panic!("{id} {params} should fail: {v}"),
        Err(e) => e.to_string(),
    }
}

/// A trunnion: A tilts the table about X (-120 to 120) and carries C (-360 to 360).
fn trunnion() -> Value {
    json!({ "axes": [{ "name": "A", "on": "table", "min": -120, "max": 120 }, { "name": "C", "min": -360, "max": 360 }] })
}

/// The block from the origin, a setup with the stock on it (no offsets: the stock is the block,
/// 0..100 x 0..60 x 0..10) and the origin on its top front left corner, so a work point is the
/// model point less (0, 0, 10).
fn block(dialect: &str) -> (Session, u64) {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 10, "corner": [0, 0, 0], "body_name": "Block"}));
    let setup = run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0, "dialect": dialect, "kinematics": trunnion()}))["setup"]
        .as_u64()
        .unwrap();
    (s, setup)
}

/// The front face (model Y = 0, its outward normal -Y): the tool along work -Y, X along X, so the
/// frame's Y is work Z; its origin the setup's.
fn front() -> Value {
    json!({ "z": [0, -1, 0], "x": [1, 0, 0] })
}

/// A face 1 mm into the front face. In the frame the block is X 0..100, Y (work Z) -10..0 and
/// Z (work -Y) -60..0: the front face is the frame's top, at 0.
fn front_face(s: &mut Session) -> u64 {
    run(s, "cam.2d.face", json!({"tool_diameter": 12, "depth": 1, "tool_orientation": front()}))["operation"].as_u64().unwrap()
}

fn points(op: &Value) -> Vec<[f64; 3]> {
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

#[test]
fn a_face_on_the_front_cuts_into_the_front_face() {
    let (mut s, setup) = block("fanuc");
    let op = front_face(&mut s);
    // Kept as the dialog's Tool Orientation keeps axes given as numbers.
    let kept = s.doc.cam.setup(setup).unwrap().operations[0].tool_orientation.clone().unwrap();
    assert_eq!(kept.orientation, solidcraft_doc::cam::ToolOrientationMode::Axes);
    let saved = kept.axes.unwrap();
    assert_eq!((saved.z, saved.x, saved.origin), ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]));
    let generated = run(&mut s, "cam.generate", json!({}));
    let g = &generated["operations"][0];
    assert_eq!(g["ok"], true, "{g}");
    // The frame's point (x, y, z) is work (x, -z, y): its floor, Z -1, is work Y 1, one
    // millimetre into the block; the rows run along X right across the face (0..100), and lie
    // across it in work Z (the face is -10..0), within a tool's diameter of it.
    let pts = points(g);
    let deepest = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    assert!((deepest - 1.0).abs() < 1e-6, "deepest {deepest}");
    let floor: Vec<&[f64; 3]> = pts.iter().filter(|p| (p[1] - 1.0).abs() < 1e-6).collect();
    assert!(floor.len() > 4);
    assert!(floor.iter().any(|p| p[0] <= 0.0) && floor.iter().any(|p| p[0] >= 100.0));
    for p in &floor {
        assert!(p[2] > -22.0 - 1e-6 && p[2] < 12.0 + 1e-6, "{p:?}");
    }
    // The clearance height (the setup's 10 over the stock's top) is 10 mm in front of the face.
    assert!(pts.iter().any(|p| (p[1] + 10.0).abs() < 1e-6));
    // Simulate plays the same moves with the operation's axes, its Z (the tool) along -Y.
    let sim = run(&mut s, "cam.simulate", json!({"operation": op}));
    assert_eq!(sim["operations"][0]["axes"], json!([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]));
    let moves: Vec<solidcraft_cam::Move> = serde_json::from_value(sim["operations"][0]["moves"].clone()).unwrap();
    assert!(moves.iter().any(|m| (m.to()[1] - 1.0).abs() < 1e-6));
}

#[test]
fn the_post_turns_the_trunnion_to_the_front_face() {
    let (mut s, _) = block("fanuc");
    front_face(&mut s);
    // A -90 brings the front face up (Rx(-90) (0, -1, 0) = (0, 0, 1)); the frame's ZXZ angles:
    // Z along -Y and X along X is Rx(90), I0 J90 K0, at the setup's origin.
    let g = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(g.contains("\nG91 G28 Z0\nG90\nG0 A-90. C0.\nG68.2 X0. Y0. Z0. I0. J90. K0.\nG43 H1\n"), "{g}");
    assert!(g.contains("\nG69\nG0 A0. C0.\n"), "{g}");
    // grbl has no G68.2: rotated coordinates.
    let grbl = run(&mut s, "cam.post", json!({"dialect": "grbl"}))["gcode"].as_str().unwrap().to_string();
    assert!(grbl.contains("\nG53 G0 Z0\nG0 A-90 C0\n") && !grbl.contains("G68.2"), "{grbl}");
    // Without the rotary axes the post says why.
    run(&mut s, "cam.setup.edit", json!({"kinematics": {}}));
    assert!(fails(&mut s, "cam.post", json!({})).contains("the machine has no rotary axes"));
}

#[test]
fn a_setup_without_a_tilt_posts_as_before() {
    let (mut s, setup) = block("fanuc");
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12, "depth": 1}));
    let with_axes = run(&mut s, "cam.post", json!({}))["gcode"].clone();
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "kinematics": {}}));
    assert!(s.doc.cam.setup(setup).unwrap().kinematics.is_none());
    assert_eq!(run(&mut s, "cam.post", json!({}))["gcode"], with_axes);
    // The setup's own frame given as a tool orientation changes nothing either.
    let op = s.doc.cam.setup(setup).unwrap().operations[0].id;
    run(&mut s, "cam.operation.edit", json!({"operation": op, "tool_orientation": {"z": [0, 0, 1]}}));
    assert_eq!(run(&mut s, "cam.post", json!({}))["gcode"], with_axes);
}

#[test]
fn rotary_angles_say_what_the_post_will_write_or_why_not() {
    let (mut s, setup) = block("fanuc");
    let op = front_face(&mut s);
    let r = run(&mut s, "cam.operation.rotary", json!({"operation": op}));
    assert_eq!(r["tilted"], true);
    assert_eq!(r["reachable"], true);
    assert_eq!(r["angles"], json!([{ "axis": "A", "degrees": -90.0 }, { "axis": "C", "degrees": 0.0 }]));
    assert_eq!(r["euler"], json!([0.0, 90.0, 0.0]));
    // Not saved: a preview of another orientation, straight down from above.
    let up = run(&mut s, "cam.operation.rotary", json!({"operation": op, "tool_orientation": {}}));
    assert_eq!((up["tilted"].clone(), up["reachable"].clone()), (json!(false), json!(true)));
    // A that tilts only 30 degrees cannot reach the front face.
    let short = json!({ "axes": [{ "name": "A", "min": -30, "max": 30 }, { "name": "C", "min": -360, "max": 360 }] });
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "kinematics": short}));
    let r = run(&mut s, "cam.operation.rotary", json!({"operation": op}));
    assert_eq!(r["reachable"], false);
    assert!(r["error"].as_str().unwrap().contains("beyond the machine's rotary limits"), "{r}");
    assert!(fails(&mut s, "cam.post", json!({})).contains("beyond the machine's rotary limits"));
}

#[test]
fn hostile_orientations_and_axes_are_refused() {
    let (mut s, setup) = block("fanuc");
    for bad in [
        json!({"z": [0, 0, 0]}),
        json!({"z": "up"}),
        json!({"z": [0, 0, 1], "x": [0, 0, 5]}),
        json!({"z": [1e300, 0, 0]}),
        json!({"z": [0, 0, 1], "origin": [1e9, 0, 0]}),
        json!({"x": [1, 0, 0]}),
        json!({"z": [0, 0, 1], "w": 1}),
        json!([0, 0, 1]),
    ] {
        let e = fails(&mut s, "cam.2d.face", json!({"tool_orientation": bad}));
        assert!(e.contains("tool_orientation"), "{bad}: {e}");
    }
    for bad in [
        json!({"axes": []}),
        json!({"axes": [{"name": "D", "min": 0, "max": 1}]}),
        json!({"axes": [{"name": "A", "min": 10, "max": -10}]}),
        json!({"axes": [{"name": "A", "min": 0, "max": 1}, {"name": "A", "min": 0, "max": 1}]}),
        json!({"axes": "AC"}),
    ] {
        let e = fails(&mut s, "cam.setup.edit", json!({"setup": setup, "kinematics": bad}));
        assert!(e.contains("kinematics"), "{bad}: {e}");
    }
    // Taken off with {}.
    let op = front_face(&mut s);
    run(&mut s, "cam.operation.edit", json!({"operation": op, "tool_orientation": {}}));
    assert!(s.doc.cam.setup(setup).unwrap().operations.iter().all(|o| o.tool_orientation.is_none()));
}

#[test]
fn the_work_plane_setting_is_kept_and_checked() {
    let (mut s, setup) = block("grbl");
    front_face(&mut s);
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "post_settings": {"work_plane": "tilted_plane"}}));
    assert!(fails(&mut s, "cam.post", json!({})).contains("grbl has no tilted work plane"));
    assert!(run(&mut s, "cam.post", json!({"dialect": "haas"}))["gcode"].as_str().unwrap().contains("G68.2"));
    assert!(fails(&mut s, "cam.setup.edit", json!({"setup": setup, "post_settings": {"work_plane": "sideways"}})).contains("post_settings"));
}
