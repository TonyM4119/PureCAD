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

#[test]
fn the_tool_library_feeds_operations_and_round_trips_through_a_file() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let added = run(&mut s, "cam.tool.starter", json!({}))["added"].as_array().unwrap().len();
    assert_eq!(added, solidcraft_doc::cam::CamTool::starter_set().len());
    assert_eq!(run(&mut s, "cam.tool.starter", json!({}))["added"], json!([]), "no tool twice");
    let n = run(&mut s, "cam.tool.new", json!({"name": "Compression 6 mm", "diameter": 6, "flutes": 2, "rpm": 16000, "feed": 2000}))["number"]
        .as_u64()
        .unwrap();
    run(&mut s, "cam.tool.edit", json!({"number": n, "new_number": 20, "plunge_feed": 500}));
    assert_eq!(s.doc.cam.tool(20).map(|t| t.plunge_feed), Some(500.0));
    assert!(s.execute("cam.tool.new", &json!({"number": 20})).is_err(), "the number is taken");
    let op =
        run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3, "library_tool": 20}))["operation"]
            .as_u64()
            .unwrap();
    let tool = &s.doc.cam.setups[0].operations.iter().find(|o| o.id == op).unwrap().tool;
    assert_eq!((tool.number, tool.name.as_str(), tool.spindle_rpm), (20, "Compression 6 mm", 16000.0));
    // Changing the library leaves the operation's copy alone.
    run(&mut s, "cam.tool.delete", json!({"number": 20}));
    assert_eq!(s.doc.cam.setups[0].operations[0].tool.number, 20);
    let path = std::env::temp_dir().join(format!("purecad-tools-{}.json", std::process::id()));
    let path = path.to_string_lossy().to_string();
    run(&mut s, "cam.tool.export", json!({"path": path}));
    let count = s.doc.cam.tools.len();
    run(&mut s, "cam.tool.delete", json!({"number": 1}));
    let imported = run(&mut s, "cam.tool.import", json!({"path": path}));
    assert_eq!(imported["added"], json!([1]));
    assert_eq!(s.doc.cam.tools.len(), count);
    let _ = std::fs::remove_file(&path);
    let listed = run(&mut s, "cam.tools", json!({}));
    assert_eq!(listed["tools"].as_array().unwrap().len(), count);
}

#[test]
fn stock_modes_size_the_stock_and_the_preview_shows_it() {
    let (mut s, _) = plate();
    let size = |s: &mut Session, p: Value| -> Vec<f64> { serde_json::from_value(run(s, "cam.setup.preview", p)["stock"]["size"].clone()).unwrap() };
    assert_eq!(size(&mut s, json!({"stock_side": 2, "stock_top": 1})), [104.0, 64.0, 11.0]);
    assert_eq!(size(&mut s, json!({"stock_mode": "fixed_box", "stock_size": [120, 80, 15], "stock_top": 2})), [120.0, 80.0, 15.0]);
    // A bar round the plate: its half diagonal is sqrt(50² + 30²).
    let d = 2.0 * (50.0f64.powi(2) + 30.0f64.powi(2)).sqrt();
    let round = size(&mut s, json!({"stock_mode": "cylinder", "stock_side": 0, "stock_top": 0}));
    assert!((round[0] - d).abs() < 1e-9 && (round[2] - 10.0).abs() < 1e-9, "{round:?}");
    assert_eq!(
        size(&mut s, json!({"stock_mode": "tube", "stock_diameter": 150, "stock_inner_diameter": 20, "stock_height": 30})),
        [150.0, 150.0, 30.0]
    );
    assert!(s.execute("cam.setup.preview", &json!({"stock_mode": "tube", "stock_diameter": 50, "stock_inner_diameter": 60})).is_err());
    assert!(s.execute("cam.setup.preview", &json!({"stock_mode": "fixed_box"})).is_err(), "a fixed box needs a size");
    // Saved: the preview never adds a setup.
    assert!(s.doc.cam.setups.is_empty());
}

#[test]
fn the_work_axes_turn_and_the_origin_goes_on_the_model_or_a_picked_point() {
    let (mut s, _) = plate();
    // The tool from the front: work Z is model -Y, work X model +X, so work Y is model +Z.
    let p = run(&mut s, "cam.setup.preview", json!({"orientation_z": "-y", "orientation_x": "+x", "stock_side": 0, "stock_top": 0}));
    assert_eq!(p["axes"], json!([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]));
    assert_eq!(p["stock"]["size"], json!([100.0, 10.0, 60.0]));
    assert!(s.execute("cam.setup.preview", &json!({"orientation_z": "+z", "orientation_x": "-z"})).is_err());
    let on_model = run(&mut s, "cam.setup.preview", json!({"origin_on": "model", "origin": "bottom_center", "stock_side": 5}));
    assert_eq!(on_model["origin"], json!([50.0, 30.0, 0.0]));
    let picked = run(&mut s, "cam.setup.preview", json!({"origin_on": "point", "origin_point": [100, 60, 10], "origin_body": "Plate"}));
    assert_eq!(picked["origin"], json!([100.0, 60.0, 10.0]));
    assert!(s.execute("cam.setup.preview", &json!({"origin_on": "point"})).is_err(), "nothing picked");
}

#[test]
fn heights_set_where_an_operation_starts_and_stops() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_top": 1}));
    let op = run(
        &mut s,
        "cam.2d.pocket",
        json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3,
               "bottom_height": {"from": "model_top", "offset": -5}, "clearance_height": {"from": "retract", "offset": 20}}),
    )["operation"]
        .as_u64()
        .unwrap();
    let generated = run(&mut s, "cam.generate", json!({}));
    let points: Vec<[f64; 3]> =
        serde_json::from_value(generated["operations"].as_array().unwrap().iter().find(|o| o["id"] == op).unwrap()["points"].clone()).unwrap();
    // Work Z0 is the stock's top, 1 mm over the model: 5 under the model's top is -6; the
    // retract is 5 over the stock and the clearance 20 over that.
    let lowest = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let highest = points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    assert!((lowest + 6.0).abs() < 1e-6, "{lowest}");
    assert!((highest - 25.0).abs() < 1e-6, "{highest}");
    // Back to the depth, then a bottom over the top is refused when generated.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "bottom_height": {"from": "default"}}));
    assert!(s.doc.cam.setups[0].operations[0].heights.bottom.is_none());
    run(&mut s, "cam.operation.edit", json!({"operation": op, "bottom_height": {"from": "stock_top", "offset": 2}}));
    assert_eq!(run(&mut s, "cam.generate", json!({}))["operations"][0]["ok"], false);
    assert!(s.execute("cam.operation.edit", &json!({"operation": op, "top_height": {"from": "retract"}})).is_err());
}

#[test]
fn linking_sets_direction_entry_and_lead_and_the_dialogs_exact_regions_flag_is_accepted() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3, "exact_regions": true,
               "direction": "conventional", "entry": "ramp", "ramp_angle": 3, "lead_in": true, "lead_radius": 2}),
    )["operation"]
        .as_u64()
        .unwrap();
    let l = s.doc.cam.setups[0].operations.iter().find(|o| o.id == op).unwrap().linking;
    assert_eq!(l.direction, solidcraft_doc::cam::CutDirection::Conventional);
    assert_eq!(l.entry, solidcraft_doc::cam::CamEntry::Ramp { angle: 3.0 });
    assert_eq!(l.lead.map(|l| l.radius), Some(2.0));
    assert_eq!(run(&mut s, "cam.generate", json!({}))["operations"][0]["ok"], true);
    run(&mut s, "cam.operation.edit", json!({"operation": op, "lead_in": false, "entry": "plunge"}));
    assert!(s.doc.cam.setups[0].operations[0].linking.lead.is_none());
    assert!(s.execute("cam.operation.edit", &json!({"operation": op, "ramp_angle": 95})).is_err());
}

#[test]
fn libraries_on_this_computer_keep_whole_tools_and_trade_them_with_the_design() {
    let (mut s, _) = plate();
    let name = format!("Porta Door {}", std::process::id() % 1000);
    run(&mut s, "cam.library.new", json!({"library": name}));
    assert!(s.execute("cam.library.new", &json!({"library": name})).is_err(), "no second library of that name");
    assert!(s.execute("cam.library.new", &json!({"library": "../escape"})).is_err());
    assert!(s.execute("cam.library.new", &json!({"library": "Document"})).is_err());
    let tool = json!({
        "number": 7, "name": "1/4 in compression", "shape": "bull_nose", "diameter": 6.35, "flute_length": 25.4, "flutes": 2,
        "spindle_rpm": 18000, "feed": 2540, "plunge_feed": 760, "corner_radius": 0.5, "vendor": "Amana", "length_below_holder": 30,
        "length_offset": 7
    });
    run(&mut s, "cam.library.put", json!({"library": name, "tool": tool}));
    assert!(s.execute("cam.library.put", &json!({"library": name, "tool": tool})).is_err(), "tool 7 is taken");
    let mut renumbered = tool.clone();
    renumbered["number"] = json!(8);
    run(&mut s, "cam.library.put", json!({"library": name, "tool": renumbered, "replace": 7}));
    let listed = run(&mut s, "cam.library.list", json!({}));
    let entry = listed["libraries"].as_array().unwrap().iter().find(|l| l["name"] == json!(name)).cloned().unwrap();
    assert_eq!(entry["tools"], 1);
    let tools = run(&mut s, "cam.library.tools", json!({"library": name}))["tools"].clone();
    assert_eq!((tools[0]["number"].clone(), tools[0]["vendor"].clone()), (json!(8), json!("Amana")));
    // Into the design, where an operation can use it, and back.
    run(&mut s, "cam.tool.from_library", json!({"library": name}));
    let t = s.doc.cam.tool(8).cloned().unwrap();
    assert_eq!((t.shape, t.extra.corner_radius, t.as_cam().length), (solidcraft_doc::cam::CamToolShape::BullNose, Some(0.5), 30.0));
    run(
        &mut s,
        "cam.tool.put",
        json!({"tool": {"number": 9, "diameter": 3, "flute_length": 12, "spindle_rpm": 18000, "feed": 1200, "plunge_feed": 400}}),
    );
    run(&mut s, "cam.library.from_document", json!({"library": name, "numbers": [9]}));
    assert_eq!(run(&mut s, "cam.library.tools", json!({"library": name}))["tools"].as_array().unwrap().len(), 2);
    run(&mut s, "cam.library.delete_tool", json!({"library": name, "number": 9}));
    assert!(
        s.execute("cam.tool.put", &json!({"tool": {"number": 10, "diameter": -1, "flute_length": 1, "spindle_rpm": 1, "feed": 1, "plunge_feed": 1}}))
            .is_err()
    );
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("purecad-test-tool-libraries-{}", std::process::id())));
}

#[test]
fn the_feed_height_is_where_rapids_down_stop() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_top": 1}));
    run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 3,
               "clearance_height": {"from": "retract", "offset": 5}, "retract_height": {"from": "stock_top", "offset": 20}, "feed_height": {"from": "top_height", "offset": 2}}),
    );
    let generated = run(&mut s, "cam.generate", json!({}));
    let op = &generated["operations"][0];
    let points: Vec<[f64; 3]> = serde_json::from_value(op["points"].clone()).unwrap();
    let rapid: Vec<bool> = serde_json::from_value(op["rapid"].clone()).unwrap();
    // Work Z0 is the stock's top: the tool rapids down to 2 (the feed height), not 20, and feeds
    // from there.
    let last_rapid_down = points.iter().zip(&rapid).filter(|(_, r)| **r).map(|(p, _)| p[2]).fold(f64::INFINITY, f64::min);
    assert!((last_rapid_down - 2.0).abs() < 1e-6, "{last_rapid_down}");
    assert!(points.iter().any(|p| (p[2] - 25.0).abs() < 1e-6), "it starts and ends at the clearance height");
    assert!(
        s.execute("cam.operation.edit", &json!({"operation": s.doc.cam.setups[0].operations[0].id, "top_height": {"from": "top_height"}})).is_err()
    );
}

#[test]
fn passes_rough_toward_the_wall_finish_at_it_and_link_as_asked() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [rect_profile(&s, sketch)], "depth": 4, "step_down": 2,
               "roughing_passes": 2, "roughing_stepover": 2, "finishing_passes": 2, "finishing_stepover": 0.5,
               "finish_feed": 600, "repeat_finishing": true, "finishing_step_down": 0.5, "tolerance": 0.005,
               "lead_in": true, "lead_radius": 2, "lead_out": "off", "vertical_lead_radius": 1,
               "keep_tool_down": true, "lift_height": 0.5, "lead_in_feed": 500, "ramp_feed": 250}),
    )["operation"]
        .as_u64()
        .unwrap();
    let o = s.doc.cam.setups[0].operations.iter().find(|o| o.id == op).unwrap().clone();
    assert_eq!(o.passes.roughing.map(|r| r.count), Some(2));
    assert_eq!(o.passes.finishing.map(|r| r.count), Some(2));
    assert_eq!(o.linking.lead_out, solidcraft_doc::cam::CamLeadOut::Off);
    assert_eq!(o.tool.extra.lead_in_feed, Some(500.0));
    let generated = run(&mut s, "cam.generate", json!({}));
    assert_eq!(generated["operations"][0]["ok"], true, "{}", generated["operations"][0]);
    // One finishing pass and no roughing is a plain contour again; one depth when multiple
    // depths is off.
    run(
        &mut s,
        "cam.operation.edit",
        json!({"operation": op, "roughing_passes": 0, "finishing_passes": 1, "repeat_finishing": false,
        "finish_feed": 0, "finishing_step_down": 0, "multiple_depths": false}),
    );
    let o = &s.doc.cam.setups[0].operations[0];
    assert!(o.passes.roughing.is_none() && o.passes.finishing.is_none() && o.step_down.is_none());
    assert!(s.execute("cam.operation.edit", &json!({"operation": op, "compensation": "in_control"})).is_err());
    run(&mut s, "cam.operation.edit", json!({"operation": op, "compensation": "off"}));
    assert_eq!(run(&mut s, "cam.generate", json!({}))["operations"][0]["ok"], true);
}
