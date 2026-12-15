//! 3+2 indexed machining (PureCAD's CAM roadmap, phase 6): an operation's own tool orientation
//! and a setup's machine rotary axes, as command parameters, and the operation's frame its
//! toolpath is made in.
//!
//! The parameters (a front-end's Tool Orientation group builds them):
//! - an operation's `tool_orientation`: `{z: [x, y, z], x?: [x, y, z], origin?: [x, y, z]}` in
//!   the setup's work coordinates (mm): `z` the tool axis from the tip up the tool, `x` the
//!   frame's X (made square to `z`; default the setup's X, or its Y when `z` runs along X),
//!   `origin` the frame's origin (default the setup's); `{}` takes it off;
//! - a setup's `kinematics`: `{axes: [{name: A|B|C, on?: table|head, min, max (degrees),
//!   reversed?}]}`, from the machine's frame outward; `{}` takes them off;
//! - a setup's `post_settings.work_plane`: auto (default), tilted_plane (G68.2) or rotated.
//!
//! The toolpath of an operation with a tilt is made in its frame (`Frame` placed by the
//! orientation, the stock its enclosing box there, the model and fixtures their exact boxes):
//! the 2D and 3D strategies run unchanged with the tool along the frame's Z. Generate, Simulate
//! and the checks get it back in the setup's work coordinates; the post gets it in its frame.
//! The geometry is the CAM crate's (`solidcraft_cam::frame`, `solidcraft_cam::kinematics`).

use serde_json::{Value, json};
use solidcraft_cam as cam;
use solidcraft_doc::cam::{CamOperation, CamOperationKind, CamSetup};

use super::CommandSpec;
use super::cam::{BodyBoxes, Frame, body_boxes, previewed, toolpath_in};
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam::{OperationParams, RotaryOut};
use crate::schema::output_schema_for;
use crate::{Result, Session};

const OPERATION: TypedContract<OperationParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new("cam.operation.rotary", "Rotary Angles", crate::checked!("cam.operation.rotary", rotary))
    .icon("cam_setup")
    .contract(&OPERATION)
    .output(output_schema_for::<RotaryOut>)
    .noundo()
    .read_only()
    .params(
        "operation?: id (an edit), or kind: face|contour|pocket|adaptive|drill|… (a new one); and any of the operation's parameters, \
         tool_orientation among them, not saved → tilted, tool_axis: [x, y, z] (work), euler: [i, j, k] (degrees, G68.2's ZXZ), \
         reachable, angles: [{axis: A|B|C, degrees}] (the post's choice), solutions: [[degrees]], error? (why the machine cannot)",
    )];

/// The most a coordinate of a tool orientation may be (mm), as the CAM crate checks.
const MAX_COORD: f64 = 100_000.0;

/// A tool orientation from its parameter: none for `{}`, else checked.
pub(super) fn tool_orientation(cmd: &str, v: &Value) -> Result<Option<cam::frame::WorkFrame>> {
    let Value::Object(m) = v else { return Err(bad(cmd, "`tool_orientation` must be an object: {z, x?, origin?}")) };
    if m.is_empty() {
        return Ok(None);
    }
    if let Some(k) = m.keys().find(|k| !["z", "x", "origin"].contains(&k.as_str())) {
        return Err(bad(cmd, format!("`tool_orientation` has no `{k}`: it takes z, x and origin")));
    }
    let vec3 = |key: &str| -> Result<Option<[f64; 3]>> {
        match m.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => {
                let p: [f64; 3] =
                    serde_json::from_value(v.clone()).map_err(|_| bad(cmd, format!("`tool_orientation.{key}` must be three numbers [x, y, z]")))?;
                if p.iter().any(|c| !c.is_finite() || c.abs() > MAX_COORD) {
                    return Err(bad(cmd, format!("`tool_orientation.{key}` must be finite numbers within 100 m")));
                }
                Ok(Some(p))
            }
        }
    };
    let z = vec3("z")?.ok_or_else(|| bad(cmd, "`tool_orientation.z` is required: the tool axis in the setup's work coordinates"))?;
    let x = match vec3("x")? {
        Some(x) => x,
        None => cam::frame::default_x(z),
    };
    let frame = cam::frame::WorkFrame { origin: vec3("origin")?.unwrap_or([0.0; 3]), z, x };
    frame.checked().map_err(|e| bad(cmd, format!("`tool_orientation`: {e}")))?;
    Ok(Some(frame))
}

/// A machine's rotary axes from their parameter: none for `{}`, else checked.
pub(super) fn kinematics(cmd: &str, v: &Value) -> Result<Option<cam::kinematics::Kinematics>> {
    if v.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(None);
    }
    let k: cam::kinematics::Kinematics = serde_json::from_value(v.clone())
        .map_err(|e| bad(cmd, format!("`kinematics` must be {{axes: [{{name: A|B|C, on?: table|head, min, max, reversed?}}]}}: {e}")))?;
    k.validate().map_err(|e| bad(cmd, format!("`kinematics`: {e}")))?;
    Ok(Some(k))
}

/// The operation's checked tool orientation, unless it is the setup's own frame.
pub(super) fn tilt(cmd: &str, op: &CamOperation) -> Result<Option<cam::frame::Frame3>> {
    let Some(o) = &op.tool_orientation else { return Ok(None) };
    let f = o.checked().map_err(|e| bad(cmd, format!("{}: {e}", op.name)))?;
    if f.is_identity() {
        return Ok(None);
    }
    if matches!(op.kind, CamOperationKind::ProfileCut { .. }) {
        return Err(bad(cmd, format!("{}: a cutting operation has no tool orientation", op.name)));
    }
    Ok(Some(f))
}

/// Whether the operation's tool has an orientation of its own (that is not the setup's).
pub(super) fn is_tilted(op: &CamOperation) -> bool {
    op.tool_orientation.and_then(|o| o.checked().ok()).is_some_and(|f| !f.is_identity())
}

/// The frame an operation's toolpath is made in, when it has its own tool orientation: placed
/// by the orientation in the setup's `base` frame, the stock the box round the setup's stock
/// there, the model and the fixtures their exact boxes in its axes.
pub(super) fn op_frame(s: &Session, cmd: &str, setup: &CamSetup, base: &Frame, op: &CamOperation) -> Result<Option<(Frame, cam::frame::Frame3)>> {
    let Some(f3) = tilt(cmd, op)? else { return Ok(None) };
    let (axes, origin) = f3.placed_in(base.axes, base.origin);
    let BodyBoxes { model, fixtures, .. } = body_boxes(s, setup, &axes)?;
    // Boxes measured from the model's origin, along the frame's axes: from the frame's origin.
    let off = cam::frame::Frame3::along(axes, origin);
    let shift = |(lo, hi): ([f64; 3], [f64; 3])| -> ([f64; 3], [f64; 3]) {
        (std::array::from_fn(|k| lo[k] - off[k]), std::array::from_fn(|k| hi[k] - off[k]))
    };
    let model = model.map(shift).ok_or_else(|| bad(cmd, format!("{}: the setup has no body to machine", op.name)))?;
    let frame = Frame {
        axes,
        origin,
        stock: f3.box_to_local(base.stock.0, base.stock.1),
        model,
        round: None,
        fixtures: fixtures.into_iter().map(|(n, b)| (n, shift(b))).collect(),
    };
    Ok(Some((frame, f3)))
}

/// An operation's toolpath in its own frame, with that frame when it is not the setup's.
pub(crate) fn local_toolpath(
    s: &Session,
    cmd: &str,
    setup: &CamSetup,
    base: &Frame,
    op: &CamOperation,
) -> Result<(cam::Toolpath, Option<(Frame, cam::frame::Frame3)>)> {
    match op_frame(s, cmd, setup, base, op)? {
        None => Ok((toolpath_in(s, cmd, setup, base, op)?, None)),
        Some((frame, f3)) => Ok((toolpath_in(s, cmd, setup, &frame, op)?, Some((frame, f3)))),
    }
}

/// A toolpath made in the operation's frame, in the setup's work coordinates: arcs on a tilted
/// plane as lines within the operation's tolerance.
pub(super) fn in_setup(op: &CamOperation, path: cam::Toolpath, f3: Option<&cam::frame::Frame3>) -> cam::Toolpath {
    match f3 {
        None => path,
        Some(f) => f.toolpath_to_parent(&path, op.passes.tolerance.unwrap_or(0.01)),
    }
}

/// The tool axis an operation's sketch must be square to as it is made: its tool orientation's
/// Z when the parameters give one, else `setup_axis` (the setup's).
pub(super) fn creation_axis(s: &Session, cmd: &str, setup: &CamSetup, r: &OperationParams, setup_axis: [f64; 3]) -> Result<[f64; 3]> {
    let Some(v) = &r.tool_orientation else { return Ok(setup_axis) };
    let Some(o) = tool_orientation(cmd, v)? else { return Ok(setup_axis) };
    let f3 = o.checked().map_err(|e| bad(cmd, format!("`tool_orientation`: {e}")))?;
    if f3.is_identity() {
        return Ok(setup_axis);
    }
    let base = super::cam::frame(s, cmd, setup)?;
    Ok(f3.placed_in(base.axes, base.origin).0[2])
}

/// The machine a setup posts for: its rotary axes and nothing else (no limits or zones to
/// check, the operator changing tools), so a program without a tilt is written as with none.
pub(super) fn post_machine(setup: &CamSetup) -> Option<cam::Machine> {
    setup.kinematics.clone().map(cam::Machine::rotary_only)
}

/// The rotary angles of an operation's tool orientation on its setup's machine, as the post
/// would write them, or why it cannot: read-only, for the Tool Orientation group.
fn rotary(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.rotary";
    let (setup, _, op) = previewed(s, CMD, p)?;
    let f3 = match &op.tool_orientation {
        Some(o) => o.checked().map_err(|e| bad(CMD, format!("`tool_orientation`: {e}")))?,
        None => cam::frame::Frame3::IDENTITY,
    };
    let tool_axis = f3.axes[2];
    let tilted = !f3.is_upright();
    let solved = match (&setup.kinematics, tilted) {
        (_, false) => Ok(Vec::new()),
        (None, true) => Err("the setup's machine has no rotary axes".to_string()),
        (Some(k), true) => k.solve(tool_axis).map_err(|e| e.message),
    };
    let names: Vec<&str> = setup.kinematics.as_ref().map(|k| k.axes.iter().map(|a| a.name.letter()).collect()).unwrap_or_default();
    let (reachable, angles, solutions, error) = match solved {
        Ok(found) => {
            let angles = found
                .first()
                .map(|best| names.iter().zip(&best.angles).map(|(n, d)| json!({ "axis": n, "degrees": d })).collect::<Vec<_>>())
                .unwrap_or_default();
            (true, angles, found.into_iter().map(|f| f.angles).collect::<Vec<_>>(), None)
        }
        Err(e) => (false, Vec::new(), Vec::new(), Some(e)),
    };
    Ok(json!({
        "tilted": tilted,
        "tool_axis": tool_axis,
        "euler": f3.euler_zxz(),
        "reachable": reachable,
        "angles": angles,
        "solutions": solutions,
        "error": error,
    }))
}

#[cfg(test)]
#[path = "cam_multiaxis_tests.rs"]
mod tests;
