//! PureCAD's turning forms (CAM phase 3), as Fusion lays out its turning dialogs: the turning
//! Setup (Setup, Stock and Post Process tabs, Operation Type Turning), each turning operation
//! (Tool, Geometry, Radii, Passes and Linking tabs) and the lathe tools. Thin: the engine's
//! `cam.turning.*` commands check everything and say what is wrong (`cmd/cam_turning.rs`).
use serde_json::{Map, Value, json};
use solidcraft_engine::doc::cam::{AxisDir, CamSetup};
use solidcraft_engine::doc::cam_turning::{
    InsertShape, LatheToolKind, ToolHand, TurningOpKind, TurningOperation, TurningOrigin, TurningSide, TurningSpeed, TurningStockMode,
};

use crate::SolveApp;
use crate::dialogs::{Dialog, Kind};
use crate::dialogs_manufacture::Cam;
use crate::dialogs_tool_library::shown_len;

/// A turning operation's kind, as its ribbon button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TOp {
    Face,
    Roughing,
    Finishing,
    Groove,
    PartOff,
    Thread,
    Bore,
    Chamfer,
}

impl TOp {
    pub const ALL: &[TOp] = &[TOp::Face, TOp::Roughing, TOp::Finishing, TOp::Groove, TOp::PartOff, TOp::Thread, TOp::Bore, TOp::Chamfer];

    pub fn command(self) -> &'static str {
        match self {
            TOp::Face => "cam.turning.face",
            TOp::Roughing => "cam.turning.profile_roughing",
            TOp::Finishing => "cam.turning.profile_finishing",
            TOp::Groove => "cam.turning.groove",
            TOp::PartOff => "cam.turning.part_off",
            TOp::Thread => "cam.turning.thread",
            TOp::Bore => "cam.turning.bore",
            TOp::Chamfer => "cam.turning.chamfer",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TOp::Face => "Turning Face",
            TOp::Roughing => "Turning Profile Roughing",
            TOp::Finishing => "Turning Profile Finishing",
            TOp::Groove => "Turning Groove",
            TOp::PartOff => "Turning Part-off",
            TOp::Thread => "Turning Thread",
            TOp::Bore => "Turning Bore",
            TOp::Chamfer => "Turning Chamfer",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            TOp::Face => "cam_turning_face",
            TOp::Roughing => "cam_turning_roughing",
            TOp::Finishing => "cam_turning_finishing",
            TOp::Groove => "cam_turning_groove",
            TOp::PartOff => "cam_turning_part_off",
            TOp::Thread => "cam_turning_thread",
            TOp::Bore => "cam_turning_bore",
            TOp::Chamfer => "cam_turning_chamfer",
        }
    }

    fn of(kind: &TurningOpKind) -> TOp {
        match kind {
            TurningOpKind::Face { .. } => TOp::Face,
            TurningOpKind::ProfileRoughing { side: TurningSide::Inside, .. } | TurningOpKind::ProfileFinishing { side: TurningSide::Inside } => {
                TOp::Bore
            }
            TurningOpKind::ProfileRoughing { .. } => TOp::Roughing,
            TurningOpKind::ProfileFinishing { .. } => TOp::Finishing,
            TurningOpKind::Groove { .. } => TOp::Groove,
            TurningOpKind::PartOff { .. } => TOp::PartOff,
            TurningOpKind::Thread { .. } => TOp::Thread,
            TurningOpKind::Chamfer { .. } => TOp::Chamfer,
        }
    }

    /// Whether it cuts either side (a side choice on its Geometry tab).
    fn sided(self) -> bool {
        matches!(self, TOp::Roughing | TOp::Finishing | TOp::Groove | TOp::Thread | TOp::Chamfer)
    }
}

/// Which turning form is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TKind {
    Setup,
    Tools,
    Op(TOp),
}

/// A turning form's fields, as typed (lengths in the design's units).
#[derive(Clone, Debug)]
pub struct TurningForm {
    pub kind: TKind,
    pub tab: usize,
    // The setup.
    pub name: String,
    /// 0: found from the model; then +X, -X, +Y, -Y, +Z, -Z.
    pub axis: usize,
    pub flip: bool,
    pub origin: usize,
    pub stock_mode: usize,
    pub radial: String,
    pub front: String,
    pub back: String,
    pub diameter: String,
    pub inner: String,
    pub chuck: String,
    pub dialect: usize,
    pub max_rpm: String,
    pub home_d: String,
    pub home_z: String,
    pub program: String,
    pub work_offset: usize,
    // An operation.
    pub setup: Option<u64>,
    /// 0: the first library tool that fits (or a new one); k: the k-th library tool.
    pub tool: usize,
    pub css: usize,
    pub surface_speed: String,
    pub rpm: String,
    pub feed: String,
    pub coolant: bool,
    pub clearance: String,
    pub retract: String,
    pub side: usize,
    pub step: String,
    pub depth: String,
    pub allowance_x: String,
    pub allowance_z: String,
    pub finishing: bool,
    pub z_from: String,
    pub z_to: String,
    pub peck: String,
    pub z: String,
    pub to_diameter: String,
    pub z_start: String,
    pub z_end: String,
    pub pitch: String,
    pub thread_diameter: String,
    pub thread_depth: String,
    pub first_depth: String,
    pub min_depth: String,
    pub finish_allowance: String,
    pub spring_passes: String,
    pub run_in: String,
    pub corner_z: String,
    pub width: String,
    pub angle: String,
    // A lathe tool.
    pub number: String,
    pub tool_kind: usize,
    pub internal: bool,
    pub insert: usize,
    pub inscribed: String,
    pub nose: String,
    pub hand: usize,
    pub blade: String,
    pub max_depth: String,
    pub min_bore: String,
    pub thread_angle: String,
    pub pitch_lo: String,
    pub pitch_hi: String,
    pub tool_speed: String,
    pub tool_feed: String,
    pub starter: bool,
}

impl TurningForm {
    fn new(kind: TKind) -> Self {
        TurningForm {
            kind,
            tab: 0,
            name: String::new(),
            axis: 0,
            flip: false,
            origin: 0,
            stock_mode: 0,
            radial: String::new(),
            front: String::new(),
            back: String::new(),
            diameter: String::new(),
            inner: String::new(),
            chuck: String::new(),
            dialect: 0,
            max_rpm: String::new(),
            home_d: String::new(),
            home_z: String::new(),
            program: String::new(),
            work_offset: 0,
            setup: None,
            tool: 0,
            css: 0,
            surface_speed: String::new(),
            rpm: String::new(),
            feed: String::new(),
            coolant: true,
            clearance: String::new(),
            retract: String::new(),
            side: 0,
            step: String::new(),
            depth: String::new(),
            allowance_x: String::new(),
            allowance_z: String::new(),
            finishing: false,
            z_from: String::new(),
            z_to: String::new(),
            peck: String::new(),
            z: String::new(),
            to_diameter: String::new(),
            z_start: String::new(),
            z_end: String::new(),
            pitch: String::new(),
            thread_diameter: String::new(),
            thread_depth: String::new(),
            first_depth: String::new(),
            min_depth: String::new(),
            finish_allowance: String::new(),
            spring_passes: String::new(),
            run_in: String::new(),
            corner_z: String::new(),
            width: String::new(),
            angle: String::new(),
            number: String::new(),
            tool_kind: 0,
            internal: false,
            insert: 0,
            inscribed: String::new(),
            nose: String::new(),
            hand: 0,
            blade: String::new(),
            max_depth: String::new(),
            min_bore: String::new(),
            thread_angle: String::new(),
            pitch_lo: String::new(),
            pitch_hi: String::new(),
            tool_speed: String::new(),
            tool_feed: String::new(),
            starter: false,
        }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            TKind::Setup => "Setup",
            TKind::Tools => "Lathe Tools",
            TKind::Op(op) => op.label(),
        }
    }

    /// The command its form makes, for the Untested notice.
    fn command(&self) -> &'static str {
        match self.kind {
            TKind::Setup => "cam.turning.setup.new",
            TKind::Tools => "cam.turning.tools",
            TKind::Op(op) => op.command(),
        }
    }
}

const ORIGINS: [&str; 3] = ["Model front", "Stock front", "Model back"];
const STOCK_MODES: [&str; 3] = ["Relative size cylinder", "Fixed size cylinder", "Fixed size tube"];
const SIDES: [&str; 2] = ["Outside", "Inside"];
const KINDS: [&str; 5] = ["General turning", "Boring", "Grooving", "Parting", "Threading"];
const INSERTS: [(InsertShape, &str); 9] = [
    (InsertShape::C80, "C 80°"),
    (InsertShape::D55, "D 55°"),
    (InsertShape::V35, "V 35°"),
    (InsertShape::T60, "T 60°"),
    (InsertShape::W80, "W 80°"),
    (InsertShape::S90, "S 90°"),
    (InsertShape::Round, "Round"),
    (InsertShape::Groove, "Square end"),
    (InsertShape::Thread, "Thread point"),
];
const HANDS: [(ToolHand, &str); 3] = [(ToolHand::Right, "Right hand"), (ToolHand::Left, "Left hand"), (ToolHand::Neutral, "Neutral")];
const TOOL_KINDS: [LatheToolKind; 5] =
    [LatheToolKind::General, LatheToolKind::Boring, LatheToolKind::Grooving, LatheToolKind::Parting, LatheToolKind::Threading];

fn len_text(app: &SolveApp, v: f64) -> String {
    shown_len(app, v)
}

fn plain(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
}

/// The turning setup picked in the browser, else the design's last.
fn turning_setup(app: &SolveApp) -> Option<u64> {
    let picked = app.manufacture.picked.as_ref().map(|(id, _)| *id).filter(|id| app.session.doc.cam.setup(*id).is_some_and(|s| s.turning.is_some()));
    picked.or_else(|| app.session.doc.cam.setups.iter().rev().find(|s| s.turning.is_some()).map(|s| s.id))
}

fn dialect_ids() -> Vec<&'static str> {
    solidcraft_engine::cam::turning::turning_dialects().iter().map(|d| d.id()).collect()
}

fn dialect_labels() -> Vec<&'static str> {
    solidcraft_engine::cam::turning::turning_dialects().iter().map(|d| d.label()).collect()
}

/// A turning setup's form, from `setup` or new.
fn setup_form(app: &SolveApp, setup: Option<&CamSetup>) -> TurningForm {
    let mut f = TurningForm::new(TKind::Setup);
    let saved = setup.and_then(|s| s.turning.clone()).unwrap_or_default();
    f.name = setup.map_or_else(|| format!("Setup{}", app.session.doc.cam.setups.len() + 1), |s| s.name.clone());
    f.axis = saved.axis.and_then(|a| AxisDir::ALL.iter().position(|b| *b == a)).map_or(0, |k| k + 1);
    f.flip = saved.flip;
    f.origin = match saved.origin {
        TurningOrigin::ModelFront => 0,
        TurningOrigin::StockFront => 1,
        TurningOrigin::ModelBack => 2,
    };
    f.stock_mode = match saved.stock.mode {
        TurningStockMode::RelativeCylinder => 0,
        TurningStockMode::FixedCylinder => 1,
        TurningStockMode::FixedTube => 2,
    };
    f.radial = len_text(app, saved.stock.radial_offset);
    f.front = len_text(app, saved.stock.front_offset);
    f.back = len_text(app, saved.stock.back_offset);
    f.diameter = saved.stock.diameter.map(|v| len_text(app, v)).unwrap_or_default();
    f.inner = len_text(app, saved.stock.inner_diameter);
    f.chuck = len_text(app, saved.chuck_clearance);
    f.dialect = dialect_ids().iter().position(|d| *d == saved.dialect).unwrap_or(0);
    f.max_rpm = plain(saved.max_rpm);
    if let Some([d, z]) = saved.home {
        f.home_d = len_text(app, d);
        f.home_z = len_text(app, z);
    }
    f.program = setup.map_or_else(|| "1001".into(), |s| s.program.number.clone());
    f.work_offset = setup.map_or(0, |s| usize::from(s.program.work_offset.clamp(1, 6) - 1));
    f
}

/// The library tools an operation can pick, by station, with their labels.
fn library(app: &SolveApp) -> Vec<(u32, String)> {
    app.session.doc.cam.lathe_tools.iter().map(|t| (t.number, t.label())).collect()
}

/// An operation's form, from `op` or new.
fn op_form(app: &SolveApp, kind: TOp, op: Option<&TurningOperation>) -> TurningForm {
    let mut f = TurningForm::new(TKind::Op(kind));
    f.setup = turning_setup(app);
    let Some(op) = op else {
        if kind == TOp::Bore {
            f.side = 1;
        }
        return f;
    };
    f.name = op.name.clone();
    f.tool = library(app).iter().position(|(n, _)| *n == op.tool.number).map_or(0, |k| k + 1);
    match op.speed {
        TurningSpeed::Css { surface_speed } => {
            f.css = 0;
            f.surface_speed = plain(surface_speed);
        }
        TurningSpeed::Rpm { rpm } => {
            f.css = 1;
            f.rpm = plain(rpm);
        }
    }
    f.feed = plain(op.feed);
    f.coolant = op.coolant;
    f.clearance = len_text(app, op.clearance);
    f.retract = len_text(app, op.retract);
    f.run_in = plain(op.run_in);
    let side = |s: &TurningSide| usize::from(*s == TurningSide::Inside);
    match &op.kind {
        TurningOpKind::Face { step } => f.step = len_text(app, *step),
        TurningOpKind::ProfileRoughing { side: s, depth, allowance_x, allowance_z } => {
            f.side = side(s);
            f.depth = len_text(app, *depth);
            f.allowance_x = len_text(app, *allowance_x);
            f.allowance_z = len_text(app, *allowance_z);
        }
        TurningOpKind::ProfileFinishing { side: s } => {
            f.side = side(s);
            f.finishing = true;
        }
        TurningOpKind::Groove { side: s, z_range, peck } => {
            f.side = side(s);
            if let Some([a, b]) = z_range {
                f.z_from = len_text(app, *a);
                f.z_to = len_text(app, *b);
            }
            f.peck = len_text(app, *peck);
        }
        TurningOpKind::PartOff { z, to_diameter, peck } => {
            f.z = z.map(|v| len_text(app, v)).unwrap_or_default();
            f.to_diameter = len_text(app, *to_diameter);
            f.peck = len_text(app, *peck);
        }
        TurningOpKind::Thread { side: s, z_start, z_end, pitch, diameter, depth, first_depth, min_depth, finish_allowance, spring_passes } => {
            f.side = side(s);
            f.z_start = z_start.map(|v| len_text(app, v)).unwrap_or_default();
            f.z_end = len_text(app, *z_end);
            f.pitch = len_text(app, *pitch);
            f.thread_diameter = diameter.map(|v| len_text(app, v)).unwrap_or_default();
            f.thread_depth = depth.map(|v| len_text(app, v)).unwrap_or_default();
            f.first_depth = len_text(app, *first_depth);
            f.min_depth = len_text(app, *min_depth);
            f.finish_allowance = len_text(app, *finish_allowance);
            f.spring_passes = spring_passes.to_string();
        }
        TurningOpKind::Chamfer { side: s, corner_z, width, angle } => {
            f.side = side(s);
            f.corner_z = corner_z.map(|v| len_text(app, v)).unwrap_or_default();
            f.width = len_text(app, *width);
            f.angle = plain(*angle);
        }
    }
    f
}

fn tools_form() -> TurningForm {
    let mut f = TurningForm::new(TKind::Tools);
    f.number = "1".into();
    f
}

/// Opens a turning form for a ribbon button; none for other commands.
pub fn start(app: &SolveApp, id: &str) -> Option<(Kind, Vec<crate::selection::SelInput>)> {
    let form = match id {
        "cam.turning.setup.new" => setup_form(app, None),
        "cam.turning.tools" => tools_form(),
        other => op_form(app, *TOp::ALL.iter().find(|o| o.command() == other)?, None),
    };
    Some((Kind::Cam(Cam::Turning(Box::new(form))), Vec::new()))
}

/// The dialog for an existing turning setup (the browser's Edit).
pub fn for_setup(app: &SolveApp, id: u64) -> Option<Dialog> {
    let setup = app.session.doc.cam.setup(id).filter(|s| s.turning.is_some())?;
    let mut d = Dialog::new(Kind::Cam(Cam::Turning(Box::new(setup_form(app, Some(setup))))), Vec::new());
    d.extra.insert("setup".into(), json!(id));
    Some(d)
}

/// The dialog for an existing turning operation (the browser's Edit).
pub fn for_operation(app: &SolveApp, id: u64) -> Option<Dialog> {
    let op = app.session.doc.cam.setups.iter().filter_map(|s| s.turning.as_ref()).flat_map(|t| &t.operations).find(|o| o.id == id)?;
    let mut d = Dialog::new(Kind::Cam(Cam::Turning(Box::new(op_form(app, TOp::of(&op.kind), Some(op))))), Vec::new());
    d.extra.insert("operation".into(), json!(id));
    Some(d)
}

/// Fusion's title: "TURNING FACE : TURNING FACE1", "SETUP : SETUP2".
pub fn form_title(app: &SolveApp, f: &TurningForm, d: &Dialog) -> String {
    let kind = app.tr_label(f.title()).to_uppercase();
    let editing = d.extra.contains_key("setup") || d.extra.contains_key("operation");
    let name = f.name.trim();
    if f.kind == TKind::Tools || name.is_empty() || !editing && f.kind != TKind::Setup { kind } else { format!("{kind} : {}", name.to_uppercase()) }
}

const SETUP_TABS: [(&str, &str); 3] = [("cam_setup", "Setup"), ("cam_stock_materials", "Stock"), ("cam_post", "Post Process")];
const OP_TABS: [(&str, &str); 5] = [
    ("cam_tool_library", "Tool"),
    ("cam_turning_geometry", "Geometry"),
    ("cam_turning_radii", "Radii"),
    ("cam_turning_passes", "Passes"),
    ("cam_turning_linking", "Linking"),
];

pub fn tab_strip(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm) {
    use crate::ui_kit::FolderTab;
    match f.kind {
        TKind::Setup => {
            let tabs: Vec<FolderTab<'_>> =
                SETUP_TABS.iter().map(|&(icon, label)| FolderTab { icon, label: app.tr_label(label), target: icon }).collect();
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, true);
        }
        TKind::Op(_) => {
            let tabs: Vec<FolderTab<'_>> =
                OP_TABS.iter().map(|&(icon, label)| FolderTab { icon, label: app.tr_label(label), target: icon }).collect();
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, false);
        }
        TKind::Tools => {}
    }
}

/// A length row; Enter in it.
fn len_row(app: &SolveApp, ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    crate::ui_kit::expr_row(ui, app.tr_label(label), value)
}

/// A plain number row; Enter in it.
fn num_row(app: &SolveApp, ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    crate::ui_kit::text_row(ui, app.tr_label(label), value, hint).0
}

fn check_row(app: &SolveApp, ui: &mut egui::Ui, key: &str, label: &str, on: &mut bool) {
    if crate::ui_kit::checkbox_row(ui, key, app.tr_label(label), *on) {
        *on = !*on;
    }
}

fn choice(app: &SolveApp, ui: &mut egui::Ui, label: &str, id: &str, selected: &mut usize, options: &[&str]) {
    let shown: Vec<&str> = options.iter().map(|o| app.tr_label(o)).collect();
    crate::ui_kit::choice_row(ui, app.tr_label(label), id, selected, &shown);
}

pub fn rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm) -> bool {
    if f.kind != TKind::Tools {
        crate::dialogs_cam_items::untested_notice(app, ui, f.command());
    }
    match f.kind {
        TKind::Setup => setup_rows(app, ui, f),
        TKind::Tools => tool_rows(app, ui, f),
        TKind::Op(op) => op_rows(app, ui, f, op),
    }
}

fn setup_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm) -> bool {
    let mut enter = false;
    match f.tab {
        0 => {
            crate::ui_kit::row(ui, app.tr_label("Operation Type"), |ui| ui.label(app.tr_label("Turning")));
            enter |= num_row(app, ui, "Name", &mut f.name, "Setup1");
            crate::ui_kit::section(ui, "cam_turning_wcs", app.tr_label("Spindle Axis"), true, |ui| {
                let mut axes = vec![app.tr_label("From the model")];
                axes.extend(["+X", "-X", "+Y", "-Y", "+Z", "-Z"]);
                crate::ui_kit::choice_row(ui, app.tr_label("Axis"), "cam_turning_axis", &mut f.axis, &axes);
                check_row(app, ui, "cam_turning_flip", "Flip Z Axis", &mut f.flip);
                choice(app, ui, "Origin", "cam_turning_origin", &mut f.origin, &ORIGINS);
            });
            crate::ui_kit::caption(ui, "", app.tr_label("The part is read from the model's faces of revolution about the spindle axis"));
        }
        1 => {
            choice(app, ui, "Mode", "cam_turning_stock_mode", &mut f.stock_mode, &STOCK_MODES);
            if f.stock_mode == 0 {
                enter |= len_row(app, ui, "Radial Offset", &mut f.radial);
            } else {
                enter |= len_row(app, ui, "Diameter", &mut f.diameter);
            }
            if f.stock_mode != 1 {
                enter |= len_row(app, ui, "Inner Diameter", &mut f.inner);
            }
            enter |= len_row(app, ui, "Front Offset", &mut f.front);
            enter |= len_row(app, ui, "Back Offset", &mut f.back);
            crate::ui_kit::section(ui, "cam_turning_chuck", app.tr_label("Chuck"), true, |ui| {
                enter |= len_row(app, ui, "Chuck Clearance", &mut f.chuck);
            });
        }
        _ => {
            let labels = dialect_labels();
            crate::ui_kit::choice_row(ui, app.tr_label("Post"), "cam_turning_post", &mut f.dialect, &labels);
            enter |= num_row(app, ui, "Program Name/Number", &mut f.program, "1001");
            let offsets = ["G54", "G55", "G56", "G57", "G58", "G59"];
            crate::ui_kit::choice_row(ui, app.tr_label("Work Offset"), "cam_turning_work_offset", &mut f.work_offset, &offsets);
            enter |= num_row(app, ui, "Maximum Spindle Speed", &mut f.max_rpm, "3000");
            crate::ui_kit::section(ui, "cam_turning_home", app.tr_label("Tool Change Position"), true, |ui| {
                enter |= len_row(app, ui, "X Diameter", &mut f.home_d);
                enter |= len_row(app, ui, "Z", &mut f.home_z);
            });
        }
    }
    enter
}

fn op_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm, op: TOp) -> bool {
    let mut enter = false;
    match f.tab {
        0 => {
            let tools = library(app);
            let mut names = vec![app.tr_label("First that fits (or a new one)").to_string()];
            names.extend(tools.iter().map(|(_, l)| l.clone()));
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            crate::ui_kit::choice_row(ui, app.tr_label("Tool"), "cam_turning_tool", &mut f.tool, &names);
            crate::ui_kit::section(ui, "cam_turning_speeds", app.tr_label("Feed & Speed"), true, |ui| {
                choice(app, ui, "Spindle Speed Mode", "cam_turning_css", &mut f.css, &["Constant surface speed", "Constant spindle speed"]);
                if f.css == 0 {
                    enter |= num_row(app, ui, "Surface Speed (m/min)", &mut f.surface_speed, "");
                } else {
                    enter |= num_row(app, ui, "Spindle Speed (rpm)", &mut f.rpm, "");
                }
                enter |= num_row(app, ui, "Feed per Revolution (mm)", &mut f.feed, "");
            });
            check_row(app, ui, "cam_turning_coolant", "Coolant", &mut f.coolant);
        }
        1 => {
            if op.sided() {
                choice(app, ui, "Side", "cam_turning_side", &mut f.side, &SIDES);
            }
            match op {
                TOp::Groove => {
                    enter |= len_row(app, ui, "Groove Front Z", &mut f.z_from);
                    enter |= len_row(app, ui, "Groove Back Z", &mut f.z_to);
                    crate::ui_kit::caption(ui, "", app.tr_label("Empty: the first groove of the profile"));
                }
                TOp::PartOff => {
                    enter |= len_row(app, ui, "Part-off Z", &mut f.z);
                    enter |= len_row(app, ui, "To Diameter", &mut f.to_diameter);
                }
                TOp::Thread => {
                    enter |= len_row(app, ui, "Thread Start Z", &mut f.z_start);
                    enter |= len_row(app, ui, "Thread End Z", &mut f.z_end);
                    enter |= len_row(app, ui, "Pitch", &mut f.pitch);
                    enter |= len_row(app, ui, "Thread Diameter", &mut f.thread_diameter);
                }
                TOp::Chamfer => {
                    enter |= len_row(app, ui, "Corner Z", &mut f.corner_z);
                    enter |= len_row(app, ui, "Chamfer Width", &mut f.width);
                    enter |= num_row(app, ui, "Chamfer Angle", &mut f.angle, "45");
                }
                TOp::Bore => check_row(app, ui, "cam_turning_finishing", "Finishing", &mut f.finishing),
                _ => {}
            }
            crate::ui_kit::caption(ui, "", app.tr_label("The profile comes from the setup's model; empty fields keep their defaults"));
        }
        2 => {
            enter |= len_row(app, ui, "Clearance", &mut f.clearance);
            crate::ui_kit::caption(ui, "", app.tr_label("Measured from the stock's outer radius and its front face"));
        }
        3 => match op {
            TOp::Face => enter |= len_row(app, ui, "Maximum Stepdown", &mut f.step),
            TOp::Roughing => enter |= rough_rows(app, ui, f),
            TOp::Bore if !f.finishing => enter |= rough_rows(app, ui, f),
            TOp::Groove | TOp::PartOff => enter |= len_row(app, ui, "Peck Depth", &mut f.peck),
            TOp::Thread => {
                enter |= len_row(app, ui, "Thread Depth", &mut f.thread_depth);
                enter |= len_row(app, ui, "First Pass Depth", &mut f.first_depth);
                enter |= len_row(app, ui, "Minimum Pass Depth", &mut f.min_depth);
                enter |= len_row(app, ui, "Finishing Allowance", &mut f.finish_allowance);
                enter |= num_row(app, ui, "Spring Passes", &mut f.spring_passes, "1");
            }
            _ => crate::ui_kit::caption(ui, "", app.tr_label("One pass along the profile")),
        },
        _ => {
            if matches!(op, TOp::Roughing | TOp::Bore) {
                enter |= len_row(app, ui, "Retract", &mut f.retract);
            }
            if op == TOp::Thread {
                enter |= num_row(app, ui, "Run-in (leads)", &mut f.run_in, "3");
            }
            crate::ui_kit::caption(ui, "", app.tr_label("From the tool change position, clear of the stock, and back"));
        }
    }
    enter
}

fn rough_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm) -> bool {
    let mut enter = len_row(app, ui, "Maximum Roughing Stepdown", &mut f.depth);
    enter |= len_row(app, ui, "Radial Stock to Leave", &mut f.allowance_x);
    enter |= len_row(app, ui, "Axial Stock to Leave", &mut f.allowance_z);
    enter
}

fn tool_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut TurningForm) -> bool {
    let mut enter = false;
    crate::ui_kit::section(ui, "cam_turning_library", app.tr_label("Design Lathe Tools"), true, |ui| {
        let tools = library(app);
        if tools.is_empty() {
            crate::ui_kit::caption(ui, "", app.tr_label("No lathe tools yet"));
        }
        for (_, label) in tools {
            crate::ui_kit::caption(ui, "", &label);
        }
        check_row(app, ui, "cam_turning_starter", "Add starter tools", &mut f.starter);
    });
    crate::ui_kit::section(ui, "cam_turning_tool", app.tr_label("Save Tool"), true, |ui| {
        enter |= num_row(app, ui, "Turret Station", &mut f.number, "1");
        choice(app, ui, "Type", "cam_turning_tool_kind", &mut f.tool_kind, &KINDS);
        check_row(app, ui, "cam_turning_internal", "Internal", &mut f.internal);
        let inserts: Vec<&str> = INSERTS.iter().map(|(_, l)| *l).collect();
        choice(app, ui, "Insert Shape", "cam_turning_insert", &mut f.insert, &inserts);
        let hands: Vec<&str> = HANDS.iter().map(|(_, l)| *l).collect();
        choice(app, ui, "Hand", "cam_turning_hand", &mut f.hand, &hands);
        enter |= len_row(app, ui, "Inscribed Circle", &mut f.inscribed);
        enter |= len_row(app, ui, "Nose Radius", &mut f.nose);
        enter |= len_row(app, ui, "Maximum Cut Depth", &mut f.max_depth);
        match TOOL_KINDS.get(f.tool_kind) {
            Some(LatheToolKind::Grooving | LatheToolKind::Parting) => enter |= len_row(app, ui, "Insert Width", &mut f.blade),
            Some(LatheToolKind::Boring) => enter |= len_row(app, ui, "Minimum Bore Diameter", &mut f.min_bore),
            Some(LatheToolKind::Threading) => {
                enter |= num_row(app, ui, "Thread Angle", &mut f.thread_angle, "60");
                enter |= len_row(app, ui, "Minimum Pitch", &mut f.pitch_lo);
                enter |= len_row(app, ui, "Maximum Pitch", &mut f.pitch_hi);
            }
            _ => {}
        }
        enter |= num_row(app, ui, "Surface Speed (m/min)", &mut f.tool_speed, "");
        enter |= num_row(app, ui, "Feed per Revolution (mm)", &mut f.tool_feed, "");
    });
    enter
}

fn mm(app: &SolveApp, text: &str) -> Option<f64> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
}

/// Puts the length typed in `text` under `key`; nothing for an empty field.
fn put_len(app: &SolveApp, args: &mut Map<String, Value>, key: &str, label: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let v = mm(app, text).ok_or_else(|| format!("{}: {}", app.tr_label(label), app.tr_label("a length")))?;
    args.insert(key.into(), json!(v));
    Ok(())
}

/// Puts the number typed in `text` under `key`; nothing for an empty field.
fn put_num(app: &SolveApp, args: &mut Map<String, Value>, key: &str, label: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let v: f64 = text.trim().parse().map_err(|_| format!("{}: {}", app.tr_label(label), app.tr_label("a number")))?;
    args.insert(key.into(), json!(v));
    Ok(())
}

pub fn commands(app: &SolveApp, f: &TurningForm, extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    match f.kind {
        TKind::Setup => setup_commands(app, f, extra),
        TKind::Tools => tool_commands(app, f),
        TKind::Op(op) => op_commands(app, f, op, extra),
    }
}

fn setup_commands(app: &SolveApp, f: &TurningForm, extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut a = Map::new();
    if !f.name.trim().is_empty() {
        a.insert("name".into(), json!(f.name.trim()));
    }
    let axis = f.axis.checked_sub(1).and_then(|k| AxisDir::ALL.get(k)).map_or("auto", |d| d.id());
    a.insert("axis".into(), json!(axis));
    a.insert("flip".into(), json!(f.flip));
    a.insert("origin".into(), json!(["model_front", "stock_front", "model_back"].get(f.origin).copied().unwrap_or("model_front")));
    a.insert(
        "stock_mode".into(),
        json!(["relative_cylinder", "fixed_cylinder", "fixed_tube"].get(f.stock_mode).copied().unwrap_or("relative_cylinder")),
    );
    put_len(app, &mut a, "stock_radial_offset", "Radial Offset", &f.radial)?;
    put_len(app, &mut a, "stock_front_offset", "Front Offset", &f.front)?;
    put_len(app, &mut a, "stock_back_offset", "Back Offset", &f.back)?;
    if f.stock_mode != 0 {
        put_len(app, &mut a, "stock_diameter", "Diameter", &f.diameter)?;
    }
    put_len(app, &mut a, "stock_inner_diameter", "Inner Diameter", &f.inner)?;
    put_len(app, &mut a, "chuck_clearance", "Chuck Clearance", &f.chuck)?;
    if let Some(d) = dialect_ids().get(f.dialect) {
        a.insert("dialect".into(), json!(d));
    }
    put_num(app, &mut a, "max_rpm", "Maximum Spindle Speed", &f.max_rpm)?;
    match (f.home_d.trim().is_empty(), f.home_z.trim().is_empty()) {
        (true, true) => {
            a.insert("home".into(), json!([]));
        }
        _ => {
            let d = mm(app, &f.home_d).ok_or_else(|| format!("{}: {}", app.tr_label("X Diameter"), app.tr_label("a length")))?;
            let z = mm(app, &f.home_z).ok_or_else(|| format!("{}: {}", app.tr_label("Z"), app.tr_label("a length")))?;
            a.insert("home".into(), json!([d, z]));
        }
    }
    if !f.program.trim().is_empty() {
        a.insert("program".into(), json!(f.program.trim()));
    }
    a.insert("work_offset".into(), json!(f.work_offset + 1));
    let cmd = match extra.get("setup") {
        Some(id) => {
            a.insert("setup".into(), id.clone());
            "cam.turning.setup.edit"
        }
        None => "cam.turning.setup.new",
    };
    Ok(vec![(cmd.into(), Value::Object(a))])
}

fn op_commands(app: &SolveApp, f: &TurningForm, op: TOp, extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut a = Map::new();
    let editing = extra.get("operation").cloned();
    // A new operation goes to the setup the browser menu named, else the picked or last one.
    if editing.is_none()
        && let Some(setup) = extra.get("setup").and_then(Value::as_u64).or(f.setup)
    {
        a.insert("setup".into(), json!(setup));
    }
    if !f.name.trim().is_empty() {
        a.insert("name".into(), json!(f.name.trim()));
    }
    if let Some((n, _)) = f.tool.checked_sub(1).and_then(|k| library(app).get(k).cloned()) {
        a.insert("tool".into(), json!(n));
    }
    if f.css == 0 {
        put_num(app, &mut a, "surface_speed", "Surface Speed (m/min)", &f.surface_speed)?;
    } else {
        put_num(app, &mut a, "rpm", "Spindle Speed (rpm)", &f.rpm)?;
    }
    put_num(app, &mut a, "feed", "Feed per Revolution (mm)", &f.feed)?;
    a.insert("coolant".into(), json!(f.coolant));
    put_len(app, &mut a, "clearance", "Clearance", &f.clearance)?;
    if op.sided() {
        a.insert("side".into(), json!(if f.side == 1 { "inside" } else { "outside" }));
    }
    match op {
        TOp::Face => put_len(app, &mut a, "step", "Maximum Stepdown", &f.step)?,
        TOp::Roughing => {
            put_len(app, &mut a, "depth", "Maximum Roughing Stepdown", &f.depth)?;
            put_len(app, &mut a, "allowance_x", "Radial Stock to Leave", &f.allowance_x)?;
            put_len(app, &mut a, "allowance_z", "Axial Stock to Leave", &f.allowance_z)?;
            put_len(app, &mut a, "retract", "Retract", &f.retract)?;
        }
        TOp::Bore => {
            if editing.is_none() {
                a.insert("finishing".into(), json!(f.finishing));
            }
            if !f.finishing {
                put_len(app, &mut a, "depth", "Maximum Roughing Stepdown", &f.depth)?;
                put_len(app, &mut a, "allowance_x", "Radial Stock to Leave", &f.allowance_x)?;
                put_len(app, &mut a, "allowance_z", "Axial Stock to Leave", &f.allowance_z)?;
                put_len(app, &mut a, "retract", "Retract", &f.retract)?;
            }
        }
        TOp::Finishing => {}
        TOp::Groove => {
            put_len(app, &mut a, "z_from", "Groove Front Z", &f.z_from)?;
            put_len(app, &mut a, "z_to", "Groove Back Z", &f.z_to)?;
            put_len(app, &mut a, "peck", "Peck Depth", &f.peck)?;
        }
        TOp::PartOff => {
            put_len(app, &mut a, "z", "Part-off Z", &f.z)?;
            put_len(app, &mut a, "to_diameter", "To Diameter", &f.to_diameter)?;
            put_len(app, &mut a, "peck", "Peck Depth", &f.peck)?;
        }
        TOp::Thread => {
            put_len(app, &mut a, "z_start", "Thread Start Z", &f.z_start)?;
            put_len(app, &mut a, "z_end", "Thread End Z", &f.z_end)?;
            put_len(app, &mut a, "pitch", "Pitch", &f.pitch)?;
            put_len(app, &mut a, "diameter", "Thread Diameter", &f.thread_diameter)?;
            put_len(app, &mut a, "thread_depth", "Thread Depth", &f.thread_depth)?;
            put_len(app, &mut a, "first_depth", "First Pass Depth", &f.first_depth)?;
            put_len(app, &mut a, "min_depth", "Minimum Pass Depth", &f.min_depth)?;
            put_len(app, &mut a, "finish_allowance", "Finishing Allowance", &f.finish_allowance)?;
            if !f.spring_passes.trim().is_empty() {
                let n: u32 =
                    f.spring_passes.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Spring Passes"), app.tr_label("a whole number")))?;
                a.insert("spring_passes".into(), json!(n));
            }
            put_num(app, &mut a, "run_in", "Run-in (leads)", &f.run_in)?;
        }
        TOp::Chamfer => {
            put_len(app, &mut a, "corner_z", "Corner Z", &f.corner_z)?;
            put_len(app, &mut a, "width", "Chamfer Width", &f.width)?;
            put_num(app, &mut a, "angle", "Chamfer Angle", &f.angle)?;
        }
    }
    let cmd = match editing {
        Some(id) => {
            a.insert("operation".into(), id);
            "cam.turning.operation.edit".to_string()
        }
        None => op.command().to_string(),
    };
    Ok(vec![(cmd, Value::Object(a))])
}

fn tool_commands(app: &SolveApp, f: &TurningForm) -> Result<Vec<(String, Value)>, String> {
    let mut out = Vec::new();
    if f.starter {
        out.push(("cam.turning.tool.starter".to_string(), json!({})));
    }
    let number: u32 = f.number.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Turret Station"), app.tr_label("a whole number")))?;
    let kind = TOOL_KINDS.get(f.tool_kind).copied().unwrap_or_default();
    let kind_id = match kind {
        LatheToolKind::General => "general",
        LatheToolKind::Boring => "boring",
        LatheToolKind::Grooving => "grooving",
        LatheToolKind::Parting => "parting",
        LatheToolKind::Threading => "threading",
    };
    let mut a = Map::new();
    a.insert("number".into(), json!(number));
    a.insert("kind".into(), json!(kind_id));
    a.insert("internal".into(), json!(f.internal));
    let insert = INSERTS.get(f.insert).map_or(InsertShape::C80, |(s, _)| *s);
    a.insert("insert".into(), serde_json::to_value(insert).unwrap_or(json!("c80")));
    let hand = HANDS.get(f.hand).map_or(ToolHand::Right, |(h, _)| *h);
    a.insert("hand".into(), serde_json::to_value(hand).unwrap_or(json!("right")));
    put_len(app, &mut a, "inscribed_circle", "Inscribed Circle", &f.inscribed)?;
    put_len(app, &mut a, "nose_radius", "Nose Radius", &f.nose)?;
    put_len(app, &mut a, "max_depth", "Maximum Cut Depth", &f.max_depth)?;
    put_len(app, &mut a, "width", "Insert Width", &f.blade)?;
    put_len(app, &mut a, "min_bore", "Minimum Bore Diameter", &f.min_bore)?;
    put_num(app, &mut a, "thread_angle", "Thread Angle", &f.thread_angle)?;
    if !f.pitch_lo.trim().is_empty() || !f.pitch_hi.trim().is_empty() {
        let lo = mm(app, &f.pitch_lo).ok_or_else(|| format!("{}: {}", app.tr_label("Minimum Pitch"), app.tr_label("a length")))?;
        let hi = mm(app, &f.pitch_hi).ok_or_else(|| format!("{}: {}", app.tr_label("Maximum Pitch"), app.tr_label("a length")))?;
        a.insert("pitch_range".into(), json!([lo, hi]));
    }
    put_num(app, &mut a, "surface_speed", "Surface Speed (m/min)", &f.tool_speed)?;
    put_num(app, &mut a, "feed_per_rev", "Feed per Revolution (mm)", &f.tool_feed)?;
    out.push(("cam.turning.tool.put".to_string(), Value::Object(a)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each turning button opens its form; OK makes the command the engine runs.
    #[test]
    fn turning_forms_make_their_commands() {
        let mut h = crate::scenario::Harness::new();
        let app = &mut h.app;
        for op in TOp::ALL {
            let Some((Kind::Cam(Cam::Turning(f)), _)) = start(app, op.command()) else { panic!("{}", op.command()) };
            assert_eq!(f.kind, TKind::Op(*op));
            let mut f = *f;
            if *op == TOp::Thread {
                f.z_end = "-8".into();
                f.pitch = "1.5".into();
            }
            let cmds = commands(app, &f, &Map::new()).unwrap();
            assert_eq!(cmds[0].0, op.command());
        }
        let Some((Kind::Cam(Cam::Turning(f)), _)) = start(app, "cam.turning.setup.new") else { panic!() };
        let cmds = commands(app, &f, &Map::new()).unwrap();
        assert_eq!(cmds[0].0, "cam.turning.setup.new");
        app.session.execute(&cmds[0].0, &cmds[0].1).unwrap();
        assert!(app.session.doc.cam.setups[0].turning.is_some());
        // A typed nonsense length is said, not sent.
        let Some((Kind::Cam(Cam::Turning(f)), _)) = start(app, "cam.turning.face") else { panic!() };
        let mut f = *f;
        f.step = "lots".into();
        assert!(commands(app, &f, &Map::new()).is_err());
        // The lathe tools form saves a tool, and the starter set when ticked.
        let Some((Kind::Cam(Cam::Turning(f)), _)) = start(app, "cam.turning.tools") else { panic!() };
        let mut f = *f;
        f.starter = true;
        f.number = "12".into();
        for (id, params) in commands(app, &f, &Map::new()).unwrap() {
            app.session.execute(&id, &params).unwrap();
        }
        assert_eq!(app.session.doc.cam.lathe_tools.len(), 7);
    }
}
