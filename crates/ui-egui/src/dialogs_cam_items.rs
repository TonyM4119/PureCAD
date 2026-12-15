//! Manufacture's New Pattern and Manual NC forms (PureCAD). Thin: `cam.pattern.new` and
//! `cam.manual_nc` check everything and say what is wrong.

use crate::SolveApp;
use serde_json::{Map, Value, json};

/// A toolpath pattern's fields: which of the setup's operations it copies, and where to.
#[derive(Clone, Debug, Default)]
pub struct PatternForm {
    pub setup: Option<u64>,
    /// The setup's operations: id, name and whether the pattern copies it.
    pub operations: Vec<(u64, String, bool)>,
    /// Linear in X, linear in Y, or a grid in X and Y.
    pub kind: usize,
    pub count: String,
    pub spacing: String,
    pub count2: String,
    pub spacing2: String,
    /// By operation, preserve order, or by tool.
    pub order: usize,
    pub work_offsets: bool,
}

/// Manual NC's fields: the lines, and the operation they go before.
#[derive(Clone, Debug, Default)]
pub struct ManualForm {
    pub setup: Option<u64>,
    pub name: String,
    pub code: String,
    pub focus: bool,
    /// The setup's operations, by id and name; `before` 0 is the program's end, k the k-th.
    pub operations: Vec<(u64, String)>,
    pub before: usize,
}

/// The operations someone has cut with on a machine (their dialog ids, as `Op::command`):
/// every other CAM form says it is untested. Empty until the first air-cut is reported.
pub const PROVEN: &[&str] = &[];

/// The caution at the top of a CAM form whose operation nobody has cut with yet.
pub fn untested_notice(app: &SolveApp, ui: &mut egui::Ui, command: &str) {
    if PROVEN.contains(&command) {
        return;
    }
    crate::ui_kit::row(ui, app.tr_label("Untested"), |ui| {
        ui.colored_label(solidcraft_theme::Tokens::get().warning, app.tr_label("Not proven on a machine yet: Simulate and air-cut first"))
    });
}

/// The setup picked in the browser, else the last.
fn picked_setup(app: &SolveApp) -> Option<u64> {
    app.manufacture.picked.as_ref().map(|(id, _)| *id).or_else(|| app.session.doc.cam.setups.last().map(|s| s.id))
}

fn setup_operations(app: &SolveApp, setup: Option<u64>) -> Vec<(u64, String)> {
    setup.and_then(|id| app.session.doc.cam.setup(id)).map(|s| s.operations.iter().map(|o| (o.id, o.name.clone())).collect()).unwrap_or_default()
}

pub fn pattern_form(app: &SolveApp) -> PatternForm {
    let setup = picked_setup(app);
    let picked = app.manufacture.picked_op;
    let operations = setup_operations(app, setup).into_iter().map(|(id, name)| (id, name, Some(id) == picked)).collect();
    PatternForm {
        setup,
        operations,
        count: "2".into(),
        spacing: "50 mm".into(),
        count2: "2".into(),
        spacing2: "50 mm".into(),
        ..PatternForm::default()
    }
}

pub fn manual_form(app: &SolveApp) -> ManualForm {
    let setup = picked_setup(app);
    let operations = setup_operations(app, setup);
    // Before the operation picked in the browser, as Fusion puts it; else at the end.
    let before = app.manufacture.picked_op.and_then(|id| operations.iter().position(|o| o.0 == id)).map_or(0, |k| k + 1);
    ManualForm { setup, name: String::new(), code: String::new(), focus: true, operations, before }
}

pub fn pattern_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut PatternForm) -> bool {
    untested_notice(app, ui, "cam.pattern.new");
    let mut enter = false;
    crate::ui_kit::section(ui, "cam_pattern_operations", app.tr_label("Operations"), true, |ui| {
        if f.operations.is_empty() {
            crate::ui_kit::caption(ui, "", app.tr_label("The setup has no operations yet"));
        }
        for (id, name, on) in &mut f.operations {
            if crate::ui_kit::checkbox_row(ui, &format!("cam_pattern_op_{id}"), name, *on) {
                *on = !*on;
            }
        }
    });
    let kinds = [app.tr_label("Linear in X"), app.tr_label("Linear in Y"), app.tr_label("Grid")];
    crate::ui_kit::choice_row(ui, app.tr_label("Pattern Type"), "cam_pattern_kind", &mut f.kind, &kinds);
    let (first, second) =
        if f.kind == 2 { (app.tr_label("Count in X"), app.tr_label("Spacing in X")) } else { (app.tr_label("Count"), app.tr_label("Spacing")) };
    enter |= crate::ui_kit::text_row(ui, first, &mut f.count, "2").0;
    enter |= crate::ui_kit::expr_row(ui, second, &mut f.spacing);
    if f.kind == 2 {
        enter |= crate::ui_kit::text_row(ui, app.tr_label("Count in Y"), &mut f.count2, "2").0;
        enter |= crate::ui_kit::expr_row(ui, app.tr_label("Spacing in Y"), &mut f.spacing2);
    }
    let orders = [app.tr_label("Order by operation"), app.tr_label("Preserve order"), app.tr_label("Order by tool")];
    crate::ui_kit::choice_row(ui, app.tr_label("Operation Order"), "cam_pattern_order", &mut f.order, &orders);
    if crate::ui_kit::checkbox_row(ui, "cam_pattern_work_offsets", app.tr_label("Work offset per copy"), f.work_offsets) {
        f.work_offsets = !f.work_offsets;
    }
    enter
}

pub fn manual_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut ManualForm) -> bool {
    untested_notice(app, ui, "cam.manual_nc");
    let enter = crate::ui_kit::text_row(ui, app.tr_label("Name"), &mut f.name, app.tr_label("Manual NC")).0;
    let id = ui.scope_id().with("cam_manual_code");
    let response = crate::ui_kit::multiline_text_field(ui, app.tr_label("Code"), id, &mut f.code);
    if f.focus {
        response.request_focus();
        f.focus = false;
    }
    let mut places: Vec<&str> = vec![app.tr_label("End of program")];
    places.extend(f.operations.iter().map(|o| o.1.as_str()));
    crate::ui_kit::choice_row(ui, app.tr_label("Before"), "cam_manual_before", &mut f.before, &places);
    crate::ui_kit::caption(ui, "", app.tr_label("Written as it is, with the spindle and coolant off; not simulated"));
    enter
}

fn count(app: &SolveApp, text: &str, label: &str) -> Result<u32, String> {
    text.trim().parse::<u32>().map_err(|_| format!("{}: {}", app.tr_label(label), app.tr_label("a whole number")))
}

fn length(app: &SolveApp, text: &str, label: &str) -> Result<f64, String> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
        .ok_or_else(|| format!("{}: {}", app.tr_label(label), app.tr_label("a length")))
}

fn with_extra(mut args: Map<String, Value>, extra: &Map<String, Value>) -> Value {
    for (k, v) in extra {
        args.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(args)
}

pub fn pattern_commands(app: &SolveApp, f: &PatternForm, extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let operations: Vec<u64> = f.operations.iter().filter(|o| o.2).map(|o| o.0).collect();
    let mut args = Map::new();
    if let Some(setup) = f.setup {
        args.insert("setup".into(), json!(setup));
    }
    args.insert("operations".into(), json!(operations));
    args.insert("kind".into(), json!(if f.kind == 2 { "grid" } else { "linear" }));
    args.insert("direction".into(), json!(if f.kind == 1 { [0.0, 1.0] } else { [1.0, 0.0] }));
    args.insert("count".into(), json!(count(app, &f.count, "Count")?));
    args.insert("spacing".into(), json!(length(app, &f.spacing, "Spacing")?));
    if f.kind == 2 {
        args.insert("direction2".into(), json!([0.0, 1.0]));
        args.insert("count2".into(), json!(count(app, &f.count2, "Count in Y")?));
        args.insert("spacing2".into(), json!(length(app, &f.spacing2, "Spacing in Y")?));
    }
    args.insert("order".into(), json!(["by_operation", "preserve_order", "by_tool"].get(f.order).copied().unwrap_or("by_operation")));
    args.insert("work_offsets".into(), json!(f.work_offsets));
    Ok(vec![("cam.pattern.new".into(), with_extra(args, extra))])
}

pub fn manual_commands(f: &ManualForm, extra: &Map<String, Value>) -> Vec<(String, Value)> {
    let mut args = Map::new();
    if let Some(setup) = f.setup {
        args.insert("setup".into(), json!(setup));
    }
    if !f.name.trim().is_empty() {
        args.insert("name".into(), json!(f.name.trim()));
    }
    args.insert("code".into(), json!(f.code));
    if let Some(op) = f.before.checked_sub(1).and_then(|k| f.operations.get(k)) {
        args.insert("before".into(), json!(op.0));
    }
    vec![("cam.manual_nc".into(), with_extra(args, extra))]
}
