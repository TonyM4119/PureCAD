//! The NC Program window that Post Process opens, laid out as Fusion's: a Settings tab (the
//! post-processor, the program's name, file name, comment and units, and the post's
//! properties) and an Operations tab (the setup's operations, each ticked to be posted). Post
//! asks where to save the file and runs `cam.post` with these choices for this run only; the
//! setup keeps its own.
//!
//! Only the properties PureCAD's posts act on are listed; Fusion's machine-specific ones (a
//! Haas's park position or machine type) belong to Autodesk's posts and are not copied.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::SolveApp;

/// What the window shows and the choices made in it.
#[derive(Clone)]
pub struct PostWindow {
    pub setup: u64,
    /// 0 Settings, 1 Operations.
    tab: usize,
    /// An index into `solidcraft_engine::cam::dialects()`.
    dialect: usize,
    program: String,
    file: String,
    comment: String,
    /// 0 document units, 1 inches, 2 millimetres.
    units: usize,
    line_numbers: bool,
    comments: bool,
    arcs: bool,
    arc_tolerance: String,
    /// 0 the post's default, 1 yes, 2 no.
    tool_length_offset: usize,
    canned_cycles: bool,
    probe_work_zero: bool,
    /// Techno HDS's Preferences (shown for that post only): park at the end, in machine
    /// coordinates, and where.
    park_at_end: bool,
    park_machine: bool,
    park: [String; 3],
    /// Fusion's Save in the document: these choices kept in the setup for next time.
    keep: bool,
    /// The setup has never had Techno settings: the user defaults fill them on first show.
    fresh_park: bool,
    /// The setup's post settings were never changed: the Post Library's defaults for the post
    /// fill them on first show.
    fresh_props: bool,
    /// The ⋮ menu's Edit Expression box, while open.
    expression: Option<(String, String)>,
    /// Fusion's Output folder: Post writes the program there, with no save dialog. Empty: Post
    /// asks where to save.
    folder: String,
    /// Browse was pressed: the folder picker opens after this frame.
    browse: bool,
    /// Post found a file of that name in the Output folder: the path and the post's parameters,
    /// waiting for Yes in the overwrite question.
    overwrite: Option<(String, serde_json::Value)>,
    /// The operations to post, by id.
    ticked: BTreeSet<u64>,
    /// Why Post cannot go ahead, shown under the rows.
    error: Option<String>,
}

/// Opens the window for `setup` (else the last one); from an operation's menu only that
/// operation is ticked, as Fusion's, else every one that is not suppressed.
pub fn open(app: &mut SolveApp, setup: Option<u64>, operation: Option<u64>) {
    let setups = &app.session.doc.cam.setups;
    let of_op = operation.and_then(|op| setups.iter().find(|s| s.operations.iter().any(|o| o.id == op)));
    let Some(s) = of_op.or_else(|| setup.and_then(|id| setups.iter().find(|s| s.id == id))).or(setups.last()) else {
        app.set_status(tr!(app, "manufacture.no_setup"), true);
        return;
    };
    let dialects = solidcraft_engine::cam::dialects();
    let dialect = dialects.iter().position(|d| d.id() == s.dialect).unwrap_or(0);
    let ticked = match operation {
        Some(op) => BTreeSet::from([op]),
        None => s.operations.iter().filter(|o| !o.suppressed).map(|o| o.id).collect(),
    };
    let p = &s.post;
    let window = PostWindow {
        setup: s.id,
        tab: 0,
        dialect,
        program: s.program.number.clone(),
        file: s.program.number.clone(),
        comment: s.program.comment.clone(),
        units: if p.units == solidcraft_engine::cam::Units::Inches { 1 } else { 2 },
        line_numbers: p.line_numbers,
        comments: p.comments,
        arcs: p.arcs,
        arc_tolerance: crate::dialogs_tool_library::shown_len(app, p.arc_tolerance),
        tool_length_offset: match p.tool_length_offset {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        canned_cycles: p.canned_cycles,
        probe_work_zero: p.probe_work_zero,
        park_at_end: p.techno.park_at_end,
        park_machine: p.techno.park_machine_coordinates,
        park: p.techno.park.map(|v| crate::dialogs_tool_library::shown_len(app, v)),
        keep: true,
        fresh_park: p.techno == solidcraft_engine::cam::TechnoSettings::default(),
        fresh_props: solidcraft_engine::cam::PostSettings { techno: p.techno, ..Default::default() } == *p,
        expression: None,
        folder: String::new(),
        browse: false,
        overwrite: None,
        ticked,
        error: None,
    };
    app.manufacture.post = Some(window);
}

/// The window, each frame while it is open.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut w) = app.manufacture.post.take() else { return };
    // The setup was deleted while the window was open.
    let Some(setup) = app.session.doc.cam.setup(w.setup).cloned() else { return };
    let title = app.tr_label("NC Program").to_string();
    let (post, cancel) = (app.tr_label("Post").to_string(), app.tr_label("Cancel").to_string());
    // A setup never given Techno settings starts from the user defaults (the ⋮ menus).
    if std::mem::take(&mut w.fresh_props)
        && let Some(post) = solidcraft_engine::cam::dialects().get(w.dialect)
        && let Some(d) = crate::cam_post_library::saved_settings(ctx, post.id())
    {
        w.units = if d.units == solidcraft_engine::cam::Units::Inches { 1 } else { 2 };
        w.line_numbers = d.line_numbers;
        w.comments = d.comments;
        w.arcs = d.arcs;
        w.arc_tolerance = crate::dialogs_tool_library::shown_len(app, d.arc_tolerance);
        w.tool_length_offset = match d.tool_length_offset {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        };
        w.canned_cycles = d.canned_cycles;
    }
    if std::mem::take(&mut w.fresh_park) {
        for p in ["park_at_end", "park_machine_coordinates", "park_x", "park_y", "park_z"] {
            if let (Some(v), Some(mut r)) = (crate::cam_field_menu::user_default(ctx, KIND, p), park_field(&mut w, p)) {
                r.set(&v);
            }
        }
    }
    if w.folder.is_empty() {
        w.folder = ctx.data_mut(|d| d.get_persisted::<String>(folder_id())).unwrap_or_else(desktop);
    }
    // Post found the program already in the Output folder: ask first, as Fusion does.
    if let Some((path, params)) = w.overwrite.clone() {
        let ask = app.tr_label("Overwrite the following file?").to_string();
        let (yes, no) = (app.tr_label("Yes").to_string(), app.tr_label("No").to_string());
        let file = std::path::Path::new(&path).file_name().map_or(path.clone(), |f| f.to_string_lossy().into_owned());
        let line = format!("- {} : {file}", w.program.trim());
        let (closed, action) = crate::ui_kit::Confirm::new(egui::Id::unique("sc_cam_nc_overwrite"), "status_warning", &title)
            .actions(&yes, &no, None)
            .show(ctx, true, |ui| {
                ui.label(&ask);
                ui.label(&line);
            });
        if action == crate::ui_kit::Action::Ok {
            w.overwrite = None;
            if post_to(app, &path, params, &mut w) {
                return;
            }
        } else if closed || action == crate::ui_kit::Action::Cancel {
            w.overwrite = None;
        }
        app.manufacture.post = Some(w);
        return;
    }
    let valid = !w.ticked.is_empty();
    let (closed, action) = crate::ui_kit::Window::new(egui::Id::unique("sc_cam_nc_program"), "cam_post", &title)
        .cards(2.6)
        .resizable()
        .fields()
        .actions(&post, &cancel, None)
        .show(ctx, valid, |ui| {
            let labels = [app.tr_label("Settings"), app.tr_label("Operations")];
            let config = crate::ui_kit::Segments { page_switch: true, compact: true, ..Default::default() };
            crate::ui_kit::segmented(ui, &mut w.tab, &labels, config);
            if w.tab == 0 {
                settings_tab(app, ui, &mut w);
            } else {
                operations_tab(app, ui, &mut w, &setup);
            }
            if let Some(why) = &w.error {
                crate::ui_kit::status_line(ui, why, crate::ui_kit::StatusTone::Error);
            }
        });
    if action == crate::ui_kit::Action::Ok {
        match args(app, &w, &setup) {
            Ok(params) => {
                // Kept in the setup first, so the next NC Program window opens with them.
                if w.keep {
                    let keep = json!({ "setup": setup.id, "dialect": params["dialect"], "post_settings": params["settings"] });
                    if let Err(e) = app.run("cam.setup.edit", keep) {
                        w.error = Some(e);
                        app.manufacture.post = Some(w);
                        return;
                    }
                }
                let ext = solidcraft_engine::cam::dialects().get(w.dialect).map_or("nc", |d| d.extension());
                let stem = if w.file.trim().is_empty() { w.program.trim() } else { w.file.trim() };
                let name = format!("{stem}.{ext}");
                let folder = w.folder.trim().trim_end_matches(['/', '\\']).to_string();
                if folder.is_empty() {
                    app.pick_save_command(&name, &[ext], "cam.post", params);
                    return;
                }
                // Straight into the Output folder, as Fusion's Post: no save dialog.
                ctx.data_mut(|d| d.insert_persisted(folder_id(), folder.clone()));
                let path = format!("{folder}{}{name}", std::path::MAIN_SEPARATOR);
                if std::path::Path::new(&path).exists() {
                    w.overwrite = Some((path, params));
                } else if post_to(app, &path, params, &mut w) {
                    return;
                }
            }
            Err(why) => w.error = Some(why),
        }
    } else if closed || action == crate::ui_kit::Action::Cancel {
        return;
    }
    let browse = std::mem::take(&mut w.browse);
    let current = w.folder.clone();
    app.manufacture.post = Some(w);
    if browse {
        app.pick_folder(&current, |app, picked| {
            if let (Some(folder), Some(w)) = (picked, app.manufacture.post.as_mut()) {
                w.folder = folder;
            }
        });
    }
}

/// Posts into `path`; true when written, otherwise the error is shown in the window.
fn post_to(app: &mut SolveApp, path: &str, mut params: serde_json::Value, w: &mut PostWindow) -> bool {
    params["path"] = json!(path);
    match app.run("cam.post", params) {
        Ok(_) => {
            app.set_status(format!("{}: {path}", app.tr_label("Posted")), false);
            true
        }
        Err(e) => {
            w.error = Some(e);
            false
        }
    }
}

/// Where the last Output folder is remembered between runs.
fn folder_id() -> egui::Id {
    egui::Id::unique("sc_cam_nc_output_folder")
}

/// The Desktop folder, Fusion's first Output folder, when there is one.
fn desktop() -> String {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    if home.is_empty() {
        return String::new();
    }
    let d = std::path::Path::new(&home).join("Desktop");
    if d.is_dir() { d.to_string_lossy().into_owned() } else { home }
}

fn settings_tab(app: &SolveApp, ui: &mut egui::Ui, w: &mut PostWindow) {
    // Two columns, as Fusion's: the post and the program on the left, the post's properties on
    // the right.
    ui.columns(2, |cols| {
        if let [left, right] = cols {
            left_column(app, left, w);
            right_column(app, right, w);
        }
    });
}

fn left_column(app: &SolveApp, ui: &mut egui::Ui, w: &mut PostWindow) {
    let dialects = solidcraft_engine::cam::dialects();
    let names: Vec<&str> = dialects.iter().map(|d| d.label()).collect();
    crate::ui_kit::section(ui, "cam_nc_machine", "Machine and post", true, |ui| {
        crate::ui_kit::choice_row(ui, "Post", "cam_nc_dialect", &mut w.dialect, &names);
    });
    crate::ui_kit::section(ui, "cam_nc_program", "Program", true, |ui| {
        crate::ui_kit::text_row(ui, "Name/number", &mut w.program, "");
        crate::ui_kit::text_row(ui, "File name", &mut w.file, "");
        crate::ui_kit::text_row(ui, "Comment", &mut w.comment, "");
        crate::ui_kit::text_row(ui, "Output folder", &mut w.folder, "");
        crate::ui_kit::row(ui, "", |ui| {
            if crate::ui_kit::button(ui, tr!(app, "prefs.folder_browse"), crate::ui_kit::Button::Enabled(true)).clicked() {
                w.browse = true;
            }
        });
        let ext = dialects.get(w.dialect).map_or("nc", |d| d.extension());
        crate::ui_kit::value_row(ui, "NC extension", &format!(".{ext}"));
        let units = [app.tr_label("Document units"), app.tr_label("Inches"), app.tr_label("Millimetres")];
        crate::ui_kit::choice_row(ui, "Unit", "cam_nc_units", &mut w.units, &units);
    });
    crate::ui_kit::section(ui, "cam_nc_keep", "Save in the document", true, |ui| {
        crate::ui_kit::row(ui, app.tr_label("Save in the setup"), |ui| ui.checkbox(&mut w.keep, ""));
    });
}

fn right_column(app: &SolveApp, ui: &mut egui::Ui, w: &mut PostWindow) {
    let dialects = solidcraft_engine::cam::dialects();
    // The Techno router's own properties: the other posts have none of them.
    if dialects.get(w.dialect).is_some_and(|d| d.id() == "techno_hds") {
        crate::ui_kit::section(ui, "cam_nc_techno", "Preferences", true, |ui| {
            // Each with the ⋮ menu (Save as User Default and the rest), as an operation's fields;
            // the checkboxes carry their whole label, which is long.
            crate::cam_field_menu::rows(ui, |ui| {
                let label = "Park at end of program";
                crate::cam_field_menu::check_wide(ui, app.tr_label(label), label, &mut w.park_at_end);
                if w.park_at_end {
                    let label = "End park uses machine coordinates (UAO,1)";
                    crate::cam_field_menu::check_wide(ui, app.tr_label(label), label, &mut w.park_machine);
                    let [x, y, z] = &mut w.park;
                    crate::cam_field_menu::expr_row(ui, "End park X", x);
                    crate::cam_field_menu::expr_row(ui, "End park Y", y);
                    crate::cam_field_menu::expr_row(ui, "End park Z", z);
                }
            });
            let mut system = w.clone();
            system.park_at_end = false;
            system.park_machine = true;
            system.park = std::array::from_fn(|_| crate::dialogs_tool_library::shown_len(app, 0.0));
            crate::dialogs_manufacture::run_field_menus(app, ui, KIND, w, park_param, park_field, move || system.clone(), |w| &mut w.expression);
        });
    }
    let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| {
        crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.checkbox(on, ""));
    };
    crate::ui_kit::section(ui, "cam_nc_formats", "Formats", true, |ui| {
        check(ui, "Use sequence numbers", &mut w.line_numbers);
        check(ui, "Show notes", &mut w.comments);
    });
    crate::ui_kit::section(ui, "cam_nc_builtin", "Built-in", true, |ui| {
        check(ui, "Output arcs", &mut w.arcs);
        crate::ui_kit::expr_row(ui, "Arc tolerance", &mut w.arc_tolerance);
        let offsets = [app.tr_label("Post default"), app.tr_label("Yes"), app.tr_label("No")];
        crate::ui_kit::choice_row(ui, "Tool length offset", "cam_nc_tlo", &mut w.tool_length_offset, &offsets);
        check(ui, "Use canned cycles", &mut w.canned_cycles);
        check(ui, "Probe work zero", &mut w.probe_work_zero);
    });
}

/// Where the park rows' user defaults are kept: the Techno post's, whatever the setup.
const KIND: &str = "nc_program.techno_hds";

/// The parameter of each park row, by its English label.
fn park_param(label: &str) -> Option<&'static str> {
    match label {
        "Park at end of program" => Some("park_at_end"),
        "End park uses machine coordinates (UAO,1)" => Some("park_machine_coordinates"),
        "End park X" => Some("park_x"),
        "End park Y" => Some("park_y"),
        "End park Z" => Some("park_z"),
        _ => None,
    }
}

fn park_field<'a>(w: &'a mut PostWindow, param: &str) -> Option<crate::cam_field_menu::FieldRef<'a>> {
    use crate::cam_field_menu::FieldRef::{Flag, Text};
    let [x, y, z] = &mut w.park;
    Some(match param {
        "park_at_end" => Flag(&mut w.park_at_end),
        "park_machine_coordinates" => Flag(&mut w.park_machine),
        "park_x" => Text(x),
        "park_y" => Text(y),
        "park_z" => Text(z),
        _ => return None,
    })
}

/// The setup and its operations, each with a tick, and what Fusion's table lists for them:
/// the setup, the work offset and the tool.
fn operations_tab(app: &SolveApp, ui: &mut egui::Ui, w: &mut PostWindow, setup: &solidcraft_engine::doc::cam::CamSetup) {
    let t = solidcraft_theme::Tokens::get();
    let all: Vec<u64> = setup.operations.iter().map(|o| o.id).collect();
    let mut every = !all.is_empty() && all.iter().all(|id| w.ticked.contains(id));
    crate::ui_kit::section(ui, "cam_nc_operations", "Operations", true, |ui| {
        if ui.checkbox(&mut every, egui::RichText::new(&setup.name).strong()).changed() {
            w.ticked = if every { all.iter().copied().collect() } else { BTreeSet::new() };
        }
        let offset = format!("G{}", 53 + u32::from(setup.program.work_offset.max(1)));
        for op in &setup.operations {
            ui.horizontal(|ui| {
                ui.add_space(t.space_16);
                let mut on = w.ticked.contains(&op.id);
                if ui.checkbox(&mut on, &op.name).changed() {
                    if on {
                        w.ticked.insert(op.id);
                    } else {
                        w.ticked.remove(&op.id);
                    }
                }
            });
            let tool = format!("T{} {}", op.tool.number, op.tool.name);
            ui.horizontal(|ui| {
                ui.add_space(t.space_16 * 2.5);
                let text = format!(
                    "{}: {} · {}: {} · {}: {}",
                    app.tr_label("Setup"),
                    setup.name,
                    app.tr_label("Work Offset"),
                    offset,
                    app.tr_label("Tool"),
                    tool
                );
                ui.label(egui::RichText::new(text).size(t.font_small).color(t.text_dim));
            });
        }
    });
    if w.ticked.is_empty() {
        crate::ui_kit::status_line(ui, app.tr_label("Tick an operation to post"), crate::ui_kit::StatusTone::Dim);
    }
}

/// The `cam.post` parameters for this run, without the path the save dialog adds.
fn args(app: &SolveApp, w: &PostWindow, setup: &solidcraft_engine::doc::cam::CamSetup) -> Result<Value, String> {
    let dialect = solidcraft_engine::cam::dialects().get(w.dialect).map(|d| d.id().to_string()).unwrap_or_else(|| setup.dialect.clone());
    let doc_inches = crate::prefs::unit_scale(&app.session.doc.units).1 == "in";
    let inches = match w.units {
        0 => doc_inches,
        1 => true,
        _ => false,
    };
    let scale = crate::prefs::unit_scale(&app.session.doc.units).0;
    let tolerance = crate::prefs::parse_length_mm(&w.arc_tolerance, scale)
        .filter(|v| *v > 0.0 && *v <= 10.0)
        .ok_or_else(|| format!("{}: {}", app.tr_label("Arc tolerance"), w.arc_tolerance))?;
    let mut settings = Map::new();
    settings.insert("units".into(), json!(if inches { "inches" } else { "millimetres" }));
    settings.insert("line_numbers".into(), json!(w.line_numbers));
    settings.insert("comments".into(), json!(w.comments));
    settings.insert("arcs".into(), json!(w.arcs));
    settings.insert("arc_tolerance".into(), json!(tolerance));
    settings.insert(
        "tool_length_offset".into(),
        match w.tool_length_offset {
            1 => json!(true),
            2 => json!(false),
            _ => Value::Null,
        },
    );
    settings.insert("canned_cycles".into(), json!(w.canned_cycles));
    settings.insert("probe_work_zero".into(), json!(w.probe_work_zero));
    let mut park = [0.0; 3];
    for (k, (text, label)) in w.park.iter().zip(["End park X", "End park Y", "End park Z"]).enumerate() {
        let text = if text.trim().is_empty() { "0" } else { text.as_str() };
        park[k] = crate::prefs::parse_length_mm(text, scale).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))?;
    }
    settings.insert("techno".into(), json!({ "park_at_end": w.park_at_end, "park_machine_coordinates": w.park_machine, "park": park }));
    // In the setup's order.
    let operations: Vec<u64> = setup.operations.iter().map(|o| o.id).filter(|id| w.ticked.contains(id)).collect();
    if operations.is_empty() {
        return Err(app.tr_label("Tick an operation to post").to_string());
    }
    Ok(json!({
        "setup": setup.id,
        "dialect": dialect,
        "operations": operations,
        "settings": Value::Object(settings),
        "program": w.program.trim(),
        "comment": w.comment.trim(),
    }))
}
