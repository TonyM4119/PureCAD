//! The 3D operations on a curved part: a 80 x 80 block from Z -25 to 10 with a dome on its top, a
//! sphere of radius 25 about (40, 40, 0) (rising to Z 25; its lower half inside the block). The
//! stock fits the bodies, so the work origin is the stock's top front left corner, (0, 0, 25).

use cad_geom::det::DetMath;
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

const R: f64 = 25.0;
const C: [f64; 2] = [40.0, 40.0];

/// The block with its dome, and a setup round it.
fn domed_block() -> Session {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 80, "width": 80, "height": 35, "corner": [0, 0, -25], "body_name": "Block"}));
    run(&mut s, "solid.sphere", json!({"radius": R, "center": [C[0], C[1], 0], "operation": "join"}));
    run(&mut s, "cam.setup.new", json!({"stock_side": 0, "stock_top": 0}));
    s
}

/// The part's top under (x, y) in work coordinates: the dome, the block's top, or nothing.
fn top_at(x: f64, y: f64) -> Option<f64> {
    if !(0.0..=80.0).contains(&x) || !(0.0..=80.0).contains(&y) {
        return None;
    }
    let r2 = (x - C[0]).det_powi(2) + (y - C[1]).det_powi(2);
    let dome = (R * R - r2).max(0.0).sqrt();
    Some(dome.max(10.0) - R)
}

/// The points of the operation `name` of the last generate (work mm).
fn points_of(generated: &Value, name: &str) -> Vec<[f64; 3]> {
    let op = generated["operations"].as_array().unwrap().iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("no {name}"));
    assert_eq!(op["ok"], true, "{op}");
    op["points"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

/// No point of a toolpath puts the tool's tip under the part's top.
fn assert_no_gouge(points: &[[f64; 3]], tolerance: f64, what: &str) {
    for p in points {
        if let Some(z) = top_at(p[0], p[1]) {
            assert!(p[2] >= z - tolerance, "{what}: {p:?} is under the part's top {z}");
        }
    }
}

#[test]
fn every_3d_operation_cuts_the_dome_posts_and_simulates() {
    let mut s = domed_block();
    let finishing = json!({"tool_diameter": 6, "stepover": 2, "tolerance": 0.02});
    let with = |extra: Value| {
        let mut p = finishing.clone();
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    // Roughing down to the block's top, 15 mm, with a tool that sticks out that far.
    let rough = json!({"tool_diameter": 10, "flute_length": 30, "depth": 15, "step_down": 5, "stock_to_leave": 0.5, "tolerance": 0.05});
    run(&mut s, "cam.3d.adaptive", rough.clone());
    run(&mut s, "cam.3d.pocket", rough);
    run(&mut s, "cam.3d.parallel", with(json!({})));
    run(&mut s, "cam.3d.contour", with(json!({"step_down": 2})));
    run(&mut s, "cam.3d.steep_shallow", with(json!({"step_down": 2, "slope": 40})));
    run(&mut s, "cam.3d.horizontal", json!({"tool_diameter": 6, "stepover": 3, "tolerance": 0.02}));
    run(&mut s, "cam.3d.radial", with(json!({"center": C})));
    run(&mut s, "cam.3d.spiral", with(json!({"center": C})));
    run(&mut s, "cam.3d.scallop", with(json!({})));
    let names: Vec<String> = s.doc.cam.setups[0].operations.iter().map(|o| o.name.clone()).collect();
    let generated = run(&mut s, "cam.generate", json!({}));
    for name in &names {
        let points = points_of(&generated, name);
        assert!(points.len() > 10, "{name} has {} points", points.len());
        assert_no_gouge(&points, 0.03, name);
        if name == "3D Adaptive1" || name == "3D Pocket1" {
            // Roughing: down round the dome to the block's top, keeping off the dome (at Z -5
            // the dome is 15 across, the tool's center 5.5 farther out).
            assert!(points.iter().any(|p| (p[2] + 15.0 + 0.5).abs() < 1e-6 || (p[2] + 14.5).abs() < 1e-6), "{name} never reaches the block's top");
            for p in points.iter().filter(|p| (p[2] + 5.0).abs() < 1e-9) {
                assert!((p[0] - C[0]).det_hypot(p[1] - C[1]) >= 15.0 + 5.5 - 0.06, "{name}: {p:?} is in the dome");
            }
        } else if name != "Horizontal1" {
            // Something is cut on the dome itself (Horizontal keeps to level areas).
            assert!(
                points.iter().any(|p| (p[0] - C[0]).det_hypot(p[1] - C[1]) < 15.0 && p[2] > -15.0 + 1e-6 && p[2] < 0.0),
                "{name} never comes down onto the dome"
            );
        }
    }
    // The finishing passes over the dome's top touch it: a ball's tip at the apex is at Z 0.
    for name in ["Parallel1", "Radial1", "Spiral1"] {
        let apex = points_of(&generated, name)
            .into_iter()
            .filter(|p| (p[0] - C[0]).det_hypot(p[1] - C[1]) < 0.5)
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        assert!(apex.abs() < 0.05, "{name}: the tip over the apex is at {apex}");
    }
    // Horizontal (a flat end mill) cuts only the flat block's top, Z 10 (work -15), and the
    // dome's level top.
    for p in points_of(&generated, "Horizontal1").into_iter().filter(|p| p[2] < -0.5 && p[2] > -24.0) {
        assert!((p[2] + 15.0).abs() < 1e-6, "Horizontal1: {p:?} is not on the block's top");
    }
    let posted = run(&mut s, "cam.post", json!({}));
    let gcode = posted["gcode"].as_str().unwrap();
    assert!(gcode.lines().filter(|l| l.contains("G1")).count() > 100, "the 3D passes are fed moves");
    let sim = run(&mut s, "cam.simulate", json!({}));
    for op in sim["operations"].as_array().unwrap() {
        assert_eq!(op["ok"], true, "{op}");
    }
}

/// The fed points of an operation under work Z `below`.
fn cuts_of(generated: &Value, name: &str, below: f64) -> Vec<[f64; 3]> {
    points_of(generated, name).into_iter().filter(|p| p[2] < below).collect()
}

#[test]
fn pencil_cleans_the_corner_where_the_dome_meets_the_block() {
    // A ball of radius 3 touching the block's top (Z 10) and the dome (radius 25 about the
    // origin of the block's top's middle at Z 0) has its center at Z 13, 28 from the dome's
    // center: sqrt(28² - 13²) = sqrt(615) out from the axis, its tip on the block's top (work Z
    // -15).
    let mut s = domed_block();
    run(&mut s, "cam.3d.pencil", json!({"tool_diameter": 6, "tolerance": 0.01}));
    let generated = run(&mut s, "cam.generate", json!({}));
    let cuts = cuts_of(&generated, "Pencil1", -5.0);
    assert!(cuts.len() > 20, "{}", cuts.len());
    let radius = 615f64.sqrt();
    for p in &cuts {
        let r = (p[0] - C[0]).det_hypot(p[1] - C[1]);
        assert!((r - radius).abs() < 0.05, "{p:?} is {r} from the axis, not {radius}");
        assert!((p[2] + 15.0).abs() < 0.02, "{p:?}");
    }
    // Round the whole circle.
    let angles: Vec<f64> = cuts.iter().map(|p| (p[1] - C[1]).det_atan2(p[0] - C[0])).collect();
    for quarter in [-3.0, -1.5, 0.0, 1.5] {
        assert!(angles.iter().any(|a| (a - quarter).abs() < 0.3), "nothing near {quarter} rad");
    }
    // Posts and simulates.
    assert!(run(&mut s, "cam.post", json!({}))["gcode"].as_str().unwrap().contains("G1"));
    assert_eq!(run(&mut s, "cam.simulate", json!({}))["operations"][0]["ok"], true);
}

#[test]
fn scallop_and_pencil_refuse_bad_input() {
    let mut s = domed_block();
    for (cmd, bad) in [
        ("cam.3d.scallop", json!({"stepover": -1})),
        ("cam.3d.scallop", json!({"surface3d": {"boundary": "everywhere"}})),
        ("cam.3d.scallop", json!({"surface3d": {"containment": "near"}})),
        ("cam.3d.scallop", json!({"surface3d": {"boundary": "selection"}})),
        ("cam.3d.scallop", json!({"surface3d": {"rest": "tool_diameter"}})),
        ("cam.3d.scallop", json!({"surface3d": {"rest_tool_diameter": -3}})),
        ("cam.3d.scallop", json!({"surface3d": {"unknown": 1}})),
        ("cam.3d.pencil", json!({"surface3d": {"bitangency_angle": 30}})),
        ("cam.3d.pencil", json!({"surface3d": {"stepovers": 1000}})),
        ("cam.3d.radial", json!({"surface3d": {"start_angle": 90, "end_angle": 10}})),
        ("cam.3d.radial", json!({"surface3d": {"inner_radius": 30, "outer_radius": 10}})),
    ] {
        assert!(s.execute(cmd, &bad).is_err(), "{cmd} {bad}");
    }
    // The 3D settings are for 3D operations.
    let sketch = run(&mut s, "sketch.create", json!({"plane": "XY", "offset": 25}))["sketch"].as_u64().unwrap();
    run(&mut s, "sketch.circle.center", json!({"center": [40, 40], "diameter": 10}));
    run(&mut s, "sketch.finish", json!({}));
    assert!(s.execute("cam.2d.contour", &json!({"sketch": sketch, "surface3d": {"overlap": 1}})).is_err());
    // A stepover wider than the tool is refused when the toolpath is made.
    run(&mut s, "cam.3d.scallop", json!({"tool_diameter": 6, "stepover": 8}));
    let generated = run(&mut s, "cam.generate", json!({}));
    assert_eq!(generated["operations"][0]["ok"], false, "{generated}");
}

#[test]
fn a_tapered_mill_finishes_without_gouging_and_simulates_with_its_shape() {
    let mut s = domed_block();
    let op = run(
        &mut s,
        "cam.3d.parallel",
        json!({"tool_diameter": 2, "tool_shape": "tapered_mill", "stepover": 2, "tolerance": 0.02, "flute_length": 20}),
    )["operation"]
        .clone();
    let tool = &s.doc.cam.setups[0].operations[0].tool;
    assert_eq!(tool.shape, solidcraft_doc::cam::CamToolShape::TaperedMill);
    let generated = run(&mut s, "cam.generate", json!({}));
    let points = points_of(&generated, "Parallel1");
    assert!(points.len() > 10);
    // A tapered mill is wider than its tip above it: it stays off the dome by more than its tip
    // would, never less.
    assert_no_gouge(&points, 0.03, "tapered");
    // Its sides lean 3 degrees, 20 mm up: a cone, not a cylinder, reaches the block's sides.
    let sim = run(&mut s, "cam.simulate", json!({"operation": op}));
    assert_eq!(sim["operations"][0]["ok"], true);
    assert_eq!(sim["operations"][0]["tool"]["shape"]["kind"], "tapered", "{}", sim["operations"][0]["tool"]);
}

#[test]
fn rest_machining_cuts_only_what_the_earlier_tool_left() {
    let mut s = domed_block();
    // A 12 mm ball finishes everything; a 4 mm ball after it only where the larger one could not
    // reach (round the foot of the dome).
    run(&mut s, "cam.3d.parallel", json!({"tool_diameter": 12, "stepover": 1, "tolerance": 0.02}));
    run(&mut s, "cam.3d.parallel", json!({"tool_diameter": 4, "stepover": 1, "tolerance": 0.02, "surface3d": {"rest": "previous_operations"}}));
    run(
        &mut s,
        "cam.3d.parallel",
        json!({"tool_diameter": 4, "stepover": 1, "tolerance": 0.02, "surface3d": {"rest": "tool_diameter", "rest_tool_diameter": 12}}),
    );
    // The whole finishing with the small ball, last, to compare.
    run(&mut s, "cam.3d.parallel", json!({"tool_diameter": 4, "stepover": 1, "tolerance": 0.02}));
    let generated = run(&mut s, "cam.generate", json!({}));
    let length = |name: &str| {
        let p = cuts_of(&generated, name, 0.5);
        p.windows(2).map(|w| ((w[1][0] - w[0][0]).det_powi(2) + (w[1][1] - w[0][1]).det_powi(2)).sqrt()).sum::<f64>()
    };
    let whole = length("Parallel4");
    for name in ["Parallel2", "Parallel3"] {
        let rest = cuts_of(&generated, name, 0.5);
        assert!(!rest.is_empty(), "{name} cuts something");
        assert!(length(name) < whole / 2.0, "{name}: {} of {whole}", length(name));
        // The large ball (radius 6) touching the block's top and the dome has its center 31 from
        // the dome's center at Z 16: sqrt(31² - 16²) out, touching the dome 25 / 31 of the way
        // there. Material is left only between, and the small ball (radius 2) reaches it from 2
        // further out at most, a piece (1 mm) more coming in and going out.
        let center = (31.0f64 * 31.0 - 16.0 * 16.0).sqrt();
        let touch = center * 25.0 / 31.0;
        for p in rest.iter().filter(|p| (8.0..=72.0).contains(&p[0]) && (8.0..=72.0).contains(&p[1])) {
            let r = (p[0] - C[0]).det_hypot(p[1] - C[1]);
            assert!(r > touch - 2.0 - 1.5 && r < center + 2.0 + 1.5, "{name}: {p:?} is {r} from the axis");
        }
    }
}

#[test]
fn boundaries_keep_the_tool_inside_a_silhouette_or_a_sketch() {
    let mut s = domed_block();
    let sketch = run(&mut s, "sketch.create", json!({"plane": "XY", "offset": 25, "name": "Ring"}))["sketch"].as_u64().unwrap();
    run(&mut s, "sketch.circle.center", json!({"center": C, "diameter": 30}));
    run(&mut s, "sketch.finish", json!({}));
    let finishing = |extra: Value| {
        let mut p = json!({"tool_diameter": 6, "stepover": 2, "tolerance": 0.02});
        p["surface3d"] = extra;
        p
    };
    // The silhouette is the block's 80 x 80 outline: the tool inside it keeps its center 3 in.
    run(&mut s, "cam.3d.parallel", finishing(json!({"boundary": "silhouette", "containment": "inside"})));
    // A sketch's circle of radius 15, the tool's center on it at most.
    run(&mut s, "cam.3d.parallel", finishing(json!({"boundary": "selection", "boundary_sketch": sketch})));
    // The same circle as a contact-point boundary: the ball touches the dome inside it, its center
    // 28 / 25 as far out.
    run(&mut s, "cam.3d.parallel", finishing(json!({"boundary": "selection", "boundary_sketch": sketch, "contact_point": true})));
    let generated = run(&mut s, "cam.generate", json!({}));
    for p in cuts_of(&generated, "Parallel1", 0.5) {
        assert!(p[0] >= 3.0 - 0.03 && p[0] <= 77.0 + 0.03 && p[1] >= 3.0 - 0.03 && p[1] <= 77.0 + 0.03, "{p:?}");
    }
    let inner = cuts_of(&generated, "Parallel2", 0.5);
    assert!(!inner.is_empty());
    for p in &inner {
        assert!((p[0] - C[0]).det_hypot(p[1] - C[1]) <= 15.0 + 0.05, "{p:?}");
    }
    let contact = cuts_of(&generated, "Parallel3", 0.5);
    assert!(contact.iter().any(|p| (p[0] - C[0]).det_hypot(p[1] - C[1]) > 15.5), "the center goes past the circle");
    for p in &contact {
        let r = (p[0] - C[0]).det_hypot(p[1] - C[1]);
        assert!(r * 25.0 / 28.0 <= 15.0 + 0.1, "{p:?} touches outside the circle");
    }
}

#[test]
fn the_3d_settings_are_kept_edited_and_saved() {
    let mut s = domed_block();
    let op = run(
        &mut s,
        "cam.3d.radial",
        json!({"center": C, "surface3d": {"inner_radius": 5, "outer_radius": 20, "start_angle": 0, "end_angle": 90}}),
    )["operation"]
        .clone();
    run(&mut s, "cam.3d.steep_shallow", json!({"slope": 40, "surface3d": {"overlap": 1.5, "shallow_scallop": true}}));
    run(
        &mut s,
        "cam.3d.adaptive",
        json!({"tool_diameter": 10, "flute_length": 30, "depth": 15, "stepover": 1.5, "step_down": 5, "stock_to_leave": 0.5}),
    );
    run(&mut s, "cam.operation.edit", json!({"operation": op, "surface3d": {"end_angle": 180}}));
    let solidcraft_doc::cam::CamOperationKind::Surface3d { options, .. } = &s.doc.cam.setups[0].operations[0].kind else { panic!() };
    assert_eq!((options.inner_radius, options.outer_radius, options.end_angle), (5.0, Some(20.0), Some(180.0)));
    let generated = run(&mut s, "cam.generate", json!({}));
    // The radial passes stay within their radii and the half turn above work Y 40.
    for p in cuts_of(&generated, "Radial1", 0.5) {
        let r = (p[0] - C[0]).det_hypot(p[1] - C[1]);
        assert!((5.0 - 1e-6..=20.0 + 1e-6).contains(&r) && p[1] >= C[1] - 1e-6, "{p:?}");
    }
    for name in ["Steep and Shallow1", "3D Adaptive1"] {
        assert!(points_of(&generated, name).len() > 10, "{name}");
    }
    let bytes = solidcraft_io::write_design(&s.doc).unwrap();
    let back = solidcraft_io::read_design(&bytes).unwrap();
    assert_eq!(back.cam, s.doc.cam);
}
