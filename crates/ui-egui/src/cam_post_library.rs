//! The Post Library window (Manage › Post Library), as Fusion's: the post processors PureCAD
//! has on the left, and for the one picked what it writes and its default properties on the
//! right. Saved defaults fill the NC Program window for a setup whose post settings were never
//! changed, so a shop sets its post up once.
//!
//! The defaults are kept on this computer (the same store as the ⋮ menus' user defaults), one
//! set for each post.

use crate::SolveApp;

/// The window's state.
#[derive(Clone, Debug, Default)]
pub struct PostLibrary {
    /// An index into `solidcraft_engine::cam::dialects()`.
    selected: usize,
    /// The post whose defaults the fields hold.
    loaded: Option<usize>,
    /// 0 the design's units, 1 inches, 2 millimetres.
    units: usize,
    line_numbers: bool,
    comments: bool,
    arcs: bool,
    arc_tolerance: String,
    /// 0 the post's own, 1 yes, 2 no.
    tool_length_offset: usize,
    canned_cycles: bool,
    note: Option<String>,
}

const KEYS: [&str; 7] = ["units", "line_numbers", "comments", "arcs", "arc_tolerance", "tool_length_offset", "canned_cycles"];

fn kind(post: &str) -> String {
    format!("post_library:{post}")
}

/// Opens the window.
pub fn open(app: &mut SolveApp) {
    app.manufacture.post_library = Some(PostLibrary::default());
}

/// A post's saved defaults as `cam.post` settings (millimetres), if any were saved.
pub fn saved_settings(ctx: &egui::Context, post: &str) -> Option<solidcraft_engine::cam::PostSettings> {
    let get = |k: &str| crate::cam_field_menu::user_default(ctx, &kind(post), k);
    get("units")?;
    let flag = |k: &str, or: bool| get(k).map_or(or, |v| v == "true");
    let mut s = solidcraft_engine::cam::PostSettings::default();
    s.units = match get("units").as_deref() {
        Some("in") => solidcraft_engine::cam::Units::Inches,
        _ => solidcraft_engine::cam::Units::Millimetres,
    };
    s.line_numbers = flag("line_numbers", s.line_numbers);
    s.comments = flag("comments", s.comments);
    s.arcs = flag("arcs", s.arcs);
    if let Some(t) = get("arc_tolerance").and_then(|v| v.parse::<f64>().ok()).filter(|t| t.is_finite() && *t > 0.0) {
        s.arc_tolerance = t;
    }
    s.tool_length_offset = match get("tool_length_offset").as_deref() {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    };
    s.canned_cycles = flag("canned_cycles", s.canned_cycles);
    Some(s)
}

/// Whether the design's units are inches.
fn inches(app: &SolveApp) -> bool {
    matches!(crate::prefs::unit_scale(&app.session.doc.units).1, "in" | "ft")
}

fn load(app: &SolveApp, ctx: &egui::Context, w: &mut PostLibrary, post: &str) {
    let s = saved_settings(ctx, post).unwrap_or_default();
    let saved = crate::cam_field_menu::user_default(ctx, &kind(post), "units").is_some();
    w.units = if !saved {
        0
    } else if s.units == solidcraft_engine::cam::Units::Inches {
        1
    } else {
        2
    };
    w.line_numbers = s.line_numbers;
    w.comments = s.comments;
    w.arcs = s.arcs;
    w.arc_tolerance = crate::dialogs_tool_library::shown_len(app, s.arc_tolerance);
    w.tool_length_offset = match s.tool_length_offset {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
    w.canned_cycles = s.canned_cycles;
}

/// The window, each frame while it is open.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut w) = app.manufacture.post_library.take() else { return };
    let posts = solidcraft_engine::cam::dialects();
    w.selected = w.selected.min(posts.len().saturating_sub(1));
    let Some(post) = posts.get(w.selected) else { return };
    if w.loaded != Some(w.selected) {
        load(app, ctx, &mut w, post.id());
        w.loaded = Some(w.selected);
    }
    let t = solidcraft_theme::Tokens::get();
    let title = app.tr_label("Post Library").to_string();
    let (save, close) = (app.tr_label("Save").to_string(), app.tr_label("Close").to_string());
    let (closed, action) = crate::ui_kit::Window::new(egui::Id::unique("sc_cam_post_library"), "cam_post_library", &title)
        .cards(2.6)
        .resizable()
        .fields()
        .actions(&save, &close, None)
        .show(ctx, true, |ui| {
            ui.horizontal_top(|ui| {
                // The posts, by name.
                ui.vertical(|ui| {
                    ui.set_width(t.form_label_width * 1.4);
                    for (i, p) in posts.iter().enumerate() {
                        let label = format!("{} (.{})", p.label(), p.extension());
                        if ui.add(egui::Button::selectable(w.selected == i, label)).clicked() {
                            w.selected = i;
                            w.note = None;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    crate::ui_kit::section(ui, "cam_post_about", "Post", true, |ui| {
                        crate::ui_kit::row(ui, app.tr_label("Name"), |ui| ui.label(post.label()));
                        crate::ui_kit::row(ui, app.tr_label("File extension"), |ui| ui.label(format!(".{}", post.extension())));
                        let yes_no = |on: bool| app.tr_label(if on { "Yes" } else { "No" }).to_string();
                        crate::ui_kit::row(ui, app.tr_label("Writes arcs"), |ui| ui.label(yes_no(post.supports_arcs())));
                        crate::ui_kit::row(ui, app.tr_label("Tool length offset"), |ui| ui.label(yes_no(post.tool_length_offset())));
                    });
                    crate::ui_kit::section(ui, "cam_post_defaults", "Default properties", true, |ui| {
                        let units = [app.tr_label("Document unit"), app.tr_label("Inches"), app.tr_label("Millimetres")];
                        crate::ui_kit::choice_row(ui, "Units", "cam_post_lib_units", &mut w.units, &units);
                        crate::ui_kit::row(ui, app.tr_label("Line numbers"), |ui| ui.checkbox(&mut w.line_numbers, ""));
                        crate::ui_kit::row(ui, app.tr_label("Comments"), |ui| ui.checkbox(&mut w.comments, ""));
                        crate::ui_kit::row(ui, app.tr_label("Arcs"), |ui| ui.checkbox(&mut w.arcs, ""));
                        if w.arcs {
                            crate::ui_kit::expr_row(ui, "Arc tolerance", &mut w.arc_tolerance);
                        }
                        let tlo = [app.tr_label("Post's default"), app.tr_label("Yes"), app.tr_label("No")];
                        crate::ui_kit::choice_row(ui, "Tool length offset", "cam_post_lib_tlo", &mut w.tool_length_offset, &tlo);
                        crate::ui_kit::row(ui, app.tr_label("Canned cycles"), |ui| ui.checkbox(&mut w.canned_cycles, ""));
                    });
                    if let Some(note) = &w.note {
                        crate::ui_kit::status_line(ui, note, crate::ui_kit::StatusTone::Dim);
                    }
                });
            });
        });
    if action == crate::ui_kit::Action::Ok {
        let tolerance = crate::prefs::parse_length_mm(&w.arc_tolerance, crate::prefs::unit_scale(&app.session.doc.units).0);
        match tolerance.filter(|v| v.is_finite() && *v > 0.0 && *v <= 10.0) {
            Some(tolerance) => {
                let units = match w.units {
                    1 => "in",
                    2 => "mm",
                    _ if inches(app) => "in",
                    _ => "mm",
                };
                let values = [
                    units.to_string(),
                    w.line_numbers.to_string(),
                    w.comments.to_string(),
                    w.arcs.to_string(),
                    tolerance.to_string(),
                    ["post", "yes", "no"].get(w.tool_length_offset).copied().unwrap_or("post").to_string(),
                    w.canned_cycles.to_string(),
                ];
                for (k, v) in KEYS.iter().zip(values) {
                    crate::cam_field_menu::save_user_default(ctx, &kind(post.id()), k, v);
                }
                w.note = Some(app.tr_label("Saved: new NC programs for this post start with these").to_string());
            }
            None => w.note = Some(format!("{}: {}", app.tr_label("Arc tolerance"), w.arc_tolerance)),
        }
    } else if closed || action == crate::ui_kit::Action::Cancel {
        return;
    }
    app.manufacture.post_library = Some(w);
}
