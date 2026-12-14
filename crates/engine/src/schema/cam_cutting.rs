//! Contracts for PureCAD's Fabrication commands (`cmd/cam_cutting.rs`).

use schemars::JsonSchema;
use serde::Deserialize;

/// Make a cutting setup (Fusion's setup with Operation Type Cutting), or change one (`setup`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct CuttingSetupParams {
    /// The cutting setup to change; none: a new one.
    #[serde(default)]
    pub setup: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// `plasma` (default), `laser` or `waterjet`: picks the post when `dialect` is not given.
    #[serde(default)]
    pub kind: Option<String>,
    /// The cutting post: `plasma_generic`, `laser_generic` or `waterjet_generic`.
    #[serde(default)]
    pub dialect: Option<String>,
    /// The bodies it cuts, by name; empty or none: every shown body (or, with `arrange`, the
    /// bodies on that sheet).
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// The Arrange feature whose sheet it cuts (0: none).
    #[serde(default)]
    pub arrange: Option<u64>,
    /// Which of the Arrange's sheets, from 0.
    #[serde(default)]
    pub sheet: Option<u32>,
    /// The head's height over the sheet between cuts (mm).
    #[serde(default)]
    pub clearance: Option<f64>,
    /// The torch codes: `m3_m5` or `m7_m8`.
    #[serde(default)]
    pub torch: Option<String>,
    /// Plasma: the torch height control on while cutting.
    #[serde(default)]
    pub thc: Option<bool>,
    /// The lines that turn the height control on and off.
    #[serde(default)]
    pub thc_on: Option<String>,
    #[serde(default)]
    pub thc_off: Option<String>,
    /// Z moves for the heights (off: the controller sets them).
    #[serde(default)]
    pub z_moves: Option<bool>,
    #[serde(default)]
    pub inches: Option<bool>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub work_offset: Option<u8>,
}

/// Add a laser, plasma or waterjet tool to the design's tool library, or replace the one with its
/// number.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct CuttingToolParams {
    /// The tool number; none: the next free one.
    #[serde(default)]
    pub number: Option<u32>,
    /// `plasma` (default), `laser` or `waterjet`.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kerf: Option<f64>,
    #[serde(default)]
    pub pierce_height: Option<f64>,
    #[serde(default)]
    pub pierce_time: Option<f64>,
    #[serde(default)]
    pub cut_height: Option<f64>,
    /// The cutting feed (mm/min).
    #[serde(default)]
    pub feed: Option<f64>,
    /// The tool's lead lengths, an operation's starting values.
    #[serde(default)]
    pub lead_in_length: Option<f64>,
    #[serde(default)]
    pub lead_out_length: Option<f64>,
    /// A plasma torch's current (A).
    #[serde(default)]
    pub amperage: Option<f64>,
    #[serde(default)]
    pub consumable: Option<String>,
    /// A laser's power (percent).
    #[serde(default)]
    pub power: Option<f64>,
}

/// A cutter's data (mm, mm/min, seconds) as either command gives it; what is left out keeps its
/// value.
#[derive(Debug, Default)]
pub struct CuttingData<'a> {
    pub kerf: Option<f64>,
    pub pierce_height: Option<f64>,
    pub pierce_time: Option<f64>,
    pub cut_height: Option<f64>,
    pub feed: Option<f64>,
    pub lead_in_length: Option<f64>,
    pub lead_out_length: Option<f64>,
    pub amperage: Option<f64>,
    pub consumable: Option<&'a str>,
    pub power: Option<f64>,
}

macro_rules! cutting_data {
    ($t:ty) => {
        impl $t {
            pub fn cut(&self) -> CuttingData<'_> {
                CuttingData {
                    kerf: self.kerf,
                    pierce_height: self.pierce_height,
                    pierce_time: self.pierce_time,
                    cut_height: self.cut_height,
                    feed: self.feed,
                    lead_in_length: self.lead_in_length,
                    lead_out_length: self.lead_out_length,
                    amperage: self.amperage,
                    consumable: self.consumable.as_deref(),
                    power: self.power,
                }
            }
        }
    };
}

cutting_data!(CuttingToolParams);
cutting_data!(CuttingProfileParams);

/// A lead: `{kind: none | line | arc, length?, radius?, perpendicular?}`.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct LeadParams {
    #[serde(default)]
    pub kind: Option<LeadKindParam>,
    #[serde(default)]
    pub length: Option<f64>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub perpendicular: Option<bool>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeadKindParam {
    None,
    Line,
    Arc,
}

/// Add a 2D Profile cut to a cutting setup, or change one (`operation`).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct CuttingProfileParams {
    /// The cutting setup; none: the design's last setup.
    #[serde(default)]
    pub setup: Option<u64>,
    /// The 2D Profile to change; none: a new one.
    #[serde(default)]
    pub operation: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    /// A cutter of the design's tool library to copy.
    #[serde(default)]
    pub tool_number: Option<u32>,
    /// The sketch whose closed profiles it cuts.
    #[serde(default)]
    pub sketch: Option<u64>,
    /// The sketch's profiles, by index; none: all of them.
    #[serde(default)]
    pub profiles: Option<Vec<usize>>,
    /// Outlines picked on the model (as the milling operations' `chains`). With no sketch and no
    /// chains it cuts every part of the setup (every part on the Arrange's sheet).
    #[serde(default)]
    pub chains: Option<Vec<crate::schema::cam::ChainParams>>,
    /// `computer` (default), `control`, `wear` or `off`.
    #[serde(default)]
    pub compensation: Option<String>,
    #[serde(default)]
    pub lead_in: Option<LeadParams>,
    #[serde(default)]
    pub lead_out: Option<LeadParams>,
    /// The least distance from a pierce to its outline (mm).
    #[serde(default)]
    pub pierce_clearance: Option<f64>,
    /// Holes no wider than this are cut slower (mm; 0: off).
    #[serde(default)]
    pub small_hole_diameter: Option<f64>,
    /// Their feed, in percent of the cutting feed (default 50).
    #[serde(default)]
    pub small_hole_feed: Option<f64>,
    #[serde(default)]
    pub suppressed: Option<bool>,
    // The operation's own copy of the tool's data.
    #[serde(default)]
    pub kerf: Option<f64>,
    #[serde(default)]
    pub pierce_height: Option<f64>,
    #[serde(default)]
    pub pierce_time: Option<f64>,
    #[serde(default)]
    pub cut_height: Option<f64>,
    /// The cutting feed (mm/min).
    #[serde(default)]
    pub feed: Option<f64>,
    /// The tool's lead lengths, an operation's starting values.
    #[serde(default)]
    pub lead_in_length: Option<f64>,
    #[serde(default)]
    pub lead_out_length: Option<f64>,
    /// A plasma torch's current (A).
    #[serde(default)]
    pub amperage: Option<f64>,
    #[serde(default)]
    pub consumable: Option<String>,
    /// A laser's power (percent).
    #[serde(default)]
    pub power: Option<f64>,
}
