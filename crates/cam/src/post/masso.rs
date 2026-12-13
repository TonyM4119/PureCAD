// SPDX-License-Identifier: MIT
//! MASSO controllers (G3, Touch), written from MASSO's public list of
//! supported G- and M-codes (docs.masso.com.au; PureCAD's CAM roadmap,
//! phase 5).
//!
//! - Comments in parentheses.
//! - The safe start: G90 G94 G17 G40 G80, the units (G20 or G21), then
//!   the work offset. MASSO lists no G43 or G49: it applies the tool's
//!   length from its own tool table when M6 loads the tool, so none is
//!   written.
//! - `T M6` runs MASSO's tool change (manual or automatic, as set up on
//!   the controller).
//! - A dwell is `G4 P` in milliseconds.
//! - The end is M30.
//! - The canned drilling cycles G81, G83 and G73 with G98 and G80.

use super::{CycleStyle, Job, Output, PostProcessor, ToolChange};
use crate::CamError;

pub struct Masso;

impl PostProcessor for Masso {
    fn id(&self) -> &'static str {
        "masso"
    }
    fn label(&self) -> &'static str {
        "MASSO"
    }
    fn canned_cycles(&self) -> CycleStyle {
        CycleStyle::Modal
    }
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        out.line("G90 G94 G17 G40 G80");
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
