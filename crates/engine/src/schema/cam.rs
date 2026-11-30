//! Contracts for PureCAD's CAM commands (`cmd/cam.rs`).

use schemars::JsonSchema;
use serde::Deserialize;

/// Make a setup, or change one (`setup`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SetupParams {
    /// The setup to change (cam.setup.edit); none: a new one.
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// The bodies it machines, by name; empty or none: every shown body.
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// Stock added round the sides in X and Y (mm).
    #[serde(default)]
    pub stock_side: Option<f64>,
    /// Stock added over the bodies' top (mm).
    #[serde(default)]
    pub stock_top: Option<f64>,
    /// Stock added under the bodies' bottom (mm).
    #[serde(default)]
    pub stock_bottom: Option<f64>,
    /// The work origin on the stock box: top_front_left (default), top_front_right,
    /// top_back_left, top_back_right, top_center, bottom_front_left or bottom_center.
    #[serde(default)]
    pub origin: Option<String>,
    /// The post-processor: grbl (default), grblhal, reprap, millenniumos, mach3, mach4, linuxcnc,
    /// carvera or carvera_air.
    #[serde(default)]
    pub dialect: Option<String>,
    /// The program's name or number (default 1001).
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    /// The work offset: 0 or 1 for G54 up to 6 for G59.
    #[serde(default)]
    pub work_offset: Option<u8>,
    /// Write the program in inches (G20) rather than millimetres.
    #[serde(default)]
    pub inches: Option<bool>,
    /// Clearance and retract heights over the stock's top (mm).
    #[serde(default)]
    pub clearance: Option<f64>,
    #[serde(default)]
    pub retract: Option<f64>,
}

/// Add an operation to a setup, or change one (`operation`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct OperationParams {
    /// The setup the operation belongs to; none: the design's only or last setup.
    #[serde(default)]
    pub setup: Option<u64>,
    /// The operation to change (cam.operation.edit); none: a new one.
    #[serde(default)]
    pub operation: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// The tool's cutting diameter (mm); default 6 (a drill: 5).
    #[serde(default)]
    pub tool_diameter: Option<f64>,
    /// The tool number (T); default: the number of a tool of the same diameter in the setup, else
    /// the next free one.
    #[serde(default)]
    pub tool_number: Option<u32>,
    #[serde(default)]
    pub flutes: Option<u32>,
    #[serde(default)]
    pub flute_length: Option<f64>,
    /// Spindle speed (rpm).
    #[serde(default)]
    pub rpm: Option<f64>,
    /// Cutting feed (mm/min).
    #[serde(default)]
    pub feed: Option<f64>,
    /// Plunge feed (mm/min).
    #[serde(default)]
    pub plunge_feed: Option<f64>,
    /// Depth of one pass (mm).
    #[serde(default)]
    pub step_down: Option<f64>,
    /// Material left on the walls (mm).
    #[serde(default)]
    pub stock_to_leave: Option<f64>,
    /// The sketch whose profiles (contour, pocket, adaptive) or circles (drill) it cuts.
    #[serde(default)]
    pub sketch: Option<u64>,
    /// Which of the sketch's profiles, by index; none: every profile.
    #[serde(default)]
    pub profiles: Option<Vec<usize>>,
    /// Contour: outside (default), inside or on the outline.
    #[serde(default)]
    pub side: Option<String>,
    /// How deep under the stock's top (mm). Face: default down to the bodies' top.
    #[serde(default)]
    pub depth: Option<f64>,
    /// Width of a pass (mm); default the CAM engine's for the tool.
    #[serde(default)]
    pub stepover: Option<f64>,
    /// Drill: peck (retract to clear chips) instead of one plunge.
    #[serde(default)]
    pub peck: Option<bool>,
    /// Contour: holding tabs, their count; 0 or none: no tabs.
    #[serde(default)]
    pub tabs: Option<u32>,
    #[serde(default)]
    pub tab_width: Option<f64>,
    #[serde(default)]
    pub tab_height: Option<f64>,
    /// Leave the operation out of toolpaths and programs.
    #[serde(default)]
    pub suppressed: Option<bool>,
}

/// A setup, by id; none: the design's only or last setup.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SetupRef {
    #[serde(default)]
    pub setup: Option<u64>,
}

/// An operation, by id.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct OperationRef {
    pub operation: u64,
}

/// Write a setup's G-code.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct PostParams {
    #[serde(default)]
    pub setup: Option<u64>,
    /// The file to write; none: the program is only returned.
    #[serde(default)]
    pub path: Option<String>,
    /// Another post-processor than the setup's, for this run.
    #[serde(default)]
    pub dialect: Option<String>,
}
