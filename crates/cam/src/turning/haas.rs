//! Haas lathes (PureCAD, CAM phase 3): a thin dialect of the turning post, as the Fanuc and
//! LinuxCNC ones are ([`super::post`]).
//!
//! Haas lathe controls read Fanuc-style programs with a few differences this dialect writes:
//! - between `%` lines, the program number as `O` with five digits and its name in a comment;
//! - the stock removal cycle in one block, `G71 P.. Q.. U.. W.. D.. F..` (D the depth of a pass as
//!   a radius, the retract left to the control's setting), and the finishing cycle as `G70 P.. Q..`;
//! - the threading cycle in one block, `G76 X.. Z.. K.. D.. F.. A..` (K the thread's depth and D the
//!   first pass's, both as radii in the program's units, A the insert's angle); a thread with a
//!   finishing allowance or more than one finishing pass, which that block does not hold, is
//!   written as its moves (G32);
//! - the spindle's limit for a constant surface speed as `G50 S..`, the turret as `T<station><offset>`,
//!   flood coolant M8.
//!
//! Live tools and the sub-spindle are not written here (they are outside this phase).

use super::post::{TurnOutput, TurningPost};
use super::tool::TurningTool;
use super::{TurnCycle, TurnSpindle, TurningProgram};
use crate::post::number;
use crate::program::SpindleDirection;

/// Haas lathes (ST and TL series), Fanuc-style programs with Haas's one-block cycles.
pub struct HaasTurning;

impl TurningPost for HaasTurning {
    fn id(&self) -> &'static str {
        "haas_turning"
    }

    fn label(&self) -> &'static str {
        "Haas (lathe)"
    }

    fn start(&self, out: &mut TurnOutput, program: &TurningProgram) {
        out.raw("%");
        out.raw(format!("O{:05}", program.number));
        out.comment(&program.name);
    }

    fn header(&self, out: &mut TurnOutput, program: &TurningProgram) {
        out.line(format!("{} G18 G40 G99", out.units_code()));
        out.line(format!("G{}", 53 + u32::from(program.work_offset)));
    }

    fn footer(&self, out: &mut TurnOutput, _program: &TurningProgram) {
        out.line("M30");
        out.raw("%");
    }

    fn tool_change(&self, out: &mut TurnOutput, tool: &TurningTool) {
        out.line(format!("T{:02}{:02}", tool.number, tool.offset_number()));
    }

    fn spindle_limit(&self, out: &mut TurnOutput, rpm: f64) {
        out.line(format!("G50 S{}", number(rpm.round(), 0)));
    }

    fn spindle_on(&self, out: &mut TurnOutput, spindle: &TurnSpindle, direction: SpindleDirection) {
        let m = match direction {
            SpindleDirection::Cw => "M3",
            SpindleDirection::Ccw => "M4",
        };
        self.spindle_on_with(out, spindle, m);
    }

    fn has_cycles(&self) -> bool {
        true
    }

    fn rough_cycle(&self, out: &mut TurnOutput, cycle: &TurnCycle, (ns, nf): (u32, u32)) {
        let TurnCycle::Rough { depth, allowance_x, allowance_z, feed, profile, start, .. } = cycle else {
            return;
        };
        // In the bore the contour lies away from the axis from the start: U is written negative.
        let inside = profile.first().is_some_and(|m| m.to()[0] > start[0] + 1e-9);
        let u = if inside { -allowance_x } else { *allowance_x };
        out.line(format!("G71 P{ns} Q{nf} U{} W{} D{} F{}", out.dia(u), out.len(*allowance_z), out.len(*depth), out.per_rev(*feed)));
    }

    fn finish_cycle(&self, out: &mut TurnOutput, (ns, nf): (u32, u32)) {
        out.line(format!("G70 P{ns} Q{nf}"));
    }

    fn thread_cycle(&self, out: &mut TurnOutput, cycle: &TurnCycle) -> bool {
        let TurnCycle::Thread { root_x, end_z, height, first_depth, finish_allowance, spring_passes, angle, lead, .. } = cycle else {
            return false;
        };
        if *finish_allowance > 1e-9 || *spring_passes > 1 || !(0.0..=120.0).contains(angle) {
            return false;
        }
        out.line(format!(
            "G76 X{} Z{} K{} D{} F{} A{}",
            out.dia(*root_x),
            out.len(*end_z),
            out.len(*height),
            out.len(*first_depth),
            out.per_rev(*lead),
            number(angle.round(), 0)
        ));
        true
    }

    fn hands_over(&self) -> bool {
        false
    }
}
