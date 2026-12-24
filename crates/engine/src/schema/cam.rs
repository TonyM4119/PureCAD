//! Contracts for PureCAD's CAM commands (`cmd/cam.rs`).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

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
    /// The stock's shape: relative_box (default: the model's box with the offsets), fixed_box,
    /// cylinder, relative_cylinder, tube, relative_tube, from_solid, from_bounding_solid or
    /// from_preceding_setup.
    #[serde(default)]
    pub stock_mode: Option<String>,
    /// Fixed box: its size in work X, Y and Z (mm).
    #[serde(default)]
    pub stock_size: Option<[f64; 3]>,
    /// Cylinder and tube: the outside diameter (mm); 0: fitted round the model.
    #[serde(default)]
    pub stock_diameter: Option<f64>,
    /// Tube: the hole's diameter (mm).
    #[serde(default)]
    pub stock_inner_diameter: Option<f64>,
    /// Cylinder and tube: the length along work Z (mm); 0: the model's with the offsets.
    #[serde(default)]
    pub stock_height: Option<f64>,
    /// From solid: the body that is the stock.
    #[serde(default)]
    pub stock_body: Option<String>,
    /// The work origin's point on the stock's or model's box: top_front_left (default),
    /// top_front, top_front_right, top_left, top_center, top_right, top_back_left, top_back,
    /// top_back_right, and the same with bottom_.
    #[serde(default)]
    pub origin: Option<String>,
    /// What the origin is on: stock (default), model, point (`origin_point`) or model_origin
    /// (the design's origin).
    #[serde(default)]
    pub origin_on: Option<String>,
    /// The picked origin (model mm), with the body it is a vertex of (empty: none).
    #[serde(default)]
    pub origin_point: Option<[f64; 3]>,
    #[serde(default)]
    pub origin_body: Option<String>,
    /// `origin_on` point picked on the model, followed as the model changes: `{vertex|edge|face:
    /// [x, y, z]}` (an edge's middle or a circle's centre; a round face's top centre) or a
    /// reference as saved; `{}`: none (`origin_point` then).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub origin_pick: Option<Value>,
    /// Work Z and X as model axes: +x, -x, +y, -y, +z or -z (default +z and +x); X must not be
    /// along Z.
    #[serde(default)]
    pub orientation_z: Option<String>,
    #[serde(default)]
    pub orientation_x: Option<String>,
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
    /// Post settings kept in the setup, over its own (the NC Program window's): any of `units`,
    /// `arcs`, `arc_tolerance`, `line_numbers`, `comments`, `tool_length_offset`,
    /// `canned_cycles`, `probe_work_zero`, `work_plane` (how an operation with a tilted tool is
    /// written: auto, tilted_plane for G68.2, or rotated coordinates) and, for Techno HDS only,
    /// `techno: {park_at_end, park_machine_coordinates, park: [x, y, z] (mm)}`.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub post_settings: Option<Value>,
    /// Clearance and retract heights over the stock's top (mm).
    #[serde(default)]
    pub clearance: Option<f64>,
    #[serde(default)]
    pub retract: Option<f64>,
    /// How the work axes are given: model (default: the model's axes, or `orientation_z` and
    /// `orientation_x`), z_x, z_y or x_y (picked as `wcs_first` and `wcs_second`), or
    /// coordinate_system (a placed component, `wcs_placement`).
    #[serde(default)]
    pub wcs_mode: Option<String>,
    /// The first and second axis picks: `{face: [x, y, z]}` (a flat face's outward normal, a
    /// round face's axis), `{edge: [x, y, z]}` (a straight edge's line, a circle's axis),
    /// `{axis: "X"}` or a reference as saved.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub wcs_first: Option<Value>,
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub wcs_second: Option<Value>,
    /// Turn the picked axes the other way.
    #[serde(default)]
    pub wcs_flip_first: Option<bool>,
    #[serde(default)]
    pub wcs_flip_second: Option<bool>,
    /// coordinate_system: the placed component (occurrence ids from the root); empty: the
    /// design's origin.
    #[serde(default)]
    pub wcs_placement: Option<Vec<u64>>,
    /// A relative box: sides_and_top_bottom (default), top_bottom or none.
    #[serde(default)]
    pub stock_offset_mode: Option<String>,
    /// Round the stock's sizes up to a multiple of this (mm); 0: not rounded.
    #[serde(default)]
    pub stock_round_up: Option<f64>,
    /// A fixed box, cylinder or tube: where the model sits along work X, Y and Z, each centre,
    /// low (left, front, bottom) or high (right, back, top), `stock_position_offset` in from
    /// that side of the stock.
    #[serde(default)]
    pub stock_position: Option<[String; 3]>,
    #[serde(default)]
    pub stock_position_offset: Option<[f64; 3]>,
    /// A fixed box: its bottom on the design's origin.
    #[serde(default)]
    pub stock_ground: Option<bool>,
    /// A cylinder or tube: the axis it runs along (a pick as `wcs_first`, along work X, Y or Z);
    /// `{}`: work Z.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub stock_axis: Option<Value>,
    /// What the stock is made of.
    #[serde(default)]
    pub stock_material: Option<String>,
    /// Bodies that hold the stock (clamps, a vice), by name.
    #[serde(default)]
    pub fixtures: Option<Vec<String>>,
    /// How close the tool may come to a fixture round its sides and over its top (mm).
    #[serde(default)]
    pub fixture_radial: Option<f64>,
    #[serde(default)]
    pub fixture_axial: Option<f64>,
    /// How many work offsets the program cuts in, from `work_offset` on (1 to 6).
    #[serde(default)]
    pub work_offsets: Option<u8>,
    /// With several work offsets: each operation in every offset before the next operation
    /// (default), or false: the whole program in one offset before the next.
    #[serde(default)]
    pub by_operation: Option<bool>,
    /// The machine's rotary axes for 3+2 indexed machining: `{axes: [{name: A|B|C, on?: table
    /// (default)|head, min, max (degrees), reversed?}]}`, from the machine's frame outward (a
    /// trunnion's tilt before the table it carries); with every axis at zero the setup's work
    /// axes are the machine's. `{}`: none (a three-axis machine).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub kinematics: Option<Value>,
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
    /// cam.operation.heights only: the kind of new operation to show the heights of (`face`,
    /// `contour`, `pocket`, `adaptive` or `drill`).
    #[serde(default)]
    pub kind: Option<String>,
    /// The sketch whose profiles (contour, pocket, adaptive) or circles (drill) it cuts.
    #[serde(default)]
    pub sketch: Option<u64>,
    /// Which of the sketch's profiles, by index; none: every profile.
    #[serde(default)]
    pub profiles: Option<Vec<usize>>,
    /// Outlines picked on the model (contour, pocket, adaptive), cut after the sketch's
    /// profiles; given, they replace the operation's chains (`[]`: none). With chains the
    /// sketch may be left out, or 0 for none.
    #[serde(default)]
    pub chains: Option<Vec<ChainParams>>,
    /// Contour: outside (default), inside or on the outline; chamfer: outside or inside; trace:
    /// center (default), left or right of the way the outline runs.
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
    /// Drill: what the tool does in each hole: drill (default), chip_break (pecks that back off a
    /// little, G73), dwell (a pause at the bottom,
    /// G82), tap (G84; G74 with `left_hand`) or bore (fed in and out, G85; G89 with a dwell).
    #[serde(default)]
    pub cycle: Option<String>,
    /// Drill: hole selection, every hole of this diameter (mm) in the setup's model (its
    /// cylindrical faces along the setup's Z), in place of a sketch's circles.
    #[serde(default)]
    pub hole_diameter: Option<f64>,
    /// 3D Parallel and Steep and Shallow: the passes' direction (degrees from work X).
    #[serde(default)]
    pub angle: Option<f64>,
    /// 3D: Parallel's steepest, 3D Contour's shallowest, Steep and Shallow's threshold slope
    /// (degrees from the horizontal).
    #[serde(default)]
    pub slope: Option<f64>,
    /// 3D Radial and Spiral: the center in work X and Y.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// 3D: the further settings (scallop, pencil, rest machining, boundaries; PureCAD).
    #[serde(default)]
    pub surface3d: Option<super::cam_3d::Surface3dParams>,
    /// Drill: each peck shorter than the last by this much (mm).
    #[serde(default)]
    pub peck_reduction: Option<f64>,
    /// Drill: the shortest peck once reduced (mm).
    #[serde(default)]
    pub min_peck: Option<f64>,
    /// Drill: the pause at the bottom of each hole (seconds) of a dwell or bore cycle.
    #[serde(default)]
    pub dwell: Option<f64>,
    /// A tap's or a thread's pitch, or how far a bore's helix goes down in a turn (mm).
    #[serde(default)]
    pub pitch: Option<f64>,
    /// A left-hand tap or thread.
    #[serde(default)]
    pub left_hand: Option<bool>,
    /// Thread: on studs rather than inside holes.
    #[serde(default)]
    pub external: Option<bool>,
    /// Circular: the circles are bosses that stay, not pockets.
    #[serde(default)]
    pub boss: Option<bool>,
    /// Chamfer: its width across the top (mm).
    #[serde(default)]
    pub width: Option<f64>,
    /// Chamfer: how far the tip goes below the chamfer (mm).
    #[serde(default)]
    pub tip_offset: Option<f64>,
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
    /// Take the tool from the design's tool library, by number (the other tool parameters
    /// then change the operation's copy).
    #[serde(default)]
    pub library_tool: Option<u32>,
    /// flat_end_mill, ball_end_mill or drill.
    #[serde(default)]
    pub tool_shape: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
    /// The heights (Fusion's Heights tab); each `{from, offset}` with `from` one of stock_top,
    /// stock_bottom, model_top, model_bottom, sketch, origin, fixture_top, fixture_bottom, another
    /// height (clearance_height, retract, feed_height, top_height, bottom_height; not itself),
    /// disabled (the feed only), or default to go back to what the setup and the depth say.
    #[serde(default)]
    pub clearance_height: Option<HeightParams>,
    #[serde(default)]
    pub retract_height: Option<HeightParams>,
    #[serde(default)]
    pub top_height: Option<HeightParams>,
    /// Where rapids down stop and the plunge feed starts (from may also be top_height).
    #[serde(default)]
    pub feed_height: Option<HeightParams>,
    #[serde(default)]
    pub bottom_height: Option<HeightParams>,
    /// climb (default) or conventional.
    #[serde(default)]
    pub direction: Option<String>,
    /// How the tool goes into the material: plunge (default), ramp (`ramp_angle`) or helix
    /// (`helix_radius`, `ramp_angle`).
    #[serde(default)]
    pub entry: Option<String>,
    /// Degrees from the horizontal (default 2).
    #[serde(default)]
    pub ramp_angle: Option<f64>,
    /// The helix's radius (mm; default a quarter of the tool's diameter).
    #[serde(default)]
    pub helix_radius: Option<f64>,
    /// A contour's lead-in and lead-out arc, with `lead_radius` (mm) and a straight `lead_length`
    /// before it.
    #[serde(default)]
    pub lead_in: Option<bool>,
    #[serde(default)]
    pub lead_radius: Option<f64>,
    #[serde(default)]
    pub lead_length: Option<f64>,
    /// How far round the lead arc turns (degrees; default 90).
    #[serde(default)]
    pub lead_sweep: Option<f64>,
    /// The lead's straight part square to the cut rather than along the arc.
    #[serde(default)]
    pub lead_perpendicular: Option<bool>,
    /// Which rapids stay rapids: preserve_rapid (default), preserve_axial_and_radial,
    /// preserve_axial, preserve_radial, preserve_single_axis or always_high_feed.
    #[serde(default)]
    pub high_feed_mode: Option<String>,
    /// Retracts as rapids (default true; false: at the plunge feed).
    #[serde(default)]
    pub allow_rapid_retract: Option<bool>,
    /// Positions: predrilled holes, where to start rather, where to leave (point, vertex or edge
    /// references; `[]` clears).
    #[serde(default)]
    #[schemars(with = "Option<Vec<serde_json::Value>>")]
    pub predrill_positions: Option<Vec<Value>>,
    #[serde(default)]
    #[schemars(with = "Option<Vec<serde_json::Value>>")]
    pub lead_in_positions: Option<Vec<Value>>,
    #[serde(default)]
    #[schemars(with = "Option<Vec<serde_json::Value>>")]
    pub exit_positions: Option<Vec<Value>>,
    /// Passes: how closely curves are followed (mm).
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// in_computer (default) or off (the tool's center on the outline).
    #[serde(default)]
    pub compensation: Option<String>,
    /// Several depths (false: one pass to the bottom, as far as the flutes reach).
    #[serde(default)]
    pub multiple_depths: Option<bool>,
    /// The last depth on its own, this thick (mm; 0: off).
    #[serde(default)]
    pub finishing_step_down: Option<f64>,
    /// Roughing steps toward the wall (0: off) and how far apart (mm).
    #[serde(default)]
    pub roughing_passes: Option<u32>,
    #[serde(default)]
    pub roughing_stepover: Option<f64>,
    /// Finishing passes at the wall (1: one) and how far apart (mm).
    #[serde(default)]
    pub finishing_passes: Option<u32>,
    #[serde(default)]
    pub finishing_stepover: Option<f64>,
    /// The finishing passes' feed (mm/min; 0: the cutting feed).
    #[serde(default)]
    pub finish_feed: Option<f64>,
    #[serde(default)]
    pub repeat_finishing: Option<bool>,
    /// The rest of Fusion's Passes tab, replacing what the operation had: an object with any of
    /// min_cutting_radius, finishing_smoothing, finishing_overlap, lead_end_distance (mm),
    /// outer_corner (roll|sharp|sharp_loop), tangential_extension (mm), preserve_order,
    /// both_ways, roughing_smoothing (mm), finishing_step_downs (count), wall_taper (degrees),
    /// approach (along_wall|perpendicular), finish_final_only, no_rough_final,
    /// uneven_step_downs, order_by_depth, no_order_by_islands, stock_on_islands (mm),
    /// order_by_step, thin_wall, axial_stock (mm), smoothing (mm) and feed_optimization
    /// {max_angle (degrees), radius, distance (mm), feed (mm/min), inner_only}.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub more_passes: Option<Value>,
    /// Linking: same (the lead in mirrored, default), off, or own (`lead_out_radius`,
    /// `lead_out_length`).
    #[serde(default)]
    pub lead_out: Option<String>,
    #[serde(default)]
    pub lead_out_radius: Option<f64>,
    #[serde(default)]
    pub lead_out_length: Option<f64>,
    /// A vertical lead in's radius (mm; 0: off).
    #[serde(default)]
    pub vertical_lead_radius: Option<f64>,
    #[serde(default)]
    pub keep_tool_down: Option<bool>,
    #[serde(default)]
    pub lift_height: Option<f64>,
    /// With keep_tool_down, the longest way back the tool stays down for (mm; default 50.8).
    #[serde(default)]
    pub stay_down_distance: Option<f64>,
    #[serde(default)]
    pub safe_distance: Option<f64>,
    /// A face's Transition Type: no_contact, straight_line, shortest_path or smooth.
    #[serde(default)]
    pub transition: Option<String>,
    /// A face runs on by the tool's radius before it lifts out.
    #[serde(default)]
    pub extend_before_retract: Option<bool>,
    /// Tool feeds (mm/min): the ramps, the lead in and the lead out.
    #[serde(default)]
    pub ramp_feed: Option<f64>,
    #[serde(default)]
    pub lead_in_feed: Option<f64>,
    #[serde(default)]
    pub lead_out_feed: Option<f64>,
    /// The feed between passes (mm/min; 0: the cutting feed).
    #[serde(default)]
    pub transition_feed: Option<f64>,
    /// The spindle speed on ramps (rpm; 0: the spindle speed).
    #[serde(default)]
    pub ramp_spindle_speed: Option<f64>,
    /// The coolant: `""` (none), `flood`, `mist` or `air`.
    #[serde(default)]
    pub coolant: Option<String>,
    /// Sent by the dialogs with profile picks; the picks are the sketch's profiles either way.
    #[serde(default)]
    pub exact_regions: Option<bool>,
    /// The operation's own tool orientation and origin (Fusion's Tool Orientation group);
    /// `{"enabled": false}` goes back to the setup's.
    #[serde(default)]
    pub tool_orientation: Option<ToolOrientationParams>,
}

/// An operation's own tool axis and origin.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ToolOrientationParams {
    /// false: the setup's axes and origin (the rest is then ignored); default true.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// setup (default), model, z_x, z_y, x_y or coordinate_system.
    #[serde(default)]
    pub orientation: Option<String>,
    /// The first and second axis picks of z_x, z_y and x_y (`{}`: the model's axis).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub first: Option<Value>,
    #[serde(default)]
    pub flip_first: Option<bool>,
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub second: Option<Value>,
    #[serde(default)]
    pub flip_second: Option<bool>,
    /// coordinate_system: the placed component's occurrence ids from the root ([]: the origin).
    #[serde(default)]
    pub placement: Option<Vec<u64>>,
    /// setup (default), model_origin, point, stock_box or model_box; or, with `z`, the frame's
    /// origin as [x, y, z] in the setup's work coordinates (mm).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub origin: Option<Value>,
    /// The tool axis as numbers, [x, y, z] in the setup's work coordinates, from the tip up the
    /// tool (3+2 machining, `cam_multiaxis`): the orientation is then these axes.
    #[serde(default)]
    #[schemars(with = "Option<[f64; 3]>")]
    pub z: Option<Value>,
    /// With `z`: the frame's X, made square to `z` (default the setup's X, or its Y when `z` runs
    /// along X).
    #[serde(default)]
    #[schemars(with = "Option<[f64; 3]>")]
    pub x: Option<Value>,
    /// stock_box and model_box: the box's point (as the setup's `origin`).
    #[serde(default)]
    pub box_point: Option<String>,
    /// point: a vertex, edge or face reference.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub origin_pick: Option<Value>,
}

/// One chain of an operation's contour selection.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ChainParams {
    /// `face_contours`, `chain` or `silhouette`.
    pub chain: String,
    #[serde(default)]
    pub name: Option<String>,
    /// Face contours: the faces (each a face reference).
    #[serde(default)]
    #[schemars(with = "Vec<serde_json::Value>")]
    pub faces: Vec<Value>,
    /// Chain: the edges (each an edge reference).
    #[serde(default)]
    #[schemars(with = "Vec<serde_json::Value>")]
    pub edges: Vec<Value>,
    /// Silhouette: the bodies by name; none: every solid body.
    #[serde(default)]
    pub bodies: Vec<String>,
    /// Face contours: every face in the picked faces' planes too.
    #[serde(default)]
    pub same_plane: Option<bool>,
    /// `all`, `outer` or `inner`.
    #[serde(default)]
    pub loops: Option<String>,
    /// `start_outside`, `start_inside`, `always_outside` or `always_inside`.
    #[serde(default)]
    pub side: Option<String>,
    /// Chain: open (cut on one side) rather than a closed loop.
    #[serde(default)]
    pub open: Option<bool>,
    /// Chain: run it the other way (the other side).
    #[serde(default)]
    pub reverse: Option<bool>,
    /// Open chain: `tangent`, `closest_boundary` or `parallel`.
    #[serde(default)]
    pub extension: Option<String>,
    /// Open chain: how far past its start and its end (mm).
    #[serde(default)]
    pub start_extension: Option<f64>,
    #[serde(default)]
    pub end_extension: Option<f64>,
    /// Silhouette: how far a curve may be cut short by straight pieces (mm).
    #[serde(default)]
    pub tolerance: Option<f64>,
}

/// A height: what it is measured from, and how far above it (mm; negative: below).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct HeightParams {
    pub from: String,
    #[serde(default)]
    pub offset: f64,
}

/// A tool of the design's tool library: a new one, or a change to the one numbered `number`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ToolParams {
    /// The tool number (T); a new tool without one takes the next free number.
    #[serde(default)]
    pub number: Option<u32>,
    /// Renumber the tool (cam.tool.edit).
    #[serde(default)]
    pub new_number: Option<u32>,
    #[serde(default)]
    pub name: Option<String>,
    /// flat_end_mill (default), ball_end_mill or drill.
    #[serde(default)]
    pub shape: Option<String>,
    /// Cutting diameter (mm).
    #[serde(default)]
    pub diameter: Option<f64>,
    #[serde(default)]
    pub flute_length: Option<f64>,
    #[serde(default)]
    pub flutes: Option<u32>,
    #[serde(default)]
    pub rpm: Option<f64>,
    /// Cutting feed (mm/min).
    #[serde(default)]
    pub feed: Option<f64>,
    /// Plunge feed (mm/min).
    #[serde(default)]
    pub plunge_feed: Option<f64>,
}

/// A library tool, by number.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ToolRef {
    pub number: u32,
}

/// A tool library file to read or write (JSON: `{"tools": [...]}`).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ToolFile {
    pub path: String,
}

/// A setup, by id; none: the design's only or last setup.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SetupRef {
    #[serde(default)]
    pub setup: Option<u64>,
}

/// What `cam.simulate` plays: a setup's operations, or one operation (and its setup).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SimulateParams {
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub operation: Option<u64>,
}

/// An operation, by id.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct OperationRef {
    pub operation: u64,
}

/// One picked edge of a body, whose closed chain `cam.chain.loop` finds.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ChainLoopParams {
    /// The body's name.
    pub body: String,
    /// The edge's index in the body.
    pub edge: u64,
    /// The setup whose tool axis the chain lies across; none: the design's Z.
    #[serde(default)]
    pub setup: Option<u64>,
}

/// The holes of a setup's model.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct HolesParams {
    #[serde(default)]
    pub setup: Option<u64>,
}

/// A setup's setup sheet: a page of its stock, tools and operations for the operator.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SetupSheetParams {
    #[serde(default)]
    pub setup: Option<u64>,
    /// The HTML file to write; none: the page is only returned.
    #[serde(default)]
    pub path: Option<String>,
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
    /// The operations to post, by id, in the setup's order; none: all that are not suppressed.
    #[serde(default)]
    pub operations: Option<Vec<u64>>,
    /// The post settings for this run over the setup's own (`units`, `arcs`, `arc_tolerance`,
    /// `line_numbers`, `comments`, `tool_length_offset`, `canned_cycles`, `probe_work_zero`).
    #[serde(default)]
    pub settings: Option<Value>,
    /// The program's name or number and comment for this run.
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct NoParams {}

/// A tool library on this computer, shared by every design, by name.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LibraryRef {
    /// Letters, digits, spaces, `-` and `_`; at most 60 characters.
    pub library: String,
}

/// A whole tool for a library: `{number, name?, shape?, diameter, flute_length, flutes?,
/// spindle_rpm, feed, plunge_feed, vendor?, product_id?, comment?, corner_radius?, tip_angle?,
/// tip_diameter?, shaft_diameter?, overall_length?, length_below_holder?, shoulder_length?,
/// ramp_feed?, ramp_angle?, stepover?, length_offset?, diameter_offset?}` (mm, mm/min, degrees).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ToolPut {
    /// A tool library on this computer (cam.library.put); the design's library has none.
    #[serde(default)]
    pub library: Option<String>,
    pub tool: serde_json::Value,
    /// The number of the tool it replaces (it may be renumbered); none: a new tool.
    #[serde(default)]
    pub replace: Option<u32>,
}

/// A tool of a library on this computer.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LibraryTool {
    pub library: String,
    pub number: u32,
}

/// Tools copied between the design's library and one on this computer.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LibraryCopy {
    pub library: String,
    /// The tools' numbers (none: all of them).
    #[serde(default)]
    pub numbers: Option<Vec<u32>>,
}

/// A toolpath pattern: operations cut again at other places.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct PatternParams {
    /// The setup (none: the operations' setup, or the last).
    #[serde(default)]
    pub setup: Option<u64>,
    /// The operations it copies, by id (cut in the setup's order).
    pub operations: Vec<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// linear (default) or grid.
    #[serde(default)]
    pub kind: Option<String>,
    /// The copies' direction in work X and Y (default [1, 0]).
    #[serde(default)]
    pub direction: Option<[f64; 2]>,
    /// How many copies along it, the operations as they are counted (default 2).
    #[serde(default)]
    pub count: Option<u32>,
    /// The distance between copies (mm).
    pub spacing: f64,
    /// Grid: the second direction (default [0, 1]), count and spacing.
    #[serde(default)]
    pub direction2: Option<[f64; 2]>,
    #[serde(default)]
    pub count2: Option<u32>,
    #[serde(default)]
    pub spacing2: Option<f64>,
    /// by_operation (default), preserve_order or by_tool.
    #[serde(default)]
    pub order: Option<String>,
    /// Copies left out, by number (1 is the operations as they are).
    #[serde(default)]
    pub skipped: Vec<u32>,
    /// A work offset per copy (G55, G56 …) in place of shifted moves.
    #[serde(default)]
    pub work_offsets: bool,
}

/// A setup's pattern or manual NC block, by its place in the setup's list.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct SetupItemRef {
    #[serde(default)]
    pub setup: Option<u64>,
    pub index: usize,
}

/// Manual NC: G-code written into the program as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct ManualNcParams {
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// The lines, one per line of the text.
    pub code: String,
    /// The operation it goes before, by id (none: the program's end).
    #[serde(default)]
    pub before: Option<u64>,
}

/// What `cam.operation.rotary` gives back.
#[derive(Debug, JsonSchema)]
pub struct RotaryOut {
    /// Whether the operation's tool leans off the setup's Z.
    pub tilted: bool,
    /// The tool axis in the setup's work coordinates.
    pub tool_axis: [f64; 3],
    /// The frame's ZXZ Euler angles (degrees), a tilted work plane's I, J and K.
    pub euler: [f64; 3],
    /// Whether the setup's machine can point its tool so.
    pub reachable: bool,
    /// The angles the post writes, one per rotary axis.
    pub angles: Vec<RotaryAngle>,
    /// Every set of angles within the limits, the post's first.
    pub solutions: Vec<Vec<f64>>,
    /// Why the machine cannot, in words.
    pub error: Option<String>,
}

#[derive(Debug, JsonSchema)]
pub struct RotaryAngle {
    pub axis: String,
    pub degrees: f64,
}
