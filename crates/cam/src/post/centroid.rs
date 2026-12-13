// SPDX-License-Identifier: MIT
//! Centroid CNC12 mills (Acorn, Oak, Allin1DC), written from Centroid's
//! public M-series operator's manual (PureCAD's CAM roadmap, phase 5).
//!
//! - Comments start with `;`.
//! - The safe start: G90 G17 G40 G49 G80 G94, the units (G20 or G21),
//!   then the work offset.
//! - `T M6` runs the control's tool change (Z goes home first), followed
//!   by the tool length offset (G43 H).
//! - A dwell is `G4 P` in seconds (0.01 to 327.67).
//! - The end is M30.
//! - The canned cycles with G98 and G80: drilling (G81, G83, G73), a
//!   dwell at the bottom (G82), tapping (G84, G74) and boring (G85, G89).

use super::{CommentStyle, CycleStyle, Job, Output, PostProcessor, ToolChange};
use crate::CamError;
use crate::toolpath::CycleKind;

pub struct Centroid;

impl PostProcessor for Centroid {
    fn id(&self) -> &'static str {
        "centroid"
    }
    fn label(&self) -> &'static str {
        "Centroid CNC12"
    }
    /// Manual G-code (MitCad PT4): the header holds only the modes and the
    /// work offset, written again after a block.
    fn manual_control(&self) -> Option<crate::manual::Control> {
        Some(crate::manual::Control::Fanuc)
    }
    fn comment_style(&self) -> CommentStyle {
        CommentStyle::Semicolon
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
    fn header(&self, out: &mut Output, job: &Job) -> Result<(), CamError> {
        out.line("G90 G17 G40 G49 G80 G94");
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
    fn dwell_word(&self, out: &Output, seconds: f64) -> String {
        // The control takes 0.01 to 327.67 seconds.
        out.seconds(seconds.clamp(0.01, 327.67))
    }
}
