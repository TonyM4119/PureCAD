//! PureCAD's Tool Library: the design's tools and the libraries kept on this computer (shared by
//! every design), a table of the shown library's tools, and a tool's details in General, Cutter,
//! Cutting data and Post processor tabs. Every change runs a command: `cam.tool.*` for the
//! design's library, `cam.library.*` for those on this computer (`cmd/cam.rs`).
// PureCAD: CAM keeps the platform's maths, as crates/cam does (see its lib.rs).
#![allow(clippy::disallowed_methods)]
use serde_json::{Value, json};
use solidcraft_engine::doc::cam::{CamHolder, CamTool, CamToolExtra, CamToolPreset, CamToolShape};

use crate::SolveApp;
use crate::cam_field_menu::{choice_row, expr_row, text_row};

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
    /// The search box: tools whose name, number or type has it.
    pub search: String,
    /// The tool categories shown: milling, hole making (none ticked: all).
    pub filter: [bool; 2],
}

/// The computer library made when there is none, as Fusion's Local Library: where new tools go
/// by default, so they stay when the program closes, whether or not the design is saved.
const LOCAL_LIBRARY: &str = "Library";

/// A tool's fields as typed: lengths and feeds in the design's units.
#[derive(Clone, Debug, Default)]
pub struct ToolFields {
    /// A laser, plasma or waterjet cutter's data, kept as it is (Fabrication edits it).
    pub cutting: Option<solidcraft_engine::doc::cam_cutting::CamCutting>,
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
    pub stepdown: String,
    pub use_stepover: bool,
    pub use_stepdown: bool,
    /// Empty: follows the spindle speed.
    pub ramp_spindle: String,
    /// Empty: follows the cutting feed.
    pub transition_feed: String,
    /// An index into [`COOLANTS`].
    pub coolant: usize,
    /// Worked out from the others, as Fusion's fx fields: typing one sets what it is worked out
    /// from (the spindle speed, the cutting feed, the plunge feed).
    pub surface_speed: String,
    pub feed_per_tooth: String,
    pub plunge_per_rev: String,
    pub length_offset: String,
    pub diameter_offset: String,
    /// The speed, feeds, diameter and flutes the fx fields were last worked out from.
    pub base: String,
    /// Which of the ramp spindle speed and the lead-in, lead-out, transition and ramp feeds still
    /// follow the value they come from (shown as it, kept unset), as Fusion's fx fields do.
    pub follows: Follows,
    /// The tool's presets (Fusion's), and the one picked: 0 none, else 1 + its index.
    pub presets: Vec<CamToolPreset>,
    pub preset: usize,
    /// The name a new preset is saved under.
    pub preset_name: String,
    /// The holder; empty: none.
    pub holder_name: String,
    pub holder_diameter: String,
    pub holder_length: String,
}

/// The fields that follow another until they are typed: each is shown as the value it follows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follows {
    pub ramp_spindle: bool,
    pub lead_in: bool,
    pub lead_out: bool,
    pub transition: bool,
    pub ramp_feed: bool,
}

/// The coolants a tool can be run with: their saved ids and names.
pub const COOLANTS: &[(&str, &str)] = &[("", "Disabled"), ("flood", "Flood"), ("mist", "Mist"), ("air", "Air")];

/// A length for a field: a plain number in the design's units, to six places.
pub fn shown(app: &SolveApp, mm: f64) -> String {
    let k = crate::prefs::unit_scale(&app.session.doc.units).0;
    let text = format!("{:.6}", mm * k);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.to_string() }
}

/// A length for a field, as Fusion shows one: two places and the unit ("1.00 in"), more places
/// (up to four) only when two would change it.
pub fn shown_len(app: &SolveApp, mm: f64) -> String {
    let (k, unit) = crate::prefs::unit_scale(&app.session.doc.units);
    let v = mm * k;
    let places = (2..=4).find(|&p| (format!("{v:.p$}").parse::<f64>().unwrap_or(v) - v).abs() < 1e-9).unwrap_or(4);
    let text = format!("{v:.places$}");
    let text =
        if text.trim_start_matches('-').trim_matches(|c| c == '0' || c == '.').is_empty() { text.trim_start_matches('-').to_string() } else { text };
    format!("{text} {unit}")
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

/// A feed as typed: a length per minute, written as Fusion takes it too ("30", "30 in/min",
/// "30 inpm", "30 ipm", "800 mm/min").
pub fn feed_mm(app: &SolveApp, text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase();
    let t = ["in/min", "inpm", "ipm"].iter().fold(t, |t, unit| t.replace(unit, "in"));
    let t = ["mm/min", "mmpm"].iter().fold(t, |t, unit| t.replace(unit, "mm"));
    mm(app, &t)
}

/// A plain number with its unit word dropped ("18000 rpm", "2 degrees", "2°").
fn plain(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase();
    let t = t.trim_end_matches("rpm").trim_end_matches("degrees").trim_end_matches("deg").trim_end_matches('°').trim();
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether the design is in inches (surface speed in ft/min, else m/min).
fn inches(app: &SolveApp) -> bool {
    app.session.doc.units == "in"
}

/// Works out the fx fields again from the spindle speed, feeds, diameter and flutes.
pub fn derive(app: &SolveApp, f: &mut ToolFields, skip: &str) {
    f.base = base_of(f);
    let rpm = plain(&f.rpm).unwrap_or(0.0);
    let d = mm(app, &f.diameter).unwrap_or(0.0);
    let flutes = f.flutes.trim().parse::<f64>().unwrap_or(0.0);
    let feed = feed_mm(app, &f.feed).unwrap_or(0.0);
    let plunge = feed_mm(app, &f.plunge_feed).unwrap_or(0.0);
    // Surface speed: the cutting edge's speed, π × diameter × rpm.
    let ss_mm = std::f64::consts::PI * d * rpm;
    let ss = if inches(app) { ss_mm / 304.8 } else { ss_mm / 1000.0 };
    if skip != "surface_speed" {
        f.surface_speed = trim(format!("{ss:.5}"));
    }
    if skip != "feed_per_tooth" {
        f.feed_per_tooth = if rpm > 0.0 && flutes > 0.0 { shown(app, feed / (rpm * flutes)) } else { "0".into() };
    }
    if skip != "plunge_per_rev" {
        f.plunge_per_rev = if rpm > 0.0 { shown(app, plunge / rpm) } else { "0".into() };
    }
}

/// What the fx fields are worked out from, as typed.
fn base_of(f: &ToolFields) -> String {
    [&f.rpm, &f.diameter, &f.flutes, &f.feed, &f.plunge_feed].map(|t| t.trim()).join("|")
}

fn trim(text: String) -> String {
    let t = text.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() { "0".into() } else { t.to_string() }
}

pub fn tool_fields(app: &SolveApp, t: &CamTool) -> ToolFields {
    let len = |v: Option<f64>| v.map(|v| shown_len(app, v)).unwrap_or_default();
    let num = |v: Option<f64>| v.map(|v| format!("{v}")).unwrap_or_default();
    let e = &t.extra;
    ToolFields {
        number: t.number.to_string(),
        name: t.name.clone(),
        shape: CamToolShape::ALL.iter().position(|s| *s == t.shape).unwrap_or(0),
        diameter: shown_len(app, t.diameter),
        flute_length: shown_len(app, t.flute_length),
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
        ramp_feed: shown_feed(app, e.ramp_feed.unwrap_or(t.plunge_feed)),
        lead_in_feed: shown_feed(app, e.lead_in_feed.unwrap_or(t.feed)),
        lead_out_feed: shown_feed(app, e.lead_out_feed.unwrap_or(t.feed)),
        ramp_angle: num(e.ramp_angle),
        stepover: e.stepover.map_or_else(|| shown_len(app, t.diameter / 4.0), |v| shown_len(app, v)),
        stepdown: e.stepdown.map_or_else(|| shown_len(app, t.diameter / 2.0), |v| shown_len(app, v)),
        use_stepover: e.stepover.is_some(),
        use_stepdown: e.stepdown.is_some(),
        ramp_spindle: format!("{}", e.ramp_spindle_speed.unwrap_or(t.spindle_rpm)),
        transition_feed: shown_feed(app, e.transition_feed.unwrap_or(t.feed)),
        coolant: COOLANTS.iter().position(|c| c.0 == e.coolant).unwrap_or(0),
        surface_speed: String::new(),
        feed_per_tooth: String::new(),
        plunge_per_rev: String::new(),
        length_offset: e.length_offset.map(|v| v.to_string()).unwrap_or_default(),
        diameter_offset: e.diameter_offset.map(|v| v.to_string()).unwrap_or_default(),
        base: String::new(),
        follows: Follows {
            ramp_spindle: e.ramp_spindle_speed.is_none(),
            lead_in: e.lead_in_feed.is_none(),
            lead_out: e.lead_out_feed.is_none(),
            transition: e.transition_feed.is_none(),
            ramp_feed: e.ramp_feed.is_none(),
        },
        presets: e.presets.clone(),
        preset: 0,
        preset_name: String::new(),
        holder_name: e.holder.as_ref().map(|h| h.name.clone()).unwrap_or_default(),
        holder_diameter: len(e.holder.as_ref().map(|h| h.diameter)),
        holder_length: len(e.holder.as_ref().map(|h| h.length)),
        cutting: e.cutting.clone(),
    }
    .derived(app)
}

impl ToolFields {
    fn derived(mut self, app: &SolveApp) -> Self {
        derive(app, &mut self, "");
        self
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
    let feed = |label: &str, text: &str| feed_mm(app, text).ok_or_else(|| bad(label, text));
    let optional_feed =
        |label: &str, text: &str| -> Result<Option<f64>, String> { if text.trim().is_empty() { Ok(None) } else { feed(label, text).map(Some) } };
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
        spindle_rpm: plain(&f.rpm).ok_or_else(|| bad("Spindle Speed (rpm)", &f.rpm))?,
        feed: feed("Cutting Feed (per minute)", &f.feed)?,
        plunge_feed: feed("Plunge Feed (per minute)", &f.plunge_feed)?,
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
            ramp_feed: if f.follows.ramp_feed { None } else { optional_feed("Ramp Feed (per minute)", &f.ramp_feed)? },
            lead_in_feed: if f.follows.lead_in { None } else { optional_feed("Lead-In Feed (per minute)", &f.lead_in_feed)? },
            lead_out_feed: if f.follows.lead_out { None } else { optional_feed("Lead-Out Feed (per minute)", &f.lead_out_feed)? },
            ramp_angle: if f.ramp_angle.trim().is_empty() {
                None
            } else {
                Some(plain(&f.ramp_angle).ok_or_else(|| bad("Ramp Angle (degrees)", &f.ramp_angle))?)
            },
            stepover: if f.use_stepover { optional("Stepover", &f.stepover)? } else { None },
            stepdown: if f.use_stepdown { optional("Stepdown", &f.stepdown)? } else { None },
            ramp_spindle_speed: if f.follows.ramp_spindle || f.ramp_spindle.trim().is_empty() {
                None
            } else {
                Some(plain(&f.ramp_spindle).ok_or_else(|| bad("Ramp spindle speed", &f.ramp_spindle))?)
            },
            transition_feed: if f.follows.transition { None } else { optional_feed("Transition feedrate", &f.transition_feed)? },
            coolant: COOLANTS.get(f.coolant).map_or_else(String::new, |c| c.0.to_string()),
            length_offset: count("Length Offset", &f.length_offset)?,
            diameter_offset: count("Diameter Offset", &f.diameter_offset)?,
            presets: f.presets.clone(),
            holder: match (optional("Holder Diameter", &f.holder_diameter)?, optional("Holder Length", &f.holder_length)?) {
                (Some(diameter), Some(length)) => Some(CamHolder { name: f.holder_name.trim().to_string(), diameter, length }),
                (None, None) => None,
                _ => return Err(app.tr_label("Give the holder both a diameter and a length").to_string()),
            },
            cutting: f.cutting.clone(),
        },
    })
}

/// The cutting data shown as a preset: the speeds, the feeds that are set and the coolant.
fn preset_of(app: &SolveApp, f: &ToolFields, name: &str) -> Option<CamToolPreset> {
    let feed = |text: &str| feed_mm(app, text).filter(|v| *v > 0.0);
    let own = |follows: bool, text: &str| if follows { None } else { feed(text) };
    Some(CamToolPreset {
        name: name.trim().to_string(),
        spindle_rpm: plain(&f.rpm).filter(|v| *v > 0.0)?,
        feed: feed(&f.feed)?,
        plunge_feed: feed(&f.plunge_feed)?,
        ramp_feed: own(f.follows.ramp_feed, &f.ramp_feed),
        lead_in_feed: own(f.follows.lead_in, &f.lead_in_feed),
        lead_out_feed: own(f.follows.lead_out, &f.lead_out_feed),
        transition_feed: own(f.follows.transition, &f.transition_feed),
        stepover: if f.use_stepover { mm(app, &f.stepover).filter(|v| *v > 0.0) } else { None },
        stepdown: if f.use_stepdown { mm(app, &f.stepdown).filter(|v| *v > 0.0) } else { None },
        coolant: COOLANTS.get(f.coolant).map_or_else(String::new, |c| c.0.to_string()),
    })
}

/// Puts a preset's speeds, feeds and coolant in the fields; a feed it leaves unset follows the
/// one it comes from again.
fn apply_preset(app: &SolveApp, f: &mut ToolFields, p: &CamToolPreset) {
    f.rpm = format!("{}", p.spindle_rpm);
    f.feed = shown_feed(app, p.feed);
    f.plunge_feed = shown_feed(app, p.plunge_feed);
    let set = |slot: &mut String, follows: &mut bool, v: Option<f64>, from: f64| {
        *follows = v.is_none();
        *slot = shown_feed(app, v.unwrap_or(from));
    };
    set(&mut f.ramp_feed, &mut f.follows.ramp_feed, p.ramp_feed, p.plunge_feed);
    set(&mut f.lead_in_feed, &mut f.follows.lead_in, p.lead_in_feed, p.feed);
    set(&mut f.lead_out_feed, &mut f.follows.lead_out, p.lead_out_feed, p.feed);
    set(&mut f.transition_feed, &mut f.follows.transition, p.transition_feed, p.feed);
    if let Some(v) = p.stepover {
        f.stepover = shown_len(app, v);
        f.use_stepover = true;
    }
    if let Some(v) = p.stepdown {
        f.stepdown = shown_len(app, v);
        f.use_stepdown = true;
    }
    f.coolant = COOLANTS.iter().position(|c| c.0 == p.coolant).unwrap_or(f.coolant);
    derive(app, f, "");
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
        // A computer library to keep tools in, made once.
        if f.libraries.is_empty() {
            let _ = app.session.execute("cam.library.new", &json!({ "library": LOCAL_LIBRARY }));
            reload(app, f);
        }
        // Opens on that library: tools made there stay with this computer.
        f.library = f.libraries.iter().position(|l| l.0 == LOCAL_LIBRARY).map_or(0, |i| i + 1);
        reload(app, f);
        f.loaded = true;
    }
    let mut enter = false;
    let t = solidcraft_theme::Tokens::get();
    let width = ui.available_width();
    let height = if ui.available_height().is_finite() { ui.available_height().max(t.form_card_width * 1.2) } else { t.form_card_width * 2.0 };
    // A tool being made or edited fills the window, as Fusion's tool editor does.
    if f.edit.is_some() {
        return tool_editor(app, ui, f, height);
    }
    let side = (width * 0.18).clamp(t.form_label_width * 2.0, t.form_card_width);
    let filters = (width * 0.13).clamp(t.form_label_width * 1.6, t.form_card_width * 0.7);
    let centre = (width - side - filters - t.space_12 * 2.0).max(t.form_card_width);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(side, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(side);
            libraries_pane(app, ui, f);
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(centre, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(centre);
            enter |= tools_pane(app, ui, f, height);
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(filters, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(filters);
            filters_pane(app, ui, f);
        });
    });
    enter
}

/// The left pane: the search box and the libraries, the design's under Documents and this
/// computer's under Local, with a field to make another.
fn libraries_pane(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm) {
    let t = solidcraft_theme::Tokens::get();
    ui.add(egui::TextEdit::singleline(&mut f.search).hint_text(app.tr_label("Search")).desired_width(f32::INFINITY));
    ui.add_space(t.space_8);
    let mut pick = None;
    egui::CollapsingHeader::new(app.tr_label("Documents")).id_salt("cam_lib_documents").default_open(true).show(ui, |ui| {
        let name = if app.session.doc.name.trim().is_empty() { app.tr_label("Untitled").to_string() } else { app.session.doc.name.clone() };
        if ui.selectable_label(f.library == 0, format!("{name} ({})", app.session.doc.cam.tools.len())).clicked() {
            pick = Some(0);
        }
    });
    egui::CollapsingHeader::new(app.tr_label("Local")).id_salt("cam_lib_local").default_open(true).show(ui, |ui| {
        for (i, (name, count)) in f.libraries.iter().enumerate() {
            if ui.selectable_label(f.library == i + 1, format!("{name} ({count})")).clicked() {
                pick = Some(i + 1);
            }
        }
    });
    if let Some(i) = pick
        && i != f.library
    {
        f.library = i;
        f.selected = None;
        f.edit = None;
        reload(app, f);
    }
    ui.add_space(t.space_12);
    ui.add(egui::TextEdit::singleline(&mut f.new_library).hint_text(app.tr_label("New Library")).desired_width(f32::INFINITY));
    let name = f.new_library.trim().to_string();
    if crate::ui_kit::button(ui, app.tr_label("Create Library"), crate::ui_kit::Button::Enabled(!name.is_empty())).clicked()
        && act(app, f, "cam.library.new", json!({ "library": name }), "Library created")
    {
        f.library = f.libraries.iter().position(|l| l.0 == name).map_or(0, |i| i + 1);
        f.new_library.clear();
        reload(app, f);
    }
    match &f.note {
        Some(Ok(text)) => {
            crate::ui_kit::text(ui, text, crate::ui_kit::Text::Hint("cam_library_note"));
        }
        Some(Err(e)) => {
            crate::ui_kit::text(ui, e, crate::ui_kit::Text::Error("cam_library_note"));
        }
        None => {}
    }
}

/// The right pane: which kinds of tool the table shows.
fn filters_pane(app: &SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm) {
    ui.strong(app.tr_label("Filters"));
    ui.add_space(solidcraft_theme::Tokens::get().space_8);
    ui.label(app.tr_label("Tool category"));
    ui.checkbox(&mut f.filter[0], app.tr_label("Milling"));
    ui.checkbox(&mut f.filter[1], app.tr_label("Hole making"));
    if f.filter.iter().any(|on| *on) && ui.link(app.tr_label("Clear filters")).clicked() {
        f.filter = [false; 2];
    }
}

/// Whether `tool` passes the search box and the category filters.
fn passes(app: &SolveApp, f: &LibraryForm, tool: &CamTool) -> bool {
    let hole = tool.shape == CamToolShape::Drill;
    let category = !f.filter.iter().any(|on| *on) || (f.filter[0] && !hole) || (f.filter[1] && hole);
    let search = f.search.trim().to_lowercase();
    category
        && (search.is_empty()
            || tool.label().to_lowercase().contains(&search)
            || tool.number.to_string() == search
            || app.tr_label(tool.shape.label()).to_lowercase().contains(&search))
}

/// A tool as Fusion names it in the table: its number, diameter and description.
fn row_name(app: &SolveApp, tool: &CamTool) -> String {
    format!("{} - \u{2300}{} ({})", tool.number, crate::prefs::show_mm(app, tool.diameter, 1), tool.label())
}

/// A small side view of the tool's cutter: shank, flutes and tip by its type. Drawn, not an image.
fn paint_glyph(painter: &egui::Painter, rect: egui::Rect, shape: CamToolShape, ink: egui::Color32) {
    let c = rect.center().x;
    let (top, bottom) = (rect.top() + 1.0, rect.bottom() - 1.0);
    let w = rect.width() * 0.22;
    let mid = top + (bottom - top) * 0.45;
    // The shank, then the fluted body a little wider.
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(c - w * 0.7, top), egui::pos2(c + w * 0.7, mid)), 1.0, ink.gamma_multiply(0.6));
    let body_end = match shape {
        CamToolShape::FlatEndMill | CamToolShape::BullNose | CamToolShape::TaperedMill => bottom,
        CamToolShape::BallEndMill => bottom - w,
        CamToolShape::VBit | CamToolShape::Drill | CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet => bottom - w * 1.6,
    };
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(c - w, mid), egui::pos2(c + w, body_end)), 1.0, ink);
    match shape {
        CamToolShape::BallEndMill => {
            painter.circle_filled(egui::pos2(c, body_end), w, ink);
        }
        CamToolShape::VBit | CamToolShape::Drill | CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet => {
            painter.add(egui::Shape::convex_polygon(
                vec![egui::pos2(c - w, body_end), egui::pos2(c + w, body_end), egui::pos2(c, bottom)],
                ink,
                egui::Stroke::NONE,
            ));
        }
        CamToolShape::FlatEndMill | CamToolShape::BullNose | CamToolShape::TaperedMill => {}
    }
}

fn tools_pane(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm, height: f32) -> bool {
    let enter = false;
    let all = shown_tools(app, f);
    let local = library_name(f);
    let t = solidcraft_theme::Tokens::get();
    // The toolbar.
    ui.horizontal_wrapped(|ui| {
        let b = |ui: &mut egui::Ui, label: &str, on: bool| crate::ui_kit::button(ui, label, crate::ui_kit::Button::Enabled(on)).clicked();
        let picked = f.selected.and_then(|n| all.iter().find(|t| t.number == n)).cloned();
        if b(ui, app.tr_label("New Tool"), true) {
            let next = all.iter().map(|t| t.number).max().unwrap_or(0) + 1;
            f.edit = Some((None, tool_fields(app, &CamTool::end_mill(next, 6.0))));
            f.selected = None;
            f.tab = 0;
        }
        if b(ui, app.tr_label("Duplicate"), picked.is_some())
            && let Some(tool) = &picked
        {
            let mut copy = tool.clone();
            copy.number = all.iter().map(|t| t.number).max().unwrap_or(0) + 1;
            f.edit = Some((None, tool_fields(app, &copy)));
            f.selected = None;
        }
        if b(ui, app.tr_label("Delete Tool"), picked.is_some())
            && let Some(tool) = &picked
        {
            let number = tool.number;
            let ok = match &local {
                None => act(app, f, "cam.tool.delete", json!({ "number": number }), "Tool deleted"),
                Some(name) => act(app, f, "cam.library.delete_tool", json!({ "library": name, "number": number }), "Tool deleted"),
            };
            if ok {
                f.selected = None;
                f.edit = None;
            }
        }
        let numbers: Option<Vec<u32>> = picked.as_ref().map(|t| vec![t.number]);
        match &local {
            Some(name) => {
                if b(ui, app.tr_label("Copy to Design"), !all.is_empty()) {
                    act(app, f, "cam.tool.from_library", json!({ "library": name, "numbers": numbers }), "Copied to the design");
                }
            }
            None if !f.libraries.is_empty() => {
                let targets: Vec<String> = f.libraries.iter().map(|l| l.0.clone()).collect();
                if b(ui, app.tr_label("Copy to Library"), !all.is_empty())
                    && let Some(target) = targets.get(f.copy_to).cloned()
                {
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
        if b(ui, app.tr_label("Add Router Starter Tools"), true) {
            match &local {
                None => act(app, f, "cam.tool.starter", json!({}), "Starter tools added"),
                // Into a computer library: each starter tool put there.
                Some(name) => {
                    let mut ok = true;
                    for tool in CamTool::starter_set() {
                        let tool = serde_json::to_value(&tool).unwrap_or(Value::Null);
                        ok &= app.run("cam.library.put", json!({ "library": name, "tool": tool, "replace": null })).is_ok();
                    }
                    f.note = Some(if ok {
                        Ok(app.tr_label("Starter tools added").to_string())
                    } else {
                        Err(app.tr_label("Some tools could not be added").to_string())
                    });
                    reload(app, f);
                    ok
                }
            };
        }
        if local.is_none() {
            if b(ui, app.tr_label("Import Library…"), true) {
                app.pick_open_command("cam.tool.import", json!({}), &["json"]);
            }
            if b(ui, app.tr_label("Export Library…"), !all.is_empty()) {
                app.pick_save_command("tool-library.json", &["json"], "cam.tool.export", json!({}));
            }
        }
    });
    ui.add_space(t.space_4);
    let tools: Vec<CamTool> = {
        let mut v: Vec<CamTool> = all.iter().filter(|tool| passes(app, f, tool)).cloned().collect();
        v.sort_by_key(|tool| tool.number);
        v
    };
    // The table: a header, the library's name, then a row a tool.
    let width = ui.available_width();
    let cols = [0.0, 0.05, 0.47, 0.58, 0.68, 0.78, 0.88];
    let heads = ["", "Name", "Corner radius", "Diameter", "Flute length", "Overall length", "Type"];
    let row_h = t.control_height;
    let text_colour = ui.visuals().text_color();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let (head, _) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::hover());
    for (x, h) in cols.iter().zip(heads) {
        ui.painter().text(
            egui::pos2(head.left() + width * x + 4.0, head.center().y),
            egui::Align2::LEFT_CENTER,
            app.tr_label(h),
            font.clone(),
            ui.visuals().weak_text_color(),
        );
    }
    let table_height = (height * 0.55).max(row_h * 4.0);
    egui::ScrollArea::vertical()
        .id_salt("cam_lib_table")
        .max_height(table_height)
        .min_scrolled_height(table_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let group = match &local {
                Some(name) => name.clone(),
                None => app.tr_label("Document").to_string(),
            };
            let (band, _) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::hover());
            ui.painter().rect_filled(band, 0.0, ui.visuals().faint_bg_color);
            ui.painter().text(egui::pos2(band.left() + 4.0, band.center().y), egui::Align2::LEFT_CENTER, &group, font.clone(), text_colour);
            if tools.is_empty() {
                let text =
                    if all.is_empty() { app.tr_label("No tools yet: add one with New Tool.") } else { app.tr_label("No tool matches the filters.") };
                ui.label(text);
            }
            for tool in &tools {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::click());
                let picked = f.selected == Some(tool.number);
                if picked {
                    ui.painter().rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let glyph =
                    egui::Rect::from_center_size(egui::pos2(rect.left() + width * 0.025, rect.center().y), egui::vec2(row_h * 0.5, row_h * 0.8));
                paint_glyph(ui.painter(), glyph, tool.shape, text_colour);
                let cells = [
                    row_name(app, tool),
                    tool.extra.corner_radius.filter(|r| *r > 0.0).map(|r| crate::prefs::show_mm(app, r, 1)).unwrap_or_default(),
                    crate::prefs::show_mm(app, tool.diameter, 1),
                    crate::prefs::show_mm(app, tool.flute_length, 1),
                    tool.extra.overall_length.map(|v| crate::prefs::show_mm(app, v, 1)).unwrap_or_default(),
                    app.tr_label(tool.shape.label()).to_string(),
                ];
                for (k, cell) in cells.iter().enumerate() {
                    let x = rect.left() + width * cols[k + 1] + 4.0;
                    let w = width * (cols.get(k + 2).copied().unwrap_or(1.0) - cols[k + 1]) - 8.0;
                    let clip = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + w.max(1.0), rect.bottom()));
                    ui.painter().with_clip_rect(clip).text(
                        egui::pos2(x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        cell,
                        font.clone(),
                        text_colour,
                    );
                }
                if response.clicked() {
                    f.selected = Some(tool.number);
                }
                // A double click opens the tool, as Fusion's Edit does.
                if response.double_clicked() {
                    f.selected = Some(tool.number);
                    f.edit = Some((Some(tool.number), tool_fields(app, tool)));
                    f.tab = 0;
                }
            }
        });
    ui.separator();
    // The picked tool's cutting data, or what to do.
    let picked = f.selected.and_then(|n| tools.iter().find(|t| t.number == n)).cloned();
    let Some(tool) = picked else {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, (height - table_height).max(row_h * 3.0) * 0.6), egui::Sense::hover());
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            app.tr_label("Select a tool"),
            egui::TextStyle::Heading.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        return enter;
    };
    ui.horizontal(|ui| {
        ui.strong(app.tr_label("Cutting data"));
        if crate::ui_kit::button(ui, app.tr_label("Edit Tool"), crate::ui_kit::Button::Enabled(true)).clicked() {
            f.edit = Some((Some(tool.number), tool_fields(app, &tool)));
            f.tab = 3;
        }
    });
    let feed = |v: f64| format!("{} /min", crate::prefs::show_mm(app, v, 1));
    egui::Grid::new("cam_lib_summary").num_columns(4).spacing(egui::vec2(t.space_24, t.space_4)).show(ui, |ui| {
        ui.label(app.tr_label("Spindle speed"));
        ui.label(format!("{} rpm", tool.spindle_rpm));
        ui.label(app.tr_label("Cutting feedrate"));
        ui.label(feed(tool.feed));
        ui.end_row();
        ui.label(app.tr_label("Plunge feedrate"));
        ui.label(feed(tool.plunge_feed));
        ui.label(app.tr_label("Ramp feedrate"));
        ui.label(feed(tool.extra.ramp_feed.unwrap_or(tool.plunge_feed)));
        ui.end_row();
    });
    enter
}

/// The tool editor: where the tool is, its tabs, and the tool drawn to scale beside them.
fn tool_editor(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut LibraryForm, height: f32) -> bool {
    let t = solidcraft_theme::Tokens::get();
    let Some((replace, mut fields)) = f.edit.take() else { return false };
    let library = library_name(f).unwrap_or_else(|| app.tr_label("Document").to_string());
    let width = ui.available_width();
    let picture_w = (width * 0.26).clamp(t.form_card_width * 0.8, t.form_card_width * 1.4);
    let main_w = (width - picture_w - t.space_12).max(t.form_card_width);
    let mut save = false;
    let mut cancel = false;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(main_w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(main_w);
            let title = match tool_from_fields(app, &fields) {
                Ok(tool) => row_name(app, &tool),
                Err(_) => fields.name.clone(),
            };
            ui.label(egui::RichText::new(format!("{library}  /  {title}")).weak());
            let labels = [
                app.tr_label("General"),
                app.tr_label("Cutter"),
                app.tr_label("Shaft and holder"),
                app.tr_label("Cutting data"),
                app.tr_label("Post processor"),
            ];
            f.tab = f.tab.min(labels.len() - 1);
            crate::ui_kit::segmented(ui, &mut f.tab, &labels, crate::ui_kit::Segments { page_switch: true, compact: true, ..Default::default() });
            egui::ScrollArea::vertical().id_salt("cam_lib_editor").max_height((height - t.control_height * 3.5).max(t.control_height * 4.0)).show(
                ui,
                |ui| {
                    save |= editor(app, ui, f.tab, &mut fields);
                },
            );
            ui.horizontal(|ui| {
                save |= crate::ui_kit::button(ui, app.tr_label("Save Tool"), crate::ui_kit::Button::Primary).clicked();
                cancel |= crate::ui_kit::button(ui, app.tr_label("Cancel"), crate::ui_kit::Button::Enabled(true)).clicked();
                if let Some(Err(e)) = &f.note {
                    crate::ui_kit::text(ui, e, crate::ui_kit::Text::Error("cam_library_note"));
                }
            });
        });
        let (rect, _) = ui.allocate_exact_size(egui::vec2(picture_w, height - t.space_8), egui::Sense::hover());
        paint_tool_picture(app, ui, rect, &fields);
    });
    if cancel {
        f.note = None;
        return false;
    }
    if save {
        match tool_from_fields(app, &fields) {
            Ok(tool) => {
                let number = tool.number;
                let value = serde_json::to_value(&tool).unwrap_or(Value::Null);
                let ok = match library_name(f) {
                    None => act(app, f, "cam.tool.put", json!({ "tool": value, "replace": replace }), "Tool saved"),
                    Some(name) => act(app, f, "cam.library.put", json!({ "library": name, "tool": value, "replace": replace }), "Tool saved"),
                };
                if ok {
                    f.selected = Some(number);
                    return false;
                }
            }
            Err(e) => f.note = Some(Err(e)),
        }
    }
    f.edit = Some((replace, fields));
    false
}

/// The tool to scale on a grid, as it sits in a holder: holder, shank, flutes and tip, with the
/// tip on the X axis. Drawn from the tool's sizes; the holder is a plain collet chuck outline.
fn paint_tool_picture(app: &SolveApp, ui: &egui::Ui, rect: egui::Rect, f: &ToolFields) {
    let p = ui.painter_at(rect);
    let visuals = ui.visuals();
    p.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let d = mm(app, &f.diameter).filter(|v| *v > 0.0).unwrap_or(6.0);
    let flute = mm(app, &f.flute_length).filter(|v| *v > 0.0).unwrap_or(d * 3.0);
    let shaft = mm(app, &f.shaft_diameter).filter(|v| *v > 0.0).unwrap_or(d);
    let overall = mm(app, &f.overall_length).filter(|v| *v > flute).unwrap_or(flute * 2.0);
    let below = mm(app, &f.length_below_holder).filter(|v| *v > 0.0 && *v <= overall).unwrap_or(overall * 0.75);
    let holder_h = (shaft * 3.0).max(30.0);
    let holder_w = (shaft * 2.5).max(28.0);
    // Scale: holder and tool fill the height, with a margin.
    let total = below + holder_h;
    let wide = holder_w.max(d) * 1.6;
    let scale = ((rect.height() as f64 * 0.85) / total).min((rect.width() as f64 * 0.85) / wide) as f32;
    let tip = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.07 + (total as f32) * scale);
    let at = |x: f64, z: f64| egui::pos2(tip.x + x as f32 * scale, tip.y - z as f32 * scale);
    // The grid: a quarter inch (or 5 mm), doubled until it is not too fine.
    let mut step: f64 = if inches(app) { 6.35 } else { 5.0 };
    while (step as f32) * scale < 8.0 {
        step *= 2.0;
    }
    let grid = egui::Stroke::new(0.5, visuals.weak_text_color().gamma_multiply(0.35));
    let cols = (rect.width() / (step as f32 * scale)) as i32 / 2 + 1;
    for k in -cols..=cols {
        let x = tip.x + k as f32 * step as f32 * scale;
        p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], grid);
    }
    let rows = (rect.height() / (step as f32 * scale)) as i32 + 1;
    for k in -rows..=rows {
        let y = tip.y - k as f32 * step as f32 * scale;
        p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], grid);
    }
    let axis = egui::Stroke::new(1.0, visuals.text_color().gamma_multiply(0.6));
    p.line_segment([egui::pos2(rect.left(), tip.y), egui::pos2(rect.right(), tip.y)], axis);
    p.line_segment([egui::pos2(tip.x, tip.y), egui::pos2(tip.x, rect.bottom())], axis);
    let font = egui::TextStyle::Heading.resolve(ui.style());
    let t = solidcraft_theme::Tokens::get();
    p.text(egui::pos2(rect.right() - 8.0, tip.y - 4.0), egui::Align2::RIGHT_BOTTOM, "+X", font.clone(), t.axis_x);
    p.text(egui::pos2(rect.center().x + 8.0, rect.top() + 4.0), egui::Align2::LEFT_TOP, "+Z", font, t.axis_z);
    // Holder: flange, body and nut, over the shank's top.
    let holder = egui::Color32::from_rgb(88, 140, 170);
    let hz = below;
    let (hw, fw) = (holder_w / 2.0, holder_w * 0.62);
    p.add(egui::Shape::convex_polygon(
        vec![at(-shaft * 0.9, hz), at(shaft * 0.9, hz), at(hw * 0.75, hz + holder_h * 0.18), at(-hw * 0.75, hz + holder_h * 0.18)],
        holder,
        egui::Stroke::NONE,
    ));
    p.rect_filled(egui::Rect::from_two_pos(at(-hw * 0.75, hz + holder_h * 0.18), at(hw * 0.75, hz + holder_h * 0.7)), 2.0, holder);
    p.rect_filled(egui::Rect::from_two_pos(at(-fw, hz + holder_h * 0.7), at(fw, hz + holder_h * 0.82)), 2.0, holder.gamma_multiply(0.85));
    p.rect_filled(egui::Rect::from_two_pos(at(-hw * 0.8, hz + holder_h * 0.82), at(hw * 0.8, hz + holder_h)), 2.0, holder);
    // Shank, then flutes and tip.
    p.rect_filled(egui::Rect::from_two_pos(at(-shaft / 2.0, flute), at(shaft / 2.0, hz)), 0.0, egui::Color32::from_gray(150));
    let gold = egui::Color32::from_rgb(201, 155, 40);
    let shape = CamToolShape::ALL.get(f.shape).copied().unwrap_or_default();
    let r = d / 2.0;
    let tip_h = match shape {
        CamToolShape::BallEndMill => r,
        CamToolShape::VBit | CamToolShape::Drill | CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet => {
            let angle = plain(&f.tip_angle).unwrap_or(if shape == CamToolShape::Drill { 118.0 } else { 90.0 }).clamp(10.0, 170.0);
            r / (angle.to_radians() / 2.0).tan()
        }
        CamToolShape::FlatEndMill | CamToolShape::BullNose | CamToolShape::TaperedMill => 0.0,
    }
    .min(flute);
    if shape == CamToolShape::TaperedMill {
        // The sides lean out by the taper angle up the flutes.
        let lean = flute * plain(&f.tip_angle).unwrap_or(3.0).clamp(0.0, 60.0).to_radians().tan();
        p.add(egui::Shape::convex_polygon(vec![at(-r, 0.0), at(r, 0.0), at(r + lean, flute), at(-r - lean, flute)], gold, egui::Stroke::NONE));
    } else {
        p.rect_filled(egui::Rect::from_two_pos(at(-r, tip_h), at(r, flute)), 0.0, gold);
    }
    match shape {
        CamToolShape::BallEndMill => {
            p.circle_filled(at(0.0, r), r as f32 * scale, gold);
        }
        CamToolShape::VBit | CamToolShape::Drill | CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet => {
            p.add(egui::Shape::convex_polygon(vec![at(-r, tip_h), at(r, tip_h), at(0.0, 0.0)], gold, egui::Stroke::NONE));
        }
        CamToolShape::FlatEndMill | CamToolShape::BullNose | CamToolShape::TaperedMill => {}
    }
    p.circle_filled(tip, 3.5, visuals.text_color());
    // The grid's size.
    let label = if inches(app) && (step - 6.35).abs() < 1e-9 { "1/4 in".to_string() } else { crate::prefs::show_mm(app, step, 1) };
    p.text(
        rect.right_bottom() + egui::vec2(-8.0, -6.0),
        egui::Align2::RIGHT_BOTTOM,
        label,
        egui::TextStyle::Small.resolve(ui.style()),
        visuals.weak_text_color(),
    );
}

fn editor(app: &SolveApp, ui: &mut egui::Ui, tab: usize, f: &mut ToolFields) -> bool {
    let mut enter = false;
    let section = |ui: &mut egui::Ui, id: &str, title: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
        crate::ui_kit::section(ui, id, title, true, |ui| body(ui));
    };
    match tab {
        0 => section(ui, "cam_tool_general", "General", &mut |ui| {
            enter |= text_row(ui, "Description", &mut f.name, "").0;
            enter |= text_row(ui, "Vendor", &mut f.vendor, "").0;
            enter |= text_row(ui, "Product ID", &mut f.product_id, "").0;
        }),
        1 => section(ui, "cam_tool_cutter", "Cutter", &mut |ui| {
            let shapes: Vec<&str> = CamToolShape::ALL.iter().map(|s| app.tr_label(s.label())).collect();
            choice_row(ui, "Type", "cam_lib_shape", &mut f.shape, &shapes);
            let shape = CamToolShape::ALL.get(f.shape).copied().unwrap_or_default();
            enter |= text_row(ui, "Flutes", &mut f.flutes, "2").0;
            enter |= expr_row(ui, "Tool Diameter", &mut f.diameter);
            if matches!(shape, CamToolShape::BullNose | CamToolShape::TaperedMill) {
                enter |= expr_row(ui, "Corner Radius", &mut f.corner_radius);
            }
            // A tapered mill's taper, per side, kept as its tip angle (PureCAD).
            if shape == CamToolShape::TaperedMill {
                enter |= text_row(ui, "Taper Angle (degrees)", &mut f.tip_angle, "3").0;
            }
            if matches!(shape, CamToolShape::VBit | CamToolShape::Drill) {
                enter |= text_row(ui, "Tip Angle (degrees)", &mut f.tip_angle, if shape == CamToolShape::Drill { "118" } else { "90" }).0;
            }
            if shape == CamToolShape::VBit {
                enter |= expr_row(ui, "Tip Diameter", &mut f.tip_diameter);
            }
            enter |= expr_row(ui, "Flute Length", &mut f.flute_length);
            enter |= expr_row(ui, "Shoulder Length", &mut f.shoulder_length);
            enter |= expr_row(ui, "Overall Length", &mut f.overall_length);
        }),
        2 => {
            section(ui, "cam_tool_shaft", "Shaft", &mut |ui| {
                enter |= expr_row(ui, "Shaft Diameter", &mut f.shaft_diameter);
            });
            // Fusion's Holder: checked for running into the stock and the fixtures.
            section(ui, "cam_tool_holder", "Holder", &mut |ui| {
                enter |= text_row(ui, "Holder Name", &mut f.holder_name, "").0;
                enter |= expr_row(ui, "Holder Diameter", &mut f.holder_diameter);
                enter |= expr_row(ui, "Holder Length", &mut f.holder_length);
                enter |= expr_row(ui, "Length Below Holder", &mut f.length_below_holder);
            });
        }
        3 => cutting_data(app, ui, f, false),
        _ => section(ui, "cam_tool_post", "Post processor", &mut |ui| {
            enter |= text_row(ui, "Tool Number", &mut f.number, "").0;
            enter |= text_row(ui, "Length Offset", &mut f.length_offset, "").0;
            enter |= text_row(ui, "Diameter Offset", &mut f.diameter_offset, "").0;
            enter |= text_row(ui, "Comment", &mut f.comment, "").0;
        }),
    }
    enter
}

/// A field that shows the value it follows until it is typed; emptied, it follows again.
fn follow_row(ui: &mut egui::Ui, label: &str, text: &mut String, follows: &mut bool, source: &str) {
    if *follows {
        source.clone_into(text);
    }
    if text_row(ui, label, text, source).1 {
        *follows = text.trim().is_empty() || text.trim() == source.trim();
        if *follows {
            source.clone_into(text);
        }
    }
}

/// The Cutting data tab, laid out as Fusion's: speed, feedrates, vertical feedrates, passes and
/// coolant. Surface speed, feed per tooth and plunge feed per revolution are worked out from the
/// others; typing one sets the spindle speed, cutting feed or plunge feed it comes from. A
/// feedrate left empty follows the one its hint names.
pub fn cutting_data(app: &SolveApp, ui: &mut egui::Ui, f: &mut ToolFields, in_operation: bool) {
    // A speed, feed, diameter or flute count changed elsewhere (or below last frame).
    if f.base != base_of(f) {
        derive(app, f, "");
    }
    let per_min = if inches(app) { "in/min" } else { "mm/min" };
    let surface_unit = if inches(app) { "ft/min" } else { "m/min" };
    let rpm = plain(&f.rpm).unwrap_or(0.0);
    let flutes = f.flutes.trim().parse::<f64>().unwrap_or(0.0);
    let d = mm(app, &f.diameter).unwrap_or(0.0);
    // Fusion's Preset: picking one puts its feeds and speeds in; dim while the tool has none.
    let mut names: Vec<String> = vec![app.tr_label("(none)").to_string()];
    names.extend(f.presets.iter().map(|p| p.name.clone()));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let was = f.preset;
    ui.add_enabled_ui(!f.presets.is_empty(), |ui| choice_row(ui, "Preset", "cam_tool_preset", &mut f.preset, &names));
    if f.preset != was
        && let Some(p) = f.preset.checked_sub(1).and_then(|i| f.presets.get(i)).cloned()
    {
        apply_preset(app, f, &p);
    }
    // The library keeps the presets: the values shown saved under a name, or the picked one
    // taken out.
    if !in_operation {
        crate::ui_kit::section(ui, "cam_tool_presets", "Presets", true, |ui| {
            text_row(ui, "Preset name", &mut f.preset_name, "");
            ui.horizontal(|ui| {
                let name = f.preset_name.trim().to_string();
                if crate::ui_kit::button(ui, app.tr_label("Save as preset"), crate::ui_kit::Button::Enabled(!name.is_empty())).clicked()
                    && let Some(p) = preset_of(app, f, &name)
                {
                    match f.presets.iter().position(|x| x.name == name) {
                        Some(i) => f.presets[i] = p,
                        None => f.presets.push(p),
                    }
                    f.preset = f.presets.iter().position(|x| x.name == name).map_or(0, |i| i + 1);
                }
                if crate::ui_kit::button(ui, app.tr_label("Delete preset"), crate::ui_kit::Button::Enabled(f.preset > 0)).clicked() {
                    if let Some(i) = f.preset.checked_sub(1).filter(|i| *i < f.presets.len()) {
                        f.presets.remove(i);
                    }
                    f.preset = 0;
                }
            });
        });
    }
    crate::ui_kit::section(ui, "cam_tool_speed", "Speed", true, |ui| {
        text_row(ui, "Spindle speed (rpm)", &mut f.rpm, "");
        if text_row(ui, &format!("{} ({surface_unit})", app.tr_label("Surface speed")), &mut f.surface_speed, "").1
            && let Some(ss) = plain(&f.surface_speed)
            && d > 0.0
        {
            let ss_mm = if inches(app) { ss * 304.8 } else { ss * 1000.0 };
            f.rpm = trim(format!("{:.1}", ss_mm / (std::f64::consts::PI * d)));
            derive(app, f, "surface_speed");
        }
        follow_row(ui, "Ramp spindle speed (rpm)", &mut f.ramp_spindle, &mut f.follows.ramp_spindle, &f.rpm.clone());
    });
    crate::ui_kit::section(ui, "cam_tool_feeds", "Feedrates", true, |ui| {
        text_row(ui, &format!("{} ({per_min})", app.tr_label("Cutting feedrate")), &mut f.feed, "");
        if text_row(ui, "Feed per tooth", &mut f.feed_per_tooth, "").1
            && let Some(fpt) = mm(app, &f.feed_per_tooth)
        {
            f.feed = shown_feed(app, fpt * rpm * flutes);
            derive(app, f, "feed_per_tooth");
        }
        let feed = f.feed.clone();
        follow_row(ui, "Lead-In Feed (per minute)", &mut f.lead_in_feed, &mut f.follows.lead_in, &feed);
        follow_row(ui, "Lead-Out Feed (per minute)", &mut f.lead_out_feed, &mut f.follows.lead_out, &feed);
        follow_row(ui, "Transition feedrate", &mut f.transition_feed, &mut f.follows.transition, &feed);
        let plunge = f.plunge_feed.clone();
        follow_row(ui, "Ramp Feed (per minute)", &mut f.ramp_feed, &mut f.follows.ramp_feed, &plunge);
        text_row(ui, "Ramp Angle (degrees)", &mut f.ramp_angle, "2");
    });
    crate::ui_kit::section(ui, "cam_tool_vertical", "Vertical feedrates", true, |ui| {
        text_row(ui, &format!("{} ({per_min})", app.tr_label("Plunge feedrate")), &mut f.plunge_feed, "");
        if text_row(ui, "Plunge feed per revolution", &mut f.plunge_per_rev, "").1
            && let Some(ppr) = mm(app, &f.plunge_per_rev)
        {
            f.plunge_feed = shown_feed(app, ppr * rpm);
            derive(app, f, "plunge_per_rev");
        }
    });
    // An operation sets its own passes (its Passes tab); the library keeps the tool's.
    if !in_operation {
        passes_and_linking(app, ui, f);
    }
    let coolants: Vec<&str> = COOLANTS.iter().map(|c| app.tr_label(c.1)).collect();
    choice_row(ui, "Coolant", "cam_tool_coolant", &mut f.coolant, &coolants);
}

fn passes_and_linking(app: &SolveApp, ui: &mut egui::Ui, f: &mut ToolFields) {
    crate::ui_kit::section(ui, "cam_tool_passes", "Passes and linking", true, |ui| {
        crate::ui_kit::row(ui, app.tr_label("Use stepdown"), |ui| ui.checkbox(&mut f.use_stepdown, ""));
        if f.use_stepdown {
            expr_row(ui, "Stepdown", &mut f.stepdown);
        }
        crate::ui_kit::row(ui, app.tr_label("Use stepover"), |ui| ui.checkbox(&mut f.use_stepover, ""));
        if f.use_stepover {
            expr_row(ui, "Stepover", &mut f.stepover);
        }
    });
}
