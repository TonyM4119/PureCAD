// SPDX-License-Identifier: MIT
//! Fanuc (a generic 0i/30i-style mill) and Haas mills, written from their
//! makers' public programming manuals (PureCAD's CAM roadmap, phase 5).
//!
//! - The program sits between `%` lines and starts with its number, `O`
//!   with four digits on Fanuc and five on Haas, then the name as a
//!   comment. A program named by a number in range takes that number;
//!   any other name takes 1.
//! - The safe start: G17 G40 G49 G80 G90 G94 (G0 first on Haas), the
//!   units (G20 or G21) on a line of their own, then the work offset.
//! - `T M6` changes the tool (both controls send Z home first), followed
//!   by the tool length offset from the offset table (G43 H).
//! - Every length and feed has a decimal point (`X10.`): without one a
//!   Fanuc control reads the number in its least input increment
//!   (X10 is 0.01 mm) unless its decimal point parameter is set, and
//!   Haas reads it the same way for some words.
//! - Arcs take I and J from the start point, the controls' default.
//! - A dwell is `G4 P` in whole milliseconds: a P without a decimal point
//!   is milliseconds on both (on Haas a point makes it seconds).
//! - The end sends Z home (G91 G28 Z0, then G90) and stops with M30.
//! - 3+2 indexed machining (phase 6): Z home, then the rotary axes, then the tilted work plane
//!   (`G68.2 X Y Z I J K`: its origin and ZXZ Euler angles), the tool length offset again,
//!   and `G69` after (`post::indexed`).
//! - The canned cycles with G98 and G80: drilling (G81, G83, G73), a
//!   dwell at the bottom (G82), tapping (G84, G74) and boring (G85, G89).

use super::{CycleStyle, Job, Output, PostProcessor, ToolChange};
use crate::CamError;
use crate::toolpath::CycleKind;

pub struct Fanuc;
pub struct Haas;

/// The program number: the program's name when it is a number from 1 to
/// `max`, else 1.
pub(crate) fn program_number(name: &str, max: u32) -> u32 {
    name.trim().parse::<u32>().ok().filter(|n| (1..=max).contains(n)).unwrap_or(1)
}

fn end(out: &mut Output) {
    out.line("G91 G28 Z0");
    out.line("G90");
    out.line("M30");
    out.raw("%");
}

impl PostProcessor for Fanuc {
    fn id(&self) -> &'static str {
        "fanuc"
    }
    fn label(&self) -> &'static str {
        "Fanuc (mill)"
    }
    /// Manual G-code (MitCad PT4): the header holds only the modes and the
    /// work offset, written again after a block.
    fn manual_control(&self) -> Option<crate::manual::Control> {
        Some(crate::manual::Control::Fanuc)
    }
    fn canned_cycles(&self) -> CycleStyle {
        CycleStyle::Modal
    }
    fn has_cycle(&self, _kind: CycleKind) -> bool {
        true
    }
    fn tool_length_offset(&self) -> bool {
        true
    }
    fn decimal_point(&self) -> bool {
        true
    }
    fn start(&self, out: &mut Output) {
        out.raw("%");
    }
    fn program_start(&self, out: &mut Output, job: &Job) {
        out.raw(format!("O{:04}", program_number(&job.program.name, 9999)));
    }
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        out.line("G17 G40 G49 G80 G90 G94");
        let units = out.units_code();
        out.line(units);
        out.line(super::grbl::work_offset(job.program.work_offset));
        Ok(())
    }
    fn footer(&self, out: &mut Output, _job: &Job) {
        end(out);
    }
    fn tool_change(&self, out: &mut Output, change: &ToolChange) -> Result<(), CamError> {
        out.line(format!("T{} M6", change.tool.number));
        Ok(())
    }
    fn dwell_word(&self, out: &Output, seconds: f64) -> String {
        out.milliseconds(seconds)
    }
    /// 3+2 indexed machining: `G68.2` with ZXZ Euler angles in I, J and K, `G69` to cancel.
    fn tilted_work_plane(&self) -> bool {
        true
    }
    /// Z home through the reference point, as the program's end does.
    fn rotary_retract(&self, out: &mut Output) {
        out.line("G91 G28 Z0");
        out.line("G90");
        out.forget_position();
    }
}

impl PostProcessor for Haas {
    fn id(&self) -> &'static str {
        "haas"
    }
    fn label(&self) -> &'static str {
        "Haas (mill)"
    }
    /// Manual G-code (MitCad PT4): the header holds only the modes and the
    /// work offset, written again after a block.
    fn manual_control(&self) -> Option<crate::manual::Control> {
        Some(crate::manual::Control::Fanuc)
    }
    fn canned_cycles(&self) -> CycleStyle {
        CycleStyle::Modal
    }
    fn has_cycle(&self, _kind: CycleKind) -> bool {
        true
    }
    fn tool_length_offset(&self) -> bool {
        true
    }
    fn decimal_point(&self) -> bool {
        true
    }
    fn start(&self, out: &mut Output) {
        out.raw("%");
    }
    fn program_start(&self, out: &mut Output, job: &Job) {
        out.raw(format!("O{:05}", program_number(&job.program.name, 99999)));
    }
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        out.line("G0 G17 G40 G49 G80 G90 G94");
        let units = out.units_code();
        out.line(units);
        out.line(super::grbl::work_offset(job.program.work_offset));
        Ok(())
    }
    fn footer(&self, out: &mut Output, _job: &Job) {
        end(out);
    }
    fn tool_change(&self, out: &mut Output, change: &ToolChange) -> Result<(), CamError> {
        out.line(format!("T{} M6", change.tool.number));
        Ok(())
    }
    fn dwell_word(&self, out: &Output, seconds: f64) -> String {
        out.milliseconds(seconds)
    }
    /// 3+2 indexed machining: `G68.2` with ZXZ Euler angles in I, J and K, `G69` to cancel.
    fn tilted_work_plane(&self) -> bool {
        true
    }
    /// Z home through the reference point, as the program's end does.
    fn rotary_retract(&self, out: &mut Output) {
        out.line("G91 G28 Z0");
        out.line("G90");
        out.forget_position();
    }
}
