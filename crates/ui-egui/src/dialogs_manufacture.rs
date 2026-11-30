//! PureCAD's Manufacture dialogs: New Setup (its Setup, Stock and Post Process sections, as Fusion
//! lays them out) and the operations the CAM engine runs (Face, 2D Contour, 2D Pocket, 2D Adaptive
//! and Drill): the tool, the geometry (sketch profiles, picked in the view or in the browser) and
//! the heights and passes. The engine's commands do the work (`cmd/cam.rs`).
use serde_json::{Map, Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::cam::{CamOperation, CamOperationKind, CamSetup, ContourSide, StockPoint};

use crate::{
    SolveApp,
    dialogs::{Dialog, Kind},
    selection::{PROFILES, SelInput},
    ui_kit::{choice_row, expr_row, text_row},
};

/// The dialog's state: a setup's fields, or an operation's.
#[derive(Clone, Debug)]
pub enum Cam {
    Setup(SetupForm),
    Operation(OperationForm),
}

impl Cam {
    pub fn title(&self) -> &'static str {
        match self {
            Cam::Setup(_) => "New Setup",
            Cam::Operation(o) => o.op.label(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SetupForm {
    pub name: String,
    /// An index into `solidcraft_cam::dialects()`.
    pub dialect: usize,
    /// An index into [`StockPoint::ALL`].
    pub origin: usize,
    pub stock_side: String,
    pub stock_top: String,
    pub stock_bottom: String,
    pub program: String,
    pub comment: String,
    pub work_offset: String,
    /// 0 millimetres, 1 inches.
    pub units: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Face,
    Contour,
    Pocket,
    Adaptive,
    Drill,
}

impl Op {
    fn command(self) -> &'static str {
        match self {
            Op::Face => "cam.2d.face",
            Op::Contour => "cam.2d.contour",
            Op::Pocket => "cam.2d.pocket",
            Op::Adaptive => "cam.2d.adaptive",
            Op::Drill => "cam.drill",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Op::Face => "Face",
            Op::Contour => "2D Contour",
            Op::Pocket => "2D Offset Roughing (Pocket)",
            Op::Adaptive => "2D Adaptive Roughing",
            Op::Drill => "Drill",
        }
    }
    fn of(kind: &CamOperationKind) -> Op {
        match kind {
            CamOperationKind::Face { .. } => Op::Face,
            CamOperationKind::Contour { .. } => Op::Contour,
            CamOperationKind::Pocket { .. } => Op::Pocket,
            CamOperationKind::Adaptive { .. } => Op::Adaptive,
            CamOperationKind::Drill { .. } => Op::Drill,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OperationForm {
    pub op: Op,
    pub name: String,
    pub tool_diameter: String,
    pub rpm: String,
    /// Feeds are lengths a minute, typed in the design's units.
    pub feed: String,
    pub plunge_feed: String,
    pub depth: String,
    pub step_down: String,
    pub stepover: String,
    pub stock_to_leave: String,
    /// Contour: 0 outside, 1 inside, 2 on.
    pub side: usize,
    pub tabs: String,
    /// Drill: 0 one plunge, 1 peck.
    pub peck: usize,
}

const ORIGIN_LABELS: [&str; 7] = [
    "Stock top, front left corner",
    "Stock top, front right corner",
    "Stock top, back left corner",
    "Stock top, back right corner",
    "Stock top, centre",
    "Stock bottom, front left corner",
    "Stock bottom, centre",
];

/// A length in the design's units, for a field.
fn shown(app: &SolveApp, mm: f64) -> String {
    crate::prefs::show_mm(app, mm, 1)
}

fn mm(app: &SolveApp, text: &str) -> Option<f64> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
}

pub fn start(app: &SolveApp, id: &str) -> Option<(Kind, Vec<SelInput>)> {
    if id == "cam.setup.new" {
        return Some((Kind::Cam(Cam::Setup(setup_form(app, None))), Vec::new()));
    }
    let op = match id {
        "cam.2d.face" => Op::Face,
        "cam.2d.contour" => Op::Contour,
        "cam.2d.pocket" => Op::Pocket,
        "cam.2d.adaptive" => Op::Adaptive,
        "cam.drill" => Op::Drill,
        _ => return None,
    };
    Some((Kind::Cam(Cam::Operation(operation_form(app, op, None))), inputs(op)))
}

fn inputs(op: Op) -> Vec<SelInput> {
    match op {
        Op::Face => Vec::new(),
        Op::Drill => vec![SelInput::new("ui.cam.circles", PROFILES, true)],
        _ => vec![SelInput::new("ui.cam.geometry", PROFILES, true)],
    }
}

fn setup_form(app: &SolveApp, setup: Option<&CamSetup>) -> SetupForm {
    let default = CamSetup::new(0, format!("Setup{}", app.session.doc.cam.setups.len() + 1));
    let s = setup.unwrap_or(&default);
    let dialects = solidcraft_engine::cam::dialects();
    SetupForm {
        name: s.name.clone(),
        dialect: dialects.iter().position(|d| d.id() == s.dialect).unwrap_or(0),
        origin: StockPoint::ALL.iter().position(|p| *p == s.origin).unwrap_or(0),
        stock_side: shown(app, s.stock.side),
        stock_top: shown(app, s.stock.top),
        stock_bottom: shown(app, s.stock.bottom),
        program: s.program.number.clone(),
        comment: s.program.comment.clone(),
        work_offset: s.program.work_offset.saturating_sub(1).to_string(),
        units: usize::from(s.post.units == solidcraft_engine::cam::Units::Inches || (setup.is_none() && app.session.doc.units == "in")),
    }
}

fn operation_form(app: &SolveApp, op: Op, existing: Option<&CamOperation>) -> OperationForm {
    let default_tool =
        if op == Op::Drill { solidcraft_engine::doc::cam::CamTool::drill(1, 5.0) } else { solidcraft_engine::doc::cam::CamTool::end_mill(1, 6.0) };
    let tool = existing.map_or(&default_tool, |o| &o.tool);
    let (depth, stepover, side, tabs, peck) = match existing.map(|o| &o.kind) {
        Some(CamOperationKind::Face { depth, stepover }) => (*depth, *stepover, 0, 0, false),
        Some(CamOperationKind::Contour { depth, side, tabs, .. }) => (
            Some(*depth),
            None,
            match side {
                ContourSide::Outside => 0,
                ContourSide::Inside => 1,
                ContourSide::On => 2,
            },
            tabs.map_or(0, |t| t.count),
            false,
        ),
        Some(CamOperationKind::Pocket { depth, stepover, .. } | CamOperationKind::Adaptive { depth, stepover, .. }) => {
            (Some(*depth), *stepover, 0, 0, false)
        }
        Some(CamOperationKind::Drill { depth, peck, .. }) => (Some(*depth), None, 0, 0, *peck),
        None => (if op == Op::Face { None } else { Some(if op == Op::Drill { 5.0 } else { 3.0 }) }, None, 0, 0, false),
    };
    OperationForm {
        op,
        name: existing.map(|o| o.name.clone()).unwrap_or_default(),
        tool_diameter: shown(app, tool.diameter),
        rpm: format!("{}", tool.spindle_rpm),
        feed: shown(app, tool.feed),
        plunge_feed: shown(app, tool.plunge_feed),
        depth: depth.map(|d| shown(app, d)).unwrap_or_default(),
        step_down: existing.and_then(|o| o.step_down).map(|d| shown(app, d)).unwrap_or_default(),
        stepover: stepover.map(|d| shown(app, d)).unwrap_or_default(),
        stock_to_leave: existing.map(|o| shown(app, o.stock_to_leave)).unwrap_or_else(|| shown(app, 0.0)),
        side,
        tabs: tabs.to_string(),
        peck: usize::from(peck),
    }
}

/// The dialog for an existing setup (the browser's Edit).
pub fn for_setup(app: &SolveApp, id: u64) -> Option<Dialog> {
    let setup = app.session.doc.cam.setup(id)?;
    let mut d = Dialog::new(Kind::Cam(Cam::Setup(setup_form(app, Some(setup)))), Vec::new());
    d.extra.insert("setup".into(), json!(id));
    Some(d)
}

/// The dialog for an existing operation (the browser's Edit).
pub fn for_operation(app: &SolveApp, id: u64) -> Option<Dialog> {
    let op = app.session.doc.cam.setups.iter().flat_map(|s| &s.operations).find(|o| o.id == id)?;
    let kind = Op::of(&op.kind);
    let mut d = Dialog::new(Kind::Cam(Cam::Operation(operation_form(app, kind, Some(op)))), inputs(kind));
    d.extra.insert("operation".into(), json!(id));
    Some(d)
}

pub fn rows(app: &SolveApp, ui: &mut egui::Ui, c: &mut Cam) -> bool {
    match c {
        Cam::Setup(f) => setup_rows(app, ui, f),
        Cam::Operation(f) => operation_rows(app, ui, f),
    }
}

fn setup_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut SetupForm) -> bool {
    let mut enter = false;
    let dialects = solidcraft_engine::cam::dialects();
    let names: Vec<String> = dialects.iter().map(|d| d.label().to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    crate::ui_kit::section(ui, "cam_setup_machine", "Setup", true, |ui| {
        enter |= text_row(ui, "Name", &mut f.name, "").1;
        choice_row(ui, "Machine", "cam_dialect", &mut f.dialect, &names);
        let origins: Vec<&str> = ORIGIN_LABELS.iter().map(|l| app.tr_label(l)).collect();
        choice_row(ui, "Origin", "cam_origin", &mut f.origin, &origins);
    });
    crate::ui_kit::section(ui, "cam_setup_stock", "Stock", true, |ui| {
        enter |= expr_row(ui, "Stock Side Offset", &mut f.stock_side);
        enter |= expr_row(ui, "Stock Top Offset", &mut f.stock_top);
        enter |= expr_row(ui, "Stock Bottom Offset", &mut f.stock_bottom);
    });
    crate::ui_kit::section(ui, "cam_setup_post", "Post Process", true, |ui| {
        enter |= text_row(ui, "Program Name/Number", &mut f.program, "").1;
        enter |= text_row(ui, "Program Comment", &mut f.comment, "").1;
        enter |= text_row(ui, "WCS Offset", &mut f.work_offset, "0").1;
        choice_row(ui, "Program Units", "cam_units", &mut f.units, &[app.tr_label("Millimetres"), app.tr_label("Inches")]);
    });
    enter
}

fn operation_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut OperationForm) -> bool {
    let mut enter = false;
    crate::ui_kit::section(ui, "cam_op_tool", "Tool", true, |ui| {
        enter |= expr_row(ui, "Tool Diameter", &mut f.tool_diameter);
        enter |= text_row(ui, "Spindle Speed (rpm)", &mut f.rpm, "").1;
        enter |= expr_row(ui, "Cutting Feed (per minute)", &mut f.feed);
        enter |= expr_row(ui, "Plunge Feed (per minute)", &mut f.plunge_feed);
    });
    crate::ui_kit::section(ui, "cam_op_passes", "Passes", true, |ui| {
        if f.op == Op::Contour {
            choice_row(ui, "Side", "cam_side", &mut f.side, &[app.tr_label("Outside"), app.tr_label("Inside"), app.tr_label("On")]);
        }
        enter |= expr_row(ui, if f.op == Op::Face { "Depth (empty: to the model's top)" } else { "Depth" }, &mut f.depth);
        if f.op != Op::Drill {
            enter |= expr_row(ui, "Maximum Step Down", &mut f.step_down);
        }
        if matches!(f.op, Op::Face | Op::Pocket | Op::Adaptive) {
            enter |= expr_row(ui, "Stepover", &mut f.stepover);
        }
        if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
            enter |= expr_row(ui, "Stock to Leave", &mut f.stock_to_leave);
        }
        if f.op == Op::Contour {
            enter |= text_row(ui, "Tabs", &mut f.tabs, "0").1;
        }
        if f.op == Op::Drill {
            choice_row(ui, "Cycle", "cam_cycle", &mut f.peck, &[app.tr_label("Drilling"), app.tr_label("Peck drilling")]);
        }
    });
    enter |= text_row(ui, "Name", &mut f.name, "").1;
    enter
}

pub fn commands(app: &SolveApp, c: &Cam, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    match c {
        Cam::Setup(f) => setup_command(app, f, extra),
        Cam::Operation(f) => operation_command(app, f, inputs, extra),
    }
}

fn length_arg(app: &SolveApp, args: &mut Map<String, Value>, key: &str, label: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let v = mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))?;
    args.insert(key.into(), json!(v));
    Ok(())
}

fn setup_command(app: &SolveApp, f: &SetupForm, extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut args = Map::new();
    args.insert("name".into(), json!(f.name.trim()));
    if let Some(d) = solidcraft_engine::cam::dialects().get(f.dialect) {
        args.insert("dialect".into(), json!(d.id()));
    }
    if let Some(p) = StockPoint::ALL.get(f.origin) {
        args.insert("origin".into(), json!(p.id()));
    }
    length_arg(app, &mut args, "stock_side", "Stock Side Offset", &f.stock_side)?;
    length_arg(app, &mut args, "stock_top", "Stock Top Offset", &f.stock_top)?;
    length_arg(app, &mut args, "stock_bottom", "Stock Bottom Offset", &f.stock_bottom)?;
    args.insert("program".into(), json!(f.program.trim()));
    args.insert("comment".into(), json!(f.comment));
    let offset: u8 = f.work_offset.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("WCS Offset"), f.work_offset))?;
    args.insert("work_offset".into(), json!(offset));
    args.insert("inches".into(), json!(f.units == 1));
    let cmd = match extra.get("setup") {
        Some(id) => {
            args.insert("setup".into(), id.clone());
            "cam.setup.edit"
        }
        None => "cam.setup.new",
    };
    Ok(vec![(cmd.into(), Value::Object(args))])
}

fn operation_command(app: &SolveApp, f: &OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut args = Map::new();
    if !f.name.trim().is_empty() {
        args.insert("name".into(), json!(f.name.trim()));
    }
    length_arg(app, &mut args, "tool_diameter", "Tool Diameter", &f.tool_diameter)?;
    if !f.rpm.trim().is_empty() {
        let rpm: f64 = f.rpm.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Spindle Speed (rpm)"), f.rpm))?;
        args.insert("rpm".into(), json!(rpm));
    }
    length_arg(app, &mut args, "feed", "Cutting Feed (per minute)", &f.feed)?;
    length_arg(app, &mut args, "plunge_feed", "Plunge Feed (per minute)", &f.plunge_feed)?;
    length_arg(app, &mut args, "depth", "Depth", &f.depth)?;
    if f.op != Op::Drill {
        length_arg(app, &mut args, "step_down", "Maximum Step Down", &f.step_down)?;
    }
    if matches!(f.op, Op::Face | Op::Pocket | Op::Adaptive) {
        length_arg(app, &mut args, "stepover", "Stepover", &f.stepover)?;
    }
    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
        length_arg(app, &mut args, "stock_to_leave", "Stock to Leave", &f.stock_to_leave)?;
    }
    if f.op == Op::Contour {
        args.insert("side".into(), json!(["outside", "inside", "on"].get(f.side).copied().unwrap_or("outside")));
        let tabs: u32 = f.tabs.trim().parse().unwrap_or(0);
        args.insert("tabs".into(), json!(tabs));
    }
    if f.op == Op::Drill {
        args.insert("peck".into(), json!(f.peck == 1));
    }
    // The picked profiles: one sketch's, by index.
    if f.op != Op::Face {
        let picked: Vec<(u64, usize)> = crate::selection::items(inputs, 0)
            .iter()
            .filter_map(|s| match s {
                Sel::Profile { sketch, index } => Some((*sketch, *index)),
                _ => None,
            })
            .collect();
        match picked.first() {
            Some(&(sketch, _)) => {
                if picked.iter().any(|(s, _)| *s != sketch) {
                    return Err(app.tr_by_id("ui.cam.one_sketch").to_string());
                }
                args.insert("sketch".into(), json!(sketch));
                if f.op != Op::Drill {
                    args.insert("profiles".into(), json!(picked.iter().map(|(_, i)| *i).collect::<Vec<_>>()));
                }
            }
            None if extra.contains_key("operation") => {}
            None => return Err(app.tr_by_id(if f.op == Op::Drill { "ui.cam.pick_circles" } else { "ui.cam.pick_geometry" }).to_string()),
        }
    }
    let cmd = match extra.get("operation") {
        Some(id) => {
            args.insert("operation".into(), id.clone());
            "cam.operation.edit".to_string()
        }
        None => f.op.command().to_string(),
    };
    Ok(vec![(cmd, Value::Object(args))])
}
