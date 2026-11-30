//! PureCAD's Tool Library: the design's tools and the libraries kept on this computer (shared by
//! every design), a table of the shown library's tools, and a tool's details in General, Cutter,
//! Cutting data and Post processor tabs. Every change runs a command: `cam.tool.*` for the
//! design's library, `cam.library.*` for those on this computer (`cmd/cam.rs`).
use serde_json::{Value, json};
use solidcraft_engine::doc::cam::{CamTool, CamToolExtra, CamToolShape};

use crate::SolveApp;
use crate::ui_kit::{choice_row, expr_row, text_row};

/// The Tool Library's state.
#[derive(Clone, Debug, Default)]
pub struct LibraryForm {
    /// The library shown: 0 the design's, n this computer's `libraries[n - 1]`.
    pub library: usize,
    /// This computer's libraries and their tool counts, as last listed.
    pub libraries: Vec<(String, usize)>,
    /// The shown library's tools when it is on this computer (the design's are read live).
    pub local: Vec<CamTool>,
    /// The tool picked in the table.
    pub selected: Option<u32>,
    /// The tool being edited: the number it replaces (none: a new tool) and its fields.
    pub edit: Option<(Option<u32>, ToolFields)>,
    /// The editor's tab: General, Cutter, Cutting data, Post processor.
    pub tab: usize,
    pub new_library: String,
    /// Copy's target among this computer's libraries (from the design's).
    pub copy_to: usize,
    /// The last action's outcome.
    pub note: Option<Result<String, String>>,
    /// Whether the libraries were read (on the first frame).
    pub loaded: bool,
}

/// A tool's fields as typed: lengths and feeds in the design's units.
#[derive(Clone, Debug, Default)]
pub struct ToolFields {
    pub number: String,
    pub name: String,
    /// An index into [`CamToolShape::ALL`].
    pub shape: usize,
    pub diameter: String,
    pub flute_length: String,
    pub flutes: String,
    pub rpm: String,
    pub feed: String,
    pub plunge_feed: String,
    pub vendor: String,
    pub product_id: String,
    pub comment: String,
    pub corner_radius: String,
    pub tip_angle: String,
    pub tip_diameter: String,
    pub shaft_diameter: String,
    pub overall_length: String,
    pub length_below_holder: String,
    pub shoulder_length: String,
    pub ramp_feed: String,
    pub lead_in_feed: String,
    pub lead_out_feed: String,
    pub ramp_angle: String,
    pub stepover: String,
    pub length_offset: String,
    pub diameter_offset: String,
}

/// A length for a field: a plain number in the design's units, to six places.
pub fn shown(app: &SolveApp, mm: f64) -> String {
    let k = crate::prefs::unit_scale(&app.session.doc.units).0;
    let text = format!("{:.6}", mm * k);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.to_string() }
}

/// A feed for a field: to two places.
pub fn shown_feed(app: &SolveApp, mm: f64) -> String {
    let k = crate::prefs::unit_scale(&app.session.doc.units).0;
    let text = format!("{:.2}", mm * k);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn mm(app: &SolveApp, text: &str) -> Option<f64> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
}

pub fn tool_fields(app: &SolveApp, t: &CamTool) -> ToolFields {
    let len = |v: Option<f64>| v.map(|v| shown(app, v)).unwrap_or_default();
    let num = |v: Option<f64>| v.map(|v| format!("{v}")).unwrap_or_default();
    let e = &t.extra;
    ToolFields {
        number: t.number.to_string(),
        name: t.name.clone(),
        shape: CamToolShape::ALL.iter().position(|s| *s == t.shape).unwrap_or(0),
        diameter: shown(app, t.diameter),
        flute_length: shown(app, t.flute_length),
        flutes: t.flutes.to_string(),
        rpm: format!("{}", t.spindle_rpm),
        feed: shown_feed(app, t.feed),
        plunge_feed: shown_feed(app, t.plunge_feed),
        vendor: e.vendor.clone(),
        product_id: e.product_id.clone(),
        comment: e.comment.clone(),
        corner_radius: len(e.corner_radius),
        tip_angle: num(e.tip_angle),
        tip_diameter: len(e.tip_diameter),
        shaft_diameter: len(e.shaft_diameter),
        overall_length: len(e.overall_length),
        length_below_holder: len(e.length_below_holder),
        shoulder_length: len(e.shoulder_length),
        ramp_feed: e.ramp_feed.map(|v| shown_feed(app, v)).unwrap_or_default(),
        lead_in_feed: e.lead_in_feed.map(|v| shown_feed(app, v)).unwrap_or_default(),
        lead_out_feed: e.lead_out_feed.map(|v| shown_feed(app, v)).unwrap_or_default(),
        ramp_angle: num(e.ramp_angle),
        stepover: len(e.stepover),
        length_offset: e.length_offset.map(|v| v.to_string()).unwrap_or_default(),
        diameter_offset: e.diameter_offset.map(|v| v.to_string()).unwrap_or_default(),
    }
}

/// The tool the fields describe, or which field can't be read.
pub fn tool_from_fields(app: &SolveApp, f: &ToolFields) -> Result<CamTool, String> {
    let bad = |label: &str, text: &str| format!("{}: {text}", app.tr_label(label));
    let length = |label: &str, text: &str| mm(app, text).ok_or_else(|| bad(label, text));
    let optional =
        |label: &str, text: &str| -> Result<Option<f64>, String> { if text.trim().is_empty() { Ok(None) } else { length(label, text).map(Some) } };
    let number = |label: &str, text: &str| -> Result<Option<f64>, String> {
        if text.trim().is_empty() { Ok(None) } else { text.trim().parse::<f64>().map(Some).map_err(|_| bad(label, text)) }
    };
    let count = |label: &str, text: &str| -> Result<Option<u32>, String> {
        if text.trim().is_empty() { Ok(None) } else { text.trim().parse::<u32>().map(Some).map_err(|_| bad(label, text)) }
    };
    Ok(CamTool {
        number: count("Tool Number", &f.number)?.ok_or_else(|| bad("Tool Number", &f.number))?,
        name: f.name.trim().to_string(),
        shape: CamToolShape::ALL.get(f.shape).copied().unwrap_or_default(),
        diameter: length("Tool Diameter", &f.diameter)?,
        flute_length: length("Flute Length", &f.flute_length)?,
        flutes: count("Flutes", &f.flutes)?.unwrap_or(2),
        spindle_rpm: number("Spindle Speed (rpm)", &f.rpm)?.ok_or_else(|| bad("Spindle Speed (rpm)", &f.rpm))?,
        feed: length("Cutting Feed (per minute)", &f.feed)?,
        plunge_feed: length("Plunge Feed (per minute)", &f.plunge_feed)?,
        extra: CamToolExtra {
            vendor: f.vendor.trim().to_string(),
            product_id: f.product_id.trim().to_string(),
            comment: f.comment.trim().to_string(),
            corner_radius: optional("Corner Radius", &f.corner_radius)?,
            tip_angle: number("Tip Angle (degrees)", &f.tip_angle)?,
            tip_diameter: optional("Tip Diameter", &f.tip_diameter)?,
            shaft_diameter: optional("Shaft Diameter", &f.shaft_diameter)?,
            overall_length: optional("Overall Length", &f.overall_length)?,
            length_below_holder: optional("Length Below Holder", &f.length_below_holder)?,
            shoulder_length: optional("Shoulder Length", &f.shoulder_length)?,
            ramp_feed: optional("Ramp Feed (per minute)", &f.ramp_feed)?,
            lead_in_feed: optional("Lead-In Feed (per minute)", &f.lead_in_feed)?,
            lead_out_feed: optional("Lead-Out Feed (per minute)", &f.lead_out_feed)?,
            ramp_angle: number("Ramp Angle (degrees)", &f.ramp_angle)?,
            stepover: optional("Stepover", &f.stepover)?,
            length_offset: count("Length Offset", &f.length_offset)?,
            diameter_offset: count("Diameter Offset", &f.diameter_offset)?,
        },
    })
}

fn library_name(f: &LibraryForm) -> Option<String> {
    f.library.checked_sub(1).and_then(|i| f.libraries.get(i)).map(|l| l.0.clone())
}

/// Lists this computer's libraries again and reads the shown one.
fn reload(app: &mut SolveApp, f: &mut LibraryForm) {
    f.libraries = app
        .session
        .execute("cam.library.list", &json!({}))
        .ok()
        .and_then(|v| v["libraries"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|l| Some((l["name"].as_str()?.to_string(), l["tools"].as_u64().unwrap_or(0) as usize)))
        .collect();
    if f.library > f.libraries.len() {
        f.library = 0;
    }
    f.local = match library_name(f) {
        Some(name) => app
            .session
            .execute("cam.library.tools", &json!({ "library": name }))
            .ok()
            .and_then(|v| serde_json::from_value(v["tools"].clone()).ok())
            .unwrap_or_default(),
        None => Vec::new(),
    };
    f.copy_to = f.copy_to.min(f.libraries.len().saturating_sub(1));
}

fn shown_tools(app: &SolveApp, f: &LibraryForm) -> Vec<CamTool> {
    if f.library == 0 { app.session.doc.cam.tools.clone() } else { f.local.clone() }
}

/// Runs `id` and notes how it went (`done`: the words for success).
fn act(app: &mut SolveApp, f: &mut LibraryForm, id: &str, params: Value, done: &str) -> bool {
    let result = app.run(id, params);
    let ok = result.is_ok();
    f.note = Some(result.map(|_| app.tr_label(done).to_string()));
    reload(app, f);
    ok
}

pub fn rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm) -> bool {
    if !f.loaded {
        reload(app, f);
        f.loaded = true;
    }
    let mut enter = false;
    let t = solidcraft_theme::Tokens::get();
    ui.horizontal_top(|ui| {
        // Left: the libraries.
        ui.allocate_ui_with_layout(egui::vec2(t.form_label_width * 1.4, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            crate::ui_kit::section(ui, "cam_lib_libraries", "Libraries", true, |ui| {
                let mut names = vec![format!("{} ({})", app.tr_label("Document"), app.session.doc.cam.tools.len())];
                names.extend(f.libraries.iter().map(|(n, c)| format!("{n} ({c})")));
                for (i, name) in names.iter().enumerate() {
                    if ui.selectable_label(f.library == i, name).clicked() && f.library != i {
                        f.library = i;
                        f.selected = None;
                        f.edit = None;
                        reload(app, f);
                    }
                }
                ui.add_space(t.space_8);
                // A plain field: the left column is too narrow for a labelled row.
                ui.add(egui::TextEdit::singleline(&mut f.new_library).hint_text(app.tr_label("New Library")).desired_width(f32::INFINITY));
                let name = f.new_library.trim().to_string();
                if crate::ui_kit::button(ui, app.tr_label("Create Library"), crate::ui_kit::Button::Enabled(!name.is_empty())).clicked()
                    && act(app, f, "cam.library.new", json!({ "library": name }), "Library created")
                {
                    f.library = f.libraries.iter().position(|l| l.0 == name).map_or(0, |i| i + 1);
                    f.new_library.clear();
                    reload(app, f);
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            enter |= tools_pane(app, ui, f);
        });
    });
    match &f.note {
        Some(Ok(text)) => {
            crate::ui_kit::text(ui, text, crate::ui_kit::Text::Hint("cam_library_note"));
        }
        Some(Err(e)) => {
            crate::ui_kit::text(ui, e, crate::ui_kit::Text::Error("cam_library_note"));
        }
        None => {}
    }
    enter
}

fn tools_pane(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm) -> bool {
    let mut enter = false;
    let tools = shown_tools(app, f);
    let local = library_name(f);
    // The toolbar.
    ui.horizontal_wrapped(|ui| {
        let b = |ui: &mut egui::Ui, label: &str, on: bool| crate::ui_kit::button(ui, label, crate::ui_kit::Button::Enabled(on)).clicked();
        if b(ui, app.tr_label("New Tool"), true) {
            let next = tools.iter().map(|t| t.number).max().unwrap_or(0) + 1;
            f.edit = Some((None, tool_fields(app, &CamTool::end_mill(next, 6.0))));
            f.selected = None;
            f.tab = 0;
        }
        let picked = f.selected.filter(|n| tools.iter().any(|t| t.number == *n));
        if b(ui, app.tr_label("Delete Tool"), picked.is_some())
            && let Some(number) = picked
        {
            let ok = match &local {
                None => act(app, f, "cam.tool.delete", json!({ "number": number }), "Tool deleted"),
                Some(name) => act(app, f, "cam.library.delete_tool", json!({ "library": name, "number": number }), "Tool deleted"),
            };
            if ok {
                f.selected = None;
                f.edit = None;
            }
        }
        match &local {
            Some(name) => {
                let numbers: Option<Vec<u32>> = picked.map(|n| vec![n]);
                if b(ui, app.tr_label("Copy to Design"), !tools.is_empty()) {
                    act(app, f, "cam.tool.from_library", json!({ "library": name, "numbers": numbers }), "Copied to the design");
                }
            }
            None if !f.libraries.is_empty() => {
                let targets: Vec<String> = f.libraries.iter().map(|l| l.0.clone()).collect();
                let target = targets.get(f.copy_to).cloned();
                if b(ui, app.tr_label("Copy to Library"), !tools.is_empty())
                    && let Some(target) = target
                {
                    let numbers: Option<Vec<u32>> = picked.map(|n| vec![n]);
                    act(app, f, "cam.library.from_document", json!({ "library": target, "numbers": numbers }), "Copied to the library");
                }
                let mut copy_to = f.copy_to;
                egui::ComboBox::from_id_salt("cam_lib_copy_to").selected_text(targets.get(copy_to).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                    for (i, name) in targets.iter().enumerate() {
                        ui.selectable_value(&mut copy_to, i, name.as_str());
                    }
                });
                f.copy_to = copy_to;
            }
            None => {}
        }
        if local.is_none() {
            if b(ui, app.tr_label("Add Router Starter Tools"), true) {
                act(app, f, "cam.tool.starter", json!({}), "Starter tools added");
            }
            if b(ui, app.tr_label("Import Library…"), true) {
                app.pick_open_command("cam.tool.import", json!({}), &["json"]);
            }
            if b(ui, app.tr_label("Export Library…"), !tools.is_empty()) {
                app.pick_save_command("tool-library.json", &["json"], "cam.tool.export", json!({}));
            }
        }
    });
    // The table.
    let t = solidcraft_theme::Tokens::get();
    egui::ScrollArea::vertical().id_salt("cam_lib_table").max_height(t.form_card_width * 0.9).show(ui, |ui| {
        // Every column wide enough for its values; the name column for a whole name.
        let name_width = tools.iter().map(|tool| ui_kit_width(ui, &tool.label())).fold(t.form_label_width, f32::max).min(t.form_card_width * 1.2);
        egui::Grid::new("cam_lib_grid").striped(true).num_columns(6).min_col_width(t.space_24 * 2.0).spacing(egui::vec2(t.space_12, t.space_4)).show(
            ui,
            |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for head in ["#", "Name", "Type", "Diameter", "Flute Length", "Overall Length"] {
                    ui.strong(app.tr_label(head));
                }
                ui.end_row();
                if tools.is_empty() {
                    ui.label(app.tr_label("No tools yet: add one with New Tool."));
                    ui.end_row();
                }
                for tool in &tools {
                    let picked = f.selected == Some(tool.number);
                    let mut clicked = ui.selectable_label(picked, tool.number.to_string()).clicked();
                    clicked |= ui.add_sized([name_width, ui.spacing().interact_size.y], egui::Button::selectable(picked, tool.label())).clicked();
                    ui.label(app.tr_label(tool.shape.label()));
                    ui.label(crate::prefs::show_mm(app, tool.diameter, 1));
                    ui.label(crate::prefs::show_mm(app, tool.flute_length, 1));
                    ui.label(tool.extra.overall_length.map(|v| crate::prefs::show_mm(app, v, 1)).unwrap_or_default());
                    ui.end_row();
                    if clicked {
                        f.selected = Some(tool.number);
                        f.edit = Some((Some(tool.number), tool_fields(app, tool)));
                    }
                }
            },
        );
    });
    // The tool's details.
    let Some((replace, mut fields)) = f.edit.take() else { return enter };
    ui.separator();
    let labels = [app.tr_label("General"), app.tr_label("Cutter"), app.tr_label("Cutting Data"), app.tr_label("Post Processor")];
    crate::ui_kit::segmented(ui, &mut f.tab, &labels, crate::ui_kit::Segments { page_switch: true, compact: true, ..Default::default() });
    enter |= editor(app, ui, f.tab, &mut fields);
    let save = crate::ui_kit::button(ui, app.tr_label("Save Tool"), crate::ui_kit::Button::Primary).clicked();
    if save || enter {
        match tool_from_fields(app, &fields) {
            Ok(tool) => {
                let number = tool.number;
                let tool = serde_json::to_value(&tool).unwrap_or(Value::Null);
                let ok = match &local {
                    None => act(app, f, "cam.tool.put", json!({ "tool": tool, "replace": replace }), "Tool saved"),
                    Some(name) => act(app, f, "cam.library.put", json!({ "library": name, "tool": tool, "replace": replace }), "Tool saved"),
                };
                if ok {
                    f.selected = Some(number);
                    f.edit = Some((Some(number), fields));
                    return false;
                }
            }
            Err(e) => f.note = Some(Err(e)),
        }
    }
    f.edit = Some((replace, fields));
    false
}

/// The width `text` takes in the body font.
fn ui_kit_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), egui::TextStyle::Body.resolve(ui.style()), egui::Color32::PLACEHOLDER).size().x + 16.0
}

fn editor(app: &SolveApp, ui: &mut egui::Ui, tab: usize, f: &mut ToolFields) -> bool {
    let mut enter = false;
    match tab {
        0 => {
            enter |= text_row(ui, "Description", &mut f.name, "").1;
            enter |= text_row(ui, "Vendor", &mut f.vendor, "").1;
            enter |= text_row(ui, "Product ID", &mut f.product_id, "").1;
        }
        1 => {
            let shapes: Vec<&str> = CamToolShape::ALL.iter().map(|s| app.tr_label(s.label())).collect();
            choice_row(ui, "Type", "cam_lib_shape", &mut f.shape, &shapes);
            let shape = CamToolShape::ALL.get(f.shape).copied().unwrap_or_default();
            enter |= text_row(ui, "Flutes", &mut f.flutes, "2").1;
            enter |= expr_row(ui, "Tool Diameter", &mut f.diameter);
            if shape == CamToolShape::BullNose {
                enter |= expr_row(ui, "Corner Radius", &mut f.corner_radius);
            }
            if matches!(shape, CamToolShape::VBit | CamToolShape::Drill) {
                enter |= text_row(ui, "Tip Angle (degrees)", &mut f.tip_angle, if shape == CamToolShape::Drill { "118" } else { "90" }).1;
            }
            if shape == CamToolShape::VBit {
                enter |= expr_row(ui, "Tip Diameter", &mut f.tip_diameter);
            }
            enter |= expr_row(ui, "Shaft Diameter", &mut f.shaft_diameter);
            enter |= expr_row(ui, "Overall Length", &mut f.overall_length);
            enter |= expr_row(ui, "Length Below Holder", &mut f.length_below_holder);
            enter |= expr_row(ui, "Shoulder Length", &mut f.shoulder_length);
            enter |= expr_row(ui, "Flute Length", &mut f.flute_length);
        }
        2 => {
            enter |= text_row(ui, "Spindle Speed (rpm)", &mut f.rpm, "").1;
            enter |= expr_row(ui, "Cutting Feed (per minute)", &mut f.feed);
            enter |= expr_row(ui, "Plunge Feed (per minute)", &mut f.plunge_feed);
            enter |= expr_row(ui, "Ramp Feed (per minute)", &mut f.ramp_feed);
            enter |= expr_row(ui, "Lead-In Feed (per minute)", &mut f.lead_in_feed);
            enter |= expr_row(ui, "Lead-Out Feed (per minute)", &mut f.lead_out_feed);
            enter |= text_row(ui, "Ramp Angle (degrees)", &mut f.ramp_angle, "2").1;
            enter |= expr_row(ui, "Stepover", &mut f.stepover);
        }
        _ => {
            enter |= text_row(ui, "Tool Number", &mut f.number, "").1;
            enter |= text_row(ui, "Length Offset", &mut f.length_offset, "").1;
            enter |= text_row(ui, "Diameter Offset", &mut f.diameter_offset, "").1;
            enter |= text_row(ui, "Comment", &mut f.comment, "").1;
        }
    }
    enter
}
