//! PureCAD's CAM commands: setups, operations, toolpaths and G-code on a plate with a pocket
//! outline and two holes drawn on its top.

use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// A 100 x 60 x 10 plate from the origin, and a sketch on its top: a 40 x 20 rectangle from
/// (20, 20) and two 6 mm circles at (80, 15) and (80, 45).
fn plate() -> (Session, u64) {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 10, "corner": [0, 0, 0], "body_name": "Plate"}));
    let sketch = run(&mut s, "sketch.create", json!({"plane": "XY", "offset": 10, "name": "Top"}))["sketch"].as_u64().unwrap();
    run(&mut s, "sketch.rectangle.two_point", json!({"p0": [20, 20], "p1": [60, 40]}));
    run(&mut s, "sketch.circle.center", json!({"center": [80, 15], "diameter": 6}));
    run(&mut s, "sketch.circle.center", json!({"center": [80, 45], "diameter": 6}));
    run(&mut s, "sketch.finish", json!({}));
    (s, sketch)
}

#[test]
fn a_setup_frames_the_stock_and_puts_the_origin_on_its_top_corner() {
    let (mut s, _) = plate();
    let setup = run(&mut s, "cam.setup.new", json!({"stock_side": 2, "stock_top": 1}))["setup"].as_u64().unwrap();
    assert_eq!(s.doc.cam.setups.len(), 1);
    assert_eq!(s.doc.cam.setups[0].name, "Setup1");
    let generated = run(&mut s, "cam.generate", json!({"setup": setup}));
    assert_eq!(generated["stock"]["min"], json!([-2.0, -2.0, 0.0]));
    assert_eq!(generated["stock"]["max"], json!([102.0, 62.0, 11.0]));
    assert_eq!(generated["origin"], json!([-2.0, -2.0, 11.0]), "top front left of the stock");
    // Saved with the design, and undone as one step.
    run(&mut s, "undo", json!({}));
    assert!(s.doc.cam.setups.is_empty());
}

#[test]
fn face_pocket_contour_and_drill_make_toolpaths_and_g_code() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_top": 1, "dialect": "grbl"}));
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12}));
    // The sketch's profiles: the rectangle, the two circles and nothing else (no outer frame).
    let pocket = run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 4, "step_down": 2}));
    run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "side": "inside", "depth": 4, "tool_diameter": 3}),
    );
    run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 10, "peck": true}));
    let setup = &s.doc.cam.setups[0];
    assert_eq!(setup.operations.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Face1", "2D Pocket1", "2D Contour1", "Drill1"]);
    // Tools: one number a diameter (the 6 mm end mill is new, the 5 mm drill too).
    assert_eq!(setup.operations.iter().map(|o| o.tool.number).collect::<Vec<_>>(), [1, 2, 3, 4]);

    let generated = run(&mut s, "cam.generate", json!({}));
    for op in generated["operations"].as_array().unwrap() {
        assert_eq!(op["ok"], true, "{op}");
        assert!(op["moves"].as_u64().unwrap() > 2, "{op}");
        assert!(op["time"].as_f64().unwrap() > 0.0, "{op}");
    }
    // The pocket stays inside the rectangle (work coordinates: the origin is the stock's top
    // front left corner, here (0, 0, 11)), and reaches 4 mm under the stock's top.
    let ops = generated["operations"].as_array().unwrap();
    let pocket_points = ops.iter().find(|o| o["id"] == pocket["operation"]).unwrap()["points"].as_array().unwrap().clone();
    let cut: Vec<[f64; 3]> = pocket_points.iter().map(|p| serde_json::from_value(p.clone()).unwrap()).filter(|p: &[f64; 3]| p[2] < -0.5).collect();
    assert!(!cut.is_empty());
    for p in &cut {
        assert!(
            p[0] > 20.0 + 3.0 - 1e-6 && p[0] < 60.0 - 3.0 + 1e-6 && p[1] > 20.0 + 3.0 - 1e-6 && p[1] < 40.0 - 3.0 + 1e-6,
            "{p:?} leaves the pocket"
        );
    }
    let deepest = cut.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!((deepest + 4.0).abs() < 1e-6, "deepest {deepest}");
    // The drill visits both circles' centres.
    let drill = ops.iter().find(|o| o["name"] == "Drill1").unwrap();
    for centre in [[80.0, 15.0], [80.0, 45.0]] {
        assert!(
            drill["points"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| (p[0].as_f64().unwrap() - centre[0]).abs() < 1e-6 && (p[1].as_f64().unwrap() - centre[1]).abs() < 1e-6)
        );
    }

    let posted = run(&mut s, "cam.post", json!({}));
    let gcode = posted["gcode"].as_str().unwrap();
    assert!(gcode.contains("G21"), "millimetres");
    assert!(gcode.contains("G2") || gcode.contains("G3") || gcode.contains("G1"));
    assert!(posted["lines"].as_u64().unwrap() > 20);
    let seconds = run(&mut s, "cam.machining_time", json!({}))["seconds"].as_f64().unwrap();
    assert!(seconds > 0.0);
}

/// The index of the sketch's rectangle profile: the one with four sides.
fn rect_profile(s: &Session, sketch: u64) -> usize {
    let st = s.world_state().unwrap();
    let ss = st.sketches.iter().find(|x| x.feature == sketch).unwrap();
    ss.profiles.iter().position(|p| p.region.outer.segs.len() == 4).unwrap()
}

#[test]
fn every_post_processor_writes_the_setup() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 2}));
    for dialect in solidcraft_cam::dialects() {
        let posted = s.execute("cam.post", &json!({"dialect": dialect.id()}));
        assert!(posted.is_ok_and(|p| p["lines"].as_u64().unwrap_or(0) > 5), "{}", dialect.id());
    }
}

#[test]
fn operations_edit_and_delete_and_bad_input_is_refused() {
    let (mut s, sketch) = plate();
    assert!(s.execute("cam.2d.pocket", &json!({"sketch": sketch})).is_err(), "no setup yet");
    run(&mut s, "cam.setup.new", json!({"origin": "top_center", "work_offset": 2, "program": "O42"}));
    assert_eq!(s.doc.cam.setups[0].program.work_offset, 2);
    let op =
        run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3}))["operation"].as_u64().unwrap();
    run(&mut s, "cam.operation.edit", json!({"operation": op, "depth": 5, "tool_diameter": 4, "name": "Rough"}));
    let edited = &s.doc.cam.setups[0].operations[0];
    assert_eq!(edited.name, "Rough");
    assert_eq!(edited.tool.diameter, 4.0);
    for bad in [
        json!({"sketch": sketch, "depth": -1}),
        json!({"sketch": sketch, "tool_diameter": 0}),
        json!({"sketch": sketch, "profiles": [99]}),
        json!({"sketch": 9999}),
        json!({"sketch": sketch, "side": "left"}),
        json!({"sketch": sketch, "depth": "deep"}),
    ] {
        assert!(s.execute("cam.2d.contour", &bad).is_err(), "{bad}");
    }
    assert!(s.execute("cam.setup.edit", &json!({"setup": s.doc.cam.setups[0].id, "dialect": "fanuc-from-mars"})).is_err());
    run(&mut s, "cam.operation.delete", json!({"operation": op}));
    assert!(s.doc.cam.setups[0].operations.is_empty());
    run(&mut s, "cam.setup.delete", json!({}));
    assert!(s.doc.cam.setups.is_empty());
}

#[test]
fn a_design_keeps_its_setups_through_a_save() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"name": "Top side"}));
    run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3}));
    let json = solidcraft_io::write_design(&s.doc).unwrap();
    let back = solidcraft_doc::Document::from_json(&json).unwrap();
    assert_eq!(back.cam, s.doc.cam);
}
