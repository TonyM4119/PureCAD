// SPDX-License-Identifier: MIT
//! The 3D operations' further settings (PureCAD's CAM phase 2: 3D finishing), saved with a
//! `surface3d` operation (`crates/doc/src/format/pending/cam-3d.rs`).

use serde::{Deserialize, Serialize};

use crate::cam::CamProfiles;

/// Settings of the 3D operations beyond the ones every method has. Each is left out of the file
/// while it has its default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Surface3dOptions {
    /// Steep and Shallow: how far the shallow passes run on into the steep areas (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub overlap: f64,
    /// Steep and Shallow: scallop passes on the shallow areas instead of parallel ones.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shallow_scallop: bool,
    /// Pencil: two surfaces meeting at this angle or less are a corner (degrees); none: 160.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitangency_angle: Option<f64>,
    /// Pencil: more passes either side of each corner.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub stepovers: u32,
    /// Radial and Spiral: from this far out from the center (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub inner_radius: f64,
    /// Radial and Spiral: to this far; none: to the corners of the bodies' box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_radius: Option<f64>,
    /// Radial: the first ray (degrees from work X, counter-clockwise).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start_angle: f64,
    /// Radial: the last ray; none: a whole turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle: Option<f64>,
    /// Rest machining: what the operation takes as already cut.
    #[serde(default, skip_serializing_if = "RestSource::is_stock")]
    pub rest: RestSource,
    /// Rest machining from a tool's diameter: that tool's diameter and corner radius (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_tool_diameter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_corner_radius: Option<f64>,
    /// Rest machining: material thinner than this is not cut again (mm); none: 0.05.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_threshold: Option<f64>,
    /// Machining Boundary: where the toolpath is kept.
    #[serde(default, skip_serializing_if = "BoundaryMode::is_none")]
    pub boundary: BoundaryMode,
    /// The sketch profiles of a selected boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_geometry: Option<CamProfiles>,
    /// Tool Containment: where the tool is kept against the boundary.
    #[serde(default, skip_serializing_if = "Containment::is_center")]
    pub containment: Containment,
    /// Additional Offset: the boundary moved out (in, when negative) by this much (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub boundary_offset: f64,
    /// Contact Point Boundary: the boundary limits where the tool touches the surface, not where
    /// its center goes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub contact_point: bool,
}

impl Surface3dOptions {
    pub fn is_default(&self) -> bool {
        *self == Surface3dOptions::default()
    }
}

/// Rest machining's source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestSource {
    /// From the stock: no rest machining.
    #[default]
    Stock,
    /// From the operations before it in the setup.
    PreviousOperations,
    /// From what a tool of a given diameter would leave on the bodies.
    ToolDiameter,
}

impl RestSource {
    pub const ALL: &[RestSource] = &[RestSource::Stock, RestSource::PreviousOperations, RestSource::ToolDiameter];

    pub fn id(self) -> &'static str {
        match self {
            RestSource::Stock => "stock",
            RestSource::PreviousOperations => "previous_operations",
            RestSource::ToolDiameter => "tool_diameter",
        }
    }

    pub fn from_id(id: &str) -> Option<RestSource> {
        RestSource::ALL.iter().copied().find(|r| r.id() == id)
    }

    fn is_stock(&self) -> bool {
        *self == RestSource::Stock
    }
}

/// Machining Boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryMode {
    /// None: the box round the bodies.
    #[default]
    None,
    /// The box round the bodies, as a boundary the containment moves.
    BoundingBox,
    /// The bodies' outline seen from above.
    Silhouette,
    /// Picked sketch profiles.
    Selection,
}

impl BoundaryMode {
    pub const ALL: &[BoundaryMode] = &[BoundaryMode::None, BoundaryMode::BoundingBox, BoundaryMode::Silhouette, BoundaryMode::Selection];

    pub fn id(self) -> &'static str {
        match self {
            BoundaryMode::None => "none",
            BoundaryMode::BoundingBox => "bounding_box",
            BoundaryMode::Silhouette => "silhouette",
            BoundaryMode::Selection => "selection",
        }
    }

    pub fn from_id(id: &str) -> Option<BoundaryMode> {
        BoundaryMode::ALL.iter().copied().find(|r| r.id() == id)
    }

    fn is_none(&self) -> bool {
        *self == BoundaryMode::None
    }
}

/// Tool Containment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Containment {
    /// The whole tool inside the boundary.
    Inside,
    /// The tool's center on the boundary at most.
    #[default]
    Center,
    /// The tool's edge reaching the boundary from outside it.
    Outside,
}

impl Containment {
    pub const ALL: &[Containment] = &[Containment::Inside, Containment::Center, Containment::Outside];

    pub fn id(self) -> &'static str {
        match self {
            Containment::Inside => "inside",
            Containment::Center => "center",
            Containment::Outside => "outside",
        }
    }

    pub fn from_id(id: &str) -> Option<Containment> {
        Containment::ALL.iter().copied().find(|r| r.id() == id)
    }

    fn is_center(&self) -> bool {
        *self == Containment::Center
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero_count(v: &u32) -> bool {
    *v == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_keep_only_what_differs_from_the_defaults() {
        assert_eq!(serde_json::to_value(Surface3dOptions::default()).unwrap(), serde_json::json!({}));
        let o = Surface3dOptions {
            overlap: 1.5,
            rest: RestSource::ToolDiameter,
            rest_tool_diameter: Some(10.0),
            boundary: BoundaryMode::Silhouette,
            containment: Containment::Inside,
            contact_point: true,
            ..Default::default()
        };
        let v = serde_json::to_value(&o).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"overlap": 1.5, "rest": "tool_diameter", "rest_tool_diameter": 10.0, "boundary": "silhouette",
                "containment": "inside", "contact_point": true})
        );
        assert_eq!(serde_json::from_value::<Surface3dOptions>(v).unwrap(), o);
        for r in RestSource::ALL {
            assert_eq!(RestSource::from_id(r.id()), Some(*r));
        }
        for b in BoundaryMode::ALL {
            assert_eq!(BoundaryMode::from_id(b.id()), Some(*b));
        }
        for c in Containment::ALL {
            assert_eq!(Containment::from_id(c.id()), Some(*c));
        }
    }
}
