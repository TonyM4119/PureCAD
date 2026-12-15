//! Fabrication's commands: a cutting setup, a 2D Profile cut and its program, on a 3 mm plate
//! with a 20 mm hole, and on a sheet laid out by Arrange.

use cad_geom::det::DetMath;
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// A 100 x 60 x 3 plate from the origin with a 20 mm hole through it at (30, 30).
fn plate() -> Session {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 100, "width": 60, "height": 3, "corner": [0, 0, 0], "body_name": "Plate"}));
    run(&mut s, "sketch.create", json!({"plane": "XY", "offset": 3, "name": "H"}));
    run(&mut s, "sketch.circle.center", json!({"center": [30, 30], "diameter": 20}));
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "solid.extrude", json!({"sketch": "H", "through_all": true, "direction": "symmetric", "operation": "cut"}));
    s
}

fn points(op: &Value) -> Vec<[f64; 3]> {
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

/// How far `p` is outside the box from `lo` to `hi` (0 inside).
fn outside(p: [f64; 3], lo: [f64; 2], hi: [f64; 2]) -> f64 {
    let dx = (lo[0] - p[0]).max(p[0] - hi[0]).max(0.0);
    let dy = (lo[1] - p[1]).max(p[1] - hi[1]).max(0.0);
    dx.det_hypot(dy)
}

#[test]
fn a_plasma_profile_cuts_round_the_plate_and_inside_its_hole_by_half_the_kerf() {
    let mut s = plate();
    let setup = run(&mut s, "cam.cutting.setup", json!({}))["setup"].as_u64().unwrap();
    let op = run(&mut s, "cam.cutting.profile", json!({}))["operation"].as_u64().unwrap();
    assert_eq!(s.doc.cam.setups[0].operations[0].name, "2D Profile1");
    let generated = run(&mut s, "cam.generate", json!({"setup": setup}));
    // The sheet: the plate as thick as it is, the origin on its front left corner at the top.
    assert_eq!(generated["stock"]["min"], json!([0.0, 0.0, 0.0]));
    assert_eq!(generated["stock"]["max"], json!([100.0, 60.0, 3.0]));
    assert_eq!(generated["origin"], json!([0.0, 0.0, 3.0]));
    let ops = generated["operations"].as_array().unwrap();
    assert_eq!(ops[0]["ok"], true, "{}", ops[0]);
    // Every cut at the cut height (1.5 mm over the sheet): in the hole, 0.75 inside its edge or
    // on its lead (3 mm on, toward the middle); round the plate, at least 0.75 outside it.
    let cut: Vec<[f64; 3]> = points(&ops[0]).into_iter().filter(|p| (p[2] - 1.5).abs() < 1e-9).collect();
    let (mut in_hole, mut round) = (0, 0);
    for p in &cut {
        let r = (p[0] - 30.0).det_hypot(p[1] - 30.0);
        if r < 10.0 {
            assert!((6.25 - 1e-6..=9.25 + 1e-6).contains(&r), "{p:?} at {r} from the hole's middle");
            in_hole += 1;
        } else {
            assert!(outside(*p, [0.0, 0.0], [100.0, 60.0]) >= 0.75 - 1e-6, "{p:?} is inside the kerf of the plate's edge");
            round += 1;
        }
    }
    assert!(in_hole > 4 && round > 4, "{in_hole} {round}");
    assert!(cut.iter().any(|p| ((p[0] - 30.0).det_hypot(p[1] - 30.0) - 9.25).abs() < 1e-6));
    // The hole first, then the outline: the first cut point is in the hole.
    assert!((cut[0][0] - 30.0).det_hypot(cut[0][1] - 30.0) < 10.0);

    // The program: the torch on and off at each of the two cuts, the pierce time, the height
    // control round each outline.
    let g = run(&mut s, "cam.post", json!({"setup": setup}))["gcode"].as_str().unwrap().to_string();
    let count = |w: &str| g.lines().filter(|l| *l == w).count();
    assert_eq!((count("M3"), count("M5"), count("G4 P0.5"), count("M64 P0"), count("M65 P0")), (2, 2, 2, 2, 2), "{g}");
    assert!(g.contains("PureCAD CAM is highly experimental"));
    assert!(!g.contains("G41"));
    // Compensation in the control: the outline itself, G41 and G40 round each cut.
    run(&mut s, "cam.cutting.profile", json!({"operation": op, "compensation": "control", "lead_in": {"kind": "arc", "radius": 2}}));
    let g = run(&mut s, "cam.post", json!({"setup": setup, "settings": {"torch": "m7_m8"}}))["gcode"].as_str().unwrap().to_string();
    assert_eq!(g.lines().filter(|l| *l == "G41 D1").count(), 2, "{g}");
    assert_eq!(g.lines().filter(|l| *l == "G40").count(), 2);
    assert_eq!(g.lines().filter(|l| *l == "M07").count(), 2);
    assert!(g.lines().any(|l| l.starts_with("G3 ")), "the arc leads");
    // Saved with the design and undone as one step.
    run(&mut s, "edit.undo", json!({}));
    let saved = serde_json::to_value(&s.doc.cam).unwrap();
    assert_eq!(saved["setups"][0]["operations"][0]["type"], "profile_cut");
    assert_eq!(saved["setups"][0]["operations"][0]["compensation"], "computer");
}

#[test]
fn cutting_tools_go_in_the_library_and_an_operation_takes_one() {
    let mut s = plate();
    run(&mut s, "cam.cutting.setup", json!({"kind": "waterjet"}));
    let n = run(&mut s, "cam.cutting.tool", json!({"kind": "waterjet", "kerf": 0.9, "pierce_time": 3, "feed": 250, "name": "Jet"}))["number"]
        .as_u64()
        .unwrap();
    let tool = s.doc.cam.tool(u32::try_from(n).unwrap()).unwrap().as_cutting().unwrap();
    assert_eq!((tool.kerf, tool.pierce_time, tool.feed, tool.name.as_str()), (0.9, 3.0, 250.0, "Jet"));
    run(&mut s, "cam.cutting.profile", json!({"tool_number": n, "small_hole_diameter": 25, "small_hole_feed": 40}));
    let g = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert_eq!(g.lines().filter(|l| *l == "G4 P3").count(), 2, "{g}");
    // The hole (20 mm) is small: cut at 40 percent of 250.
    assert!(g.contains("F100"), "{g}");
    assert!(g.contains("F250"));
    assert!(!g.contains("M64"), "no height control on a waterjet");
}

#[test]
fn a_cutting_setup_on_an_arrange_sheet_cuts_every_part_where_it_was_placed() {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 40, "width": 30, "height": 3, "corner": [0, 0, 50], "body_name": "A"}));
    run(&mut s, "solid.box", json!({"length": 20, "width": 20, "height": 3, "corner": [100, 100, 20], "body_name": "B"}));
    let arrange = run(&mut s, "solid.arrange", json!({"bodies": ["A", "B"], "width": 100, "length": 80, "frame": 5, "spacing": 3, "turns": "none"}))
        ["feature"]
        .as_u64()
        .unwrap();
    let setup = run(&mut s, "cam.cutting.setup", json!({"arrange": arrange, "sheet": 0, "kind": "laser"}))["setup"].as_u64().unwrap();
    run(&mut s, "cam.cutting.profile", json!({}));
    let generated = run(&mut s, "cam.generate", json!({"setup": setup}));
    // The stock is the whole sheet, the origin its corner on the parts' top.
    assert_eq!(generated["stock"]["min"], json!([0.0, 0.0, 0.0]));
    assert_eq!(generated["stock"]["max"], json!([100.0, 80.0, 3.0]));
    assert_eq!(generated["origin"], json!([0.0, 0.0, 3.0]));
    let op = &generated["operations"][0];
    assert_eq!(op["ok"], true, "{op}");
    // Both parts cut where the Arrange placed them: every cut point 0.1 (half the laser's kerf)
    // or more outside each part, on the sheet, and close to each part somewhere.
    let st = s.model.state();
    let footprint = |n: &str| {
        let b = solidcraft_kernel::measure(&st.body(n).unwrap().body).unwrap().bbox;
        ([b.min.x, b.min.y], [b.max.x, b.max.y])
    };
    let cut: Vec<[f64; 3]> = points(op).into_iter().filter(|p| (p[2] - 0.8).abs() < 1e-9).collect();
    for name in ["A", "B"] {
        let (lo, hi) = footprint(name);
        assert!(cut.iter().all(|p| outside(*p, lo, hi) >= 0.1 - 1e-6), "{name}");
        assert!(cut.iter().any(|p| (outside(*p, lo, hi) - 0.1).abs() < 1e-6), "{name} is cut round");
    }
    assert!(cut.iter().all(|p| p[0] > 0.0 && p[0] < 100.0 && p[1] > 0.0 && p[1] < 80.0));
    let g = run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().to_string();
    assert_eq!(g.lines().filter(|l| *l == "M3 S1000").count(), 2, "{g}");
    // A sheet the Arrange does not have is refused.
    assert!(s.execute("cam.cutting.setup", &json!({"setup": setup, "sheet": 3})).is_err());
}

#[test]
fn bad_cutting_input_is_refused_and_changes_nothing() {
    let mut s = plate();
    // A 2D Profile cut needs a cutting setup.
    run(&mut s, "cam.setup.new", json!({}));
    assert!(s.execute("cam.cutting.profile", &json!({})).is_err());
    let setup = run(&mut s, "cam.cutting.setup", json!({}))["setup"].as_u64().unwrap();
    for bad in [
        json!({"kerf": -1}),
        json!({"kerf": "wide"}),
        json!({"compensation": "sideways"}),
        json!({"lead_in": {"kind": "arc", "radius": -1}}),
        json!({"pierce_height": 0.5}),
        json!({"small_hole_feed": 50}),
        json!({"tool_number": 77}),
        json!({"setup": 424242}),
    ] {
        assert!(s.execute("cam.cutting.profile", &bad).is_err(), "{bad}");
    }
    run(&mut s, "cam.tool.new", json!({"number": 5, "diameter": 6}));
    let before_tool = serde_json::to_value(&s.doc.cam).unwrap();
    assert!(s.execute("cam.cutting.profile", &json!({"tool_number": 5})).is_err(), "a milling tool");
    assert!(s.execute("cam.cutting.tool", &json!({"number": 5, "kind": "laser"})).is_err(), "a milling tool's number");
    assert!(s.execute("cam.cutting.tool", &json!({"kind": "torch"})).is_err());
    assert!(s.execute("cam.cutting.setup", &json!({"setup": setup, "dialect": "grbl"})).is_err());
    assert!(s.execute("cam.cutting.setup", &json!({"setup": setup, "kind": "laser", "dialect": "plasma_generic"})).is_err());
    assert!(s.execute("cam.cutting.setup", &json!({"arrange": 999})).is_err());
    assert!(s.execute("cam.cutting.setup", &json!({"setup": setup, "thc_on": "M64\nM30"})).is_err());
    assert_eq!(serde_json::to_value(&s.doc.cam).unwrap(), before_tool);
    // A laser tool in a plasma setup.
    run(&mut s, "cam.cutting.tool", json!({"number": 6, "kind": "laser"}));
    assert!(s.execute("cam.cutting.profile", &json!({"tool_number": 6})).is_err());
}
