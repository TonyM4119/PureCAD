// SPDX-License-Identifier: MIT
//! Techno CNC routers with the HDS controller (PureCAD). Written from
//! Techno's published "HDS G-Code Format" sheet
//! (technocnc.com/wp-content/uploads/2019/01/HDS-G-Code-Format.pdf):
//!
//! - One G or M command per line, comments in parentheses.
//! - The header, in order: G70 (inches; G71 for millimetres), G90, G40,
//!   G80, G17, G27 (continuous motion, slowing at corners), M143 (pop-up
//!   pins down), M49 (dust shroud down), G600 (the cut parameter
//!   settings), then the user offset `(UAO,n)`.
//! - A tool change is `T n M6`; the spindle on (`S… M3`) is followed by a
//!   delay `(DLY,5)`, and G27 comes again after every tool change.
//! - The end: M5, M48 (dust shroud up), G79 Z0 (Z to home), M30, then `%`; the file is `.ncd`.
//! - Arc centres (I, J) are absolute coordinates, not from the start.
//!
//! The sheet names G70 only; G71 is written for programs in millimetres.
//! Tool lengths are taught on the controller, so no G43 is written, and
//! there are no canned cycles. The controller reads `(DLY,…)` and
//! `(UAO,…)` as commands, so a comment that would start that way is
//! changed ([`Output::set_comment_commands`]).

use super::{Job, Output, PostProcessor, ToolChange};
use crate::CamError;
use crate::program::{Coolant, SpindleDirection};
use crate::tool::Tool;
use crate::toolpath::P3;

pub struct TechnoHds;

/// What follows a spindle start before the tool moves, in seconds.
const SPIN_UP: u32 = 5;

impl PostProcessor for TechnoHds {
    fn id(&self) -> &'static str {
        "techno_hds"
    }
    fn label(&self) -> &'static str {
        "Techno HDS"
    }
    /// Techno's controllers read `.ncd` files.
    fn extension(&self) -> &'static str {
        "ncd"
    }
    fn comment_commands(&self) -> &'static [&'static str] {
        &["DLY", "UAO"]
    }
    fn absolute_arc_centres(&self) -> bool {
        true
    }
    fn work_offset_change(&self, n: u8) -> String {
        format!("(UAO,{n})")
    }
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        let units = if out.units_code() == "G20" { "G70" } else { "G71" };
        for code in [units, "G90", "G40", "G80", "G17", "G27", "M143", "M49", "G600"] {
            out.line(code);
        }
        // The program's work offset is 1 to 6, as Techno counts them.
        out.line(format!("(UAO,{})", job.program.work_offset.max(1)));
        Ok(())
    }
    fn footer(&self, out: &mut Output, job: &Job) {
        // M5 is already written: the spindle stops before the end.
        out.line("M48");
        out.line("G79 Z0");
        // The end park (the post's Preferences): in machine coordinates after (UAO,1) unless
        // asked otherwise, X and Y together, then Z when it is not zero.
        let t = &job.settings.techno;
        if t.park_at_end {
            if t.park_machine_coordinates {
                out.line("(UAO,1)");
            }
            out.forget_position();
            out.line(format!("G0 X{} Y{}", out.len(t.park[0]), out.len(t.park[1])));
            if t.park[2].abs() > 1e-9 {
                out.line(format!("G0 Z{}", out.len(t.park[2])));
            }
        }
        out.line("M30");
        // The end of the file, as Techno's programs end.
        out.raw("%");
    }
    fn tool_change(&self, out: &mut Output, change: &ToolChange) -> Result<(), CamError> {
        out.comment(&format!("Tool {}: {}", change.tool.number, change.tool.name));
        out.line(format!("T{} M6", change.tool.number));
        Ok(())
    }
    fn length_offset(&self, _out: &mut Output, _tool: &Tool) -> Result<(), CamError> {
        Ok(())
    }
    fn spindle_on(&self, out: &mut Output, rpm: f64, direction: SpindleDirection) -> Result<(), CamError> {
        if direction == SpindleDirection::Ccw {
            return Err(CamError::new("Techno HDS turns the spindle clockwise only (M3)."));
        }
        out.line(format!("S{} M3", out.rpm(rpm)));
        out.line(format!("(DLY,{SPIN_UP})"));
        out.line("G27");
        Ok(())
    }
    /// The delay after M3 is written with it.
    fn spindle_waits(&self) -> bool {
        true
    }
    fn coolant(&self, out: &mut Output, coolant: Coolant) -> Result<(), CamError> {
        // The router has a dust shroud (M49 and M48 in the header and the
        // end), not coolant.
        if coolant != Coolant::Off {
            out.comment("No coolant on this machine: the dust shroud is down");
        }
        Ok(())
    }
    fn dwell(&self, out: &mut Output, seconds: f64) {
        // Whole seconds, never shorter than asked.
        out.line(format!("(DLY,{})", seconds.max(0.0).ceil() as u64));
    }
    fn park(&self, out: &mut Output, _at: P3) {
        // G79 Z0 at the end takes Z home; the sheet has no machine
        // coordinate moves.
        out.forget_position();
    }
}
