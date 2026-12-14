//! PureCAD's turning (CAM phase 3): a setup whose Operation Type is Turning, its lathe tools and
//! its turning operations, kept with the design as the milling setups are ([`crate::cam`]).
//!
//! A turning setup turns one part about the spindle axis. Its work coordinates are the lathe's:
//! Z along the spindle axis, pointing out of the chuck towards the part's face, zero on the axis
//! at the part's front face (or the stock's); X across, a radius in the toolpaths and a diameter
//! in the program. The part's profile is read from the model's exact section through the axis
//! each time the toolpaths are generated, so a change to the model moves them too.
//!
//! Lengths are millimetres, feeds millimetres per revolution, surface speeds metres a minute and
//! spindle speeds revolutions a minute. Toolpaths are never saved.

use serde::{Deserialize, Serialize};

use crate::cam::AxisDir;

/// Where a turning setup's work origin is. (Fusion's setup Operation Type is Turning for a setup
/// with a [`TurningSetup`], Milling for every other.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurningOrigin {
    /// On the axis at the part's front face.
    #[default]
    ModelFront,
    /// On the axis at the stock's front face.
    StockFront,
    /// On the axis at the part's back.
    ModelBack,
}

/// How the turning stock is sized round the part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurningStockMode {
    /// The part's widest diameter and its length with the offsets added.
    #[default]
    RelativeCylinder,
    /// A bar of a given diameter.
    FixedCylinder,
    /// A tube: a fixed outer and inner diameter.
    FixedTube,
}

/// The bar or tube a turning setup cuts the part from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurningStock {
    #[serde(default)]
    pub mode: TurningStockMode,
    /// Added to the part's radius (relative cylinder, mm).
    #[serde(default = "one")]
    pub radial_offset: f64,
    /// Stock in front of the part's face (mm).
    #[serde(default = "one")]
    pub front_offset: f64,
    /// Stock behind the part's back, towards the chuck (mm).
    #[serde(default = "ten")]
    pub back_offset: f64,
    /// The bar's diameter (fixed cylinder or tube, mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
    /// The tube's bore diameter (mm); 0 for a bar.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub inner_diameter: f64,
}

impl Default for TurningStock {
    fn default() -> Self {
        TurningStock {
            mode: TurningStockMode::default(),
            radial_offset: 1.0,
            front_offset: 1.0,
            back_offset: 10.0,
            diameter: None,
            inner_diameter: 0.0,
        }
    }
}

/// A setup's turning: the spindle axis, the stock, the chuck and the lathe's program.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurningSetup {
    /// The spindle axis along one of the model's axes; none: found from the model's faces of
    /// revolution, pointing along the model axis it lies closest to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<AxisDir>,
    /// Turns the axis round: the part's other end faces the tools.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default)]
    pub origin: TurningOrigin,
    #[serde(default)]
    pub stock: TurningStock,
    /// The room kept between the part's back and the chuck's jaws (mm): no tool goes behind it.
    #[serde(default = "five")]
    pub chuck_clearance: f64,
    /// The lathe's post-processor (`solidcraft_cam::turning::turning_dialects`' ids).
    #[serde(default = "fanuc")]
    pub dialect: String,
    /// The spindle's top speed for a constant surface speed (rpm), written as G50.
    #[serde(default = "max_rpm")]
    pub max_rpm: f64,
    /// Where the turret indexes, `[X diameter, Z]` in work coordinates; none: clear of the stock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<TurningOperation>,
}

impl Default for TurningSetup {
    fn default() -> Self {
        TurningSetup {
            axis: None,
            flip: false,
            origin: TurningOrigin::default(),
            stock: TurningStock::default(),
            chuck_clearance: five(),
            dialect: fanuc(),
            max_rpm: max_rpm(),
            home: None,
            operations: Vec::new(),
        }
    }
}

fn one() -> f64 {
    1.0
}

fn five() -> f64 {
    5.0
}

fn ten() -> f64 {
    10.0
}

fn fanuc() -> String {
    "fanuc_turning".into()
}

fn max_rpm() -> f64 {
    3000.0
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

/// What a lathe tool is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatheToolKind {
    /// Turning and facing (Fusion's general turning tool).
    #[default]
    General,
    /// A boring bar for the bore.
    Boring,
    Grooving,
    Parting,
    Threading,
}

/// The insert's shape (the ISO letter of its outline and its point angle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertShape {
    /// C: an 80° rhombus.
    #[default]
    C80,
    /// D: a 55° rhombus.
    D55,
    /// V: a 35° rhombus.
    V35,
    /// T: a triangle.
    T60,
    /// W: a trigon, 80°.
    W80,
    /// S: a square.
    S90,
    /// R: round.
    Round,
    /// A grooving or parting blade's square end.
    Groove,
    /// A threading insert's point.
    Thread,
}

/// Which way the holder points: a right-hand tool cuts towards the chuck on the usual lathe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolHand {
    #[default]
    Right,
    Left,
    Neutral,
}

/// A lathe tool: an insert in a holder on a turret station, with its cutting data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatheTool {
    /// The turret station (1 to 99).
    pub number: u32,
    /// The offset number written with the station (`T0101`); 0: the station's.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub offset: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub kind: LatheToolKind,
    /// It cuts in the bore (boring bars always do).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
    #[serde(default)]
    pub insert: InsertShape,
    /// The insert's size: its inscribed circle (mm).
    #[serde(default = "ic")]
    pub inscribed_circle: f64,
    #[serde(default)]
    pub nose_radius: f64,
    #[serde(default)]
    pub hand: ToolHand,
    /// A grooving or parting insert's width (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    /// The deepest it cuts in one pass (radius, mm); a grooving or parting blade's reach.
    #[serde(default = "max_depth")]
    pub max_depth: f64,
    /// A boring bar's smallest bore (diameter, mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_bore: f64,
    /// A threading insert's included angle (degrees).
    #[serde(default = "sixty")]
    pub thread_angle: f64,
    /// The pitches a threading insert cuts, `[least, most]` (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_range: Option<[f64; 2]>,
    /// The cutting speed (m/min) and feed (mm/rev) operations start with.
    #[serde(default = "surface_speed")]
    pub surface_speed: f64,
    #[serde(default = "feed")]
    pub feed_per_rev: f64,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn ic() -> f64 {
    12.7
}

fn max_depth() -> f64 {
    3.0
}

fn sixty() -> f64 {
    60.0
}

fn surface_speed() -> f64 {
    200.0
}

fn feed() -> f64 {
    0.2
}

impl LatheTool {
    /// A tool of `kind` on `number` with the usual sizes for it.
    pub fn new(number: u32, kind: LatheToolKind) -> Self {
        let mut t = LatheTool {
            number,
            offset: 0,
            name: String::new(),
            kind,
            internal: kind == LatheToolKind::Boring,
            insert: InsertShape::C80,
            inscribed_circle: ic(),
            nose_radius: 0.4,
            hand: ToolHand::Right,
            width: 0.0,
            max_depth: max_depth(),
            min_bore: 0.0,
            thread_angle: sixty(),
            pitch_range: None,
            surface_speed: surface_speed(),
            feed_per_rev: feed(),
        };
        match kind {
            LatheToolKind::General => {}
            LatheToolKind::Boring => {
                t.insert = InsertShape::D55;
                t.inscribed_circle = 6.35;
                t.min_bore = 10.0;
                t.max_depth = 1.5;
                t.feed_per_rev = 0.12;
            }
            LatheToolKind::Grooving => {
                t.insert = InsertShape::Groove;
                t.hand = ToolHand::Neutral;
                t.width = 3.0;
                t.nose_radius = 0.2;
                t.max_depth = 5.0;
                t.surface_speed = 120.0;
                t.feed_per_rev = 0.06;
            }
            LatheToolKind::Parting => {
                t.insert = InsertShape::Groove;
                t.hand = ToolHand::Neutral;
                t.width = 3.0;
                t.nose_radius = 0.2;
                t.max_depth = 25.0;
                t.surface_speed = 100.0;
                t.feed_per_rev = 0.05;
            }
            LatheToolKind::Threading => {
                t.insert = InsertShape::Thread;
                t.nose_radius = 0.0;
                t.pitch_range = Some([0.5, 3.0]);
                t.surface_speed = 100.0;
            }
        }
        t
    }

    /// Its name, or one made from its kind and station.
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let kind = match (self.kind, self.internal) {
            (LatheToolKind::General, false) => "Turning tool",
            (LatheToolKind::General, true) | (LatheToolKind::Boring, _) => "Boring bar",
            (LatheToolKind::Grooving, false) => "Grooving tool",
            (LatheToolKind::Grooving, true) => "Inside grooving tool",
            (LatheToolKind::Parting, _) => "Parting tool",
            (LatheToolKind::Threading, false) => "Threading tool",
            (LatheToolKind::Threading, true) => "Inside threading tool",
        };
        format!("T{} {kind}", self.number)
    }
}

/// Which side of the part an operation cuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurningSide {
    #[default]
    Outside,
    /// The bore.
    Inside,
}

/// What a turning operation does, with what it needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TurningOpKind {
    /// Turning Face: the stock's front down to the part's face.
    Face {
        /// The most taken off the face in one pass (mm).
        step: f64,
    },
    /// Turning Profile Roughing, or roughing the bore (Turning Bore).
    ProfileRoughing {
        #[serde(default)]
        side: TurningSide,
        /// The roughing passes' depth of cut (radius, mm).
        depth: f64,
        /// Left for finishing across (radius) and along the axis (mm).
        allowance_x: f64,
        allowance_z: f64,
    },
    /// Turning Profile Finishing, or finishing the bore (Turning Bore).
    ProfileFinishing {
        #[serde(default)]
        side: TurningSide,
    },
    /// Turning Groove: plunges between two Z down to the profile.
    Groove {
        #[serde(default)]
        side: TurningSide,
        /// The groove's Z towards the face and towards the chuck; none: the first groove the
        /// profile has from the face.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z_range: Option<[f64; 2]>,
        /// The peck's depth (radius, mm); 0 plunges in one go.
        #[serde(default, skip_serializing_if = "is_zero")]
        peck: f64,
    },
    /// Turning Part-off: the part cut free at its back.
    PartOff {
        /// The Z the blade's side towards the face cuts at; none: the part's back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z: Option<f64>,
        /// How far it goes (diameter, mm): 0 to the centre.
        #[serde(default, skip_serializing_if = "is_zero")]
        to_diameter: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        peck: f64,
    },
    /// Turning Thread: single-point threading along a diameter.
    Thread {
        #[serde(default)]
        side: TurningSide,
        /// The thread's start (towards the face) and end (towards the chuck), work Z; none: from
        /// the part's face.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z_start: Option<f64>,
        z_end: f64,
        pitch: f64,
        /// The diameter the thread is cut from: the major diameter outside, the minor in the
        /// bore; none: the profile's diameter at the thread's start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        diameter: Option<f64>,
        /// The thread's depth (radius); none: the usual for the pitch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<f64>,
        /// The first pass's depth and the least pass (radius, mm).
        first_depth: f64,
        min_depth: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        finish_allowance: f64,
        /// Passes at the full depth, at least one.
        #[serde(default = "one_pass")]
        spring_passes: u32,
    },
    /// Turning Chamfer: a chamfer on a square corner of the outside or the bore's mouth.
    Chamfer {
        #[serde(default)]
        side: TurningSide,
        /// The corner's Z; none: the corner at the part's face.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_z: Option<f64>,
        /// Its width across the face (radius, mm) and its angle from the axis (degrees).
        width: f64,
        #[serde(default = "forty_five")]
        angle: f64,
    },
}

fn one_pass() -> u32 {
    1
}

fn forty_five() -> f64 {
    45.0
}

impl TurningOpKind {
    /// Its kind in words, for names.
    pub fn words(&self) -> &'static str {
        match self {
            TurningOpKind::Face { .. } => "Turning Face",
            TurningOpKind::ProfileRoughing { side: TurningSide::Outside, .. } => "Turning Profile Roughing",
            TurningOpKind::ProfileFinishing { side: TurningSide::Outside } => "Turning Profile Finishing",
            TurningOpKind::ProfileRoughing { side: TurningSide::Inside, .. } | TurningOpKind::ProfileFinishing { side: TurningSide::Inside } => {
                "Turning Bore"
            }
            TurningOpKind::Groove { .. } => "Turning Groove",
            TurningOpKind::PartOff { .. } => "Turning Part-off",
            TurningOpKind::Thread { .. } => "Turning Thread",
            TurningOpKind::Chamfer { .. } => "Turning Chamfer",
        }
    }

    /// Its id-like key (`face`, `profile_roughing`, ...).
    pub fn key(&self) -> &'static str {
        match self {
            TurningOpKind::Face { .. } => "face",
            TurningOpKind::ProfileRoughing { .. } => "profile_roughing",
            TurningOpKind::ProfileFinishing { .. } => "profile_finishing",
            TurningOpKind::Groove { .. } => "groove",
            TurningOpKind::PartOff { .. } => "part_off",
            TurningOpKind::Thread { .. } => "thread",
            TurningOpKind::Chamfer { .. } => "chamfer",
        }
    }
}

/// How the spindle turns in a turning operation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TurningSpeed {
    /// A constant surface speed (m/min, G96) under the setup's top speed.
    Css { surface_speed: f64 },
    /// A constant spindle speed (rpm, G97).
    Rpm { rpm: f64 },
}

/// One turning operation of a turning setup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurningOperation {
    pub id: u64,
    pub name: String,
    /// The operation's own copy of its tool.
    pub tool: LatheTool,
    pub speed: TurningSpeed,
    /// mm/rev.
    pub feed: f64,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub coolant: bool,
    /// How far clear of the stock the tool comes in and goes out (Fusion's Radii, mm).
    #[serde(default = "two")]
    pub clearance: f64,
    /// How far a roughing pass backs off before it returns (mm).
    #[serde(default = "half")]
    pub retract: f64,
    /// A thread's run-in before its start, in leads.
    #[serde(default = "three")]
    pub run_in: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    #[serde(flatten)]
    pub kind: TurningOpKind,
}

fn two() -> f64 {
    2.0
}

fn half() -> f64 {
    0.5
}

fn three() -> f64 {
    3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turning_setup_round_trips_and_an_old_one_reads_with_defaults() {
        let mut setup = TurningSetup::default();
        setup.operations.push(TurningOperation {
            id: 7,
            name: "Turning Groove1".into(),
            tool: LatheTool::new(3, LatheToolKind::Grooving),
            speed: TurningSpeed::Css { surface_speed: 120.0 },
            feed: 0.06,
            coolant: true,
            clearance: 2.0,
            retract: 0.5,
            run_in: 3.0,
            suppressed: false,
            kind: TurningOpKind::Groove { side: TurningSide::Outside, z_range: Some([-10.0, -14.0]), peck: 1.0 },
        });
        let text = serde_json::to_string(&setup).unwrap();
        assert!(text.contains("\"type\":\"groove\""), "{text}");
        let back: TurningSetup = serde_json::from_str(&text).unwrap();
        assert_eq!(back, setup);
        let bare: TurningSetup = serde_json::from_str("{}").unwrap();
        assert_eq!(bare, TurningSetup::default());
        assert_eq!(bare.dialect, "fanuc_turning");
    }
}
