//! Contracts for the 3D operations' further settings (PureCAD's CAM phase 2: `cmd/cam_3d.rs`),
//! the `surface3d` object of a 3D operation's parameters.

use schemars::JsonSchema;
use serde::Deserialize;

/// A 3D operation's further settings; each left out keeps what the operation has.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct Surface3dParams {
    /// Steep and Shallow: how far the shallow passes run on into the steep areas (mm).
    #[serde(default)]
    pub overlap: Option<f64>,
    /// Steep and Shallow: scallop passes on the shallow areas instead of parallel ones.
    #[serde(default)]
    pub shallow_scallop: Option<bool>,
    /// Pencil: two surfaces meeting at this angle or less are a corner (degrees, 90 to 175).
    #[serde(default)]
    pub bitangency_angle: Option<f64>,
    /// Pencil: more passes either side of each corner (0 to 100).
    #[serde(default)]
    pub stepovers: Option<u32>,
    /// Radial and Spiral: from this far out from the center (mm).
    #[serde(default)]
    pub inner_radius: Option<f64>,
    /// Radial and Spiral: to this far (mm); 0: to the corners of the bodies' box.
    #[serde(default)]
    pub outer_radius: Option<f64>,
    /// Radial: the first ray (degrees from work X, counter-clockwise).
    #[serde(default)]
    pub start_angle: Option<f64>,
    /// Radial: the last ray (degrees); equal to the start angle: a whole turn.
    #[serde(default)]
    pub end_angle: Option<f64>,
    /// Rest machining: stock (none), previous_operations or tool_diameter.
    #[serde(default)]
    pub rest: Option<String>,
    /// Rest machining from a tool: its diameter and corner radius (mm).
    #[serde(default)]
    pub rest_tool_diameter: Option<f64>,
    #[serde(default)]
    pub rest_corner_radius: Option<f64>,
    /// Rest machining: material thinner than this is not cut again (mm; default 0.05).
    #[serde(default)]
    pub rest_threshold: Option<f64>,
    /// Machining Boundary: none, bounding_box, silhouette or selection.
    #[serde(default)]
    pub boundary: Option<String>,
    /// A selected boundary: the sketch and which of its profiles (none: every profile).
    #[serde(default)]
    pub boundary_sketch: Option<u64>,
    #[serde(default)]
    pub boundary_profiles: Option<Vec<usize>>,
    /// Tool Containment: inside, center or outside the boundary.
    #[serde(default)]
    pub containment: Option<String>,
    /// Additional Offset of the boundary (mm; negative: inward).
    #[serde(default)]
    pub boundary_offset: Option<f64>,
    /// Contact Point Boundary: the boundary limits where the tool touches the surface.
    #[serde(default)]
    pub contact_point: Option<bool>,
}
