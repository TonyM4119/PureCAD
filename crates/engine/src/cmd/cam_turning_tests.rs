//! PureCAD's turning commands (CAM phase 3) on revolved parts: a shaft with a step and a groove,
//! and a tube, each a sketch on XZ revolved about Z.

use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn refused(s: &mut Session, id: &str, params: Value) -> String {
    match s.execute(id, &params) {
        Ok(v) => panic!("{id} {params} should be refused: {v}"),
        Err(e) => e.to_string(),
    }
}

/// Revolves a closed outline drawn on XZ (sketch x = world X, sketch y = world -Z) about Z.
fn revolved(points: Value) -> Session {
    let mut s = Session::default();
    run(&mut s, "sketch.create", json!({"plane": "XZ"}));
    run(&mut s, "sketch.line", json!({"points": points, "closed": true}));
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "solid.revolve", json!({"axis": "Z", "body_name": "Shaft"}));
    s
}

/// A shaft along world Z: 30 mm across from Z 0 to 20, then 20 across to Z 40, with a groove
/// 16 across from Z 26 to 30. Its small end (Z 40) faces the tools: in work coordinates the
/// face is at Z 0, the groove from -10 to -14, the step at -20 and the back at -40.
fn shaft() -> Session {
    revolved(json!([[0, 0], [15, 0], [15, -20], [10, -20], [10, -26], [8, -26], [8, -30], [10, -30], [10, -40], [0, -40]]))
}

fn xz(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

fn op_of<'a>(generated: &'a Value, id: &Value) -> &'a Value {
    generated["operations"].as_array().unwrap().iter().find(|o| o["id"] == *id).unwrap()
}

fn points(op: &Value) -> Vec<[f64; 2]> {
    op["points"].as_array().unwrap().iter().map(xz).collect()
}

#[test]
fn a_turning_setup_reads_the_revolved_profile_and_puts_the_origin_on_the_face() {
    let mut s = shaft();
    let setup = run(&mut s, "cam.turning.setup.new", json!({}))["setup"].clone();
    assert!(s.doc.cam.setups[0].turning.is_some());
    let g = run(&mut s, "cam.turning.generate", json!({"setup": setup}));
    // The spindle axis along +Z, the origin on it at the small end.
    assert_eq!(g["frame"]["z"], json!([0.0, 0.0, 1.0]));
    let origin = &g["frame"]["origin"];
    assert!((origin[2].as_f64().unwrap() - 40.0).abs() < 1e-6 && origin[0].as_f64().unwrap().abs() < 1e-6, "{origin}");
    let outside: Vec<[f64; 3]> = serde_json::from_value(g["part"]["outside"].clone()).unwrap();
    let want = [[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [8.0, -10.0], [8.0, -14.0], [10.0, -14.0], [10.0, -20.0], [15.0, -20.0], [15.0, -40.0]];
    assert_eq!(outside.len(), want.len(), "{outside:?}");
    for (v, w) in outside.iter().zip(want) {
        assert!((v[0] - w[0]).abs() < 1e-6 && (v[1] - w[1]).abs() < 1e-6 && v[2].abs() < 1e-9, "{outside:?}");
    }
    assert_eq!(g["part"]["inside"], json!([]));
    // The stock: 1 mm over the radius, 1 mm in front of the face; the jaws 5 mm behind the back.
    assert!((g["part"]["stock_radius"].as_f64().unwrap() - 16.0).abs() < 1e-6);
    assert!((g["part"]["stock_face"].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert!((g["part"]["chuck_z"].as_f64().unwrap() + 45.0).abs() < 1e-6);
    // Saved with the design, and undone as one step.
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc.cam.setups.is_empty());
}

#[test]
fn turning_operations_make_toolpaths_cut_the_stock_to_the_part_and_post_lathe_code() {
    let mut s = shaft();
    run(&mut s, "cam.turning.setup.new", json!({}));
    let face = run(&mut s, "cam.turning.face", json!({}))["operation"].clone();
    let rough = run(&mut s, "cam.turning.profile_roughing", json!({"depth": 2}))["operation"].clone();
    let finish = run(&mut s, "cam.turning.profile_finishing", json!({"surface_speed": 250}))["operation"].clone();
    let groove = run(&mut s, "cam.turning.groove", json!({}))["operation"].clone();
    let chamfer = run(&mut s, "cam.turning.chamfer", json!({"width": 1}))["operation"].clone();
    let thread = run(&mut s, "cam.turning.thread", json!({"z_end": -8, "pitch": 1.5, "rpm": 500}))["operation"].clone();
    let part = run(&mut s, "cam.turning.part_off", json!({}))["operation"].clone();
    let turning = s.doc.cam.setups[0].turning.as_ref().unwrap();
    let names: Vec<&str> = turning.operations.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Turning Face1",
            "Turning Profile Roughing1",
            "Turning Profile Finishing1",
            "Turning Groove1",
            "Turning Chamfer1",
            "Turning Thread1",
            "Turning Part-off1"
        ]
    );
    // Each kind of tool on its own station: the turning tool shared by four operations.
    let stations: Vec<u32> = turning.operations.iter().map(|o| o.tool.number).collect();
    assert_eq!(stations, [1, 1, 1, 2, 1, 3, 4]);
    assert_eq!(s.doc.cam.lathe_tools.len(), 4);

    let g = run(&mut s, "cam.turning.generate", json!({}));
    for op in g["operations"].as_array().unwrap() {
        assert_eq!(op["ok"], true, "{op}");
        assert!(op["time"].as_f64().unwrap() > 0.0, "{op}");
    }
    let line_points = |id: &Value| -> Vec<[f64; 2]> {
        let op = op_of(&g, id);
        let rapid: Vec<bool> = serde_json::from_value(op["rapid"].clone()).unwrap();
        points(op).into_iter().zip(rapid).filter(|(_, r)| !r).map(|(p, _)| p).collect()
    };
    // Facing ends on the face (Z 0) and never cuts behind it.
    let faced = line_points(&face);
    assert!(faced.iter().all(|p| p[1] > -1e-9), "{faced:?}");
    assert!(faced.iter().any(|p| p[1].abs() < 1e-9));
    // The groove's plunges reach its bottom, 8 mm from the axis, between Z -10 and -14 (the
    // controlled point is the insert's corner towards the chuck, 3 mm wide).
    let grooved = line_points(&groove);
    let bottom = grooved.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!((bottom - 8.0).abs() < 1e-6, "{bottom}");
    assert!(grooved.iter().all(|p| p[1] >= -14.0 - 1e-6 && p[1] <= -10.0 - 3.0 + 1e-6 || p[0] > 8.0 + 1e-6), "{grooved:?}");
    // The thread starts on the 20 mm diameter and goes 0.6134 × 1.5 deep.
    let threaded = op_of(&g, &thread);
    let deepest = points(threaded).iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!((deepest - (10.0 - 0.6134 * 1.5)).abs() < 1e-6, "{deepest}");
    // Parting off at the back: the blade's side towards the face at Z -40, to the centre.
    let parted = line_points(&part);
    assert!(parted.iter().any(|p| p[0].abs() < 1e-9 && (p[1] + 43.0).abs() < 1e-9), "{parted:?}");

    // The simulation cuts the stock to the part: nowhere into it, and at most the nose radius
    // left in the inside corners. The chamfer cuts what the model leaves square, so it is left
    // out here (suppressed), as it would show as a gouge.
    run(&mut s, "cam.turning.operation.edit", json!({"operation": chamfer, "suppressed": true}));
    let sim = run(&mut s, "cam.turning.simulate", json!({"step": 0.05}));
    assert_eq!(sim["gouges"], json!([]), "{}", sim["gouges"]);
    assert!(sim["left"].as_f64().unwrap() < 0.45, "{}", sim["left"]);
    assert!(sim["seconds"].as_f64().unwrap() > 0.0);
    assert_eq!(sim["program"]["operations"].as_array().unwrap().len(), 6);
    run(&mut s, "cam.turning.operation.edit", json!({"operation": chamfer, "suppressed": false}));

    // Lathe G-code: the ZX plane, feeds per revolution, a surface speed under the top speed,
    // the turret's T0101, diameters (the 20 mm finish), the thread as G32 moves or as G76.
    let code = run(&mut s, "cam.turning.post", json!({}))["gcode"].as_str().unwrap().to_owned();
    for want in ["G18", "G99", "G50 S3000", "G96 S250", "G97 S500", "T0101", "T0202", "X20.", "G32", "M30"] {
        assert!(code.contains(want), "{want} in\n{code}");
    }
    assert!(!code.contains("G71"));
    let cycles = run(&mut s, "cam.turning.post", json!({"canned_cycles": true}))["gcode"].as_str().unwrap().to_owned();
    assert!(cycles.contains("G71") && cycles.contains("G70") && cycles.contains("G76"), "{cycles}");
    let haas = run(&mut s, "cam.turning.post", json!({"dialect": "haas_turning", "canned_cycles": true}))["gcode"].as_str().unwrap().to_owned();
    assert!(haas.contains("O01001") && haas.contains(" D2. F") && haas.contains("G76 X"), "{haas}");
    let linuxcnc = run(&mut s, "cam.turning.post", json!({"dialect": "linuxcnc_turning"}))["gcode"].as_str().unwrap().to_owned();
    assert!(linuxcnc.contains("G7") && linuxcnc.contains("G33"), "{linuxcnc}");
    // Only the chosen operations.
    let one = run(&mut s, "cam.turning.post", json!({"operations": [finish]}))["gcode"].as_str().unwrap().to_owned();
    assert!(!one.contains("T0202"), "{one}");
    let _ = rough;
}

#[test]
fn a_bore_is_roughed_and_finished_from_a_tube() {
    // A tube 30 across with a 10 mm bore, 30 long, from a 6 mm bored tube.
    let mut s = revolved(json!([[5, 0], [15, 0], [15, -30], [5, -30]]));
    run(&mut s, "cam.turning.setup.new", json!({"stock_inner_diameter": 6}));
    // A boring bar that goes into a 5 mm bore, so it fits the tube's 6 mm one.
    run(&mut s, "cam.turning.tool.put", json!({"number": 1, "kind": "boring", "min_bore": 5}));
    let rough = run(&mut s, "cam.turning.bore", json!({"depth": 0.5}))["operation"].clone();
    let finish = run(&mut s, "cam.turning.bore", json!({"finishing": true}))["operation"].clone();
    let names: Vec<String> = s.doc.cam.setups[0].turning.as_ref().unwrap().operations.iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, ["Turning Bore1", "Turning Bore2"]);
    let g = run(&mut s, "cam.turning.generate", json!({}));
    assert_eq!(g["part"]["inside"].as_array().unwrap().len(), 2, "{}", g["part"]);
    for id in [&rough, &finish] {
        let op = op_of(&g, id);
        assert_eq!(op["ok"], true, "{op}");
        // Inside the bore, never past the 10 mm diameter.
        assert!(points(op).iter().all(|p| p[0] <= 5.0 + 1e-6), "{op}");
    }
    let sim = run(&mut s, "cam.turning.simulate", json!({}));
    assert_eq!(sim["gouges"], json!([]), "{}", sim["gouges"]);
    let code = run(&mut s, "cam.turning.post", json!({}))["gcode"].as_str().unwrap().to_owned();
    assert!(code.contains("X10."), "{code}");
    // A bar that needs a bigger bore is refused at generate.
    run(&mut s, "cam.turning.tool.put", json!({"number": 1, "min_bore": 12}));
    run(&mut s, "cam.turning.operation.edit", json!({"operation": rough, "tool": 1}));
    let g = run(&mut s, "cam.turning.generate", json!({}));
    assert_eq!(op_of(&g, &rough)["ok"], false);
    assert!(op_of(&g, &rough)["error"].as_str().unwrap().contains("bar needs"));
}

#[test]
fn the_spindle_axis_is_found_along_any_model_axis_and_a_wrong_one_is_refused() {
    let mut s = Session::default();
    run(&mut s, "solid.cylinder", json!({"diameter": 20, "height": 30, "axis": "X", "body_name": "Pin"}));
    run(&mut s, "cam.turning.setup.new", json!({}));
    let g = run(&mut s, "cam.turning.generate", json!({}));
    assert_eq!(g["frame"]["z"], json!([1.0, 0.0, 0.0]));
    assert!((g["frame"]["origin"][0].as_f64().unwrap() - 30.0).abs() < 1e-6, "{}", g["frame"]);
    // Flipped: the other end faces the tools.
    let setup = s.doc.cam.setups[0].id;
    run(&mut s, "cam.turning.setup.edit", json!({"setup": setup, "flip": true}));
    let g = run(&mut s, "cam.turning.generate", json!({}));
    assert_eq!(g["frame"]["z"], json!([-1.0, 0.0, 0.0]));
    assert!(g["frame"]["origin"][0].as_f64().unwrap().abs() < 1e-6, "{}", g["frame"]);
    run(&mut s, "cam.turning.setup.edit", json!({"setup": setup, "axis": "+y"}));
    let e = refused(&mut s, "cam.turning.generate", json!({}));
    assert!(e.contains("another axis"), "{e}");
}

#[test]
fn bad_turning_input_is_refused() {
    let mut s = Session::default();
    // No turning setup yet.
    assert!(refused(&mut s, "cam.turning.face", json!({})).contains("no turning setup"));
    // A box is no body of revolution.
    run(&mut s, "solid.box", json!({"length": 10, "width": 10, "height": 10, "corner": [0, 0, 0]}));
    run(&mut s, "cam.turning.setup.new", json!({}));
    run(&mut s, "cam.turning.face", json!({}));
    let e = refused(&mut s, "cam.turning.generate", json!({}));
    assert!(e.contains("revolution"), "{e}");
    assert!(refused(&mut s, "cam.turning.thread", json!({"z_end": -5})).contains("pitch"));
    assert!(refused(&mut s, "cam.turning.thread", json!({"z_end": 5, "z_start": 0, "pitch": 1})).contains("z_end"));
    assert!(refused(&mut s, "cam.turning.groove", json!({"z_from": -2})).contains("both"));
    assert!(refused(&mut s, "cam.turning.profile_roughing", json!({"depth": -1})).contains("depth"));
    assert!(refused(&mut s, "cam.turning.profile_roughing", json!({"side": "middle"})).contains("side"));
    assert!(refused(&mut s, "cam.turning.face", json!({"pitch": 2})).contains("not a parameter"));
    assert!(refused(&mut s, "cam.turning.face", json!({"surface_speed": 100, "rpm": 500})).contains("not both"));
    assert!(refused(&mut s, "cam.turning.face", json!({"nonsense": 1})).contains("nonsense"));
    assert!(refused(&mut s, "cam.turning.setup.new", json!({"axis": "+w"})).contains("axis"));
    assert!(refused(&mut s, "cam.turning.setup.new", json!({"dialect": "grbl"})).contains("dialect"));
    assert!(refused(&mut s, "cam.turning.setup.new", json!({"stock_mode": "fixed_cylinder"})).contains("stock_diameter"));
    // A tool that does not fit the operation, and nonsense tools.
    run(&mut s, "cam.turning.tool.starter", json!({}));
    let grooving = s.doc.cam.lathe_tools.iter().find(|t| t.kind == solidcraft_doc::cam_turning::LatheToolKind::Grooving).unwrap().number;
    assert!(refused(&mut s, "cam.turning.face", json!({"tool": grooving})).contains("turning tool"));
    assert!(refused(&mut s, "cam.turning.face", json!({"tool": 98})).contains("no lathe tool"));
    assert!(refused(&mut s, "cam.turning.tool.put", json!({"number": 0})).contains("station"));
    assert!(refused(&mut s, "cam.turning.tool.put", json!({"number": 20, "kind": "parting", "width": 0})).contains("width"));
    assert!(refused(&mut s, "cam.turning.tool.put", json!({"number": 20, "kind": "threading", "thread_angle": 150})).contains("angle"));
    assert!(refused(&mut s, "cam.turning.tool.put", json!({"number": 20, "pitch_range": [2, 1]})).contains("pitch"));
    // A milling setup is not turned.
    run(&mut s, "cam.setup.new", json!({}));
    let milling = s.doc.cam.setups.last().unwrap().id;
    assert!(refused(&mut s, "cam.turning.generate", json!({"setup": milling})).contains("milling"));
    // Edits of an operation that is not there.
    assert!(refused(&mut s, "cam.turning.operation.delete", json!({"operation": 999_999})).contains("no turning operation"));
}

#[test]
fn lathe_tools_and_turning_operations_are_edited_duplicated_and_deleted() {
    let mut s = shaft();
    run(&mut s, "cam.turning.setup.new", json!({}));
    let tools = run(&mut s, "cam.turning.tool.starter", json!({}));
    assert_eq!(tools["tools"].as_array().unwrap().len(), 6);
    run(&mut s, "cam.turning.tool.put", json!({"number": 1, "nose_radius": 0.8, "insert": "d55", "name": "Finisher"}));
    assert_eq!(s.doc.cam.lathe_tools[0].label(), "Finisher");
    let op = run(&mut s, "cam.turning.profile_finishing", json!({"tool": 1}))["operation"].clone();
    // The operation keeps its own copy of the tool.
    assert_eq!(s.doc.cam.setups[0].turning.as_ref().unwrap().operations[0].tool.nose_radius, 0.8);
    run(&mut s, "cam.turning.operation.edit", json!({"operation": op, "feed": 0.08, "clearance": 3}));
    let saved = &s.doc.cam.setups[0].turning.as_ref().unwrap().operations[0];
    assert_eq!((saved.feed, saved.clearance), (0.08, 3.0));
    let copy = run(&mut s, "cam.turning.operation.duplicate", json!({"operation": op}))["operation"].clone();
    assert_ne!(copy, op);
    assert_eq!(s.doc.cam.setups[0].turning.as_ref().unwrap().operations.len(), 2);
    run(&mut s, "cam.turning.operation.delete", json!({"operation": op}));
    assert_eq!(s.doc.cam.setups[0].turning.as_ref().unwrap().operations.len(), 1);
    run(&mut s, "cam.turning.tool.delete", json!({"number": 6}));
    assert_eq!(s.doc.cam.lathe_tools.len(), 5);
    // A duplicated turning setup's operations get ids of their own.
    let setup = s.doc.cam.setups[0].id;
    run(&mut s, "cam.setup.duplicate", json!({"setup": setup}));
    let ids: Vec<u64> = s.doc.cam.setups.iter().flat_map(|x| x.turning.iter().flat_map(|t| t.operations.iter().map(|o| o.id))).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    // The whole plan survives a save and a load.
    let text = serde_json::to_string(&s.doc.cam).unwrap();
    let back: solidcraft_doc::cam::CamPlan = serde_json::from_str(&text).unwrap();
    assert_eq!(back, s.doc.cam);
}
