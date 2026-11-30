//! PureCAD's Manufacture workspace: CAM setups, their operations, toolpaths and G-code.
//!
//! The design keeps the setups and operations ([`solidcraft_doc::cam`]); this module turns them
//! into the CAM crate's operations (`solidcraft_cam`, from MitCad) in the setup's work coordinates
//! and back into toolpaths and programs. Work coordinates: X and Y as the model's, Z up, zero at
//! the setup's stock point. Operations cut sketch profiles drawn on a plane parallel to the XY
//! plane; the stock box is the setup's bodies' exact bounds with the setup's offsets.

use serde_json::{Value, json};
use solidcraft_cam as cam;
use solidcraft_doc::cam::{CamOperation, CamOperationKind, CamProfiles, CamSetup, CamTabs, CamTool, CamToolShape, ContourSide, StockPoint};
use solidcraft_doc::{ProfileSel, SolvedSketch};
use solidcraft_geom::{Seg2ArcFit, Seg2Geom};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam::{OperationParams, OperationRef, PostParams, SetupParams, SetupRef};
use crate::{Result, Session};

const MILLING: &str = "CAM MILLING";
/// Setups a design may hold, and operations a setup may hold.
const MAX_SETUPS: usize = 100;
const MAX_OPERATIONS: usize = 500;

const SETUP: TypedContract<SetupParams> = TypedContract::new();
const OPERATION: TypedContract<OperationParams> = TypedContract::new();
const SETUP_REF: TypedContract<SetupRef> = TypedContract::new();
const OPERATION_REF: TypedContract<OperationRef> = TypedContract::new();
const POST: TypedContract<PostParams> = TypedContract::new();

const OP_PARAMS: &str = "setup?: id (default the last setup); name?; tool_diameter?: mm (default 6, a drill 5); tool_number?; flutes?; \
                         flute_length?: mm; rpm?; feed?: mm/min; plunge_feed?: mm/min; step_down?: mm; stock_to_leave?: mm; sketch?: id; \
                         profiles?: [index]; side?: outside | inside | on; depth?: mm under the stock's top; stepover?: mm; peck?; tabs?: \
                         count; tab_width?; tab_height?; suppressed? → operation: id";

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("cam.setup.new", "New Setup", crate::checked!("cam.setup.new", setup_new))
        .at(MILLING, "SETUP")
        .icon("cam_setup")
        .contract(&SETUP)
        .params(
            "name?; bodies?: [name] (default every shown body); stock_side?, stock_top?, stock_bottom?: mm added to the bodies' box; \
             origin?: top_front_left | top_front_right | top_back_left | top_back_right | top_center | bottom_front_left | bottom_center; \
             dialect?: grbl | grblhal | reprap | millenniumos | mach3 | mach4 | linuxcnc | carvera | carvera_air; program?; comment?; \
             work_offset?: 0-6; inches?; clearance?, retract?: mm over the stock → setup: id",
        ),
    CommandSpec::new("cam.setup.edit", "Edit Setup", crate::checked!("cam.setup.edit", setup_edit))
        .icon("cam_setup")
        .contract(&SETUP)
        .params("setup: id; and any of cam.setup.new's parameters → setup: id"),
    CommandSpec::new("cam.setup.delete", "Delete Setup", crate::checked!("cam.setup.delete", setup_delete))
        .icon("delete")
        .contract(&SETUP_REF)
        .params("setup?: id → deleted: id"),
    CommandSpec::new("cam.2d.face", "Face", crate::checked!("cam.2d.face", face_new))
        .at(MILLING, "2D")
        .icon("cam_face")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.contour", "2D Contour", crate::checked!("cam.2d.contour", contour_new))
        .at(MILLING, "2D")
        .icon("cam_2d_contour")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.pocket", "2D Offset Roughing (Pocket)", crate::checked!("cam.2d.pocket", pocket_new))
        .at(MILLING, "2D")
        .icon("cam_2d_pocket")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.adaptive", "2D Adaptive Roughing", crate::checked!("cam.2d.adaptive", adaptive_new))
        .at(MILLING, "2D")
        .icon("cam_2d_adaptive")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.drill", "Drill", crate::checked!("cam.drill", drill_new))
        .at(MILLING, "DRILLING")
        .icon("cam_drill")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.operation.edit", "Edit Operation", crate::checked!("cam.operation.edit", operation_edit))
        .icon("edit")
        .contract(&OPERATION)
        .params("operation: id; and any of the operation's parameters → operation: id"),
    CommandSpec::new("cam.operation.delete", "Delete Operation", crate::checked!("cam.operation.delete", operation_delete))
        .icon("delete")
        .contract(&OPERATION_REF)
        .params("operation: id → deleted: id"),
    CommandSpec::new("cam.generate", "Generate", crate::checked!("cam.generate", generate))
        .at(MILLING, "ACTIONS")
        .icon("cam_generate")
        .contract(&SETUP_REF)
        .noundo()
        .read_only()
        .params(
            "setup?: id → setup, stock: {min, max} (world mm), origin: [x,y,z] (world), operations: [{id, name, ok, error?, moves, \
             cut_length (mm), time (s), points: [[x,y,z]] in work coordinates, rapid: [bool] (whether the move to each point is a rapid)}]",
        ),
    CommandSpec::new("cam.machining_time", "Machining Time", crate::checked!("cam.machining_time", machining_time))
        .at(MILLING, "ACTIONS")
        .icon("cam_machining_time")
        .contract(&SETUP_REF)
        .noundo()
        .read_only()
        .params("setup?: id → seconds, operations: [{id, name, seconds}]"),
    CommandSpec::new("cam.post", "Post Process", crate::checked!("cam.post", post))
        .at(MILLING, "ACTIONS")
        .icon("cam_post")
        .contract(&POST)
        .noundo()
        .read_only()
        .params("setup?: id; path?: the file to write; dialect?: another post than the setup's → gcode, lines, path?"),
];

// --- setups -----------------------------------------------------------------------------------

fn setup_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.new";
    let request: SetupParams = crate::schema::read(CMD, p)?;
    if s.doc.cam.setups.len() >= MAX_SETUPS {
        return Err(bad(CMD, "too many setups"));
    }
    let id = s.doc_mut().allocate_id()?;
    let name = request.name.clone().unwrap_or_else(|| format!("Setup{}", s.doc.cam.setups.len() + 1));
    let mut setup = CamSetup::new(id, name);
    apply_setup(CMD, &mut setup, &request)?;
    s.doc_mut().cam.setups.push(setup);
    Ok(json!({ "setup": id }))
}

fn setup_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.edit";
    let request: SetupParams = crate::schema::read(CMD, p)?;
    let id = request.setup.ok_or_else(|| bad(CMD, "`setup` is required"))?;
    let mut setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    apply_setup(CMD, &mut setup, &request)?;
    if let Some(slot) = s.doc_mut().cam.setup_mut(id) {
        *slot = setup;
    }
    Ok(json!({ "setup": id }))
}

fn setup_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.delete";
    let request: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, request.setup)?;
    s.doc_mut().cam.setups.retain(|x| x.id != id);
    Ok(json!({ "deleted": id }))
}

fn apply_setup(cmd: &str, setup: &mut CamSetup, r: &SetupParams) -> Result<()> {
    if let Some(name) = &r.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(bad(cmd, "`name` must be 1 to 120 characters"));
        }
        setup.name = name.to_string();
    }
    if let Some(bodies) = &r.bodies {
        if bodies.len() > 10_000 {
            return Err(bad(cmd, "too many bodies"));
        }
        setup.bodies = bodies.clone();
    }
    for (value, slot, what) in [
        (r.stock_side, &mut setup.stock.side, "stock_side"),
        (r.stock_top, &mut setup.stock.top, "stock_top"),
        (r.stock_bottom, &mut setup.stock.bottom, "stock_bottom"),
    ] {
        if let Some(v) = value {
            *slot = length(cmd, what, v, 0.0, 10_000.0)?;
        }
    }
    if let Some(origin) = &r.origin {
        setup.origin = StockPoint::from_id(origin).ok_or_else(|| bad(cmd, format!("`origin` must be one of {}", origins())))?;
    }
    if let Some(dialect) = &r.dialect {
        if cam::dialect(dialect).is_none() {
            return Err(bad(cmd, format!("`dialect` must be one of {}", dialect_ids().join(", "))));
        }
        setup.dialect = dialect.clone();
    }
    if let Some(program) = &r.program {
        let program = program.trim();
        if program.is_empty() || program.chars().count() > 60 {
            return Err(bad(cmd, "`program` must be 1 to 60 characters"));
        }
        setup.program.number = program.to_string();
    }
    if let Some(comment) = &r.comment {
        if comment.chars().count() > 200 {
            return Err(bad(cmd, "`comment` must be at most 200 characters"));
        }
        setup.program.comment = comment.clone();
    }
    if let Some(offset) = r.work_offset {
        if offset > 6 {
            return Err(bad(cmd, "`work_offset` must be 0 to 6 (G54 to G59)"));
        }
        setup.program.work_offset = offset.max(1);
    }
    if let Some(inches) = r.inches {
        setup.post.units = if inches { cam::Units::Inches } else { cam::Units::Millimetres };
    }
    if let Some(v) = r.clearance {
        setup.clearance = length(cmd, "clearance", v, 0.1, 1000.0)?;
    }
    if let Some(v) = r.retract {
        setup.retract = length(cmd, "retract", v, 0.0, 1000.0)?;
    }
    if setup.retract > setup.clearance {
        return Err(bad(cmd, "`retract` must not be above `clearance`"));
    }
    Ok(())
}

fn origins() -> String {
    StockPoint::ALL.iter().map(|p| p.id()).collect::<Vec<_>>().join(", ")
}

fn dialect_ids() -> Vec<String> {
    cam::dialects().iter().map(|d| d.id().to_string()).collect()
}

fn length(cmd: &str, what: &str, v: f64, min: f64, max: f64) -> Result<f64> {
    if v.is_finite() && v >= min && v <= max { Ok(v) } else { Err(bad(cmd, format!("`{what}` must be {min} to {max} mm"))) }
}

/// The setup `id`, or the design's last one.
fn setup_id(s: &Session, cmd: &str, id: Option<u64>) -> Result<u64> {
    match id {
        Some(id) if s.doc.cam.setup(id).is_some() => Ok(id),
        Some(id) => Err(bad(cmd, format!("no setup {id}"))),
        None => s.doc.cam.setups.last().map(|x| x.id).ok_or_else(|| bad(cmd, "the design has no setup: make one with New Setup first")),
    }
}

// --- operations -------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Face,
    Contour,
    Pocket,
    Adaptive,
    Drill,
}

fn face_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.face", Kind::Face)
}
fn contour_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.contour", Kind::Contour)
}
fn pocket_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.pocket", Kind::Pocket)
}
fn adaptive_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.adaptive", Kind::Adaptive)
}
fn drill_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.drill", Kind::Drill)
}

fn operation_new(s: &mut Session, p: &Value, cmd: &str, kind: Kind) -> Result<Value> {
    let r: OperationParams = crate::schema::read(cmd, p)?;
    if r.operation.is_some() {
        return Err(bad(cmd, "`operation` is for cam.operation.edit"));
    }
    let setup_id = setup_id(s, cmd, r.setup)?;
    let setup = s.doc.cam.setup(setup_id).cloned().ok_or_else(|| bad(cmd, format!("no setup {setup_id}")))?;
    if setup.operations.len() >= MAX_OPERATIONS {
        return Err(bad(cmd, "too many operations in the setup"));
    }
    let diameter = r.tool_diameter.unwrap_or(if kind == Kind::Drill { 5.0 } else { 6.0 });
    let diameter = length(cmd, "tool_diameter", diameter, 0.05, 200.0)?;
    let number = match r.tool_number {
        Some(n) => n,
        None => tool_number_for(&setup, diameter, kind == Kind::Drill),
    };
    let tool = if kind == Kind::Drill { CamTool::drill(number, diameter) } else { CamTool::end_mill(number, diameter) };
    let sketch = || r.sketch.ok_or_else(|| bad(cmd, "`sketch` is required: the sketch whose profiles it cuts"));
    let geometry = |s: &Session| -> Result<CamProfiles> { profiles_of(s, cmd, sketch()?, r.profiles.as_deref()) };
    let depth = |default: f64| -> Result<f64> { length(cmd, "depth", r.depth.unwrap_or(default), 0.0, 1000.0) };
    let op_kind = match kind {
        Kind::Face => CamOperationKind::Face { depth: r.depth.map(|d| length(cmd, "depth", d, 0.0, 1000.0)).transpose()?, stepover: None },
        Kind::Contour => CamOperationKind::Contour { geometry: geometry(s)?, side: ContourSide::Outside, depth: depth(3.0)?, tabs: None },
        Kind::Pocket => CamOperationKind::Pocket { geometry: geometry(s)?, depth: depth(3.0)?, stepover: None },
        Kind::Adaptive => CamOperationKind::Adaptive { geometry: geometry(s)?, depth: depth(3.0)?, stepover: None },
        Kind::Drill => CamOperationKind::Drill { sketch: sketch()?, depth: depth(5.0)?, peck: false },
    };
    let id = s.doc_mut().allocate_id()?;
    let count = setup.operations.iter().filter(|o| std::mem::discriminant(&o.kind) == std::mem::discriminant(&op_kind)).count() + 1;
    let name = format!("{}{count}", default_name(&op_kind));
    let mut op = CamOperation { id, name, tool, step_down: None, stock_to_leave: 0.0, suppressed: false, kind: op_kind };
    apply_operation(s, cmd, &mut op, &r)?;
    if let Some(slot) = s.doc_mut().cam.setup_mut(setup_id) {
        slot.operations.push(op);
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn default_name(kind: &CamOperationKind) -> &'static str {
    match kind {
        CamOperationKind::Face { .. } => "Face",
        CamOperationKind::Contour { .. } => "2D Contour",
        CamOperationKind::Pocket { .. } => "2D Pocket",
        CamOperationKind::Adaptive { .. } => "2D Adaptive",
        CamOperationKind::Drill { .. } => "Drill",
    }
}

/// A tool of the same diameter and kind already in the setup keeps its number; a new one takes the
/// next free number.
fn tool_number_for(setup: &CamSetup, diameter: f64, drill: bool) -> u32 {
    let same = setup.operations.iter().find(|o| (o.tool.diameter - diameter).abs() < 1e-9 && (o.tool.shape == CamToolShape::Drill) == drill);
    match same {
        Some(o) => o.tool.number,
        None => setup.operations.iter().map(|o| o.tool.number).max().unwrap_or(0) + 1,
    }
}

fn operation_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.edit";
    let r: OperationParams = crate::schema::read(CMD, p)?;
    let id = r.operation.ok_or_else(|| bad(CMD, "`operation` is required"))?;
    let (setup_id, mut op) = find_operation(s, id).ok_or_else(|| bad(CMD, format!("no operation {id}")))?;
    if let Some(diameter) = r.tool_diameter {
        op.tool.diameter = length(CMD, "tool_diameter", diameter, 0.05, 200.0)?;
    }
    if let Some(sketch) = r.sketch {
        match &mut op.kind {
            CamOperationKind::Contour { geometry, .. } | CamOperationKind::Pocket { geometry, .. } | CamOperationKind::Adaptive { geometry, .. } => {
                *geometry = profiles_of(s, CMD, sketch, r.profiles.as_deref())?;
            }
            CamOperationKind::Drill { sketch: slot, .. } => *slot = sketch,
            CamOperationKind::Face { .. } => return Err(bad(CMD, "a face operation cuts no sketch")),
        }
    } else if let Some(indices) = r.profiles.as_deref()
        && let CamOperationKind::Contour { geometry, .. } | CamOperationKind::Pocket { geometry, .. } | CamOperationKind::Adaptive { geometry, .. } =
            &mut op.kind
    {
        *geometry = profiles_of(s, CMD, geometry.sketch, Some(indices))?;
    }
    if let Some(depth) = r.depth {
        let depth = length(CMD, "depth", depth, 0.0, 1000.0)?;
        match &mut op.kind {
            CamOperationKind::Face { depth: slot, .. } => *slot = Some(depth),
            CamOperationKind::Contour { depth: slot, .. }
            | CamOperationKind::Pocket { depth: slot, .. }
            | CamOperationKind::Adaptive { depth: slot, .. }
            | CamOperationKind::Drill { depth: slot, .. } => *slot = depth,
        }
    }
    apply_operation(s, CMD, &mut op, &r)?;
    if let Some(slot) = s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.operations.iter_mut().find(|o| o.id == id)) {
        *slot = op;
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn operation_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.delete";
    let r: OperationRef = crate::schema::read(CMD, p)?;
    let (setup_id, _) = find_operation(s, r.operation).ok_or_else(|| bad(CMD, format!("no operation {}", r.operation)))?;
    if let Some(setup) = s.doc_mut().cam.setup_mut(setup_id) {
        setup.operations.retain(|o| o.id != r.operation);
    }
    Ok(json!({ "deleted": r.operation }))
}

fn find_operation(s: &Session, id: u64) -> Option<(u64, CamOperation)> {
    s.doc.cam.setups.iter().find_map(|setup| setup.operations.iter().find(|o| o.id == id).map(|o| (setup.id, o.clone())))
}

/// The settings every operation shares, and each kind's own.
fn apply_operation(s: &Session, cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    let _ = s;
    if let Some(name) = &r.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(bad(cmd, "`name` must be 1 to 120 characters"));
        }
        op.name = name.to_string();
    }
    if let Some(n) = r.tool_number {
        if n == 0 || n > 9999 {
            return Err(bad(cmd, "`tool_number` must be 1 to 9999"));
        }
        op.tool.number = n;
    }
    if let Some(n) = r.flutes {
        if n == 0 || n > 20 {
            return Err(bad(cmd, "`flutes` must be 1 to 20"));
        }
        op.tool.flutes = n;
    }
    if let Some(v) = r.flute_length {
        op.tool.flute_length = length(cmd, "flute_length", v, 0.1, 500.0)?;
    }
    if let Some(v) = r.rpm {
        op.tool.spindle_rpm = length(cmd, "rpm", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.feed {
        op.tool.feed = length(cmd, "feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.plunge_feed {
        op.tool.plunge_feed = length(cmd, "plunge_feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.step_down {
        op.step_down = Some(length(cmd, "step_down", v, 0.01, 500.0)?);
    }
    if let Some(v) = r.stock_to_leave {
        op.stock_to_leave = length(cmd, "stock_to_leave", v, 0.0, 100.0)?;
    }
    if let Some(v) = r.suppressed {
        op.suppressed = v;
    }
    if let Some(v) = r.stepover {
        let v = Some(length(cmd, "stepover", v, 0.01, 200.0)?);
        match &mut op.kind {
            CamOperationKind::Face { stepover, .. } | CamOperationKind::Pocket { stepover, .. } | CamOperationKind::Adaptive { stepover, .. } => {
                *stepover = v;
            }
            _ => return Err(bad(cmd, "`stepover` is for face, pocket and adaptive operations")),
        }
    }
    if let Some(side) = &r.side {
        let CamOperationKind::Contour { side: slot, .. } = &mut op.kind else {
            return Err(bad(cmd, "`side` is for contour operations"));
        };
        *slot = match side.as_str() {
            "outside" => ContourSide::Outside,
            "inside" => ContourSide::Inside,
            "on" => ContourSide::On,
            _ => return Err(bad(cmd, "`side` must be outside, inside or on")),
        };
    }
    if r.tabs.is_some() || r.tab_width.is_some() || r.tab_height.is_some() {
        let CamOperationKind::Contour { tabs, .. } = &mut op.kind else {
            return Err(bad(cmd, "tabs are for contour operations"));
        };
        let count = r.tabs.unwrap_or_else(|| tabs.map_or(4, |t| t.count));
        if count > 100 {
            return Err(bad(cmd, "`tabs` must be at most 100"));
        }
        *tabs = (count > 0)
            .then(|| -> Result<CamTabs> {
                Ok(CamTabs {
                    count,
                    width: length(cmd, "tab_width", r.tab_width.unwrap_or_else(|| tabs.map_or(6.0, |t| t.width)), 0.1, 200.0)?,
                    height: length(cmd, "tab_height", r.tab_height.unwrap_or_else(|| tabs.map_or(2.0, |t| t.height)), 0.1, 200.0)?,
                })
            })
            .transpose()?;
    }
    if let Some(peck) = r.peck {
        let CamOperationKind::Drill { peck: slot, .. } = &mut op.kind else {
            return Err(bad(cmd, "`peck` is for drilling"));
        };
        *slot = peck;
    }
    Ok(())
}

/// The profiles `indices` (none: all) of `sketch`, kept by their curves so they follow the sketch.
fn profiles_of(s: &Session, cmd: &str, sketch: u64, indices: Option<&[usize]>) -> Result<CamProfiles> {
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss)?;
    let profiles = match indices {
        None => ProfileSel::All,
        Some(indices) => {
            if indices.is_empty() || indices.iter().any(|&i| i >= ss.profiles.len()) {
                return Err(bad(cmd, format!("`profiles` must be indices of the sketch's {} profiles", ss.profiles.len())));
            }
            solidcraft_doc::capture_profile_selection(ss, indices).map_err(|e| bad(cmd, e.to_string()))?
        }
    };
    Ok(CamProfiles { sketch, profiles })
}

/// The sketch plane's normal's Z: ±1 for a plane parallel to XY.
fn normal_z(ss: &SolvedSketch) -> f64 {
    let (x, y) = (ss.plane.x, ss.plane.y);
    x.x * y.y - x.y * y.x
}

fn check_plane(cmd: &str, ss: &SolvedSketch) -> Result<()> {
    if normal_z(ss).abs() < 0.999_999 {
        return Err(bad(
            cmd,
            format!("sketch {} is not parallel to the XY plane: a 2D operation cuts outlines on a plane the tool looks down on", ss.name),
        ));
    }
    Ok(())
}

// --- the setup in work coordinates -------------------------------------------------------------

/// Where a setup is: its stock box (world) and its work origin (world).
pub(crate) struct Frame {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub origin: [f64; 3],
    /// The bodies' top, in work coordinates.
    pub part_top: f64,
}

impl Frame {
    /// The stock's top in work coordinates.
    pub fn stock_top(&self) -> f64 {
        self.max[2] - self.origin[2]
    }
    pub fn to_work(&self, p: [f64; 3]) -> [f64; 3] {
        [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]]
    }
}

pub(crate) fn frame(s: &Session, cmd: &str, setup: &CamSetup) -> Result<Frame> {
    let st = s.world_state()?;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for body in st.bodies.iter().filter(|b| if setup.bodies.is_empty() { s.body_visible(&b.name) } else { setup.bodies.contains(&b.name) }) {
        let Ok(b) = body.body.exact_bounds() else { continue };
        for (i, (lo, hi)) in [(b.min.x, b.max.x), (b.min.y, b.max.y), (b.min.z, b.max.z)].into_iter().enumerate() {
            min[i] = min[i].min(lo);
            max[i] = max[i].max(hi);
        }
        any = true;
    }
    if !any || min.iter().chain(&max).any(|v| !v.is_finite()) {
        return Err(bad(cmd, "the setup has no body to machine: show a body, or name the setup's bodies"));
    }
    let part_top_world = max[2];
    let st = setup.stock;
    for i in 0..2 {
        min[i] -= st.side;
        max[i] += st.side;
    }
    min[2] -= st.bottom;
    max[2] += st.top;
    let origin = setup.origin.on(min, max);
    Ok(Frame { min, max, origin, part_top: part_top_world - origin[2] })
}

/// The regions of `geometry`, in the setup's work coordinates (X and Y).
fn regions(s: &Session, cmd: &str, frame: &Frame, geometry: &CamProfiles) -> Result<Vec<cam::Region>> {
    let st = s.world_state()?;
    let ss =
        st.sketches.iter().find(|x| x.feature == geometry.sketch).ok_or_else(|| bad(cmd, format!("no sketch {} in the model", geometry.sketch)))?;
    check_plane(cmd, ss)?;
    let picked = solidcraft_doc::select_profiles(ss, &geometry.profiles).map_err(|e| bad(cmd, e.to_string()))?;
    Ok(picked
        .iter()
        .map(|r| {
            let holes: Vec<&[_]> = r.holes.iter().map(|h| h.segs.as_slice()).collect();
            region_in(ss, frame, &r.outer.segs, &holes)
        })
        .collect())
}

fn region_in<S: Seg2Geom + Seg2ArcFit>(ss: &SolvedSketch, frame: &Frame, outer: &[S], holes: &[&[S]]) -> cam::Region {
    let outer = contour_in(ss, frame, outer);
    let outer = if outer.is_ccw() { outer } else { outer.reversed() };
    let islands = holes
        .iter()
        .map(|h| {
            let c = contour_in(ss, frame, h);
            if c.is_ccw() { c.reversed() } else { c }
        })
        .collect();
    cam::Region::new(outer, islands)
}

/// A point of the sketch's plane in work X and Y.
fn work_xy(ss: &SolvedSketch, frame: &Frame, u: f64, v: f64) -> [f64; 2] {
    let plane = &ss.plane;
    let w = [
        plane.origin.x + plane.x.x * u + plane.y.x * v,
        plane.origin.y + plane.x.y * u + plane.y.y * v,
        plane.origin.z + plane.x.z * u + plane.y.z * v,
    ];
    let p = frame.to_work(w);
    [p[0], p[1]]
}

/// A loop of pieces in the sketch's plane as a closed contour in work X and Y. A line is a vertex
/// at its start; an arc is four vertices with the bulge of each quarter (`2 h / c`, from the
/// quarter's chord `c` and how far its middle stands off it, `h`), so no piece passes a half turn;
/// any other curve is short lines along it (the CAM engine cuts lines and arcs).
fn contour_in<S: Seg2Geom + Seg2ArcFit>(ss: &SolvedSketch, frame: &Frame, segs: &[S]) -> cam::Contour {
    let at = |p: [f64; 2]| work_xy(ss, frame, p[0], p[1]);
    let xy = |seg: &S, t: f64| {
        let p = seg.point_at(t);
        at([p.x, p.y])
    };
    // The bulge of the arc through a, m (its middle) and b: positive counter-clockwise seen from +Z.
    let bulge = |a: [f64; 2], m: [f64; 2], b: [f64; 2]| {
        let (cx, cy) = (b[0] - a[0], b[1] - a[1]);
        let c = cx.hypot(cy);
        if c < 1e-12 {
            return 0.0;
        }
        // The middle stands to the right of the chord for a counter-clockwise arc.
        let h = ((m[0] - a[0]) * cy - (m[1] - a[1]) * cx) / c;
        2.0 * h / c
    };
    let mut vertices = Vec::new();
    for seg in segs {
        if seg.is_line_or_arc() {
            let (a, m, b) = (xy(seg, 0.0), xy(seg, 0.5), xy(seg, 1.0));
            let closed = (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
            if !closed && bulge(a, m, b).abs() < 1e-12 {
                vertices.push(cam::Vertex::new(a[0], a[1], 0.0));
                continue;
            }
            for k in 0..4 {
                let t = k as f64 / 4.0;
                let (p, q, r) = (xy(seg, t), xy(seg, t + 0.125), xy(seg, t + 0.25));
                vertices.push(cam::Vertex::new(p[0], p[1], bulge(p, q, r)));
            }
        } else {
            for k in 0..24 {
                let p = xy(seg, k as f64 / 24.0);
                vertices.push(cam::Vertex::new(p[0], p[1], 0.0));
            }
        }
    }
    cam::Contour { vertices, closed: true }
}

/// The centres of `sketch`'s circles (profiles that are one full circle), in work X and Y.
fn circle_centres(s: &Session, cmd: &str, frame: &Frame, sketch: u64) -> Result<Vec<[f64; 2]>> {
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss)?;
    let mut out: Vec<[f64; 2]> = Vec::new();
    for profile in &ss.profiles {
        // A circle: one line-or-arc piece that comes back to its start.
        if let [seg] = profile.region.outer.segs.as_slice()
            && seg.is_line_or_arc()
        {
            let (a, h) = (seg.point_at(0.0), seg.point_at(0.5));
            let e = seg.point_at(1.0);
            if (a.x - e.x).hypot(a.y - e.y) > 1e-9 {
                continue;
            }
            let p = work_xy(ss, frame, (a.x + h.x) / 2.0, (a.y + h.y) / 2.0);
            if !out.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-6) {
                out.push(p);
            }
        }
    }
    if out.is_empty() {
        return Err(bad(cmd, format!("sketch {} has no circle to drill", ss.name)));
    }
    Ok(out)
}

// --- toolpaths ---------------------------------------------------------------------------------

/// One operation's toolpath, or why it could not be made.
pub(crate) fn toolpath(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Result<cam::Toolpath> {
    let tool = op.tool.as_cam();
    let cutting = op.tool.cutting();
    let top = frame.stock_top();
    let heights = cam::ops::Heights { clearance: top + setup.clearance, retract: top + setup.retract };
    let depths = |depth: f64| -> Result<cam::ops::Depths> {
        if depth <= 0.0 {
            return Err(bad(cmd, format!("{}: the depth is zero", op.name)));
        }
        let pass = op.step_down.unwrap_or(depth).min(tool.flute_length);
        Ok(cam::ops::Depths { top, bottom: top - depth, step_down: pass })
    };
    let fail = |e: cam::CamError| bad(cmd, format!("{}: {e}", op.name));
    match &op.kind {
        CamOperationKind::Face { depth, stepover } => {
            let depth = depth.unwrap_or(top - frame.part_top);
            let (min, max) = (frame.to_work(frame.min), frame.to_work(frame.max));
            let face = cam::ops::FaceOp {
                min: [min[0], min[1]],
                max: [max[0], max[1]],
                depths: depths(depth.max(0.0))?,
                heights,
                stepover: *stepover,
                cutting,
                direction: cam::ops::Direction::default(),
                adaptive: None,
            };
            cam::ops::face(&face, &tool).map_err(fail)
        }
        CamOperationKind::Contour { geometry, side, depth, tabs } => {
            let contours = regions(s, cmd, frame, geometry)?.into_iter().flat_map(|r| std::iter::once(r.outer).chain(r.islands)).collect();
            let contour = cam::ops::ContourOp {
                contours,
                side: match side {
                    ContourSide::Outside => cam::ops::Side::Outside,
                    ContourSide::Inside => cam::ops::Side::Inside,
                    ContourSide::On => cam::ops::Side::On,
                },
                direction: cam::ops::Direction::default(),
                depths: depths(*depth)?,
                heights,
                stock_to_leave: op.stock_to_leave,
                cutting,
                entry: cam::ops::Entry::default(),
                tabs: tabs.map(|t| cam::ops::Tabs { layout: cam::ops::TabLayout::Count { count: t.count }, width: t.width, height: t.height }),
                lead: None,
            };
            cam::ops::contour(&contour, &tool).map_err(fail)
        }
        CamOperationKind::Pocket { geometry, depth, stepover } | CamOperationKind::Adaptive { geometry, depth, stepover } => {
            let adaptive = matches!(op.kind, CamOperationKind::Adaptive { .. });
            let mut out = cam::Toolpath::default();
            for region in regions(s, cmd, frame, geometry)? {
                let pocket = cam::ops::PocketOp {
                    region,
                    stepover: *stepover,
                    direction: cam::ops::Direction::default(),
                    depths: depths(*depth)?,
                    heights,
                    stock_to_leave: op.stock_to_leave,
                    cutting,
                    entry: cam::ops::Entry::default(),
                    adaptive: None,
                };
                let path = if adaptive {
                    cam::ops::adaptive_pocket(&pocket, &tool, &cam::ops::Adaptive::default())
                } else {
                    cam::ops::pocket(&pocket, &tool)
                }
                .map_err(fail)?;
                out.moves.extend(path.moves);
                out.cycles.extend(path.cycles);
            }
            Ok(out)
        }
        CamOperationKind::Drill { sketch, depth, peck } => {
            let drill = cam::ops::DrillOp {
                points: circle_centres(s, cmd, frame, *sketch)?,
                depths: depths(*depth)?,
                heights,
                peck: *peck,
                chip_break: false,
                canned_cycle: setup.post.canned_cycles,
                cutting,
            };
            cam::ops::drill(&drill, &tool).map_err(fail)
        }
    }
}

/// A rapid rate for times, where the machine doesn't say (mm/min).
const RAPID: f64 = 5000.0;

fn generate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.generate";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let mut ops = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed) {
        let entry = match toolpath(s, CMD, &setup, &frame, op) {
            Ok(path) => {
                let points: Vec<[f64; 3]> = path.moves.iter().map(cam::Move::to).collect();
                let rapid: Vec<bool> = path.moves.iter().map(|m| matches!(m, cam::Move::Rapid { .. })).collect();
                json!({
                    "id": op.id, "name": op.name, "ok": true, "moves": path.moves.len(),
                    "cut_length": path.cut_length(), "time": path.duration(RAPID), "points": points, "rapid": rapid,
                })
            }
            Err(e) => {
                json!({ "id": op.id, "name": op.name, "ok": false, "error": e.to_string(), "moves": 0, "cut_length": 0.0, "time": 0.0, "points": [], "rapid": [] })
            }
        };
        ops.push(entry);
    }
    Ok(json!({ "setup": id, "stock": { "min": frame.min, "max": frame.max }, "origin": frame.origin, "operations": ops }))
}

fn machining_time(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.machining_time";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let mut total = 0.0;
    let mut ops = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed) {
        let seconds = toolpath(s, CMD, &setup, &frame, op)?.duration(RAPID);
        total += seconds;
        ops.push(json!({ "id": op.id, "name": op.name, "seconds": seconds }));
    }
    Ok(json!({ "seconds": total, "operations": ops }))
}

fn post(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.post";
    let r: PostParams = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let dialect_id = r.dialect.clone().unwrap_or_else(|| setup.dialect.clone());
    let dialect = cam::dialect(&dialect_id).ok_or_else(|| bad(CMD, format!("`dialect` must be one of {}", dialect_ids().join(", "))))?;
    let frame = frame(s, CMD, &setup)?;
    let mut operations = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed) {
        let toolpath = toolpath(s, CMD, &setup, &frame, op)?;
        operations.push(cam::ProgramOp {
            name: op.name.clone(),
            tool: op.tool.as_cam(),
            spindle_rpm: op.tool.spindle_rpm,
            spindle: cam::SpindleDirection::default(),
            coolant: cam::Coolant::default(),
            toolpath,
        });
    }
    if operations.is_empty() {
        return Err(bad(CMD, "the setup has no operation to post"));
    }
    let name =
        if setup.program.comment.is_empty() { setup.program.number.clone() } else { format!("{} {}", setup.program.number, setup.program.comment) };
    let program = cam::Program { name, work_offset: setup.program.work_offset.max(1), safe_z: frame.stock_top() + setup.clearance, operations };
    let gcode = cam::post(&program, dialect.as_ref(), &setup.post, None).map_err(|e| bad(CMD, e.to_string()))?;
    let mut reply = json!({ "gcode": gcode, "lines": gcode.lines().count(), "dialect": dialect_id });
    if let Some(path) = r.path {
        std::fs::write(&path, &gcode).map_err(|e| bad(CMD, format!("{path}: {e}")))?;
        reply["path"] = json!(path);
    }
    Ok(reply)
}

#[cfg(test)]
#[path = "cam_tests.rs"]
mod tests;
