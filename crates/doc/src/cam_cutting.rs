//! PureCAD's Fabrication: laser, plasma and waterjet cutting kept with the design.
//!
//! A cutting setup is a [`crate::cam::CamSetup`] whose [`crate::cam::CamSetup::cutting`] is set
//! (Fusion's setup Operation Type, Cutting): its stock is a sheet as thick as the parts, its work
//! origin on the sheet's corner at its top, and it may cut one sheet of an Arrange feature (the
//! true-shape nesting of the Design workspace's Modify › Arrange), every part on that sheet where
//! the Arrange placed it. A cutting tool is a library tool of the laser, plasma or waterjet shape
//! with its cutting data ([`CamCutting`]); the toolpaths come from `solidcraft_cam::cutting`.

use serde::{Deserialize, Serialize};
use solidcraft_cam::cutting::{CuttingKind, CuttingPostSettings, CuttingTool};

use crate::cam::{CamTool, CamToolExtra, CamToolShape};

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// A setup's cutting details.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamCuttingSetup {
    /// The Arrange feature whose sheet is cut; 0: the setup's bodies on a sheet of their own size.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub arrange: u64,
    /// Which of the Arrange's sheets (0: the first).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub sheet: u32,
    /// The cutting post's choices (the setup's `dialect` names the post).
    #[serde(default)]
    pub post: CuttingPostSettings,
}

/// A laser, plasma or waterjet cutter's data (mm, mm/min, seconds); the cutting feed is the tool's
/// `feed`, the kerf width its `diameter`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamCutting {
    pub pierce_height: f64,
    pub pierce_time: f64,
    pub cut_height: f64,
    #[serde(default)]
    pub lead_in: f64,
    #[serde(default)]
    pub lead_out: f64,
    /// A plasma torch's current (A).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amperage: Option<f64>,
    /// A plasma torch's consumable set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub consumable: String,
    /// A laser's power (percent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<f64>,
}

/// The tool shape of a cutting process.
pub fn shape_of(kind: CuttingKind) -> CamToolShape {
    match kind {
        CuttingKind::Laser => CamToolShape::Laser,
        CuttingKind::Plasma => CamToolShape::Plasma,
        CuttingKind::Waterjet => CamToolShape::Waterjet,
    }
}

/// The cutting process of a tool shape, for the cutters.
pub fn kind_of(shape: CamToolShape) -> Option<CuttingKind> {
    match shape {
        CamToolShape::Laser => Some(CuttingKind::Laser),
        CamToolShape::Plasma => Some(CuttingKind::Plasma),
        CamToolShape::Waterjet => Some(CuttingKind::Waterjet),
        _ => None,
    }
}

impl CamTool {
    /// A cutter of `kind` with the CAM crate's starting values.
    pub fn cutter(number: u32, kind: CuttingKind) -> CamTool {
        CamTool::from_cutting(&CuttingTool::new(number, kind))
    }

    /// The library tool of a cutting tool.
    pub fn from_cutting(t: &CuttingTool) -> CamTool {
        CamTool {
            number: t.number,
            name: t.name.clone(),
            shape: shape_of(t.kind),
            diameter: t.kerf,
            // Unused by a cutter; kept valid for the milling checks.
            flute_length: 1.0,
            flutes: 1,
            spindle_rpm: 1.0,
            feed: t.feed,
            plunge_feed: t.feed,
            extra: CamToolExtra {
                cutting: Some(CamCutting {
                    pierce_height: t.pierce_height,
                    pierce_time: t.pierce_time,
                    cut_height: t.cut_height,
                    lead_in: t.lead_in,
                    lead_out: t.lead_out,
                    amperage: t.amperage,
                    consumable: t.consumable.clone(),
                    power: t.power,
                }),
                ..CamToolExtra::default()
            },
        }
    }

    /// As the CAM crate's cutting tool; none for a milling tool.
    pub fn as_cutting(&self) -> Option<CuttingTool> {
        let kind = kind_of(self.shape)?;
        let c = self.extra.cutting.clone().unwrap_or_else(|| {
            let d = CuttingTool::new(self.number, kind);
            CamCutting {
                pierce_height: d.pierce_height,
                pierce_time: d.pierce_time,
                cut_height: d.cut_height,
                lead_in: d.lead_in,
                lead_out: d.lead_out,
                amperage: d.amperage,
                consumable: String::new(),
                power: d.power,
            }
        });
        Some(CuttingTool {
            number: self.number,
            name: self.name.clone(),
            kind,
            kerf: self.diameter,
            pierce_height: c.pierce_height,
            pierce_time: c.pierce_time,
            cut_height: c.cut_height,
            feed: self.feed,
            lead_in: c.lead_in,
            lead_out: c.lead_out,
            amperage: c.amperage,
            consumable: c.consumable,
            power: c.power,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cutter_round_trips_through_the_library_and_json() {
        let mut t = CuttingTool::new(4, CuttingKind::Plasma);
        t.consumable = "45 A shielded".into();
        let lib = CamTool::from_cutting(&t);
        assert_eq!(lib.shape, CamToolShape::Plasma);
        assert_eq!(lib.label(), "1.5 mm kerf plasma");
        assert_eq!(lib.as_cutting(), Some(t));
        let json = serde_json::to_value(&lib).unwrap();
        assert_eq!(json["shape"], "plasma");
        assert_eq!(json["cutting"]["pierce_height"], 3.8);
        let back: CamTool = serde_json::from_value(json).unwrap();
        assert_eq!(back, lib);
        // A milling tool is no cutter.
        assert_eq!(CamTool::end_mill(1, 6.0).as_cutting(), None);
    }
}
