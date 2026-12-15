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
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc.cam.setups.is_empty());
}

#[test]
fn face_pocket_contour_and_drill_make_toolpaths_and_g_code() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1, "dialect": "grbl"}));
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12}));
    // The sketch's profiles: the rectangle, the two circles and nothing else (no outer frame).
    let profile = rect_profile(&s, sketch);
    let pocket = run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 4, "step_down": 2}));
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [profile], "side": "inside", "depth": 4, "tool_diameter": 3}));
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
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [profile], "depth": 2}));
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
    let profile = rect_profile(&s, sketch);
    let op = run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 3}))["operation"].as_u64().unwrap();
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
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 3}));
    let bytes = solidcraft_io::write_design(&s.doc).unwrap();
    let back = solidcraft_io::read_design(&bytes).unwrap();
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
    let profile = rect_profile(&s, sketch);
    let op =
        run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 3, "library_tool": 20}))["operation"].as_u64().unwrap();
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
fn work_axes_can_be_picked_on_the_model_or_a_coordinate_system() {
    let (mut s, _) = plate();
    // Z out of the plate's front face (model -Y), X along the world X axis: as the model axes
    // -y and +x give.
    let front = json!({"wcs_mode": "z_x", "wcs_first": {"face": [50, 0, 5]}, "wcs_second": {"axis": "X"}, "stock_side": 0, "stock_top": 0});
    let p = run(&mut s, "cam.setup.preview", front.clone());
    assert_eq!(p["axes"], json!([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]));
    assert_eq!(p["stock"]["size"], json!([100.0, 10.0, 60.0]));
    // Flipped X: Y turns too, so the axes stay right-handed.
    let mut flipped = front.clone();
    flipped["wcs_flip_second"] = json!(true);
    assert_eq!(run(&mut s, "cam.setup.preview", flipped)["axes"], json!([[-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]]));
    // Z up and Y along world Y; X and Y picked on the model's axes.
    let zy = run(&mut s, "cam.setup.preview", json!({"wcs_mode": "z_y", "wcs_first": {"axis": "Z"}, "wcs_second": {"axis": "Y"}}));
    assert_eq!(zy["axes"], json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]));
    assert!(s.execute("cam.setup.preview", &json!({"wcs_mode": "x_y", "wcs_first": {"axis": "X"}, "wcs_second": {"axis": "X"}})).is_err());
    // The design's coordinate system: its axes and its origin.
    let cs = run(&mut s, "cam.setup.preview", json!({"wcs_mode": "coordinate_system", "wcs_placement": []}));
    assert_eq!(cs["origin"], json!([0.0, 0.0, 0.0]));
    // The origin on the design's origin.
    let at_origin = run(&mut s, "cam.setup.preview", json!({"origin_on": "model_origin", "stock_side": 3}));
    assert_eq!(at_origin["origin"], json!([0.0, 0.0, 0.0]));
    // Saved, the picks are kept and found again.
    let id = run(&mut s, "cam.setup.new", front)["setup"].as_u64().unwrap();
    assert!(s.doc.cam.setup(id).and_then(|x| x.wcs.as_ref()).is_some_and(|w| w.first.is_some() && w.second.is_some()));
    assert_eq!(run(&mut s, "cam.generate", json!({"setup": id}))["axes"][2], json!([0.0, -1.0, 0.0]));
}

#[test]
fn the_origin_can_be_picked_on_an_edge_or_a_face_and_the_box_points_are_offered() {
    let (mut s, _) = plate();
    // A straight edge: its middle (the plate's front top edge runs x 0..100 at y 0, z 10).
    let edge = run(&mut s, "cam.setup.preview", json!({"origin_on": "point", "origin_pick": {"edge": [30, 0, 10]}}));
    assert_eq!(edge["origin"], json!([50.0, 0.0, 10.0]), "{edge}");
    // A vertex as it is; a flat face where it was picked.
    let corner = run(&mut s, "cam.setup.preview", json!({"origin_on": "point", "origin_pick": {"vertex": [100, 60, 10]}}));
    assert_eq!(corner["origin"], json!([100.0, 60.0, 10.0]));
    let face = run(&mut s, "cam.setup.preview", json!({"origin_on": "point", "origin_pick": {"face": [20, 20, 10]}}));
    assert_eq!(face["origin"], json!([20.0, 20.0, 10.0]));
    // Saved, the pick is kept and found again.
    let id = run(&mut s, "cam.setup.new", json!({"origin_on": "point", "origin_pick": {"edge": [30, 0, 10]}}))["setup"].as_u64().unwrap();
    assert!(s.doc.cam.setup(id).is_some_and(|x| x.origin_pick.is_some()));
    // The 18 points of each box, in StockPoint order: the first the top front left.
    let p = run(&mut s, "cam.setup.preview", json!({"stock_side": 2, "stock_top": 1}));
    assert_eq!(p["stock_points"].as_array().map(Vec::len), Some(18));
    assert_eq!(p["stock_points"][0], json!([-2.0, -2.0, 11.0]), "{p}");
    assert_eq!(p["model_points"][0], json!([0.0, 0.0, 10.0]));
}

#[test]
fn more_stock_modes_round_up_place_and_take_the_stock_from_elsewhere() {
    let (mut s, _) = plate();
    let preview = |s: &mut Session, p: Value| run(s, "cam.setup.preview", p);
    let size = |v: &Value| -> Vec<f64> { serde_json::from_value(v["stock"]["size"].clone()).unwrap() };
    assert_eq!(size(&preview(&mut s, json!({"stock_offset_mode": "none", "stock_side": 2, "stock_top": 1}))), [100.0, 60.0, 10.0]);
    assert_eq!(size(&preview(&mut s, json!({"stock_offset_mode": "top_bottom", "stock_side": 2, "stock_top": 1}))), [100.0, 60.0, 11.0]);
    // Rounded up to 25 mm: X and Y grow round the model, Z on the top.
    let up = preview(&mut s, json!({"stock_side": 2, "stock_top": 1, "stock_round_up": 25}));
    assert_eq!(size(&up), [125.0, 75.0, 25.0]);
    assert_eq!(up["stock"]["min"], json!([-12.5, -7.5, 0.0]));
    // A fixed box placed 5 mm out from the model's left and back, its bottom on the model's.
    let placed = preview(
        &mut s,
        json!({"stock_mode": "fixed_box", "stock_size": [120, 80, 15], "stock_position": ["low", "high", "low"], "stock_position_offset": [5, 5, 0]}),
    );
    assert_eq!(placed["stock"]["min"], json!([-5.0, -15.0, 0.0]));
    assert_eq!(placed["stock"]["max"], json!([115.0, 65.0, 15.0]));
    let grounded = preview(&mut s, json!({"stock_mode": "fixed_box", "stock_size": [120, 80, 15], "stock_ground": true}));
    assert_eq!((grounded["stock"]["min"][2].clone(), grounded["stock"]["max"][2].clone()), (json!(0.0), json!(15.0)));
    // A relative cylinder round the plate, as the fitted cylinder was; along world X it rounds
    // the plate's side.
    let d = 2.0 * (50.0f64.powi(2) + 30.0f64.powi(2)).sqrt();
    let bar = preview(&mut s, json!({"stock_mode": "relative_cylinder", "stock_side": 0, "stock_top": 0}));
    assert!((bar["stock"]["round"]["diameter"].as_f64().unwrap() - d).abs() < 1e-9, "{bar}");
    assert!((bar["model"]["diameter"].as_f64().unwrap() - d).abs() < 1e-9);
    let along_x = preview(&mut s, json!({"stock_mode": "relative_cylinder", "stock_side": 0, "stock_top": 0, "stock_axis": {"axis": "X"}}));
    let across = 60.0f64.hypot(10.0);
    let sx = size(&along_x);
    assert!((sx[0] - 100.0).abs() < 1e-9 && (sx[1] - across).abs() < 1e-9 && (sx[2] - across).abs() < 1e-9, "{sx:?}");
    assert!(s.execute("cam.setup.preview", &json!({"stock_mode": "relative_tube"})).is_err(), "a tube needs its hole");
    // The box round another body, and the stock the setup before started from.
    run(&mut s, "solid.box", json!({"length": 50, "width": 40, "height": 12, "corner": [200, 0, 0], "body_name": "Blank"}));
    let blank = preview(&mut s, json!({"bodies": ["Plate"], "stock_mode": "from_bounding_solid", "stock_body": "Blank"}));
    assert_eq!(size(&blank), [50.0, 40.0, 12.0]);
    assert!(s.execute("cam.setup.preview", &json!({"stock_mode": "from_preceding_setup", "bodies": ["Plate"]})).is_err(), "no setup before");
    run(&mut s, "cam.setup.new", json!({"bodies": ["Plate"], "stock_side": 2, "stock_top": 1}));
    assert_eq!(size(&preview(&mut s, json!({"bodies": ["Plate"], "stock_mode": "from_preceding_setup"}))), [104.0, 64.0, 11.0]);
}

#[test]
fn fixtures_are_left_out_of_the_model_and_a_toolpath_near_one_is_flagged() {
    let (mut s, _) = plate();
    run(&mut s, "solid.box", json!({"length": 10, "width": 20, "height": 15, "corner": [105, 20, 0], "body_name": "Clamp"}));
    let id = run(&mut s, "cam.setup.new", json!({"fixtures": ["Clamp"], "stock_side": 1, "stock_top": 1}))["setup"].as_u64().unwrap();
    // The clamp is not in the stock: the plate's box with the offsets.
    assert_eq!(run(&mut s, "cam.generate", json!({"setup": id}))["stock"]["max"], json!([101.0, 61.0, 11.0]));
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12}));
    let op = &run(&mut s, "cam.generate", json!({"setup": id}))["operations"][0];
    assert!(op["warning"].as_str().is_some_and(|w| w.contains("Clamp")), "{op}");
    run(&mut s, "cam.setup.edit", json!({"setup": id, "fixtures": []}));
    // Without the fixture, the clamp is part of the model again.
    assert_eq!(run(&mut s, "cam.generate", json!({"setup": id}))["stock"]["max"], json!([116.0, 61.0, 16.0]));
}

#[test]
fn a_program_can_cut_in_several_work_offsets() {
    let (mut s, sketch) = plate();
    let id = run(&mut s, "cam.setup.new", json!({"stock_top": 1, "work_offset": 1, "work_offsets": 2}))["setup"].as_u64().unwrap();
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12}));
    run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 5}));
    let g = run(&mut s, "cam.post", json!({"setup": id}))["gcode"].as_str().unwrap().to_string();
    // By operation: the face in G54 then G55, then the holes in G54 then G55.
    let order: Vec<&str> = g.lines().filter(|l| *l == "G54" || *l == "G55").collect();
    assert_eq!(order, ["G54", "G55", "G54", "G55"], "{g}");
    run(&mut s, "cam.setup.edit", json!({"setup": id, "by_operation": false}));
    let g = run(&mut s, "cam.post", json!({"setup": id}))["gcode"].as_str().unwrap().to_string();
    assert_eq!(g.lines().filter(|l| *l == "G54" || *l == "G55").collect::<Vec<_>>(), ["G54", "G55"], "{g}");
    assert!(s.execute("cam.setup.edit", &json!({"setup": id, "work_offset": 6, "work_offsets": 2})).is_err(), "past G59");
}

#[test]
fn heights_set_where_an_operation_starts_and_stops() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_top": 1}));
    let profile = rect_profile(&s, sketch);
    let op = run(
        &mut s,
        "cam.2d.pocket",
        json!({"sketch": sketch, "profiles": [profile], "depth": 3,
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
    // Only the feed height can be disabled.
    assert!(s.execute("cam.operation.edit", &json!({"operation": op, "top_height": {"from": "disabled"}})).is_err());
}

#[test]
fn linking_sets_direction_entry_and_lead_and_the_dialogs_exact_regions_flag_is_accepted() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let profile = rect_profile(&s, sketch);
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [profile], "depth": 3, "exact_regions": true,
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
    let profile = rect_profile(&s, sketch);
    run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [profile], "depth": 3,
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
    // Several depths with a retract between them: after each retract the tool rapids on down
    // to the feed height before feeding, as Fusion's, not from the retract height (20).
    let first = s.doc.cam.setups[0].operations[0].id;
    run(&mut s, "cam.operation.edit", json!({"operation": first, "depth": 6, "step_down": 2, "lead_radius": 2, "vertical_lead_radius": 1}));
    let generated = run(&mut s, "cam.generate", json!({}));
    let op = &generated["operations"][0];
    let points: Vec<[f64; 3]> = serde_json::from_value(op["points"].clone()).unwrap();
    let rapid: Vec<bool> = serde_json::from_value(op["rapid"].clone()).unwrap();
    let downs = points.iter().zip(&rapid).filter(|(p, r)| **r && (p[2] - 2.0).abs() < 1e-6).count();
    assert!(downs >= 3, "a rapid down to the feed height before each of the 3 depths: {downs}");
    assert!(
        s.execute("cam.operation.edit", &json!({"operation": s.doc.cam.setups[0].operations[0].id, "top_height": {"from": "top_height"}})).is_err()
    );
}

#[test]
fn passes_rough_toward_the_wall_finish_at_it_and_link_as_asked() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let profile = rect_profile(&s, sketch);
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [profile], "depth": 4, "step_down": 2,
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

/// The points of operation `id` in the last generate that are under `z`.
fn cut_points(generated: &Value, id: &Value, z: f64) -> Vec<[f64; 3]> {
    let ops = generated["operations"].as_array().unwrap();
    let op = ops.iter().find(|o| o["id"] == *id).unwrap();
    assert_eq!(op["ok"], true, "{op}");
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).filter(|p: &[f64; 3]| p[2] < z).collect()
}

#[test]
fn outlines_picked_on_the_model_are_cut_as_faces_chains_and_silhouettes() {
    let (mut s, _) = plate();
    // The stock is the plate itself: work X and Y are the model's, Z0 its top.
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let reach = |pts: &[[f64; 3]]| {
        let lo = [0, 1].map(|k| pts.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let hi = [0, 1].map(|k| pts.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        (lo, hi)
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;

    // The top face's loop, cut outside with a 6 mm tool: 3 mm off the plate all round.
    let face = run(&mut s, "cam.2d.contour", json!({"chains": [{"chain": "face_contours", "faces": [{"face": [50, 30, 10]}]}], "depth": 2}));
    // One edge of the top, closed: the loop of the top face it bounds.
    let edge = run(&mut s, "cam.2d.contour", json!({"chains": [{"chain": "chain", "edges": [{"edge": [50, 0, 10]}]}], "depth": 2}));
    // The silhouette, cleared inside as a pocket: the plate's outline from above.
    let pocket = run(&mut s, "cam.2d.pocket", json!({"chains": [{"chain": "silhouette"}], "depth": 1}));
    // One edge, open, carried on 5 mm past both ends: the tool runs alongside it.
    let open = run(
        &mut s,
        "cam.2d.contour",
        json!({"chains": [{"chain": "chain", "edges": [{"edge": [50, 0, 10]}], "open": true, "start_extension": 5, "end_extension": 5}], "depth": 1}),
    );
    let generated = run(&mut s, "cam.generate", json!({}));
    for id in [&face["operation"], &edge["operation"]] {
        let (lo, hi) = reach(&cut_points(&generated, id, -0.5));
        assert!(near(lo[0], -3.0) && near(lo[1], -3.0) && near(hi[0], 103.0) && near(hi[1], 63.0), "{lo:?} {hi:?}");
    }
    let (lo, hi) = reach(&cut_points(&generated, &pocket["operation"], -0.5));
    assert!(lo[0] >= 3.0 - 1e-6 && lo[1] >= 3.0 - 1e-6 && hi[0] <= 97.0 + 1e-6 && hi[1] <= 57.0 + 1e-6, "{lo:?} {hi:?}");
    let cut = cut_points(&generated, &open["operation"], -0.5);
    let (lo, hi) = reach(&cut);
    assert!(near(lo[0], -5.0) && near(hi[0], 105.0), "{lo:?} {hi:?}");
    // As Fusion's: the chain runs with the plate on its right, so Left compensation (climbing)
    // keeps the tool 3 mm outside the plate, whichever way the edge was made.
    assert!(cut.iter().all(|p| near(p[1], -3.0)), "the tool runs 3 mm outside the edge: {cut:?}");
    let reversed = run(
        &mut s,
        "cam.2d.contour",
        json!({"chains": [{"chain": "chain", "edges": [{"edge": [50, 0, 10]}], "open": true, "reverse": true}], "depth": 1}),
    );
    let flipped = run(&mut s, "cam.generate", json!({}));
    let inside = cut_points(&flipped, &reversed["operation"], -0.5);
    assert!(!inside.is_empty() && inside.iter().all(|p| near(p[1], 3.0)), "Reverse puts it on the plate's side: {inside:?}");
    // Saved with the design and read back the same.
    let op = s.doc.cam.setups[0].operations.iter().find(|o| serde_json::json!(o.id) == open["operation"]).unwrap();
    let text = serde_json::to_string(op).unwrap();
    assert!(text.contains("\"chain\":\"chain\"") && text.contains("\"open\":true"), "{text}");
    let back: solidcraft_doc::cam::CamOperation = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, op);
    // Edit swaps the chains.
    run(
        &mut s,
        "cam.operation.edit",
        json!({"operation": face["operation"], "chains": [{"chain": "face_contours", "faces": [{"face": [50, 30, 10]}], "side": "always_inside"}]}),
    );
    let generated = run(&mut s, "cam.generate", json!({}));
    let (lo, hi) = reach(&cut_points(&generated, &face["operation"], -0.5));
    assert!(near(lo[0], 3.0) && near(hi[0], 97.0), "inside now: {lo:?} {hi:?}");
}

#[test]
fn bad_chains_are_refused() {
    let (mut s, _) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    for chains in [
        json!([{"chain": "spiral"}]),
        json!([{"chain": "face_contours", "faces": []}]),
        json!([{"chain": "chain", "edges": []}]),
        json!([{"chain": "silhouette", "bodies": ["Nope"]}]),
        json!([{"chain": "face_contours", "faces": [{"face": [50, 30, 10]}], "loops": "some"}]),
        json!([{"chain": "chain", "edges": [{"edge": [50, 0, 10]}], "extension": "far"}]),
        json!([{"chain": "chain", "edges": [{"edge": [50, 0, 10]}], "start_extension": -1}]),
    ] {
        assert!(s.execute("cam.2d.contour", &json!({"chains": chains, "depth": 1})).is_err(), "{chains}");
    }
    // A wall is not flat to the tool: the operation is made, and generating says why.
    run(&mut s, "cam.2d.contour", json!({"chains": [{"chain": "face_contours", "faces": [{"face": [50, 0, 5]}]}], "depth": 1}));
    let generated = run(&mut s, "cam.generate", json!({}));
    let op = &generated["operations"][0];
    assert_eq!(op["ok"], false, "{op}");
    // An open chain clears nothing.
    run(&mut s, "cam.2d.pocket", json!({"chains": [{"chain": "chain", "edges": [{"edge": [50, 0, 10]}], "open": true}], "depth": 1}));
    let generated = run(&mut s, "cam.generate", json!({}));
    assert_eq!(generated["operations"][1]["ok"], false);
}

/// As Fusion's Chain in Closed mode: one edge picked stands for its whole loop, on the top and
/// on the bottom alike.
#[test]
fn one_edge_of_a_closed_chain_picks_its_whole_loop() {
    let (mut s, _) = plate();
    let id = run(&mut s, "cam.setup.new", json!({}))["setup"].clone();
    for at in [[50.0, 0.0, 10.0], [50.0, 0.0, 0.0]] {
        let (body, edge) = {
            let st = s.world_state().unwrap();
            let g: solidcraft_doc::construct::GeoRef = serde_json::from_value(json!({"type": "edge", "at": at})).unwrap();
            let (body, edge) = solidcraft_doc::construct::edge_index_in(&st, &g).unwrap();
            (body.name.clone(), edge)
        };
        let reply = run(&mut s, "cam.chain.loop", json!({"body": body, "edge": edge, "setup": id}));
        let edges = reply["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 4, "{reply}");
        assert_eq!(edges[0]["index"], json!(edge));
        // Every edge of the loop lies at the picked edge's height.
        assert!(edges.iter().all(|e| (e["mid"][2].as_f64().unwrap() - at[2]).abs() < 1e-6), "{reply}");
    }
    // An upright edge is level with nothing: no loop.
    let (body, edge) = {
        let st = s.world_state().unwrap();
        let g: solidcraft_doc::construct::GeoRef = serde_json::from_value(json!({"type": "edge", "at": [0, 0, 5]})).unwrap();
        let (body, edge) = solidcraft_doc::construct::edge_index_in(&st, &g).unwrap();
        (body.name.clone(), edge)
    };
    assert_eq!(run(&mut s, "cam.chain.loop", json!({"body": body, "edge": edge}))["edges"], json!([]));
    assert!(s.execute("cam.chain.loop", &json!({"body": "Nope", "edge": 0})).is_err());
}

#[test]
fn the_chains_preview_shows_each_loop_the_way_the_tool_runs_it() {
    let (mut s, _) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let chains = json!([{"chain": "face_contours", "faces": [{"face": [50, 30, 10]}], "loops": "outer"}]);
    let area = |reply: &Value| {
        let pts = reply["chains"][0]["loops"][0]["points"].as_array().unwrap().clone();
        let p: Vec<[f64; 3]> = pts.iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect();
        p.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() / 2.0
    };
    let climb = run(&mut s, "cam.operation.chains", json!({"kind": "contour", "chains": chains, "depth": 2}));
    assert_eq!(s.doc.cam.setups[0].operations.len(), 0, "a preview keeps nothing");
    assert!(area(&climb) < 0.0, "climbing round an outside runs clockwise: {climb}");
    let dir: [f64; 3] = serde_json::from_value(climb["chains"][0]["loops"][0]["arrow"]["dir"].clone()).unwrap();
    assert!((dir[0].hypot(dir[1]) - 1.0).abs() < 1e-6);
    // The arrow is set off on the tool's side, as Fusion's: outside the plate.
    let arrow = &climb["chains"][0]["loops"][0]["arrow"];
    let (at, out): ([f64; 3], [f64; 3]) =
        (serde_json::from_value(arrow["at"].clone()).unwrap(), serde_json::from_value(arrow["out"].clone()).unwrap());
    let off = [at[0] + out[0] * 2.0, at[1] + out[1] * 2.0];
    assert!(off[0] < 0.0 || off[0] > 100.0 || off[1] < 0.0 || off[1] > 60.0, "outside the plate: {arrow}");
    let conventional = run(&mut s, "cam.operation.chains", json!({"kind": "contour", "chains": chains, "depth": 2, "direction": "conventional"}));
    assert!(area(&conventional) > 0.0);
    // No chains, no loops; a face operation has none.
    assert_eq!(run(&mut s, "cam.operation.chains", json!({"kind": "face"}))["chains"], json!([]));
}

#[test]
fn the_heights_preview_places_each_height_over_the_stock_without_keeping_anything() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let before = s.doc.cam.setups[0].operations.len();
    let reply = run(
        &mut s,
        "cam.operation.heights",
        json!({"kind": "contour", "sketch": sketch, "depth": 4, "retract_height": {"from": "stock_top", "offset": 5}}),
    );
    assert_eq!(s.doc.cam.setups[0].operations.len(), before, "a preview keeps nothing");
    let z = |name: &str| reply["heights"].as_array().unwrap().iter().find(|h| h["name"] == name).unwrap()["z"].as_f64().unwrap();
    assert!((z("retract") - 5.0).abs() < 1e-9);
    assert!((z("top")).abs() < 1e-9);
    assert!((z("bottom") + 4.0).abs() < 1e-9);
    assert!(z("clearance") >= z("retract"));
    let corners = reply["heights"][0]["corners"].as_array().unwrap();
    assert_eq!(corners.len(), 4);
    // An edit's heights, as the edit would leave them.
    let op = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}))["operation"].clone();
    let edited = run(&mut s, "cam.operation.heights", json!({"operation": op, "depth": 3}));
    assert!(edited["heights"].as_array().unwrap().iter().any(|h| h["name"] == "bottom" && (h["z"].as_f64().unwrap() + 3.0).abs() < 1e-9));
    assert!(s.execute("cam.operation.heights", &json!({})).is_err());
    assert!(s.execute("cam.operation.heights", &json!({"kind": "no_such_strategy"})).is_err());
    assert!(s.execute("cam.2d.contour", &json!({"kind": "contour", "sketch": sketch})).is_err(), "kind is the preview's alone");
}

#[test]
fn the_rest_of_the_passes_tab_sets_depths_floor_stock_and_slower_corners() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let rect = rect_profile(&s, sketch);
    let levels = |s: &mut Session, op: &Value| -> Vec<f64> {
        let g = run(s, "cam.generate", json!({}));
        let mut z: Vec<f64> = cut_points(&g, op, -0.01).iter().map(|p| (p[2] * 1e6).round() / 1e6).collect();
        z.sort_by(|a, b| b.total_cmp(a));
        z.dedup();
        z
    };
    // Even step downs: 7 mm in passes of at most 3 is three of 7/3.
    let op = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [rect], "depth": 7, "step_down": 3}))["operation"].clone();
    assert_eq!(levels(&mut s, &op).len(), 3);
    // Uneven: 3, 6, then 7.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "more_passes": {"uneven_step_downs": true}}));
    assert_eq!(levels(&mut s, &op), [-3.0, -6.0, -7.0]);
    // Two finishing step downs of 0.5 at the bottom.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "finishing_step_down": 0.5, "more_passes": {"finishing_step_downs": 2}}));
    let z = levels(&mut s, &op);
    assert!(z.ends_with(&[-6.5, -7.0]), "{z:?}");
    // Axial stock leaves the floor 0.25 up.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "finishing_step_down": 0, "more_passes": {"axial_stock": 0.25}}));
    assert!((levels(&mut s, &op).last().copied().unwrap_or(0.0) + 6.75).abs() < 1e-6);
    // Feed optimization slows some of the cut: the 6 mm tool rounds the rectangle's corners
    // with arcs of its 3 mm radius, tangent to the sides (no sharp turn), so they are slowed as
    // arcs tighter than the radius asked (4 mm; at 1 mm nothing on this path would be).
    run(
        &mut s,
        "cam.operation.edit",
        json!({"operation": op, "more_passes": {"feed_optimization": {"max_angle": 25, "radius": 4, "distance": 2, "feed": 50, "inner_only": false}}}),
    );
    let posted = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    let feeds: std::collections::BTreeSet<&str> = posted.split_whitespace().filter(|w| w.starts_with('F')).collect();
    assert!(posted.contains("F50"), "the slower feed is written: {feeds:?}");
    for bad in [
        json!({"spiral": true}),
        json!({"wall_taper": 95}),
        json!({"axial_stock": -1}),
        json!({"feed_optimization": {"max_angle": 25, "radius": 1, "distance": 2, "feed": 0}}),
    ] {
        assert!(s.execute("cam.operation.edit", &json!({"operation": op, "more_passes": bad})).is_err(), "{bad}");
    }
}

#[test]
fn linking_sweeps_the_lead_keeps_rapids_as_asked_and_holds_positions() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let rect = rect_profile(&s, sketch);
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [rect], "depth": 2, "lead_in": true, "lead_radius": 2, "lead_sweep": 45, "lead_perpendicular": true}),
    )["operation"]
        .clone();
    let saved = s.doc.cam.setups[0].operations.iter().find(|o| json!(o.id) == op).unwrap().linking.lead.unwrap();
    assert_eq!((saved.sweep, saved.perpendicular), (Some(45.0), true));
    // Always high feed: no rapid is left after the first.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "high_feed_mode": "always_high_feed"}));
    let g = run(&mut s, "cam.generate", json!({}));
    let rapids = g["operations"][0]["rapid"].as_array().unwrap().iter().skip(1).filter(|r| r.as_bool() == Some(true)).count();
    assert_eq!(rapids, 0);
    run(&mut s, "cam.operation.edit", json!({"operation": op, "high_feed_mode": "preserve_rapid", "allow_rapid_retract": false}));
    assert!(s.doc.cam.setups[0].operations[0].linking.no_rapid_retract);
    // Positions are kept as references.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "lead_in_positions": [{"point": [10, 10, 10]}]}));
    assert_eq!(s.doc.cam.setups[0].operations[0].positions.lead_in.len(), 1);
    // ...and the cut starts at the outline's point nearest the preferred lead-in position.
    let first_cut = |s: &mut Session, at: [f64; 3]| -> [f64; 3] {
        run(s, "cam.operation.edit", json!({"operation": op, "lead_in_positions": [{"point": at}], "lead_in": false}));
        let g = run(s, "cam.generate", json!({}));
        let pts: Vec<[f64; 3]> = serde_json::from_value(g["operations"][0]["points"].clone()).unwrap();
        let low = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        *pts.iter().find(|p| p[2] <= low + 1e-6).unwrap()
    };
    let a = first_cut(&mut s, [-1000.0, -1000.0, 0.0]);
    let b = first_cut(&mut s, [1000.0, 1000.0, 0.0]);
    assert!(a[0] < b[0] && a[1] < b[1], "{a:?} {b:?}");
    for bad in [json!({"lead_sweep": 0}), json!({"lead_sweep": 270}), json!({"high_feed_mode": "warp"})] {
        let mut p = bad.clone();
        p["operation"] = op.clone();
        p["lead_in"] = json!(true);
        assert!(s.execute("cam.operation.edit", &p).is_err(), "{bad}");
    }
}

#[test]
fn a_setup_or_operation_is_duplicated_with_new_ids_and_a_numbered_name() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let op = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}))["operation"].clone();
    let copy = run(&mut s, "cam.operation.duplicate", json!({"operation": op}))["operation"].clone();
    let ops = &s.doc.cam.setups[0].operations;
    assert_eq!(ops.len(), 2);
    assert_ne!(copy, op);
    assert_eq!(ops[1].name, format!("{} (2)", ops[0].name));
    let setup = run(&mut s, "cam.setup.duplicate", json!({}))["setup"].clone();
    assert_eq!(s.doc.cam.setups.len(), 2);
    let new = s.doc.cam.setups.iter().find(|x| json!(x.id) == setup).unwrap();
    assert_eq!(new.operations.len(), 2);
    assert!(new.operations.iter().all(|o| s.doc.cam.setups[0].operations.iter().all(|p| p.id != o.id)));
    assert!(s.execute("cam.operation.duplicate", &json!({"operation": 999_999})).is_err());
}

#[test]
fn simulate_gives_each_move_its_time_and_the_stock_box() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}));
    let sim = run(&mut s, "cam.simulate", json!({}));
    let op = &sim["operations"][0];
    assert_eq!(op["ok"], true, "{op}");
    let times: Vec<f64> = serde_json::from_value(op["times"].clone()).unwrap();
    assert_eq!(times.len(), op["moves"].as_array().unwrap().len());
    assert!(times.windows(2).all(|w| w[1] >= w[0]), "times only grow");
    assert!((times.last().copied().unwrap() - sim["seconds"].as_f64().unwrap()).abs() < 1e-9);
    let time = run(&mut s, "cam.machining_time", json!({}))["seconds"].as_f64().unwrap();
    assert!((time - sim["seconds"].as_f64().unwrap()).abs() < 1e-6, "simulate and machining time agree");
    assert!(op["tool"]["diameter"].as_f64().unwrap() > 0.0);
    let min: [f64; 3] = serde_json::from_value(sim["stock"]["min"].clone()).unwrap();
    let max: [f64; 3] = serde_json::from_value(sim["stock"]["max"].clone()).unwrap();
    assert!((0..3).all(|k| max[k] > min[k]));
}

#[test]
fn simulate_plays_a_setups_operations_or_only_one() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}));
    let b = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 3}))["operation"].clone();
    assert_eq!(run(&mut s, "cam.simulate", json!({}))["operations"].as_array().unwrap().len(), 2);
    let one = run(&mut s, "cam.simulate", json!({"operation": b}));
    let ops = one["operations"].as_array().unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["id"], b);
    assert!(s.execute("cam.simulate", &json!({"operation": 999_999})).is_err());
}

#[test]
fn post_takes_the_nc_program_windows_choices_for_one_run() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let a = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}))["operation"].clone();
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 3}));
    let both = run(&mut s, "cam.post", json!({}))["lines"].as_u64().unwrap();
    let one = run(
        &mut s,
        "cam.post",
        json!({"operations": [a], "settings": {"units": "inches", "line_numbers": true}, "program": "2002", "comment": "Plate"}),
    );
    let gcode = one["gcode"].as_str().unwrap();
    assert!(one["lines"].as_u64().unwrap() < both, "one operation posts fewer lines");
    assert!(gcode.contains("G20"), "inches for this run");
    assert!(gcode.contains("2002 Plate"));
    assert!(gcode.lines().any(|l| l.starts_with('N')), "line numbers for this run");
    assert_eq!(s.doc.cam.setups[0].post.units, solidcraft_cam::Units::Millimetres, "the setup keeps its own");
    assert!(s.execute("cam.post", &json!({"settings": {"arc_tolerance": 0}})).is_err());
    assert!(s.execute("cam.post", &json!({"settings": 3})).is_err());
}

#[test]
fn a_setup_keeps_the_nc_program_windows_settings_and_techno_parks_at_the_end() {
    let (mut s, sketch) = plate();
    let setup = run(&mut s, "cam.setup.new", json!({}))["setup"].clone();
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 2}));
    let park = json!({"park_at_end": true, "park_machine_coordinates": true, "park": [520.7, 2489.2, 0]});
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "dialect": "techno_hds", "post_settings": {"units": "inches", "techno": park}}));
    let kept = &s.doc.cam.setups[0].post;
    assert_eq!(kept.units, solidcraft_cam::Units::Inches);
    assert!(kept.techno.park_at_end);
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(gcode.ends_with("G79 Z0\n(UAO,1)\nG0 X20.5 Y98\nM30\n%\n"), "{gcode}");
    // Another post ignores it.
    let grbl = run(&mut s, "cam.post", json!({"dialect": "grbl"}))["gcode"].as_str().unwrap().to_string();
    assert!(!grbl.contains("X20.5 Y98"), "{grbl}");
    assert!(s.execute("cam.setup.edit", &json!({"setup": setup, "post_settings": {"techno": {"park": [1e9, 0, 0]}}})).is_err());
}

#[test]
fn no_finishing_stepdowns_cuts_even_depths_to_the_bottom_whatever_the_finishing_stepdown() {
    // Fusion's Finishing Stepdowns 0 with a Finishing Stepdown of 0.2 mm set: no thin last
    // depth, the step downs even all the way to the bottom.
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({}));
    let profile = rect_profile(&s, sketch);
    let op = run(
        &mut s,
        "cam.2d.contour",
        json!({"sketch": sketch, "profiles": [profile], "depth": 9, "step_down": 3, "finish_feed": 500,
               "finishing_step_down": 0.2, "more_passes": {"finishing_step_downs": 0}}),
    )["operation"]
        .clone();
    let depths = |s: &mut Session| -> Vec<i64> {
        let g = run(s, "cam.generate", json!({}));
        let o = g["operations"].as_array().unwrap().iter().find(|x| x["id"] == op).unwrap().clone();
        let points: Vec<[f64; 3]> = serde_json::from_value(o["points"].clone()).unwrap();
        let mut zs: Vec<i64> = points.iter().map(|p| (p[2] * 1000.0).round() as i64).filter(|z| *z < 0).collect();
        zs.sort_unstable();
        zs.dedup();
        zs
    };
    assert_eq!(depths(&mut s), vec![-9000, -6000, -3000]);
    // One finishing step down: the last 0.2 mm on its own.
    run(&mut s, "cam.operation.edit", json!({"operation": op, "more_passes": {"finishing_step_downs": 1}}));
    assert!(depths(&mut s).contains(&-8800), "{:?}", depths(&mut s));
}

#[test]
fn multiple_depths_off_cuts_the_whole_depth_in_one_pass() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    // Flutes shorter than the depth: still one pass when Multiple Depths is off.
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "depth": 4, "flute_length": 2, "multiple_depths": false}));
    let g = run(&mut s, "cam.generate", json!({}));
    let pts: Vec<[f64; 3]> = serde_json::from_value(g["operations"][0]["points"].clone()).unwrap();
    let mut levels: Vec<i64> = pts.iter().filter(|p| p[2] < -0.5).map(|p| (p[2] * 1000.0).round() as i64).collect();
    levels.sort_unstable();
    levels.dedup();
    assert_eq!(levels, vec![-4000], "ok {} error {} moves {}", g["operations"][0]["ok"], g["operations"][0]["error"], g["operations"][0]["moves"]);
    // Cut as asked, with a warning that the one pass is deeper than the flutes.
    let warning = g["operations"][0]["warning"].as_str().unwrap_or_default();
    assert!(warning.contains("deeper than the tool's flutes"), "{}", g["operations"][0]);
    // With Multiple Depths on, each step is held to the flutes: no warning.
    let op = g["operations"][0]["id"].clone();
    run(&mut s, "cam.operation.edit", json!({"operation": op, "step_down": 2}));
    let g = run(&mut s, "cam.generate", json!({}));
    assert!(g["operations"][0]["warning"].is_null(), "{}", g["operations"][0]);
}

/// The points of the operation `name` that `cam.generate` gave, in work millimetres.
fn points_of(generated: &Value, name: &str) -> Vec<[f64; 3]> {
    let op = generated["operations"].as_array().unwrap().iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("no {name}"));
    assert_eq!(op["ok"], true, "{op}");
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

#[test]
fn bore_circular_and_thread_work_at_each_circle_by_its_own_diameter() {
    // The plate's 6 mm circles at (80, 15) and (80, 45); the stock's top 1 mm over the plate.
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1}));
    run(&mut s, "cam.2d.bore", json!({"sketch": sketch, "depth": 6, "tool_diameter": 3, "pitch": 1}));
    run(&mut s, "cam.2d.circular", json!({"sketch": sketch, "depth": 4, "tool_diameter": 2, "step_down": 2}));
    run(&mut s, "cam.2d.thread", json!({"sketch": sketch, "depth": 5, "tool_diameter": 3, "pitch": 1}));
    let names: Vec<String> = s.doc.cam.setups[0].operations.iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, ["Bore1", "Circular1", "Thread1"]);
    let g = run(&mut s, "cam.generate", json!({}));
    // Every cut below the top stays on or inside each hole's wall less the tool's radius.
    for (name, reach) in [("Bore1", 1.5), ("Circular1", 2.0), ("Thread1", 1.5)] {
        let cut: Vec<[f64; 3]> = points_of(&g, name).into_iter().filter(|p| p[2] < -1e-6).collect();
        assert!(!cut.is_empty(), "{name}");
        for p in &cut {
            let d = [(80.0, 15.0), (80.0, 45.0)].iter().map(|c| (p[0] - c.0).hypot(p[1] - c.1)).fold(f64::INFINITY, f64::min);
            assert!(d <= reach + 1e-6, "{name}: {p:?} is {d} from a hole's center");
        }
        // And some reach the wall.
        assert!(cut.iter().any(|p| [(80.0, 15.0), (80.0, 45.0)].iter().any(|c| ((p[0] - c.0).hypot(p[1] - c.1) - reach).abs() < 1e-6)), "{name}");
    }
    // The bore goes 6 mm down, the thread's 5 mm in whole pitches.
    let deepest = |name: &str| points_of(&g, name).iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!((deepest("Bore1") + 6.0).abs() < 1e-6);
    assert!((deepest("Thread1") + 5.0).abs() < 1e-6);
    // A tool that does not fit the hole is refused with the operation's name.
    let thread = s.doc.cam.setups[0].operations[2].id;
    run(&mut s, "cam.operation.edit", json!({"operation": thread, "tool_diameter": 5.5}));
    let g = run(&mut s, "cam.generate", json!({}));
    let op = g["operations"].as_array().unwrap().iter().find(|o| o["name"] == "Thread1").unwrap();
    assert_eq!(op["ok"], false);
    assert!(op["error"].as_str().unwrap().contains("Thread1"), "{op}");
    // Options a kind does not have are refused.
    let bore = s.doc.cam.setups[0].operations[0].id;
    assert!(s.execute("cam.operation.edit", &json!({"operation": bore, "boss": true})).is_err());
    assert!(s.execute("cam.operation.edit", &json!({"operation": bore, "external": true})).is_err());
}

#[test]
fn a_tap_posts_as_its_canned_cycle_and_a_left_hand_tap_turns_the_spindle_backwards() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"dialect": "linuxcnc", "post_settings": {"canned_cycles": true}}));
    run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 8, "cycle": "tap", "pitch": 1, "rpm": 300}));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    // The feed is the speed times the pitch.
    assert!(gcode.contains(" G84 ") && gcode.contains(" F300\n"), "{gcode}");
    let drill = s.doc.cam.setups[0].operations[0].id;
    run(&mut s, "cam.operation.edit", json!({"operation": drill, "left_hand": true, "cycle": "tap"}));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(gcode.contains(" G74 ") && gcode.contains("S300 M4"), "{gcode}");
    // Canned cycles off: tapping cannot be written as moves, so the post says why.
    let setup = s.doc.cam.setups[0].id;
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "post_settings": {"canned_cycles": false}}));
    let e = s.execute("cam.post", &json!({})).unwrap_err().to_string();
    assert!(e.contains("canned cycles"), "{e}");
    // A spot drill's dwell, written out on grbl, which has no cycles.
    run(&mut s, "cam.operation.edit", json!({"operation": drill, "cycle": "dwell", "dwell": 0.5}));
    let gcode = run(&mut s, "cam.post", json!({"dialect": "grbl"}))["gcode"].as_str().unwrap().to_string();
    assert!(gcode.contains("\nG4 P0.5\n"), "{gcode}");
    // Chip breaking: G73 where the controller has it.
    run(&mut s, "cam.operation.edit", json!({"operation": drill, "cycle": "chip_break", "step_down": 2}));
    run(&mut s, "cam.setup.edit", json!({"setup": setup, "post_settings": {"canned_cycles": true}}));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(gcode.contains(" G73 ") && gcode.contains(" Q2 "), "{gcode}");
}

#[test]
fn slot_trace_engrave_and_chamfer_cut_a_sketchs_outlines() {
    let (mut s, sketch) = plate();
    // A second sketch on the top: a slot from (10, 50) to (40, 50), 8 mm wide.
    let slots = run(&mut s, "sketch.create", json!({"plane": "XY", "offset": 10, "name": "Slots"}))["sketch"].as_u64().unwrap();
    run(&mut s, "sketch.slot.center_to_center", json!({"p0": [10, 50], "p1": [40, 50], "width": 8}));
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    run(&mut s, "cam.2d.slot", json!({"sketch": slots, "depth": 3, "tool_diameter": 8}));
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.trace", json!({"sketch": sketch, "profiles": [profile], "depth": 1, "tool_diameter": 2, "side": "left"}));
    run(&mut s, "cam.2d.engrave", json!({"sketch": sketch, "profiles": [profile]}));
    run(&mut s, "cam.2d.chamfer", json!({"sketch": sketch, "profiles": [profile], "side": "inside", "width": 1, "tip_offset": 0.5}));
    let ops = &s.doc.cam.setups[0].operations;
    assert_eq!(ops.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Slot1", "Trace1", "Engrave1", "2D Chamfer1"]);
    // Engraving and chamfers take a 90 degree V-bit.
    assert_eq!(ops[2].tool.shape, solidcraft_doc::cam::CamToolShape::VBit);
    assert_eq!(ops[3].tool.shape, solidcraft_doc::cam::CamToolShape::VBit);
    let g = run(&mut s, "cam.generate", json!({}));
    // The slot: down its middle, y 50, from x 10 to 40.
    let cut: Vec<[f64; 3]> = points_of(&g, "Slot1").into_iter().filter(|p| p[2] < -1e-6).collect();
    assert!(cut.iter().all(|p| (p[1] - 50.0).abs() < 1e-6 && p[0] > 10.0 - 1e-6 && p[0] < 40.0 + 1e-6), "{cut:?}");
    assert!(cut.iter().any(|p| (p[2] + 3.0).abs() < 1e-6));
    // The trace on the left of the rectangle as the sketch runs it, a tool radius away; the
    // engraving on it, 0.5 mm deep.
    let floor = |name: &str, z: f64| -> Vec<[f64; 3]> { points_of(&g, name).into_iter().filter(|p| (p[2] - z).abs() < 1e-6).collect() };
    let traced = floor("Trace1", -1.0);
    assert!(!traced.is_empty());
    let off = |p: &[f64; 3]| {
        let dx = (20.0 - p[0]).max(p[0] - 60.0).max(0.0);
        let dy = (20.0 - p[1]).max(p[1] - 40.0).max(0.0);
        let inside = dx == 0.0 && dy == 0.0;
        if inside { -(p[0] - 20.0).min(60.0 - p[0]).min(p[1] - 20.0).min(40.0 - p[1]) } else { dx.hypot(dy) }
    };
    assert!(traced.iter().all(|p| (off(p).abs() - 1.0).abs() < 1e-6), "{traced:?}");
    assert!(floor("Engrave1", -0.5).iter().all(|p| off(p).abs() < 1e-6));
    // The chamfer: a 90 degree point 1.5 mm down, 0.5 mm inside the edge.
    let chamfer = floor("2D Chamfer1", -1.5);
    assert!(!chamfer.is_empty());
    assert!(chamfer.iter().all(|p| (off(p) + 0.5).abs() < 1e-6), "{chamfer:?}");
}

#[test]
fn a_setup_sheet_lists_the_stock_tools_and_operations() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"name": "Plate <top>", "stock_side": 0, "stock_top": 1}));
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 4}));
    run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 10}));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.html");
    let sheet = run(&mut s, "cam.setup_sheet", json!({"path": path.to_string_lossy()}));
    assert_eq!((sheet["tools"].as_u64(), sheet["operations"].as_u64()), (Some(2), Some(2)));
    assert!(sheet["seconds"].as_f64().unwrap() > 0.0);
    let html = sheet["html"].as_str().unwrap();
    // The name is escaped; the stock is the plate's 100 x 60 and 11 mm.
    assert!(html.contains("<h1>Plate &lt;top&gt;</h1>"), "{html}");
    assert!(html.contains("<td>100 mm</td><td>60 mm</td><td>11 mm</td>"), "{html}");
    assert!(html.contains("2D Pocket1") && html.contains("Drill1"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), html);
}

#[test]
fn hole_selection_finds_the_models_holes_and_drills_every_one_of_a_size() {
    let (mut s, _) = plate();
    // Two 4 mm holes 5 mm deep and one 8 mm hole through the 10 mm plate.
    run(&mut s, "solid.hole", json!({"position": [60, 10, 10], "diameter": 4, "depth": 5}));
    run(&mut s, "solid.hole", json!({"position": [60, 50, 10], "diameter": 4, "depth": 5}));
    run(&mut s, "solid.hole", json!({"position": [10, 30, 10], "diameter": 8, "depth": 10}));
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let found = run(&mut s, "cam.holes", json!({}));
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{found}");
    assert!((groups[0]["diameter"].as_f64().unwrap() - 4.0).abs() < 1e-6 && groups[0]["count"] == 2, "{found}");
    assert!((groups[0]["deepest"].as_f64().unwrap() - 5.0).abs() < 1e-3, "{found}");
    assert!((groups[1]["diameter"].as_f64().unwrap() - 8.0).abs() < 1e-6 && groups[1]["count"] == 1, "{found}");
    let through: Vec<bool> = found["holes"].as_array().unwrap().iter().map(|h| h["through"].as_bool().unwrap()).collect();
    assert_eq!(through.iter().filter(|t| **t).count(), 1, "{found}");
    // Drill every 4 mm hole: as deep as they go, at their centres.
    run(&mut s, "cam.drill", json!({"hole_diameter": 4, "tool_diameter": 4}));
    let op = &s.doc.cam.setups[0].operations[0];
    assert!(
        matches!(op.kind, solidcraft_doc::cam::CamOperationKind::Drill { hole_diameter: Some(d), depth, .. } if (d - 4.0).abs() < 1e-9 && (depth - 5.0).abs() < 1e-3)
    );
    let g = run(&mut s, "cam.generate", json!({}));
    let bottoms: Vec<[f64; 3]> = points_of(&g, "Drill1").into_iter().filter(|p| p[2] < -4.9).collect();
    assert!(bottoms.iter().any(|p| (p[0] - 60.0).abs() < 1e-6 && (p[1] - 10.0).abs() < 1e-6), "{bottoms:?}");
    assert!(bottoms.iter().any(|p| (p[0] - 60.0).abs() < 1e-6 && (p[1] - 50.0).abs() < 1e-6), "{bottoms:?}");
    assert!(bottoms.iter().all(|p| (p[0] - 60.0).abs() < 1e-6));
    // A through hole: past its bottom by the drill's point.
    run(&mut s, "cam.drill", json!({"hole_diameter": 8, "tool_diameter": 8}));
    let op = &s.doc.cam.setups[0].operations[1];
    assert!(matches!(op.kind, solidcraft_doc::cam::CamOperationKind::Drill { depth, .. } if (depth - 12.4).abs() < 1e-3), "{:?}", op.kind);
    // No hole of that size: refused.
    assert!(s.execute("cam.drill", &json!({"hole_diameter": 5})).is_err());
}

#[test]
fn hole_recognition_makes_a_drill_for_each_size_of_hole() {
    let (mut s, _) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    // No holes yet: refused, nothing made.
    assert!(s.execute("cam.drill.recognize", &json!({})).is_err());
    assert!(s.doc.cam.setups[0].operations.is_empty());
    run(&mut s, "solid.hole", json!({"position": [60, 10, 10], "diameter": 4, "depth": 5}));
    run(&mut s, "solid.hole", json!({"position": [60, 50, 10], "diameter": 4, "depth": 5}));
    run(&mut s, "solid.hole", json!({"position": [10, 30, 10], "diameter": 8, "depth": 10}));
    let made = run(&mut s, "cam.drill.recognize", json!({}));
    let ops = made["operations"].as_array().unwrap();
    assert_eq!(ops.len(), 2, "{made}");
    assert_eq!(ops[0]["count"], 2, "{made}");
    let kinds: Vec<_> = s.doc.cam.setups[0].operations.iter().map(|o| (o.tool.diameter, o.kind.clone())).collect();
    assert!(
        matches!(kinds[0], (d, solidcraft_doc::cam::CamOperationKind::Drill { hole_diameter: Some(h), .. }) if (d - 4.0).abs() < 1e-9 && (h - 4.0).abs() < 1e-9)
    );
    assert!(
        matches!(kinds[1], (d, solidcraft_doc::cam::CamOperationKind::Drill { hole_diameter: Some(h), .. }) if (d - 8.0).abs() < 1e-9 && (h - 8.0).abs() < 1e-9)
    );
    assert!(run(&mut s, "cam.generate", json!({}))["operations"].as_array().unwrap().iter().all(|o| o["ok"] == true));
}

#[test]
fn a_pattern_posts_its_operations_again_at_each_copy() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1, "dialect": "grbl"}));
    let drill = run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 3}))["operation"].as_u64().unwrap();
    let made = run(&mut s, "cam.pattern.new", json!({"operations": [drill], "count": 3, "spacing": 5}));
    assert_eq!(made["copies"], 3, "{made}");
    assert_eq!(s.doc.cam.setups[0].patterns[0].name, "Pattern1");
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    for x in ["X80", "X85", "X90"] {
        assert!(gcode.contains(x), "no {x} in\n{gcode}");
    }
    // An operation of another setup, or one in a pattern already: refused.
    assert!(s.execute("cam.pattern.new", &json!({"operations": [drill], "count": 2, "spacing": 5})).is_err());
    assert!(s.execute("cam.pattern.new", &json!({"operations": [987_654], "count": 2, "spacing": 5})).is_err());
    assert!(s.execute("cam.pattern.new", &json!({"operations": [drill], "count": 2, "spacing": 5, "kind": "ring"})).is_err());
    run(&mut s, "cam.pattern.delete", json!({"index": 0}));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(!gcode.contains("X85"));
    assert!(s.execute("cam.pattern.delete", &json!({"index": 0})).is_err());
}

#[test]
fn manual_nc_is_written_before_its_operation_and_refused_where_the_control_would_not_run_it() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1, "dialect": "linuxcnc"}));
    run(&mut s, "cam.2d.face", json!({"tool_diameter": 12}));
    let drill = run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 3}))["operation"].as_u64().unwrap();
    run(&mut s, "cam.manual_nc", json!({"code": "M0\n\n(TURN THE PART OVER)", "before": drill, "name": "Flip"}));
    let block = &s.doc.cam.setups[0].manual[0];
    assert_eq!((block.name.as_str(), block.before, block.lines.len()), ("Flip", Some(drill), 2));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    let begin = gcode.find("MANUAL CODE BEGIN").unwrap_or_else(|| panic!("no manual block in\n{gcode}"));
    let stop = gcode[begin..].find("M0").map(|k| k + begin).unwrap();
    let drilled = gcode.find("Drill1").unwrap();
    assert!(gcode.find("Face1").unwrap() < begin && stop < drilled, "{gcode}");
    // The program's end, or no code: refused.
    assert!(s.execute("cam.manual_nc", &json!({"code": "M30"})).is_err());
    assert!(s.execute("cam.manual_nc", &json!({"code": "  \n "})).is_err());
    // At the end when it names no operation.
    run(&mut s, "cam.manual_nc", json!({"code": "M5"}));
    assert_eq!(s.doc.cam.setups[0].manual[1].name, "Manual NC2");
    run(&mut s, "cam.manual_nc.delete", json!({"index": 0}));
    let gcode = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert!(gcode.find("MANUAL CODE BEGIN").unwrap() > gcode.find("Drill1").unwrap());
}

#[test]
fn sort_by_tool_saves_a_tool_change_without_moving_past_what_an_operation_needs() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1, "dialect": "grbl"}));
    let profile = rect_profile(&s, sketch);
    let a = run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [profile], "side": "inside", "depth": 2, "tool_diameter": 3}))
        ["operation"]
        .as_u64()
        .unwrap();
    let b = run(&mut s, "cam.drill", json!({"sketch": sketch, "depth": 3}))["operation"].as_u64().unwrap();
    let c =
        run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 2, "tool_diameter": 3}))["operation"].as_u64().unwrap();
    let ops = &s.doc.cam.setups[0].operations;
    assert_eq!(ops[0].tool.number, ops[2].tool.number);
    // A stop before the pocket keeps it where it is.
    run(&mut s, "cam.manual_nc", json!({"code": "M0", "before": c}));
    let kept = run(&mut s, "cam.sort_by_tool", json!({}));
    assert_eq!(kept["order"], json!([a, b, c]), "{kept}");
    run(&mut s, "cam.manual_nc.delete", json!({"index": 0}));
    // The pocket and the contour share a tool and the drill cuts elsewhere: the pocket moves up.
    let sorted = run(&mut s, "cam.sort_by_tool", json!({}));
    assert_eq!(sorted["order"], json!([a, c, b]), "{sorted}");
    assert!(sorted["tool_changes"].as_u64() < sorted["tool_changes_before"].as_u64(), "{sorted}");
    assert_eq!(s.doc.cam.setups[0].operations.iter().map(|o| o.id).collect::<Vec<_>>(), [a, c, b]);
}

#[test]
fn a_tool_keeps_its_presets_and_its_holder_is_checked() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    let tool = json!({"number": 30, "diameter": 6, "flute_length": 3, "spindle_rpm": 12000, "feed": 1000, "plunge_feed": 300,
        "length_below_holder": 3, "holder": {"name": "ER20", "diameter": 32, "length": 40},
        "presets": [{"name": "Aluminium", "spindle_rpm": 18000, "feed": 2400, "plunge_feed": 600, "coolant": "mist"}]});
    run(&mut s, "cam.tool.put", json!({"tool": tool}));
    let kept = s.doc.cam.tool(30).unwrap();
    assert_eq!(kept.extra.presets.len(), 1);
    assert_eq!(kept.extra.presets[0].feed, 2400.0);
    assert_eq!(kept.extra.holder.as_ref().map(|h| h.diameter), Some(32.0));
    // A preset without a name or with a feed of zero is refused.
    let mut bad = tool.clone();
    bad["number"] = json!(31);
    bad["presets"][0]["feed"] = json!(0);
    assert!(s.execute("cam.tool.put", &json!({"tool": bad})).is_err());
    let mut bad = tool.clone();
    bad["number"] = json!(32);
    bad["holder"]["diameter"] = json!(-1);
    assert!(s.execute("cam.tool.put", &json!({"tool": bad})).is_err());
    // 4 mm deep with the tool (3 mm of flutes) 3 mm out of a holder wider than it: the holder
    // would run into the stock.
    let profile = rect_profile(&s, sketch);
    run(&mut s, "cam.2d.contour", json!({"sketch": sketch, "profiles": [profile], "depth": 4, "library_tool": 30, "step_down": 1}));
    let g = run(&mut s, "cam.generate", json!({}));
    // A cut deeper than the tool sticks out is refused, naming the holder.
    let error = g["operations"][0]["error"].as_str().unwrap_or_default();
    assert!(error.contains("holder"), "{g}");
}

/// The cutting points of an operation in `cam.generate`'s reply (setup work mm).
fn op_points(generated: &Value, id: &Value) -> Vec<[f64; 3]> {
    let ops = generated["operations"].as_array().unwrap();
    let op = ops.iter().find(|o| o["id"] == *id).unwrap();
    assert_eq!(op["ok"], true, "{op}");
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

#[test]
fn an_operation_s_own_tool_orientation_is_kept_and_cut_in_its_frame() {
    let (mut s, sketch) = plate();
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 1, "dialect": "grbl"}));
    let profile = rect_profile(&s, sketch);
    let plain = run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 4, "step_down": 2}));
    // The same pocket with its origin on the design's origin and the setup's axes: the same
    // cut, given back in the setup's work coordinates.
    let own = json!({"orientation": "setup", "origin": "model_origin"});
    let moved = run(&mut s, "cam.2d.pocket", json!({"sketch": sketch, "profiles": [profile], "depth": 4, "step_down": 2, "tool_orientation": own}));
    let kept = s.doc.cam.setups[0].operations.iter().find(|o| o.id == moved["operation"].as_u64().unwrap()).unwrap();
    assert_eq!(kept.tool_orientation.as_ref().map(|t| t.origin), Some(solidcraft_doc::cam::ToolOriginMode::ModelOrigin));
    let generated = run(&mut s, "cam.generate", json!({}));
    let (a, b) = (op_points(&generated, &plain["operation"]), op_points(&generated, &moved["operation"]));
    assert_eq!(a.len(), b.len());
    for (p, q) in a.iter().zip(&b) {
        assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-9), "{p:?} {q:?}");
    }
    // The setup's own axes and origin again: nothing kept.
    run(&mut s, "cam.operation.edit", json!({"operation": moved["operation"], "tool_orientation": {"enabled": false}}));
    assert!(s.doc.cam.setups[0].operations.iter().all(|o| o.tool_orientation.is_none()));
    let bad = json!({"operation": moved["operation"], "tool_orientation": {"orientation": "sideways"}});
    assert!(s.execute("cam.operation.edit", &bad).is_err());
    let no_point = json!({"operation": moved["operation"], "tool_orientation": {"origin": "point"}});
    assert!(s.execute("cam.operation.edit", &no_point).is_err());
}

#[test]
fn a_tool_tilted_to_a_side_face_cuts_into_it_and_is_not_posted_for_three_axes() {
    let (mut s, _) = plate();
    // A 10 x 4 rectangle on the plate's +X side (x = 100).
    let side = run(&mut s, "sketch.create", json!({"plane": "YZ", "offset": 100, "name": "Side"}))["sketch"].as_u64().unwrap();
    run(&mut s, "sketch.rectangle.two_point", json!({"p0": [20, 3], "p1": [30, 7]}));
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0, "dialect": "grbl", "origin_on": "model_origin"}));
    let profile = rect_profile(&s, side);
    // The tool comes from +X: tool Z along the model's X, tool X along its Y.
    let own = json!({"orientation": "z_x", "first": {"axis": "X"}, "second": {"axis": "Y"}});
    let pocket = run(
        &mut s,
        "cam.2d.pocket",
        json!({"sketch": side, "profiles": [profile], "depth": 2, "tool_diameter": 2, "tool_orientation": own}),
    );
    let generated = run(&mut s, "cam.generate", json!({}));
    let points = op_points(&generated, &pocket["operation"]);
    // The side is the stock's top along the tool: 2 mm into it is x = 98, and the cut stays
    // on the side face, inside the rectangle.
    let deepest = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!((deepest - 98.0).abs() < 1e-6, "deepest {deepest}");
    for p in points.iter().filter(|p| p[0] < 99.5) {
        assert!(p[1] > 20.0 && p[1] < 30.0 && p[2] > 3.0 && p[2] < 7.0, "{p:?} leaves the pocket");
    }
    let refused = s.execute("cam.post", &json!({})).unwrap_err().to_string();
    assert!(refused.contains("tool orientation"), "{refused}");
}
