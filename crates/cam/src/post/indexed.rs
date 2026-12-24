// SPDX-License-Identifier: MIT
//! 3+2 indexed machining in the posts (PureCAD's CAM roadmap, phase 6): an operation with a
//! tool orientation of its own ([`crate::frame`]) is cut with the machine's rotary axes turned to
//! the angles that point the tool along it ([`crate::kinematics`]) and held there.
//!
//! Before such an operation the tool goes up to the machine's top
//! ([`PostProcessor::rotary_retract`]), a tilted work plane in force is cancelled (`G69`), and
//! the rotary axes turn (`G0 A.. C..`); then the moves are written on the controller's tilted
//! work plane (`G68.2`, the tool length offset taken again after it) or in rotated coordinates
//! ([`WorkPlane`]). The same before a tool change, a manual block, a change of work offset and
//! the program's end, the axes going back to zero. Operations without an orientation, or whose
//! frame keeps the tool upright (only moved or turned about Z), are written as before: an
//! upright frame's moves are only moved into the work coordinates.

use super::{Output, PostProcessor, PostSettings, WorkPlane};
use crate::CamError;
use crate::frame::Frame3;
use crate::kinematics::{Carrier, Kinematics};
use crate::machine::Machine;
use crate::program::{Program, ProgramOp};
use crate::tool::Tool;
use crate::toolpath::Toolpath;

/// How one operation's moves are placed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Placed {
    /// In the work coordinates, as they are.
    AsIs,
    /// In an upright frame: moved into the work coordinates, nothing turns.
    Moved(Frame3),
    /// With the rotary axes turned.
    Indexed(Indexed),
}

/// An indexed operation: its frame, the axes' angles, and whether it is written on the tilted
/// work plane (else in rotated coordinates, `written` the frame its moves are written from).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Indexed {
    pub frame: Frame3,
    pub angles: Vec<f64>,
    pub plane: bool,
    pub written: Frame3,
}

/// What the rotary axes and the work plane are now.
#[derive(Clone, Debug, Default)]
pub(super) struct Rotary {
    /// The angles last written; none: zero, as at the start.
    pub angles: Option<Vec<f64>>,
    /// The tilted work plane in force.
    pub plane: Option<Frame3>,
}

/// Each operation's placement, every indexed one checked against the machine's axes: refused in
/// words when the machine has none, cannot point its tool that way, or the dialect cannot write
/// it.
pub(super) fn plan(
    program: &Program,
    dialect: &dyn PostProcessor,
    settings: &PostSettings,
    machine: Option<&Machine>,
) -> Result<Vec<Placed>, CamError> {
    let kinematics = machine.and_then(|m| m.kinematics.as_ref());
    program.operations.iter().map(|op| place(op, dialect, settings, kinematics)).collect()
}

fn place(op: &ProgramOp, dialect: &dyn PostProcessor, settings: &PostSettings, kinematics: Option<&Kinematics>) -> Result<Placed, CamError> {
    let Some(o) = &op.orientation else { return Ok(Placed::AsIs) };
    let frame = o.checked().map_err(|e| CamError::new(format!("{}: {e}", op.name)))?;
    if frame.is_identity() {
        return Ok(Placed::AsIs);
    }
    if op.copy.is_some() {
        return Err(CamError::new(format!("{}: a pattern's copy of an operation with its own tool orientation is not written yet.", op.name)));
    }
    if frame.is_upright() {
        return Ok(Placed::Moved(frame));
    }
    let kin = kinematics.ok_or_else(|| {
        CamError::new(format!("{}: its tool is tilted, and the machine has no rotary axes: give the setup's machine its rotary axes.", op.name))
    })?;
    let best = kin.best(frame.axes[2]).map_err(|e| CamError::new(format!("{}: {e}", op.name)))?;
    let plane = match settings.work_plane {
        WorkPlane::Auto => dialect.tilted_work_plane(),
        WorkPlane::TiltedPlane if dialect.tilted_work_plane() => true,
        WorkPlane::TiltedPlane => {
            return Err(CamError::new(format!(
                "{}: {} has no tilted work plane (G68.2): write rotated coordinates instead.",
                op.name,
                dialect.label()
            )));
        }
        WorkPlane::Rotated => false,
    };
    if !plane && kin.axes.iter().any(|a| a.on == Carrier::Head) {
        return Err(CamError::new(format!(
            "{}: rotated coordinates need the rotary axes on the table; a head that tilts needs the tilted work plane (G68.2).",
            op.name
        )));
    }
    // Rotated: the table turns the work coordinates about their zero, which turns the frame's Z
    // onto the machine's.
    let written = if plane { Frame3::IDENTITY } else { frame.rotated(&kin.table(&best.angles)) };
    Ok(Placed::Indexed(Indexed { frame, angles: best.angles, plane, written }))
}

/// The moves to write for an operation placed so (`toolpath` in its own frame).
pub(super) fn written(placed: &Placed, toolpath: &Toolpath, tolerance: f64) -> Option<Toolpath> {
    match placed {
        Placed::AsIs => None,
        Placed::Moved(f) => Some(f.toolpath_to_parent(toolpath, tolerance)),
        Placed::Indexed(ix) if ix.plane => None,
        Placed::Indexed(ix) => Some(ix.written.toolpath_to_parent(toolpath, tolerance)),
    }
}

/// The rotary axes' words: `A30. C90.`.
fn words(out: &Output, kin: &Kinematics, angles: &[f64]) -> String {
    kin.axes.iter().zip(angles).map(|(a, v)| format!("{}{}", a.name.letter(), out.angle(*v))).collect::<Vec<_>>().join(" ")
}

/// Leaves the orientation in force: up to the machine's top, the tilted work plane cancelled,
/// and the rotary axes back to zero. Nothing when nothing is tilted.
pub(super) fn leave(out: &mut Output, dialect: &dyn PostProcessor, kin: Option<&Kinematics>, state: &mut Rotary) {
    let turned = state.angles.as_ref().is_some_and(|a| a.iter().any(|v| *v != 0.0));
    if state.plane.is_none() && !turned {
        return;
    }
    dialect.rotary_retract(out);
    if state.plane.take().is_some() {
        out.line("G69");
    }
    if turned && let Some(kin) = kin {
        let zeros = vec![0.0; kin.axes.len()];
        out.line(format!("G0 {}", words(out, kin, &zeros)));
    }
    state.angles = None;
    out.forget_position();
}

/// Turns the rotary axes to an indexed operation's angles and puts its tilted work plane in
/// force, with the tool length offset again after it when the program uses one.
pub(super) fn enter(
    out: &mut Output,
    dialect: &dyn PostProcessor,
    kin: &Kinematics,
    state: &mut Rotary,
    ix: &Indexed,
    tool: &Tool,
    tlo: bool,
) -> Result<(), CamError> {
    let same_angles = state.angles.as_deref() == Some(ix.angles.as_slice()) || (state.angles.is_none() && ix.angles.iter().all(|v| *v == 0.0));
    let same_plane = if ix.plane { state.plane == Some(ix.frame) } else { state.plane.is_none() };
    if same_angles && same_plane {
        return Ok(());
    }
    out.comment(&format!("Indexed 3+2: {}, untested on a machine", words(out, kin, &ix.angles)));
    dialect.rotary_retract(out);
    if state.plane.take().is_some() {
        out.line("G69");
    }
    if !same_angles {
        out.line(format!("G0 {}", words(out, kin, &ix.angles)));
        state.angles = Some(ix.angles.clone());
    }
    if ix.plane {
        let o = ix.frame.origin;
        let [i, j, k] = ix.frame.euler_zxz();
        out.line(format!("G68.2 X{} Y{} Z{} I{} J{} K{}", out.len(o[0]), out.len(o[1]), out.len(o[2]), out.angle(i), out.angle(j), out.angle(k)));
        state.plane = Some(ix.frame);
        if tlo {
            dialect.length_offset(out, tool)?;
        }
    }
    out.forget_position();
    Ok(())
}
