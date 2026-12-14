//! PureCAD's turning (CAM phase 3): turning setups, lathe tools, the turning operations, their
//! toolpaths, the turned stock's simulation and the lathe's G-code.
//!
//! A turning setup is a [`CamSetup`] with a [`TurningSetup`] (Fusion's Operation Type Turning).
//! The part's profile is the model's exact section by a plane through the spindle axis
//! ([`solidcraft_kernel::revolved_face_section`]: the faces of revolution's lines and arcs, never a
//! mesh), read by the CAM crate as the lathe sees it ([`cam::turning::part_from_section`]). Work
//! coordinates: Z along the spindle axis towards the part's face, zero on the axis at the setup's
//! origin; X a radius across the cutting plane. The CAM crate makes the toolpaths and the
//! programs ([`cam::turning`]).
// PureCAD: CAM keeps the platform's maths, as crates/cam does (see its lib.rs).
#![allow(clippy::disallowed_methods)]

use serde_json::{Value, json};
use solidcraft_cam as cam;
use solidcraft_cam::turning::{self as turn, PV, TurnMove, TurnPart, TurnPath, TurnSide, TurningTool, TurningToolKind};
use solidcraft_doc::cam::{AxisDir, CamSetup};
use solidcraft_doc::cam_turning::{
    InsertShape, LatheTool, LatheToolKind, ToolHand, TurningOpKind, TurningOperation, TurningOrigin, TurningSetup, TurningSide, TurningSpeed,
    TurningStockMode,
};
use solidcraft_kernel::api::record::{Plane, Vec3};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam_turning::{
    LatheToolParams, LatheToolRef, LatheToolsOut, TurningGenerateOut, TurningOpOut, TurningOpParams, TurningOpRef, TurningPostOut, TurningPostParams,
    TurningSetupOut, TurningSetupParams, TurningSetupRef, TurningSimulateOut,
};
use crate::schema::output_schema_for;
use crate::{Result, Session};

const TURNING: &str = "CAM TURNING";
/// Setups a design may hold, operations a setup may hold and lathe tools a design may keep.
const MAX_SETUPS: usize = 100;
const MAX_OPERATIONS: usize = 500;
const MAX_TOOLS: usize = 99;
/// The rapid rate machining times are reckoned at (mm/min): no lathe is described yet.
const RAPID: f64 = 10_000.0;

const SETUP: TypedContract<TurningSetupParams> = TypedContract::new();
const SETUP_REF: TypedContract<TurningSetupRef> = TypedContract::new();
const TOOL: TypedContract<LatheToolParams> = TypedContract::new();
const TOOL_REF: TypedContract<LatheToolRef> = TypedContract::new();
const NO_TOOL: TypedContract<TurningSetupRef> = TypedContract::new();
const OPERATION: TypedContract<TurningOpParams> = TypedContract::new();
const OPERATION_REF: TypedContract<TurningOpRef> = TypedContract::new();
const SIMULATE: TypedContract<crate::schema::cam_turning::TurningSimulateParams> = TypedContract::new();
const POST: TypedContract<TurningPostParams> = TypedContract::new();

const SETUP_PARAMS: &str = "setup? (edit); name?; bodies?: [name] (default every shown body); axis?: +x|-x|+y|-y|+z|-z|auto (the spindle \
     axis; auto: found from the model's faces of revolution); flip?; origin?: model_front|stock_front|model_back; stock_mode?: \
     relative_cylinder|fixed_cylinder|fixed_tube; stock_radial_offset?, stock_front_offset?, stock_back_offset?: mm; stock_diameter?, \
     stock_inner_diameter?: mm; chuck_clearance?: mm (between the part's back and the jaws); dialect?: fanuc_turning|haas_turning|linuxcnc_turning; \
     max_rpm? (G50); home?: [X diameter, Z] (the tool change position); program?; comment?; work_offset?: 1-6 → setup: id";

const OP_PARAMS: &str = "setup?: id (default the last turning setup); name?; tool?: station (the design's lathe tool; default the library's \
     first of the right kind, else a new one); surface_speed?: m/min (G96) | rpm? (G97); feed?: mm/rev; coolant?; clearance?: mm (Radii); \
     retract?: mm (Linking); suppressed?; and the kind's own: side?: outside|inside; step? (face); depth?, allowance_x?, allowance_z? \
     (roughing); finishing? (bore); z_from?, z_to?, peck? (groove; none: the first groove); z?, to_diameter?, peck? (part-off); z_start?, \
     z_end, pitch, diameter?, thread_depth?, first_depth?, min_depth?, finish_allowance?, spring_passes?, run_in? (thread); corner_z?, \
     width?, angle? (chamfer) → operation: id, setup: id";

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("cam.turning.setup.new", "New Setup", crate::checked!("cam.turning.setup.new", setup_new))
        .at(TURNING, "SETUP")
        .icon("cam_turning_setup")
        .contract(&SETUP)
        .output(output_schema_for::<TurningSetupOut>)
        .params(SETUP_PARAMS),
    CommandSpec::new("cam.turning.setup.edit", "Edit Turning Setup", crate::checked!("cam.turning.setup.edit", setup_edit))
        .icon("edit")
        .contract(&SETUP)
        .output(output_schema_for::<TurningSetupOut>)
        .params(SETUP_PARAMS),
    CommandSpec::new("cam.turning.face", "Turning Face", crate::checked!("cam.turning.face", face_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_face")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.profile_roughing", "Turning Profile Roughing", crate::checked!("cam.turning.profile_roughing", roughing_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_roughing")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.profile_finishing", "Turning Profile Finishing", crate::checked!("cam.turning.profile_finishing", finishing_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_finishing")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.groove", "Turning Groove", crate::checked!("cam.turning.groove", groove_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_groove")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.part_off", "Turning Part-off", crate::checked!("cam.turning.part_off", part_off_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_part_off")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.thread", "Turning Thread", crate::checked!("cam.turning.thread", thread_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_thread")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.bore", "Turning Bore", crate::checked!("cam.turning.bore", bore_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_bore")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.chamfer", "Turning Chamfer", crate::checked!("cam.turning.chamfer", chamfer_new))
        .at(TURNING, "TURNING")
        .icon("cam_turning_chamfer")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params(OP_PARAMS),
    CommandSpec::new("cam.turning.operation.edit", "Edit Turning Operation", crate::checked!("cam.turning.operation.edit", operation_edit))
        .icon("edit")
        .contract(&OPERATION)
        .output(output_schema_for::<TurningOpOut>)
        .params("operation: id; and any of the operation's parameters → operation: id, setup: id"),
    CommandSpec::new(
        "cam.turning.operation.duplicate",
        "Duplicate Turning Operation",
        crate::checked!("cam.turning.operation.duplicate", operation_duplicate),
    )
    .icon("copy")
    .contract(&OPERATION_REF)
    .output(output_schema_for::<TurningOpOut>)
    .params("operation: id → operation: id (the copy, right after it), setup: id"),
    CommandSpec::new("cam.turning.operation.delete", "Delete Turning Operation", crate::checked!("cam.turning.operation.delete", operation_delete))
        .icon("delete")
        .contract(&OPERATION_REF)
        .output(output_schema_for::<TurningOpOut>)
        .params("operation: id → operation: id (deleted), setup: id"),
    CommandSpec::new("cam.turning.generate", "Generate", crate::checked!("cam.turning.generate", generate))
        .at(TURNING, "ACTIONS")
        .icon("cam_generate")
        .contract(&SETUP_REF)
        .output(output_schema_for::<TurningGenerateOut>)
        .noundo()
        .read_only()
        .params(
            "setup?: id → setup, frame: {origin, z, x} (the work frame in the world), part: {outside, inside: [[x, z, bulge]], stock_radius, \
             stock_inner_radius, stock_face, stock_back, chuck_z} (work mm, x a radius), operations: [{id, name, ok, error?, moves, points: \
             [[x, z]], rapid: [bool], cut_length (mm), time (s)}]",
        ),
    CommandSpec::new("cam.turning.simulate", "Simulate", crate::checked!("cam.turning.simulate", simulate))
        .at(TURNING, "ACTIONS")
        .icon("cam_simulate")
        .contract(&SIMULATE)
        .output(output_schema_for::<TurningSimulateOut>)
        .noundo()
        .read_only()
        .params(
            "setup?: id; step?: mm; tolerance?: mm → setup, frame, part, program (the CAM crate's turning program), stock: {z, inner, outer} \
             (the turned stock's radii per node), left (mm), gouges: [[x, z]], seconds, operations: [{id, name, ok, error?, start, end (s)}]",
        ),
    CommandSpec::new("cam.turning.post", "Post Process", crate::checked!("cam.turning.post", post))
        .at(TURNING, "ACTIONS")
        .icon("cam_post")
        .contract(&POST)
        .output(output_schema_for::<TurningPostOut>)
        .noundo()
        .read_only()
        .params(
            "setup?: id; dialect?: fanuc_turning|haas_turning|linuxcnc_turning; path?: the file to write; operations?: [id]; canned_cycles?; \
             line_numbers?; comments?; inches? → gcode, lines, dialect, path?",
        ),
    CommandSpec::new("cam.turning.tools", "Lathe Tools", crate::checked!("cam.turning.tools", tools_list))
        .at(TURNING, "MANAGE")
        .icon("cam_tool_library")
        .contract(&NO_TOOL)
        .output(output_schema_for::<LatheToolsOut>)
        .noundo()
        .read_only()
        .params("→ tools: [the design's lathe tools]"),
    CommandSpec::new("cam.turning.tool.put", "Save Lathe Tool", crate::checked!("cam.turning.tool.put", tool_put))
        .icon("cam_tool_library")
        .contract(&TOOL)
        .output(output_schema_for::<LatheToolsOut>)
        .params(
            "number: station 1-99; kind?: general|boring|grooving|parting|threading; name?; offset?; internal?; insert?: \
             c80|d55|v35|t60|w80|s90|round|groove|thread; inscribed_circle?, nose_radius?, width?, max_depth?, min_bore?: mm; hand?: \
             right|left|neutral; thread_angle?: degrees; pitch_range?: [least, most] mm; surface_speed?: m/min; feed_per_rev?: mm/rev → tools",
        ),
    CommandSpec::new("cam.turning.tool.delete", "Delete Lathe Tool", crate::checked!("cam.turning.tool.delete", tool_delete))
        .icon("delete")
        .contract(&TOOL_REF)
        .output(output_schema_for::<LatheToolsOut>)
        .params("number: station → tools"),
    CommandSpec::new("cam.turning.tool.starter", "Add Lathe Starter Tools", crate::checked!("cam.turning.tool.starter", tool_starter))
        .icon("cam_tool_library")
        .contract(&NO_TOOL)
        .output(output_schema_for::<LatheToolsOut>)
        .params("→ tools (a turning tool, a boring bar, grooving, parting and threading tools on free stations)"),
];

// --- small maths on [x, y, z] -----------------------------------------------------------------

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit3(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = dot3(a, a).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn finite(v: f64) -> bool {
    v.is_finite()
}

// --- the lathe's view of a setup --------------------------------------------------------------

/// A turning setup's part as the lathe sees it, and where the work coordinates are.
struct Lathe {
    /// The work origin in the world, the spindle axis (work +Z) and work +X.
    origin: [f64; 3],
    axis: [f64; 3],
    x: [f64; 3],
    part: TurnPart,
    /// The stock's back (towards the chuck) and the jaws' face, work Z.
    stock_back: f64,
    chuck_z: f64,
}

impl Lathe {
    fn frame(&self) -> Value {
        json!({ "origin": self.origin, "z": self.axis, "x": self.x })
    }

    fn part_json(&self) -> Value {
        let chain = |c: &[PV]| c.iter().map(|v| [v.x, v.z, v.bulge]).collect::<Vec<_>>();
        json!({
            "outside": chain(&self.part.outside),
            "inside": chain(&self.part.inside),
            "stock_radius": self.part.stock_radius,
            "stock_inner_radius": self.part.stock_inner_radius,
            "stock_face": self.part.stock_face,
            "stock_back": self.stock_back,
            "chuck_z": self.chuck_z,
        })
    }
}

/// The setup's turning, or a refusal for a milling setup.
fn turning_of<'a>(cmd: &str, setup: &'a CamSetup) -> Result<&'a TurningSetup> {
    setup
        .turning
        .as_ref()
        .ok_or_else(|| bad(cmd, format!("{} is a milling setup: make a turning setup with the Turning tab's New Setup", setup.name)))
}

/// The turning setup `id`, else the design's last turning setup.
fn turning_setup_id(s: &Session, cmd: &str, id: Option<u64>) -> Result<u64> {
    match id {
        Some(id) => {
            let setup = s.doc.cam.setup(id).ok_or_else(|| bad(cmd, format!("no setup {id}")))?;
            turning_of(cmd, setup)?;
            Ok(id)
        }
        None => s
            .doc
            .cam
            .setups
            .iter()
            .rev()
            .find(|x| x.turning.is_some())
            .map(|x| x.id)
            .ok_or_else(|| bad(cmd, "the design has no turning setup: make one with the Turning tab's New Setup first")),
    }
}

/// Reads the part, its axis and its stock from the setup's bodies' exact faces.
fn lathe(s: &Session, cmd: &str, setup: &CamSetup) -> Result<Lathe> {
    let turning = turning_of(cmd, setup)?;
    let st = s.world_state()?;
    let bodies: Vec<&solidcraft_doc::ModelBody> = st
        .bodies
        .iter()
        .filter(|b| {
            !setup.fixtures.contains(&b.name) && if setup.bodies.is_empty() { s.body_visible(&b.name) } else { setup.bodies.contains(&b.name) }
        })
        .collect();
    if bodies.is_empty() {
        return Err(bad(cmd, format!("{} has no body to turn", setup.name)));
    }
    if let Some(mesh) = bodies.iter().find(|b| b.body.is_mesh()) {
        return Err(bad(cmd, format!("{} is a mesh body: turning reads exact faces", mesh.name)));
    }
    let mut faces: Vec<(&solidcraft_kernel::Body, usize)> = Vec::new();
    for b in &bodies {
        for f in 0..b.body.face_count() {
            faces.push((&b.body, f));
        }
        if faces.len() > 20_000 {
            return Err(bad(cmd, "the model has too many faces to turn"));
        }
    }
    let found = solidcraft_kernel::guard("turning axis", || solidcraft_kernel::common_axis(&faces)).map_err(|e| bad(cmd, e.to_string()))?;
    let (on, found_axis) = match found {
        solidcraft_kernel::CommonAxis::About { origin, axis, .. } => (origin, axis),
        solidcraft_kernel::CommonAxis::NotAbout { .. } => {
            return Err(bad(
                cmd,
                "a face of the model does not turn about the spindle axis: turning needs bodies of revolution (a revolve, cylinders, cones) about one axis",
            ));
        }
        _ => return Err(bad(cmd, "no face of the model turns about an axis: turning needs a body of revolution")),
    };
    let found_axis = unit3(found_axis).ok_or_else(|| bad(cmd, "the model's axis has no direction"))?;
    let mut axis = match turning.axis {
        Some(dir) => {
            let v = dir.vector();
            if dot3(v, found_axis).abs() < 1.0 - 1e-6 {
                return Err(bad(cmd, format!("the model turns about another axis than {}", dir.id())));
            }
            v
        }
        None => {
            // Along the model axis it lies closest to.
            let k = (0..3).max_by(|&i, &j| found_axis[i].abs().total_cmp(&found_axis[j].abs())).unwrap_or(2);
            if found_axis[k] < 0.0 { [-found_axis[0], -found_axis[1], -found_axis[2]] } else { found_axis }
        }
    };
    if turning.flip {
        axis = [-axis[0], -axis[1], -axis[2]];
    }
    // Work X: square to the axis, from the model axis least along it.
    let k = (0..3).min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs())).unwrap_or(0);
    let mut e = [0.0; 3];
    e[k] = 1.0;
    let along = dot3(e, axis);
    let x = unit3([e[0] - along * axis[0], e[1] - along * axis[1], e[2] - along * axis[2]]).ok_or_else(|| bad(cmd, "no work X"))?;
    // The cutting plane: sketch x along the axis and y along work X, so counter-clockwise about
    // its normal is counter-clockwise as the lathe's profile is drawn (Z right, X up).
    let plane = Plane { origin: v3(on), x: v3(axis), y: v3(x) };
    let to_xz = |p: [f64; 3]| -> [f64; 2] {
        let d = sub3(p, on);
        [dot3(d, x), dot3(d, axis)]
    };
    let mut pieces = Vec::new();
    for (body, f) in &faces {
        let section = solidcraft_kernel::guard("turning section", || solidcraft_kernel::revolved_face_section(body, *f, &plane))
            .map_err(|e| bad(cmd, e.to_string()))?;
        let Some(section) = section else {
            return Err(bad(
                cmd,
                format!("face {f} of the model is not one of revolution about the spindle axis: turning needs bodies of revolution"),
            ));
        };
        for p in section {
            pieces.push(match p {
                solidcraft_kernel::AxialPiece::Line { start, end } => turn::SectionPiece::Line { a: to_xz(start), b: to_xz(end) },
                solidcraft_kernel::AxialPiece::Arc { centre, start, end } => {
                    turn::SectionPiece::Arc { centre: to_xz(centre), a: to_xz(start), b: to_xz(end), ccw: true }
                }
                solidcraft_kernel::AxialPiece::Circle { centre, radius } => turn::SectionPiece::Circle { centre: to_xz(centre), radius },
            });
        }
    }
    // Read once with room to spare, then place the stock and the origin.
    let raw = turn::part_from_section(&pieces, 1e9, 0.0, 1e9).map_err(|e| bad(cmd, e.to_string()))?;
    let (widest, face, back) = turn::silhouette::part_extent(&raw);
    let st_ = &turning.stock;
    let (radius, inner) = match st_.mode {
        TurningStockMode::RelativeCylinder => (widest + st_.radial_offset, 0.5 * st_.inner_diameter),
        TurningStockMode::FixedCylinder | TurningStockMode::FixedTube => {
            let d = st_.diameter.ok_or_else(|| bad(cmd, "a fixed stock needs its diameter"))?;
            let inner = if st_.mode == TurningStockMode::FixedTube { 0.5 * st_.inner_diameter } else { 0.0 };
            (0.5 * d, inner)
        }
    };
    if radius < widest - 1e-9 {
        return Err(bad(cmd, format!("the stock ({:.3} mm across) is narrower than the part ({:.3} mm)", 2.0 * radius, 2.0 * widest)));
    }
    if inner > 0.0 && raw.inside.is_empty() {
        return Err(bad(cmd, "the stock's bore would go through a part that is solid at its face"));
    }
    let z0 = match turning.origin {
        TurningOrigin::ModelFront => face,
        TurningOrigin::StockFront => face + st_.front_offset,
        TurningOrigin::ModelBack => back,
    };
    let shift = |c: &[PV]| c.iter().map(|v| PV::arc(v.x, v.z - z0, v.bulge)).collect::<Vec<_>>();
    let part = TurnPart {
        outside: shift(&raw.outside),
        inside: shift(&raw.inside),
        stock_radius: radius,
        stock_inner_radius: inner,
        stock_face: face + st_.front_offset - z0,
    };
    part.validate().map_err(|e| bad(cmd, e))?;
    let origin = [on[0] + z0 * axis[0], on[1] + z0 * axis[1], on[2] + z0 * axis[2]];
    Ok(Lathe { origin, axis, x, part, stock_back: back - st_.back_offset - z0, chuck_z: back - turning.chuck_clearance - z0 })
}

// --- tools ------------------------------------------------------------------------------------

/// The CAM crate's tool for a lathe tool.
fn cam_tool(t: &LatheTool) -> TurningTool {
    let kind = match t.kind {
        LatheToolKind::General if !t.internal => TurningToolKind::Turning,
        LatheToolKind::General | LatheToolKind::Boring => TurningToolKind::Boring { bar_diameter: if t.min_bore > 0.0 { t.min_bore } else { 1.0 } },
        LatheToolKind::Grooving => TurningToolKind::Grooving { width: t.width, inside: t.internal },
        LatheToolKind::Parting => TurningToolKind::Parting { width: t.width },
        LatheToolKind::Threading => TurningToolKind::Threading { angle: t.thread_angle, inside: t.internal },
    };
    TurningTool { number: t.number, offset: t.offset, name: t.label(), kind, nose_radius: t.nose_radius, max_depth: t.max_depth }
}

fn tool_kind(cmd: &str, text: &str) -> Result<LatheToolKind> {
    Ok(match text {
        "general" | "turning" => LatheToolKind::General,
        "boring" => LatheToolKind::Boring,
        "grooving" => LatheToolKind::Grooving,
        "parting" => LatheToolKind::Parting,
        "threading" => LatheToolKind::Threading,
        _ => return Err(bad(cmd, "`kind` must be general, boring, grooving, parting or threading")),
    })
}

fn insert_shape(cmd: &str, text: &str) -> Result<InsertShape> {
    Ok(match text.to_ascii_lowercase().as_str() {
        "c80" => InsertShape::C80,
        "d55" => InsertShape::D55,
        "v35" => InsertShape::V35,
        "t60" => InsertShape::T60,
        "w80" => InsertShape::W80,
        "s90" => InsertShape::S90,
        "round" => InsertShape::Round,
        "groove" => InsertShape::Groove,
        "thread" => InsertShape::Thread,
        _ => return Err(bad(cmd, "`insert` must be c80, d55, v35, t60, w80, s90, round, groove or thread")),
    })
}

/// Checks a lathe tool's numbers and that its kind has what it needs.
fn check_tool(cmd: &str, t: &LatheTool) -> Result<()> {
    if !(1..=99).contains(&t.number) || t.offset > 99 {
        return Err(bad(cmd, "a turret station and an offset number are from 1 to 99"));
    }
    let lengths = [t.inscribed_circle, t.nose_radius, t.width, t.max_depth, t.min_bore, t.thread_angle, t.surface_speed, t.feed_per_rev];
    if !lengths.iter().all(|v| finite(*v) && *v >= 0.0) {
        return Err(bad(cmd, "a lathe tool's sizes, speed and feed must be numbers of zero or more"));
    }
    if t.name.len() > 200 {
        return Err(bad(cmd, "the tool's name is too long"));
    }
    if t.max_depth <= 0.0 || t.surface_speed <= 0.0 || t.feed_per_rev <= 0.0 {
        return Err(bad(cmd, "a lathe tool needs a depth of cut, a surface speed and a feed above zero"));
    }
    if matches!(t.kind, LatheToolKind::Grooving | LatheToolKind::Parting) && !(t.width > 0.0 && 2.0 * t.nose_radius <= t.width) {
        return Err(bad(cmd, "a grooving or parting tool needs a width above zero and at least twice its corner radius"));
    }
    if t.kind == LatheToolKind::Threading && !(t.thread_angle > 0.0 && t.thread_angle < 120.0) {
        return Err(bad(cmd, "a threading insert's angle must be between 0 and 120 degrees"));
    }
    if let Some([lo, hi]) = t.pitch_range
        && !(finite(lo) && finite(hi) && lo > 0.0 && lo <= hi)
    {
        return Err(bad(cmd, "a pitch range is [least, most], both above zero"));
    }
    if t.kind == LatheToolKind::Parting && t.internal {
        return Err(bad(cmd, "a parting tool cuts on the outside"));
    }
    Ok(())
}

fn tools_json(s: &Session) -> Value {
    json!({ "tools": s.doc.cam.lathe_tools })
}

fn tools_list(s: &mut Session, p: &Value) -> Result<Value> {
    let _: crate::schema::cam_turning::TurningSetupRef = crate::schema::read("cam.turning.tools", p)?;
    Ok(tools_json(s))
}

fn tool_put(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.tool.put";
    let r: LatheToolParams = crate::schema::read(CMD, p)?;
    let kind = match &r.kind {
        Some(k) => tool_kind(CMD, k)?,
        None => s.doc.cam.lathe_tools.iter().find(|t| t.number == r.number).map_or(LatheToolKind::General, |t| t.kind),
    };
    let mut t = match s.doc.cam.lathe_tools.iter().find(|t| t.number == r.number) {
        Some(old) if old.kind == kind => old.clone(),
        _ => LatheTool::new(r.number, kind),
    };
    if let Some(v) = r.name {
        t.name = v;
    }
    if let Some(v) = r.offset {
        t.offset = v;
    }
    if let Some(v) = r.internal {
        t.internal = v || kind == LatheToolKind::Boring;
    }
    if let Some(v) = &r.insert {
        t.insert = insert_shape(CMD, v)?;
    }
    if let Some(v) = &r.hand {
        t.hand = match v.as_str() {
            "right" => ToolHand::Right,
            "left" => ToolHand::Left,
            "neutral" => ToolHand::Neutral,
            _ => return Err(bad(CMD, "`hand` must be right, left or neutral")),
        };
    }
    for (field, value) in [
        (&mut t.inscribed_circle, r.inscribed_circle),
        (&mut t.nose_radius, r.nose_radius),
        (&mut t.width, r.width),
        (&mut t.max_depth, r.max_depth),
        (&mut t.min_bore, r.min_bore),
        (&mut t.thread_angle, r.thread_angle),
        (&mut t.surface_speed, r.surface_speed),
        (&mut t.feed_per_rev, r.feed_per_rev),
    ] {
        if let Some(v) = value {
            *field = v;
        }
    }
    if let Some(range) = &r.pitch_range {
        t.pitch_range = match range.as_slice() {
            [] => None,
            [lo, hi] => Some([*lo, *hi]),
            _ => return Err(bad(CMD, "`pitch_range` is [least, most]")),
        };
    }
    check_tool(CMD, &t)?;
    let plan = &mut s.doc_mut().cam;
    match plan.lathe_tools.iter_mut().find(|x| x.number == t.number) {
        Some(x) => *x = t,
        None => {
            if plan.lathe_tools.len() >= MAX_TOOLS {
                return Err(bad(CMD, "the lathe tool library is full"));
            }
            plan.lathe_tools.push(t);
            plan.lathe_tools.sort_by_key(|x| x.number);
        }
    }
    Ok(tools_json(s))
}

fn tool_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.tool.delete";
    let r: LatheToolRef = crate::schema::read(CMD, p)?;
    if !s.doc.cam.lathe_tools.iter().any(|t| t.number == r.number) {
        return Err(bad(CMD, format!("no lathe tool on station {}", r.number)));
    }
    s.doc_mut().cam.lathe_tools.retain(|t| t.number != r.number);
    Ok(tools_json(s))
}

/// The lowest turret station no lathe tool holds.
fn free_station(s: &Session) -> Option<u32> {
    (1..=99).find(|n| !s.doc.cam.lathe_tools.iter().any(|t| t.number == *n))
}

fn tool_starter(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.tool.starter";
    let _: TurningSetupRef = crate::schema::read(CMD, p)?;
    let kinds = [
        (LatheToolKind::General, false),
        (LatheToolKind::Boring, true),
        (LatheToolKind::Grooving, false),
        (LatheToolKind::Parting, false),
        (LatheToolKind::Threading, false),
        (LatheToolKind::Threading, true),
    ];
    for (kind, internal) in kinds {
        let Some(n) = free_station(s) else {
            return Err(bad(CMD, "every turret station holds a tool"));
        };
        let mut t = LatheTool::new(n, kind);
        t.internal = internal;
        s.doc_mut().cam.lathe_tools.push(t);
    }
    s.doc_mut().cam.lathe_tools.sort_by_key(|x| x.number);
    Ok(tools_json(s))
}

/// The tool an operation of `kind` on `side` needs, in words, and whether `t` is one.
fn tool_fits(kind: &TurningOpKind, t: &LatheTool) -> std::result::Result<(), &'static str> {
    let inside = |side: &TurningSide| *side == TurningSide::Inside;
    let ok = match kind {
        TurningOpKind::Face { .. } => t.kind == LatheToolKind::General && !t.internal,
        TurningOpKind::ProfileRoughing { side, .. } | TurningOpKind::ProfileFinishing { side } | TurningOpKind::Chamfer { side, .. } => {
            if inside(side) {
                t.kind == LatheToolKind::Boring || (t.kind == LatheToolKind::General && t.internal)
            } else {
                t.kind == LatheToolKind::General && !t.internal
            }
        }
        TurningOpKind::Groove { side, .. } => t.kind == LatheToolKind::Grooving && t.internal == inside(side),
        TurningOpKind::PartOff { .. } => t.kind == LatheToolKind::Parting,
        TurningOpKind::Thread { side, .. } => t.kind == LatheToolKind::Threading && t.internal == inside(side),
    };
    if ok {
        return Ok(());
    }
    Err(match kind {
        TurningOpKind::Face { .. } => "facing needs an outside turning tool",
        TurningOpKind::ProfileRoughing { side: TurningSide::Inside, .. }
        | TurningOpKind::ProfileFinishing { side: TurningSide::Inside }
        | TurningOpKind::Chamfer { side: TurningSide::Inside, .. } => "the bore needs a boring bar",
        TurningOpKind::ProfileRoughing { .. } | TurningOpKind::ProfileFinishing { .. } | TurningOpKind::Chamfer { .. } => {
            "the outside needs an outside turning tool"
        }
        TurningOpKind::Groove { side: TurningSide::Inside, .. } => "a groove in the bore needs an inside grooving tool",
        TurningOpKind::Groove { .. } => "an outside groove needs an outside grooving tool",
        TurningOpKind::PartOff { .. } => "parting off needs a parting tool",
        TurningOpKind::Thread { side: TurningSide::Inside, .. } => "a thread in the bore needs an inside threading tool",
        TurningOpKind::Thread { .. } => "an outside thread needs an outside threading tool",
    })
}

/// The kind and side of tool an operation needs, for a new one.
fn needed_tool(kind: &TurningOpKind) -> (LatheToolKind, bool) {
    let inside = |side: &TurningSide| *side == TurningSide::Inside;
    match kind {
        TurningOpKind::Face { .. } => (LatheToolKind::General, false),
        TurningOpKind::ProfileRoughing { side, .. } | TurningOpKind::ProfileFinishing { side } | TurningOpKind::Chamfer { side, .. } => {
            if inside(side) { (LatheToolKind::Boring, true) } else { (LatheToolKind::General, false) }
        }
        TurningOpKind::Groove { side, .. } => (LatheToolKind::Grooving, inside(side)),
        TurningOpKind::PartOff { .. } => (LatheToolKind::Parting, false),
        TurningOpKind::Thread { side, .. } => (LatheToolKind::Threading, inside(side)),
    }
}

// --- operations -------------------------------------------------------------------------------

fn side_of(cmd: &str, text: Option<&str>, old: TurningSide) -> Result<TurningSide> {
    match text {
        None => Ok(old),
        Some("outside") => Ok(TurningSide::Outside),
        Some("inside") => Ok(TurningSide::Inside),
        Some(_) => Err(bad(cmd, "`side` must be outside or inside")),
    }
}

fn positive(cmd: &str, name: &str, v: Option<f64>) -> Result<Option<f64>> {
    match v {
        Some(v) if !(finite(v) && v > 0.0) => Err(bad(cmd, format!("`{name}` must be above zero"))),
        other => Ok(other),
    }
}

fn not_negative(cmd: &str, name: &str, v: Option<f64>) -> Result<Option<f64>> {
    match v {
        Some(v) if !(finite(v) && v >= 0.0) => Err(bad(cmd, format!("`{name}` must be zero or more"))),
        other => Ok(other),
    }
}

fn a_number(cmd: &str, name: &str, v: Option<f64>) -> Result<Option<f64>> {
    match v {
        Some(v) if !finite(v) => Err(bad(cmd, format!("`{name}` must be a number"))),
        other => Ok(other),
    }
}

/// Refuses parameters the operation's kind does not take.
fn only_for(cmd: &str, kind: &TurningOpKind, r: &TurningOpParams) -> Result<()> {
    let key = kind.key();
    let fields: [(&str, bool, &[&str]); 19] = [
        ("step", r.step.is_some(), &["face"]),
        ("depth", r.depth.is_some(), &["profile_roughing"]),
        ("allowance_x", r.allowance_x.is_some(), &["profile_roughing"]),
        ("allowance_z", r.allowance_z.is_some(), &["profile_roughing"]),
        ("z_from", r.z_from.is_some(), &["groove"]),
        ("z_to", r.z_to.is_some(), &["groove"]),
        ("peck", r.peck.is_some(), &["groove", "part_off"]),
        ("z", r.z.is_some(), &["part_off"]),
        ("to_diameter", r.to_diameter.is_some(), &["part_off"]),
        ("z_start", r.z_start.is_some(), &["thread"]),
        ("z_end", r.z_end.is_some(), &["thread"]),
        ("pitch", r.pitch.is_some(), &["thread"]),
        ("diameter", r.diameter.is_some(), &["thread"]),
        ("thread_depth", r.thread_depth.is_some(), &["thread"]),
        ("first_depth", r.first_depth.is_some(), &["thread"]),
        ("spring_passes", r.spring_passes.is_some(), &["thread"]),
        ("corner_z", r.corner_z.is_some(), &["chamfer"]),
        ("width", r.width.is_some(), &["chamfer"]),
        ("angle", r.angle.is_some(), &["chamfer"]),
    ];
    for (name, given, kinds) in fields {
        if given && !kinds.contains(&key) {
            return Err(bad(cmd, format!("`{name}` is not a parameter of {}", kind.words())));
        }
    }
    if (r.min_depth.is_some() || r.finish_allowance.is_some() || r.run_in.is_some()) && key != "thread" {
        return Err(bad(cmd, format!("`min_depth`, `finish_allowance` and `run_in` are threading's, not {}'s", kind.words())));
    }
    Ok(())
}

/// Applies the kind's own parameters to `kind`.
fn apply_kind(cmd: &str, kind: &mut TurningOpKind, r: &TurningOpParams) -> Result<()> {
    only_for(cmd, kind, r)?;
    match kind {
        TurningOpKind::Face { step } => {
            if let Some(v) = positive(cmd, "step", r.step)? {
                *step = v;
            }
        }
        TurningOpKind::ProfileRoughing { side, depth, allowance_x, allowance_z } => {
            *side = side_of(cmd, r.side.as_deref(), *side)?;
            if let Some(v) = positive(cmd, "depth", r.depth)? {
                *depth = v;
            }
            if let Some(v) = not_negative(cmd, "allowance_x", r.allowance_x)? {
                *allowance_x = v;
            }
            if let Some(v) = not_negative(cmd, "allowance_z", r.allowance_z)? {
                *allowance_z = v;
            }
        }
        TurningOpKind::ProfileFinishing { side } => *side = side_of(cmd, r.side.as_deref(), *side)?,
        TurningOpKind::Groove { side, z_range, peck } => {
            *side = side_of(cmd, r.side.as_deref(), *side)?;
            match (a_number(cmd, "z_from", r.z_from)?, a_number(cmd, "z_to", r.z_to)?) {
                (Some(a), Some(b)) => {
                    if (a - b).abs() < 1e-9 {
                        return Err(bad(cmd, "a groove's `z_from` and `z_to` must differ"));
                    }
                    *z_range = Some([a.max(b), a.min(b)]);
                }
                (None, None) => {}
                _ => return Err(bad(cmd, "give a groove both `z_from` and `z_to`, or neither (the first groove)")),
            }
            if let Some(v) = not_negative(cmd, "peck", r.peck)? {
                *peck = v;
            }
        }
        TurningOpKind::PartOff { z, to_diameter, peck } => {
            if let Some(v) = a_number(cmd, "z", r.z)? {
                *z = Some(v);
            }
            if let Some(v) = not_negative(cmd, "to_diameter", r.to_diameter)? {
                *to_diameter = v;
            }
            if let Some(v) = not_negative(cmd, "peck", r.peck)? {
                *peck = v;
            }
        }
        TurningOpKind::Thread { side, z_start, z_end, pitch, diameter, depth, first_depth, min_depth, finish_allowance, spring_passes } => {
            *side = side_of(cmd, r.side.as_deref(), *side)?;
            if let Some(v) = a_number(cmd, "z_start", r.z_start)? {
                *z_start = Some(v);
            }
            if let Some(v) = a_number(cmd, "z_end", r.z_end)? {
                *z_end = v;
            }
            if let Some(v) = positive(cmd, "pitch", r.pitch)? {
                *pitch = v;
            }
            if let Some(v) = positive(cmd, "diameter", r.diameter)? {
                *diameter = Some(v);
            }
            if let Some(v) = positive(cmd, "thread_depth", r.thread_depth)? {
                *depth = Some(v);
            }
            if let Some(v) = positive(cmd, "first_depth", r.first_depth)? {
                *first_depth = v;
            }
            if let Some(v) = positive(cmd, "min_depth", r.min_depth)? {
                *min_depth = v;
            }
            if let Some(v) = not_negative(cmd, "finish_allowance", r.finish_allowance)? {
                *finish_allowance = v;
            }
            if let Some(v) = r.spring_passes {
                if !(1..=99).contains(&v) {
                    return Err(bad(cmd, "`spring_passes` must be from 1 to 99"));
                }
                *spring_passes = v;
            }
            if z_start.is_some_and(|a| a <= *z_end) {
                return Err(bad(cmd, "a thread runs from `z_start` towards the chuck: `z_end` must be below it"));
            }
        }
        TurningOpKind::Chamfer { side, corner_z, width, angle } => {
            *side = side_of(cmd, r.side.as_deref(), *side)?;
            if let Some(v) = a_number(cmd, "corner_z", r.corner_z)? {
                *corner_z = Some(v);
            }
            if let Some(v) = positive(cmd, "width", r.width)? {
                *width = v;
            }
            if let Some(v) = a_number(cmd, "angle", r.angle)? {
                if !(v > 0.5 && v < 89.5) {
                    return Err(bad(cmd, "a chamfer's `angle` must be between 0 and 90 degrees"));
                }
                *angle = v;
            }
        }
    }
    Ok(())
}

/// Applies what every operation takes.
fn apply_common(s: &Session, cmd: &str, op: &mut TurningOperation, r: &TurningOpParams, new: bool) -> Result<()> {
    if let Some(name) = &r.name {
        if name.trim().is_empty() || name.len() > 200 {
            return Err(bad(cmd, "a name is 1 to 200 characters"));
        }
        op.name = name.clone();
    }
    // The tool: the one asked for, else (new) the library's first that fits, else a new one.
    let tool_changed = r.tool.is_some();
    if let Some(n) = r.tool {
        op.tool = s.doc.cam.lathe_tools.iter().find(|t| t.number == n).cloned().ok_or_else(|| bad(cmd, format!("no lathe tool on station {n}")))?;
    }
    tool_fits(&op.kind, &op.tool).map_err(|e| bad(cmd, format!("{e}: tool {} is a {}", op.tool.number, op.tool.label())))?;
    if new || tool_changed {
        op.feed = op.tool.feed_per_rev;
        op.speed = TurningSpeed::Css { surface_speed: op.tool.surface_speed };
    }
    match (positive(cmd, "surface_speed", r.surface_speed)?, positive(cmd, "rpm", r.rpm)?) {
        (Some(_), Some(_)) => return Err(bad(cmd, "give `surface_speed` (G96) or `rpm` (G97), not both")),
        (Some(v), None) => op.speed = TurningSpeed::Css { surface_speed: v },
        (None, Some(v)) => op.speed = TurningSpeed::Rpm { rpm: v },
        (None, None) => {}
    }
    if let Some(v) = positive(cmd, "feed", r.feed)? {
        op.feed = v;
    }
    if let Some(v) = r.coolant {
        op.coolant = v;
    }
    if let Some(v) = positive(cmd, "clearance", r.clearance)? {
        op.clearance = v;
    }
    if let Some(v) = positive(cmd, "retract", r.retract)? {
        op.retract = v;
    }
    if let Some(v) = not_negative(cmd, "run_in", r.run_in)? {
        op.run_in = v;
    }
    if let Some(v) = r.suppressed {
        op.suppressed = v;
    }
    Ok(())
}

/// The tool a new operation starts with: `tool` if given, else the library's first that fits,
/// else a new one on a free station, added to the library.
fn starting_tool(s: &mut Session, cmd: &str, kind: &TurningOpKind, asked: Option<u32>) -> Result<LatheTool> {
    if let Some(n) = asked {
        return s.doc.cam.lathe_tools.iter().find(|t| t.number == n).cloned().ok_or_else(|| bad(cmd, format!("no lathe tool on station {n}")));
    }
    if let Some(t) = s.doc.cam.lathe_tools.iter().find(|t| tool_fits(kind, t).is_ok()) {
        return Ok(t.clone());
    }
    let n = free_station(s).ok_or_else(|| bad(cmd, "every turret station holds a tool: pick one with `tool`"))?;
    let (k, internal) = needed_tool(kind);
    let mut t = LatheTool::new(n, k);
    t.internal = internal;
    s.doc_mut().cam.lathe_tools.push(t.clone());
    s.doc_mut().cam.lathe_tools.sort_by_key(|x| x.number);
    Ok(t)
}

fn new_operation(s: &mut Session, cmd: &str, p: &Value, kind: impl FnOnce(&TurningOpParams) -> Result<TurningOpKind>) -> Result<Value> {
    let r: TurningOpParams = crate::schema::read(cmd, p)?;
    if r.operation.is_some() {
        return Err(bad(cmd, "`operation` is for cam.turning.operation.edit"));
    }
    let setup_id = turning_setup_id(s, cmd, r.setup)?;
    let mut kind = kind(&r)?;
    apply_kind(cmd, &mut kind, &r)?;
    let count = s.doc.cam.setup(setup_id).and_then(|x| x.turning.as_ref()).map_or(0, |t| t.operations.len());
    if count >= MAX_OPERATIONS {
        return Err(bad(cmd, "the setup holds too many operations"));
    }
    // Check the tool before anything is added to the library.
    if let Some(n) = r.tool {
        let t = s.doc.cam.lathe_tools.iter().find(|t| t.number == n).ok_or_else(|| bad(cmd, format!("no lathe tool on station {n}")))?;
        tool_fits(&kind, t).map_err(|e| bad(cmd, format!("{e}: tool {n} is a {}", t.label())))?;
    }
    let tool = starting_tool(s, cmd, &kind, r.tool)?;
    let words = kind.words();
    let same = s.doc.cam.setups.iter().flat_map(|x| x.turning.iter().flat_map(|t| t.operations.iter())).filter(|o| o.kind.words() == words).count();
    let id = s.doc_mut().allocate_id()?;
    let mut op = TurningOperation {
        id,
        name: format!("{words}{}", same + 1),
        speed: TurningSpeed::Css { surface_speed: tool.surface_speed },
        feed: tool.feed_per_rev,
        tool,
        coolant: true,
        clearance: 2.0,
        retract: 0.5,
        run_in: 3.0,
        suppressed: false,
        kind,
    };
    let common = TurningOpParams { tool: None, ..r };
    apply_common(s, cmd, &mut op, &common, true)?;
    let turning = s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.turning.as_mut()).ok_or_else(|| bad(cmd, "the setup is gone"))?;
    turning.operations.push(op);
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn face_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.face", p, |_| Ok(TurningOpKind::Face { step: 1.0 }))
}

fn roughing_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.profile_roughing", p, |_| {
        Ok(TurningOpKind::ProfileRoughing { side: TurningSide::Outside, depth: 1.5, allowance_x: 0.2, allowance_z: 0.1 })
    })
}

fn finishing_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.profile_finishing", p, |_| Ok(TurningOpKind::ProfileFinishing { side: TurningSide::Outside }))
}

fn groove_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.groove", p, |_| Ok(TurningOpKind::Groove { side: TurningSide::Outside, z_range: None, peck: 0.0 }))
}

fn part_off_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.part_off", p, |_| Ok(TurningOpKind::PartOff { z: None, to_diameter: 0.0, peck: 0.0 }))
}

fn thread_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.thread";
    new_operation(s, CMD, p, |r| {
        let (Some(_), Some(pitch)) = (r.z_end, r.pitch) else {
            return Err(bad(CMD, "a thread needs `z_end` (where it ends, work Z) and `pitch` (mm)"));
        };
        Ok(TurningOpKind::Thread {
            side: TurningSide::Outside,
            z_start: None,
            z_end: 0.0,
            pitch,
            diameter: None,
            depth: None,
            first_depth: (0.3 * pitch).clamp(0.05, 0.5),
            min_depth: 0.05,
            finish_allowance: 0.0,
            spring_passes: 1,
        })
    })
}

fn bore_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.bore";
    if p.get("side").and_then(Value::as_str).is_some_and(|v| v != "inside") {
        return Err(bad(CMD, "Turning Bore cuts the bore: leave `side` out"));
    }
    let finishing = p.get("finishing").and_then(Value::as_bool).unwrap_or(false);
    let mut p = p.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("finishing");
    }
    new_operation(s, CMD, &p, |_| {
        Ok(if finishing {
            TurningOpKind::ProfileFinishing { side: TurningSide::Inside }
        } else {
            TurningOpKind::ProfileRoughing { side: TurningSide::Inside, depth: 1.0, allowance_x: 0.2, allowance_z: 0.1 }
        })
    })
}

fn chamfer_new(s: &mut Session, p: &Value) -> Result<Value> {
    new_operation(s, "cam.turning.chamfer", p, |_| Ok(TurningOpKind::Chamfer { side: TurningSide::Outside, corner_z: None, width: 0.5, angle: 45.0 }))
}

/// The setup and place of a turning operation.
fn find_op(s: &Session, cmd: &str, id: u64) -> Result<(u64, usize)> {
    for setup in &s.doc.cam.setups {
        if let Some(i) = setup.turning.as_ref().and_then(|t| t.operations.iter().position(|o| o.id == id)) {
            return Ok((setup.id, i));
        }
    }
    Err(bad(cmd, format!("no turning operation {id}")))
}

fn operation_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.operation.edit";
    let r: TurningOpParams = crate::schema::read(CMD, p)?;
    let id = r.operation.ok_or_else(|| bad(CMD, "`operation` is required"))?;
    if r.setup.is_some() || r.finishing.is_some() {
        return Err(bad(CMD, "`setup` and `finishing` are not changed here"));
    }
    let (setup_id, i) = find_op(s, CMD, id)?;
    let mut op =
        s.doc.cam.setup(setup_id).and_then(|x| x.turning.as_ref()).and_then(|t| t.operations.get(i)).cloned().ok_or_else(|| bad(CMD, "gone"))?;
    apply_kind(CMD, &mut op.kind, &r)?;
    apply_common(s, CMD, &mut op, &r, false)?;
    let slot =
        s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.turning.as_mut()).and_then(|t| t.operations.get_mut(i)).ok_or_else(|| bad(CMD, "gone"))?;
    *slot = op;
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn operation_duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.operation.duplicate";
    let r: TurningOpRef = crate::schema::read(CMD, p)?;
    let (setup_id, i) = find_op(s, CMD, r.operation)?;
    let mut op =
        s.doc.cam.setup(setup_id).and_then(|x| x.turning.as_ref()).and_then(|t| t.operations.get(i)).cloned().ok_or_else(|| bad(CMD, "gone"))?;
    let count = s.doc.cam.setup(setup_id).and_then(|x| x.turning.as_ref()).map_or(0, |t| t.operations.len());
    if count >= MAX_OPERATIONS {
        return Err(bad(CMD, "the setup holds too many operations"));
    }
    let id = s.doc_mut().allocate_id()?;
    op.id = id;
    op.name = format!("{} (2)", op.name);
    let turning = s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.turning.as_mut()).ok_or_else(|| bad(CMD, "gone"))?;
    turning.operations.insert(i + 1, op);
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn operation_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.operation.delete";
    let r: TurningOpRef = crate::schema::read(CMD, p)?;
    let (setup_id, i) = find_op(s, CMD, r.operation)?;
    if let Some(t) = s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.turning.as_mut())
        && i < t.operations.len()
    {
        t.operations.remove(i);
    }
    Ok(json!({ "operation": r.operation, "setup": setup_id }))
}

// --- setups -----------------------------------------------------------------------------------

fn apply_setup(cmd: &str, setup: &mut CamSetup, r: &TurningSetupParams) -> Result<()> {
    if let Some(name) = &r.name {
        if name.trim().is_empty() || name.len() > 200 {
            return Err(bad(cmd, "a name is 1 to 200 characters"));
        }
        setup.name = name.clone();
    }
    if let Some(bodies) = &r.bodies {
        if bodies.len() > 1000 {
            return Err(bad(cmd, "too many bodies"));
        }
        setup.bodies = bodies.clone();
    }
    if let Some(v) = &r.program {
        if v.len() > 40 {
            return Err(bad(cmd, "the program's name is too long"));
        }
        setup.program.number = v.clone();
    }
    if let Some(v) = &r.comment {
        if v.len() > 200 {
            return Err(bad(cmd, "the program's comment is too long"));
        }
        setup.program.comment = v.clone();
    }
    if let Some(v) = r.work_offset {
        if !(1..=6).contains(&v) {
            return Err(bad(cmd, "`work_offset` must be 1 to 6 (G54 to G59)"));
        }
        setup.program.work_offset = v;
    }
    let t = setup.turning.get_or_insert_with(TurningSetup::default);
    if let Some(v) = &r.axis {
        t.axis = match v.as_str() {
            "auto" | "" => None,
            id => Some(AxisDir::from_id(id).ok_or_else(|| bad(cmd, "`axis` must be +x, -x, +y, -y, +z, -z or auto"))?),
        };
    }
    if let Some(v) = r.flip {
        t.flip = v;
    }
    if let Some(v) = &r.origin {
        t.origin = match v.as_str() {
            "model_front" => TurningOrigin::ModelFront,
            "stock_front" => TurningOrigin::StockFront,
            "model_back" => TurningOrigin::ModelBack,
            _ => return Err(bad(cmd, "`origin` must be model_front, stock_front or model_back")),
        };
    }
    if let Some(v) = &r.stock_mode {
        t.stock.mode = match v.as_str() {
            "relative_cylinder" => TurningStockMode::RelativeCylinder,
            "fixed_cylinder" => TurningStockMode::FixedCylinder,
            "fixed_tube" => TurningStockMode::FixedTube,
            _ => return Err(bad(cmd, "`stock_mode` must be relative_cylinder, fixed_cylinder or fixed_tube")),
        };
    }
    for (name, field, value) in [
        ("stock_radial_offset", &mut t.stock.radial_offset, r.stock_radial_offset),
        ("stock_front_offset", &mut t.stock.front_offset, r.stock_front_offset),
        ("stock_back_offset", &mut t.stock.back_offset, r.stock_back_offset),
        ("stock_inner_diameter", &mut t.stock.inner_diameter, r.stock_inner_diameter),
        ("chuck_clearance", &mut t.chuck_clearance, r.chuck_clearance),
    ] {
        if let Some(v) = not_negative(cmd, name, value)? {
            if v > 1e5 {
                return Err(bad(cmd, format!("`{name}` is too large")));
            }
            *field = v;
        }
    }
    if let Some(v) = positive(cmd, "stock_diameter", r.stock_diameter)? {
        t.stock.diameter = Some(v);
    }
    if t.stock.mode != TurningStockMode::RelativeCylinder && t.stock.diameter.is_none() {
        return Err(bad(cmd, "a fixed stock needs `stock_diameter`"));
    }
    if t.stock.mode == TurningStockMode::FixedTube && t.stock.diameter.is_some_and(|d| t.stock.inner_diameter >= d) {
        return Err(bad(cmd, "the tube's bore must be narrower than the tube"));
    }
    if let Some(v) = &r.dialect {
        if turn::turning_dialect(v).is_none() {
            return Err(bad(cmd, format!("`dialect` must be one of {}", dialect_ids().join(", "))));
        }
        t.dialect = v.clone();
    }
    if let Some(v) = positive(cmd, "max_rpm", r.max_rpm)? {
        if v > 100_000.0 {
            return Err(bad(cmd, "`max_rpm` is too large"));
        }
        t.max_rpm = v;
    }
    if let Some(home) = &r.home {
        t.home = match home.as_slice() {
            [] => None,
            [d, z] if finite(*d) && finite(*z) && *d >= 0.0 => Some([*d, *z]),
            _ => return Err(bad(cmd, "`home` is [X diameter, Z] in work mm, or [] for clear of the stock")),
        };
    }
    Ok(())
}

fn dialect_ids() -> Vec<&'static str> {
    turn::turning_dialects().iter().map(|d| d.id()).collect()
}

fn setup_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.setup.new";
    let r: TurningSetupParams = crate::schema::read(CMD, p)?;
    if r.setup.is_some() {
        return Err(bad(CMD, "`setup` is for cam.turning.setup.edit"));
    }
    if s.doc.cam.setups.len() >= MAX_SETUPS {
        return Err(bad(CMD, "too many setups"));
    }
    let id = s.doc_mut().allocate_id()?;
    let mut setup = CamSetup::new(id, format!("Setup{}", s.doc.cam.setups.len() + 1));
    setup.turning = Some(TurningSetup::default());
    apply_setup(CMD, &mut setup, &r)?;
    s.doc_mut().cam.setups.push(setup);
    Ok(json!({ "setup": id }))
}

fn setup_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.setup.edit";
    let r: TurningSetupParams = crate::schema::read(CMD, p)?;
    let id = r.setup.ok_or_else(|| bad(CMD, "`setup` is required"))?;
    let mut setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if setup.turning.is_none() && !setup.operations.is_empty() {
        return Err(bad(CMD, format!("{} has milling operations: it cannot turn", setup.name)));
    }
    apply_setup(CMD, &mut setup, &r)?;
    let slot = s.doc_mut().cam.setup_mut(id).ok_or_else(|| bad(CMD, "gone"))?;
    *slot = setup;
    Ok(json!({ "setup": id }))
}

// --- toolpaths --------------------------------------------------------------------------------

fn spindle_of(op: &TurningOperation, max_rpm: f64) -> turn::TurnSpindle {
    match op.speed {
        TurningSpeed::Css { surface_speed } => turn::TurnSpindle::Css { surface_speed, max_rpm },
        TurningSpeed::Rpm { rpm } => turn::TurnSpindle::Rpm { rpm },
    }
}

fn cam_side(side: TurningSide) -> TurnSide {
    match side {
        TurningSide::Outside => TurnSide::Outside,
        TurningSide::Inside => TurnSide::Inside,
    }
}

/// The smallest bore radius of the part.
fn narrowest_bore(part: &TurnPart) -> Option<f64> {
    part.inside.iter().map(|v| v.x).filter(|x| *x > 1e-9).reduce(f64::min)
}

/// An operation's toolpath, or why there is none.
fn toolpath(l: &Lathe, op: &TurningOperation) -> std::result::Result<TurnPath, String> {
    let part = &l.part;
    let tool = cam_tool(&op.tool);
    tool_fits(&op.kind, &op.tool).map_err(str::to_owned)?;
    let (clearance, feed) = (op.clearance, op.feed);
    let turns_towards_chuck = matches!(
        op.kind,
        TurningOpKind::Face { .. } | TurningOpKind::ProfileRoughing { .. } | TurningOpKind::ProfileFinishing { .. } | TurningOpKind::Chamfer { .. }
    );
    if turns_towards_chuck && op.tool.hand == ToolHand::Left {
        return Err(format!("{} cuts towards the chuck: a left-hand tool cannot (give it a right-hand or neutral tool)", op.name));
    }
    let inside_op = matches!(
        op.kind,
        TurningOpKind::ProfileRoughing { side: TurningSide::Inside, .. } | TurningOpKind::ProfileFinishing { side: TurningSide::Inside }
    );
    if inside_op {
        let bore = narrowest_bore(part).ok_or_else(|| "the part has no bore to cut".to_owned())?;
        if op.tool.min_bore > 2.0 * bore + 1e-9 {
            return Err(format!("the bore is {:.3} mm across at its narrowest: the bar needs {:.3} mm", 2.0 * bore, op.tool.min_bore));
        }
    }
    let path = match &op.kind {
        TurningOpKind::Face { step } => turn::face(part, &turn::FaceOp { step: *step, clearance, feed }, &tool),
        TurningOpKind::ProfileRoughing { side, depth, allowance_x, allowance_z } => turn::rough(
            part,
            &turn::RoughOp {
                side: cam_side(*side),
                depth: *depth,
                retract: op.retract,
                allowance_x: *allowance_x,
                allowance_z: *allowance_z,
                clearance,
                feed,
            },
            &tool,
        ),
        TurningOpKind::ProfileFinishing { side } => turn::finish(part, &turn::FinishOp { side: cam_side(*side), clearance, feed }, &tool),
        TurningOpKind::Groove { side, z_range, peck } => {
            let inside = *side == TurningSide::Inside;
            let chain = if inside { &part.inside } else { &part.outside };
            let [hi, lo] = match z_range {
                Some(r) => *r,
                None => {
                    let found = turn::grooves(chain, inside);
                    let (hi, lo) =
                        found.first().copied().ok_or_else(|| "the profile has no groove here: give the groove's Z from and to".to_owned())?;
                    [hi, lo]
                }
            };
            turn::groove(part, &turn::GrooveOp { side: cam_side(*side), z_from: hi, z_to: lo, peck: *peck, clearance, feed }, &tool)
        }
        TurningOpKind::PartOff { z, to_diameter, peck } => {
            turn::part_off(part, &turn::PartOp { z: *z, to_x: 0.5 * to_diameter, peck: *peck, clearance, feed }, &tool)
        }
        TurningOpKind::Thread { side, z_start, z_end, pitch, diameter, depth, first_depth, min_depth, finish_allowance, spring_passes } => {
            if let Some([lo, hi]) = op.tool.pitch_range
                && !(*pitch >= lo - 1e-9 && *pitch <= hi + 1e-9)
            {
                return Err(format!("the threading insert cuts pitches from {lo} to {hi} mm, not {pitch}"));
            }
            let inside = *side == TurningSide::Inside;
            let start = z_start.unwrap_or_else(|| part.face_z());
            let crest = match diameter {
                Some(d) => 0.5 * d,
                None => {
                    let chain = if inside { &part.inside } else { &part.outside };
                    turn::silhouette::radius_at(chain, start - 1e-6, inside)
                        .ok_or_else(|| "the thread's start is not on the part's profile: give its diameter".to_owned())?
                }
            };
            let height =
                depth.unwrap_or_else(|| if inside { turn::ops::internal_thread_height(*pitch) } else { turn::ops::external_thread_height(*pitch) });
            turn::thread(
                &turn::ThreadOp {
                    side: cam_side(*side),
                    crest,
                    z_start: start,
                    z_end: *z_end,
                    lead: *pitch,
                    height,
                    first_depth: *first_depth,
                    min_depth: *min_depth,
                    finish_allowance: *finish_allowance,
                    spring_passes: *spring_passes,
                    run_in: op.run_in,
                    clearance,
                },
                &tool,
            )
        }
        TurningOpKind::Chamfer { side, corner_z, width, angle } => {
            turn::chamfer(part, &turn::ChamferOp { side: cam_side(*side), corner_z: *corner_z, width: *width, angle: *angle, clearance, feed }, &tool)
        }
    }
    .map_err(|e| e.to_string())?;
    // Nothing behind the chuck's clearance.
    if let Some(m) = path.moves.iter().find(|m| m.to()[1] < l.chuck_z - 1e-9) {
        return Err(format!(
            "it goes to Z {:.3}, behind the chuck's clearance at Z {:.3}: move the cut or lower the chuck clearance",
            m.to()[1],
            l.chuck_z
        ));
    }
    Ok(path)
}

/// Each operation of the setup (not suppressed) with its toolpath or why it has none.
fn paths(l: &Lathe, turning: &TurningSetup) -> Vec<(TurningOperation, std::result::Result<TurnPath, String>)> {
    turning.operations.iter().filter(|o| !o.suppressed).map(|o| (o.clone(), toolpath(l, o))).collect()
}

fn generate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.generate";
    let r: TurningSetupRef = crate::schema::read(CMD, p)?;
    let id = turning_setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, "gone"))?;
    let turning = turning_of(CMD, &setup)?;
    let l = lathe(s, CMD, &setup)?;
    let mut ops = Vec::new();
    for (op, path) in paths(&l, turning) {
        match path {
            Ok(path) => {
                let mut points: Vec<[f64; 2]> = Vec::new();
                let mut rapid: Vec<bool> = Vec::new();
                let mut at: Option<[f64; 2]> = None;
                for m in &path.moves {
                    let pts = match at {
                        Some(from) => turn::move_points(from, m, 0.01),
                        None => vec![m.to()],
                    };
                    for q in pts {
                        points.push(q);
                        rapid.push(matches!(m, TurnMove::Rapid { .. }));
                    }
                    at = Some(m.to());
                }
                let spindle = spindle_of(&op, turning.max_rpm);
                let minutes = path.duration(RAPID, |x| spindle.rpm_at(x));
                ops.push(json!({
                    "id": op.id, "name": op.name, "ok": true, "moves": path.moves.len(), "points": points, "rapid": rapid,
                    "cut_length": path.cut_length(), "time": minutes * 60.0,
                }));
            }
            Err(e) => ops.push(json!({ "id": op.id, "name": op.name, "ok": false, "error": e, "moves": 0, "points": [], "rapid": [] })),
        }
    }
    Ok(json!({ "setup": id, "frame": l.frame(), "part": l.part_json(), "operations": ops }))
}

/// The turning program of the setup's operations (`only`: those), refusing one without a
/// toolpath.
fn program(cmd: &str, setup: &CamSetup, turning: &TurningSetup, l: &Lathe, only: Option<&[u64]>) -> Result<turn::TurningProgram> {
    let name = if setup.program.comment.is_empty() { setup.name.clone() } else { setup.program.comment.clone() };
    let home = match turning.home {
        Some([d, z]) => [0.5 * d, z],
        None => [l.part.stock_radius + 25.0, l.part.stock_face + 25.0],
    };
    let mut program = turn::TurningProgram::new(&name, home);
    program.number = setup.program.number.trim().parse::<u32>().ok().filter(|n| (1..=9999).contains(n)).unwrap_or(1000);
    program.work_offset = setup.program.work_offset.clamp(1, 6);
    for (op, path) in paths(l, turning) {
        if only.is_some_and(|list| !list.contains(&op.id)) {
            continue;
        }
        let path = path.map_err(|e| bad(cmd, format!("{}: {e}", op.name)))?;
        program.operations.push(turn::TurningProgramOp {
            name: op.name.clone(),
            tool: cam_tool(&op.tool),
            spindle: spindle_of(&op, turning.max_rpm),
            direction: cam::program::SpindleDirection::Cw,
            coolant: if op.coolant { cam::program::Coolant::Flood } else { cam::program::Coolant::Off },
            path,
            live: None,
            sub: false,
        });
    }
    if program.operations.is_empty() {
        return Err(bad(cmd, format!("{} has no turning operation to post", setup.name)));
    }
    program.validate().map_err(|e| bad(cmd, e.to_string()))?;
    Ok(program)
}

fn post(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.post";
    let r: TurningPostParams = crate::schema::read(CMD, p)?;
    let id = turning_setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, "gone"))?;
    let turning = turning_of(CMD, &setup)?;
    let dialect_id = r.dialect.clone().unwrap_or_else(|| turning.dialect.clone());
    let dialect = turn::turning_dialect(&dialect_id).ok_or_else(|| bad(CMD, format!("`dialect` must be one of {}", dialect_ids().join(", "))))?;
    let l = lathe(s, CMD, &setup)?;
    let program = program(CMD, &setup, turning, &l, r.operations.as_deref())?;
    let mut settings = setup.post.clone();
    if let Some(v) = r.canned_cycles {
        settings.canned_cycles = v;
    }
    if let Some(v) = r.line_numbers {
        settings.line_numbers = v;
    }
    if let Some(v) = r.comments {
        settings.comments = v;
    }
    if let Some(v) = r.inches {
        settings.units = if v { cam::post::Units::Inches } else { cam::post::Units::Millimetres };
    }
    let gcode = turn::turning_post(&program, dialect.as_ref(), &settings).map_err(|e| bad(CMD, e.to_string()))?;
    let mut reply = json!({ "gcode": gcode, "lines": gcode.lines().count(), "dialect": dialect_id });
    if let Some(path) = r.path {
        std::fs::write(&path, &gcode).map_err(|e| bad(CMD, format!("{path}: {e}")))?;
        reply["path"] = json!(path);
    }
    Ok(reply)
}

fn simulate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.turning.simulate";
    let r: crate::schema::cam_turning::TurningSimulateParams = crate::schema::read(CMD, p)?;
    let id = turning_setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, "gone"))?;
    let turning = turning_of(CMD, &setup)?;
    let step = positive(CMD, "step", r.step)?.unwrap_or(0.05).max(0.005);
    let tolerance = positive(CMD, "tolerance", r.tolerance)?.unwrap_or(0.01);
    let l = lathe(s, CMD, &setup)?;
    if (l.part.stock_face - l.stock_back) / step > 200_000.0 {
        return Err(bad(CMD, "the stock is too long for that step: give a larger `step`"));
    }
    let program = program(CMD, &setup, turning, &l, None)?;
    let turned = turn::simulate_turning(&l.part, &program, l.stock_back, step, tolerance);
    // Each operation's time: from the change position, its moves, back.
    let mut at = 0.0;
    let mut ops = Vec::new();
    for op in &program.operations {
        let minutes = op.path.duration(RAPID, |x| op.spindle.rpm_at(x));
        ops.push(json!({ "name": op.name, "ok": true, "start": at, "end": at + minutes * 60.0 }));
        at += minutes * 60.0;
    }
    Ok(json!({
        "setup": id,
        "frame": l.frame(),
        "part": l.part_json(),
        "program": program,
        "stock": { "z": turned.stock.z, "inner": turned.stock.inner, "outer": turned.stock.outer },
        "left": turned.left,
        "gouges": turned.gouges,
        "seconds": at,
        "operations": ops,
    }))
}

#[cfg(test)]
#[path = "cam_turning_tests.rs"]
mod tests;
