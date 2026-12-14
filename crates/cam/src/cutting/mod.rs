// SPDX-License-Identifier: MIT
//! Fabrication (PureCAD's CAM roadmap, phase 4): sheet parts cut through
//! along their outlines by a laser beam, a plasma arc or a water jet.
//!
//! - [`CuttingTool`]: the beam or torch as the tool library keeps it: its
//!   kerf, its pierce and cut heights, the pierce time, the cutting feed
//!   and the lead lengths an operation starts from; a plasma torch also
//!   its current and its consumable set, a laser its power.
//! - [`CuttingOp`] and [`plan`]: a 2D Profile cut. Every part's outer
//!   outline is cut outside, its holes inside, the beam half the kerf off
//!   each on the waste side (in software), or on the outline itself with
//!   the controller offsetting it (G41). Leads in and out are lines or
//!   arcs on the waste side; the pierce stays a set clearance off the
//!   outline; small holes may be cut slower.
//! - [`order`]: holes before the outline round them, a part lying in
//!   another part's hole before that hole, and among what may go next the
//!   nearest.
//! - [`post`]: the plasma, laser and waterjet programs, with the torch
//!   switched on and off round each cut and the plasma torch's height
//!   control held off while it pierces and on small holes.
//!
//! The older [`crate::ops::profile_cut`] (straight leads, smallest part
//! first) stays for what already uses it; this module builds on its kerf
//! offset and its start point.

pub mod order;
pub mod post;
mod profile;
#[cfg(test)]
mod tests;

pub use order::cut_order;
pub use post::{CuttingDialect, CuttingPostSettings, CuttingProgram, CuttingProgramOp, TorchCodes, cutting_dialect, cutting_dialects, post_cutting};
pub use profile::{PlannedCut, cutting_toolpath, plan, programmed};

use serde::{Deserialize, Serialize};

use crate::CamError;
use crate::geom::Region;

/// What cuts: the process of a cutting tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CuttingKind {
    #[default]
    Plasma,
    Laser,
    Waterjet,
}

impl CuttingKind {
    pub const ALL: &[CuttingKind] = &[CuttingKind::Plasma, CuttingKind::Laser, CuttingKind::Waterjet];

    pub fn id(self) -> &'static str {
        match self {
            CuttingKind::Plasma => "plasma",
            CuttingKind::Laser => "laser",
            CuttingKind::Waterjet => "waterjet",
        }
    }

    pub fn from_id(id: &str) -> Option<CuttingKind> {
        CuttingKind::ALL.iter().copied().find(|k| k.id() == id)
    }
}

/// A laser, plasma or waterjet cutter as the tool library keeps it (mm,
/// mm/min, seconds).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuttingTool {
    /// The tool number: the D register a controller's kerf compensation
    /// reads.
    pub number: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub kind: CuttingKind,
    /// The width the beam or jet takes out.
    pub kerf: f64,
    /// The head's height over the sheet while it pierces.
    pub pierce_height: f64,
    /// How long it waits after it starts the pierce, before it moves.
    pub pierce_time: f64,
    /// The head's height over the sheet while it cuts.
    pub cut_height: f64,
    /// The cutting feed.
    pub feed: f64,
    /// The lead lengths an operation with this tool starts from.
    #[serde(default)]
    pub lead_in: f64,
    #[serde(default)]
    pub lead_out: f64,
    /// A plasma torch's current (A).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amperage: Option<f64>,
    /// A plasma torch's consumable set (nozzle, shield), for the operator.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub consumable: String,
    /// A laser's power (percent of the source's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<f64>,
}

impl CuttingTool {
    /// A tool of `kind` with settings to start from for thin mild steel
    /// (check them against the machine's cut charts).
    pub fn new(number: u32, kind: CuttingKind) -> CuttingTool {
        let (kerf, pierce_height, pierce_time, cut_height, feed, lead_in, lead_out) = match kind {
            CuttingKind::Plasma => (1.5, 3.8, 0.5, 1.5, 2500.0, 3.0, 1.0),
            CuttingKind::Laser => (0.2, 1.0, 0.2, 0.8, 3000.0, 1.0, 0.5),
            CuttingKind::Waterjet => (1.0, 3.0, 2.0, 2.0, 300.0, 2.0, 1.0),
        };
        CuttingTool {
            number,
            name: String::new(),
            kind,
            kerf,
            pierce_height,
            pierce_time,
            cut_height,
            feed,
            lead_in,
            lead_out,
            amperage: (kind == CuttingKind::Plasma).then_some(45.0),
            consumable: String::new(),
            power: (kind == CuttingKind::Laser).then_some(100.0),
        }
    }

    /// Its name, or one made from its kind and kerf.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        let what = match self.kind {
            CuttingKind::Plasma => "plasma",
            CuttingKind::Laser => "laser",
            CuttingKind::Waterjet => "waterjet",
        };
        format!("{} mm kerf {what}", crate::tool::fmt_mm(self.kerf))
    }

    pub fn validate(&self) -> Result<(), CamError> {
        let ok = |v: f64| v.is_finite() && v >= 0.0;
        if !(self.kerf.is_finite() && self.kerf > 0.0 && self.kerf < 50.0) {
            return Err(CamError::new("The kerf width must be more than 0 and less than 50 mm."));
        }
        if !(ok(self.cut_height) && self.cut_height <= 100.0) {
            return Err(CamError::new("The cut height must be 0 to 100 mm."));
        }
        if !(self.pierce_height.is_finite() && self.pierce_height >= self.cut_height && self.pierce_height <= 100.0) {
            return Err(CamError::new("The pierce height must be at or over the cut height, and at most 100 mm."));
        }
        if !(ok(self.pierce_time) && self.pierce_time <= 60.0) {
            return Err(CamError::new("The pierce time must be 0 to 60 seconds."));
        }
        if !(self.feed.is_finite() && self.feed > 0.0 && self.feed <= 100_000.0) {
            return Err(CamError::new("The cutting feed must be more than 0 and at most 100000 mm/min."));
        }
        if !(ok(self.lead_in) && ok(self.lead_out) && self.lead_in <= 1000.0 && self.lead_out <= 1000.0) {
            return Err(CamError::new("The lead lengths must be 0 to 1000 mm."));
        }
        if let Some(a) = self.amperage
            && !(a.is_finite() && a > 0.0 && a <= 1000.0)
        {
            return Err(CamError::new("The torch current must be more than 0 and at most 1000 A."));
        }
        if let Some(p) = self.power
            && !(p.is_finite() && p > 0.0 && p <= 100.0)
        {
            return Err(CamError::new("The laser power must be more than 0 and at most 100 percent."));
        }
        Ok(())
    }
}

/// Where the kerf compensation is done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compensation {
    /// In the program: the beam's path is half the kerf off the outline
    /// (G40).
    #[default]
    Computer,
    /// In the controller: the program follows the outline and turns on
    /// G41 with the tool's D register holding half the kerf.
    Control,
    /// Both: the program is offset by half the kerf and the controller
    /// adds its wear offset (G41, the D register near zero).
    Wear,
    /// None: the beam runs on the outline.
    Off,
}

impl Compensation {
    pub const ALL: &[Compensation] = &[Compensation::Computer, Compensation::Control, Compensation::Wear, Compensation::Off];

    pub fn id(self) -> &'static str {
        match self {
            Compensation::Computer => "computer",
            Compensation::Control => "control",
            Compensation::Wear => "wear",
            Compensation::Off => "off",
        }
    }

    pub fn from_id(id: &str) -> Option<Compensation> {
        Compensation::ALL.iter().copied().find(|c| c.id() == id)
    }

    /// Whether the program's path is offset by half the kerf.
    pub fn offsets_program(self) -> bool {
        matches!(self, Compensation::Computer | Compensation::Wear)
    }

    /// Whether the controller's compensation is turned on (G41).
    pub fn in_control(self) -> bool {
        matches!(self, Compensation::Control | Compensation::Wear)
    }
}

/// The shape of a lead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeadKind {
    /// No lead: the beam pierces on the outline (and leaves there).
    None,
    /// A straight lead.
    #[default]
    Line,
    /// A quarter circle meeting the outline along it, after a straight
    /// piece square to the outline.
    Arc,
}

impl LeadKind {
    pub const ALL: &[LeadKind] = &[LeadKind::None, LeadKind::Line, LeadKind::Arc];

    pub fn id(self) -> &'static str {
        match self {
            LeadKind::None => "none",
            LeadKind::Line => "line",
            LeadKind::Arc => "arc",
        }
    }

    pub fn from_id(id: &str) -> Option<LeadKind> {
        LeadKind::ALL.iter().copied().find(|k| k.id() == id)
    }
}

/// A lead into or out of a cut, always on the waste side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CutLead {
    #[serde(default)]
    pub kind: LeadKind,
    /// A line lead's length, or the straight piece before an arc's.
    #[serde(default)]
    pub length: f64,
    /// An arc lead's radius.
    #[serde(default)]
    pub radius: f64,
    /// A line lead square to the outline; otherwise at 45 degrees to it,
    /// running along the cut.
    #[serde(default = "yes")]
    pub perpendicular: bool,
}

fn yes() -> bool {
    true
}

impl CutLead {
    pub fn line(length: f64) -> CutLead {
        CutLead { kind: LeadKind::Line, length, radius: 0.0, perpendicular: true }
    }

    pub fn arc(radius: f64, length: f64) -> CutLead {
        CutLead { kind: LeadKind::Arc, length, radius, perpendicular: true }
    }

    pub fn none() -> CutLead {
        CutLead { kind: LeadKind::None, length: 0.0, radius: 0.0, perpendicular: true }
    }

    fn validate(&self, what: &str) -> Result<(), CamError> {
        let ok = |v: f64| v.is_finite() && (0.0..=1000.0).contains(&v);
        if !(ok(self.length) && ok(self.radius)) {
            return Err(CamError::new(format!("The {what}'s length and radius must be 0 to 1000 mm.")));
        }
        if self.kind == LeadKind::Arc && self.radius <= 0.0 {
            return Err(CamError::new(format!("An arc {what} needs a radius.")));
        }
        Ok(())
    }
}

/// Holes cut slower: the ones no wider than `diameter`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallHoles {
    pub diameter: f64,
    /// Their feed, in percent of the cutting feed.
    pub feed_percent: f64,
}

/// A 2D Profile cut: every part cut out of the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuttingOp {
    /// The parts in work X and Y: each one's outer outline and its holes.
    pub parts: Vec<Region>,
    pub tool: CuttingTool,
    #[serde(default)]
    pub compensation: Compensation,
    pub lead_in: CutLead,
    pub lead_out: CutLead,
    /// The least distance from a pierce to the outline it starts (a lead
    /// is lengthened to keep it).
    #[serde(default)]
    pub pierce_clearance: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_holes: Option<SmallHoles>,
    /// The head's height over the sheet between cuts.
    pub clearance: f64,
    /// Where the head is before the first cut (work X and Y): the nearest
    /// cut that may go first goes first.
    #[serde(default)]
    pub start: [f64; 2],
}

/// Outlines one operation may cut (holes and outer outlines together).
pub const MAX_LOOPS: usize = 5000;

impl CuttingOp {
    pub fn validate(&self) -> Result<(), CamError> {
        self.tool.validate()?;
        if self.parts.is_empty() {
            return Err(CamError::new("The profile cut has no outlines to cut."));
        }
        let loops: usize = self.parts.iter().map(|p| 1 + p.islands.len()).sum();
        if loops > MAX_LOOPS {
            return Err(CamError::new(format!("The profile cut has {loops} outlines; at most {MAX_LOOPS} may be cut in one operation.")));
        }
        self.lead_in.validate("lead-in")?;
        self.lead_out.validate("lead-out")?;
        if !(self.pierce_clearance.is_finite() && (0.0..=1000.0).contains(&self.pierce_clearance)) {
            return Err(CamError::new("The pierce clearance must be 0 to 1000 mm."));
        }
        if let Some(s) = self.small_holes
            && !(s.diameter.is_finite()
                && s.diameter > 0.0
                && s.diameter <= 10_000.0
                && s.feed_percent.is_finite()
                && s.feed_percent >= 1.0
                && s.feed_percent <= 100.0)
        {
            return Err(CamError::new("Small holes need a diameter over 0 and a feed of 1 to 100 percent."));
        }
        if !(self.clearance.is_finite() && self.clearance >= self.tool.pierce_height && self.clearance <= 1000.0) {
            return Err(CamError::new("The clearance height must be at or over the pierce height, and at most 1000 mm."));
        }
        if !(self.start[0].is_finite() && self.start[1].is_finite()) {
            return Err(CamError::new("The start point is not a number."));
        }
        for p in &self.parts {
            p.validate().map_err(CamError::new)?;
        }
        Ok(())
    }
}
