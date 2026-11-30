//! PureCAD's Manufacture workspace: CAM's ribbon and browser over Design's model view.
//!
//! The workspace is presentation only: it is shown while the ribbon is on one of its tabs
//! ([`crate::workspace::MANUFACTURE_TABS`]), keeps nothing in the design, and leaves the model,
//! the selection and the camera as they are. Its commands are registered by the engine
//! (`cam_ui.rs`); until the CAM engine arrives they are planned, so they are faded and say they
//! are coming soon.

use crate::SolveApp;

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
    app.ui.sketch_return_tab = None;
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
    pub seconds: f64,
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
                    seconds: op["time"].as_f64().unwrap_or_default(),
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

/// Generate, Post Process and Machining Time: run at once from the ribbon. Returns whether `id`
/// was one of them.
pub fn start_action(app: &mut SolveApp, id: &str) -> bool {
    match id {
        "cam.generate" => {
            generate(app, None);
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
        "cam.post" => {
            let Some(setup) = app.session.doc.cam.setups.last().cloned() else {
                app.set_status(tr!(app, "manufacture.no_setup"), true);
                return true;
            };
            let ext = solidcraft_engine::cam::dialect(&setup.dialect).map_or("nc", |d| d.extension());
            let name = format!("{}.{ext}", setup.program.number);
            app.pick_save_command(&name, &[ext], "cam.post", serde_json::json!({ "setup": setup.id }));
            true
        }
        _ => false,
    }
}

/// Generate a setup's toolpaths (none: the last setup) and keep them for the view.
pub fn generate(app: &mut SolveApp, setup: Option<u64>) {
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

/// A setup's right-click menu: Edit, Generate, Post Process, Delete.
pub fn setup_items(app: &SolveApp, id: u64) -> Vec<crate::ui_kit::Item> {
    use crate::context_menu::{act, cmd};
    vec![
        act("ui.camEdit", "Edit Setup", "cam_setup").with(serde_json::json!({ "setup": id })),
        act("ui.camGenerate", "Generate", "cam_generate").with(serde_json::json!({ "setup": id })),
        cmd(app, "cam.setup.delete", "Delete Setup").with(serde_json::json!({ "setup": id })),
    ]
}

/// An operation's right-click menu: Edit, Delete.
pub fn operation_items(app: &SolveApp, id: u64) -> Vec<crate::ui_kit::Item> {
    use crate::context_menu::{act, cmd};
    vec![
        act("ui.camEdit", "Edit Operation", "cam_2d_contour").with(serde_json::json!({ "operation": id })),
        cmd(app, "cam.operation.delete", "Delete Operation").with(serde_json::json!({ "operation": id })),
    ]
}

/// Open the dialog for a setup or operation (`{"setup": id}` or `{"operation": id}`).
pub fn edit(app: &mut SolveApp, p: &serde_json::Value) {
    let dialog = match (p.get("setup").and_then(serde_json::Value::as_u64), p.get("operation").and_then(serde_json::Value::as_u64)) {
        (Some(id), _) => crate::dialogs_manufacture::for_setup(app, id),
        (_, Some(id)) => crate::dialogs_manufacture::for_operation(app, id),
        _ => None,
    };
    if let Some(d) = dialog {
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
    // The axes a fixed length on screen: 40 points, measured along each axis's direction.
    for (k, colour) in [t.axis_x, t.axis_y, t.axis_z].into_iter().enumerate() {
        let mut w = [0.0; 3];
        w[k] = 1.0;
        if let Some(e) = proj.to_screen_xyz(placed.world(w)) {
            let d = e - o;
            let len = d.length();
            if len > 1e-3 {
                painter.arrow(o, d / len * 40.0, egui::Stroke::new(2.0, fade(colour)));
            }
        }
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
        return;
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
    paint_placed(&g.placed, painter, proj, fade);
    for op in &g.operations {
        let mut last: Option<egui::Pos2> = None;
        for &(p, is_rapid) in &op.points {
            let here = at(p);
            if let (Some(a), Some(b)) = (last, here) {
                if is_rapid {
                    painter.extend(egui::Shape::dashed_line(&[a, b], rapid, 4.0, 3.0));
                } else {
                    painter.line_segment([a, b], cut);
                }
            }
            last = here;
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

    /// Only Milling opens for now; the other CAM tabs are listed but say they are coming.
    #[test]
    fn only_milling_opens_and_the_other_cam_tabs_are_coming() {
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        assert_eq!(super::tab_unavailable(&h.app, "CAM MILLING"), None);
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
            "cam.drill",
            "cam.generate",
            "cam.post",
            "cam.machining_time",
            "cam.tools",
        ];
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        let before = serde_json::to_value(&h.app.session.doc).unwrap();
        for command in solidcraft_engine::command_specs().into_iter().filter(|c| c.tab == "CAM MILLING") {
            assert_eq!(crate::toolbar::coming_soon(&h.app, command), !WORKING.contains(&command.id), "{}", command.id);
        }
        assert_eq!(serde_json::to_value(&h.app.session.doc).unwrap(), before);
    }
}
