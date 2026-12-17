//! PureCAD's Manufacture workspace: CAM's ribbon and browser over Design's model view.
//!
//! The workspace is presentation only: it is shown while the ribbon is on one of its tabs
//! ([`crate::workspace::MANUFACTURE_TABS`]), keeps nothing in the design, and leaves the model,
//! the selection and the camera as they are. Its commands are registered by the engine
//! (`cam_ui.rs`); until the CAM engine arrives they are planned, so they are faded and say they
//! are coming soon.

use crate::SolveApp;
use solidcraft_engine::cam::plane as cam_plane;

/// Whether the Manufacture workspace is shown.
pub fn active(app: &SolveApp) -> bool {
    crate::workspace::manufacture_tab(&app.ui.tab)
}

/// Shows the Manufacture workspace on its Milling tab. Like Drawing, it waits for the current
/// operation (a sketch, a tool or a dialog) to finish first.
pub fn enter(app: &mut SolveApp) -> Result<(), String> {
    if active(app) {
        return Ok(());
    }
    if app.session.active_sketch.is_some() || app.tool.is_some() || app.dialog.is_some() || app.file_load.busy() {
        return Err(tr!(app, "workspace_focus.finish_operation").into());
    }
    app.ui.tab = "CAM MILLING".into();
    app.ui.ribbon_context = None;
    app.ui.mode_return_tab = None;
    Ok(())
}

/// Goes back to Design's ribbon when Manufacture is shown; does nothing otherwise.
pub fn leave(app: &mut SolveApp) {
    if active(app) {
        app.ui.tab = "MODEL".into();
        app.ui.ribbon_context = None;
        crate::workspace::sync_context(app);
    }
}

/// The toolpaths last generated for a setup ([`start_action`]'s Generate, refreshed after an
/// operation changes): what the view draws and the browser marks.
#[derive(Default)]
pub struct State {
    pub generated: Option<Generated>,
    /// The setup dialog's stock and origin as `cam.setup.preview` last gave them, drawn while
    /// the dialog is open.
    pub preview: Option<serde_json::Value>,
    /// An operation dialog's heights as `cam.operation.heights` last gave them, drawn as planes
    /// over the stock while its Heights tab is open.
    pub heights: Option<serde_json::Value>,
    /// The chain open in its own window as `cam.operation.chains` last gave it, drawn with the
    /// way the tool runs it.
    pub chains: Option<serde_json::Value>,
    /// The setup picked in the browser (one click), whose stock the view shows, as Fusion's;
    /// with its preview (`cam.setup.preview`).
    pub picked: Option<(u64, serde_json::Value)>,
    /// The simulation being played (Simulate), drawn in place of the toolpaths.
    pub sim: Option<crate::cam_simulate::Sim>,
    /// A turning setup's simulation being played (PureCAD, CAM phase 3), drawn in place of the
    /// toolpaths.
    pub turn_sim: Option<crate::cam_simulate_turning::TurnSim>,
    /// Setups whose eyes are off (by id): their stock and toolpaths are not drawn.
    pub hidden: std::collections::BTreeSet<u64>,
    /// Operations whose eyes are on (by id). As Fusion's, an operation's eye starts off: its
    /// toolpath shows while it is picked in the browser, or always once its eye is turned on.
    pub shown: std::collections::BTreeSet<u64>,
    /// The operation picked with one click in the browser: its toolpath shows until another
    /// click on it, or in the view, lets it go.
    pub picked_op: Option<u64>,
    /// The NC Program window, while Post Process has it open.
    pub post: Option<crate::cam_post_window::PostWindow>,
    /// The Post Library window, while open.
    pub post_library: Option<crate::cam_post_library::PostLibrary>,
}

/// Whether the toolpath of operation `op` in setup `setup` is shown: it still exists, its
/// setup's eye is on, and its own eye is on or it is picked.
pub fn toolpath_shown(app: &SolveApp, setup: u64, op: u64) -> bool {
    let m = &app.manufacture;
    !m.hidden.contains(&setup)
        && (m.shown.contains(&op) || m.picked_op == Some(op))
        && (app.session.doc.cam.setup(setup).is_some_and(|s| s.operations.iter().any(|o| o.id == op && !o.suppressed))
            || crate::manufacture_turning::op_live(app, setup, op))
}

/// A stock outline and work axes from a `cam.generate` or `cam.setup.preview` reply.
pub struct Placed {
    pub outline: Vec<Vec<[f64; 3]>>,
    /// Faces to shade (a preview's; none after Generate, so the toolpaths stay clear).
    pub faces: Vec<Vec<[f64; 3]>>,
    pub origin: [f64; 3],
    pub axes: [[f64; 3]; 3],
}

impl Placed {
    fn from_reply(reply: &serde_json::Value) -> Option<Placed> {
        Some(Placed {
            outline: serde_json::from_value(reply["stock"]["outline"].clone()).ok()?,
            faces: serde_json::from_value(reply["stock"]["faces"].clone()).unwrap_or_default(),
            origin: serde_json::from_value(reply["origin"].clone()).ok()?,
            axes: serde_json::from_value(reply["axes"].clone()).ok()?,
        })
    }

    /// A point in work coordinates, in the model.
    fn world(&self, w: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| self.origin[k] + w[0] * self.axes[0][k] + w[1] * self.axes[1][k] + w[2] * self.axes[2][k])
    }
}

/// One setup's toolpaths in world millimetres, ready to draw.
pub struct Generated {
    pub setup: u64,
    /// The design's edit count when they were made: a later edit marks them out of date.
    pub revision: u64,
    pub placed: Placed,
    pub operations: Vec<GeneratedOp>,
}

pub struct GeneratedOp {
    pub id: u64,
    pub name: String,
    pub error: Option<String>,
    /// Each move's end, in world millimetres, and whether the move there is a rapid.
    pub points: Vec<([f64; 3], bool)>,
    /// Whether the move to each point links the cuts (a lead or a transition), as `points`.
    pub links: Vec<bool>,
    pub seconds: f64,
    /// How many moves the toolpath has.
    pub moves: usize,
}

impl Generated {
    fn from_reply(app: &SolveApp, reply: &serde_json::Value) -> Option<Generated> {
        let v3 = |v: &serde_json::Value| -> Option<[f64; 3]> { serde_json::from_value(v.clone()).ok() };
        let placed = Placed::from_reply(reply)?;
        let operations = reply["operations"]
            .as_array()?
            .iter()
            .map(|op| {
                let points = op["points"].as_array().map(Vec::as_slice).unwrap_or_default();
                let rapid = op["rapid"].as_array().map(Vec::as_slice).unwrap_or_default();
                GeneratedOp {
                    id: op["id"].as_u64().unwrap_or_default(),
                    name: op["name"].as_str().unwrap_or_default().to_string(),
                    error: op["error"].as_str().map(str::to_string),
                    points: points.iter().zip(rapid).filter_map(|(p, r)| v3(p).map(|p| (placed.world(p), r.as_bool().unwrap_or(false)))).collect(),
                    links: op["link"].as_array().map(|l| l.iter().map(|v| v.as_bool().unwrap_or(false)).collect()).unwrap_or_default(),
                    seconds: op["time"].as_f64().unwrap_or_default(),
                    moves: op["moves"].as_u64().unwrap_or_default() as usize,
                }
            })
            .collect();
        Some(Generated { setup: reply["setup"].as_u64()?, revision: app.session.model_revision(), placed, operations })
    }

    /// Whether the design changed since these were made.
    pub fn stale(&self, app: &SolveApp) -> bool {
        self.revision != app.session.model_revision()
    }
}

/// Generate, Post Process, Setup Sheet and Machining Time: run at once from the ribbon. Returns whether `id`
/// was one of them.
pub fn start_action(app: &mut SolveApp, id: &str) -> bool {
    // PureCAD: the Turning tab's Generate, Simulate and Post Process.
    if crate::manufacture_turning::start_action(app, id) {
        return true;
    }
    match id {
        "cam.generate" => {
            generate(app, None);
            true
        }
        "cam.simulate" => {
            // What is picked in the browser: an operation, or a setup's operations.
            let setup = app.manufacture.picked.as_ref().map(|(id, _)| *id);
            let operation = app.manufacture.picked_op;
            crate::cam_simulate::start(app, setup.filter(|_| operation.is_none()), operation);
            true
        }
        "cam.machining_time" => {
            match app.run("cam.machining_time", serde_json::json!({})) {
                Ok(reply) => {
                    let seconds = reply["seconds"].as_f64().unwrap_or_default();
                    app.set_status(tr!(app, "manufacture.machining_time", time = &clock(seconds)), false);
                }
                Err(why) => app.set_status(why, true),
            }
            true
        }
        "cam.setup_sheet" => {
            // Asks where to save the page, for the setup picked in the browser (none: the last).
            let setup = app.manufacture.picked.as_ref().map(|(id, _)| *id).or_else(|| app.session.doc.cam.setups.last().map(|s| s.id));
            let name = setup.and_then(|id| app.session.doc.cam.setup(id)).map_or_else(|| "Setup".to_string(), |s| s.name.clone());
            let params = setup.map_or_else(|| serde_json::json!({}), |id| serde_json::json!({ "setup": id }));
            app.pick_save_command(&format!("{name} setup sheet.html"), &["html"], "cam.setup_sheet", params);
            true
        }
        "cam.posts" => {
            crate::cam_post_library::open(app);
            true
        }
        "cam.drill.recognize" => {
            // Fusion's Hole Recognition: a Drill for each size of hole, in the setup picked in
            // the browser (none: the last).
            let setup = app.manufacture.picked.as_ref().map(|(id, _)| *id);
            let params = setup.map_or_else(|| serde_json::json!({}), |id| serde_json::json!({ "setup": id }));
            match app.run("cam.drill.recognize", params) {
                Ok(reply) => {
                    let ops = reply["operations"].as_array().map(Vec::as_slice).unwrap_or_default();
                    let holes: u64 = ops.iter().filter_map(|o| o["count"].as_u64()).sum();
                    app.set_status(tr!(app, "manufacture.holes_recognized", count = &ops.len().to_string(), holes = &holes.to_string()), false);
                }
                Err(why) => app.set_status(why, true),
            }
            true
        }
        "cam.post" | "cam.nc_program.new" => {
            // The NC Program window, for what is picked in the browser.
            let setup = app.manufacture.picked.as_ref().map(|(id, _)| *id);
            let operation = app.manufacture.picked_op;
            crate::cam_post_window::open(app, setup, operation);
            true
        }
        _ => false,
    }
}

/// Generate a setup's toolpaths (none: the last setup) and keep them for the view.
pub fn generate(app: &mut SolveApp, setup: Option<u64>) {
    // A turning setup's toolpaths come from the lathe's own commands.
    let target = setup.or_else(|| app.session.doc.cam.setups.last().map(|s| s.id));
    if target.is_some_and(|id| crate::manufacture_turning::is_turning(app, id)) {
        crate::manufacture_turning::generate(app, target);
        return;
    }
    let params = setup.map_or_else(|| serde_json::json!({}), |id| serde_json::json!({ "setup": id }));
    match app.run("cam.generate", params) {
        Ok(reply) => {
            app.manufacture.generated = Generated::from_reply(app, &reply);
            let (ok, failed): (Vec<_>, Vec<_>) = app.manufacture.generated.iter().flat_map(|g| &g.operations).partition(|o| o.error.is_none());
            let seconds: f64 = ok.iter().map(|o| o.seconds).sum();
            // A toolpath that comes near a fixture is generated, and said.
            let warning = reply["operations"].as_array().and_then(|ops| ops.iter().find_map(|o| o["warning"].as_str().map(str::to_string)));
            match (failed.first(), warning) {
                (Some(op), _) => {
                    let why = op.error.clone().unwrap_or_default();
                    app.set_status(why, true);
                }
                (None, Some(warning)) => app.set_status(warning, true),
                (None, None) => app.set_status(tr!(app, "manufacture.generated", count = &ok.len().to_string(), time = &clock(seconds)), false),
            }
        }
        Err(why) => app.set_status(why, true),
    }
}

/// The Setups folder's right-click menu, as Fusion's.
pub fn setups_items(app: &SolveApp) -> Vec<crate::ui_kit::Item> {
    use crate::context_menu::{act, cmd};
    use crate::ui_kit::Item;
    vec![
        cmd(app, "cam.setup.new", "New Setup"),
        cmd(app, "cam.nc_program.new", "Create NC Program"),
        Item::sep(),
        act("ui.camGenerate", "Generate", "cam_generate"),
        act("ui.camSimulate", "Simulate", "cam_simulate"),
        act("ui.camPost", "Post Process", "cam_post"),
        Item::sep(),
        cmd(app, "cam.setup_sheet", "Setup Sheet"),
        act("ui.camShow", "Show All", "eye"),
        act("ui.camHide", "Hide All", "eye"),
        Item::sep(),
        act("ui.camCollapse", "Collapse All Children", "fold").with(serde_json::json!({ "key": "manufacture:setups" })),
    ]
}

/// A setup's right-click menu, as Fusion's (what PureCAD can do yet).
pub fn setup_items(app: &SolveApp, id: u64) -> Vec<crate::ui_kit::Item> {
    if let Some(items) = crate::manufacture_turning::setup_items(app, id) {
        return items;
    }
    use crate::context_menu::{act, cmd};
    use crate::ui_kit::Item;
    let p = serde_json::json!({ "setup": id });
    let new_op = |op: &str, label: &str, icon: &str| act("ui.camNewOperation", label, icon).with(serde_json::json!({ "setup": id, "op": op }));
    vec![
        act("ui.camEdit", "Edit", "settings").with(p.clone()),
        Item::sep(),
        Item::submenu(
            "ui.camNewOperationMenu",
            "New Operation",
            "cam_2d_contour",
            vec![
                new_op("cam.2d.face", "Face", "cam_face"),
                new_op("cam.2d.adaptive", "2D Adaptive Clearing", "cam_2d_adaptive"),
                new_op("cam.2d.pocket", "2D Pocket", "cam_2d_pocket"),
                new_op("cam.2d.contour", "2D Contour", "cam_2d_contour"),
                new_op("cam.2d.slot", "Slot", "cam_slot"),
                new_op("cam.2d.trace", "Trace", "cam_trace"),
                new_op("cam.2d.thread", "Thread", "cam_thread"),
                new_op("cam.2d.bore", "Bore", "cam_bore"),
                new_op("cam.2d.circular", "Circular", "cam_circular"),
                new_op("cam.2d.engrave", "Engrave", "cam_engrave"),
                new_op("cam.2d.chamfer", "2D Chamfer", "cam_2d_chamfer"),
                new_op("cam.drill", "Drill", "cam_drill"),
            ],
        ),
        cmd(app, "cam.nc_program.new", "Create NC Program"),
        Item::sep(),
        act("ui.camGenerate", "Generate", "cam_generate").with(p.clone()),
        act("ui.camSimulate", "Simulate", "cam_simulate").with(p.clone()),
        act("ui.camPost", "Post Process", "cam_post").with(p.clone()),
        Item::sep(),
        cmd(app, "cam.setup_sheet", "Setup Sheet"),
        cmd(app, "cam.sort_by_tool", "Sort by Tool").with(p.clone()),
        act("ui.camClear", "Clear Toolpath", "cam_delete_passes").with(p.clone()),
        act("ui.camTime", "Machining Time", "cam_machining_time").with(p.clone()),
        act("ui.camShow", "Show All", "eye").with(p.clone()),
        act("ui.camHide", "Hide All", "eye").with(p.clone()),
        Item::sep(),
        cmd(app, "cam.setup.duplicate", "Duplicate Setup").with(p.clone()),
        cmd(app, "cam.setup.delete", "Delete Setup").with(p),
        Item::sep(),
        act("ui.camCollapse", "Collapse All Children", "fold").with(serde_json::json!({ "key": format!("manufacture:setup:{id}") })),
    ]
}

/// An operation's right-click menu, as Fusion's (what PureCAD can do yet).
pub fn operation_items(app: &SolveApp, id: u64) -> Vec<crate::ui_kit::Item> {
    if let Some(items) = crate::manufacture_turning::operation_items(app, id) {
        return items;
    }
    use crate::context_menu::{act, cmd};
    use crate::ui_kit::Item;
    let p = serde_json::json!({ "operation": id });
    let setup = app.session.doc.cam.setups.iter().find(|s| s.operations.iter().any(|o| o.id == id)).map(|s| s.id);
    let sp = serde_json::json!({ "setup": setup, "operation": id });
    let hidden = !app.manufacture.shown.contains(&id);
    vec![
        act("ui.camEdit", "Edit", "settings").with(p.clone()),
        act("ui.camEdit", "Edit Tool", "cam_tool_library").with(serde_json::json!({ "operation": id, "tab": "tool" })),
        Item::sep(),
        cmd(app, "cam.nc_program.new", "Create NC Program"),
        Item::sep(),
        act("ui.camGenerate", "Generate", "cam_generate").with(sp.clone()),
        act("ui.camSimulate", "Simulate", "cam_simulate").with(sp.clone()),
        act("ui.camPost", "Post Process", "cam_post").with(sp.clone()),
        Item::sep(),
        cmd(app, "cam.setup_sheet", "Setup Sheet"),
        act("ui.camClear", "Clear Toolpath", "cam_delete_passes").with(p.clone()),
        act("ui.camTime", "Machining Time", "cam_machining_time").with(sp),
        if hidden { act("ui.camShow", "Show", "eye").with(p.clone()) } else { act("ui.camHide", "Hide", "eye").with(p.clone()) },
        Item::sep(),
        cmd(app, "cam.operation.duplicate", "Duplicate Operation").with(p.clone()),
        cmd(app, "cam.operation.delete", "Delete Operation").with(p),
        Item::sep(),
        act("ui.camCollapse", "Collapse All Children", "fold").with(serde_json::json!({ "key": format!("manufacture:operation:{id}") })),
    ]
}

/// The menu of a setup's pattern or manual NC block: delete it.
pub fn item_items(app: &SolveApp, setup: u64, pattern: bool, index: usize) -> Vec<crate::ui_kit::Item> {
    let p = serde_json::json!({ "setup": setup, "index": index });
    if pattern {
        vec![crate::context_menu::cmd(app, "cam.pattern.delete", "Delete Pattern").with(p)]
    } else {
        vec![crate::context_menu::cmd(app, "cam.manual_nc.delete", "Delete Manual NC").with(p)]
    }
}

/// The menu of a row under an operation, as Fusion's: Edit, and on the tool's row Edit Tool.
pub fn operation_part_items(id: u64, part: &str) -> Vec<crate::ui_kit::Item> {
    use crate::context_menu::act;
    let tab = if part == "tool" { "tool" } else { "selection" };
    let mut items = vec![act("ui.camEdit", "Edit", "settings").with(serde_json::json!({ "operation": id, "tab": tab }))];
    if part == "tool" {
        items.push(act("ui.camEdit", "Edit Tool", "cam_tool_library").with(serde_json::json!({ "operation": id, "tab": "tool" })));
    }
    items
}

/// The browser menus' own actions: Post Process, Clear Toolpath, Machining Time, Show and Hide,
/// Collapse All Children and New Operation for a setup.
pub fn menu_action(app: &mut SolveApp, id: &str, p: &serde_json::Value) {
    use serde_json::Value;
    if crate::manufacture_turning::menu_action(app, id, p) {
        return;
    }
    let setup = p.get("setup").and_then(Value::as_u64);
    let operation = p.get("operation").and_then(Value::as_u64);
    let setups = &app.session.doc.cam.setups;
    // The ids a Show or Hide covers: an operation, a setup and its operations, or all of them.
    let covered: Vec<u64> = match (operation, setup) {
        (Some(op), _) => vec![op],
        (None, Some(s)) => setups.iter().filter(|x| x.id == s).flat_map(|x| std::iter::once(x.id).chain(x.operations.iter().map(|o| o.id))).collect(),
        (None, None) => setups.iter().flat_map(|x| std::iter::once(x.id).chain(x.operations.iter().map(|o| o.id))).collect(),
    };
    match id {
        "ui.camPost" => crate::cam_post_window::open(app, setup, operation),
        "ui.camClear" => match (operation, app.manufacture.generated.as_mut()) {
            (Some(op), Some(g)) => g.operations.retain(|o| o.id != op),
            (None, Some(g)) if setup.is_none_or(|s| s == g.setup) => app.manufacture.generated = None,
            _ => {}
        },
        "ui.camTime" => {
            let params = setup.map_or_else(|| serde_json::json!({}), |s| serde_json::json!({ "setup": s }));
            match app.run("cam.machining_time", params) {
                Ok(reply) => {
                    // An operation's own time, else the setup's.
                    let seconds = operation
                        .and_then(|op| reply["operations"].as_array().and_then(|ops| ops.iter().find(|o| o["id"].as_u64() == Some(op))))
                        .and_then(|o| o["seconds"].as_f64())
                        .unwrap_or_else(|| reply["seconds"].as_f64().unwrap_or_default());
                    app.set_status(tr!(app, "manufacture.machining_time", time = &clock(seconds)), false);
                }
                Err(why) => app.set_status(why, true),
            }
        }
        // A setup's eye is kept as off (`hidden`), an operation's as on (`shown`).
        "ui.camShow" => {
            for i in covered {
                if is_operation(app, i) {
                    app.manufacture.shown.insert(i);
                } else {
                    app.manufacture.hidden.remove(&i);
                }
            }
        }
        "ui.camHide" => {
            for i in covered {
                if is_operation(app, i) {
                    app.manufacture.shown.remove(&i);
                } else {
                    app.manufacture.hidden.insert(i);
                }
            }
        }
        "ui.camCollapse" => {
            let key = p.get("key").and_then(Value::as_str).unwrap_or_default().to_string();
            crate::browser::collapse_children(app, &key);
        }
        "ui.camSimulate" => crate::cam_simulate::start(app, setup, operation),
        "ui.camNewOperation" => {
            let Some(op) = p.get("op").and_then(Value::as_str) else { return };
            if let Some((kind, inputs)) = crate::dialogs_manufacture::start(app, op) {
                let mut d = crate::dialogs::Dialog::new(kind, inputs);
                if let Some(s) = setup {
                    d.extra.insert("setup".into(), serde_json::json!(s));
                }
                app.dialog = Some(d);
            }
        }
        _ => {}
    }
}

/// Open the dialog for a setup or operation (`{"setup": id}` or `{"operation": id}`).
pub fn edit(app: &mut SolveApp, p: &serde_json::Value) {
    let dialog = match (p.get("setup").and_then(serde_json::Value::as_u64), p.get("operation").and_then(serde_json::Value::as_u64)) {
        (Some(id), _) => crate::dialogs_manufacture::for_setup(app, id),
        (_, Some(id)) => crate::dialogs_manufacture::for_operation(app, id),
        _ => None,
    };
    if let Some(mut d) = dialog {
        // The browser's tool or contour selection row opens its tab.
        if let (Some(tab), crate::dialogs::Kind::Cam(c)) = (p.get("tab").and_then(serde_json::Value::as_str), &mut d.kind) {
            crate::dialogs_manufacture::open_tab(c, tab);
        }
        app.dialog = Some(d);
    }
}

/// The generated toolpaths in the Manufacture workspace: cuts solid in the accent colour,
/// rapids thin and dashed, the stock box outlined. Out-of-date paths are drawn faded.
/// The stock's outline, and the work axes at the origin (X, Y and Z in the axis colours).
fn paint_placed(placed: &Placed, painter: &egui::Painter, proj: &crate::viewport::Proj, fade: impl Fn(egui::Color32) -> egui::Color32) {
    let t = solidcraft_theme::Tokens::get();
    // The stock shaded see-through round the model, as Fusion shows it while a setup is edited.
    let fill = fade(t.warning).gamma_multiply(0.12);
    for face in &placed.faces {
        let points: Vec<egui::Pos2> = face.iter().filter_map(|p| proj.to_screen_xyz(*p)).collect();
        if points.len() == face.len() && points.len() > 2 {
            painter.add(egui::Shape::convex_polygon(points, fill, egui::Stroke::NONE));
        }
    }
    let stock = egui::Stroke::new(1.0, fade(t.text_dim));
    for line in &placed.outline {
        let points: Vec<egui::Pos2> = line.iter().filter_map(|p| proj.to_screen_xyz(*p)).collect();
        if points.len() == line.len() && points.len() > 1 {
            painter.add(egui::Shape::line(points, stock));
        }
    }
    let Some(o) = proj.to_screen_xyz(placed.origin) else { return };
    // The axes a fixed length on screen (48 points along each axis's direction), as Fusion draws
    // its work axes: a shaft, a filled head, and the axis's letter past the tip in its colour.
    for (k, (colour, letter)) in [(t.axis_x, "X"), (t.axis_y, "Y"), (t.axis_z, "Z")].into_iter().enumerate() {
        let mut w = [0.0; 3];
        w[k] = 1.0;
        let Some(e) = proj.to_screen_xyz(placed.world(w)) else { continue };
        let d = e - o;
        let len = d.length();
        if len <= 1e-3 {
            continue;
        }
        let dir = d / len;
        let colour = fade(colour);
        let tip = o + dir * 48.0;
        let head = 11.0;
        let base = tip - dir * head;
        let side = egui::vec2(-dir.y, dir.x) * 4.0;
        painter.line_segment([o, base], egui::Stroke::new(2.5, colour));
        painter.add(egui::Shape::convex_polygon(vec![tip, base + side, base - side], colour, egui::Stroke::NONE));
        painter.text(tip + dir * 11.0, egui::Align2::CENTER_CENTER, letter, egui::FontId::proportional(14.0), colour);
    }
}

/// How near (points) the pointer must be to a box point to take it.
const BOX_POINT_REACH: f32 = 9.0;

/// The setup dialog's box points while its origin is on a box point: the 18 points of the stock's
/// or the model's box in the model, and the one the origin is on.
fn box_points(app: &SolveApp) -> Option<(Vec<[f64; 3]>, usize)> {
    let Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Setup(f))) = app.dialog.as_ref().map(|d| &d.kind) else {
        return None;
    };
    let stock = f.box_points()?;
    let reply = app.manufacture.preview.as_ref()?;
    let points: Vec<[f64; 3]> = serde_json::from_value(reply[if stock { "stock_points" } else { "model_points" }].clone()).ok()?;
    (points.len() == solidcraft_engine::doc::cam::StockPoint::ALL.len()).then(|| (points, f.box_point()))
}

/// The box point under `pos`, the nearest within reach.
fn box_point_at(app: &SolveApp, proj: &crate::viewport::Proj, pos: egui::Pos2) -> Option<usize> {
    let (points, _) = box_points(app)?;
    points
        .iter()
        .enumerate()
        .filter_map(|(k, p)| proj.to_screen_xyz(*p).map(|s| (k, cam_plane::distance_f32(s.into(), pos.into()))))
        .filter(|(_, d)| *d <= BOX_POINT_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// Whether a box point is under `pos`: the view then neither lights up nor picks what is behind it.
pub fn owns_pointer(app: &SolveApp, proj: &crate::viewport::Proj, pos: egui::Pos2) -> bool {
    active(app) && box_point_at(app, proj, pos).is_some()
}

/// A click on a box point puts the setup's origin there, as Box Face and Box Point would.
pub fn click_box_point(app: &mut SolveApp, ui: &egui::Ui, proj: &crate::viewport::Proj) {
    if !active(app) || crate::ui_kit::input_blocked() {
        return;
    }
    let clicked = ui.input(|i| i.pointer.primary_clicked().then(|| i.pointer.interact_pos()).flatten());
    let Some(pos) = clicked else { return };
    // Only a click on the view itself, not on the dialog or a panel over it.
    if !ui.max_rect().contains(pos) || crate::shell::covered(app, pos) || app.viewport.dialog_rect.is_some_and(|r| r.contains(pos)) {
        return;
    }
    let Some(k) = box_point_at(app, proj, pos) else { return };
    if let Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Setup(f))) = app.dialog.as_mut().map(|d| &mut d.kind) {
        f.set_box_point(k);
    }
}

/// The box points as dots, the origin's filled, the one under the pointer larger.
fn paint_box_points(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    let Some((points, chosen)) = box_points(app) else { return };
    let t = solidcraft_theme::Tokens::get();
    let hover = painter.ctx().input(|i| i.pointer.hover_pos()).and_then(|p| box_point_at(app, proj, p));
    if hover.is_some() {
        painter.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    for (k, p) in points.iter().enumerate() {
        let Some(s) = proj.to_screen_xyz(*p) else { continue };
        let r = if hover == Some(k) { 6.0 } else { 4.0 };
        let fill = if k == chosen { t.accent } else { t.panel };
        painter.circle(s, r, fill, egui::Stroke::new(1.5, if k == chosen { t.accent } else { t.text }));
    }
}

pub fn paint_toolpaths(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    if !active(app) {
        return;
    }
    // The setup dialog shows its stock and origin as they are typed.
    let setup_open = matches!(app.dialog.as_ref().map(|d| &d.kind), Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Setup(_))));
    if setup_open {
        if let Some(placed) = app.manufacture.preview.as_ref().and_then(Placed::from_reply) {
            paint_placed(&placed, painter, proj, |c| c);
        }
        paint_box_points(app, painter, proj);
        return;
    }
    paint_heights(app, painter, proj);
    paint_chains(app, painter, proj);
    paint_positions(app, painter, proj);
    // While Simulate plays, it draws the stock, toolpath and tool itself.
    if app.manufacture.turn_sim.is_some() {
        crate::cam_simulate_turning::paint(app, painter, proj);
        return;
    }
    if app.manufacture.sim.is_some() {
        crate::cam_simulate::paint(app, painter, proj);
        return;
    }
    // The stock shows while its setup is picked in the browser.
    if let Some((id, reply)) = app.manufacture.picked.as_ref()
        && !app.manufacture.hidden.contains(id)
        && app.session.doc.cam.setup(*id).is_some()
        && let Some(placed) = Placed::from_reply(reply)
    {
        paint_placed(&placed, painter, proj, |c| c);
    }
    let Some(g) = app.manufacture.generated.as_ref() else {
        return;
    };
    let t = solidcraft_theme::Tokens::get();
    let stale = g.stale(app);
    let fade = |c: egui::Color32| if stale { c.gamma_multiply(0.4) } else { c };
    let at = |p: [f64; 3]| proj.to_screen_xyz(p);
    let cut = egui::Stroke::new(1.5, fade(t.accent));
    let rapid = egui::Stroke::new(1.0, fade(t.warning));
    let link = egui::Stroke::new(1.5, fade(t.form_success));
    // A deleted setup's toolpaths go with it.
    if app.session.doc.cam.setup(g.setup).is_none() {
        return;
    }
    // A deleted, suppressed or hidden operation's toolpath is not drawn.
    for op in g.operations.iter().filter(|op| toolpath_shown(app, g.setup, op.id)) {
        let mut last: Option<egui::Pos2> = None;
        for (k, &(p, is_rapid)) in op.points.iter().enumerate() {
            let here = at(p);
            if let (Some(a), Some(b)) = (last, here) {
                if is_rapid {
                    painter.extend(egui::Shape::dashed_line(&[a, b], rapid, 4.0, 3.0));
                } else if op.links.get(k).copied().unwrap_or(false) {
                    // Fusion's: the leads and transitions green, the cuts blue.
                    painter.line_segment([a, b], link);
                } else {
                    painter.line_segment([a, b], cut);
                }
            }
            last = here;
        }
    }
}

/// An operation's heights as Fusion draws them while its Heights tab is open: each a plane over
/// the stock in its own colour, with a tag at a corner naming it and its height.
fn paint_heights(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    // Only while an operation dialog is open (its Heights tab clears them when left).
    if !matches!(app.dialog.as_ref().map(|d| &d.kind), Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Operation(_)))) {
        return;
    }
    let Some(reply) = app.manufacture.heights.as_ref() else { return };
    let Some(levels) = reply["heights"].as_array() else { return };
    let t = solidcraft_theme::Tokens::get();
    let font = egui::FontId::proportional(t.font_body);
    // Side by side heights would hide each other's tags: each takes another corner.
    for (k, level) in levels.iter().enumerate() {
        let name = level["name"].as_str().unwrap_or_default();
        let (colour, label) = match name {
            "clearance" => (t.axis_x, "Clearance"),
            "retract" => (t.warning, "Retract"),
            "feed" => (t.axis_y, "Feed"),
            "top" => (t.axis_z, "Top"),
            _ => (t.accent, "Bottom"),
        };
        let corners: Vec<[f64; 3]> = serde_json::from_value(level["corners"].clone()).unwrap_or_default();
        let screen: Vec<egui::Pos2> = corners.iter().filter_map(|c| proj.to_screen_xyz(*c)).collect();
        if screen.len() != 4 {
            continue;
        }
        let stroke = egui::Stroke::new(1.5, colour);
        painter.add(egui::Shape::closed_line(screen.clone(), stroke));
        let z = level["z"].as_f64().unwrap_or_default();
        let text = format!("{} {}", app.tr_label(label), crate::prefs::show_mm(app, z, 1));
        let at = screen[k % 4];
        let galley = painter.layout_no_wrap(text, font.clone(), t.panel);
        let rect = egui::Rect::from_min_size(at, galley.size() + egui::vec2(8.0, 4.0));
        painter.rect_filled(rect, 2.0, colour);
        painter.galley(rect.min + egui::vec2(4.0, 2.0), galley, t.panel);
    }
}

/// Whether an operation's chain is being edited (its window open in the Geometry tab).
fn editing_chain(app: &SolveApp) -> bool {
    match app.dialog.as_ref().map(|d| &d.kind) {
        Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Operation(f))) => f.chains.editing.is_some(),
        _ => false,
    }
}

/// Each chain loop's arrow on screen: its middle, the way it points and its length. As Fusion's,
/// a fixed size whatever the zoom, set off the line on the tool's side so it does not hide the
/// edge.
fn chain_arrows(app: &SolveApp, proj: &crate::viewport::Proj) -> Vec<(egui::Pos2, egui::Vec2, f32)> {
    let Some(reply) = app.manufacture.chains.as_ref() else { return Vec::new() };
    let size = solidcraft_theme::Tokens::get().control_height * 1.2;
    let loops = reply["chains"].as_array().into_iter().flatten().flat_map(|c| c["loops"].as_array().into_iter().flatten());
    let mut out = Vec::new();
    for l in loops {
        let at: Option<[f64; 3]> = serde_json::from_value(l["arrow"]["at"].clone()).ok();
        let dir: Option<[f64; 3]> = serde_json::from_value(l["arrow"]["dir"].clone()).ok();
        let (Some(at), Some(dir)) = (at, dir) else { continue };
        let tip = [at[0] + dir[0], at[1] + dir[1], at[2] + dir[2]];
        let (Some(a), Some(b)) = (proj.to_screen_xyz(at), proj.to_screen_xyz(tip)) else { continue };
        let way = egui::Vec2::from(cam_plane::unit_f32((b - a).into()));
        if !way.x.is_finite() || !way.y.is_finite() {
            continue;
        }
        let out_dir: Option<[f64; 3]> = serde_json::from_value(l["arrow"]["out"].clone()).ok();
        let off = out_dir
            .and_then(|o| proj.to_screen_xyz([at[0] + o[0], at[1] + o[1], at[2] + o[2]]))
            .map(|p| egui::Vec2::from(cam_plane::unit_f32((p - a).into())))
            .filter(|v| v.x.is_finite() && v.y.is_finite())
            .unwrap_or(egui::Vec2::ZERO);
        out.push((a + off * size * 0.7, way, size));
    }
    out
}

/// The chain being edited: its loops over the model, and on each an arrow the way the tool
/// runs it (Fusion's red arrow). A click on an arrow turns it round ([`click_chain_arrow`]).
fn paint_chains(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    if !editing_chain(app) {
        return;
    }
    let Some(reply) = app.manufacture.chains.as_ref() else { return };
    let t = solidcraft_theme::Tokens::get();
    let loops = reply["chains"].as_array().into_iter().flatten().flat_map(|c| c["loops"].as_array().into_iter().flatten());
    for l in loops {
        let points: Vec<[f64; 3]> = serde_json::from_value(l["points"].clone()).unwrap_or_default();
        let screen: Vec<egui::Pos2> = points.iter().filter_map(|p| proj.to_screen_xyz(*p)).collect();
        if screen.len() >= 2 {
            painter.add(egui::Shape::line(screen, egui::Stroke::new(2.5, t.accent)));
        }
    }
    let hover = painter.ctx().input(|i| i.pointer.hover_pos());
    for (a, way, size) in chain_arrows(app, proj) {
        let hot = hover.is_some_and(|p| p.distance(a) <= size * 0.7);
        if hot {
            painter.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let size = if hot { size * 1.15 } else { size };
        // One solid arrow: a broad shaft and a wide head, edged in the panel colour so it reads
        // over the model and the grid alike.
        let across = egui::vec2(-way.y, way.x);
        let tail = a - way * size * 0.55;
        let neck = a + way * size * 0.1;
        let tip = a + way * size * 0.6;
        let (shaft, head) = (across * size * 0.11, across * size * 0.34);
        // Wound as the old arrow's head (tip, then the minus side): egui fills a convex polygon
        // only one way round, and the other way drew nothing.
        let shaft_points = vec![tail + shaft, neck + shaft, neck - shaft, tail - shaft];
        let head_points = vec![tip, neck - head, neck + head];
        let edge = egui::Stroke::new(1.5, t.panel);
        for (points, stroke) in [(&shaft_points, edge), (&head_points, edge), (&shaft_points, egui::Stroke::NONE), (&head_points, egui::Stroke::NONE)]
        {
            painter.add(egui::Shape::convex_polygon(points.clone(), t.error, stroke));
        }
    }
}

/// A click on a chain's arrow turns it round, as Fusion's: a contour's side changes (outside
/// and inside), any other chain's direction (climb and conventional).
pub fn click_chain_arrow(app: &mut SolveApp, ui: &egui::Ui, proj: &crate::viewport::Proj) {
    if !active(app) || crate::ui_kit::input_blocked() || !editing_chain(app) {
        return;
    }
    let clicked = ui.input(|i| i.pointer.primary_clicked().then(|| i.pointer.interact_pos()).flatten());
    let Some(pos) = clicked else { return };
    if !ui.max_rect().contains(pos) || crate::shell::covered(app, pos) || app.viewport.dialog_rect.is_some_and(|r| r.contains(pos)) {
        return;
    }
    if !chain_arrows(app, proj).iter().any(|(a, _, size)| pos.distance(*a) <= size * 0.7) {
        return;
    }
    if let Some(crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Operation(f))) = app.dialog.as_mut().map(|d| &mut d.kind) {
        f.flip_chain_arrow();
    }
}

/// One click on a setup in the browser: its stock shows (a second click, or a click in the
/// view, hides it again).
pub fn pick_setup(app: &mut SolveApp, id: u64) {
    // One thing picked at a time, as Fusion's: a setup lets go of a picked operation.
    app.manufacture.picked_op = None;
    if app.manufacture.picked.as_ref().is_some_and(|(p, _)| *p == id) {
        app.manufacture.picked = None;
        return;
    }
    if crate::manufacture_turning::is_turning(app, id) {
        app.manufacture.picked = crate::manufacture_turning::preview(app, id).map(|reply| (id, reply));
        return;
    }
    app.manufacture.picked = app.run("cam.setup.preview", serde_json::json!({ "setup": id })).ok().map(|reply| (id, reply));
}

/// One click on an operation in the browser shows its toolpath; another lets it go.
pub fn pick_operation(app: &mut SolveApp, id: u64) {
    let m = &mut app.manufacture;
    // One thing picked at a time: an operation lets go of a picked setup.
    m.picked = None;
    m.picked_op = if m.picked_op == Some(id) { None } else { Some(id) };
}

/// Whether `id` is an operation's (not a setup's).
fn is_operation(app: &SolveApp, id: u64) -> bool {
    app.session.doc.cam.setups.iter().any(|s| s.operations.iter().any(|o| o.id == id)) || crate::manufacture_turning::setup_of(app, id).is_some()
}

/// A click in the view with nothing open lets go of the picked setup and operation.
/// `clicked`: the view's own click (not one on a panel or window over it).
pub fn click_off(app: &mut SolveApp, clicked: bool) {
    let picked = app.manufacture.picked.is_some() || app.manufacture.picked_op.is_some();
    if picked && app.dialog.is_none() && clicked {
        app.manufacture.picked = None;
        app.manufacture.picked_op = None;
    }
}

/// The Linking tab's positions, as Fusion shows them: each picked one as a dot on the model, and
/// while one is being picked, a blue cross where a click would put it.
fn paint_positions(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    let Some(d) = app.dialog.as_ref() else { return };
    if !matches!(&d.kind, crate::dialogs::Kind::Cam(crate::dialogs_manufacture::Cam::Operation(_))) || d.inputs.len() < 2 {
        return;
    }
    let t = solidcraft_theme::Tokens::get();
    let world = |sel: &solidcraft_engine::Sel| -> Option<[f64; 3]> {
        use solidcraft_engine::Sel;
        match sel {
            Sel::Vertex { point, .. } | Sel::Face { point, .. } | Sel::Edge { point, .. } => Some([point.x, point.y, point.z]),
            Sel::SketchPoint { id } => {
                let (sk, pt) = id.split_once(':')?;
                let st = crate::open_meshing::shown_world(app);
                solidcraft_engine::doc::construct::sketch_point_position(&st, sk.parse().ok()?, pt).map(|p| [p.x, p.y, p.z])
            }
            _ => None,
        }
    };
    for k in 1..d.inputs.len() {
        for sel in crate::selection::items(&d.inputs, k) {
            if let Some(at) = world(sel).and_then(|p| proj.to_screen_xyz(p)) {
                painter.circle(at, 5.0, t.panel, egui::Stroke::new(1.5, t.text));
            }
        }
    }
    // Picking a position: the cross follows the point under the pointer.
    if (1..d.inputs.len()).contains(&d.active) {
        use crate::viewport::Hit;
        let under = match app.viewport.hover.as_ref() {
            Some(Hit::Vertex { point, .. } | Hit::Edge { point, .. } | Hit::Face { point, .. }) => Some([point.x, point.y, point.z]),
            _ => None,
        };
        if let Some(at) = under.and_then(|p| proj.to_screen_xyz(p)) {
            let s = 6.0;
            let stroke = egui::Stroke::new(2.0, t.axis_z);
            painter.line_segment([at - egui::vec2(s, s), at + egui::vec2(s, s)], stroke);
            painter.line_segment([at + egui::vec2(-s, s), at + egui::vec2(s, -s)], stroke);
        }
    }
}

/// Seconds as h:mm:ss (or m:ss).
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Why a Manufacture tab can't be opened yet, or `None` when it can.
pub fn tab_unavailable(app: &SolveApp, tab: &str) -> Option<String> {
    crate::workspace::MANUFACTURE_TABS_COMING.contains(&tab).then(|| tr!(app, "manufacture.tab_coming").to_string())
}

#[cfg(test)]
mod tests {
    use crate::scenario::Harness;

    /// The Workspace menu lists Manufacture right under Design; entering it shows the CAM tabs
    /// on Milling, and Design brings the model's tabs back.
    #[test]
    fn manufacture_is_entered_from_the_workspace_menu_and_left_for_design() {
        let mut h = Harness::new();
        let items = crate::context_menu::items(&h.app, &crate::context_menu::Target::Workspace);
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        let design = ids.iter().position(|id| *id == "ui.workspace.design").unwrap();
        assert_eq!(ids.get(design + 1), Some(&"ui.workspace.manufacture"), "{ids:?}");

        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        assert!(super::active(&h.app));
        assert_eq!(h.app.ui.tab, "CAM MILLING");
        assert_eq!(crate::workspace::visible_tabs(&h.app), crate::workspace::MANUFACTURE_TABS);
        h.frames(2);
        assert!(h.widget("Milling").is_some());

        crate::workspace::enter(&mut h.app, "design").unwrap();
        assert!(!super::active(&h.app));
        assert!(crate::workspace::visible_tabs(&h.app).contains(&"MODEL"));
    }

    /// Milling, Turning (CAM phase 3) and Fabrication open; the other CAM tabs are listed but
    /// say they are coming.
    #[test]
    fn only_milling_opens_and_the_other_cam_tabs_are_coming() {
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        assert_eq!(super::tab_unavailable(&h.app, "CAM MILLING"), None);
        // PureCAD, CAM phase 3: Turning opens too, with its working commands.
        assert_eq!(super::tab_unavailable(&h.app, "CAM TURNING"), None);
        let turning: Vec<_> = solidcraft_engine::command_specs().into_iter().filter(|c| c.tab == "CAM TURNING").collect();
        assert!(turning.len() >= 12, "{}", turning.len());
        for command in turning {
            assert!(!crate::toolbar::coming_soon(&h.app, command), "{}", command.id);
        }
        assert_eq!(super::tab_unavailable(&h.app, "CAM FABRICATION"), None);
        for tab in crate::workspace::MANUFACTURE_TABS_COMING {
            assert!(super::tab_unavailable(&h.app, tab).is_some(), "{tab}");
        }
    }

    /// The Manufacture buttons the CAM engine runs work; every other one is planned: faded,
    /// coming soon, and changing nothing.
    #[test]
    fn manufacture_buttons_work_or_are_planned() {
        const WORKING: &[&str] = &[
            "cam.setup.new",
            "cam.2d.face",
            "cam.2d.contour",
            "cam.2d.pocket",
            "cam.2d.adaptive",
            "cam.2d.slot",
            "cam.2d.trace",
            "cam.2d.thread",
            "cam.2d.bore",
            "cam.2d.circular",
            "cam.2d.engrave",
            "cam.2d.chamfer",
            "cam.drill",
            "cam.3d.adaptive",
            "cam.3d.pocket",
            "cam.3d.steep_shallow",
            "cam.3d.parallel",
            "cam.3d.contour",
            "cam.3d.horizontal",
            "cam.3d.spiral",
            "cam.3d.radial",
            "cam.3d.scallop",
            "cam.3d.pencil",
            "cam.pattern.new",
            "cam.manual_nc",
            "cam.generate",
            "cam.simulate",
            "cam.post",
            "cam.nc_program.new",
            "cam.drill.recognize",
            "cam.posts",
            "cam.setup_sheet",
            "cam.machining_time",
            "cam.tools",
        ];
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        let before = serde_json::to_value(&h.app.session.doc).unwrap();
        for command in solidcraft_engine::command_specs().into_iter().filter(|c| c.tab == "CAM MILLING") {
            assert_eq!(crate::toolbar::coming_soon(&h.app, command), !WORKING.contains(&command.id), "{}", command.id);
        }
        // Fabrication's buttons all work: its own and the actions it shares with Milling.
        let specs = solidcraft_engine::command_specs();
        for panel in ["SETUP", "CUTTING", "ACTIONS", "MANAGE"] {
            let (commands, _) = crate::workspace::layout("CAM FABRICATION", panel, &specs).unwrap();
            assert!(!commands.is_empty(), "{panel}");
            for command in commands {
                assert!(!crate::toolbar::coming_soon(&h.app, command), "{}", command.id);
            }
        }
        assert_eq!(serde_json::to_value(&h.app.session.doc).unwrap(), before);
    }
    /// The 3D operations' Geometry tab (machining boundary, rest machining) and Passes rows reach
    /// the command as its `surface3d` settings, and the operation keeps them (PureCAD's CAM phase
    /// 2).
    #[test]
    fn a_3d_forms_boundary_rest_and_passes_reach_the_operation() {
        use crate::dialogs::Kind;
        use crate::dialogs_manufacture::{Cam, OpTab, commands, start};
        use solidcraft_engine::doc::cam::CamOperationKind;
        use solidcraft_engine::doc::cam_3d::{BoundaryMode, Containment, RestSource};
        let mut h = Harness::new();
        h.app.session.execute("solid.box", &serde_json::json!({"length": 40, "width": 30, "height": 10})).unwrap();
        h.app.session.execute("cam.setup.new", &serde_json::json!({})).unwrap();
        for id in ["cam.3d.scallop", "cam.3d.pencil", "cam.3d.steep_shallow", "cam.3d.radial"] {
            let Some((Kind::Cam(Cam::Operation(mut f)), inputs)) = start(&h.app, id) else { panic!("{id} opens no form") };
            // Fusion's tabs: Tool, Geometry, Heights, Passes, Linking.
            assert_eq!(OpTab::of(f.op).len(), 5, "{id}");
            f.surface.boundary = BoundaryMode::ALL.iter().position(|b| *b == BoundaryMode::Silhouette).unwrap();
            f.surface.containment = Containment::ALL.iter().position(|c| *c == Containment::Inside).unwrap();
            f.surface.rest = RestSource::ALL.iter().position(|r| *r == RestSource::PreviousOperations).unwrap();
            f.surface.overlap = "1.5".into();
            f.surface.stepovers = "2".into();
            f.surface.end_angle = "90".into();
            let cam = Cam::Operation(f);
            let cmds = commands(&h.app, &cam, &inputs, &serde_json::Map::new()).unwrap();
            let (cmd, args) = cmds.last().unwrap();
            assert_eq!(cmd, id);
            assert_eq!(args["surface3d"]["boundary"], "silhouette", "{args}");
            assert_eq!(args["surface3d"]["containment"], "inside");
            h.app.session.execute(cmd, args).unwrap();
            let op = h.app.session.doc.cam.setups[0].operations.last().unwrap();
            let CamOperationKind::Surface3d { options, .. } = &op.kind else { panic!("{id} made no 3D operation") };
            assert_eq!(
                (options.boundary, options.containment, options.rest),
                (BoundaryMode::Silhouette, Containment::Inside, RestSource::PreviousOperations)
            );
            match id {
                "cam.3d.pencil" => assert_eq!(options.stepovers, 2),
                "cam.3d.steep_shallow" => assert_eq!(options.overlap, 1.5),
                "cam.3d.radial" => assert_eq!(options.end_angle, Some(90.0)),
                _ => {}
            }
            // Opened again, the form shows what was kept.
            let again = crate::dialogs_cam_3d::fields(&h.app, Some(op));
            assert_eq!(again.containment, 0);
        }
    }
}
