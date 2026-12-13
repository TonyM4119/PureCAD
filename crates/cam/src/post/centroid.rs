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
//! - The canned drilling cycles G81, G83 and G73 with G98 and G80.

use super::{CommentStyle, CycleStyle, Job, Output, PostProcessor, ToolChange};
use crate::CamError;

pub struct Centroid;

impl PostProcessor for Centroid {
    fn id(&self) -> &'static str {
        "centroid"
    }
    fn label(&self) -> &'static str {
        "Centroid CNC12"
    }
    fn comment_style(&self) -> CommentStyle {
        CommentStyle::Semicolon
    }
    fn canned_cycles(&self) -> CycleStyle {
        CycleStyle::Modal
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
    fn dwell(&self, out: &mut Output, seconds: f64) {
        // The control takes 0.01 to 327.67 seconds.
        out.line(format!("G4 P{}", out.seconds(seconds.clamp(0.01, 327.67))));
    }
}
