// SPDX-License-Identifier: MIT
//! UCCNC (CNC Drive's motion controllers), written from CNC Drive's
//! public UCCNC user's manual (PureCAD's CAM roadmap, phase 5).
//!
//! - Comments in parentheses.
//! - The safe start: G90 G94 G17 G40 G49 G80, the units (G20 or G21),
//!   then the work offset. Arcs take I and J from the start point.
//! - `T M6` runs the M6 the controller is set up for (ignore, stop for
//!   the operator, or the M6 macro), followed by the tool length offset
//!   (G43 H).
//! - A dwell is `G4 P` in milliseconds, UCCNC's default (its "Measure
//!   dwell in seconds" setting must stay off).
//! - The end is M30.
//! - The canned drilling cycles G81, G83 and G73 with G98 and G80 (G73's
//!   back-off is the controller's own setting).

use super::{CycleStyle, Job, Output, PostProcessor, ToolChange};
use crate::CamError;

pub struct Uccnc;

impl PostProcessor for Uccnc {
    fn id(&self) -> &'static str {
        "uccnc"
    }
    fn label(&self) -> &'static str {
        "UCCNC"
    }
    fn canned_cycles(&self) -> CycleStyle {
        CycleStyle::Modal
    }
    fn tool_length_offset(&self) -> bool {
        true
    }
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        out.line("G90 G94 G17 G40 G49 G80");
        let units = out.units_code();
        out.line(units);
        out.line(super::grbl::work_offset(job.program.work_offset));
        Ok(())
    }
    fn footer(&self, out: &mut Output, _job: &Job) {
        out.line("M30");
    }
    fn tool_change(&self, out: &mut Output, change: &ToolChange) -> Result<(), CamError> {
        out.line(format!("T{} M6", change.tool.number));
        Ok(())
    }
    fn dwell(&self, out: &mut Output, seconds: f64) {
        out.line(format!("G4 P{}", out.milliseconds(seconds)));
    }
}
