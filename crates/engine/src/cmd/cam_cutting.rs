//! PureCAD's Fabrication tab: laser, plasma and waterjet cutting (CAM roadmap, phase 4).
//!
//! A cutting setup is Fusion's setup with Operation Type Cutting: its stock is a sheet as thick as
//! the parts and its work origin (WCS) the sheet's front left corner on its top. It cuts the
//! setup's bodies, or one sheet of an Arrange feature (Design › Modify › Arrange, the true-shape
//! nesting): every body the Arrange placed on that sheet, in the sheet's coordinates. A 2D Profile
//! cuts closed outlines through the sheet, picked as the milling operations pick them (a sketch's
//! profiles, chains on the model), or with nothing picked every part's outline seen from above.
//! The toolpaths and the programs come from `solidcraft_cam::cutting`.

use serde_json::{Value, json};
use solidcraft_cam as cam;
use solidcraft_cam::cutting::{Compensation, CutLead, CuttingKind, CuttingOp, CuttingPostSettings, LeadKind, SmallHoles, TorchCodes};
use solidcraft_doc::cam::{CamChain, CamChainKind, CamOperation, CamOperationKind, CamProfiles, CamSetup, CamTool, ChainLoops, ChainSide, StockMode};
use solidcraft_doc::cam_cutting::CamCuttingSetup;

use super::CommandSpec;
use super::cam::Frame;
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam_cutting::{CuttingData, CuttingProfileParams, CuttingSetupParams, CuttingToolParams, LeadKindParam, LeadParams};
use crate::{Result, Session};

const FABRICATION: &str = "CAM FABRICATION";
const SETUP: TypedContract<CuttingSetupParams> = TypedContract::new();
const TOOL: TypedContract<CuttingToolParams> = TypedContract::new();
const PROFILE: TypedContract<CuttingProfileParams> = TypedContract::new();
/// Setups a design may hold, operations a setup may hold, and tools in a library.
const MAX_SETUPS: usize = 100;
const MAX_OPERATIONS: usize = 500;
const MAX_TOOLS: usize = 1000;

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("cam.cutting.setup", "New Cutting Setup", crate::checked!("cam.cutting.setup", cutting_setup))
        .at(FABRICATION, "SETUP")
        .icon("cam_setup")
        .contract(&SETUP)
        .params(
            "setup?: id (change it); name?; kind?: plasma | laser | waterjet; dialect?: plasma_generic | laser_generic | waterjet_generic; \
             bodies?: [name]; arrange?: an Arrange feature's id; sheet?: its sheet from 0; clearance?: mm over the sheet; torch?: m3_m5 | \
             m7_m8; thc?; thc_on?, thc_off?: the height control's lines; z_moves?; inches?; program?; work_offset?: 0-6 → setup: id",
        ),
    CommandSpec::new("cam.cutting.tool", "New Cutting Tool", crate::checked!("cam.cutting.tool", cutting_tool))
        .at(FABRICATION, "MANAGE")
        .icon("cam_tool_library")
        .contract(&TOOL)
        .params(
            "number?; kind?: plasma | laser | waterjet; name?; kerf?, pierce_height?, cut_height?: mm; pierce_time?: s; feed?: mm/min; \
             lead_in_length?, lead_out_length?: mm; amperage?: A; consumable?; power?: % → number",
        ),
    CommandSpec::new("cam.cutting.profile", "2D Profile", crate::checked!("cam.cutting.profile", cutting_profile))
        .at(FABRICATION, "CUTTING")
        .icon("cam_2d_contour")
        .contract(&PROFILE)
        .params(
            "setup?: a cutting setup; operation?: id (change it); name?; tool_number?: a library cutter; sketch?; profiles?: [index]; \
             chains?: as the milling operations' (none and no sketch: every part); compensation?: computer | control | wear | off; \
             lead_in?, lead_out?: {kind: none | line | arc, length?, radius?, perpendicular?}; pierce_clearance?: mm; \
             small_hole_diameter?: mm; small_hole_feed?: %; kerf?, pierce_height?, cut_height?, pierce_time?, feed? (the operation's \
             copy of the tool) → operation: id, setup: id",
        ),
];

fn length(cmd: &str, what: &str, v: f64, min: f64, max: f64) -> Result<f64> {
    if v.is_finite() && v >= min && v <= max { Ok(v) } else { Err(bad(cmd, format!("`{what}` must be {min} to {max}"))) }
}

fn kind_param(cmd: &str, v: Option<&str>) -> Result<Option<CuttingKind>> {
    v.map(|k| CuttingKind::from_id(k).ok_or_else(|| bad(cmd, "`kind` must be plasma, laser or waterjet"))).transpose()
}

fn dialect_ids() -> String {
    cam::cutting::cutting_dialects().iter().map(|d| d.id).collect::<Vec<_>>().join(", ")
}

/// The default post of a process.
fn post_of(kind: CuttingKind) -> &'static str {
    match kind {
        CuttingKind::Plasma => "plasma_generic",
        CuttingKind::Laser => "laser_generic",
        CuttingKind::Waterjet => "waterjet_generic",
    }
}

// --- setups -----------------------------------------------------------------------------------

fn cutting_setup(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.cutting.setup";
    let r: CuttingSetupParams = crate::schema::read(CMD, p)?;
    let mut setup = match r.setup {
        Some(id) => {
            let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
            if setup.cutting.is_none() {
                return Err(bad(CMD, format!("setup {id} is a milling setup: edit it with cam.setup.edit")));
            }
            setup
        }
        None => {
            if s.doc.cam.setups.len() >= MAX_SETUPS {
                return Err(bad(CMD, "too many setups"));
            }
            let id = s.doc_mut().allocate_id()?;
            let mut setup = CamSetup::new(id, format!("Setup{}", s.doc.cam.setups.len() + 1));
            // The sheet: the parts' own box, as thick as they are, the origin on its front left
            // corner at the top.
            setup.stock.mode = StockMode::RelativeBox;
            setup.stock.side = 0.0;
            setup.stock.top = 0.0;
            setup.stock.bottom = 0.0;
            setup.origin = solidcraft_doc::cam::StockPoint::TopFrontLeft;
            setup.dialect = post_of(CuttingKind::Plasma).into();
            setup.clearance = 10.0;
            setup.cutting = Some(CamCuttingSetup::default());
            setup
        }
    };
    if let Some(name) = &r.name {
        if name.trim().is_empty() || name.chars().count() > 120 {
            return Err(bad(CMD, "`name` must be 1 to 120 characters"));
        }
        setup.name = name.trim().to_string();
    }
    let kind = kind_param(CMD, r.kind.as_deref())?;
    match (&r.dialect, kind) {
        (Some(d), _) => {
            let found = cam::cutting::cutting_dialect(d).ok_or_else(|| bad(CMD, format!("`dialect` must be one of {}", dialect_ids())))?;
            if kind.is_some_and(|k| k != found.kind) {
                return Err(bad(CMD, format!("the {} post is not for {}", found.label, kind.map_or("", CuttingKind::id))));
            }
            setup.dialect = d.clone();
        }
        (None, Some(k)) => setup.dialect = post_of(k).into(),
        (None, None) => {}
    }
    if let Some(bodies) = &r.bodies {
        let st = s.world_state()?;
        if let Some(b) = bodies.iter().find(|b| !st.bodies.iter().any(|x| &x.name == *b)) {
            return Err(bad(CMD, format!("no body `{b}`")));
        }
        if bodies.len() > 10_000 {
            return Err(bad(CMD, "too many bodies"));
        }
        setup.bodies = bodies.clone();
    }
    if let Some(v) = r.clearance {
        setup.clearance = length(CMD, "clearance", v, 0.0, 1000.0)?;
    }
    if let Some(n) = r.work_offset {
        if n > 6 {
            return Err(bad(CMD, "`work_offset` must be 0 to 6"));
        }
        setup.program.work_offset = n.max(1);
    }
    if let Some(p) = &r.program {
        if p.trim().is_empty() || p.chars().count() > 120 {
            return Err(bad(CMD, "`program` must be 1 to 120 characters"));
        }
        setup.program.number = p.trim().to_string();
    }
    let mut c = setup.cutting.clone().unwrap_or_default();
    if let Some(a) = r.arrange {
        c.arrange = a;
    }
    if let Some(n) = r.sheet {
        c.sheet = n;
    }
    if c.arrange != 0 {
        // The sheet must be there now.
        sheet_of(s, CMD, c.arrange, c.sheet)?;
    }
    let post = &mut c.post;
    if let Some(t) = &r.torch {
        post.torch = TorchCodes::from_id(t).ok_or_else(|| bad(CMD, "`torch` must be m3_m5 or m7_m8"))?;
    }
    if let Some(v) = r.thc {
        post.thc = v;
    }
    if let Some(v) = &r.thc_on {
        post.thc_on = v.trim().to_string();
    }
    if let Some(v) = &r.thc_off {
        post.thc_off = v.trim().to_string();
    }
    if let Some(v) = r.z_moves {
        post.z_moves = v;
    }
    if let Some(v) = r.inches {
        post.units = if v { cam::Units::Inches } else { cam::Units::Millimetres };
    }
    post.validate().map_err(|e| bad(CMD, e.message))?;
    setup.cutting = Some(c);
    let id = setup.id;
    match s.doc_mut().cam.setup_mut(id) {
        Some(slot) => *slot = setup,
        None => s.doc_mut().cam.setups.push(setup),
    }
    Ok(json!({ "setup": id }))
}

/// Sheet `sheet` of Arrange feature `arrange`: its corners (model mm) and the bodies on it (their
/// boxes' middles inside it), by name.
fn sheet_of(s: &Session, cmd: &str, arrange: u64, sheet: u32) -> Result<([[f64; 3]; 4], Vec<String>)> {
    let st = s.world_state()?;
    let sheets: Vec<[[f64; 3]; 4]> = st.arrange_sheets.iter().filter(|(id, _)| *id == arrange).map(|(_, c)| c.map(|v| [v.x, v.y, v.z])).collect();
    if sheets.is_empty() {
        return Err(bad(cmd, format!("feature {arrange} is no Arrange with sheets in the model")));
    }
    let c = sheets
        .get(usize::try_from(sheet).unwrap_or(usize::MAX))
        .ok_or_else(|| bad(cmd, format!("the Arrange has {} sheets: `sheet` must be 0 to {}", sheets.len(), sheets.len() - 1)))?;
    let corners = *c;
    let along = |a: [f64; 3], b: [f64; 3], k: usize| (0..3).all(|i| i == k || (b[i] - a[i]).abs() < 1e-6) && b[k] - a[k] > 1e-6;
    if !(along(corners[0], corners[1], 0) && along(corners[0], corners[3], 1)) {
        return Err(bad(cmd, "the Arrange's sheets must lie flat on a plane parallel to XY, along X, to be cut (no grain turn, not flipped)"));
    }
    let (lo, hi) = (corners[0], corners[2]);
    let mut bodies = Vec::new();
    for b in &st.bodies {
        let Ok(bb) = b.body.exact_bounds() else { continue };
        let mid = [(bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0];
        if mid[0] > lo[0] && mid[0] < hi[0] && mid[1] > lo[1] && mid[1] < hi[1] && s.body_visible(&b.name) {
            bodies.push(b.name.to_string());
        }
    }
    if bodies.is_empty() {
        return Err(bad(cmd, format!("sheet {sheet} of the Arrange has no parts on it")));
    }
    Ok((corners, bodies))
}

/// The bodies a cutting setup cuts: those on its Arrange sheet, or its own.
fn setup_bodies(s: &Session, cmd: &str, setup: &CamSetup) -> Result<Vec<String>> {
    match &setup.cutting {
        Some(c) if c.arrange != 0 => Ok(sheet_of(s, cmd, c.arrange, c.sheet)?.1),
        _ if !setup.bodies.is_empty() => Ok(setup.bodies.clone()),
        _ => Ok(s.world_state()?.bodies.iter().filter(|b| s.body_visible(&b.name)).map(|b| b.name.to_string()).collect()),
    }
}

/// A cutting setup on an Arrange's sheet: the work frame of the parts on it, moved to the
/// sheet's front left corner at the parts' top, the stock the sheet as thick as the parts.
pub(super) fn sheet_frame(s: &Session, cmd: &str, setup: &CamSetup) -> Result<Frame> {
    let Some(c) = &setup.cutting else { return super::cam::frame_at(s, cmd, setup, 0) };
    let (corners, bodies) = sheet_of(s, cmd, c.arrange, c.sheet)?;
    let mut on_sheet = setup.clone();
    on_sheet.bodies = bodies;
    on_sheet.cutting = None;
    let mut f = super::cam::frame_at(s, cmd, &on_sheet, 0)?;
    let square = f.axes.iter().enumerate().all(|(i, a)| a.iter().enumerate().all(|(k, v)| (v - if i == k { 1.0 } else { 0.0 }).abs() < 1e-12));
    if !square {
        return Err(bad(cmd, "a cutting setup on an Arrange's sheet keeps the model's axes: set its orientation back to the model's"));
    }
    let top = f.origin[2] + f.model.1[2];
    let origin = [corners[0][0], corners[0][1], top];
    let shift = [f.origin[0] - origin[0], f.origin[1] - origin[1], f.origin[2] - origin[2]];
    let moved = |p: [f64; 3]| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]];
    f.model = (moved(f.model.0), moved(f.model.1));
    for fx in &mut f.fixtures {
        fx.1 = (moved(fx.1.0), moved(fx.1.1));
    }
    let (w, l) = (corners[1][0] - corners[0][0], corners[3][1] - corners[0][1]);
    f.stock = ([0.0, 0.0, f.model.0[2]], [w, l, 0.0]);
    f.origin = origin;
    f.round = None;
    Ok(f)
}

// --- tools ------------------------------------------------------------------------------------

/// Applies a cutter's data to `tool` (a cutter).
fn apply_data(cmd: &str, tool: &mut CamTool, d: &CuttingData) -> Result<()> {
    let mut t = tool.as_cutting().ok_or_else(|| bad(cmd, format!("tool {} is not a laser, plasma or waterjet cutter", tool.number)))?;
    if let Some(v) = d.kerf {
        t.kerf = length(cmd, "kerf", v, 0.01, 49.0)?;
    }
    if let Some(v) = d.pierce_height {
        t.pierce_height = length(cmd, "pierce_height", v, 0.0, 100.0)?;
    }
    if let Some(v) = d.cut_height {
        t.cut_height = length(cmd, "cut_height", v, 0.0, 100.0)?;
    }
    if let Some(v) = d.pierce_time {
        t.pierce_time = length(cmd, "pierce_time", v, 0.0, 60.0)?;
    }
    if let Some(v) = d.feed {
        t.feed = length(cmd, "feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = d.lead_in_length {
        t.lead_in = length(cmd, "lead_in_length", v, 0.0, 1000.0)?;
    }
    if let Some(v) = d.lead_out_length {
        t.lead_out = length(cmd, "lead_out_length", v, 0.0, 1000.0)?;
    }
    if let Some(v) = d.amperage {
        t.amperage = Some(length(cmd, "amperage", v, 1.0, 1000.0)?);
    }
    if let Some(v) = d.power {
        t.power = Some(length(cmd, "power", v, 0.1, 100.0)?);
    }
    if let Some(v) = d.consumable {
        if v.chars().count() > 120 {
            return Err(bad(cmd, "`consumable` must be at most 120 characters"));
        }
        t.consumable = v.trim().to_string();
    }
    t.validate().map_err(|e| bad(cmd, e.message))?;
    let number = tool.number;
    let name = tool.name.clone();
    *tool = CamTool::from_cutting(&t);
    tool.number = number;
    tool.name = name;
    Ok(())
}

fn cutting_tool(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.cutting.tool";
    let r: CuttingToolParams = crate::schema::read(CMD, p)?;
    let number = match r.number {
        Some(n) if (1..=9999).contains(&n) => n,
        Some(_) => return Err(bad(CMD, "a tool number must be 1 to 9999")),
        None => s.doc.cam.tools.iter().map(|t| t.number).max().unwrap_or(0) + 1,
    };
    let kind = kind_param(CMD, r.kind.as_deref())?;
    let mut tool = match (s.doc.cam.tool(number), kind) {
        // The same cutter again: changed where asked.
        (Some(t), k) if t.shape.cuts_sheet() && k.is_none_or(|k| Some(k) == solidcraft_doc::cam_cutting::kind_of(t.shape)) => t.clone(),
        (Some(t), _) if !t.shape.cuts_sheet() => return Err(bad(CMD, format!("tool {number} is a milling tool: pick another number"))),
        _ => {
            if s.doc.cam.tool(number).is_none() && s.doc.cam.tools.len() >= MAX_TOOLS {
                return Err(bad(CMD, "the tool library is full"));
            }
            CamTool::cutter(number, kind.unwrap_or_default())
        }
    };
    if let Some(name) = &r.name {
        if name.chars().count() > 120 {
            return Err(bad(CMD, "`name` must be at most 120 characters"));
        }
        tool.name = name.trim().to_string();
    }
    apply_data(CMD, &mut tool, &r.cut())?;
    s.doc_mut().cam.put_tool(tool);
    Ok(json!({ "number": number }))
}

// --- 2D Profile -------------------------------------------------------------------------------

fn lead(cmd: &str, what: &str, base: CutLead, l: Option<LeadParams>) -> Result<CutLead> {
    let Some(l) = l else { return Ok(base) };
    let mut out = base;
    if let Some(k) = l.kind {
        out.kind = match k {
            LeadKindParam::None => LeadKind::None,
            LeadKindParam::Line => LeadKind::Line,
            LeadKindParam::Arc => LeadKind::Arc,
        };
    }
    if let Some(v) = l.length {
        out.length = length(cmd, &format!("{what}.length"), v, 0.0, 1000.0)?;
    }
    if let Some(v) = l.radius {
        out.radius = length(cmd, &format!("{what}.radius"), v, 0.0, 1000.0)?;
    }
    if let Some(v) = l.perpendicular {
        out.perpendicular = v;
    }
    if out.kind == LeadKind::Arc && out.radius <= 0.0 {
        // An arc lead with no radius takes its length as the radius.
        out.radius = if out.length > 0.0 { out.length } else { 1.0 };
        if l.length.is_some() && l.radius.is_none() {
            out.length = 0.0;
        }
    }
    Ok(out)
}

fn cutting_profile(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.cutting.profile";
    let r: CuttingProfileParams = crate::schema::read(CMD, p)?;
    let (setup_id, existing) = match r.operation {
        Some(op) => {
            let setup =
                s.doc.cam.setups.iter().find(|x| x.operations.iter().any(|o| o.id == op)).ok_or_else(|| bad(CMD, format!("no operation {op}")))?;
            let found = setup.operations.iter().find(|o| o.id == op).cloned();
            if r.setup.is_some_and(|id| id != setup.id) {
                return Err(bad(CMD, format!("operation {op} is not in setup {}", r.setup.unwrap_or_default())));
            }
            (setup.id, found)
        }
        None => {
            let id = match r.setup {
                Some(id) => id,
                None => {
                    s.doc.cam.setups.last().map(|x| x.id).ok_or_else(|| bad(CMD, "the design has no setup: make one with New Cutting Setup first"))?
                }
            };
            (id, None)
        }
    };
    let setup = s.doc.cam.setup(setup_id).cloned().ok_or_else(|| bad(CMD, format!("no setup {setup_id}")))?;
    if setup.cutting.is_none() {
        return Err(bad(CMD, format!("setup {setup_id} is a milling setup: a 2D Profile cut goes in a cutting setup (New Cutting Setup)")));
    }
    if existing.as_ref().is_some_and(|o| !matches!(o.kind, CamOperationKind::ProfileCut { .. })) {
        return Err(bad(CMD, "that operation is no 2D Profile cut: edit it with cam.operation.edit"));
    }
    if existing.is_none() && setup.operations.len() >= MAX_OPERATIONS {
        return Err(bad(CMD, "too many operations in the setup"));
    }
    let post_kind = cam::cutting::cutting_dialect(&setup.dialect).map_or(CuttingKind::Plasma, |d| d.kind);
    // The tool: a library cutter, the operation's own, or a new one for the setup's process.
    let mut tool = match (r.tool_number, &existing) {
        (Some(n), _) => {
            let t = s.doc.cam.tool(n).cloned().ok_or_else(|| bad(CMD, format!("no tool {n} in the library")))?;
            if !t.shape.cuts_sheet() {
                return Err(bad(CMD, format!("tool {n} is a milling tool: a 2D Profile cut needs a laser, plasma or waterjet cutter")));
            }
            t
        }
        (None, Some(op)) => op.tool.clone(),
        (None, None) => {
            let library = s.doc.cam.tools.iter().find(|t| solidcraft_doc::cam_cutting::kind_of(t.shape) == Some(post_kind));
            library.cloned().unwrap_or_else(|| CamTool::cutter(1, post_kind))
        }
    };
    apply_data(CMD, &mut tool, &r.cut())?;
    let cut = tool.as_cutting().ok_or_else(|| bad(CMD, "the tool is not a cutter"))?;
    if cut.kind != post_kind {
        return Err(bad(CMD, format!("the setup's post cuts with {}, the tool is a {} cutter", post_kind.id(), cut.kind.id())));
    }
    let (mut geometry, mut compensation, mut lead_in, mut lead_out, mut pierce_clearance, mut small_holes) = match existing.as_ref().map(|o| &o.kind)
    {
        Some(CamOperationKind::ProfileCut { geometry, compensation, lead_in, lead_out, pierce_clearance, small_holes }) => {
            (geometry.clone(), *compensation, *lead_in, *lead_out, *pierce_clearance, *small_holes)
        }
        _ => (
            CamProfiles { sketch: 0, profiles: solidcraft_doc::ProfileSel::All, chains: Vec::new() },
            Compensation::Computer,
            CutLead::line(cut.lead_in),
            CutLead::line(cut.lead_out),
            0.0,
            None,
        ),
    };
    if r.sketch.is_some() || r.profiles.is_some() {
        let sketch = r.sketch.unwrap_or(geometry.sketch);
        let chains = std::mem::take(&mut geometry.chains);
        geometry = super::cam::profiles_of(s, CMD, sketch, r.profiles.as_deref(), [0.0, 0.0, 1.0])?;
        geometry.chains = chains;
    }
    if let Some(chains) = &r.chains {
        geometry.chains = super::cam::chains_of(s, CMD, chains)?;
    }
    if let Some(c) = &r.compensation {
        compensation = Compensation::from_id(c).ok_or_else(|| bad(CMD, "`compensation` must be computer, control, wear or off"))?;
    }
    lead_in = lead(CMD, "lead_in", lead_in, r.lead_in)?;
    lead_out = lead(CMD, "lead_out", lead_out, r.lead_out)?;
    if let Some(v) = r.pierce_clearance {
        pierce_clearance = length(CMD, "pierce_clearance", v, 0.0, 1000.0)?;
    }
    match (r.small_hole_diameter, r.small_hole_feed) {
        (Some(d), feed) if d > 0.0 => {
            let feed = feed.or(small_holes.map(|h| h.feed_percent)).unwrap_or(50.0);
            small_holes = Some(SmallHoles {
                diameter: length(CMD, "small_hole_diameter", d, 0.0, 10_000.0)?,
                feed_percent: length(CMD, "small_hole_feed", feed, 1.0, 100.0)?,
            });
        }
        (Some(d), _) => {
            length(CMD, "small_hole_diameter", d, 0.0, 10_000.0)?;
            small_holes = None;
        }
        (None, Some(feed)) => match &mut small_holes {
            Some(h) => h.feed_percent = length(CMD, "small_hole_feed", feed, 1.0, 100.0)?,
            None => return Err(bad(CMD, "`small_hole_feed` needs `small_hole_diameter`")),
        },
        (None, None) => {}
    }
    // The settings checked now, on a stand-in square: the outlines are read when it is generated.
    let check = CuttingOp {
        parts: vec![cam::Region::new(cam::Contour::rectangle([0.0, 0.0], [1000.0, 1000.0]), Vec::new())],
        tool: cut.clone(),
        compensation,
        lead_in,
        lead_out,
        pierce_clearance,
        small_holes,
        clearance: cut.pierce_height.max(setup.clearance),
        start: [0.0, 0.0],
    };
    check.validate().map_err(|e| bad(CMD, e.message))?;
    let kind = CamOperationKind::ProfileCut { geometry, compensation, lead_in, lead_out, pierce_clearance, small_holes };
    let mut op = match existing {
        Some(mut op) => {
            op.tool = tool;
            op.kind = kind;
            op
        }
        None => {
            let id = s.doc_mut().allocate_id()?;
            let count = setup.operations.iter().filter(|o| matches!(o.kind, CamOperationKind::ProfileCut { .. })).count() + 1;
            CamOperation {
                id,
                name: format!("2D Profile{count}"),
                tool,
                step_down: None,
                stock_to_leave: 0.0,
                suppressed: false,
                heights: Default::default(),
                linking: Default::default(),
                passes: Default::default(),
                positions: Default::default(),
                tool_orientation: None,
                kind,
            }
        }
    };
    if let Some(name) = &r.name {
        if name.trim().is_empty() || name.chars().count() > 120 {
            return Err(bad(CMD, "`name` must be 1 to 120 characters"));
        }
        op.name = name.trim().to_string();
    }
    if let Some(v) = r.suppressed {
        op.suppressed = v;
    }
    let id = op.id;
    if let Some(slot) = s.doc_mut().cam.setup_mut(setup_id) {
        match slot.operations.iter_mut().find(|o| o.id == id) {
            Some(o) => *o = op,
            None => slot.operations.push(op),
        }
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

/// The cut a 2D Profile operation makes, in work X and Y.
fn cutting_op(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Result<CuttingOp> {
    let CamOperationKind::ProfileCut { geometry, compensation, lead_in, lead_out, pierce_clearance, small_holes } = &op.kind else {
        return Err(bad(cmd, format!("{} is no 2D Profile cut", op.name)));
    };
    if setup.cutting.is_none() {
        return Err(bad(cmd, format!("{}: a 2D Profile cut runs in a cutting setup", op.name)));
    }
    let tool = op.tool.as_cutting().ok_or_else(|| bad(cmd, format!("{}: its tool is not a laser, plasma or waterjet cutter", op.name)))?;
    let tolerance = op.passes.tolerance.unwrap_or(0.01);
    // Nothing picked: every part's outline seen from above.
    let geometry = if geometry.sketch == 0 && geometry.chains.is_empty() {
        let bodies = setup_bodies(s, cmd, setup)?;
        if bodies.is_empty() {
            return Err(bad(cmd, format!("{}: the setup has no parts to cut", op.name)));
        }
        let silhouette = CamChain {
            name: String::new(),
            kind: CamChainKind::Silhouette { bodies, tolerance: tolerance.max(0.001), loops: ChainLoops::All, side: ChainSide::StartOutside },
        };
        CamProfiles { sketch: 0, profiles: solidcraft_doc::ProfileSel::All, chains: vec![silhouette] }
    } else {
        geometry.clone()
    };
    let parts = super::cam::regions(s, cmd, frame, &geometry, tolerance)?;
    Ok(CuttingOp {
        parts,
        compensation: *compensation,
        lead_in: *lead_in,
        lead_out: *lead_out,
        pierce_clearance: *pierce_clearance,
        small_holes: *small_holes,
        clearance: setup.clearance.max(tool.pierce_height),
        start: [0.0, 0.0],
        tool,
    })
}

/// The toolpath of a 2D Profile cut: Z is the head's height over the sheet's top (work Z 0).
pub(super) fn toolpath(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Result<cam::Toolpath> {
    let c = cutting_op(s, cmd, setup, frame, op)?;
    let mut path = cam::cutting::cutting_toolpath(&c).map_err(|e| bad(cmd, format!("{}: {e}", op.name)))?;
    // Over the sheet's top, wherever the work origin's Z is.
    let top = frame.stock_top();
    if top.abs() > 1e-12 {
        for m in &mut path.moves {
            match m {
                cam::Move::Rapid { to } | cam::Move::Line { to, .. } | cam::Move::Arc { to, .. } => to[2] += top,
            }
        }
    }
    Ok(path)
}

/// Posts a cutting setup (`cam.post` on a cutting setup).
pub(super) fn post(s: &mut Session, cmd: &str, setup: &CamSetup, r: &crate::schema::cam::PostParams) -> Result<Value> {
    let c = setup.cutting.clone().unwrap_or_default();
    let dialect_id = r.dialect.clone().unwrap_or_else(|| setup.dialect.clone());
    let dialect = cam::cutting::cutting_dialect(&dialect_id).ok_or_else(|| bad(cmd, format!("`dialect` must be one of {}", dialect_ids())))?;
    let mut settings: CuttingPostSettings = c.post.clone();
    if let Some(over) = &r.settings {
        let mut v = serde_json::to_value(&settings).map_err(|e| bad(cmd, e.to_string()))?;
        let Some(over) = over.as_object() else { return Err(bad(cmd, "`settings` must be an object")) };
        for (k, x) in over {
            if v.get(k).is_none() {
                return Err(bad(cmd, format!("`settings.{k}` is no cutting post setting")));
            }
            v[k] = x.clone();
        }
        settings = serde_json::from_value(v).map_err(|e| bad(cmd, format!("`settings`: {e}")))?;
    }
    let frame = super::cam::frame(s, cmd, setup)?;
    let chosen = |id: u64| r.operations.as_ref().is_none_or(|list| list.contains(&id));
    let mut operations = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed && chosen(o.id)) {
        let c = cutting_op(s, cmd, setup, &frame, op)?;
        let cuts = cam::cutting::programmed(&c).map_err(|e| bad(cmd, format!("{}: {e}", op.name)))?;
        operations.push(cam::cutting::CuttingProgramOp {
            name: op.name.clone(),
            tool: c.tool.clone(),
            compensation: c.compensation,
            clearance: c.clearance,
            cuts,
        });
    }
    if operations.is_empty() {
        return Err(bad(cmd, "the setup has no operation to post"));
    }
    let number = r.program.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&setup.program.number).to_string();
    let comment = r.comment.clone().unwrap_or_else(|| setup.program.comment.clone());
    if number.chars().count() > 120 || comment.chars().count() > 400 {
        return Err(bad(cmd, "`program` is at most 120 characters and `comment` 400"));
    }
    let program = cam::cutting::CuttingProgram { name: number, comment, work_offset: setup.program.work_offset.max(1), operations };
    let gcode = cam::cutting::post_cutting(&program, &dialect, &settings).map_err(|e| bad(cmd, e.to_string()))?;
    let mut reply = json!({ "gcode": gcode, "lines": gcode.lines().count(), "dialect": dialect_id });
    if let Some(path) = &r.path {
        std::fs::write(path, &gcode).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
        reply["path"] = json!(path);
    }
    Ok(reply)
}

#[cfg(test)]
#[path = "cam_cutting_tests.rs"]
mod tests;
