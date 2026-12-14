//! Contracts for PureCAD's turning commands (`cmd/cam_turning.rs`, CAM phase 3).

use schemars::JsonSchema;
use serde::Deserialize;

/// Make a turning setup, or change one (`setup`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningSetupParams {
    /// The setup to change (cam.turning.setup.edit); none: a new one.
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// The bodies it turns, by name; empty or none: every shown body.
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// The spindle axis along a model axis: +x, -x, +y, -y, +z or -z; "auto" (or none on a new
    /// setup): found from the model's faces of revolution.
    #[serde(default)]
    pub axis: Option<String>,
    /// Turns the spindle axis round, so the part's other end faces the tools.
    #[serde(default)]
    pub flip: Option<bool>,
    /// The work origin on the axis: model_front (default), stock_front or model_back.
    #[serde(default)]
    pub origin: Option<String>,
    /// relative_cylinder (default), fixed_cylinder or fixed_tube.
    #[serde(default)]
    pub stock_mode: Option<String>,
    /// Added to the part's radius (relative cylinder, mm).
    #[serde(default)]
    pub stock_radial_offset: Option<f64>,
    /// Stock in front of the part's face and behind its back (mm).
    #[serde(default)]
    pub stock_front_offset: Option<f64>,
    #[serde(default)]
    pub stock_back_offset: Option<f64>,
    /// The bar's diameter and the tube's bore (fixed stock, mm).
    #[serde(default)]
    pub stock_diameter: Option<f64>,
    #[serde(default)]
    pub stock_inner_diameter: Option<f64>,
    /// The room between the part's back and the chuck's jaws (mm).
    #[serde(default)]
    pub chuck_clearance: Option<f64>,
    /// The lathe post: fanuc_turning, haas_turning or linuxcnc_turning.
    #[serde(default)]
    pub dialect: Option<String>,
    /// The spindle's top speed for a constant surface speed (rpm).
    #[serde(default)]
    pub max_rpm: Option<f64>,
    /// The tool change position, [X diameter, Z] in work mm; an empty list: clear of the stock.
    #[serde(default)]
    pub home: Option<Vec<f64>>,
    /// The program's number and comment, and the work offset (1 to 6: G54 to G59).
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub work_offset: Option<u8>,
}

/// A lathe tool for the design's library.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LatheToolParams {
    /// The turret station (1 to 99); a tool already there is replaced.
    pub number: u32,
    /// general (default), boring, grooving, parting or threading.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub offset: Option<u32>,
    /// It cuts in the bore.
    #[serde(default)]
    pub internal: Option<bool>,
    /// c80, d55, v35, t60, w80, s90, round, groove or thread.
    #[serde(default)]
    pub insert: Option<String>,
    #[serde(default)]
    pub inscribed_circle: Option<f64>,
    #[serde(default)]
    pub nose_radius: Option<f64>,
    /// right, left or neutral.
    #[serde(default)]
    pub hand: Option<String>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub max_depth: Option<f64>,
    #[serde(default)]
    pub min_bore: Option<f64>,
    #[serde(default)]
    pub thread_angle: Option<f64>,
    /// [least, most] pitch (mm).
    #[serde(default)]
    pub pitch_range: Option<Vec<f64>>,
    #[serde(default)]
    pub surface_speed: Option<f64>,
    #[serde(default)]
    pub feed_per_rev: Option<f64>,
}

/// A lathe tool, by station.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LatheToolRef {
    pub number: u32,
}

/// A turning operation's parameters: what every one takes, and each kind's own.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningOpParams {
    /// The operation to change (cam.turning.operation.edit).
    #[serde(default)]
    pub operation: Option<u64>,
    /// The turning setup; none: the last one.
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// The lathe tool's station in the design's library; none: the library's first tool of the
    /// right kind, or a new one.
    #[serde(default)]
    pub tool: Option<u32>,
    /// A constant surface speed (m/min, G96) or a constant spindle speed (rpm, G97).
    #[serde(default)]
    pub surface_speed: Option<f64>,
    #[serde(default)]
    pub rpm: Option<f64>,
    /// mm/rev.
    #[serde(default)]
    pub feed: Option<f64>,
    #[serde(default)]
    pub coolant: Option<bool>,
    /// Radii: how far clear of the stock the tool comes in and goes out (mm).
    #[serde(default)]
    pub clearance: Option<f64>,
    /// Linking: how far a roughing pass backs off (mm).
    #[serde(default)]
    pub retract: Option<f64>,
    #[serde(default)]
    pub suppressed: Option<bool>,
    /// outside or inside (the bore).
    #[serde(default)]
    pub side: Option<String>,
    /// Face: the most per pass (mm).
    #[serde(default)]
    pub step: Option<f64>,
    /// Roughing: the depth of cut (radius, mm) and what is left for finishing.
    #[serde(default)]
    pub depth: Option<f64>,
    #[serde(default)]
    pub allowance_x: Option<f64>,
    #[serde(default)]
    pub allowance_z: Option<f64>,
    /// Bore: finish the bore rather than rough it.
    #[serde(default)]
    pub finishing: Option<bool>,
    /// Groove: its Z towards the face and towards the chuck (none: the first groove found).
    #[serde(default)]
    pub z_from: Option<f64>,
    #[serde(default)]
    pub z_to: Option<f64>,
    /// Groove, part-off: the peck's depth (radius, mm).
    #[serde(default)]
    pub peck: Option<f64>,
    /// Part-off: where (work Z; none: the part's back) and down to what diameter.
    #[serde(default)]
    pub z: Option<f64>,
    #[serde(default)]
    pub to_diameter: Option<f64>,
    /// Thread: from (none: the face) to, the pitch, the diameter (none: the profile's), the
    /// depth (radius; none: the usual for the pitch), the passes and the run-in (leads).
    #[serde(default)]
    pub z_start: Option<f64>,
    #[serde(default)]
    pub z_end: Option<f64>,
    #[serde(default)]
    pub pitch: Option<f64>,
    #[serde(default)]
    pub diameter: Option<f64>,
    #[serde(default)]
    pub thread_depth: Option<f64>,
    #[serde(default)]
    pub first_depth: Option<f64>,
    #[serde(default)]
    pub min_depth: Option<f64>,
    #[serde(default)]
    pub finish_allowance: Option<f64>,
    #[serde(default)]
    pub spring_passes: Option<u32>,
    #[serde(default)]
    pub run_in: Option<f64>,
    /// Chamfer: the corner's Z (none: at the face), its width (radius, mm) and angle (degrees).
    #[serde(default)]
    pub corner_z: Option<f64>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub angle: Option<f64>,
}

/// A turning operation, by id.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningOpRef {
    pub operation: u64,
}

/// A turning setup, by id; none: the last turning setup.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningSetupRef {
    #[serde(default)]
    pub setup: Option<u64>,
}

/// Simulate a turning setup.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningSimulateParams {
    #[serde(default)]
    pub setup: Option<u64>,
    /// The stock's nodes along Z, at most this far apart (mm, default 0.05).
    #[serde(default)]
    pub step: Option<f64>,
    /// How much may be left on the part, or cut into it, before it is reported (mm, default 0.01).
    #[serde(default)]
    pub tolerance: Option<f64>,
}

/// Post a turning setup.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct TurningPostParams {
    #[serde(default)]
    pub setup: Option<u64>,
    /// Another lathe post than the setup's.
    #[serde(default)]
    pub dialect: Option<String>,
    /// The file to write.
    #[serde(default)]
    pub path: Option<String>,
    /// The operations to post; none: every one not suppressed.
    #[serde(default)]
    pub operations: Option<Vec<u64>>,
    /// Write roughing, finishing and threading as the control's cycles (G71, G70, G76).
    #[serde(default)]
    pub canned_cycles: Option<bool>,
    #[serde(default)]
    pub line_numbers: Option<bool>,
    #[serde(default)]
    pub comments: Option<bool>,
    #[serde(default)]
    pub inches: Option<bool>,
}

/// What a command that makes or changes a turning setup gives back.
#[derive(Debug, JsonSchema)]
pub struct TurningSetupOut {
    pub setup: u64,
}

/// What a command that makes or changes a turning operation gives back.
#[derive(Debug, JsonSchema)]
pub struct TurningOpOut {
    pub operation: u64,
    pub setup: u64,
}

/// What `cam.turning.generate` gives back.
#[derive(Debug, JsonSchema)]
pub struct TurningGenerateOut {
    pub setup: u64,
    /// The work frame in the world: its origin, Z (the spindle axis) and X.
    pub frame: serde_json::Value,
    /// The part's profile and stock in work mm: outside and inside as [x, z, bulge].
    pub part: serde_json::Value,
    /// Each operation: id, name, ok, error?, moves, points ([x, z] work mm), rapid ([bool]),
    /// cut_length (mm), time (s).
    pub operations: Vec<serde_json::Value>,
}

/// What `cam.turning.post` gives back.
#[derive(Debug, JsonSchema)]
pub struct TurningPostOut {
    pub gcode: String,
    pub lines: u64,
    pub dialect: String,
    pub path: Option<String>,
}

/// What `cam.turning.simulate` gives back.
#[derive(Debug, JsonSchema)]
pub struct TurningSimulateOut {
    pub setup: u64,
    pub frame: serde_json::Value,
    pub part: serde_json::Value,
    /// The program as the simulation cuts it (the CAM crate's turning program).
    pub program: serde_json::Value,
    /// The stock as cut: z, inner and outer radii per node.
    pub stock: serde_json::Value,
    /// The most left on the part (mm) and where; where tools cut into it.
    pub left: f64,
    pub gouges: Vec<[f64; 2]>,
    pub seconds: f64,
    pub operations: Vec<serde_json::Value>,
}

/// What the lathe tool commands give back.
#[derive(Debug, JsonSchema)]
pub struct LatheToolsOut {
    pub tools: Vec<serde_json::Value>,
}
