//! PureCAD's Manufacture dialogs: New Setup (its Setup, Stock and Post Process sections, as Fusion
//! lays them out), the operations the CAM engine runs (Face, 2D Contour, 2D Pocket, 2D Adaptive
//! and Drill: the tool, the geometry picked in the view or the browser, the heights and the
//! passes) and the Tool Library. The engine's commands do the work (`cmd/cam.rs`).
use serde_json::{Map, Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::cam::{
    AxisDir, CamEntry, CamLead, CamLeadOut, CamOperation, CamOperationKind, CamSetup, CamTool, CamToolShape, Compensation, ContourSide, CutDirection,
    Height, HeightFrom, OriginOn, StockMode, StockPoint,
};

use crate::dialogs_tool_library::{ToolFields, shown, shown_feed, tool_fields};
use crate::{
    SolveApp,
    dialogs::{Dialog, Kind},
    selection::{BODIES, ORIGIN, PROFILES, SelInput, VERTICES},
    ui_kit::{choice_row, expr_row, text_row},
};

/// The dialog's state: a setup's fields, an operation's, or the tool library's.
#[derive(Clone, Debug)]
pub enum Cam {
    Setup(Box<SetupForm>),
    Operation(Box<OperationForm>),
    Library(Box<crate::dialogs_tool_library::LibraryForm>),
}

impl Cam {
    pub fn title(&self) -> &'static str {
        match self {
            Cam::Setup(_) => "New Setup",
            Cam::Operation(o) => o.op.label(),
            Cam::Library(_) => "Tool Library",
        }
    }
}

/// The setup dialog's picks: the model's bodies, the origin point, the stock body.
const PICK_MODEL: usize = 0;
const PICK_ORIGIN: usize = 1;
const PICK_STOCK: usize = 2;

#[derive(Clone, Debug)]
pub struct SetupForm {
    /// The tab shown: 0 Setup, 1 Stock, 2 Post Process (as Fusion lays the dialog out).
    pub tab: usize,
    pub name: String,
    /// An index into `solidcraft_cam::dialects()`.
    pub dialect: usize,
    /// Indices into [`AxisDir::ALL`]: work Z and X.
    pub orient_z: usize,
    pub orient_x: usize,
    /// 0 the stock box, 1 the model box, 2 a picked point.
    pub origin_on: usize,
    /// 0 the box's top, 1 its bottom.
    pub origin_level: usize,
    /// An index into [`BOX_POINTS`].
    pub origin_point: usize,
    /// An index into [`STOCK_MODES`].
    pub stock_mode: usize,
    pub stock_side: String,
    pub stock_top: String,
    pub stock_bottom: String,
    pub stock_size: [String; 3],
    pub stock_diameter: String,
    pub stock_inner: String,
    pub stock_height: String,
    pub program: String,
    pub comment: String,
    pub work_offset: String,
    /// 0 millimetres, 1 inches.
    pub units: usize,
    /// The stock's size as last worked out, for the parameters it was worked out from.
    pub preview: Option<(String, Result<Value, String>)>,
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

/// A height's fields: what it is measured from, and how far above it (as typed).
#[derive(Clone, Debug)]
pub struct HeightField {
    pub from: HeightFrom,
    pub offset: String,
}

#[derive(Clone, Debug)]
pub struct OperationForm {
    pub op: Op,
    /// The tab shown, an index into [`OpTab::of`] (Fusion's Tool, Geometry, Heights, Passes and
    /// Linking).
    pub tab: usize,
    pub name: String,
    /// 0: the tool as typed; n: the library's tool n - 1, copied into the fields when picked.
    pub library: usize,
    pub tool: ToolFields,
    pub depth: String,
    pub step_down: String,
    pub stepover: String,
    pub stock_to_leave: String,
    /// Contour: 0 outside, 1 inside, 2 on.
    pub side: usize,
    pub tabs: String,
    /// Drill: 0 one plunge, 1 peck.
    pub peck: usize,
    pub clearance: HeightField,
    pub retract: HeightField,
    pub feed: HeightField,
    pub top: HeightField,
    pub bottom: HeightField,
    /// 0 climb, 1 conventional.
    pub direction: usize,
    /// 0 plunge, 1 ramp, 2 helix.
    pub entry: usize,
    pub ramp_angle: String,
    pub helix_radius: String,
    pub lead_in: bool,
    pub lead_out_on: bool,
    pub lead_out_same: bool,
    pub lead_out_radius: String,
    pub lead_out_length: String,
    pub vertical_radius: String,
    pub keep_tool_down: bool,
    pub lift_height: String,
    pub safe_distance: String,
    pub tolerance: String,
    /// 0 in computer, 1 off.
    pub compensation: usize,
    pub multiple_depths: bool,
    pub finishing_step_down: String,
    pub finishing_on: bool,
    pub finishing_count: String,
    pub finishing_stepover: String,
    pub finish_feed: String,
    pub repeat_finishing: bool,
    pub roughing_on: bool,
    pub roughing_count: String,
    pub roughing_stepover: String,
    pub lead_radius: String,
    pub lead_length: String,
}

/// An operation dialog's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpTab {
    Tool,
    Geometry,
    Heights,
    Passes,
    Linking,
}

impl OpTab {
    /// The tabs an operation shows: a face cuts the whole stock, so it has no Geometry tab.
    pub fn of(op: Op) -> &'static [OpTab] {
        match op {
            Op::Face => &[OpTab::Tool, OpTab::Heights, OpTab::Passes, OpTab::Linking],
            _ => &[OpTab::Tool, OpTab::Geometry, OpTab::Heights, OpTab::Passes, OpTab::Linking],
        }
    }
    fn label(self) -> &'static str {
        match self {
            OpTab::Tool => "Tool",
            OpTab::Geometry => "ui.cam.geometry",
            OpTab::Heights => "Heights",
            OpTab::Passes => "Passes",
            OpTab::Linking => "Linking",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            OpTab::Tool => "cam_tool_library",
            OpTab::Geometry => "cam_2d_contour",
            OpTab::Heights => "cam_setup",
            OpTab::Passes => "cam_2d_pocket",
            OpTab::Linking => "cam_leads_links",
        }
    }
}

impl OperationForm {
    fn shown(&self) -> OpTab {
        OpTab::of(self.op).get(self.tab).copied().unwrap_or(OpTab::Tool)
    }
}

const STOCK_MODES: &[(&str, StockMode)] = &[
    ("Relative size box", StockMode::RelativeBox),
    ("Fixed size box", StockMode::FixedBox),
    ("Fixed size cylinder", StockMode::Cylinder),
    ("Fixed size tube", StockMode::Tube),
    ("From solid", StockMode::FromSolid),
];

/// Where on a box's top or bottom, from front left to back right.
const BOX_POINTS: &[&str] = &[
    "Front left corner",
    "Front middle",
    "Front right corner",
    "Left middle",
    "Centre",
    "Right middle",
    "Back left corner",
    "Back middle",
    "Back right corner",
];

const ORIGIN_ON: &[&str] = &["Stock box point", "Model box point", "Selected point"];

/// What each height can be measured from, as Fusion's Heights tab lists them.
fn height_label(from: HeightFrom) -> &'static str {
    match from {
        HeightFrom::StockTop => "Stock top",
        HeightFrom::StockBottom => "Stock bottom",
        HeightFrom::ModelTop => "Model top",
        HeightFrom::ModelBottom => "Model bottom",
        HeightFrom::Sketch => "Selected contour(s)",
        HeightFrom::Origin => "Origin (Z0)",
        HeightFrom::Retract => "Retract height",
        HeightFrom::TopHeight => "Top height",
    }
}

/// The choices of one height: the clearance may follow the retract height, the feed height the
/// top or retract height; a face cuts no contour to measure from.
fn height_choices(which: &str, op: Op) -> Vec<HeightFrom> {
    use HeightFrom as H;
    let mut v = match which {
        "clearance" => vec![H::Retract],
        "feed" => vec![H::TopHeight, H::Retract],
        _ => Vec::new(),
    };
    v.extend([H::StockTop, H::StockBottom, H::ModelTop, H::ModelBottom, H::Sketch, H::Origin]);
    if op == Op::Face {
        v.retain(|h| *h != H::Sketch);
    }
    v
}

fn mm(app: &SolveApp, text: &str) -> Option<f64> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
}

pub fn start(app: &SolveApp, id: &str) -> Option<(Kind, Vec<SelInput>)> {
    match id {
        "cam.setup.new" => return Some((Kind::Cam(Cam::Setup(Box::new(setup_form(app, None)))), setup_inputs(app, None))),
        "cam.tools" => return Some((Kind::Cam(Cam::Library(Box::default())), Vec::new())),
        _ => {}
    }
    let op = match id {
        "cam.2d.face" => Op::Face,
        "cam.2d.contour" => Op::Contour,
        "cam.2d.pocket" => Op::Pocket,
        "cam.2d.adaptive" => Op::Adaptive,
        "cam.drill" => Op::Drill,
        _ => return None,
    };
    Some((Kind::Cam(Cam::Operation(Box::new(operation_form(app, op, None)))), inputs(op)))
}

fn inputs(op: Op) -> Vec<SelInput> {
    match op {
        Op::Face => Vec::new(),
        Op::Drill => vec![SelInput::new("ui.cam.circles", PROFILES, true)],
        _ => vec![SelInput::new("ui.cam.geometry", PROFILES, true)],
    }
}

/// A vertex pick from saved coordinates: Vec3 reads as `[x, y, z]`.
fn vertex(body: &str, p: [f64; 3]) -> Option<Sel> {
    serde_json::from_value(json!({ "type": "vertex", "body": body, "point": p })).ok()
}

fn setup_inputs(app: &SolveApp, setup: Option<&CamSetup>) -> Vec<SelInput> {
    let mut model = SelInput::new("ui.cam.model", BODIES, true);
    let mut origin = SelInput::new("ui.cam.origin_point", VERTICES | ORIGIN, false);
    let mut stock = SelInput::new("ui.cam.stock_body", BODIES, false);
    if let Some(s) = setup {
        model.items = s.bodies.iter().map(|name| Sel::Body { name: name.clone() }).collect();
        origin.items = s.origin_point.as_ref().and_then(|p| vertex(&p.body, p.point)).into_iter().collect();
        if !s.stock.body.is_empty() {
            stock.items = vec![Sel::Body { name: s.stock.body.clone() }];
        }
    }
    let _ = app;
    vec![model, origin, stock]
}

/// The pick fields shown: the setup's model always, its origin point and stock body only when
/// they are used; an operation's geometry.
pub fn shown_picks(c: &Cam, count: usize) -> Vec<std::ops::Range<usize>> {
    match c {
        Cam::Setup(f) => {
            let mut out = Vec::new();
            if f.tab == 0 {
                out.push(PICK_MODEL..PICK_MODEL + 1);
                if f.origin_on == 2 {
                    out.push(PICK_ORIGIN..PICK_ORIGIN + 1);
                }
            }
            if f.tab == 1 && STOCK_MODES.get(f.stock_mode).map(|m| m.1) == Some(StockMode::FromSolid) {
                out.push(PICK_STOCK..PICK_STOCK + 1);
            }
            out.retain(|r| r.end <= count);
            out
        }
        Cam::Operation(f) if f.shown() == OpTab::Geometry => std::iter::once(0..count).collect(),
        Cam::Operation(_) => Vec::new(),
        Cam::Library(_) => Vec::new(),
    }
}

fn optional(app: &SolveApp, v: Option<f64>) -> String {
    v.map(|v| shown(app, v)).unwrap_or_default()
}

fn setup_form(app: &SolveApp, setup: Option<&CamSetup>) -> SetupForm {
    let default = CamSetup::new(0, format!("Setup{}", app.session.doc.cam.setups.len() + 1));
    let s = setup.unwrap_or(&default);
    let dialects = solidcraft_engine::cam::dialects();
    let point = StockPoint::ALL.iter().position(|p| *p == s.origin).unwrap_or(0);
    let size = s.stock.size.unwrap_or([0.0; 3]);
    SetupForm {
        tab: 0,
        name: s.name.clone(),
        dialect: dialects.iter().position(|d| d.id() == s.dialect).unwrap_or(0),
        orient_z: AxisDir::ALL.iter().position(|a| *a == s.orientation.z).unwrap_or(4),
        orient_x: AxisDir::ALL.iter().position(|a| *a == s.orientation.x).unwrap_or(0),
        origin_on: match s.origin_on {
            OriginOn::Stock => 0,
            OriginOn::Model => 1,
            OriginOn::Point => 2,
        },
        origin_level: point / 9,
        origin_point: point % 9,
        stock_mode: STOCK_MODES.iter().position(|m| m.1 == s.stock.mode).unwrap_or(0),
        stock_side: shown(app, s.stock.side),
        stock_top: shown(app, s.stock.top),
        stock_bottom: shown(app, s.stock.bottom),
        stock_size: if s.stock.size.is_some() { size.map(|v| shown(app, v)) } else { Default::default() },
        stock_diameter: optional(app, s.stock.diameter),
        stock_inner: optional(app, s.stock.inner_diameter),
        stock_height: optional(app, s.stock.height),
        program: s.program.number.clone(),
        comment: s.program.comment.clone(),
        work_offset: s.program.work_offset.saturating_sub(1).to_string(),
        units: usize::from(s.post.units == solidcraft_engine::cam::Units::Inches || (setup.is_none() && app.session.doc.units == "in")),
        preview: None,
    }
}

fn height_field(app: &SolveApp, h: Option<Height>, default: Height) -> HeightField {
    let h = h.unwrap_or(default);
    HeightField { from: h.from, offset: shown(app, h.offset) }
}

fn operation_form(app: &SolveApp, op: Op, existing: Option<&CamOperation>) -> OperationForm {
    let default_tool = if op == Op::Drill { CamTool::drill(1, 5.0) } else { CamTool::end_mill(1, 6.0) };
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
    let heights = existing.map(|o| o.heights).unwrap_or_default();
    // What a height the operation leaves out comes to, said as Fusion says it; a new operation
    // starts with Fusion's usual heights (feed 5 mm over the top, the bottom on the contour).
    let setup = existing.and_then(|o| app.session.doc.cam.setups.iter().find(|s| s.operations.iter().any(|x| x.id == o.id))).or(app
        .session
        .doc
        .cam
        .setups
        .last());
    let (clearance_mm, retract_mm) = setup.map_or((10.0, 5.0), |s| (s.clearance, s.retract));
    let h = |from: HeightFrom, offset: f64| Height { from, offset };
    let bottom_default = match (existing, op, depth) {
        (None, Op::Contour | Op::Pocket | Op::Adaptive, _) => h(HeightFrom::Sketch, 0.0),
        (_, Op::Face, None) => h(HeightFrom::ModelTop, 0.0),
        (_, _, d) => h(HeightFrom::StockTop, -d.unwrap_or(3.0)),
    };
    let feed_default = if existing.is_some() { h(HeightFrom::Retract, 0.0) } else { h(HeightFrom::TopHeight, 5.0) };
    let library = existing.and_then(|o| app.session.doc.cam.tools.iter().position(|t| *t == o.tool)).map_or(0, |i| i + 1);
    let mut fields = tool_fields(app, tool);
    if existing.is_none() {
        // A new operation numbers its tool as the engine would.
        fields.number.clear();
    }
    let linking = existing.map(|o| o.linking).unwrap_or_default();
    let (entry, ramp_angle, helix_radius) = match linking.entry {
        CamEntry::Plunge => (0, 2.0, tool.diameter / 4.0),
        CamEntry::Ramp { angle } => (1, angle, tool.diameter / 4.0),
        CamEntry::Helix { radius, angle } => (2, angle, radius),
    };
    let lead = linking.lead.unwrap_or(CamLead { radius: tool.diameter / 2.0, length: 0.0 });
    let lead_out = match linking.lead_out {
        CamLeadOut::Own { radius, length } => (radius, length),
        _ => (lead.radius, lead.length),
    };
    let passes = existing.map(|o| o.passes).unwrap_or_default();
    OperationForm {
        op,
        tab: 0,
        direction: usize::from(linking.direction == CutDirection::Conventional),
        entry,
        ramp_angle: format!("{ramp_angle}"),
        helix_radius: shown(app, helix_radius),
        lead_in: linking.lead.is_some(),
        lead_radius: shown(app, lead.radius),
        lead_length: shown(app, lead.length),
        lead_out_on: linking.lead_out != CamLeadOut::Off,
        lead_out_same: matches!(linking.lead_out, CamLeadOut::Same),
        lead_out_radius: shown(app, lead_out.0),
        lead_out_length: shown(app, lead_out.1),
        vertical_radius: linking.vertical_radius.map(|v| shown(app, v)).unwrap_or_default(),
        keep_tool_down: linking.keep_tool_down,
        lift_height: shown(app, linking.lift_height.unwrap_or(0.0)),
        safe_distance: shown(app, linking.safe_distance.unwrap_or(1.0)),
        tolerance: shown(app, passes.tolerance.unwrap_or(0.01)),
        compensation: usize::from(passes.compensation == Compensation::Off),
        multiple_depths: existing.is_none_or(|o| o.step_down.is_some()),
        finishing_step_down: passes.finishing_step_down.map(|v| shown(app, v)).unwrap_or_default(),
        finishing_on: passes.finishing.is_some(),
        finishing_count: passes.finishing.map_or(2, |p| p.count).to_string(),
        finishing_stepover: shown(app, passes.finishing.map_or(tool.diameter / 20.0, |p| p.stepover)),
        finish_feed: passes.finish_feed.map(|v| shown_feed(app, v)).unwrap_or_default(),
        repeat_finishing: passes.repeat_finishing,
        roughing_on: passes.roughing.is_some(),
        roughing_count: passes.roughing.map_or(1, |p| p.count).to_string(),
        roughing_stepover: shown(app, passes.roughing.map_or(tool.diameter / 2.0, |p| p.stepover)),
        name: existing.map(|o| o.name.clone()).unwrap_or_default(),
        library,
        tool: fields,
        depth: depth.map(|d| shown(app, d)).unwrap_or_default(),
        // A new operation steps down half the tool's diameter at a time.
        step_down: match existing {
            Some(o) => o.step_down.map(|d| shown(app, d)).unwrap_or_default(),
            None => shown(app, tool.diameter / 2.0),
        },
        stepover: stepover.map(|d| shown(app, d)).unwrap_or_default(),
        stock_to_leave: existing.map(|o| shown(app, o.stock_to_leave)).unwrap_or_else(|| shown(app, 0.0)),
        side,
        tabs: tabs.to_string(),
        peck: usize::from(peck),
        clearance: height_field(app, heights.clearance, h(HeightFrom::Retract, clearance_mm - retract_mm)),
        retract: height_field(app, heights.retract, h(HeightFrom::StockTop, retract_mm)),
        feed: height_field(app, heights.feed, feed_default),
        top: height_field(app, heights.top, h(HeightFrom::StockTop, 0.0)),
        bottom: height_field(app, heights.bottom, bottom_default),
    }
}

/// The dialog for an existing setup (the browser's Edit).
pub fn for_setup(app: &SolveApp, id: u64) -> Option<Dialog> {
    let setup = app.session.doc.cam.setup(id)?;
    let mut d = Dialog::new(Kind::Cam(Cam::Setup(Box::new(setup_form(app, Some(setup))))), setup_inputs(app, Some(setup)));
    d.extra.insert("setup".into(), json!(id));
    Some(d)
}

/// The dialog for an existing operation (the browser's Edit).
pub fn for_operation(app: &SolveApp, id: u64) -> Option<Dialog> {
    let op = app.session.doc.cam.setups.iter().flat_map(|s| &s.operations).find(|o| o.id == id)?;
    let kind = Op::of(&op.kind);
    let mut d = Dialog::new(Kind::Cam(Cam::Operation(Box::new(operation_form(app, kind, Some(op))))), inputs(kind));
    d.extra.insert("operation".into(), json!(id));
    Some(d)
}

pub fn rows(app: &mut SolveApp, ui: &mut egui::Ui, c: &mut Cam, inputs: &[SelInput], extra: &Map<String, Value>) -> bool {
    match c {
        Cam::Setup(f) => setup_rows(app, ui, f, inputs, extra),
        Cam::Operation(f) => operation_rows(app, ui, f),
        Cam::Library(f) => crate::dialogs_tool_library::rows(app, ui, f),
    }
}

/// The setup's and the operations' tabs (Setup, Stock, Post Process; Tool, Geometry, Heights,
/// Passes, Linking), above their picks and rows: always a row of tabs, never folded into a list
/// (`compact` clips a long name rather than turning the row into a dropdown).
pub fn tab_strip(app: &SolveApp, ui: &mut egui::Ui, c: &mut Cam) {
    let tabs = |ui: &mut egui::Ui, selected: &mut usize, labels: &[&str], targets: &[&str]| {
        let config = crate::ui_kit::Segments { page_switch: true, compact: true, targets, ..Default::default() };
        crate::ui_kit::segmented(ui, selected, labels, config);
    };
    match c {
        Cam::Operation(f) => {
            let list = OpTab::of(f.op);
            let labels: Vec<&str> =
                list.iter().map(|t| if t.label().starts_with("ui.") { app.tr_by_id(t.label()) } else { app.tr_label(t.label()) }).collect();
            let targets: Vec<&str> = list.iter().map(|t| t.icon()).collect();
            tabs(ui, &mut f.tab, &labels, &targets);
        }
        Cam::Setup(f) => {
            let labels = [app.tr_label("Setup"), app.tr_label("Stock"), app.tr_label("Post Process")];
            tabs(ui, &mut f.tab, &labels, &["cam_tab_setup", "cam_tab_stock", "cam_tab_post"]);
        }
        Cam::Library(_) => {}
    }
}

fn axis_labels() -> Vec<&'static str> {
    vec!["+X", "-X", "+Y", "-Y", "+Z", "-Z"]
}

fn setup_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut SetupForm, inputs: &[SelInput], extra: &Map<String, Value>) -> bool {
    let mut enter = false;
    let dialects = solidcraft_engine::cam::dialects();
    let names: Vec<String> = dialects.iter().map(|d| d.label().to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let tr = |app: &SolveApp, list: &[&str]| -> Vec<String> { list.iter().map(|l| app.tr_label(l).to_string()).collect() };
    match f.tab {
        0 => {
            crate::ui_kit::section(ui, "cam_setup_machine", "Machine", true, |ui| {
                choice_row(ui, "Machine", "cam_dialect", &mut f.dialect, &names);
            });
            crate::ui_kit::section(ui, "cam_setup_setup", "Setup", true, |ui| {
                enter |= text_row(ui, "Name", &mut f.name, "").1;
                let mut milling = 0;
                choice_row(ui, "Operation Type", "cam_operation_type", &mut milling, &[app.tr_label("Milling")]);
            });
            crate::ui_kit::section(ui, "cam_setup_wcs", "Work Coordinate System (WCS)", true, |ui| {
                let axes = axis_labels();
                choice_row(ui, "Z Axis (tool side)", "cam_orient_z", &mut f.orient_z, &axes);
                choice_row(ui, "X Axis", "cam_orient_x", &mut f.orient_x, &axes);
                // X can't run along Z: take the first axis square to it.
                if let (Some(z), Some(x)) = (AxisDir::ALL.get(f.orient_z), AxisDir::ALL.get(f.orient_x))
                    && z.parallel(*x)
                {
                    f.orient_x = AxisDir::ALL.iter().position(|a| !a.parallel(*z)).unwrap_or(0);
                }
                let on = tr(app, ORIGIN_ON);
                let on: Vec<&str> = on.iter().map(String::as_str).collect();
                choice_row(ui, "Origin", "cam_origin_on", &mut f.origin_on, &on);
                if f.origin_on < 2 {
                    let levels = [app.tr_label("Top"), app.tr_label("Bottom")];
                    choice_row(ui, "Box Face", "cam_origin_level", &mut f.origin_level, &levels);
                    let points = tr(app, BOX_POINTS);
                    let points: Vec<&str> = points.iter().map(String::as_str).collect();
                    choice_row(ui, "Box Point", "cam_origin_point", &mut f.origin_point, &points);
                }
            });
        }
        1 => {
            crate::ui_kit::section(ui, "cam_setup_stock", "Stock", true, |ui| {
                let modes: Vec<String> = STOCK_MODES.iter().map(|m| app.tr_label(m.0).to_string()).collect();
                let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
                choice_row(ui, "Mode", "cam_stock_mode", &mut f.stock_mode, &modes);
                match STOCK_MODES.get(f.stock_mode).map_or(StockMode::RelativeBox, |m| m.1) {
                    StockMode::RelativeBox => {
                        enter |= expr_row(ui, "Stock Side Offset", &mut f.stock_side);
                        enter |= expr_row(ui, "Stock Top Offset", &mut f.stock_top);
                        enter |= expr_row(ui, "Stock Bottom Offset", &mut f.stock_bottom);
                    }
                    StockMode::FixedBox => {
                        enter |= expr_row(ui, "Width (X)", &mut f.stock_size[0]);
                        enter |= expr_row(ui, "Depth (Y)", &mut f.stock_size[1]);
                        enter |= expr_row(ui, "Height (Z)", &mut f.stock_size[2]);
                        enter |= expr_row(ui, "Stock Top Offset", &mut f.stock_top);
                    }
                    mode @ (StockMode::Cylinder | StockMode::Tube) => {
                        enter |= expr_row(ui, "Diameter (empty: fit the model)", &mut f.stock_diameter);
                        if mode == StockMode::Tube {
                            enter |= expr_row(ui, "Inner Diameter", &mut f.stock_inner);
                        }
                        enter |= expr_row(ui, "Length (empty: fit the model)", &mut f.stock_height);
                        enter |= expr_row(ui, "Stock Side Offset", &mut f.stock_side);
                        enter |= expr_row(ui, "Stock Top Offset", &mut f.stock_top);
                        enter |= expr_row(ui, "Stock Bottom Offset", &mut f.stock_bottom);
                    }
                    StockMode::FromSolid => {}
                }
            });
        }
        _ => {
            crate::ui_kit::section(ui, "cam_setup_program", "Program", true, |ui| {
                enter |= text_row(ui, "Program Name/Number", &mut f.program, "").1;
                enter |= text_row(ui, "Program Comment", &mut f.comment, "").1;
                choice_row(ui, "Program Units", "cam_units", &mut f.units, &[app.tr_label("Millimetres"), app.tr_label("Inches")]);
            });
            crate::ui_kit::section(ui, "cam_setup_machine_wcs", "Machine WCS", true, |ui| {
                enter |= text_row(ui, "WCS Offset", &mut f.work_offset, "0").1;
            });
        }
    }
    // Worked out on every tab, so the view shows the stock whichever tab is open; its sizes are
    // listed on the Stock tab.
    stock_preview(app, ui, f, inputs, extra);
    enter
}

/// The stock's size under the Stock section, worked out again when a field or a pick changes,
/// and the stock drawn in the view (see [`crate::manufacture_workspace::paint_toolpaths`]).
fn stock_preview(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut SetupForm, inputs: &[SelInput], extra: &Map<String, Value>) {
    let args = setup_args(app, f, inputs, extra, false);
    let key = match &args {
        Ok(a) => Value::Object(a.clone()).to_string(),
        Err(e) => format!("error: {e}"),
    };
    if f.preview.as_ref().is_none_or(|(k, _)| *k != key) {
        let result = match args {
            Ok(mut a) => {
                a.remove("name");
                app.session.execute("cam.setup.preview", &Value::Object(a)).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        };
        app.manufacture.preview = result.as_ref().ok().cloned();
        f.preview = Some((key, result));
    }
    let Some((_, result)) = &f.preview else { return };
    match result {
        Ok(v) if f.tab == 1 => {
            let size: [f64; 3] = serde_json::from_value(v["stock"]["size"].clone()).unwrap_or_default();
            crate::ui_kit::section(ui, "cam_stock_dimensions", "Stock Dimensions", true, |ui| {
                for (label, value) in ["Stock Width (X)", "Stock Depth (Y)", "Stock Height (Z)"].into_iter().zip(size) {
                    let text = crate::prefs::show_mm(app, value, 1);
                    crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.label(text));
                }
            });
        }
        Ok(_) => {}
        Err(e) => {
            crate::ui_kit::text(ui, e, crate::ui_kit::Text::Error("cam_stock_size"));
        }
    }
}

fn tool_rows(app: &SolveApp, ui: &mut egui::Ui, t: &mut ToolFields, enter: &mut bool, with_number: bool) {
    if with_number {
        *enter |= text_row(ui, "Tool Number", &mut t.number, "").1;
    }
    *enter |= text_row(ui, "Tool Name", &mut t.name, "").1;
    let shapes: Vec<&str> = CamToolShape::ALL.iter().map(|s| app.tr_label(s.label())).collect();
    choice_row(ui, "Type", "cam_tool_shape", &mut t.shape, &shapes);
    *enter |= expr_row(ui, "Tool Diameter", &mut t.diameter);
    *enter |= expr_row(ui, "Flute Length", &mut t.flute_length);
    *enter |= text_row(ui, "Flutes", &mut t.flutes, "2").1;
    *enter |= text_row(ui, "Spindle Speed (rpm)", &mut t.rpm, "").1;
    *enter |= expr_row(ui, "Cutting Feed (per minute)", &mut t.feed);
    *enter |= expr_row(ui, "Plunge Feed (per minute)", &mut t.plunge_feed);
    *enter |= expr_row(ui, "Ramp Feed (per minute)", &mut t.ramp_feed);
    *enter |= expr_row(ui, "Lead-In Feed (per minute)", &mut t.lead_in_feed);
    *enter |= expr_row(ui, "Lead-Out Feed (per minute)", &mut t.lead_out_feed);
}

fn library_choices(app: &SolveApp, first: &str) -> Vec<String> {
    std::iter::once(app.tr_label(first).to_string()).chain(app.session.doc.cam.tools.iter().map(|t| format!("T{} {}", t.number, t.label()))).collect()
}

/// One height as Fusion lays it out: its own section with From and Offset.
fn height_row(app: &SolveApp, ui: &mut egui::Ui, label: &str, which: &str, op: Op, h: &mut HeightField, enter: &mut bool) {
    let choices = height_choices(which, op);
    let labels: Vec<&str> = choices.iter().map(|c| app.tr_label(height_label(*c))).collect();
    let mut index = choices.iter().position(|c| *c == h.from).unwrap_or(0);
    let id = format!("cam_h_{which}");
    // Each height has From and Offset rows: its own id scope keeps the five apart.
    ui.push_id(&id, |ui| {
        crate::ui_kit::section(ui, &id, label, true, |ui| {
            choice_row(ui, "From", &format!("{id}_from"), &mut index, &labels);
            *enter |= expr_row(ui, "Offset", &mut h.offset);
        });
    });
    h.from = choices.get(index).copied().unwrap_or(h.from);
}

fn operation_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut OperationForm) -> bool {
    let mut enter = false;
    match f.shown() {
        OpTab::Tool => {
            crate::ui_kit::section(ui, "cam_op_tool", "Tool", true, |ui| {
                let choices = library_choices(app, "Custom tool");
                let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
                let was = f.library;
                choice_row(ui, "From Library", "cam_op_library", &mut f.library, &choices);
                if f.library != was
                    && let Some(t) = f.library.checked_sub(1).and_then(|i| app.session.doc.cam.tools.get(i))
                {
                    f.tool = tool_fields(app, t);
                }
                tool_rows(app, ui, &mut f.tool, &mut enter, true);
            });
            enter |= text_row(ui, "Name", &mut f.name, "").1;
        }
        OpTab::Geometry => {
            // The picks are drawn above (see `shown_picks`).
            if f.op == Op::Contour {
                crate::ui_kit::section(ui, "cam_op_tabs", "Tabs", true, |ui| {
                    enter |= text_row(ui, "Tabs", &mut f.tabs, "0").1;
                });
            }
        }
        OpTab::Heights => {
            let op = f.op;
            height_row(app, ui, "Clearance Height", "clearance", op, &mut f.clearance, &mut enter);
            height_row(app, ui, "Retract Height", "retract", op, &mut f.retract, &mut enter);
            height_row(app, ui, "Feed Height", "feed", op, &mut f.feed, &mut enter);
            height_row(app, ui, "Top Height", "top", op, &mut f.top, &mut enter);
            height_row(app, ui, "Bottom Height", "bottom", op, &mut f.bottom, &mut enter);
        }
        OpTab::Passes => {
            crate::ui_kit::section(ui, "cam_op_passes", "Passes", true, |ui| {
                if f.op == Op::Contour {
                    choice_row(ui, "Side", "cam_side", &mut f.side, &[app.tr_label("Outside"), app.tr_label("Inside"), app.tr_label("On")]);
                }
                if f.op != Op::Drill {
                    choice_row(ui, "Direction", "cam_direction", &mut f.direction, &[app.tr_label("Climb"), app.tr_label("Conventional")]);
                }
                if f.op == Op::Contour {
                    enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                    choice_row(ui, "Compensation Type", "cam_compensation", &mut f.compensation, &[app.tr_label("In computer"), app.tr_label("Off")]);
                }
                if matches!(f.op, Op::Face | Op::Pocket | Op::Adaptive) {
                    enter |= expr_row(ui, "Stepover", &mut f.stepover);
                }
                if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
                    enter |= expr_row(ui, "Stock to Leave", &mut f.stock_to_leave);
                }
                if f.op == Op::Drill {
                    choice_row(ui, "Cycle", "cam_cycle", &mut f.peck, &[app.tr_label("Drilling"), app.tr_label("Peck drilling")]);
                }
            });
            let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| {
                crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.checkbox(on, ""));
            };
            if f.op == Op::Contour {
                crate::ui_kit::section(ui, "cam_op_finishing", "Finishing Passes", true, |ui| {
                    check(ui, "Multiple Finishing Passes", &mut f.finishing_on);
                    if f.finishing_on {
                        enter |= text_row(ui, "Number of Finishing Passes", &mut f.finishing_count, "2").1;
                        enter |= expr_row(ui, "Finishing Stepover", &mut f.finishing_stepover);
                    }
                    enter |= expr_row(ui, "Finish Feedrate (empty: cutting feed)", &mut f.finish_feed);
                    check(ui, "Repeat Finishing Pass", &mut f.repeat_finishing);
                });
                crate::ui_kit::section(ui, "cam_op_roughing", "Roughing Passes", true, |ui| {
                    check(ui, "Roughing Passes", &mut f.roughing_on);
                    if f.roughing_on {
                        enter |= text_row(ui, "Number of Stepovers", &mut f.roughing_count, "1").1;
                        enter |= expr_row(ui, "Maximum Roughing Stepover", &mut f.roughing_stepover);
                    }
                });
            }
            if f.op != Op::Drill {
                crate::ui_kit::section(ui, "cam_op_depths", "Multiple Depths", true, |ui| {
                    check(ui, "Multiple Depths", &mut f.multiple_depths);
                    if f.multiple_depths {
                        enter |= expr_row(ui, "Maximum Step Down", &mut f.step_down);
                        if f.op == Op::Contour {
                            enter |= expr_row(ui, "Finishing Step Down (empty: none)", &mut f.finishing_step_down);
                        }
                    }
                });
            }
        }
        OpTab::Linking => {
            if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
                crate::ui_kit::section(ui, "cam_op_entry", "Entry", true, |ui| {
                    choice_row(ui, "Entry", "cam_entry", &mut f.entry, &[app.tr_label("Plunge"), app.tr_label("Ramp"), app.tr_label("Helix")]);
                    if f.entry > 0 {
                        enter |= text_row(ui, "Ramp Angle (degrees)", &mut f.ramp_angle, "2").1;
                    }
                    if f.entry == 2 {
                        enter |= expr_row(ui, "Helix Radius", &mut f.helix_radius);
                    }
                });
            }
            if f.op == Op::Contour {
                crate::ui_kit::section(ui, "cam_op_leads", "Leads & Transitions", true, |ui| {
                    crate::ui_kit::row(ui, app.tr_label("Lead-In (Entry)"), |ui| ui.checkbox(&mut f.lead_in, ""));
                    if f.lead_in {
                        enter |= expr_row(ui, "Lead-In Radius", &mut f.lead_radius);
                        enter |= expr_row(ui, "Linear Lead-In Distance", &mut f.lead_length);
                        enter |= expr_row(ui, "Vertical Lead-In Radius (empty: none)", &mut f.vertical_radius);
                    }
                    crate::ui_kit::row(ui, app.tr_label("Lead-Out (Exit)"), |ui| ui.checkbox(&mut f.lead_out_on, ""));
                    if f.lead_out_on {
                        crate::ui_kit::row(ui, app.tr_label("Same as Lead-In"), |ui| ui.checkbox(&mut f.lead_out_same, ""));
                        if !f.lead_out_same {
                            enter |= expr_row(ui, "Lead-Out Radius", &mut f.lead_out_radius);
                            enter |= expr_row(ui, "Linear Lead-Out Distance", &mut f.lead_out_length);
                        }
                    }
                });
                crate::ui_kit::section(ui, "cam_op_linking", "Linking", true, |ui| {
                    crate::ui_kit::row(ui, app.tr_label("Keep Tool Down"), |ui| ui.checkbox(&mut f.keep_tool_down, ""));
                    if f.keep_tool_down {
                        enter |= expr_row(ui, "Lift Height", &mut f.lift_height);
                        enter |= expr_row(ui, "Safe Distance", &mut f.safe_distance);
                    }
                });
            }
            if matches!(f.op, Op::Face | Op::Drill) {
                crate::ui_kit::text(ui, app.tr_label("This operation plunges straight in."), crate::ui_kit::Text::Hint("cam_op_linking_note"));
            }
        }
    }
    enter
}

pub fn commands(app: &SolveApp, c: &Cam, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    match c {
        Cam::Setup(f) => {
            let mut args = setup_args(app, f, inputs, extra, true)?;
            let cmd = match extra.get("setup") {
                Some(id) => {
                    args.insert("setup".into(), id.clone());
                    "cam.setup.edit"
                }
                None => "cam.setup.new",
            };
            Ok(vec![(cmd.into(), Value::Object(args))])
        }
        Cam::Operation(f) => operation_command(app, f, inputs, extra),
        // The library saves as it goes: its card only closes.
        Cam::Library(_) => Ok(Vec::new()),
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

fn number_arg<T: std::str::FromStr + serde::Serialize>(
    app: &SolveApp,
    args: &mut Map<String, Value>,
    key: &str,
    label: &str,
    text: &str,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let v: T = text.trim().parse().map_err(|_| format!("{}: {text}", app.tr_label(label)))?;
    args.insert(key.into(), json!(v));
    Ok(())
}

/// The setup's parameters. `strict`: for OK, where a missing pick is an error; the preview leaves
/// what's missing to the engine's defaults.
fn setup_args(app: &SolveApp, f: &SetupForm, inputs: &[SelInput], extra: &Map<String, Value>, strict: bool) -> Result<Map<String, Value>, String> {
    let mut args = Map::new();
    args.insert("name".into(), json!(f.name.trim()));
    if !strict && let Some(id) = extra.get("setup") {
        args.insert("setup".into(), id.clone());
    }
    if let Some(d) = solidcraft_engine::cam::dialects().get(f.dialect) {
        args.insert("dialect".into(), json!(d.id()));
    }
    if let (Some(z), Some(x)) = (AxisDir::ALL.get(f.orient_z), AxisDir::ALL.get(f.orient_x)) {
        args.insert("orientation_z".into(), json!(z.id()));
        args.insert("orientation_x".into(), json!(x.id()));
    }
    let bodies: Vec<String> = crate::selection::items(inputs, PICK_MODEL)
        .iter()
        .filter_map(|s| match s {
            Sel::Body { name } => Some(name.clone()),
            _ => None,
        })
        .collect();
    args.insert("bodies".into(), json!(bodies));
    args.insert("origin_on".into(), json!(["stock", "model", "point"].get(f.origin_on).copied().unwrap_or("stock")));
    if let Some(p) = StockPoint::ALL.get(f.origin_level.min(1) * 9 + f.origin_point.min(8)) {
        args.insert("origin".into(), json!(p.id()));
    }
    if f.origin_on == 2 {
        match crate::selection::items(inputs, PICK_ORIGIN).first() {
            Some(Sel::Vertex { body, point }) => {
                args.insert("origin_point".into(), json!([point.x, point.y, point.z]));
                args.insert("origin_body".into(), json!(body));
            }
            _ => return Err(app.tr_by_id("ui.cam.pick_origin").to_string()),
        }
    }
    let mode = STOCK_MODES.get(f.stock_mode).map_or(StockMode::RelativeBox, |m| m.1);
    let mode_id = match mode {
        StockMode::RelativeBox => "relative_box",
        StockMode::FixedBox => "fixed_box",
        StockMode::Cylinder => "cylinder",
        StockMode::Tube => "tube",
        StockMode::FromSolid => "from_solid",
    };
    args.insert("stock_mode".into(), json!(mode_id));
    // Only the fields the mode shows: a hidden field never stops OK.
    if mode != StockMode::FromSolid {
        length_arg(app, &mut args, "stock_top", "Stock Top Offset", &f.stock_top)?;
    }
    if matches!(mode, StockMode::RelativeBox | StockMode::Cylinder | StockMode::Tube) {
        length_arg(app, &mut args, "stock_side", "Stock Side Offset", &f.stock_side)?;
        length_arg(app, &mut args, "stock_bottom", "Stock Bottom Offset", &f.stock_bottom)?;
    }
    match mode {
        StockMode::FixedBox => {
            let labels = ["Width (X)", "Depth (Y)", "Height (Z)"];
            let mut size = [0.0; 3];
            for k in 0..3 {
                size[k] = mm(app, &f.stock_size[k]).ok_or_else(|| format!("{}: {}", app.tr_label(labels[k]), f.stock_size[k]))?;
            }
            args.insert("stock_size".into(), json!(size));
        }
        StockMode::Cylinder | StockMode::Tube => {
            // Empty: fitted round the model (0 to the engine).
            let fitted = |text: &str, label: &str| -> Result<f64, String> {
                if text.trim().is_empty() { Ok(0.0) } else { mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label))) }
            };
            args.insert("stock_diameter".into(), json!(fitted(&f.stock_diameter, "Diameter (empty: fit the model)")?));
            args.insert("stock_height".into(), json!(fitted(&f.stock_height, "Length (empty: fit the model)")?));
            if mode == StockMode::Tube {
                length_arg(app, &mut args, "stock_inner_diameter", "Inner Diameter", &f.stock_inner)?;
                if !args.contains_key("stock_inner_diameter") {
                    return Err(format!("{}: {}", app.tr_label("Inner Diameter"), f.stock_inner));
                }
            }
        }
        StockMode::FromSolid => match crate::selection::items(inputs, PICK_STOCK).first() {
            Some(Sel::Body { name }) => {
                args.insert("stock_body".into(), json!(name));
            }
            _ => return Err(app.tr_by_id("ui.cam.pick_stock").to_string()),
        },
        StockMode::RelativeBox => {}
    }
    args.insert("program".into(), json!(f.program.trim()));
    args.insert("comment".into(), json!(f.comment));
    let offset: u8 = f.work_offset.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("WCS Offset"), f.work_offset))?;
    args.insert("work_offset".into(), json!(offset));
    args.insert("inches".into(), json!(f.units == 1));
    Ok(args)
}

fn tool_args(app: &SolveApp, t: &ToolFields, args: &mut Map<String, Value>, prefix: &str) -> Result<(), String> {
    let key = |k: &str| if prefix.is_empty() { k.to_string() } else { format!("{prefix}{k}") };
    args.insert(key("name"), json!(t.name.trim()));
    args.insert(key("shape"), json!(CamToolShape::ALL.get(t.shape).copied().unwrap_or_default().id()));
    length_arg(app, args, &key("diameter"), "Tool Diameter", &t.diameter)?;
    Ok(())
}

fn operation_command(app: &SolveApp, f: &OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut args = Map::new();
    if !f.name.trim().is_empty() {
        args.insert("name".into(), json!(f.name.trim()));
    }
    // A library tool comes whole (its holder lengths, angles and offsets too); the fields then
    // change the operation's copy.
    if let Some(t) = f.library.checked_sub(1).and_then(|i| app.session.doc.cam.tools.get(i)) {
        args.insert("library_tool".into(), json!(t.number));
    }
    tool_args(app, &f.tool, &mut args, "tool_")?;
    number_arg::<u32>(app, &mut args, "tool_number", "Tool Number", &f.tool.number)?;
    number_arg::<u32>(app, &mut args, "flutes", "Flutes", &f.tool.flutes)?;
    length_arg(app, &mut args, "flute_length", "Flute Length", &f.tool.flute_length)?;
    number_arg::<f64>(app, &mut args, "rpm", "Spindle Speed (rpm)", &f.tool.rpm)?;
    length_arg(app, &mut args, "feed", "Cutting Feed (per minute)", &f.tool.feed)?;
    length_arg(app, &mut args, "plunge_feed", "Plunge Feed (per minute)", &f.tool.plunge_feed)?;
    length_arg(app, &mut args, "depth", "Depth", &f.depth)?;
    // Every height is sent as shown, so what the dialog says is what is cut.
    for (key, label, h) in [
        ("clearance_height", "Clearance Height", &f.clearance),
        ("retract_height", "Retract Height", &f.retract),
        ("feed_height", "Feed Height", &f.feed),
        ("top_height", "Top Height", &f.top),
        ("bottom_height", "Bottom Height", &f.bottom),
    ] {
        let offset =
            if h.offset.trim().is_empty() { 0.0 } else { mm(app, &h.offset).ok_or_else(|| format!("{}: {}", app.tr_label(label), h.offset))? };
        args.insert(key.into(), json!({ "from": h.from.id(), "offset": offset }));
    }
    if f.op != Op::Drill && f.multiple_depths {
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
    } else {
        args.insert("direction".into(), json!(if f.direction == 1 { "conventional" } else { "climb" }));
    }
    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
        args.insert("entry".into(), json!(["plunge", "ramp", "helix"].get(f.entry).copied().unwrap_or("plunge")));
        if f.entry > 0 {
            number_arg::<f64>(app, &mut args, "ramp_angle", "Ramp Angle (degrees)", &f.ramp_angle)?;
        }
        if f.entry == 2 {
            length_arg(app, &mut args, "helix_radius", "Helix Radius", &f.helix_radius)?;
        }
    }
    if f.op == Op::Contour {
        args.insert("lead_in".into(), json!(f.lead_in));
        if f.lead_in {
            length_arg(app, &mut args, "lead_radius", "Lead-In Radius", &f.lead_radius)?;
            length_arg(app, &mut args, "lead_length", "Linear Lead-In Distance", &f.lead_length)?;
        }
        // Empty or 0: none.
        let or_zero = |args: &mut Map<String, Value>, key: &str, label: &str, text: &str| -> Result<(), String> {
            if text.trim().is_empty() {
                args.insert(key.into(), json!(0.0));
                Ok(())
            } else {
                length_arg(app, args, key, label, text)
            }
        };
        or_zero(&mut args, "vertical_lead_radius", "Vertical Lead-In Radius (empty: none)", if f.lead_in { &f.vertical_radius } else { "" })?;
        let lead_out = match (f.lead_out_on, f.lead_out_same) {
            (false, _) => "off",
            (true, true) => "same",
            (true, false) => "own",
        };
        args.insert("lead_out".into(), json!(lead_out));
        if lead_out == "own" {
            length_arg(app, &mut args, "lead_out_radius", "Lead-Out Radius", &f.lead_out_radius)?;
            length_arg(app, &mut args, "lead_out_length", "Linear Lead-Out Distance", &f.lead_out_length)?;
        }
        args.insert("keep_tool_down".into(), json!(f.keep_tool_down));
        if f.keep_tool_down {
            length_arg(app, &mut args, "lift_height", "Lift Height", &f.lift_height)?;
            length_arg(app, &mut args, "safe_distance", "Safe Distance", &f.safe_distance)?;
        }
        length_arg(app, &mut args, "tolerance", "Tolerance", &f.tolerance)?;
        args.insert("compensation".into(), json!(if f.compensation == 1 { "off" } else { "in_computer" }));
        let count = |text: &str, label: &str| -> Result<u32, String> { text.trim().parse().map_err(|_| format!("{}: {text}", app.tr_label(label))) };
        if f.finishing_on {
            args.insert("finishing_passes".into(), json!(count(&f.finishing_count, "Number of Finishing Passes")?));
            length_arg(app, &mut args, "finishing_stepover", "Finishing Stepover", &f.finishing_stepover)?;
        } else {
            args.insert("finishing_passes".into(), json!(1));
        }
        or_zero(&mut args, "finish_feed", "Finish Feedrate (empty: cutting feed)", &f.finish_feed)?;
        args.insert("repeat_finishing".into(), json!(f.repeat_finishing));
        if f.roughing_on {
            args.insert("roughing_passes".into(), json!(count(&f.roughing_count, "Number of Stepovers")?));
            length_arg(app, &mut args, "roughing_stepover", "Maximum Roughing Stepover", &f.roughing_stepover)?;
        } else {
            args.insert("roughing_passes".into(), json!(0));
        }
        or_zero(&mut args, "finishing_step_down", "Finishing Step Down (empty: none)", if f.multiple_depths { &f.finishing_step_down } else { "" })?;
    }
    if f.op != Op::Drill {
        args.insert("multiple_depths".into(), json!(f.multiple_depths));
    }
    // The tool's extra feeds (empty: none).
    for (key, label, text) in [
        ("ramp_feed", "Ramp Feed (per minute)", &f.tool.ramp_feed),
        ("lead_in_feed", "Lead-In Feed (per minute)", &f.tool.lead_in_feed),
        ("lead_out_feed", "Lead-Out Feed (per minute)", &f.tool.lead_out_feed),
    ] {
        if text.trim().is_empty() {
            args.insert(key.into(), json!(0.0));
        } else {
            length_arg(app, &mut args, key, label, text)?;
        }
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
