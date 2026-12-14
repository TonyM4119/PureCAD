//! PureCAD's turning in the Manufacture workspace (CAM phase 3): the Turning tab's Generate,
//! Simulate and Post Process, a turning setup's toolpaths drawn in the view as the milling ones
//! are (the lathe's work X and Z mapped into the world), its stock as a cylinder, and the browser
//! menus of turning setups and operations. The engine's `cam.turning.*` commands do the work.
#![allow(clippy::disallowed_methods)]

use serde_json::{Value, json};

use crate::SolveApp;
use crate::manufacture_workspace::{Generated, GeneratedOp, Placed, clock};

/// Whether setup `id` is a turning setup.
pub fn is_turning(app: &SolveApp, id: u64) -> bool {
    app.session.doc.cam.setup(id).is_some_and(|s| s.turning.is_some())
}

/// The turning setup holding operation `op`.
pub fn setup_of(app: &SolveApp, op: u64) -> Option<u64> {
    app.session.doc.cam.setups.iter().find(|s| s.turning.as_ref().is_some_and(|t| t.operations.iter().any(|o| o.id == op))).map(|s| s.id)
}

/// Whether `op` is a turning operation that is there and not suppressed.
pub fn op_live(app: &SolveApp, setup: u64, op: u64) -> bool {
    app.session.doc.cam.setup(setup).and_then(|s| s.turning.as_ref()).is_some_and(|t| t.operations.iter().any(|o| o.id == op && !o.suppressed))
}

/// The turning setup a Turning tab action is for: the one picked in the browser (or the picked
/// operation's), else the last.
fn target(app: &SolveApp) -> Option<u64> {
    let picked = app.manufacture.picked.as_ref().map(|(id, _)| *id).filter(|id| is_turning(app, *id));
    let from_op = app.manufacture.picked_op.and_then(|op| setup_of(app, op));
    picked.or(from_op).or_else(|| app.session.doc.cam.setups.iter().rev().find(|s| s.turning.is_some()).map(|s| s.id))
}

/// The Turning tab's actions, run at once. Whether `id` was one.
pub fn start_action(app: &mut SolveApp, id: &str) -> bool {
    match id {
        "cam.turning.generate" => generate(app, target(app)),
        "cam.turning.simulate" => simulate(app, target(app)),
        "cam.turning.post" => post(app, target(app)),
        _ => return false,
    }
    true
}

fn v3(v: &Value) -> Option<[f64; 3]> {
    serde_json::from_value(v.clone()).ok()
}

/// The lathe's frame in the world (origin; work X, Y and Z) from a turning reply.
fn frame(reply: &Value) -> Option<([f64; 3], [[f64; 3]; 3])> {
    let origin = v3(&reply["frame"]["origin"])?;
    let z = v3(&reply["frame"]["z"])?;
    let x = v3(&reply["frame"]["x"])?;
    let y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
    Some((origin, [x, y, z]))
}

/// The stock as a cylinder (or tube) round the spindle axis, in world mm: its end circles and
/// four lines along it.
fn stock_outline(origin: [f64; 3], axes: [[f64; 3]; 3], part: &Value) -> Vec<Vec<[f64; 3]>> {
    let get = |k: &str| part[k].as_f64().unwrap_or_default();
    let (r, inner, face, back) = (get("stock_radius"), get("stock_inner_radius"), get("stock_face"), get("stock_back"));
    let world = |x: f64, y: f64, z: f64| -> [f64; 3] { std::array::from_fn(|k| origin[k] + x * axes[0][k] + y * axes[1][k] + z * axes[2][k]) };
    let mut out = Vec::new();
    for radius in [r, inner].into_iter().filter(|v| *v > 0.0) {
        for z in [face, back] {
            out.push(
                (0..=48).map(|i| (f64::from(i) * std::f64::consts::TAU / 48.0).sin_cos()).map(|(s, c)| world(radius * c, radius * s, z)).collect(),
            );
        }
    }
    for (s, c) in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
        out.push(vec![world(r * c, r * s, face), world(r * c, r * s, back)]);
    }
    out
}

/// A turning reply as the milling view's toolpaths: points `[x, 0, z]` in the lathe's frame.
fn to_generated(app: &SolveApp, reply: &Value) -> Option<Generated> {
    let (origin, axes) = frame(reply)?;
    let placed = Placed { outline: stock_outline(origin, axes, &reply["part"]), faces: Vec::new(), origin, axes };
    let operations = reply["operations"]
        .as_array()?
        .iter()
        .map(|op| {
            let points = op["points"].as_array().map(Vec::as_slice).unwrap_or_default();
            let rapid = op["rapid"].as_array().map(Vec::as_slice).unwrap_or_default();
            let world = |p: &Value| -> Option<[f64; 3]> {
                let [x, z]: [f64; 2] = serde_json::from_value(p.clone()).ok()?;
                Some(std::array::from_fn(|k| origin[k] + x * axes[0][k] + z * axes[2][k]))
            };
            GeneratedOp {
                id: op["id"].as_u64().unwrap_or_default(),
                name: op["name"].as_str().unwrap_or_default().to_string(),
                error: op["error"].as_str().map(str::to_string),
                points: points.iter().zip(rapid).filter_map(|(p, r)| world(p).map(|w| (w, r.as_bool().unwrap_or(false)))).collect(),
                links: Vec::new(),
                seconds: op["time"].as_f64().unwrap_or_default(),
                moves: op["moves"].as_u64().unwrap_or_default() as usize,
            }
        })
        .collect();
    Some(Generated { setup: reply["setup"].as_u64()?, revision: app.session.model_revision(), placed, operations })
}

/// The stock and origin of a turning setup, as `cam.setup.preview` gives a milling one's (what a
/// click on the setup in the browser shows).
pub fn preview(app: &mut SolveApp, id: u64) -> Option<Value> {
    let reply = app.run("cam.turning.generate", json!({ "setup": id })).ok()?;
    let (origin, axes) = frame(&reply)?;
    Some(json!({ "stock": { "outline": stock_outline(origin, axes, &reply["part"]), "faces": [] }, "origin": origin, "axes": axes }))
}

/// Generates a turning setup's toolpaths (none: says there is no turning setup) for the view.
pub fn generate(app: &mut SolveApp, setup: Option<u64>) {
    let params = setup.map_or_else(|| json!({}), |id| json!({ "setup": id }));
    match app.run("cam.turning.generate", params) {
        Ok(reply) => {
            app.manufacture.generated = to_generated(app, &reply);
            let ops = app.manufacture.generated.iter().flat_map(|g| &g.operations);
            let (ok, failed): (Vec<_>, Vec<_>) = ops.partition(|o| o.error.is_none());
            let seconds: f64 = ok.iter().map(|o| o.seconds).sum();
            match failed.first() {
                Some(op) => {
                    let why = format!("{}: {}", op.name, op.error.clone().unwrap_or_default());
                    app.set_status(why, true);
                }
                None => app.set_status(tr!(app, "manufacture.generated", count = &ok.len().to_string(), time = &clock(seconds)), false),
            }
        }
        Err(why) => app.set_status(why, true),
    }
}

/// Post Process: asks where to save the lathe program.
pub fn post(app: &mut SolveApp, setup: Option<u64>) {
    let Some(id) = setup else {
        app.set_status(app.tr_label("Make a turning setup first").to_string(), true);
        return;
    };
    let name = app.session.doc.cam.setup(id).map_or_else(|| "Turning".to_string(), |s| s.name.clone());
    app.pick_save_command(&format!("{name}.nc"), &["nc"], "cam.turning.post", json!({ "setup": id }));
}

/// Simulate: the turned stock cut by the program.
pub fn simulate(app: &mut SolveApp, setup: Option<u64>) {
    crate::cam_simulate_turning::start(app, setup);
}

/// A turning setup's right-click menu; none for a milling setup.
pub fn setup_items(app: &SolveApp, id: u64) -> Option<Vec<crate::ui_kit::Item>> {
    use crate::context_menu::{act, cmd};
    use crate::ui_kit::Item;
    if !is_turning(app, id) {
        return None;
    }
    let p = json!({ "setup": id });
    let new_op = |op: crate::dialogs_turning::TOp| act("ui.camNewOperation", op.label(), op.icon()).with(json!({ "setup": id, "op": op.command() }));
    Some(vec![
        act("ui.camEdit", "Edit", "settings").with(p.clone()),
        Item::sep(),
        Item::submenu(
            "ui.camNewOperationMenu",
            "New Operation",
            "cam_turning_face",
            crate::dialogs_turning::TOp::ALL.iter().map(|o| new_op(*o)).collect(),
        ),
        Item::sep(),
        act("ui.camGenerate", "Generate", "cam_generate").with(p.clone()),
        act("ui.camSimulate", "Simulate", "cam_simulate").with(p.clone()),
        act("ui.camPost", "Post Process", "cam_post").with(p.clone()),
        Item::sep(),
        act("ui.camClear", "Clear Toolpath", "cam_delete_passes").with(p.clone()),
        act("ui.camShow", "Show All", "eye").with(p.clone()),
        act("ui.camHide", "Hide All", "eye").with(p.clone()),
        Item::sep(),
        cmd(app, "cam.setup.duplicate", "Duplicate Setup").with(p.clone()),
        cmd(app, "cam.setup.delete", "Delete Setup").with(p),
    ])
}

/// A turning operation's right-click menu; none for a milling operation.
pub fn operation_items(app: &SolveApp, id: u64) -> Option<Vec<crate::ui_kit::Item>> {
    use crate::context_menu::{act, cmd};
    use crate::ui_kit::Item;
    let setup = setup_of(app, id)?;
    let p = json!({ "operation": id });
    let sp = json!({ "setup": setup, "operation": id });
    let hidden = !app.manufacture.shown.contains(&id);
    Some(vec![
        act("ui.camEdit", "Edit", "settings").with(p.clone()),
        Item::sep(),
        act("ui.camGenerate", "Generate", "cam_generate").with(sp.clone()),
        act("ui.camSimulate", "Simulate", "cam_simulate").with(sp.clone()),
        act("ui.camPost", "Post Process", "cam_post").with(sp),
        Item::sep(),
        act("ui.camClear", "Clear Toolpath", "cam_delete_passes").with(p.clone()),
        if hidden { act("ui.camShow", "Show", "eye").with(p.clone()) } else { act("ui.camHide", "Hide", "eye").with(p.clone()) },
        Item::sep(),
        cmd(app, "cam.turning.operation.duplicate", "Duplicate Operation").with(p.clone()),
        cmd(app, "cam.turning.operation.delete", "Delete Operation").with(p),
    ])
}

/// The browser menus' Simulate and Post Process for a turning setup or operation. Whether it
/// was one.
pub fn menu_action(app: &mut SolveApp, id: &str, p: &Value) -> bool {
    let setup = p.get("setup").and_then(Value::as_u64).filter(|s| is_turning(app, *s));
    let setup = setup.or_else(|| p.get("operation").and_then(Value::as_u64).and_then(|op| setup_of(app, op)));
    let Some(setup) = setup else { return false };
    match id {
        "ui.camSimulate" => simulate(app, Some(setup)),
        "ui.camPost" => post(app, Some(setup)),
        _ => return false,
    }
    true
}

/// A turning operation's browser row: its icon and its tool's line.
pub fn op_details(app: &SolveApp) -> Vec<(u64, (&'static str, String, bool))> {
    app.session
        .doc
        .cam
        .setups
        .iter()
        .filter_map(|s| s.turning.as_ref())
        .flat_map(|t| &t.operations)
        .map(|o| {
            let icon = crate::dialogs_turning::TOp::ALL.iter().find(|k| k.label() == o.kind.words()).map_or("cam_turning_face", |k| k.icon());
            (o.id, (icon, format!("#{} - {}", o.tool.number, o.tool.label()), false))
        })
        .collect()
}
