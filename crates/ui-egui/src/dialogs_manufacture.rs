//! PureCAD's Manufacture dialogs: New Setup (its Setup, Stock and Post Process sections, as Fusion
//! lays them out), the operations the CAM engine runs (Face, 2D Contour, 2D Pocket, 2D Adaptive
//! and Drill: the tool, the geometry picked in the view or the browser, the heights and the
//! passes) and the Tool Library. The engine's commands do the work (`cmd/cam.rs`).
use serde_json::{Map, Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::cam::{
    AxisDir, CamEntry, CamLead, CamLeadOut, CamOperation, CamOperationKind, CamSetup, CamTool, CamToolShape, Compensation, ContourSide, CutDirection,
    Height, HeightFrom, Orientation, OriginOn, StockMode, StockOffsetMode, StockPoint, StockPosition, WcsMode,
};
use solidcraft_engine::doc::cam::{CamHoleCycle, CamTransition, Surface3dMethod, TraceSide};
use solidcraft_engine::doc::construct::GeoRef;

use crate::dialogs_tool_library::{ToolFields, shown_feed, shown_len, tool_fields};
use crate::{
    SolveApp,
    cam_field_menu::{choice_row, expr_row, text_row},
    dialogs::{Dialog, Kind},
    selection::{AXIS_PICKS, BODIES, EDGES, FACES, OCCURRENCES, ORIGIN, POINTS, POINTS_ON_MODEL, PROFILES, SelInput, VERTICES},
};

/// The dialog's state: a setup's fields, an operation's, or the tool library's.
#[derive(Clone, Debug)]
pub enum Cam {
    Setup(Box<SetupForm>),
    Operation(Box<OperationForm>),
    Library(Box<crate::dialogs_tool_library::LibraryForm>),
    Pattern(Box<crate::dialogs_cam_items::PatternForm>),
    Manual(Box<crate::dialogs_cam_items::ManualForm>),
    /// PureCAD's turning forms (CAM phase 3, `dialogs_turning.rs`).
    Turning(Box<crate::dialogs_turning::TurningForm>),
    /// Fabrication's forms: a cutting setup or a 2D Profile cut.
    Cutting(Box<crate::dialogs_cutting::CuttingForm>),
}

impl Cam {
    pub fn title(&self) -> &'static str {
        match self {
            Cam::Setup(_) => "New Setup",
            Cam::Operation(o) => o.op.label(),
            Cam::Library(_) => "Tool Library",
            Cam::Pattern(_) => "New Pattern",
            Cam::Manual(_) => "Manual NC",
            Cam::Turning(f) => f.title(),
            Cam::Cutting(f) => f.title(),
        }
    }
}

/// The setup dialog's picks: the model's bodies, the origin point, the stock body, the axes of
/// each picked orientation (two each: Z and X, Z and Y, X and Y), a coordinate system, a round
/// stock's axis and the fixtures.
const PICK_MODEL: usize = 0;
const PICK_ORIGIN: usize = 1;
const PICK_STOCK: usize = 2;
const PICK_WCS: usize = 3;
const PICK_CSYS: usize = 9;
const PICK_STOCK_AXIS: usize = 10;
const PICK_FIXTURES: usize = 11;

/// The first of an orientation's two axis picks.
fn wcs_picks(mode: WcsMode) -> Option<usize> {
    match mode {
        WcsMode::ZX => Some(PICK_WCS),
        WcsMode::ZY => Some(PICK_WCS + 2),
        WcsMode::XY => Some(PICK_WCS + 4),
        WcsMode::Model | WcsMode::CoordinateSystem => None,
    }
}

#[derive(Clone, Debug)]
pub struct SetupForm {
    /// The tab shown: 0 Setup, 1 Stock, 2 Post Process (as Fusion lays the dialog out).
    pub tab: usize,
    pub name: String,
    /// An index into `solidcraft_cam::dialects()`.
    pub dialect: usize,
    /// An index into [`WcsMode::ALL`].
    pub wcs_mode: usize,
    pub flip_first: bool,
    pub flip_second: bool,
    /// The model's axes sent with Model orientation (an older design's turned axes show as Z and
    /// X picks instead).
    pub orientation: Orientation,
    /// An index into [`ORIGIN_ON`].
    pub origin_on: usize,
    /// 0 the box's top, 1 its bottom.
    pub origin_level: usize,
    /// An index into [`BOX_POINTS`].
    pub origin_point: usize,
    pub fixture_radial: String,
    pub fixture_axial: String,
    /// An index into [`StockMode::ALL`].
    pub stock_mode: usize,
    /// An index into [`OFFSET_MODES`].
    pub offset_mode: usize,
    pub stock_side: String,
    pub stock_top: String,
    pub stock_bottom: String,
    pub stock_size: [String; 3],
    /// Where the model sits in a fixed stock along X, Y and Z: 0 centre, 1 the low side, 2 the
    /// high side, with the offset from that side.
    pub position: [usize; 3],
    pub position_offset: [String; 3],
    pub ground: bool,
    pub round_up: String,
    pub select_axis: bool,
    pub stock_diameter: String,
    pub stock_inner: String,
    pub stock_height: String,
    /// An index into `materials` (0: none).
    pub material: usize,
    pub materials: Vec<String>,
    pub program: String,
    pub comment: String,
    pub work_offset: String,
    pub multiple_offsets: bool,
    pub work_offsets: String,
    /// 0 by operation, 1 by work offset.
    pub offset_order: usize,
    /// 0 millimetres, 1 inches.
    pub units: usize,
    /// Fusion's Operation Type: Milling, the only one there is.
    pub operation_type: usize,
    /// Edit Expression from a field's ⋮ menu: the field's label and the text being edited.
    pub expression: Option<(String, String)>,
    /// Whether a new setup's fields were filled from the user defaults yet.
    pub defaults_applied: bool,
    /// The stock's size as last worked out, for the parameters it was worked out from.
    pub preview: Option<(String, Result<Value, String>)>,
    /// The model's sizes as last worked out: what a fixed stock's empty sizes start from.
    pub model: Option<Value>,
}

impl SetupForm {
    /// Which box the view offers points of to click for the origin: Some(true) the stock's,
    /// Some(false) the model's; none when the origin is not on a box point.
    pub fn box_points(&self) -> Option<bool> {
        if self.wcs() == WcsMode::CoordinateSystem {
            return None;
        }
        match self.origin() {
            OriginOn::Stock => Some(true),
            OriginOn::Model => Some(false),
            OriginOn::Point | OriginOn::ModelOrigin => None,
        }
    }

    /// The box point the origin is on, in [`StockPoint::ALL`]'s order.
    pub fn box_point(&self) -> usize {
        self.origin_level.min(1) * 9 + self.origin_point.min(8)
    }

    /// Put the origin on box point `k` ([`StockPoint::ALL`]'s order), as Box Face and Box Point.
    pub fn set_box_point(&mut self, k: usize) {
        if k < StockPoint::ALL.len() {
            (self.origin_level, self.origin_point) = (k / 9, k % 9);
        }
    }

    fn wcs(&self) -> WcsMode {
        WcsMode::ALL.get(self.wcs_mode).copied().unwrap_or_default()
    }
    fn mode(&self) -> StockMode {
        StockMode::ALL.get(self.stock_mode).copied().unwrap_or_default()
    }
    fn origin(&self) -> OriginOn {
        ORIGIN_ON.get(self.origin_on).map_or(OriginOn::Stock, |o| o.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Face,
    Contour,
    Pocket,
    Adaptive,
    Drill,
    Slot,
    Trace,
    Thread,
    Bore,
    Circular,
    Engrave,
    Chamfer,
    /// A 3D operation over the bodies' surfaces.
    Surface(Surface3dMethod),
}

impl Op {
    /// Every operation the dialog makes.
    pub const ALL: &[Op] = &[
        Op::Face,
        Op::Contour,
        Op::Pocket,
        Op::Adaptive,
        Op::Drill,
        Op::Slot,
        Op::Trace,
        Op::Thread,
        Op::Bore,
        Op::Circular,
        Op::Engrave,
        Op::Chamfer,
        Op::Surface(Surface3dMethod::Adaptive),
        Op::Surface(Surface3dMethod::Pocket),
        Op::Surface(Surface3dMethod::SteepShallow),
        Op::Surface(Surface3dMethod::Parallel),
        Op::Surface(Surface3dMethod::Contour),
        Op::Surface(Surface3dMethod::Horizontal),
        Op::Surface(Surface3dMethod::Spiral),
        Op::Surface(Surface3dMethod::Radial),
        Op::Surface(Surface3dMethod::Scallop),
        Op::Surface(Surface3dMethod::Pencil),
    ];

    /// The kind `cam.operation.heights` takes for a new operation.
    fn kind_id(self) -> &'static str {
        match self {
            Op::Face => "face",
            Op::Contour => "contour",
            Op::Pocket => "pocket",
            Op::Adaptive => "adaptive",
            Op::Drill => "drill",
            Op::Slot => "slot",
            Op::Trace => "trace",
            Op::Thread => "thread",
            Op::Bore => "bore",
            Op::Circular => "circular",
            Op::Engrave => "engrave",
            Op::Chamfer => "chamfer",
            Op::Surface(m) => match m {
                Surface3dMethod::Pocket => "3d_pocket",
                Surface3dMethod::Adaptive => "3d_adaptive",
                Surface3dMethod::Contour => "3d_contour",
                other => other.id(),
            },
        }
    }
    fn command(self) -> &'static str {
        match self {
            Op::Face => "cam.2d.face",
            Op::Contour => "cam.2d.contour",
            Op::Pocket => "cam.2d.pocket",
            Op::Adaptive => "cam.2d.adaptive",
            Op::Drill => "cam.drill",
            Op::Slot => "cam.2d.slot",
            Op::Trace => "cam.2d.trace",
            Op::Thread => "cam.2d.thread",
            Op::Bore => "cam.2d.bore",
            Op::Circular => "cam.2d.circular",
            Op::Engrave => "cam.2d.engrave",
            Op::Chamfer => "cam.2d.chamfer",
            Op::Surface(m) => match m {
                Surface3dMethod::Pocket => "cam.3d.pocket",
                Surface3dMethod::Adaptive => "cam.3d.adaptive",
                Surface3dMethod::Parallel => "cam.3d.parallel",
                Surface3dMethod::Contour => "cam.3d.contour",
                Surface3dMethod::SteepShallow => "cam.3d.steep_shallow",
                Surface3dMethod::Horizontal => "cam.3d.horizontal",
                Surface3dMethod::Radial => "cam.3d.radial",
                Surface3dMethod::Spiral => "cam.3d.spiral",
                Surface3dMethod::Scallop => "cam.3d.scallop",
                Surface3dMethod::Pencil => "cam.3d.pencil",
            },
        }
    }
    fn label(self) -> &'static str {
        match self {
            Op::Face => "Face",
            Op::Contour => "2D Contour",
            Op::Pocket => "2D Offset Roughing (Pocket)",
            Op::Adaptive => "2D Adaptive Roughing",
            Op::Drill => "Drill",
            Op::Slot => "Slot",
            Op::Trace => "Trace",
            Op::Thread => "Thread",
            Op::Bore => "Bore",
            Op::Circular => "Circular",
            Op::Engrave => "Engrave",
            Op::Chamfer => "2D Chamfer",
            Op::Surface(m) => match m {
                Surface3dMethod::Pocket => "3D Pocket Clearing",
                Surface3dMethod::Adaptive => "3D Adaptive Clearing",
                other => other.label(),
            },
        }
    }
    fn of(kind: &CamOperationKind, tool: &CamTool) -> Op {
        match kind {
            CamOperationKind::Face { .. } => Op::Face,
            CamOperationKind::Contour { .. } => Op::Contour,
            CamOperationKind::Pocket { .. } => Op::Pocket,
            CamOperationKind::Adaptive { .. } => Op::Adaptive,
            CamOperationKind::Drill { .. } => Op::Drill,
            CamOperationKind::Slot { .. } => Op::Slot,
            // A trace with a V-bit is an engraving.
            CamOperationKind::Trace { .. } if tool.shape == CamToolShape::VBit => Op::Engrave,
            CamOperationKind::Trace { .. } => Op::Trace,
            CamOperationKind::Thread { .. } => Op::Thread,
            CamOperationKind::Bore { .. } => Op::Bore,
            CamOperationKind::Circular { .. } => Op::Circular,
            CamOperationKind::Chamfer { .. } => Op::Chamfer,
            CamOperationKind::Surface3d { method, .. } => Op::Surface(*method),
            // Opened in its own form (`dialogs_cutting`); never reached.
            CamOperationKind::ProfileCut { .. } => Op::Contour,
        }
    }
    /// Whether it works at a sketch's circles (picked as profiles) rather than outlines.
    fn at_circles(self) -> bool {
        matches!(self, Op::Drill | Op::Thread | Op::Bore | Op::Circular)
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
    /// 0: the tool as typed; then the design's tools, then this computer's libraries' tools
    /// (`local_tools`), copied into the fields when picked. A computer library's tool is copied
    /// into the design's library when the operation is made, as Fusion does.
    pub library: usize,
    /// This computer's libraries' tools, with their library, read when the Tool tab first shows.
    pub local_tools: Option<Vec<(String, CamTool)>>,
    pub tool: ToolFields,
    pub depth: String,
    pub step_down: String,
    pub stepover: String,
    pub stock_to_leave: String,
    /// Contour: 0 outside, 1 inside, 2 on.
    pub side: usize,
    pub tabs: String,
    /// 3D Parallel and Steep and Shallow: the passes' direction (degrees from X).
    pub surface_angle: String,
    /// 3D: Parallel's steepest, 3D Contour's shallowest, Steep and Shallow's threshold (degrees).
    pub surface_slope: String,
    /// The 3D operations' further fields (`dialogs_cam_3d`).
    pub surface: crate::dialogs_cam_3d::SurfaceFields,
    /// Drill's cycle: 0 one plunge, 1 peck, 2 a dwell at the bottom, 3 tapping, 4 boring, 5 chip
    /// breaking.
    pub peck: usize,
    /// A tap's or a thread's pitch, or a bore's helix pitch (as typed).
    pub pitch: String,
    /// The dwell of a drill's dwell or boring cycle (seconds, as typed).
    pub dwell: String,
    /// A left-hand tap or thread.
    pub left_hand: bool,
    /// A thread on studs.
    pub external: bool,
    /// Circular bosses.
    pub boss: bool,
    /// A chamfer's width and tip offset (as typed).
    pub width: String,
    pub tip_offset: String,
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
    /// An index into [`HighFeedMode::ALL`].
    pub high_feed: usize,
    pub allow_rapid_retract: bool,
    /// Degrees.
    pub lead_sweep: String,
    pub lead_perpendicular: bool,
    pub lead_out_on: bool,
    pub lead_out_same: bool,
    pub lead_out_radius: String,
    pub lead_out_length: String,
    pub vertical_radius: String,
    pub keep_tool_down: bool,
    pub stay_down_distance: String,
    /// An index into [`CamTransition::ALL`] (a face's Transition Type).
    pub transition: usize,
    pub extend_before_retract: bool,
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
    /// Fusion's contour selection: the picks grouped into chains (`dialogs_cam_chains`).
    pub chains: crate::dialogs_cam_chains::Chains,
    /// The arguments the heights shown in the view were last worked out from.
    pub heights_key: String,
    /// The arguments `cam.operation.chains` was last run with.
    pub chains_key: String,
    /// The rest of Fusion's Passes tab.
    pub more: MorePasses,
    /// The Geometry tab's Tool Orientation group (`dialogs_cam_orientation`).
    pub orientation: crate::dialogs_cam_orientation::OrientationFields,
    /// The ⋮ menu's Edit Expression: the row (its English label) and the text being edited.
    pub expression: Option<(String, String)>,
    /// A new operation's user defaults have been put in its fields.
    pub defaults_applied: bool,
    /// The lead radii that follow the tool, as Fusion's (10% of its diameter): for each of the
    /// horizontal, vertical and lead-out radius, the text last written for it. A radius typed
    /// by hand differs from it and stops following.
    pub leads_follow: Option<[Option<String>; 3]>,
}

/// Each field the ⋮ menu offers, by the English label its row is drawn with: the parameter it
/// sets (the name Copy Parameter Name copies, and its user default's key).
const OP_PARAMS: &[(&str, &str)] = &[
    ("Tool Number", "tool_number"),
    ("Tool Name", "tool_name"),
    ("Type", "tool_shape"),
    ("Tool Diameter", "tool_diameter"),
    ("Flute Length", "flute_length"),
    ("Flutes", "flutes"),
    ("Name", "name"),
    ("Spindle speed (rpm)", "rpm"),
    ("Ramp spindle speed (rpm)", "ramp_spindle_speed"),
    ("Feed per tooth", "feed_per_tooth"),
    ("Lead-In Feed (per minute)", "lead_in_feed"),
    ("Lead-Out Feed (per minute)", "lead_out_feed"),
    ("Transition feedrate", "transition_feed"),
    ("Ramp Feed (per minute)", "ramp_feed"),
    ("Ramp Angle (degrees)", "tool_ramp_angle"),
    ("Plunge feed per revolution", "plunge_per_rev"),
    ("Coolant", "coolant"),
    ("Clearance Height From", "clearance_height_from"),
    ("Clearance Height Offset", "clearance_height_offset"),
    ("Retract Height From", "retract_height_from"),
    ("Retract Height Offset", "retract_height_offset"),
    ("Feed Height From", "feed_height_from"),
    ("Feed Height Offset", "feed_height_offset"),
    ("Top Height From", "top_height_from"),
    ("Top Height Offset", "top_height_offset"),
    ("Bottom Height From", "bottom_height_from"),
    ("Bottom Height Offset", "bottom_height_offset"),
    ("Tolerance", "tolerance"),
    ("Sideways Compensation", "direction"),
    ("Direction", "direction"),
    ("Compensation Type", "compensation"),
    ("Side", "side"),
    ("Minimum Cutting Radius", "min_cutting_radius"),
    ("Finishing Smoothing Deviation", "finishing_smoothing"),
    ("Multiple Finishing Passes", "finishing_passes_on"),
    ("Number of Finishing Passes", "finishing_passes"),
    ("Finishing Stepover", "finishing_stepover"),
    ("Finish Feedrate", "finish_feed"),
    ("Repeat Finishing Pass", "repeat_finishing"),
    ("Finishing Overlap", "finishing_overlap"),
    ("Lead End Distance", "lead_end_distance"),
    ("Outer Corner Mode", "outer_corner"),
    ("Tangential Extension Distance", "tangential_extension"),
    ("Preserve Order", "preserve_order"),
    ("Both Ways", "both_ways"),
    ("Stepover", "stepover"),
    ("Cycle", "peck"),
    ("Cycle Type", "peck"),
    ("Optimal Load", "stepover"),
    ("Pocket Maximum Stepover", "stepover"),
    ("Pass Extension", "pass_extension"),
    ("Stock Offset", "stock_offset"),
    ("Use Slot Clearing", "slot_clearing_on"),
    ("Slot Clearing Width", "slot_clearing"),
    ("Order by Area", "order_by_area"),
    ("Use Morphed Spiral Machining", "morphed_spiral"),
    ("Allow Stepover Cusps", "stepover_cusps"),
    ("Leads on All Finishing Passes", "leads_all_finishing"),
    ("Finishing Passes", "finishing_passes_on"),
    ("Maximum Stepover", "roughing_stepover"),
    ("Smoothing Deviation", "roughing_smoothing"),
    ("Number of Stepovers", "roughing_passes"),
    ("Maximum Roughing Stepdown", "step_down"),
    ("Finishing Stepdowns", "finishing_step_downs"),
    ("Finishing Stepdown", "finishing_step_down"),
    ("Wall Taper Angle (deg)", "wall_taper"),
    ("Approach Mode", "approach"),
    ("Finish Only at Final Depth", "finish_final_only"),
    ("Rough Final", "rough_final"),
    ("Use Even Stepdowns", "even_step_downs"),
    ("Order by Depth", "order_by_depth"),
    ("Order by Islands", "order_by_islands"),
    ("Stock On Islands", "stock_on_islands"),
    ("Order by Step", "order_by_step"),
    ("Use Thin Wall", "thin_wall"),
    ("Radial Stock to Leave", "stock_to_leave"),
    ("Axial Stock to Leave", "axial_stock"),
    ("Smoothing Tolerance", "smoothing"),
    ("Maximum Directional Change", "max_angle"),
    ("Reduced Feed Radius", "reduced_radius"),
    ("Reduced Feed Distance", "reduced_distance"),
    ("Reduced Feedrate", "reduced_feed"),
    ("Only Inner Corners", "inner_only"),
    ("High Feedrate Mode", "high_feed_mode"),
    ("Allow Rapid Retract", "allow_rapid_retract"),
    ("Safe Distance", "safe_distance"),
    ("Keep Tool Down", "keep_tool_down"),
    ("Maximum Stay-Down Distance", "stay_down_distance"),
    ("Extend Before Retract", "extend_before_retract"),
    ("Transition Type", "transition"),
    ("Lift Height", "lift_height"),
    ("Lead-In (Entry)", "lead_in"),
    ("Horizontal Lead-In Radius", "lead_radius"),
    ("Lead-In Sweep Angle", "lead_sweep"),
    ("Linear Lead-In Distance", "lead_length"),
    ("Perpendicular", "lead_perpendicular"),
    ("Vertical Lead-In Radius", "vertical_lead_radius"),
    ("Lead-Out (Exit)", "lead_out"),
    ("Same as Lead-In", "lead_out_same"),
    ("Lead-Out Radius", "lead_out_radius"),
    ("Linear Lead-Out Distance", "lead_out_length"),
    ("Ramp Type", "entry"),
    ("Ramping Angle (deg)", "ramp_angle"),
    ("Helix Radius", "helix_radius"),
];

/// The parameter of the row drawn with English `label`: its name in [`OP_PARAMS`], and for the
/// tool's feeds and speeds whose label carries a unit, by its start.
fn op_param(label: &str) -> Option<&'static str> {
    if let Some((_, p)) = OP_PARAMS.iter().find(|(l, _)| *l == label) {
        return Some(p);
    }
    let tr = |s: &str| solidcraft_ui_text::tr_label(s).to_string();
    [("Surface speed", "surface_speed"), ("Cutting feedrate", "feed"), ("Plunge feedrate", "plunge_feed")]
        .into_iter()
        .find(|(l, _)| label.starts_with(&tr(l)) || label.starts_with(l))
        .map(|(_, p)| p)
}

/// The field of `f` that parameter `param` is.
fn op_field<'a>(f: &'a mut OperationForm, param: &str) -> Option<crate::cam_field_menu::FieldRef<'a>> {
    use crate::cam_field_menu::FieldRef::{Choice, Flag, From, Text};
    let m = &mut f.more;
    let t = &mut f.tool;
    Some(match param {
        "tool_number" => Text(&mut t.number),
        "tool_name" => Text(&mut t.name),
        "tool_shape" => Choice(&mut t.shape),
        "tool_diameter" => Text(&mut t.diameter),
        "flute_length" => Text(&mut t.flute_length),
        "flutes" => Text(&mut t.flutes),
        "name" => Text(&mut f.name),
        "rpm" => Text(&mut t.rpm),
        "surface_speed" => Text(&mut t.surface_speed),
        "ramp_spindle_speed" => Text(&mut t.ramp_spindle),
        "feed" => Text(&mut t.feed),
        "feed_per_tooth" => Text(&mut t.feed_per_tooth),
        "lead_in_feed" => Text(&mut t.lead_in_feed),
        "lead_out_feed" => Text(&mut t.lead_out_feed),
        "transition_feed" => Text(&mut t.transition_feed),
        "ramp_feed" => Text(&mut t.ramp_feed),
        "tool_ramp_angle" => Text(&mut t.ramp_angle),
        "plunge_feed" => Text(&mut t.plunge_feed),
        "plunge_per_rev" => Text(&mut t.plunge_per_rev),
        "coolant" => Choice(&mut t.coolant),
        "clearance_height_from" => From(&mut f.clearance.from),
        "clearance_height_offset" => Text(&mut f.clearance.offset),
        "retract_height_from" => From(&mut f.retract.from),
        "retract_height_offset" => Text(&mut f.retract.offset),
        "feed_height_from" => From(&mut f.feed.from),
        "feed_height_offset" => Text(&mut f.feed.offset),
        "top_height_from" => From(&mut f.top.from),
        "top_height_offset" => Text(&mut f.top.offset),
        "bottom_height_from" => From(&mut f.bottom.from),
        "bottom_height_offset" => Text(&mut f.bottom.offset),
        "tolerance" => Text(&mut f.tolerance),
        "direction" => Choice(&mut f.direction),
        "compensation" => Choice(&mut f.compensation),
        "side" => Choice(&mut f.side),
        "min_cutting_radius" => Text(&mut m.min_cutting_radius),
        "finishing_smoothing" => Text(&mut m.finishing_smoothing),
        "finishing_passes_on" => Flag(&mut f.finishing_on),
        "finishing_passes" => Text(&mut f.finishing_count),
        "finishing_stepover" => Text(&mut f.finishing_stepover),
        "finish_feed" => Text(&mut f.finish_feed),
        "repeat_finishing" => Flag(&mut f.repeat_finishing),
        "finishing_overlap" => Text(&mut m.finishing_overlap),
        "lead_end_distance" => Text(&mut m.lead_end_distance),
        "outer_corner" => Choice(&mut m.outer_corner),
        "tangential_extension" => Text(&mut m.tangential_extension),
        "preserve_order" => Flag(&mut m.preserve_order),
        "both_ways" => Flag(&mut m.both_ways),
        "stepover" => Text(&mut f.stepover),
        "peck" => Choice(&mut f.peck),
        "pass_extension" => Text(&mut m.pass_extension),
        "stock_offset" => Text(&mut m.stock_offset),
        "slot_clearing_on" => Flag(&mut m.slot_clearing_on),
        "slot_clearing" => Text(&mut m.slot_clearing),
        "order_by_area" => Flag(&mut m.order_by_area),
        "morphed_spiral" => Flag(&mut m.morphed_spiral),
        "stepover_cusps" => Flag(&mut m.stepover_cusps),
        "leads_all_finishing" => Flag(&mut m.leads_all_finishing),
        "roughing_stepover" => Text(&mut f.roughing_stepover),
        "roughing_smoothing" => Text(&mut m.roughing_smoothing),
        "roughing_passes" => Text(&mut f.roughing_count),
        "step_down" => Text(&mut f.step_down),
        "finishing_step_downs" => Text(&mut m.finishing_step_downs),
        "finishing_step_down" => Text(&mut f.finishing_step_down),
        "wall_taper" => Text(&mut m.wall_taper),
        "approach" => Choice(&mut m.approach),
        "finish_final_only" => Flag(&mut m.finish_final_only),
        "rough_final" => Flag(&mut m.rough_final),
        "even_step_downs" => Flag(&mut m.even_step_downs),
        "order_by_depth" => Flag(&mut m.order_by_depth),
        "order_by_islands" => Flag(&mut m.order_by_islands),
        "stock_on_islands" => Text(&mut m.stock_on_islands),
        "order_by_step" => Flag(&mut m.order_by_step),
        "thin_wall" => Flag(&mut m.thin_wall),
        "stock_to_leave" => Text(&mut f.stock_to_leave),
        "axial_stock" => Text(&mut m.axial_stock),
        "smoothing" => Text(&mut m.smoothing_tolerance),
        "max_angle" => Text(&mut m.max_angle),
        "reduced_radius" => Text(&mut m.reduced_radius),
        "reduced_distance" => Text(&mut m.reduced_distance),
        "reduced_feed" => Text(&mut m.reduced_feed),
        "inner_only" => Flag(&mut m.inner_only),
        "high_feed_mode" => Choice(&mut f.high_feed),
        "allow_rapid_retract" => Flag(&mut f.allow_rapid_retract),
        "safe_distance" => Text(&mut f.safe_distance),
        "keep_tool_down" => Flag(&mut f.keep_tool_down),
        "stay_down_distance" => Text(&mut f.stay_down_distance),
        "extend_before_retract" => Flag(&mut f.extend_before_retract),
        "transition" => Choice(&mut f.transition),
        "lift_height" => Text(&mut f.lift_height),
        "lead_in" => Flag(&mut f.lead_in),
        "lead_radius" => Text(&mut f.lead_radius),
        "lead_sweep" => Text(&mut f.lead_sweep),
        "lead_length" => Text(&mut f.lead_length),
        "lead_perpendicular" => Flag(&mut f.lead_perpendicular),
        "vertical_lead_radius" => Text(&mut f.vertical_radius),
        "lead_out" => Flag(&mut f.lead_out_on),
        "lead_out_same" => Flag(&mut f.lead_out_same),
        "lead_out_radius" => Text(&mut f.lead_out_radius),
        "lead_out_length" => Text(&mut f.lead_out_length),
        "entry" => Choice(&mut f.entry),
        "ramp_angle" => Text(&mut f.ramp_angle),
        "helix_radius" => Text(&mut f.helix_radius),
        _ => return None,
    })
}

/// The field of a form that a parameter is.
pub(crate) type FieldOf<F> = for<'a> fn(&'a mut F, &str) -> Option<crate::cam_field_menu::FieldRef<'a>>;

/// The rows with no ⋮ menu, as Fusion's: the Tool section's and Name. Their user defaults still
/// come from [`OP_PARAMS`].
const NO_MENU: &[&str] = &["Tool Number", "Tool Name", "Type", "Tool Diameter", "Flute Length", "Flutes", "Name"];

/// [`op_param`] for the rows that have a ⋮ menu.
fn op_menu_param(label: &str) -> Option<&'static str> {
    if NO_MENU.contains(&label) { None } else { op_param(label) }
}

/// The ⋮ menus' work after an operation's rows (see [`run_field_menus`]).
fn field_menus(app: &SolveApp, ui: &mut egui::Ui, f: &mut OperationForm) {
    let op = f.op;
    run_field_menus(app, ui, op.kind_id(), f, op_menu_param, op_field, || operation_form(app, op, None), |f| &mut f.expression);
}

/// The ⋮ menus' work after the rows: a user default saved or put back, the system default put
/// back (from `fresh`, a new form), the expression editor opened, or the parameter's name copied.
/// User defaults are kept for each `kind` (an operation's, or "setup").
pub(crate) fn run_field_menus<F>(
    app: &SolveApp,
    ui: &mut egui::Ui,
    kind: &str,
    f: &mut F,
    param: fn(&str) -> Option<&'static str>,
    field: FieldOf<F>,
    fresh: impl Fn() -> F,
    expression: fn(&mut F) -> &mut Option<(String, String)>,
) {
    use crate::cam_field_menu::Action;
    let mut asked: Vec<(String, &'static str, Action)> = Vec::new();
    crate::cam_field_menu::finish(ui, param, |label, p, action| asked.push((label.to_string(), p, action)));
    for (label, p, action) in asked {
        match action {
            Action::SaveUser => {
                if let Some(v) = field(f, p).map(|r| r.get()) {
                    crate::cam_field_menu::save_user_default(ui.ctx(), kind, p, v);
                }
            }
            Action::ResetUser => {
                if let (Some(v), Some(mut r)) = (crate::cam_field_menu::user_default(ui.ctx(), kind, p), field(f, p)) {
                    r.set(&v);
                }
            }
            Action::ResetSystem => {
                let mut new = fresh();
                if let (Some(v), Some(mut r)) = (field(&mut new, p).map(|r| r.get()), field(f, p)) {
                    r.set(&v);
                }
            }
            Action::Expression => {
                if let Some(v) = field(f, p).map(|r| r.get()) {
                    *expression(f) = Some((label, v));
                }
            }
            Action::CopyName => ui.ctx().copy_text(p.to_string()),
        }
    }
    // Edit Expression: the field's text in a box of its own, put back on Enter or OK.
    if let Some((label, mut text)) = expression(f).take() {
        let title = format!("{}: {}", app.tr_label("Edit Expression"), app.tr_label(&label));
        let mut keep = true;
        crate::ui_kit::section(ui, "cam_op_expression", &title, true, |ui| {
            let enter = crate::ui_kit::text_row(ui, "Expression", &mut text, "").0;
            ui.horizontal(|ui| {
                let ok = crate::ui_kit::button(ui, app.tr_label("OK"), crate::ui_kit::Button::Primary).clicked();
                if ok || enter {
                    if let Some(mut r) = param(&label).and_then(|p| field(f, p)) {
                        r.set(text.trim());
                    }
                    keep = false;
                }
                if crate::ui_kit::button(ui, app.tr_label("Cancel"), crate::ui_kit::Button::Enabled(true)).clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            *expression(f) = Some((label, text));
        }
    }
}

/// Each setup field the ⋮ menu offers, by the English label its row is drawn with, and the
/// parameter it sets.
const SETUP_PARAMS: &[(&str, &str)] = &[
    ("Name", "name"),
    ("Machine", "machine"),
    ("Operation Type", "operation_type"),
    ("Orientation", "wcs_orientation"),
    ("Flip X Axis", "wcs_flip_x"),
    ("Flip Y Axis", "wcs_flip_y"),
    ("Flip Z Axis", "wcs_flip_z"),
    ("Origin", "wcs_origin"),
    ("Box Face", "wcs_box_face"),
    ("Stock Point", "wcs_stock_point"),
    ("Radial Clearance", "fixture_radial_clearance"),
    ("Axial Clearance", "fixture_axial_clearance"),
    ("Mode", "stock_mode"),
    ("Stock Offset Mode", "stock_offset_mode"),
    ("Stock Side Offset", "stock_side_offset"),
    ("Stock Top Offset", "stock_top_offset"),
    ("Stock Bottom Offset", "stock_bottom_offset"),
    ("Radial Stock Offset", "stock_radial_offset"),
    ("Frontside Stock Offset", "stock_frontside_offset"),
    ("Backside Stock Offset", "stock_backside_offset"),
    ("Round Up to Nearest", "stock_round_up"),
    ("Ground Stock at Model Origin", "stock_ground"),
    ("Stock Material", "stock_material"),
    ("Program Name/Number", "program_name"),
    ("Program Comment", "program_comment"),
    ("Program Units", "program_units"),
    ("WCS Offset", "wcs_offset"),
    ("Multiple WCS Offsets", "multiple_wcs_offsets"),
    ("Number of WCS Offsets", "wcs_offset_count"),
    ("Order", "wcs_offset_order"),
];

fn setup_param(label: &str) -> Option<&'static str> {
    SETUP_PARAMS.iter().find(|(l, _)| *l == label).map(|(_, p)| *p)
}

/// The field of `f` that setup parameter `param` is.
fn setup_field<'a>(f: &'a mut SetupForm, param: &str) -> Option<crate::cam_field_menu::FieldRef<'a>> {
    use crate::cam_field_menu::FieldRef::{Choice, Flag, Text};
    // Which flip is which follows the orientation: Z and X, Z and Y, or X and Y.
    let (first, second) = match f.wcs() {
        WcsMode::ZX => ("wcs_flip_z", "wcs_flip_x"),
        WcsMode::ZY => ("wcs_flip_z", "wcs_flip_y"),
        WcsMode::XY => ("wcs_flip_x", "wcs_flip_y"),
        WcsMode::Model | WcsMode::CoordinateSystem => ("", ""),
    };
    Some(match param {
        "name" => Text(&mut f.name),
        "machine" => Choice(&mut f.dialect),
        "operation_type" => Choice(&mut f.operation_type),
        "wcs_orientation" => Choice(&mut f.wcs_mode),
        p if p == first => Flag(&mut f.flip_first),
        p if p == second => Flag(&mut f.flip_second),
        "wcs_origin" => Choice(&mut f.origin_on),
        "wcs_box_face" => Choice(&mut f.origin_level),
        "wcs_stock_point" => Choice(&mut f.origin_point),
        "fixture_radial_clearance" => Text(&mut f.fixture_radial),
        "fixture_axial_clearance" => Text(&mut f.fixture_axial),
        "stock_mode" => Choice(&mut f.stock_mode),
        "stock_offset_mode" => Choice(&mut f.offset_mode),
        "stock_side_offset" | "stock_radial_offset" => Text(&mut f.stock_side),
        "stock_top_offset" | "stock_frontside_offset" => Text(&mut f.stock_top),
        "stock_bottom_offset" | "stock_backside_offset" => Text(&mut f.stock_bottom),
        "stock_round_up" => Text(&mut f.round_up),
        "stock_ground" => Flag(&mut f.ground),
        "stock_material" => Choice(&mut f.material),
        "program_name" => Text(&mut f.program),
        "program_comment" => Text(&mut f.comment),
        "program_units" => Choice(&mut f.units),
        "wcs_offset" => Text(&mut f.work_offset),
        "multiple_wcs_offsets" => Flag(&mut f.multiple_offsets),
        "wcs_offset_count" => Text(&mut f.work_offsets),
        "wcs_offset_order" => Choice(&mut f.offset_order),
        _ => return None,
    })
}

/// A new setup's fields filled from the user defaults saved with the ⋮ menus.
fn apply_setup_defaults(ctx: &egui::Context, f: &mut SetupForm) {
    for (_, param) in SETUP_PARAMS {
        if let (Some(v), Some(mut r)) = (crate::cam_field_menu::user_default(ctx, "setup", param), setup_field(f, param)) {
            r.set(&v);
        }
    }
}

/// A new operation's fields filled from the user defaults saved with the ⋮ menus.
fn apply_user_defaults(ctx: &egui::Context, f: &mut OperationForm) {
    let kind = f.op.kind_id();
    for (_, param) in OP_PARAMS {
        if let (Some(v), Some(mut r)) = (crate::cam_field_menu::user_default(ctx, kind, param), op_field(f, param)) {
            r.set(&v);
        }
    }
    for param in ["surface_speed", "feed", "plunge_feed"] {
        if let (Some(v), Some(mut r)) = (crate::cam_field_menu::user_default(ctx, kind, param), op_field(f, param)) {
            r.set(&v);
        }
    }
}

/// Fusion's Passes tab beyond the fields above, as typed.
#[derive(Clone, Debug, Default)]
pub struct MorePasses {
    pub min_cutting_radius: String,
    pub finishing_smoothing: String,
    pub finishing_overlap: String,
    pub lead_end_distance: String,
    pub outer_corner: usize,
    pub tangential_extension: String,
    pub preserve_order: bool,
    pub both_ways: bool,
    pub roughing_smoothing: String,
    pub finishing_step_downs: String,
    pub wall_taper: String,
    pub approach: usize,
    pub finish_final_only: bool,
    pub rough_final: bool,
    pub even_step_downs: bool,
    pub order_by_depth: bool,
    pub order_by_islands: bool,
    pub stock_on_islands: String,
    pub order_by_step: bool,
    pub thin_wall: bool,
    pub stock_to_leave: bool,
    pub axial_stock: String,
    pub smoothing: bool,
    pub smoothing_tolerance: String,
    pub feed_optimization: bool,
    pub max_angle: String,
    pub reduced_radius: String,
    pub reduced_distance: String,
    pub reduced_feed: String,
    pub inner_only: bool,
    /// Face's Pass Direction (degrees), Pass Extension and Stock Offset.
    pub pass_direction: String,
    pub pass_extension: String,
    pub stock_offset: String,
    /// 2D Adaptive's Use Slot Clearing and its width.
    pub slot_clearing_on: bool,
    pub slot_clearing: String,
    pub order_by_area: bool,
    pub morphed_spiral: bool,
    pub stepover_cusps: bool,
    pub leads_all_finishing: bool,
}

const COMPENSATIONS: [(&str, &str); 5] =
    [("in_computer", "In computer"), ("in_control", "In control"), ("wear", "Wear"), ("inverse_wear", "Inverse wear"), ("off", "Off")];
const CORNERS: [(&str, &str); 3] = [("roll", "Roll around corner"), ("sharp", "Keep sharp corner"), ("sharp_loop", "Keep sharp corner with loop")];
const APPROACHES: [(&str, &str); 2] = [("along_wall", "Along wall"), ("perpendicular", "Perpendicular")];
/// Drill's cycles in Fusion's order, each by the index the form keeps (0 one plunge, 1 peck, 2
/// a dwell at the bottom, 3 tapping, 4 boring, 5 chip breaking) and named for what it does.
const DRILL_CYCLES: [(usize, &str); 6] = [
    (0, "Drilling, rapid out"),
    (2, "Counterboring, dwell then rapid out"),
    (5, "Chip breaking, short retracts"),
    (1, "Deep drilling, full retracts"),
    (3, "Tapping"),
    (4, "Reaming, feed out"),
];

/// `finishing`: a finishing step down is set, so a count left unset (a design from before it
/// was kept) is one finishing depth.
fn more_passes_form(
    app: &SolveApp,
    m: &solidcraft_engine::doc::cam::CamMorePasses,
    tool_d: f64,
    stock_to_leave: f64,
    feed: f64,
    finishing: bool,
) -> MorePasses {
    use solidcraft_engine::doc::cam::{ApproachMode, CornerMode};
    let len = |v: Option<f64>, d: f64| shown_len(app, v.unwrap_or(d));
    let f = m.feed_optimization;
    MorePasses {
        min_cutting_radius: len(m.min_cutting_radius, 0.0),
        finishing_smoothing: len(m.finishing_smoothing, 0.0),
        finishing_overlap: len(m.finishing_overlap, 0.0),
        lead_end_distance: len(m.lead_end_distance, 0.0),
        outer_corner: match m.outer_corner {
            CornerMode::Roll => 0,
            CornerMode::Sharp => 1,
            CornerMode::SharpLoop => 2,
        },
        tangential_extension: len(m.tangential_extension, 0.0),
        preserve_order: m.preserve_order,
        both_ways: m.both_ways,
        roughing_smoothing: len(m.roughing_smoothing, 0.1),
        finishing_step_downs: m.finishing_step_downs.unwrap_or(u32::from(finishing)).to_string(),
        wall_taper: format!("{}", m.wall_taper.unwrap_or(0.0)),
        approach: usize::from(m.approach == ApproachMode::Perpendicular),
        finish_final_only: m.finish_final_only,
        rough_final: !m.no_rough_final,
        even_step_downs: !m.uneven_step_downs,
        order_by_depth: m.order_by_depth,
        order_by_islands: !m.no_order_by_islands,
        stock_on_islands: len(m.stock_on_islands, 0.0),
        order_by_step: m.order_by_step,
        thin_wall: m.thin_wall,
        stock_to_leave: stock_to_leave > 0.0 || m.axial_stock.is_some(),
        axial_stock: len(m.axial_stock, 0.0),
        smoothing: m.smoothing.is_some(),
        smoothing_tolerance: len(m.smoothing, 0.01),
        feed_optimization: f.is_some(),
        max_angle: format!("{}", f.map_or(25.0, |f| f.max_angle)),
        reduced_radius: len(f.map(|f| f.radius), tool_d / 4.0),
        reduced_distance: len(f.map(|f| f.distance), tool_d),
        reduced_feed: shown_feed(app, f.map_or(feed / 4.0, |f| f.feed)),
        inner_only: f.is_none_or(|f| f.inner_only),
        pass_direction: format!("{}", m.pass_direction.unwrap_or(0.0)),
        pass_extension: len(m.pass_extension, 0.0),
        stock_offset: len(m.stock_offset, 0.0),
        slot_clearing_on: m.slot_clearing.is_some(),
        slot_clearing: len(m.slot_clearing, tool_d),
        order_by_area: m.order_by_area,
        morphed_spiral: m.morphed_spiral,
        stepover_cusps: m.stepover_cusps,
        leads_all_finishing: m.leads_all_finishing,
    }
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
    /// The tabs an operation shows: Fusion's five (a 3D operation's Geometry tab holds its
    /// machining boundary and rest machining), Drill's four.
    pub fn of(op: Op) -> &'static [OpTab] {
        match op {
            // Fusion's Drill has no Linking tab: its Cycle (Passes) is last.
            Op::Drill => &[OpTab::Tool, OpTab::Geometry, OpTab::Heights, OpTab::Passes],
            _ => &[OpTab::Tool, OpTab::Geometry, OpTab::Heights, OpTab::Passes, OpTab::Linking],
        }
    }
    /// The tab's name for `op`: Drill's Passes tab is its Cycle, as Fusion's.
    fn label_for(self, op: Op) -> &'static str {
        match (self, op) {
            (OpTab::Passes, Op::Drill) => "Cycle",
            _ => self.label(),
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
            OpTab::Tool => "cam_form_mill",
            OpTab::Geometry => "cam_2d_contour",
            OpTab::Heights => "cam_horizontal",
            OpTab::Passes => "cam_2d_pocket",
            OpTab::Linking => "cam_leads_links",
        }
    }
}

impl OperationForm {
    /// A click on the chain's arrow in the view, as Fusion's: a contour cuts on the other side
    /// (outside and inside; on the line it runs the other way), anything else runs the other way.
    pub fn flip_chain_arrow(&mut self) {
        if self.op == Op::Contour && self.side < 2 {
            self.side = 1 - self.side;
        } else {
            self.direction = 1 - self.direction.min(1);
        }
    }

    fn shown(&self) -> OpTab {
        OpTab::of(self.op).get(self.tab).copied().unwrap_or(OpTab::Tool)
    }
}

/// The stock modes' names, in [`StockMode::ALL`]'s order.
fn stock_mode_label(m: StockMode) -> &'static str {
    match m {
        StockMode::FixedBox => "Fixed size box",
        StockMode::RelativeBox => "Relative size box",
        StockMode::Cylinder => "Fixed size cylinder",
        StockMode::RelativeCylinder => "Relative size cylinder",
        StockMode::Tube => "Fixed size tube",
        StockMode::RelativeTube => "Relative size tube",
        StockMode::FromSolid => "From solid",
        StockMode::FromBoundingSolid => "From bounding solid",
        StockMode::FromPrecedingSetup => "From preceding setup",
    }
}

fn wcs_label(m: WcsMode) -> &'static str {
    match m {
        WcsMode::Model => "Model orientation",
        WcsMode::ZX => "Z axis/plane & X axis",
        WcsMode::ZY => "Z axis/plane & Y axis",
        WcsMode::XY => "X & Y axes",
        WcsMode::CoordinateSystem => "Coordinate system",
    }
}

const OFFSET_MODES: &[(&str, StockOffsetMode)] = &[
    ("Add stock to sides and top-bottom", StockOffsetMode::SidesAndTopBottom),
    ("Add stock to top-bottom only", StockOffsetMode::TopBottom),
    ("No additional stock", StockOffsetMode::None),
];

/// Common stock materials; a design's own stays on the list too.
const MATERIALS: &[&str] =
    &["Hardwood", "Softwood", "Plywood", "MDF", "Aluminium", "Brass", "Mild steel", "Stainless steel", "Acrylic", "HDPE", "Foam"];

/// Where on a box's top or bottom, from front left to back right.
pub(crate) const BOX_POINTS: &[&str] = &[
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

const ORIGIN_ON: &[(&str, OriginOn)] = &[
    ("Model origin", OriginOn::ModelOrigin),
    ("Selected point", OriginOn::Point),
    ("Model box point", OriginOn::Model),
    ("Stock box point", OriginOn::Stock),
];

/// What each height can be measured from, as Fusion's Heights tab lists them.
fn height_label(from: HeightFrom) -> &'static str {
    match from {
        HeightFrom::StockTop => "Stock top",
        HeightFrom::StockBottom => "Stock bottom",
        HeightFrom::ModelTop => "Model top",
        HeightFrom::ModelBottom => "Model bottom",
        HeightFrom::Sketch => "Selected contour(s)",
        HeightFrom::Origin => "Origin (Z0)",
        HeightFrom::ClearanceHeight => "Clearance height",
        HeightFrom::Retract => "Retract height",
        HeightFrom::FeedHeight => "Feed height",
        HeightFrom::TopHeight => "Top height",
        HeightFrom::BottomHeight => "Bottom height",
        HeightFrom::FixtureTop => "Fixture top",
        HeightFrom::FixtureBottom => "Fixture bottom",
        HeightFrom::HoleTop => "Hole top",
        HeightFrom::HoleBottom => "Hole bottom",
        HeightFrom::Disabled => "Disabled",
    }
}

/// The choices of one height, as Fusion's: the operation's other heights first (the feed height
/// may also be disabled), then the model, stock and fixtures, the selected contours and the
/// origin; a face cuts no contour to measure from.
fn height_choices(which: &str, op: Op) -> Vec<HeightFrom> {
    use HeightFrom as H;
    let mut v = match which {
        "clearance" => vec![H::Retract, H::FeedHeight, H::TopHeight, H::BottomHeight],
        "retract" => vec![H::ClearanceHeight, H::FeedHeight, H::TopHeight, H::BottomHeight],
        "feed" => vec![H::ClearanceHeight, H::Retract, H::Disabled, H::TopHeight, H::BottomHeight],
        "top" => vec![H::ClearanceHeight, H::Retract, H::FeedHeight, H::BottomHeight],
        _ => vec![H::ClearanceHeight, H::Retract, H::FeedHeight, H::TopHeight],
    };
    v.extend([H::ModelTop, H::ModelBottom, H::StockTop, H::StockBottom, H::FixtureTop, H::FixtureBottom, H::Sketch, H::Origin]);
    if op == Op::Face {
        v.retain(|h| *h != H::Sketch);
    }
    if op.at_circles() {
        v.extend([H::HoleTop, H::HoleBottom]);
    }
    v
}

/// Whether an operation's Heights tab has the feed height (Fusion's 2D Adaptive, Bore,
/// Circular and the 3D operations have none: they feed down from the retract height).
pub fn shows_feed(op: Op) -> bool {
    !matches!(op, Op::Adaptive | Op::Bore | Op::Circular | Op::Thread | Op::Surface(_))
}

/// Whether an operation's Heights tab has the top and bottom heights (Fusion's Trace has
/// only the clearance, retract and feed heights).
pub fn shows_top_bottom(op: Op) -> bool {
    op != Op::Trace
}

/// A new operation's feed, top and bottom heights, as Fusion starts each kind: `step` is 5 mm
/// (0.2 in in an inch design), `tenth` a tenth of it; `depth` the operation's depth.
fn fusion_heights(op: Op, step: f64, tenth: f64, depth: Option<f64>) -> [Height; 3] {
    use HeightFrom as H;
    let h = |from: HeightFrom, offset: f64| Height { from, offset };
    let feed = if shows_feed(op) { h(H::TopHeight, step) } else { h(H::Disabled, 0.0) };
    match op {
        Op::Face => [feed, h(H::StockTop, 0.0), h(H::ModelTop, 0.0)],
        Op::Contour | Op::Pocket | Op::Adaptive | Op::Slot | Op::Chamfer => [feed, h(H::StockTop, 0.0), h(H::Sketch, 0.0)],
        Op::Trace => [h(H::ModelTop, step), h(H::StockTop, 0.0), h(H::StockTop, -depth.unwrap_or(1.0))],
        Op::Bore | Op::Circular | Op::Thread => [feed, h(H::HoleTop, 0.0), h(H::HoleBottom, 0.0)],
        // Fusion's bottom is the top height: the V-bit's depth is said under it.
        Op::Engrave => [feed, h(H::Sketch, 0.0), h(H::TopHeight, -depth.unwrap_or(0.5))],
        Op::Drill => [feed, h(H::StockTop, 0.0), h(H::StockTop, -depth.unwrap_or(3.0))],
        Op::Surface(Surface3dMethod::Pocket | Surface3dMethod::Adaptive) => [feed, h(H::StockTop, tenth), h(H::ModelBottom, tenth)],
        Op::Surface(_) => [feed, h(H::StockTop, 0.0), h(H::ModelBottom, 0.0)],
    }
}

fn mm(app: &SolveApp, text: &str) -> Option<f64> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
}

pub fn start(app: &SolveApp, id: &str) -> Option<(Kind, Vec<SelInput>)> {
    if id.starts_with("cam.turning.") {
        return crate::dialogs_turning::start(app, id);
    }
    match id {
        "cam.setup.new" => return Some((Kind::Cam(Cam::Setup(Box::new(setup_form(app, None)))), setup_inputs(app, None))),
        "cam.tools" => return Some((Kind::Cam(Cam::Library(Box::default())), Vec::new())),
        "cam.pattern.new" => return Some((Kind::Cam(Cam::Pattern(Box::new(crate::dialogs_cam_items::pattern_form(app)))), Vec::new())),
        "cam.manual_nc" => return Some((Kind::Cam(Cam::Manual(Box::new(crate::dialogs_cam_items::manual_form(app)))), Vec::new())),
        "cam.cutting.setup" | "cam.cutting.profile" => return crate::dialogs_cutting::start(app, id),
        _ => {}
    }
    let op = match id {
        "cam.2d.face" => Op::Face,
        "cam.2d.contour" => Op::Contour,
        "cam.2d.pocket" => Op::Pocket,
        "cam.2d.adaptive" => Op::Adaptive,
        "cam.drill" => Op::Drill,
        other => *Op::ALL.iter().find(|o| o.command() == other)?,
    };
    Some((Kind::Cam(Cam::Operation(Box::new(operation_form(app, op, None)))), inputs(app, op, None)))
}

/// An operation's picks: its own, then its Tool Orientation group's.
fn inputs(app: &SolveApp, op: Op, existing: Option<&CamOperation>) -> Vec<SelInput> {
    let mut out = own_inputs(op);
    out.extend(crate::dialogs_cam_orientation::inputs(app, existing.and_then(|o| o.tool_orientation.as_ref())));
    out
}

/// Where an operation's Tool Orientation picks start: after its own.
pub(crate) fn orientation_picks(op: Op) -> usize {
    own_inputs(op).len()
}

/// Whether an operation dialog's pick `index` is one a finished pick does not move on to: only
/// the Tool Orientation's second axis follows its first.
pub(crate) fn skips_pick(d: &Dialog, index: usize) -> bool {
    match &d.kind {
        Kind::Cam(Cam::Operation(f)) => crate::dialogs_cam_orientation::skips(orientation_picks(f.op), index),
        _ => false,
    }
}

fn own_inputs(op: Op) -> Vec<SelInput> {
    let positions = || {
        [
            SelInput::new("ui.cam.predrill_positions", VERTICES | POINTS | POINTS_ON_MODEL, true),
            SelInput::new("ui.cam.lead_in_positions", VERTICES | POINTS | POINTS_ON_MODEL, true),
            SelInput::new("ui.cam.exit_positions", VERTICES | POINTS | POINTS_ON_MODEL, true),
        ]
    };
    match op {
        Op::Surface(_) => Vec::new(),
        // Fusion's Stock Contours: where the material to face is.
        Op::Face => vec![SelInput::new("ui.cam.stock_selections", PROFILES | EDGES | FACES, true)],
        op if op.at_circles() => vec![SelInput::new("ui.cam.circles", PROFILES, true)],
        // Fusion's name for each operation's picks.
        op => {
            let label = match op {
                Op::Pocket | Op::Adaptive | Op::Slot => "ui.cam.pocket_selections",
                Op::Trace => "ui.cam.curve_selections",
                _ => "ui.cam.contour_selection",
            };
            std::iter::once(SelInput::new(label, PROFILES | EDGES | FACES, true)).chain(positions()).collect()
        }
    }
}

/// A vertex pick from saved coordinates: Vec3 reads as `[x, y, z]`.
fn vertex(body: &str, p: [f64; 3]) -> Option<Sel> {
    serde_json::from_value(json!({ "type": "vertex", "body": body, "point": p })).ok()
}

/// A saved axis pick as the pick it stands for.
pub(crate) fn axis_sel(app: &SolveApp, g: &GeoRef) -> Option<Sel> {
    match g {
        GeoRef::World { axis } => Some(Sel::Axis { name: axis.to_ascii_uppercase(), feature: None }),
        GeoRef::Axis { feature } => {
            crate::dialogs::axis_reference_pick(&app.session, &solidcraft_engine::doc::AxisRef::Construction { feature: *feature }, None)
        }
        _ => crate::dialogs::model_axis_sel(&app.session, g),
    }
}

/// An older design's model axes as a Z and X axis pick: the world axis each runs along, and
/// whether it runs the other way.
fn legacy_axis(a: AxisDir) -> (Sel, bool) {
    let (name, flip) = match a {
        AxisDir::PlusX => ("X", false),
        AxisDir::MinusX => ("X", true),
        AxisDir::PlusY => ("Y", false),
        AxisDir::MinusY => ("Y", true),
        AxisDir::PlusZ => ("Z", false),
        AxisDir::MinusZ => ("Z", true),
    };
    (Sel::Axis { name: name.into(), feature: None }, flip)
}

fn setup_inputs(app: &SolveApp, setup: Option<&CamSetup>) -> Vec<SelInput> {
    let mut model = SelInput::new("ui.cam.model", BODIES, true);
    let mut origin = SelInput::new("ui.cam.origin_point", VERTICES | ORIGIN | EDGES | FACES, false);
    let mut stock = SelInput::new("ui.cam.stock_body", BODIES, false);
    let mut axes: Vec<SelInput> = ["ui.cam.z_axis", "ui.cam.x_axis", "ui.cam.z_axis", "ui.cam.y_axis", "ui.cam.x_axis", "ui.cam.y_axis"]
        .into_iter()
        .map(|label| SelInput::new(label, AXIS_PICKS, false))
        .collect();
    let mut csys = SelInput::new("ui.cam.coordinate_system", OCCURRENCES | ORIGIN, false);
    let mut stock_axis = SelInput::new("ui.cam.stock_axis", AXIS_PICKS, false);
    let mut fixtures = SelInput::new("ui.cam.fixture", BODIES, true);
    // As Fusion's New Setup: the model starts as the bodies shown, picked.
    if setup.is_none()
        && let Ok(st) = app.session.world_state()
    {
        model.items = st.bodies.iter().filter(|b| app.session.body_visible(&b.name)).map(|b| Sel::Body { name: b.name.clone() }).collect();
    }
    if let Some(s) = setup {
        model.items = s.bodies.iter().map(|name| Sel::Body { name: name.clone() }).collect();
        origin.items = match &s.origin_pick {
            Some(GeoRef::Vertex { at, .. }) => vertex("", [at.x, at.y, at.z]),
            Some(g) => crate::dialogs::model_axis_sel(&app.session, g),
            None => s.origin_point.as_ref().and_then(|p| vertex(&p.body, p.point)),
        }
        .into_iter()
        .collect();
        if !s.stock.body.is_empty() {
            stock.items = vec![Sel::Body { name: s.stock.body.clone() }];
        }
        match &s.wcs {
            Some(w) => {
                if let Some(first) = wcs_picks(w.mode) {
                    for (k, g) in [&w.first, &w.second].into_iter().enumerate() {
                        if let (Some(input), Some(sel)) = (axes.get_mut(first - PICK_WCS + k), g.as_ref().and_then(|g| axis_sel(app, g))) {
                            input.items = vec![sel];
                        }
                    }
                }
                if w.mode == WcsMode::CoordinateSystem {
                    csys.items = vec![if w.placement.is_empty() {
                        Sel::Vertex { body: String::new(), point: Default::default() }
                    } else {
                        Sel::Occurrence { path: w.placement.clone() }
                    }];
                }
            }
            None if !s.orientation.is_default() => {
                axes[0].items = vec![legacy_axis(s.orientation.z).0];
                axes[1].items = vec![legacy_axis(s.orientation.x).0];
            }
            None => {}
        }
        stock_axis.items = s.stock.axis.as_ref().and_then(|g| axis_sel(app, g)).into_iter().collect();
        fixtures.items = s.fixtures.iter().map(|name| Sel::Body { name: name.clone() }).collect();
    }
    let mut out = vec![model, origin, stock];
    out.append(&mut axes);
    out.extend([csys, stock_axis, fixtures]);
    out
}

/// The pick fields shown above an operation's rows: its geometry (the Linking tab's positions
/// are drawn in their own section, see `rows`).
pub fn shown_picks(c: &Cam, _count: usize) -> Vec<std::ops::Range<usize>> {
    match c {
        // The setup's picks are drawn among its sections (see `setup_tab_rows`).
        Cam::Setup(_) => Vec::new(),
        // An operation's are drawn in its Geometry tab's section.
        Cam::Operation(_) => Vec::new(),
        Cam::Library(_) | Cam::Pattern(_) | Cam::Manual(_) | Cam::Turning(_) | Cam::Cutting(_) => Vec::new(),
    }
}

fn optional(app: &SolveApp, v: Option<f64>) -> String {
    v.map(|v| shown_len(app, v)).unwrap_or_default()
}

fn setup_form(app: &SolveApp, setup: Option<&CamSetup>) -> SetupForm {
    let default = CamSetup::new(0, format!("Setup{}", app.session.doc.cam.setups.len() + 1));
    let s = setup.unwrap_or(&default);
    let dialects = solidcraft_engine::cam::dialects();
    let point = StockPoint::ALL.iter().position(|p| *p == s.origin).unwrap_or(0);
    let size = s.stock.size.unwrap_or([0.0; 3]);
    // An older design's turned model axes show as Z and X picks on the world axes.
    let (wcs_mode, flip_first, flip_second) = match &s.wcs {
        Some(w) => (w.mode, w.flip_first, w.flip_second),
        None if !s.orientation.is_default() => (WcsMode::ZX, legacy_axis(s.orientation.z).1, legacy_axis(s.orientation.x).1),
        None => (WcsMode::Model, false, false),
    };
    // A cylinder or tube fitted round the model is a relative one.
    let mode = match s.stock.mode {
        StockMode::Cylinder if s.stock.diameter.is_none() => StockMode::RelativeCylinder,
        StockMode::Tube if s.stock.diameter.is_none() => StockMode::RelativeTube,
        m => m,
    };
    let position = s.stock.position.unwrap_or([StockPosition::Centre, StockPosition::Centre, StockPosition::High(s.stock.top)]);
    let inch_new = setup.is_none() && app.session.doc.units == "in";
    let mut materials: Vec<String> = std::iter::once(String::new()).chain(MATERIALS.iter().map(|m| m.to_string())).collect();
    if !materials.contains(&s.stock.material) {
        materials.push(s.stock.material.clone());
    }
    SetupForm {
        tab: 0,
        name: s.name.clone(),
        dialect: dialects.iter().position(|d| d.id() == s.dialect).unwrap_or(0),
        wcs_mode: WcsMode::ALL.iter().position(|m| *m == wcs_mode).unwrap_or(0),
        flip_first,
        flip_second,
        orientation: Orientation::default(),
        origin_on: ORIGIN_ON.iter().position(|o| o.1 == s.origin_on).unwrap_or(3),
        origin_level: point / 9,
        origin_point: point % 9,
        fixture_radial: shown_len(app, s.fixture_radial),
        fixture_axial: shown_len(app, s.fixture_axial),
        stock_mode: StockMode::ALL.iter().position(|m| *m == mode).unwrap_or(1),
        offset_mode: OFFSET_MODES.iter().position(|m| m.1 == s.stock.offset_mode).unwrap_or(0),
        // A new inch design's offsets are Fusion's 0.04 in, not 1 mm in inches (0.0394 in).
        stock_side: shown_len(app, if inch_new { 1.016 } else { s.stock.side }),
        stock_top: shown_len(app, if inch_new { 1.016 } else { s.stock.top }),
        stock_bottom: shown_len(app, s.stock.bottom),
        stock_size: if s.stock.size.is_some() { size.map(|v| shown_len(app, v)) } else { Default::default() },
        position: position.map(|p| match p {
            StockPosition::Centre => 0,
            StockPosition::Low(_) => 1,
            StockPosition::High(_) => 2,
        }),
        position_offset: position.map(|p| match p {
            StockPosition::Centre => shown_len(app, 0.0),
            StockPosition::Low(o) | StockPosition::High(o) => shown_len(app, o),
        }),
        ground: s.stock.ground,
        round_up: shown_len(app, s.stock.round_up),
        select_axis: s.stock.axis.is_some(),
        stock_diameter: optional(app, s.stock.diameter),
        stock_inner: optional(app, s.stock.inner_diameter),
        stock_height: optional(app, s.stock.height),
        material: materials.iter().position(|m| *m == s.stock.material).unwrap_or(0),
        materials,
        // As Fusion numbers a new setup's program.
        program: if setup.is_none() && s.program.number.trim().is_empty() { "1001".to_string() } else { s.program.number.clone() },
        comment: s.program.comment.clone(),
        // As Fusion counts: 0 (or 1) is G54, 2 is G55, up to 6 for G59.
        work_offset: if s.program.work_offset <= 1 { "0".to_string() } else { s.program.work_offset.to_string() },
        multiple_offsets: s.program.work_offsets > 1,
        work_offsets: s.program.work_offsets.max(2).to_string(),
        offset_order: usize::from(!s.program.by_operation),
        units: usize::from(s.post.units == solidcraft_engine::cam::Units::Inches || (setup.is_none() && app.session.doc.units == "in")),
        operation_type: 0,
        expression: None,
        // An existing setup keeps its own values.
        defaults_applied: setup.is_some(),
        preview: None,
        model: None,
    }
}

fn height_field(app: &SolveApp, h: Option<Height>, default: Height) -> HeightField {
    let h = h.unwrap_or(default);
    HeightField { from: h.from, offset: shown_len(app, h.offset) }
}

fn operation_form(app: &SolveApp, op: Op, existing: Option<&CamOperation>) -> OperationForm {
    let default_tool = match op {
        Op::Drill => CamTool::drill(1, 5.0),
        Op::Engrave | Op::Chamfer => {
            let mut t = CamTool::end_mill(1, 6.0);
            t.shape = CamToolShape::VBit;
            t.extra.tip_angle = Some(90.0);
            t
        }
        _ => CamTool::end_mill(1, 6.0),
    };
    let tool = existing.map_or(&default_tool, |o| &o.tool);
    let (depth, stepover, side, tabs, peck) = match existing.map(|o| &o.kind) {
        Some(CamOperationKind::Face { depth, stepover, .. }) => (*depth, *stepover, 0, 0, false),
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
        Some(
            CamOperationKind::Bore { depth, .. }
            | CamOperationKind::Thread { depth, .. }
            | CamOperationKind::Slot { depth, .. }
            | CamOperationKind::Trace { side: TraceSide::Center, depth, .. },
        ) => (Some(*depth), None, 0, 0, false),
        Some(CamOperationKind::Trace { depth, side, .. }) => (Some(*depth), None, if *side == TraceSide::Left { 1 } else { 2 }, 0, false),
        Some(CamOperationKind::Circular { depth, stepover, .. }) => (Some(*depth), *stepover, 0, 0, false),
        Some(CamOperationKind::Chamfer { side, .. }) => (None, None, usize::from(*side == ContourSide::Inside), 0, false),
        // Edited in its own form (`dialogs_cutting`).
        Some(CamOperationKind::ProfileCut { .. }) => (None, None, 0, 0, false),
        Some(CamOperationKind::Surface3d { depth, stepover, .. }) => (*depth, *stepover, 0, 0, false),
        None => (
            match op {
                Op::Face | Op::Chamfer | Op::Surface(_) => None,
                Op::Drill | Op::Bore | Op::Circular => Some(5.0),
                Op::Thread => Some(10.0),
                Op::Trace => Some(1.0),
                Op::Engrave => Some(0.5),
                _ => Some(3.0),
            },
            None,
            0,
            0,
            false,
        ),
    };
    // The new kinds' own fields.
    let kind = existing.map(|o| &o.kind);
    let cycle = match kind {
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Dwell { .. }, .. }) => 2,
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Tap { .. }, .. }) => 3,
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Bore { .. }, .. }) => 4,
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::ChipBreak, .. }) => 5,
        _ => usize::from(peck),
    };
    let pitch = match kind {
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Tap { pitch, .. }, .. } | CamOperationKind::Thread { pitch, .. }) => *pitch,
        Some(CamOperationKind::Bore { pitch: Some(p), .. }) => *p,
        Some(CamOperationKind::Bore { pitch: None, .. }) => tool.diameter / 4.0,
        _ if op == Op::Bore => tool.diameter / 4.0,
        _ => 1.0,
    };
    let dwell = match kind {
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Dwell { seconds }, .. }) => *seconds,
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Bore { dwell }, .. }) => *dwell,
        _ => 0.5,
    };
    let left_hand = matches!(
        kind,
        Some(CamOperationKind::Drill { cycle: CamHoleCycle::Tap { left_hand: true, .. }, .. } | CamOperationKind::Thread { left_hand: true, .. })
    );
    let external = matches!(kind, Some(CamOperationKind::Thread { external: true, .. }));
    let boss = matches!(kind, Some(CamOperationKind::Circular { boss: true, .. }));
    let (width, tip_offset) = match kind {
        Some(CamOperationKind::Chamfer { width, tip_offset, .. }) => (*width, *tip_offset),
        _ => (0.5, 0.1),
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
    // Fusion's usual heights, in round numbers of the design's unit: retract 5 mm (0.2 in) over
    // the stock, clearance 10 mm (0.4 in) over the retract height, feed 5 mm (0.2 in) over the
    // top. A setup's own clearance and retract, when changed, are kept.
    let inches = matches!(crate::prefs::unit_scale(&app.session.doc.units).1, "in" | "ft");
    let (step, over_retract) = if inches { (5.08, 10.16) } else { (5.0, 10.0) };
    let (clearance_mm, retract_mm) = match setup.map(|s| (s.clearance, s.retract)) {
        Some((c, r)) if (c, r) != (10.0, 5.0) => (c, r),
        _ => (step + over_retract, step),
    };
    let h = |from: HeightFrom, offset: f64| Height { from, offset };
    let bottom_default = match (existing, op, depth) {
        (None, Op::Contour | Op::Pocket | Op::Adaptive, _) => h(HeightFrom::Sketch, 0.0),
        // A chamfer's depth comes from its width and the tool.
        (_, Op::Chamfer, _) => h(HeightFrom::StockTop, 0.0),
        (_, Op::Face, None) => h(HeightFrom::ModelTop, 0.0),
        (_, _, d) => h(HeightFrom::StockTop, -d.unwrap_or(3.0)),
    };
    let feed_default = h(HeightFrom::Retract, 0.0);
    let fresh = fusion_heights(op, step, step / 10.0, depth);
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
    // Fusion's: a lead radius of 10% of the tool's diameter.
    let lead = linking.lead.unwrap_or(CamLead::new(tool.diameter * 0.1, 0.0));
    let lead_out = match linking.lead_out {
        CamLeadOut::Own { radius, length } => (radius, length),
        _ => (lead.radius, lead.length),
    };
    let passes = existing.map(|o| o.passes).unwrap_or_default();
    let face_new = existing.is_none() && op == Op::Face;
    OperationForm {
        op,
        tab: 0,
        direction: usize::from(linking.direction == CutDirection::Conventional),
        entry,
        ramp_angle: format!("{ramp_angle}"),
        helix_radius: shown_len(app, helix_radius),
        // A new face starts with Fusion's linking: staying down, Smooth transitions and
        // vertical leads in and out.
        lead_in: linking.lead.is_some() || face_new,
        lead_radius: shown_len(app, lead.radius),
        high_feed: solidcraft_engine::doc::cam::HighFeedMode::ALL.iter().position(|m| *m == linking.high_feed).unwrap_or(0),
        allow_rapid_retract: !linking.no_rapid_retract,
        lead_sweep: format!("{}", lead.sweep.unwrap_or(90.0)),
        lead_perpendicular: lead.perpendicular,
        lead_length: shown_len(app, lead.length),
        lead_out_on: linking.lead_out != CamLeadOut::Off,
        lead_out_same: matches!(linking.lead_out, CamLeadOut::Same),
        lead_out_radius: shown_len(app, lead_out.0),
        lead_out_length: shown_len(app, lead_out.1),
        vertical_radius: match linking.vertical_radius {
            Some(v) => shown_len(app, v),
            None if face_new => shown_len(app, tool.diameter * 0.1),
            None => String::new(),
        },
        keep_tool_down: linking.keep_tool_down || face_new,
        transition: match linking.transition {
            Some(t) => CamTransition::ALL.iter().position(|x| *x == t).unwrap_or(1),
            None if face_new => 3,
            None => 1,
        },
        extend_before_retract: linking.extend_before_retract,
        stay_down_distance: shown_len(app, linking.stay_down_distance.unwrap_or(50.8)),
        lift_height: shown_len(app, linking.lift_height.unwrap_or(0.0)),
        safe_distance: shown_len(app, linking.safe_distance.unwrap_or(1.0)),
        tolerance: shown_len(app, passes.tolerance.unwrap_or(0.01)),
        compensation: if passes.compensation == Compensation::Off { 4 } else { 0 },
        // Off for a new operation, as Fusion's: one pass to the bottom until asked for more.
        multiple_depths: existing.is_some_and(|o| o.step_down.is_some()),
        finishing_step_down: passes.finishing_step_down.map(|v| shown_len(app, v)).unwrap_or_default(),
        finishing_on: passes.finishing.is_some(),
        finishing_count: passes.finishing.map_or(2, |p| p.count).to_string(),
        finishing_stepover: shown_len(app, passes.finishing.map_or(tool.diameter / 20.0, |p| p.stepover)),
        finish_feed: passes.finish_feed.map(|v| shown_feed(app, v)).unwrap_or_default(),
        repeat_finishing: passes.repeat_finishing,
        roughing_on: passes.roughing.is_some(),
        roughing_count: passes.roughing.map_or(1, |p| p.count).to_string(),
        roughing_stepover: shown_len(app, passes.roughing.map_or(tool.diameter / 2.0, |p| p.stepover)),
        name: existing.map(|o| o.name.clone()).unwrap_or_default(),
        library,
        local_tools: None,
        tool: fields,
        depth: depth.map(|d| shown_len(app, d)).unwrap_or_default(),
        // A new operation steps down half the tool's diameter at a time.
        step_down: match existing {
            Some(o) => o.step_down.map(|d| shown_len(app, d)).unwrap_or_default(),
            None => shown_len(app, tool.diameter / 2.0),
        },
        // A new face's rows overlap a little, as Fusion's: 95% of the diameter less the corner
        // radius.
        stepover: match (stepover, existing, op) {
            (Some(d), ..) => shown_len(app, d),
            (None, None, Op::Face) => shown_len(app, 0.95 * tool.diameter - tool.extra.corner_radius.unwrap_or(0.0)),
            _ => String::new(),
        },
        stock_to_leave: existing.map(|o| shown_len(app, o.stock_to_leave)).unwrap_or_else(|| shown_len(app, 0.0)),
        side,
        tabs: tabs.to_string(),
        surface_angle: match existing.map(|o| &o.kind) {
            Some(CamOperationKind::Surface3d { angle, .. }) => format!("{angle}"),
            _ => "0".into(),
        },
        surface_slope: match existing.map(|o| &o.kind) {
            Some(CamOperationKind::Surface3d { slope: Some(s), .. }) => format!("{s}"),
            _ => String::new(),
        },
        surface: crate::dialogs_cam_3d::fields(app, existing),
        peck: cycle,
        pitch: shown_len(app, pitch),
        dwell: format!("{dwell}"),
        left_hand,
        external,
        boss,
        width: shown_len(app, width),
        tip_offset: shown_len(app, tip_offset),
        clearance: height_field(app, heights.clearance, h(HeightFrom::Retract, clearance_mm - retract_mm)),
        retract: height_field(app, heights.retract, h(HeightFrom::StockTop, retract_mm)),
        feed: height_field(app, heights.feed, if existing.is_none() { fresh[0] } else { feed_default }),
        top: height_field(app, heights.top, if existing.is_none() { fresh[1] } else { h(HeightFrom::StockTop, 0.0) }),
        bottom: height_field(app, heights.bottom, if existing.is_none() { fresh[2] } else { bottom_default }),
        chains: match existing.map(|o| &o.kind) {
            Some(
                CamOperationKind::Contour { geometry, .. } | CamOperationKind::Pocket { geometry, .. } | CamOperationKind::Adaptive { geometry, .. },
            ) => crate::dialogs_cam_chains::from_saved(app, &geometry.chains),
            Some(CamOperationKind::Face { stock_contours: Some(geometry), .. }) => crate::dialogs_cam_chains::from_saved(app, &geometry.chains),
            _ => Default::default(),
        },
        heights_key: String::new(),
        chains_key: String::new(),
        expression: None,
        defaults_applied: existing.is_some(),
        leads_follow: None,
        orientation: crate::dialogs_cam_orientation::fields(existing.and_then(|o| o.tool_orientation.as_ref())),
        more: more_passes_form(
            app,
            &passes.more,
            tool.diameter,
            existing.map_or(0.0, |o| o.stock_to_leave),
            tool.feed,
            passes.finishing_step_down.is_some(),
        ),
    }
}

/// Shows an operation's Tool tab (`tool`) or Geometry tab (`selection`).
pub fn open_tab(c: &mut Cam, which: &str) {
    if let Cam::Operation(f) = c {
        let want = if which == "tool" { OpTab::Tool } else { OpTab::Geometry };
        if let Some(i) = OpTab::of(f.op).iter().position(|t| *t == want) {
            f.tab = i;
        }
    }
}

/// The dialog for an existing setup (the browser's Edit).
pub fn for_setup(app: &SolveApp, id: u64) -> Option<Dialog> {
    let setup = app.session.doc.cam.setup(id)?;
    if setup.turning.is_some() {
        return crate::dialogs_turning::for_setup(app, id);
    }
    if setup.cutting.is_some() {
        return Some(crate::dialogs_cutting::for_setup(app, setup));
    }
    let mut d = Dialog::new(Kind::Cam(Cam::Setup(Box::new(setup_form(app, Some(setup))))), setup_inputs(app, Some(setup)));
    d.extra.insert("setup".into(), json!(id));
    Some(d)
}

/// The dialog for an existing operation (the browser's Edit).
pub fn for_operation(app: &SolveApp, id: u64) -> Option<Dialog> {
    let Some(op) = app.session.doc.cam.setups.iter().flat_map(|s| &s.operations).find(|o| o.id == id) else {
        return crate::dialogs_turning::for_operation(app, id);
    };
    if matches!(op.kind, CamOperationKind::ProfileCut { .. }) {
        let setup = app.session.doc.cam.setups.iter().find(|s| s.operations.iter().any(|o| o.id == id))?;
        return Some(crate::dialogs_cutting::for_operation(app, setup.id, op));
    }
    let kind = Op::of(&op.kind, &op.tool);
    let mut picks = inputs(app, kind, Some(op));
    // The positions picked on the Linking tab, shown again.
    if orientation_picks(kind) == 4 {
        for (k, saved) in [(1, &op.positions.predrill), (2, &op.positions.lead_in), (3, &op.positions.exit)] {
            picks[k].items = saved
                .iter()
                .filter_map(|g| crate::dialogs::point_sel(&app.session, g).or_else(|| crate::dialogs::model_axis_sel(&app.session, g)))
                .collect();
        }
    }
    let mut d = Dialog::new(Kind::Cam(Cam::Operation(Box::new(operation_form(app, kind, Some(op))))), picks);
    d.extra.insert("operation".into(), json!(id));
    Some(d)
}

pub fn rows(app: &mut SolveApp, ui: &mut egui::Ui, d: &mut Dialog) -> bool {
    // PureCAD: the CAM forms' sections headed as Fusion's ("▾ Tool"), not "TOOL" with a rule.
    crate::ui_kit::plain_sections(|| form_rows(app, ui, d))
}

/// The title Fusion gives a CAM form: its kind, and the name of what it edits, in capitals
/// ("2D CONTOUR : 2D CONTOUR1", "SETUP : SETUP1").
pub fn form_title(app: &SolveApp, d: &Dialog) -> Option<String> {
    let Kind::Cam(c) = &d.kind else { return None };
    let id = |key: &str| d.extra.get(key).and_then(Value::as_u64);
    let (kind, name) = match c {
        Cam::Operation(f) => {
            let named = id("operation")
                .and_then(|op| app.session.doc.cam.setups.iter().flat_map(|s| &s.operations).find(|o| o.id == op))
                .map(|o| o.name.clone());
            (app.tr_label(f.op.label()), named.or_else(|| Some(f.name.trim().to_string()).filter(|n| !n.is_empty())))
        }
        Cam::Setup(f) => {
            let named = id("setup").and_then(|s| app.session.doc.cam.setup(s)).map(|s| s.name.clone());
            (app.tr_label("Setup"), named.or_else(|| Some(f.name.trim().to_string()).filter(|n| !n.is_empty())))
        }
        Cam::Library(_) => return None,
        Cam::Turning(f) => return Some(crate::dialogs_turning::form_title(app, f, d)),
        other => (app.tr_label(other.title()), None),
    };
    let kind = kind.to_uppercase();
    Some(match name {
        Some(name) => format!("{kind} : {}", name.to_uppercase()),
        None => kind,
    })
}

fn form_rows(app: &mut SolveApp, ui: &mut egui::Ui, d: &mut Dialog) -> bool {
    // Fabrication's forms draw their own picks (`dialogs_cutting`).
    if let Kind::Cam(Cam::Cutting(f)) = &d.kind {
        let mut f = f.clone();
        let enter = crate::dialogs_cutting::rows(app, ui, &mut f, d);
        if let Kind::Cam(Cam::Cutting(form)) = &mut d.kind {
            *form = f;
        }
        return enter;
    }
    // The setup's picks are drawn among its sections, so its rows take the whole dialog.
    if let Kind::Cam(Cam::Setup(f)) = &d.kind {
        let mut f = f.clone();
        let enter = setup_rows(app, ui, &mut f, d);
        if let Kind::Cam(Cam::Setup(form)) = &mut d.kind {
            *form = f;
        }
        return enter;
    }
    // An operation's picks are drawn in its Geometry tab's section, so its rows take the whole
    // dialog too.
    let operation = if let Kind::Cam(Cam::Operation(f)) = &d.kind { Some(f.clone()) } else { None };
    let (enter, positions) = if let Some(mut f) = operation {
        let enter = operation_rows(app, ui, &mut f, d);
        heights_preview(app, &mut f, &d.inputs, &d.extra);
        chains_preview(app, &mut f, &d.inputs, &d.extra);
        let positions = (f.shown() == OpTab::Linking && f.op != Op::Drill).then(|| orientation_picks(f.op));
        if let Kind::Cam(Cam::Operation(form)) = &mut d.kind {
            *form = f;
        }
        (enter, positions)
    } else {
        let Kind::Cam(c) = &mut d.kind else { return false };
        match c {
            Cam::Setup(_) | Cam::Operation(_) | Cam::Cutting(_) => (false, None),
            Cam::Library(f) => (crate::dialogs_tool_library::rows(app, ui, f), None),
            Cam::Pattern(f) => (crate::dialogs_cam_items::pattern_rows(app, ui, f), None),
            Cam::Manual(f) => (crate::dialogs_cam_items::manual_rows(app, ui, f), None),
            Cam::Turning(f) => (crate::dialogs_turning::rows(app, ui, f), None),
        }
    };
    // Fusion's Positions, last on the Linking tab: Predrill, Preferred Lead-In and Exit (the
    // operation's own picks after its geometry).
    if let Some(end) = positions.filter(|end| *end > 1 && d.inputs.len() >= *end) {
        crate::ui_kit::section(ui, "cam_op_positions", "Positions", true, |ui| {
            crate::dialogs::input_rows_range(d, ui, &app.session, app.preferences.origin_plane_names, 1..end);
        });
    }
    enter
}

/// The setup's and the operations' tabs (Setup, Stock, Post Process; Tool, Geometry, Heights,
/// Passes, Linking), above their picks and rows: always a row of tabs, never folded into a list
/// (`compact` clips a long name rather than turning the row into a dropdown).
pub fn tab_strip(app: &SolveApp, ui: &mut egui::Ui, c: &mut Cam) {
    use crate::ui_kit::FolderTab;
    // Folder tabs, as Fusion's CAM forms: a setup's with their words, an operation's icons only
    // (each names itself on hover).
    match c {
        Cam::Operation(f) => {
            let list = OpTab::of(f.op);
            let tabs: Vec<FolderTab<'_>> = list
                .iter()
                .map(|t| FolderTab {
                    icon: t.icon(),
                    label: if t.label_for(f.op).starts_with("ui.") { app.tr_by_id(t.label_for(f.op)) } else { app.tr_label(t.label_for(f.op)) },
                    target: t.icon(),
                })
                .collect();
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, false);
        }
        Cam::Setup(f) => {
            let tabs = [
                FolderTab { icon: "cam_setup", label: app.tr_label("Setup"), target: "cam_tab_setup" },
                FolderTab { icon: "cam_stock_materials", label: app.tr_label("Stock"), target: "cam_tab_stock" },
                FolderTab { icon: "cam_post", label: app.tr_label("Post Process"), target: "cam_tab_post" },
            ];
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, true);
        }
        Cam::Library(_) | Cam::Pattern(_) | Cam::Manual(_) => {}
        Cam::Turning(f) => crate::dialogs_turning::tab_strip(app, ui, f),
        Cam::Cutting(f) => crate::dialogs_cutting::tabs(app, ui, f),
    }
}

fn setup_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut SetupForm, d: &mut Dialog) -> bool {
    if !f.defaults_applied {
        f.defaults_applied = true;
        apply_setup_defaults(ui.ctx(), f);
    }
    let enter = crate::cam_field_menu::rows(ui, |ui| setup_tab_rows(app, ui, f, d));
    run_field_menus(app, ui, "setup", f, setup_param, setup_field, || setup_form(app, None), |f| &mut f.expression);
    // Worked out on every tab, so the view shows the stock whichever tab is open; its sizes are
    // listed on the Stock tab.
    let extra = d.extra.clone();
    stock_preview(app, ui, f, &d.inputs, &extra);
    enter
}

/// The setup's tabs as Fusion lays them out, with each pick in its own section: the axes, the
/// coordinate system and the origin point under Work Coordinate System, the model under Model,
/// the fixtures under Fixture, and the stock body or axis under Stock.
fn setup_tab_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut SetupForm, d: &mut Dialog) -> bool {
    let mut enter = false;
    let dialects = solidcraft_engine::cam::dialects();
    let names: Vec<String> = dialects.iter().map(|d| d.label().to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let tr = |app: &SolveApp, list: &[&str]| -> Vec<String> { list.iter().map(|l| app.tr_label(l).to_string()).collect() };
    let check = |app: &SolveApp, ui: &mut egui::Ui, label: &str, on: &mut bool| {
        crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
    };
    let picks = |app: &SolveApp, ui: &mut egui::Ui, d: &mut Dialog, first: usize| {
        if first < d.inputs.len() {
            crate::dialogs::input_rows_range(d, ui, &app.session, app.preferences.origin_plane_names, first..first + 1);
        }
    };
    match f.tab {
        0 => {
            crate::ui_kit::section(ui, "cam_setup_machine", "Machine", true, |ui| {
                choice_row(ui, "Machine", "cam_dialect", &mut f.dialect, &names);
            });
            crate::ui_kit::section(ui, "cam_setup_setup", "Setup", true, |ui| {
                enter |= text_row(ui, "Name", &mut f.name, "").0;
                choice_row(ui, "Operation Type", "cam_operation_type", &mut f.operation_type, &[app.tr_label("Milling")]);
            });
            crate::ui_kit::section(ui, "cam_setup_wcs", "Work Coordinate System (WCS)", true, |ui| {
                let modes: Vec<String> = WcsMode::ALL.iter().map(|m| app.tr_label(wcs_label(*m)).to_string()).collect();
                let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
                choice_row(ui, "Orientation", "cam_wcs_mode", &mut f.wcs_mode, &modes);
                let flips = match f.wcs() {
                    WcsMode::ZX => Some(("Flip Z Axis", "Flip X Axis")),
                    WcsMode::ZY => Some(("Flip Z Axis", "Flip Y Axis")),
                    WcsMode::XY => Some(("Flip X Axis", "Flip Y Axis")),
                    WcsMode::Model | WcsMode::CoordinateSystem => None,
                };
                // Each axis pick, then its flip.
                if let (Some((first, second)), Some(pick)) = (flips, wcs_picks(f.wcs())) {
                    picks(app, ui, d, pick);
                    check(app, ui, first, &mut f.flip_first);
                    picks(app, ui, d, pick + 1);
                    check(app, ui, second, &mut f.flip_second);
                }
                // A coordinate system places the origin too.
                if f.wcs() == WcsMode::CoordinateSystem {
                    picks(app, ui, d, PICK_CSYS);
                } else {
                    let on: Vec<String> = ORIGIN_ON.iter().map(|o| app.tr_label(o.0).to_string()).collect();
                    let on: Vec<&str> = on.iter().map(String::as_str).collect();
                    choice_row(ui, "Origin", "cam_origin_on", &mut f.origin_on, &on);
                    if f.origin() == OriginOn::Point {
                        picks(app, ui, d, PICK_ORIGIN);
                    }
                    if matches!(f.origin(), OriginOn::Stock | OriginOn::Model) {
                        let levels = [app.tr_label("Top"), app.tr_label("Bottom")];
                        choice_row(ui, "Box Face", "cam_origin_level", &mut f.origin_level, &levels);
                        let points = tr(app, BOX_POINTS);
                        let points: Vec<&str> = points.iter().map(String::as_str).collect();
                        choice_row(ui, "Stock Point", "cam_origin_point", &mut f.origin_point, &points);
                    }
                }
            });
            crate::ui_kit::section(ui, "cam_setup_model", "Model", true, |ui| {
                picks(app, ui, d, PICK_MODEL);
            });
            crate::ui_kit::section(ui, "cam_setup_fixture", "Fixture", true, |ui| {
                picks(app, ui, d, PICK_FIXTURES);
                enter |= expr_row(ui, "Radial Clearance", &mut f.fixture_radial);
                enter |= expr_row(ui, "Axial Clearance", &mut f.fixture_axial);
            });
        }
        1 => {
            crate::ui_kit::section(ui, "cam_setup_stock", "Stock", true, |ui| {
                let modes: Vec<String> = StockMode::ALL.iter().map(|m| app.tr_label(stock_mode_label(*m)).to_string()).collect();
                let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
                choice_row(ui, "Mode", "cam_stock_mode", &mut f.stock_mode, &modes);
                let mode = f.mode();
                if mode.from_body() {
                    picks(app, ui, d, PICK_STOCK);
                }
                // A fixed stock's empty sizes start at the model's, as last worked out.
                if let Some(model) = f.model.clone() {
                    let at = |v: &Value| v.as_f64().filter(|v| *v > 0.0).map(|v| shown_len(app, v));
                    if mode == StockMode::FixedBox && f.stock_size.iter().all(|t| t.trim().is_empty()) {
                        for k in 0..3 {
                            f.stock_size[k] = at(&model["size"][k]).unwrap_or_default();
                        }
                    }
                    if matches!(mode, StockMode::Cylinder | StockMode::Tube) {
                        if f.stock_diameter.trim().is_empty() {
                            f.stock_diameter = at(&model["diameter"]).unwrap_or_default();
                        }
                        if f.stock_height.trim().is_empty() {
                            f.stock_height = at(&model["length"]).unwrap_or_default();
                        }
                    }
                }
                let position_row = |app: &SolveApp, ui: &mut egui::Ui, k: usize, at: &mut usize, offset: &mut String, enter: &mut bool| {
                    let (low, high) = match k {
                        0 => ("Offset from left side", "Offset from right side"),
                        1 => ("Offset from front side", "Offset from back side"),
                        _ => ("Offset from bottom", "Offset from top"),
                    };
                    let choices = [app.tr_label("Centre"), app.tr_label(low), app.tr_label(high)];
                    ui.push_id(("cam_stock_position", k), |ui| {
                        choice_row(ui, "Model Position", "cam_stock_position", at, &choices);
                        if *at > 0 {
                            *enter |= expr_row(ui, "Offset", offset);
                        }
                    });
                };
                match mode {
                    StockMode::RelativeBox => {
                        let offsets = tr(app, &OFFSET_MODES.iter().map(|m| m.0).collect::<Vec<_>>());
                        let offsets: Vec<&str> = offsets.iter().map(String::as_str).collect();
                        choice_row(ui, "Stock Offset Mode", "cam_stock_offset_mode", &mut f.offset_mode, &offsets);
                        let offset_mode = OFFSET_MODES.get(f.offset_mode).map_or(StockOffsetMode::SidesAndTopBottom, |m| m.1);
                        if offset_mode == StockOffsetMode::SidesAndTopBottom {
                            enter |= expr_row(ui, "Stock Side Offset", &mut f.stock_side);
                        }
                        if offset_mode != StockOffsetMode::None {
                            enter |= expr_row(ui, "Stock Top Offset", &mut f.stock_top);
                            enter |= expr_row(ui, "Stock Bottom Offset", &mut f.stock_bottom);
                        }
                        enter |= expr_row(ui, "Round Up to Nearest", &mut f.round_up);
                    }
                    StockMode::FixedBox => {
                        check(app, ui, "Ground Stock at Model Origin", &mut f.ground);
                        for (k, label) in ["Width (X)", "Depth (Y)", "Height (Z)"].into_iter().enumerate() {
                            enter |= expr_row(ui, label, &mut f.stock_size[k]);
                            // A grounded box sits on the origin: its Z is not placed on the model.
                            if k < 2 || !f.ground {
                                position_row(app, ui, k, &mut f.position[k], &mut f.position_offset[k], &mut enter);
                            }
                        }
                        enter |= expr_row(ui, "Round Up to Nearest", &mut f.round_up);
                    }
                    StockMode::Cylinder | StockMode::Tube => {
                        check(app, ui, "Select Axis", &mut f.select_axis);
                        if f.select_axis {
                            picks(app, ui, d, PICK_STOCK_AXIS);
                        }
                        enter |= expr_row(ui, "Stock Diameter", &mut f.stock_diameter);
                        if mode == StockMode::Tube {
                            enter |= expr_row(ui, "Stock Inner Diameter", &mut f.stock_inner);
                        }
                        enter |= expr_row(ui, "Length", &mut f.stock_height);
                        position_row(app, ui, 2, &mut f.position[2], &mut f.position_offset[2], &mut enter);
                        enter |= expr_row(ui, "Round Up to Nearest", &mut f.round_up);
                    }
                    StockMode::RelativeCylinder | StockMode::RelativeTube => {
                        check(app, ui, "Select Axis", &mut f.select_axis);
                        if f.select_axis {
                            picks(app, ui, d, PICK_STOCK_AXIS);
                        }
                        enter |= expr_row(ui, "Radial Stock Offset", &mut f.stock_side);
                        enter |= expr_row(ui, "Frontside Stock Offset", &mut f.stock_top);
                        enter |= expr_row(ui, "Backside Stock Offset", &mut f.stock_bottom);
                        if mode == StockMode::RelativeTube {
                            enter |= expr_row(ui, "Stock Inner Diameter", &mut f.stock_inner);
                        }
                        enter |= expr_row(ui, "Round Up to Nearest", &mut f.round_up);
                    }
                    StockMode::FromSolid | StockMode::FromBoundingSolid | StockMode::FromPrecedingSetup => {}
                }
            });
            if f.mode() != StockMode::FromPrecedingSetup {
                crate::ui_kit::section(ui, "cam_stock_material", "Stock Material", true, |ui| {
                    let none = app.tr_label("(none)").to_string();
                    let names: Vec<String> =
                        f.materials.iter().map(|m| if m.is_empty() { none.clone() } else { app.tr_label(m).to_string() }).collect();
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    choice_row(ui, "Stock Material", "cam_stock_material", &mut f.material, &names);
                });
            }
        }
        _ => {
            crate::ui_kit::section(ui, "cam_setup_program", "Program", true, |ui| {
                enter |= text_row(ui, "Program Name/Number", &mut f.program, "").0;
                enter |= text_row(ui, "Program Comment", &mut f.comment, "").0;
                choice_row(ui, "Program Units", "cam_units", &mut f.units, &[app.tr_label("Millimetres"), app.tr_label("Inches")]);
            });
            crate::ui_kit::section(ui, "cam_setup_machine_wcs", "Machine WCS", true, |ui| {
                enter |= text_row(ui, "WCS Offset", &mut f.work_offset, "0").0;
                check(app, ui, "Multiple WCS Offsets", &mut f.multiple_offsets);
                if f.multiple_offsets {
                    enter |= text_row(ui, "Number of WCS Offsets", &mut f.work_offsets, "2").0;
                    let order = [app.tr_label("By operation"), app.tr_label("By WCS offset")];
                    choice_row(ui, "Order", "cam_offset_order", &mut f.offset_order, &order);
                }
            });
        }
    }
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
    if let Ok(v) = result {
        f.model = Some(v["model"].clone());
    }
    match result {
        Ok(v) if f.tab == 1 => {
            // A fixed stock lists the model's sizes (the stock's are typed); the others the stock's.
            let mode = f.mode();
            let fixed = matches!(mode, StockMode::FixedBox | StockMode::Cylinder | StockMode::Tube);
            let of = if fixed { &v["model"] } else { &v["stock"] };
            let rows: Vec<(&str, f64)> = match (mode.is_round(), fixed) {
                (true, true) => {
                    vec![("Model Diameter", of["diameter"].as_f64().unwrap_or(0.0)), ("Model Length", of["length"].as_f64().unwrap_or(0.0))]
                }
                (true, false) => vec![
                    ("Stock Diameter", of["round"]["diameter"].as_f64().unwrap_or(0.0)),
                    ("Stock Length", of["round"]["length"].as_f64().unwrap_or(0.0)),
                ],
                (false, _) => {
                    let size: [f64; 3] = serde_json::from_value(of["size"].clone()).unwrap_or_default();
                    let labels = if fixed {
                        ["Model Width (X)", "Model Depth (Y)", "Model Height (Z)"]
                    } else {
                        ["Stock Width (X)", "Stock Depth (Y)", "Stock Height (Z)"]
                    };
                    labels.into_iter().zip(size).collect()
                }
            };
            if mode != StockMode::FromPrecedingSetup {
                let title = if fixed { "Model Dimensions" } else { "Stock Dimensions" };
                crate::ui_kit::section(ui, "cam_stock_dimensions", title, true, |ui| {
                    for (label, value) in rows {
                        let text = crate::prefs::show_mm(app, value, 1);
                        crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.label(text));
                    }
                });
            }
        }
        Ok(_) => {}
        Err(e) => {
            crate::ui_kit::text(ui, e, crate::ui_kit::Text::Error("cam_stock_size"));
        }
    }
}

fn tool_rows(app: &SolveApp, ui: &mut egui::Ui, t: &mut ToolFields, enter: &mut bool, with_number: bool) {
    if with_number {
        *enter |= text_row(ui, "Tool Number", &mut t.number, "").0;
    }
    *enter |= text_row(ui, "Tool Name", &mut t.name, "").0;
    let shapes: Vec<&str> = CamToolShape::ALL.iter().map(|s| app.tr_label(s.label())).collect();
    choice_row(ui, "Type", "cam_tool_shape", &mut t.shape, &shapes);
    *enter |= expr_row(ui, "Tool Diameter", &mut t.diameter);
    *enter |= expr_row(ui, "Flute Length", &mut t.flute_length);
    *enter |= text_row(ui, "Flutes", &mut t.flutes, "2").0;
}

fn library_choices(app: &SolveApp, first: &str, local: &[(String, CamTool)]) -> Vec<String> {
    std::iter::once(app.tr_label(first).to_string())
        .chain(app.session.doc.cam.tools.iter().map(|t| format!("T{} {}", t.number, t.label())))
        .chain(local.iter().map(|(library, t)| format!("{library}: T{} {}", t.number, t.label())))
        .collect()
}

/// The tool picked from the list: the design's, or a computer library's with its library.
fn picked_tool<'a>(app: &'a SolveApp, f: &'a OperationForm) -> Option<(Option<&'a str>, &'a CamTool)> {
    let i = f.library.checked_sub(1)?;
    let design = &app.session.doc.cam.tools;
    match design.get(i) {
        Some(t) => Some((None, t)),
        None => f.local_tools.as_deref()?.get(i - design.len()).map(|(library, t)| (Some(library.as_str()), t)),
    }
}

/// This computer's libraries' tools, each with its library.
pub fn local_tools(app: &mut SolveApp) -> Vec<(String, CamTool)> {
    let names: Vec<String> = app
        .session
        .execute("cam.library.list", &json!({}))
        .ok()
        .and_then(|v| v["libraries"].as_array().map(|l| l.iter().filter_map(|x| x["name"].as_str().map(str::to_string)).collect()))
        .unwrap_or_default();
    let mut out = Vec::new();
    for name in names {
        let tools: Vec<CamTool> = app
            .session
            .execute("cam.library.tools", &json!({ "library": name }))
            .ok()
            .and_then(|v| serde_json::from_value(v["tools"].clone()).ok())
            .unwrap_or_default();
        out.extend(tools.into_iter().map(|t| (name.clone(), t)));
    }
    out
}

/// While the Heights tab is open, the operation's heights as the fields stand, for the view to
/// draw as planes over the stock (`cam.operation.heights`); worked out again when they change.
fn heights_preview(app: &mut SolveApp, f: &mut OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) {
    if f.shown() != OpTab::Heights {
        f.heights_key.clear();
        app.manufacture.heights = None;
        return;
    }
    // Only what places the heights: they show before anything is picked, as Fusion's do.
    let args = heights_args(app, f, inputs, extra);
    let key = args.as_ref().map_or_else(String::new, Value::to_string);
    if key == f.heights_key {
        return;
    }
    f.heights_key = key;
    app.manufacture.heights = args.and_then(|a| app.session.execute("cam.operation.heights", &a).ok());
}

/// The chain open in its own window, drawn on the model with an arrow the way the tool runs it
/// (`cam.operation.chains`), as Fusion shows a picked chain's direction; worked out again when
/// the chain or the operation's side or direction changes.
fn chains_preview(app: &mut SolveApp, f: &mut OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) {
    // On the Geometry tab, the way the tool runs each chain, with its arrow, as Fusion shows it:
    // the chain in its window, else every chain picked.
    let geometry = f.shown() == OpTab::Geometry && !f.op.at_circles();
    let editing = f.chains.editing.as_ref().map(|(i, _)| *i);
    let args = geometry.then_some(()).and_then(|()| {
        let mut grouped = f.chains.clone();
        if let Some(input) = inputs.first() {
            crate::dialogs_cam_chains::sync(app, &mut grouped, &mut input.clone());
        }
        let list = match editing {
            Some(i) => vec![grouped.list.get(i)?.clone()],
            None => grouped.list.clone(),
        };
        let one = crate::dialogs_cam_chains::Chains { list, ..grouped };
        let chains = crate::dialogs_cam_chains::args(app, &one).ok()?;
        if chains.is_empty() {
            return None;
        }
        let mut args = heights_args(app, f, inputs, extra)?;
        let map = args.as_object_mut()?;
        map.insert("chains".into(), json!(chains));
        if f.op == Op::Contour {
            map.insert("side".into(), json!(["outside", "inside", "on"].get(f.side).copied().unwrap_or("outside")));
        }
        map.insert("direction".into(), json!(if f.direction == 1 { "conventional" } else { "climb" }));
        Some(args)
    });
    let key = args.as_ref().map_or_else(String::new, Value::to_string);
    if key == f.chains_key {
        return;
    }
    f.chains_key = key;
    app.manufacture.chains = args.and_then(|a| app.session.execute("cam.operation.chains", &a).ok());
}

/// The arguments `cam.operation.heights` needs: the operation (an edit) or its kind, the depth,
/// the heights as typed and the sketch picked, if any.
fn heights_args(app: &SolveApp, f: &OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) -> Option<Value> {
    let mut args = Map::new();
    match extra.get("operation") {
        Some(id) => {
            args.insert("operation".into(), id.clone());
        }
        None => {
            args.insert("kind".into(), json!(f.op.kind_id()));
            if let Some(id) = extra.get("setup") {
                args.insert("setup".into(), id.clone());
            }
        }
    }
    length_arg(app, &mut args, "depth", "Depth", &f.depth).ok()?;
    for (key, h) in [
        ("clearance_height", &f.clearance),
        ("retract_height", &f.retract),
        ("feed_height", &f.feed),
        ("top_height", &f.top),
        ("bottom_height", &f.bottom),
    ] {
        let offset = if h.offset.trim().is_empty() { 0.0 } else { mm(app, &h.offset)? };
        args.insert(key.into(), json!({ "from": h.from.id(), "offset": offset }));
    }
    let sketch = crate::selection::items(inputs, 0).iter().find_map(|s| match s {
        Sel::Profile { sketch, .. } => Some(*sketch),
        _ => None,
    });
    if let Some(sketch) = sketch {
        args.insert("sketch".into(), json!(sketch));
    }
    Some(Value::Object(args))
}

/// One height as Fusion lays it out: its own section with From and Offset.
/// A choice row whose options each show a picture in its own colours, as Fusion's menus
/// (`icons` by option; an empty name shows none).
pub(crate) fn icon_choice(ui: &mut egui::Ui, label: &str, id: &str, index: &mut usize, labels: &[&str], icons: &[&str]) {
    let icons: Vec<String> =
        icons.iter().map(|i| if i.is_empty() { String::new() } else { format!("{}{i}", crate::ui_kit::FULL_COLOUR_ICON) }).collect();
    let options: Vec<(&str, &str)> = labels.iter().enumerate().map(|(k, l)| (*l, icons.get(k).map_or("", String::as_str))).collect();
    crate::cam_field_menu::icon_choice_row_as(ui, label, label, id, index, &options);
}

/// The picture beside a height's From choice.
fn height_icon(from: HeightFrom) -> &'static str {
    match from {
        HeightFrom::StockTop | HeightFrom::StockBottom => "cam_stock_materials",
        HeightFrom::ModelTop | HeightFrom::ModelBottom => "cam_manufacturing_model",
        HeightFrom::Sketch => "cam_2d_contour",
        HeightFrom::Origin => "origin",
        HeightFrom::FixtureTop | HeightFrom::FixtureBottom => "cam_setup",
        HeightFrom::HoleTop | HeightFrom::HoleBottom => "hole",
        HeightFrom::Disabled => "",
        _ => "cam_horizontal",
    }
}

fn height_row(app: &SolveApp, ui: &mut egui::Ui, label: &str, which: &str, op: Op, h: &mut HeightField, enter: &mut bool) {
    let choices = height_choices(which, op);
    let labels: Vec<&str> = choices.iter().map(|c| app.tr_label(height_label(*c))).collect();
    let mut index = choices.iter().position(|c| *c == h.from).unwrap_or(0);
    let id = format!("cam_h_{which}");
    // Each choice with its picture in colour, as Fusion's From menus.
    let icons: Vec<String> = choices.iter().map(|c| format!("{}{}", crate::ui_kit::FULL_COLOUR_ICON, height_icon(*c))).collect();
    let options: Vec<(&str, &str)> = labels.iter().copied().zip(icons.iter().map(String::as_str)).collect();
    // Each height has From and Offset rows: its own id scope keeps the five apart.
    ui.push_id(&id, |ui| {
        crate::ui_kit::section(ui, &id, label, true, |ui| {
            crate::cam_field_menu::icon_choice_row_as(ui, "From", &format!("{label} From"), &format!("{id}_from"), &mut index, &options);
            // A disabled feed height has no offset.
            if choices.get(index) != Some(&HeightFrom::Disabled) {
                *enter |= crate::cam_field_menu::expr_row_as(ui, "Offset", &format!("{label} Offset"), &mut h.offset);
            }
        });
    });
    h.from = choices.get(index).copied().unwrap_or(h.from);
}

/// Fusion's lead radii are 10% of the tool's diameter (`tool_diameter * 0.1`) and follow a
/// change of tool. A radius at 10% of the diameter when the dialog opens follows the Tool
/// Diameter field from then on, until a value is typed into it.
fn follow_tool(app: &SolveApp, f: &mut OperationForm) {
    let Some(d) = mm(app, &f.tool.diameter).filter(|d| *d > 0.0) else { return };
    let want = shown_len(app, d * 0.1);
    let follow = f.leads_follow.get_or_insert_with(|| {
        let near = |text: &str| mm(app, text).is_some_and(|v| (v - d * 0.1).abs() < 1e-6);
        let at = |text: &String| near(text).then(|| text.clone());
        [at(&f.lead_radius), at(&f.vertical_radius), at(&f.lead_out_radius)]
    });
    let fields = [&mut f.lead_radius, &mut f.vertical_radius, &mut f.lead_out_radius];
    for (slot, field) in follow.iter_mut().zip(fields) {
        match slot {
            Some(last) if last == field => {
                if *field != want {
                    *field = want.clone();
                    *last = want.clone();
                }
            }
            // Typed by hand: it keeps its value.
            _ => *slot = None,
        }
    }
}

fn operation_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut OperationForm, d: &mut Dialog) -> bool {
    if !f.defaults_applied {
        f.defaults_applied = true;
        apply_user_defaults(ui.ctx(), f);
    }
    follow_tool(app, f);
    crate::dialogs_cam_items::untested_notice(app, ui, f.op.command());
    // Every field but the Geometry tab's has its ⋮ menu (Fusion's).
    let menus = f.shown() != OpTab::Geometry;
    let enter = if menus { crate::cam_field_menu::rows(ui, |ui| operation_tab_rows(app, ui, f, d)) } else { operation_tab_rows(app, ui, f, d) };
    if menus {
        field_menus(app, ui, f);
    }
    enter
}

fn operation_tab_rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut OperationForm, d: &mut Dialog) -> bool {
    let mut enter = false;
    match f.shown() {
        OpTab::Tool => {
            crate::ui_kit::section(ui, "cam_op_tool", "Tool", true, |ui| {
                if f.local_tools.is_none() {
                    f.local_tools = Some(local_tools(app));
                }
                let choices = library_choices(app, "Custom tool", f.local_tools.as_deref().unwrap_or_default());
                let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
                let was = f.library;
                choice_row(ui, "From Library", "cam_op_library", &mut f.library, &choices);
                if f.library != was
                    && let Some((_, t)) = picked_tool(app, f).map(|(l, t)| (l.map(str::to_string), t.clone()))
                {
                    // The tool's own passes come with it, as its feeds and speeds do.
                    if let Some(v) = t.extra.stepover {
                        f.stepover = shown_len(app, v);
                    }
                    if let Some(v) = t.extra.stepdown {
                        // Its stepdown waits in Multiple Depths; picking a tool doesn't turn it on.
                        f.step_down = shown_len(app, v);
                    }
                    f.tool = tool_fields(app, &t);
                }
                tool_rows(app, ui, &mut f.tool, &mut enter, true);
            });
            // Fusion's Feed & Speed and Coolant: the picked tool's, changed here for this
            // operation only.
            crate::dialogs_tool_library::cutting_data(app, ui, &mut f.tool, true);
            enter |= text_row(ui, "Name", &mut f.name, "").0;
        }
        // 3D: the machining boundary and rest machining (`dialogs_cam_3d`).
        OpTab::Geometry if matches!(f.op, Op::Surface(_)) => {
            enter |= crate::dialogs_cam_3d::geometry_rows(app, ui, &mut f.surface);
            crate::dialogs_cam_orientation::rows(app, ui, &mut f.orientation, d, orientation_picks(f.op));
        }
        OpTab::Geometry => {
            // The picks are drawn above (see `shown_picks`); below them, how they group into
            // chains, as Fusion's contour selection.
            // Fusion's: the section, its Select row, then the list with its toolbar.
            let title = match f.op {
                Op::Face => "Stock Contours",
                op if op.at_circles() => "Hole Selection",
                _ => "Geometry",
            };
            crate::ui_kit::section(ui, "cam_op_chains", title, true, |ui| {
                // Holes keep the pick list; chains get Fusion's Select button over their list.
                if f.op.at_circles() && !d.inputs.is_empty() {
                    crate::dialogs::input_rows_range(d, ui, &app.session, app.preferences.origin_plane_names, 0..1);
                }
                let setup = d.extra.get("setup").and_then(Value::as_u64);
                let active = d.active == 0;
                if !f.op.at_circles()
                    && let Some(input) = d.inputs.first_mut()
                {
                    let label = input.label;
                    if crate::dialogs_cam_chains::select_row(app, ui, label, active, &mut f.chains, input) {
                        d.active = 0;
                    }
                    let Some(input) = d.inputs.first_mut() else { return };
                    crate::dialogs_cam_chains::sync(app, &mut f.chains, input);
                    crate::dialogs_cam_chains::close_loop(app, &mut f.chains, input, setup);
                    enter |= crate::dialogs_cam_chains::rows(app, ui, &mut f.chains, input, f.op == Op::Contour, app.viewport.dialog_rect);
                }
            });
            if f.op == Op::Contour {
                // Fusion's: the open ends run on along their tangents, on the Geometry tab.
                enter |= expr_row(ui, "Tangential Extension Distance", &mut f.more.tangential_extension);
                // Fusion's Tabs: a checkbox heading; its rows show when on.
                ui.add_space(solidcraft_theme::Tokens::get().space_4);
                let mut on = f.tabs.trim().parse::<f64>().is_ok_and(|n| n > 0.0);
                if ui.checkbox(&mut on, egui::RichText::new(app.tr_label("Tabs")).strong()).changed() {
                    f.tabs = if on { "4".into() } else { "0".into() };
                }
                if on {
                    enter |= text_row(ui, "Number of Tabs", &mut f.tabs, "4").0;
                }
            }
            // Fusion's Tool Orientation, last on the Geometry tab.
            crate::dialogs_cam_orientation::rows(app, ui, &mut f.orientation, d, orientation_picks(f.op));
        }
        OpTab::Heights => {
            let op = f.op;
            height_row(app, ui, "Clearance Height", "clearance", op, &mut f.clearance, &mut enter);
            height_row(app, ui, "Retract Height", "retract", op, &mut f.retract, &mut enter);
            if shows_feed(op) {
                height_row(app, ui, "Feed Height", "feed", op, &mut f.feed, &mut enter);
            }
            if shows_top_bottom(op) {
                height_row(app, ui, "Top Height", "top", op, &mut f.top, &mut enter);
                height_row(app, ui, "Bottom Height", "bottom", op, &mut f.bottom, &mut enter);
            }
        }
        OpTab::Passes => {
            let tr = |l: &str| app.tr_label(l).to_string();
            let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
            // A section with a checkbox in its heading, as Fusion's Roughing Passes, Multiple
            // Depths, Stock to Leave, Smoothing and Feed Optimization: its rows show when on.
            let switched = |ui: &mut egui::Ui, label: &str, on: &mut bool| {
                ui.add_space(4.0);
                ui.checkbox(on, egui::RichText::new(app.tr_label(label)).strong());
            };
            let contour = f.op == Op::Contour;
            let climb_conventional = [app.tr_label("Climb"), app.tr_label("Conventional")];
            let m = &mut f.more;
            crate::ui_kit::section(ui, "cam_op_passes", "Passes", true, |ui| {
                match f.op {
                    // Fusion's 2D Contour: compensation, then the finishing passes, then how
                    // the path meets corners and ends.
                    Op::Contour => {
                        enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                        icon_choice(
                            ui,
                            "Sideways Compensation",
                            "cam_sideways",
                            &mut f.direction,
                            &[app.tr_label("Left"), app.tr_label("Right")],
                            &["offset", "offset"],
                        );
                        let comps: Vec<String> = COMPENSATIONS.iter().map(|c| tr(c.1)).collect();
                        let comps: Vec<&str> = comps.iter().map(String::as_str).collect();
                        icon_choice(
                            ui,
                            "Compensation Type",
                            "cam_compensation",
                            &mut f.compensation,
                            &comps,
                            &["cam_post", "cam_machine_library", "cam_tool_library", "cam_tool_library", ""],
                        );
                        choice_row(ui, "Side", "cam_side", &mut f.side, &[app.tr_label("Outside"), app.tr_label("Inside"), app.tr_label("On")]);
                        enter |= expr_row(ui, "Minimum Cutting Radius", &mut m.min_cutting_radius);
                        enter |= expr_row(ui, "Finishing Smoothing Deviation", &mut m.finishing_smoothing);
                        // Fusion's: a checkbox whose rows are the finishing passes' own.
                        check(ui, "Multiple Finishing Passes", &mut f.finishing_on);
                        if f.finishing_on {
                            enter |= text_row(ui, "Number of Finishing Passes", &mut f.finishing_count, "2").0;
                            enter |= expr_row(ui, "Finishing Stepover", &mut f.finishing_stepover);
                            check(ui, "Leads on All Finishing Passes", &mut m.leads_all_finishing);
                            enter |= text_row(ui, "Finish Feedrate", &mut f.finish_feed, &f.tool.feed.clone()).0;
                            check(ui, "Repeat Finishing Pass", &mut f.repeat_finishing);
                            enter |= expr_row(ui, "Finishing Overlap", &mut m.finishing_overlap);
                        }
                        enter |= expr_row(ui, "Lead End Distance", &mut m.lead_end_distance);
                        // Fusion's: how the computer's path goes round corners; the control's
                        // compensation has its own.
                        if f.compensation == 0 {
                            let corners: Vec<String> = CORNERS.iter().map(|c| tr(c.1)).collect();
                            let corners: Vec<&str> = corners.iter().map(String::as_str).collect();
                            icon_choice(ui, "Outer Corner Mode", "cam_corner", &mut m.outer_corner, &corners, &["fillet", "corner_join", "extend"]);
                        }
                        check(ui, "Preserve Order", &mut m.preserve_order);
                        check(ui, "Both Ways", &mut m.both_ways);
                    }
                    // Fusion's Face: the rows' direction and reach, then their spacing.
                    Op::Face => {
                        enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                        enter |= text_row(ui, "Pass Direction (degrees)", &mut m.pass_direction, "0").0;
                        enter |= expr_row(ui, "Pass Extension", &mut m.pass_extension);
                        enter |= expr_row(ui, "Stock Offset", &mut m.stock_offset);
                        enter |= expr_row(ui, "Stepover", &mut f.stepover);
                        // Both Ways first: the rows go back and forth, as Fusion's default.
                        let mut way = if m.both_ways { 0 } else { 1 + f.direction.min(1) };
                        icon_choice(
                            ui,
                            "Direction",
                            "cam_face_direction",
                            &mut way,
                            &[app.tr_label("Both Ways"), climb_conventional[0], climb_conventional[1]],
                            &["cam_face", "cam_2d_contour", "cam_2d_contour"],
                        );
                        m.both_ways = way == 0;
                        if way > 0 {
                            f.direction = way - 1;
                        }
                    }
                    // Fusion's 2D Adaptive: the load first, the ways it may cut, then direction.
                    Op::Adaptive => {
                        enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                        enter |= expr_row(ui, "Optimal Load", &mut f.stepover);
                        check(ui, "Both Ways", &mut m.both_ways);
                        enter |= expr_row(ui, "Minimum Cutting Radius", &mut m.min_cutting_radius);
                        check(ui, "Use Slot Clearing", &mut m.slot_clearing_on);
                        if m.slot_clearing_on {
                            enter |= expr_row(ui, "Slot Clearing Width", &mut m.slot_clearing);
                        }
                        icon_choice(ui, "Direction", "cam_direction", &mut f.direction, &climb_conventional, &["cam_2d_contour", "cam_2d_contour"]);
                    }
                    // Fusion's 2D Pocket: direction, then the stepover and the shape of the passes.
                    Op::Pocket => {
                        enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                        icon_choice(ui, "Direction", "cam_direction", &mut f.direction, &climb_conventional, &["cam_2d_contour", "cam_2d_contour"]);
                        enter |= crate::cam_field_menu::expr_row_as(ui, "Maximum Stepover", "Pocket Maximum Stepover", &mut f.stepover);
                        check(ui, "Use Morphed Spiral Machining", &mut m.morphed_spiral);
                        check(ui, "Allow Stepover Cusps", &mut m.stepover_cusps);
                        enter |= expr_row(ui, "Smoothing Deviation", &mut m.roughing_smoothing);
                    }
                    Op::Drill | Op::Thread => {}
                    _ => {
                        icon_choice(ui, "Direction", "cam_direction", &mut f.direction, &climb_conventional, &["cam_2d_contour", "cam_2d_contour"]);
                    }
                }
                // 3D Adaptive's stepover is its load, as Fusion names it.
                match f.op {
                    Op::Circular => enter |= expr_row(ui, "Stepover", &mut f.stepover),
                    Op::Surface(Surface3dMethod::Adaptive) => enter |= expr_row(ui, "Optimal Load", &mut f.stepover),
                    Op::Surface(_) => enter |= expr_row(ui, "Stepover", &mut f.stepover),
                    _ => {}
                }
                // 3D: the mesh's tolerance, the passes' direction and the slope that limits them.
                if let Op::Surface(m) = f.op {
                    enter |= expr_row(ui, "Tolerance", &mut f.tolerance);
                    if matches!(m, Surface3dMethod::Parallel | Surface3dMethod::SteepShallow) {
                        enter |= text_row(ui, "Pass Direction (degrees)", &mut f.surface_angle, "0").0;
                    }
                    let slope = match m {
                        Surface3dMethod::Parallel => Some(("Steepest Slope (degrees)", "90")),
                        Surface3dMethod::Contour => Some(("Shallowest Slope (degrees)", "0")),
                        Surface3dMethod::SteepShallow => Some(("Threshold Slope (degrees)", "45")),
                        _ => None,
                    };
                    if let Some((label, hint)) = slope {
                        enter |= text_row(ui, label, &mut f.surface_slope, hint).0;
                    }
                    enter |= crate::dialogs_cam_3d::passes_rows(app, ui, m, &mut f.surface);
                }
                match f.op {
                    Op::Drill => {
                        // Fusion's cycles in its order, each named for what the tool does.
                        let cycles: Vec<&str> = DRILL_CYCLES.iter().map(|(_, l)| app.tr_label(l)).collect();
                        let mut shown = DRILL_CYCLES.iter().position(|(k, _)| *k == f.peck).unwrap_or(0);
                        choice_row(ui, "Cycle Type", "cam_cycle", &mut shown, &cycles);
                        f.peck = DRILL_CYCLES.get(shown).map_or(0, |(k, _)| *k);
                        if matches!(f.peck, 2 | 4) {
                            enter |= text_row(ui, "Dwell (s)", &mut f.dwell, "0.5").0;
                        }
                        if f.peck == 3 {
                            enter |= expr_row(ui, "Pitch", &mut f.pitch);
                            check(ui, "Left-hand", &mut f.left_hand);
                        }
                    }
                    Op::Thread => {
                        enter |= expr_row(ui, "Pitch", &mut f.pitch);
                        check(ui, "Left-hand", &mut f.left_hand);
                        check(ui, "External thread", &mut f.external);
                    }
                    Op::Bore => enter |= expr_row(ui, "Helix Pitch", &mut f.pitch),
                    Op::Circular => check(ui, "Boss", &mut f.boss),
                    Op::Trace => {
                        choice_row(ui, "Side", "cam_trace_side", &mut f.side, &[app.tr_label("On"), app.tr_label("Left"), app.tr_label("Right")]);
                    }
                    Op::Chamfer => {
                        f.side = f.side.min(1);
                        choice_row(ui, "Side", "cam_chamfer_side", &mut f.side, &[app.tr_label("Outside"), app.tr_label("Inside")]);
                        enter |= expr_row(ui, "Chamfer Width", &mut f.width);
                        enter |= expr_row(ui, "Tip Offset", &mut f.tip_offset);
                    }
                    _ => {}
                }
            });
            if contour {
                switched(ui, "Roughing Passes", &mut f.roughing_on);
                if f.roughing_on {
                    enter |= expr_row(ui, "Maximum Stepover", &mut f.roughing_stepover);
                    enter |= expr_row(ui, "Smoothing Deviation", &mut m.roughing_smoothing);
                    enter |= text_row(ui, "Number of Stepovers", &mut f.roughing_count, "1").0;
                }
            }
            // Fusion's 2D Pocket: its finishing passes at the walls, a heading of their own.
            if f.op == Op::Pocket {
                switched(ui, "Finishing Passes", &mut f.finishing_on);
                if f.finishing_on {
                    enter |= text_row(ui, "Number of Finishing Passes", &mut f.finishing_count, "1").0;
                    enter |= expr_row(ui, "Finishing Stepover", &mut f.finishing_stepover);
                    check(ui, "Leads on All Finishing Passes", &mut m.leads_all_finishing);
                    enter |= text_row(ui, "Finish Feedrate", &mut f.finish_feed, &f.tool.feed.clone()).0;
                    check(ui, "Repeat Finishing Pass", &mut f.repeat_finishing);
                    enter |= expr_row(ui, "Finishing Overlap", &mut m.finishing_overlap);
                }
                check(ui, "Preserve Order", &mut m.preserve_order);
            }
            if !matches!(f.op, Op::Drill | Op::Bore | Op::Thread | Op::Chamfer) {
                switched(ui, "Multiple Depths", &mut f.multiple_depths);
                if f.multiple_depths {
                    enter |= expr_row(ui, "Maximum Roughing Stepdown", &mut f.step_down);
                    if f.op != Op::Face {
                        enter |= text_row(ui, "Finishing Stepdowns", &mut m.finishing_step_downs, "0").0;
                        enter |= expr_row(ui, "Finishing Stepdown", &mut f.finishing_step_down);
                    }
                    if matches!(f.op, Op::Contour | Op::Pocket) {
                        enter |= text_row(ui, "Wall Taper Angle (deg)", &mut m.wall_taper, "0").0;
                    }
                    if contour {
                        let approaches: Vec<String> = APPROACHES.iter().map(|a| tr(a.1)).collect();
                        let approaches: Vec<&str> = approaches.iter().map(String::as_str).collect();
                        choice_row(ui, "Approach Mode", "cam_approach", &mut m.approach, &approaches);
                        check(ui, "Finish Only at Final Depth", &mut m.finish_final_only);
                        check(ui, "Rough Final", &mut m.rough_final);
                    }
                    check(ui, "Use Even Stepdowns", &mut m.even_step_downs);
                    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
                        check(ui, "Order by Depth", &mut m.order_by_depth);
                    }
                    if f.op == Op::Adaptive {
                        check(ui, "Order by Area", &mut m.order_by_area);
                    }
                    if contour {
                        check(ui, "Order by Islands", &mut m.order_by_islands);
                        if m.order_by_islands {
                            enter |= expr_row(ui, "Stock On Islands", &mut m.stock_on_islands);
                        }
                    }
                    if contour && f.roughing_on || f.op == Op::Pocket {
                        check(ui, "Order by Step", &mut m.order_by_step);
                    }
                    if contour {
                        check(ui, "Use Thin Wall", &mut m.thin_wall);
                    }
                }
            }
            if matches!(f.op, Op::Bore | Op::Circular | Op::Slot) {
                switched(ui, "Stock to Leave", &mut m.stock_to_leave);
                if m.stock_to_leave {
                    enter |= expr_row(ui, "Radial Stock to Leave", &mut f.stock_to_leave);
                }
            }
            // A face leaves stock on the floor only.
            if f.op == Op::Face {
                switched(ui, "Stock to Leave", &mut m.stock_to_leave);
                if m.stock_to_leave {
                    enter |= expr_row(ui, "Axial Stock to Leave", &mut m.axial_stock);
                }
            }
            if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
                switched(ui, "Stock to Leave", &mut m.stock_to_leave);
                if m.stock_to_leave {
                    enter |= expr_row(ui, "Radial Stock to Leave", &mut f.stock_to_leave);
                    enter |= expr_row(ui, "Axial Stock to Leave", &mut m.axial_stock);
                }
                switched(ui, "Smoothing", &mut m.smoothing);
                if m.smoothing {
                    enter |= expr_row(ui, "Smoothing Tolerance", &mut m.smoothing_tolerance);
                }
                switched(ui, "Feed Optimization", &mut m.feed_optimization);
                if m.feed_optimization {
                    enter |= text_row(ui, "Maximum Directional Change", &mut m.max_angle, "25").0;
                    enter |= expr_row(ui, "Reduced Feed Radius", &mut m.reduced_radius);
                    enter |= expr_row(ui, "Reduced Feed Distance", &mut m.reduced_distance);
                    enter |= text_row(ui, "Reduced Feedrate", &mut m.reduced_feed, "").0;
                    check(ui, "Only Inner Corners", &mut m.inner_only);
                }
            }
        }
        OpTab::Linking => {
            let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
            if f.op != Op::Drill {
                crate::ui_kit::section(ui, "cam_op_linking", "Linking", true, |ui| {
                    let modes = [
                        app.tr_label("Preserve rapid movement"),
                        app.tr_label("Preserve axial and radial rapid movement"),
                        app.tr_label("Preserve axial rapid movement"),
                        app.tr_label("Preserve radial rapid movement"),
                        app.tr_label("Preserve single axis rapid movement"),
                        app.tr_label("Always use high feed"),
                    ];
                    icon_choice(ui, "High Feedrate Mode", "cam_high_feed", &mut f.high_feed, &modes, &["cam_leads_links"; 6]);
                    check(ui, "Allow Rapid Retract", &mut f.allow_rapid_retract);
                    if f.op == Op::Face {
                        check(ui, "Keep Tool Down", &mut f.keep_tool_down);
                        if f.keep_tool_down {
                            enter |= expr_row(ui, "Maximum Stay-Down Distance", &mut f.stay_down_distance);
                        }
                        check(ui, "Extend Before Retract", &mut f.extend_before_retract);
                    }
                    if f.op == Op::Contour {
                        enter |= expr_row(ui, "Safe Distance", &mut f.safe_distance);
                        check(ui, "Keep Tool Down", &mut f.keep_tool_down);
                        // Fusion's: only while the tool stays down.
                        if f.keep_tool_down {
                            enter |= expr_row(ui, "Maximum Stay-Down Distance", &mut f.stay_down_distance);
                        }
                        enter |= expr_row(ui, "Lift Height", &mut f.lift_height);
                    }
                });
            }
            if f.op == Op::Face {
                crate::ui_kit::section(ui, "cam_op_leads", "Leads & Transitions", true, |ui| {
                    check(ui, "Lead-In (Entry)", &mut f.lead_in);
                    if f.lead_in {
                        enter |= expr_row(ui, "Vertical Lead-In Radius", &mut f.vertical_radius);
                    }
                    check(ui, "Lead-Out (Exit)", &mut f.lead_out_on);
                    if f.lead_out_on {
                        check(ui, "Same as Lead-In", &mut f.lead_out_same);
                        if !f.lead_out_same {
                            enter |= expr_row(ui, "Lead-Out Radius", &mut f.lead_out_radius);
                        }
                    }
                    let kinds: Vec<&str> = ["No contact", "Straight line", "Shortest path", "Smooth"].iter().map(|k| app.tr_label(k)).collect();
                    icon_choice(ui, "Transition Type", "cam_transition", &mut f.transition, &kinds, &["", "line", "cam_leads_links", "arc_tangent"]);
                });
            }
            if f.op == Op::Contour {
                crate::ui_kit::section(ui, "cam_op_leads", "Leads & Transitions", true, |ui| {
                    check(ui, "Lead-In (Entry)", &mut f.lead_in);
                    if f.lead_in {
                        enter |= expr_row(ui, "Horizontal Lead-In Radius", &mut f.lead_radius);
                        enter |= text_row(ui, "Lead-In Sweep Angle", &mut f.lead_sweep, "90").0;
                        enter |= expr_row(ui, "Linear Lead-In Distance", &mut f.lead_length);
                        check(ui, "Perpendicular", &mut f.lead_perpendicular);
                        enter |= expr_row(ui, "Vertical Lead-In Radius", &mut f.vertical_radius);
                    }
                    check(ui, "Lead-Out (Exit)", &mut f.lead_out_on);
                    if f.lead_out_on {
                        check(ui, "Same as Lead-In", &mut f.lead_out_same);
                        if !f.lead_out_same {
                            enter |= expr_row(ui, "Lead-Out Radius", &mut f.lead_out_radius);
                            enter |= expr_row(ui, "Linear Lead-Out Distance", &mut f.lead_out_length);
                        }
                    }
                });
            }
            if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive | Op::Slot | Op::Trace | Op::Engrave) {
                // Fusion's Ramp: a switched section; off, the tool plunges.
                let mut ramp = f.entry > 0;
                ui.add_space(4.0);
                ui.checkbox(&mut ramp, egui::RichText::new(app.tr_label("Ramp")).strong());
                f.entry = match (ramp, f.entry) {
                    (false, _) => 0,
                    (true, 0) => 1,
                    (true, e) => e,
                };
                if ramp {
                    let mut kind = f.entry - 1;
                    icon_choice(ui, "Ramp Type", "cam_ramp_type", &mut kind, &[app.tr_label("Ramp"), app.tr_label("Helix")], &["cam_ramp", "coil"]);
                    f.entry = kind.min(1) + 1;
                    enter |= text_row(ui, "Ramping Angle (deg)", &mut f.ramp_angle, "2").0;
                    if f.entry == 2 {
                        enter |= expr_row(ui, "Helix Radius", &mut f.helix_radius);
                    }
                }
            }
            // The Positions section (Predrill, Preferred Lead-In and Exit) comes after, drawn with
            // the dialog's picks (see `rows`).
            if f.op == Op::Drill {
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
        Cam::Pattern(f) => crate::dialogs_cam_items::pattern_commands(app, f, extra),
        Cam::Manual(f) => Ok(crate::dialogs_cam_items::manual_commands(f, extra)),
        Cam::Turning(f) => crate::dialogs_turning::commands(app, f, extra),
        Cam::Cutting(f) => crate::dialogs_cutting::commands(app, f, inputs, extra),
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
    let wcs = f.wcs();
    args.insert("wcs_mode".into(), json!(wcs.id()));
    if wcs == WcsMode::Model {
        args.insert("orientation_z".into(), json!(f.orientation.z.id()));
        args.insert("orientation_x".into(), json!(f.orientation.x.id()));
    }
    if let Some(first) = wcs_picks(wcs) {
        for (k, key) in ["wcs_first", "wcs_second"].into_iter().enumerate() {
            let pick = match crate::selection::items(inputs, first + k).first() {
                Some(sel) => crate::dialogs::construct_ref(app, sel)?,
                None => json!({}),
            };
            args.insert(key.into(), pick);
        }
        args.insert("wcs_flip_first".into(), json!(f.flip_first));
        args.insert("wcs_flip_second".into(), json!(f.flip_second));
    }
    if wcs == WcsMode::CoordinateSystem {
        let path = match crate::selection::items(inputs, PICK_CSYS).first() {
            Some(Sel::Occurrence { path }) => path.clone(),
            _ => Vec::new(),
        };
        args.insert("wcs_placement".into(), json!(path));
    }
    let names = |pick: usize| -> Vec<String> {
        crate::selection::items(inputs, pick)
            .iter()
            .filter_map(|s| match s {
                Sel::Body { name } => Some(name.clone()),
                _ => None,
            })
            .collect()
    };
    args.insert("bodies".into(), json!(names(PICK_MODEL)));
    args.insert("fixtures".into(), json!(names(PICK_FIXTURES)));
    length_arg(app, &mut args, "fixture_radial", "Radial Clearance", &f.fixture_radial)?;
    length_arg(app, &mut args, "fixture_axial", "Axial Clearance", &f.fixture_axial)?;
    let origin_on = match f.origin() {
        OriginOn::Stock => "stock",
        OriginOn::Model => "model",
        OriginOn::Point => "point",
        OriginOn::ModelOrigin => "model_origin",
    };
    args.insert("origin_on".into(), json!(origin_on));
    if let Some(p) = StockPoint::ALL.get(f.origin_level.min(1) * 9 + f.origin_point.min(8)) {
        args.insert("origin".into(), json!(p.id()));
    }
    // A vertex, an edge (its middle, or a circle's centre) or a face, followed as the model changes.
    if f.origin() == OriginOn::Point && wcs != WcsMode::CoordinateSystem {
        match crate::selection::items(inputs, PICK_ORIGIN).first() {
            Some(sel) => {
                args.insert("origin_pick".into(), crate::dialogs::construct_ref(app, sel)?);
            }
            None => return Err(app.tr_by_id("ui.cam.pick_origin").to_string()),
        }
    }
    let mode = f.mode();
    args.insert("stock_mode".into(), json!(mode.id()));
    if let Some(m) = f.materials.get(f.material) {
        args.insert("stock_material".into(), json!(m));
    }
    // Only the fields the mode shows: a hidden field never stops OK.
    let offset_mode = OFFSET_MODES.get(f.offset_mode).map_or(StockOffsetMode::SidesAndTopBottom, |m| m.1);
    if matches!(mode, StockMode::RelativeBox | StockMode::RelativeCylinder | StockMode::RelativeTube) {
        length_arg(app, &mut args, "stock_side", "Stock Side Offset", &f.stock_side)?;
        length_arg(app, &mut args, "stock_top", "Stock Top Offset", &f.stock_top)?;
        length_arg(app, &mut args, "stock_bottom", "Stock Bottom Offset", &f.stock_bottom)?;
    }
    if mode == StockMode::RelativeBox {
        let id = match offset_mode {
            StockOffsetMode::SidesAndTopBottom => "sides_and_top_bottom",
            StockOffsetMode::TopBottom => "top_bottom",
            StockOffsetMode::None => "none",
        };
        args.insert("stock_offset_mode".into(), json!(id));
    }
    if matches!(mode, StockMode::RelativeBox | StockMode::FixedBox) || mode.is_round() {
        let text = if f.round_up.trim().is_empty() { "0" } else { f.round_up.as_str() };
        length_arg(app, &mut args, "stock_round_up", "Round Up to Nearest", text)?;
    }
    let position = |k: usize| ["centre", "low", "high"].get(f.position[k]).copied().unwrap_or("centre");
    let offset = |k: usize| -> Result<f64, String> {
        if f.position[k] == 0 || f.position_offset[k].trim().is_empty() {
            return Ok(0.0);
        }
        mm(app, &f.position_offset[k]).ok_or_else(|| format!("{}: {}", app.tr_label("Offset"), f.position_offset[k]))
    };
    if mode.is_round() {
        let axis = match crate::selection::items(inputs, PICK_STOCK_AXIS).first() {
            Some(sel) if f.select_axis => crate::dialogs::construct_ref(app, sel)?,
            _ => json!({}),
        };
        args.insert("stock_axis".into(), axis);
    }
    match mode {
        StockMode::FixedBox => {
            let labels = ["Width (X)", "Depth (Y)", "Height (Z)"];
            let mut size = [0.0; 3];
            for k in 0..3 {
                size[k] = mm(app, &f.stock_size[k]).ok_or_else(|| format!("{}: {}", app.tr_label(labels[k]), f.stock_size[k]))?;
            }
            args.insert("stock_size".into(), json!(size));
            args.insert("stock_position".into(), json!([position(0), position(1), position(2)]));
            args.insert("stock_position_offset".into(), json!([offset(0)?, offset(1)?, offset(2)?]));
            args.insert("stock_ground".into(), json!(f.ground));
        }
        StockMode::Cylinder | StockMode::Tube => {
            let need = |text: &str, label: &str| -> Result<f64, String> { mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label))) };
            args.insert("stock_diameter".into(), json!(need(&f.stock_diameter, "Stock Diameter")?));
            args.insert("stock_height".into(), json!(need(&f.stock_height, "Length")?));
            args.insert("stock_position".into(), json!(["centre", "centre", position(2)]));
            args.insert("stock_position_offset".into(), json!([0.0, 0.0, offset(2)?]));
        }
        StockMode::RelativeCylinder | StockMode::RelativeTube => {
            // Fitted round the model.
            args.insert("stock_diameter".into(), json!(0.0));
            args.insert("stock_height".into(), json!(0.0));
        }
        StockMode::FromSolid | StockMode::FromBoundingSolid => match crate::selection::items(inputs, PICK_STOCK).first() {
            Some(Sel::Body { name }) => {
                args.insert("stock_body".into(), json!(name));
            }
            _ => return Err(app.tr_by_id("ui.cam.pick_stock").to_string()),
        },
        StockMode::RelativeBox | StockMode::FromPrecedingSetup => {}
    }
    if mode.is_tube() {
        length_arg(app, &mut args, "stock_inner_diameter", "Stock Inner Diameter", &f.stock_inner)?;
        if !args.contains_key("stock_inner_diameter") {
            return Err(format!("{}: {}", app.tr_label("Stock Inner Diameter"), f.stock_inner));
        }
    }
    args.insert("program".into(), json!(f.program.trim()));
    args.insert("comment".into(), json!(f.comment));
    let offset: u8 = f.work_offset.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("WCS Offset"), f.work_offset))?;
    args.insert("work_offset".into(), json!(offset));
    let count: u8 = if f.multiple_offsets {
        f.work_offsets.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Number of WCS Offsets"), f.work_offsets))?
    } else {
        1
    };
    args.insert("work_offsets".into(), json!(count));
    args.insert("by_operation".into(), json!(f.offset_order == 0));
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

/// The rest of the Passes tab as `more_passes` (a length left empty or 0 is unset).
fn more_passes_args(app: &SolveApp, f: &OperationForm) -> Result<Value, String> {
    let m = &f.more;
    let mut out = Map::new();
    let mut len = |key: &str, label: &str, text: &str, on: bool| -> Result<(), String> {
        if !on || text.trim().is_empty() {
            return Ok(());
        }
        let v = mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))?;
        if v > 0.0 {
            out.insert(key.into(), json!(v));
        }
        Ok(())
    };
    let contour = f.op == Op::Contour;
    let (face, pocket, adaptive) = (f.op == Op::Face, f.op == Op::Pocket, f.op == Op::Adaptive);
    let depths = f.multiple_depths;
    len("min_cutting_radius", "Minimum Cutting Radius", &m.min_cutting_radius, contour || adaptive)?;
    len("finishing_smoothing", "Finishing Smoothing Deviation", &m.finishing_smoothing, contour)?;
    len("finishing_overlap", "Finishing Overlap", &m.finishing_overlap, (contour || pocket) && f.finishing_on)?;
    len("lead_end_distance", "Lead End Distance", &m.lead_end_distance, contour)?;
    len("tangential_extension", "Tangential Extension Distance", &m.tangential_extension, contour)?;
    len("roughing_smoothing", "Smoothing Deviation", &m.roughing_smoothing, contour && f.roughing_on || pocket)?;
    len("pass_extension", "Pass Extension", &m.pass_extension, face)?;
    len("stock_offset", "Stock Offset", &m.stock_offset, face)?;
    len("slot_clearing", "Slot Clearing Width", &m.slot_clearing, adaptive && m.slot_clearing_on)?;
    len("stock_on_islands", "Stock On Islands", &m.stock_on_islands, contour && depths && m.order_by_islands)?;
    len("axial_stock", "Axial Stock to Leave", &m.axial_stock, m.stock_to_leave)?;
    len("smoothing", "Smoothing Tolerance", &m.smoothing_tolerance, m.smoothing)?;
    if contour {
        out.insert("outer_corner".into(), json!(CORNERS.get(m.outer_corner).map_or("roll", |c| c.0)));
    }
    if contour || pocket {
        out.insert("preserve_order".into(), json!(m.preserve_order));
        out.insert("leads_all_finishing".into(), json!(m.leads_all_finishing && f.finishing_on));
    }
    if contour || face || adaptive {
        out.insert("both_ways".into(), json!(m.both_ways));
    }
    if face {
        let angle: f64 = m.pass_direction.trim().trim_end_matches("deg").trim().parse().unwrap_or(0.0);
        if angle != 0.0 {
            out.insert("pass_direction".into(), json!(angle));
        }
    }
    if pocket {
        out.insert("morphed_spiral".into(), json!(m.morphed_spiral));
        out.insert("stepover_cusps".into(), json!(m.stepover_cusps));
    }
    if depths && !face {
        let n: u32 = if m.finishing_step_downs.trim().is_empty() {
            0
        } else {
            m.finishing_step_downs.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Finishing Stepdowns"), m.finishing_step_downs))?
        };
        // Sent even when 0: none, as Fusion's (the engine reads a missing count as one).
        out.insert("finishing_step_downs".into(), json!(n));
        out.insert("uneven_step_downs".into(), json!(!m.even_step_downs));
        if contour || pocket {
            let taper: f64 = m.wall_taper.trim().parse().unwrap_or(0.0);
            if taper > 0.0 {
                out.insert("wall_taper".into(), json!(taper));
            }
        }
        if pocket || adaptive {
            out.insert("order_by_depth".into(), json!(m.order_by_depth));
        }
        if pocket {
            out.insert("order_by_step".into(), json!(m.order_by_step));
        }
        if adaptive {
            out.insert("order_by_area".into(), json!(m.order_by_area));
        }
        if contour {
            out.insert("approach".into(), json!(APPROACHES.get(m.approach).map_or("along_wall", |a| a.0)));
            out.insert("finish_final_only".into(), json!(m.finish_final_only));
            out.insert("no_rough_final".into(), json!(!m.rough_final));
            out.insert("order_by_depth".into(), json!(m.order_by_depth));
            out.insert("no_order_by_islands".into(), json!(!m.order_by_islands));
            out.insert("order_by_step".into(), json!(m.order_by_step && f.roughing_on));
            out.insert("thin_wall".into(), json!(m.thin_wall));
        }
    }
    if m.feed_optimization {
        let angle: f64 = m.max_angle.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Maximum Directional Change"), m.max_angle))?;
        let length = |label: &str, text: &str| mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label)));
        let feed = crate::dialogs_tool_library::feed_mm(app, &m.reduced_feed)
            .ok_or_else(|| format!("{}: {}", app.tr_label("Reduced Feedrate"), m.reduced_feed))?;
        out.insert(
            "feed_optimization".into(),
            json!({
                "max_angle": angle,
                "radius": length("Reduced Feed Radius", &m.reduced_radius)?,
                "distance": length("Reduced Feed Distance", &m.reduced_distance)?,
                "feed": feed,
                "inner_only": m.inner_only,
            }),
        );
    }
    Ok(Value::Object(out))
}

fn operation_command(app: &SolveApp, f: &OperationForm, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut args = Map::new();
    if !f.name.trim().is_empty() {
        args.insert("name".into(), json!(f.name.trim()));
    }
    // A library tool comes whole (its holder lengths, angles and offsets too); the fields then
    // change the operation's copy.
    // A computer library's tool goes into the design's library first, then comes whole.
    let mut first = Vec::new();
    if let Some((library, t)) = picked_tool(app, f) {
        if let Some(library) = library {
            first.push(("cam.tool.from_library".to_string(), json!({ "library": library, "numbers": [t.number] })));
        }
        args.insert("library_tool".into(), json!(t.number));
    }
    tool_args(app, &f.tool, &mut args, "tool_")?;
    number_arg::<u32>(app, &mut args, "tool_number", "Tool Number", &f.tool.number)?;
    number_arg::<u32>(app, &mut args, "flutes", "Flutes", &f.tool.flutes)?;
    length_arg(app, &mut args, "flute_length", "Flute Length", &f.tool.flute_length)?;
    number_arg::<f64>(app, &mut args, "rpm", "Spindle Speed (rpm)", f.tool.rpm.trim_end_matches("rpm").trim())?;
    for (key, label, text) in [("feed", "Cutting Feed (per minute)", &f.tool.feed), ("plunge_feed", "Plunge Feed (per minute)", &f.tool.plunge_feed)]
    {
        let v = crate::dialogs_tool_library::feed_mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))?;
        args.insert(key.into(), json!(v));
    }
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
    if !matches!(f.op, Op::Drill | Op::Bore | Op::Thread | Op::Chamfer) && f.multiple_depths {
        length_arg(app, &mut args, "step_down", "Maximum Step Down", &f.step_down)?;
    }
    if matches!(f.op, Op::Face | Op::Pocket | Op::Adaptive | Op::Circular) {
        length_arg(app, &mut args, "stepover", "Stepover", &f.stepover)?;
    }
    if let Op::Surface(m) = f.op {
        // Empty: the method's own stepover and slope.
        if !f.stepover.trim().is_empty() {
            length_arg(app, &mut args, "stepover", "Stepover", &f.stepover)?;
        }
        length_arg(app, &mut args, "tolerance", "Tolerance", &f.tolerance)?;
        if matches!(m, Surface3dMethod::Parallel | Surface3dMethod::SteepShallow) {
            number_arg::<f64>(app, &mut args, "angle", "Pass Direction (degrees)", f.surface_angle.trim())?;
        }
        if matches!(m, Surface3dMethod::Parallel | Surface3dMethod::Contour | Surface3dMethod::SteepShallow) && !f.surface_slope.trim().is_empty() {
            number_arg::<f64>(app, &mut args, "slope", "Slope (degrees)", f.surface_slope.trim())?;
        }
        crate::dialogs_cam_3d::args(app, m, &f.surface, &mut args)?;
    }
    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive | Op::Bore | Op::Circular | Op::Slot | Op::Surface(_)) {
        if f.more.stock_to_leave {
            length_arg(app, &mut args, "stock_to_leave", "Radial Stock to Leave", &f.stock_to_leave)?;
        } else {
            args.insert("stock_to_leave".into(), json!(0.0));
        }
    }
    if f.op == Op::Contour {
        args.insert("side".into(), json!(["outside", "inside", "on"].get(f.side).copied().unwrap_or("outside")));
        let tabs: u32 = f.tabs.trim().parse().unwrap_or(0);
        args.insert("tabs".into(), json!(tabs));
    }
    if f.op == Op::Drill {
        args.insert("peck".into(), json!(f.peck == 1));
        let cycle = ["drill", "drill", "dwell", "tap", "bore", "chip_break"].get(f.peck).copied().unwrap_or("drill");
        args.insert("cycle".into(), json!(cycle));
        if matches!(f.peck, 2 | 4) {
            number_arg::<f64>(app, &mut args, "dwell", "Dwell (s)", f.dwell.trim().trim_end_matches('s').trim())?;
        }
        if f.peck == 3 {
            length_arg(app, &mut args, "pitch", "Pitch", &f.pitch)?;
            args.insert("left_hand".into(), json!(f.left_hand));
        }
    } else if f.op != Op::Thread {
        args.insert("direction".into(), json!(if f.direction == 1 { "conventional" } else { "climb" }));
    }
    match f.op {
        Op::Thread => {
            length_arg(app, &mut args, "pitch", "Pitch", &f.pitch)?;
            args.insert("left_hand".into(), json!(f.left_hand));
            args.insert("external".into(), json!(f.external));
        }
        Op::Bore => length_arg(app, &mut args, "pitch", "Helix Pitch", &f.pitch)?,
        Op::Circular => {
            args.insert("boss".into(), json!(f.boss));
        }
        Op::Trace => {
            args.insert("side".into(), json!(["on", "left", "right"].get(f.side).copied().unwrap_or("on")));
        }
        Op::Chamfer => {
            args.insert("side".into(), json!(if f.side == 1 { "inside" } else { "outside" }));
            length_arg(app, &mut args, "width", "Chamfer Width", &f.width)?;
            length_arg(app, &mut args, "tip_offset", "Tip Offset", &f.tip_offset)?;
        }
        _ => {}
    }
    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive | Op::Slot | Op::Trace | Op::Engrave) {
        args.insert("entry".into(), json!(["plunge", "ramp", "helix"].get(f.entry).copied().unwrap_or("plunge")));
        if f.entry > 0 {
            number_arg::<f64>(app, &mut args, "ramp_angle", "Ramp Angle (degrees)", &f.ramp_angle)?;
        }
        if f.entry == 2 {
            length_arg(app, &mut args, "helix_radius", "Helix Radius", &f.helix_radius)?;
        }
    }
    if f.op == Op::Face {
        args.insert("keep_tool_down".into(), json!(f.keep_tool_down));
        if f.keep_tool_down {
            length_arg(app, &mut args, "stay_down_distance", "Maximum Stay-Down Distance", &f.stay_down_distance)?;
        }
        args.insert("extend_before_retract".into(), json!(f.extend_before_retract));
        args.insert("transition".into(), json!(CamTransition::ALL.get(f.transition).map_or("smooth", |t| t.id())));
        if f.lead_in && !f.vertical_radius.trim().is_empty() {
            length_arg(app, &mut args, "vertical_lead_radius", "Vertical Lead-In Radius", &f.vertical_radius)?;
        } else {
            args.insert("vertical_lead_radius".into(), json!(0.0));
        }
        let lead_out = match (f.lead_out_on, f.lead_out_same) {
            (false, _) => "off",
            (true, true) => "same",
            (true, false) => "own",
        };
        args.insert("lead_out".into(), json!(lead_out));
        if lead_out == "own" {
            length_arg(app, &mut args, "lead_out_radius", "Lead-Out Radius", &f.lead_out_radius)?;
        }
    }
    if f.op == Op::Contour {
        args.insert("lead_in".into(), json!(f.lead_in));
        if f.lead_in {
            length_arg(app, &mut args, "lead_radius", "Horizontal Lead-In Radius", &f.lead_radius)?;
            length_arg(app, &mut args, "lead_length", "Linear Lead-In Distance", &f.lead_length)?;
            let sweep: f64 = f
                .lead_sweep
                .trim()
                .trim_end_matches("deg")
                .trim()
                .parse()
                .map_err(|_| format!("{}: {}", app.tr_label("Lead-In Sweep Angle"), f.lead_sweep))?;
            args.insert("lead_sweep".into(), json!(sweep));
            args.insert("lead_perpendicular".into(), json!(f.lead_perpendicular));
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
        length_arg(app, &mut args, "safe_distance", "Safe Distance", &f.safe_distance)?;
        if f.keep_tool_down {
            length_arg(app, &mut args, "lift_height", "Lift Height", &f.lift_height)?;
            length_arg(app, &mut args, "stay_down_distance", "Maximum Stay-Down Distance", &f.stay_down_distance)?;
        }
        length_arg(app, &mut args, "tolerance", "Tolerance", &f.tolerance)?;
        args.insert("compensation".into(), json!(COMPENSATIONS.get(f.compensation).map_or("in_computer", |c| c.0)));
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
    }
    // Fusion's Passes tab starts with Tolerance on these too.
    if matches!(f.op, Op::Face | Op::Pocket | Op::Adaptive) {
        length_arg(app, &mut args, "tolerance", "Tolerance", &f.tolerance)?;
    }
    // 2D Pocket's Finishing Passes: kept with the operation.
    if f.op == Op::Pocket {
        if f.finishing_on {
            let n: u32 =
                f.finishing_count.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Number of Finishing Passes"), f.finishing_count))?;
            args.insert("finishing_passes".into(), json!(n));
            length_arg(app, &mut args, "finishing_stepover", "Finishing Stepover", &f.finishing_stepover)?;
            if f.finish_feed.trim().is_empty() {
                args.insert("finish_feed".into(), json!(0.0));
            } else {
                length_arg(app, &mut args, "finish_feed", "Finish Feedrate", &f.finish_feed)?;
            }
            args.insert("repeat_finishing".into(), json!(f.repeat_finishing));
        } else {
            args.insert("finishing_passes".into(), json!(1));
        }
    }
    if f.op == Op::Face {
        args.insert("more_passes".into(), more_passes_args(app, f)?);
    }
    if matches!(f.op, Op::Contour | Op::Pocket | Op::Adaptive) {
        let text = if f.multiple_depths { f.finishing_step_down.trim() } else { "" };
        if text.is_empty() {
            args.insert("finishing_step_down".into(), json!(0.0));
        } else {
            length_arg(app, &mut args, "finishing_step_down", "Finishing Stepdown", text)?;
        }
        args.insert("more_passes".into(), more_passes_args(app, f)?);
    }
    if f.op != Op::Drill {
        args.insert("multiple_depths".into(), json!(f.multiple_depths));
        let mode = solidcraft_engine::doc::cam::HighFeedMode::ALL.get(f.high_feed).copied().unwrap_or_default();
        args.insert("high_feed_mode".into(), json!(mode.id()));
        args.insert("allow_rapid_retract".into(), json!(f.allow_rapid_retract));
    }
    // Positions picked on the Linking tab (an edit sends them even when all were taken out).
    for (k, key) in [(1usize, "predrill_positions"), (2, "lead_in_positions"), (3, "exit_positions")] {
        let picked = crate::selection::items(inputs, k);
        if inputs.len() > k && (extra.contains_key("operation") || !picked.is_empty()) {
            // A point clicked on an edge or face is that point; anything else is its reference.
            let refs: Vec<Value> = picked
                .iter()
                .map(|sel| match sel {
                    Sel::Vertex { body, point } if body.is_empty() => Ok(json!({ "point": [point.x, point.y, point.z] })),
                    _ => crate::dialogs::construct_ref(app, sel),
                })
                .collect::<Result<_, _>>()?;
            args.insert(key.into(), json!(refs));
        }
    }
    // The tool's other feeds: 0 for one that follows the feed it comes from.
    let follows = f.tool.follows;
    for (key, label, text, follow) in [
        ("ramp_feed", "Ramp Feed (per minute)", &f.tool.ramp_feed, follows.ramp_feed),
        ("lead_in_feed", "Lead-In Feed (per minute)", &f.tool.lead_in_feed, follows.lead_in),
        ("lead_out_feed", "Lead-Out Feed (per minute)", &f.tool.lead_out_feed, follows.lead_out),
        ("transition_feed", "Transition feedrate", &f.tool.transition_feed, follows.transition),
    ] {
        if follow || text.trim().is_empty() {
            args.insert(key.into(), json!(0.0));
        } else {
            let v = crate::dialogs_tool_library::feed_mm(app, text).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))?;
            args.insert(key.into(), json!(v));
        }
    }
    if follows.ramp_spindle || f.tool.ramp_spindle.trim().is_empty() {
        args.insert("ramp_spindle_speed".into(), json!(0.0));
    } else {
        number_arg::<f64>(app, &mut args, "ramp_spindle_speed", "Ramp spindle speed (rpm)", f.tool.ramp_spindle.trim_end_matches("rpm").trim())?;
    }
    let coolant = crate::dialogs_tool_library::COOLANTS.get(f.tool.coolant).map_or("", |c| c.0);
    args.insert("coolant".into(), json!(coolant));
    // The picked profiles: one sketch's, by index. A 3D operation picks none: it machines the
    // setup's bodies within its machining boundary (`dialogs_cam_3d`).
    if !matches!(f.op, Op::Surface(_)) {
        let picked: Vec<(u64, usize)> = crate::selection::items(inputs, 0)
            .iter()
            .filter_map(|s| match s {
                Sel::Profile { sketch, index } => Some((*sketch, *index)),
                _ => None,
            })
            .collect();
        // The chains picked on the model (contour, pocket, adaptive), grouped as the dialog
        // shows them.
        let chains = if f.op.at_circles() {
            Vec::new()
        } else {
            let mut grouped = f.chains.clone();
            if let Some(input) = inputs.first() {
                crate::dialogs_cam_chains::sync(app, &mut grouped, &mut input.clone());
            }
            crate::dialogs_cam_chains::args(app, &grouped)?
        };
        let editing = extra.contains_key("operation");
        if !f.op.at_circles() && (editing || !chains.is_empty()) {
            args.insert("chains".into(), json!(chains));
        }
        match picked.first() {
            Some(&(sketch, _)) => {
                if picked.iter().any(|(s, _)| *s != sketch) {
                    return Err(app.tr_by_id("ui.cam.one_sketch").to_string());
                }
                args.insert("sketch".into(), json!(sketch));
                if !f.op.at_circles() {
                    args.insert("profiles".into(), json!(picked.iter().map(|(_, i)| *i).collect::<Vec<_>>()));
                }
            }
            // Only chains: no sketch (an edited operation's too, when its profiles were not
            // picked again it keeps them).
            None if !chains.is_empty() => {}
            None if editing => {}
            // A face with no stock contours faces the whole stock.
            None if f.op == Op::Face => {}
            None => return Err(app.tr_by_id(if f.op.at_circles() { "ui.cam.pick_circles" } else { "ui.cam.pick_geometry" }).to_string()),
        }
    }
    crate::dialogs_cam_orientation::args(app, &f.orientation, inputs, orientation_picks(f.op), extra.contains_key("operation"), &mut args)?;
    let cmd = match extra.get("operation") {
        Some(id) => {
            args.insert("operation".into(), id.clone());
            "cam.operation.edit".to_string()
        }
        None => {
            // Made from a setup's New Operation: in that setup.
            if let Some(id) = extra.get("setup") {
                args.insert("setup".into(), id.clone());
            }
            f.op.command().to_string()
        }
    };
    first.push((cmd, Value::Object(args)));
    Ok(first)
}

#[cfg(test)]
mod field_menu_tests {
    use super::*;
    use crate::scenario::Harness;

    /// Every field the ⋮ menu offers is one of the form's, and a system default put back is the
    /// new operation's value.
    #[test]
    fn every_menu_parameter_names_a_field_that_resets_to_its_default() {
        let h = Harness::new();
        for &op in Op::ALL {
            let mut f = operation_form(&h.app, op, None);
            for (label, param) in OP_PARAMS {
                assert_eq!(op_param(label), Some(*param));
                assert!(op_field(&mut f, param).is_some(), "{param}");
            }
            for param in ["surface_speed", "feed", "plunge_feed"] {
                assert!(op_field(&mut f, param).is_some(), "{param}");
            }
            let fresh = operation_form(&h.app, op, None).lead_sweep;
            f.lead_sweep = "45".into();
            let mut system = operation_form(&h.app, op, None);
            let v = op_field(&mut system, "lead_sweep").map(|r| r.get()).unwrap_or_default();
            if let Some(mut r) = op_field(&mut f, "lead_sweep") {
                r.set(&v);
            }
            assert_eq!(f.lead_sweep, fresh);
        }
    }

    /// Every setup field the ⋮ menu offers is one of the setup form's (the flips follow the
    /// orientation, so Z and X are checked).
    #[test]
    fn every_setup_menu_parameter_names_a_field() {
        let h = Harness::new();
        let mut f = setup_form(&h.app, None);
        f.wcs_mode = WcsMode::ALL.iter().position(|m| *m == WcsMode::ZX).unwrap_or(0);
        for (label, param) in SETUP_PARAMS {
            assert_eq!(setup_param(label), Some(*param));
            if *param == "wcs_flip_y" {
                continue;
            }
            assert!(setup_field(&mut f, param).is_some(), "{param}");
        }
    }
}

#[cfg(test)]
mod orientation_tests {
    use super::*;
    use crate::scenario::Harness;

    /// Every milling operation has the Tool Orientation group's picks after its own, sends
    /// nothing while the group is off, and sends the orientation and origin chosen when on.
    #[test]
    fn a_manufacture_operation_s_tool_orientation_goes_with_its_command() {
        let h = Harness::new();
        for &op in Op::ALL {
            let picks = inputs(&h.app, op, None);
            let start = orientation_picks(op);
            assert_eq!(picks.len(), start + crate::dialogs_cam_orientation::PICKS, "{op:?}");
            let mut f = operation_form(&h.app, op, None);
            assert!(!f.orientation.on, "{op:?}: off for a new operation, as Fusion's");
            let mut args = Map::new();
            crate::dialogs_cam_orientation::args(&h.app, &f.orientation, &picks, start, false, &mut args).unwrap();
            assert!(!args.contains_key("tool_orientation"), "{op:?}");
            // Off on an edited operation: back to the setup's.
            crate::dialogs_cam_orientation::args(&h.app, &f.orientation, &picks, start, true, &mut args).unwrap();
            assert_eq!(args["tool_orientation"], json!({"enabled": false}));
            f.orientation.on = true;
            f.orientation.mode = 1;
            f.orientation.origin = 3;
            f.orientation.point = 4;
            crate::dialogs_cam_orientation::args(&h.app, &f.orientation, &picks, start, false, &mut args).unwrap();
            assert_eq!(args["tool_orientation"], json!({"orientation": "model", "origin": "stock_box", "box_point": StockPoint::ALL[4].id()}));
            // A picked origin must be picked.
            f.orientation.origin = 2;
            assert!(crate::dialogs_cam_orientation::args(&h.app, &f.orientation, &picks, start, false, &mut args).is_err());
        }
    }

    /// A saved orientation opens again as it was.
    #[test]
    fn a_manufacture_operation_s_saved_orientation_fills_the_group() {
        use solidcraft_engine::doc::cam::{CamToolOrientation, ToolOrientationMode, ToolOriginMode};
        let t = CamToolOrientation {
            orientation: ToolOrientationMode::ZY,
            flip_first: true,
            origin: ToolOriginMode::ModelBox,
            box_point: StockPoint::ALL[13],
            ..Default::default()
        };
        let f = crate::dialogs_cam_orientation::fields(Some(&t));
        assert!(f.on && f.flip_first && !f.flip_second);
        assert_eq!((f.mode, f.origin, f.level, f.point), (3, 4, 1, 4));
    }

    /// Fusion's Drill has four tabs, its Passes named Cycle; the others keep five.
    #[test]
    fn manufacture_drill_has_four_tabs_with_its_cycle_last() {
        assert_eq!(OpTab::of(Op::Drill), &[OpTab::Tool, OpTab::Geometry, OpTab::Heights, OpTab::Passes]);
        assert_eq!(OpTab::Passes.label_for(Op::Drill), "Cycle");
        assert_eq!(OpTab::Passes.label_for(Op::Pocket), "Passes");
        assert_eq!(OpTab::of(Op::Face).len(), 5);
        // Every cycle the form keeps is offered once.
        let mut kept: Vec<usize> = DRILL_CYCLES.iter().map(|(k, _)| *k).collect();
        kept.sort_unstable();
        assert_eq!(kept, [0, 1, 2, 3, 4, 5]);
    }

    /// A new face's stepover is Fusion's 95% of the diameter less the corner radius; the passes
    /// it sends keep its stock offset and pass extension.
    #[test]
    fn a_manufacture_face_starts_at_fusion_s_stepover_and_sends_its_reach() {
        let h = Harness::new();
        let mut f = operation_form(&h.app, Op::Face, None);
        let d = mm(&h.app, &f.tool.diameter).unwrap_or_default();
        assert!(mm(&h.app, &f.stepover).is_some_and(|s| (s - 0.95 * d).abs() < 1e-3), "{} for {d}", f.stepover);
        f.more.stock_offset = "2".into();
        f.more.pass_extension = "1.5".into();
        f.more.both_ways = true;
        let more = more_passes_args(&h.app, &f).unwrap();
        assert_eq!(more["stock_offset"], json!(2.0));
        assert_eq!(more["pass_extension"], json!(1.5));
        assert_eq!(more["both_ways"], json!(true));
        assert!(more.get("finishing_step_downs").is_none(), "{more}");
    }
}
