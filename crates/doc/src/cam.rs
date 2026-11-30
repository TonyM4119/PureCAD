//! PureCAD's Manufacture workspace: CAM setups kept with the design.
//!
//! A setup is one clamping of the stock: the bodies it machines, the stock box around them, the
//! work origin, the machine's post-processor and the program's number and work offset, and its
//! operations in order. As in MitCad (whose CAM crate, `solidcraft-cam`, computes the toolpaths),
//! CAM is not on the timeline: changing an operation never recomputes the model. Operations follow
//! the model through sketch profiles picked by their curves ([`ProfileSel`]), so a parameter change
//! that moves a sketch moves the toolpath too the next time it is generated.
//!
//! Lengths are millimetres, feeds millimetres per minute and speeds revolutions per minute, as
//! everywhere in the design. The toolpaths themselves are never saved: they are generated again
//! from what is here.

use serde::{Deserialize, Serialize};

use crate::ProfileSel;

/// The design's CAM setups (`Document::cam`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamPlan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setups: Vec<CamSetup>,
}

impl CamPlan {
    pub fn is_empty(&self) -> bool {
        self.setups.is_empty()
    }

    pub fn setup(&self, id: u64) -> Option<&CamSetup> {
        self.setups.iter().find(|s| s.id == id)
    }

    pub fn setup_mut(&mut self, id: u64) -> Option<&mut CamSetup> {
        self.setups.iter_mut().find(|s| s.id == id)
    }

    /// Every id the plan holds: its setups' and their operations'.
    pub fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.setups.iter().flat_map(|s| std::iter::once(s.id).chain(s.operations.iter().map(|o| o.id)))
    }
}

/// Where the work origin (X0 Y0 Z0) is on the stock box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockPoint {
    /// The top face's corner nearest the viewer on the left: the usual router zero.
    #[default]
    TopFrontLeft,
    TopFrontRight,
    TopBackLeft,
    TopBackRight,
    TopCenter,
    BottomFrontLeft,
    BottomCenter,
}

impl StockPoint {
    pub const ALL: &[StockPoint] = &[
        StockPoint::TopFrontLeft,
        StockPoint::TopFrontRight,
        StockPoint::TopBackLeft,
        StockPoint::TopBackRight,
        StockPoint::TopCenter,
        StockPoint::BottomFrontLeft,
        StockPoint::BottomCenter,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StockPoint::TopFrontLeft => "top_front_left",
            StockPoint::TopFrontRight => "top_front_right",
            StockPoint::TopBackLeft => "top_back_left",
            StockPoint::TopBackRight => "top_back_right",
            StockPoint::TopCenter => "top_center",
            StockPoint::BottomFrontLeft => "bottom_front_left",
            StockPoint::BottomCenter => "bottom_center",
        }
    }

    pub fn from_id(id: &str) -> Option<StockPoint> {
        StockPoint::ALL.iter().copied().find(|p| p.id() == id)
    }

    /// The point on the box `min`..`max` (world millimetres, Z up; front is -Y).
    pub fn on(self, min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
        let mid = |a: f64, b: f64| (a + b) / 2.0;
        match self {
            StockPoint::TopFrontLeft => [min[0], min[1], max[2]],
            StockPoint::TopFrontRight => [max[0], min[1], max[2]],
            StockPoint::TopBackLeft => [min[0], max[1], max[2]],
            StockPoint::TopBackRight => [max[0], max[1], max[2]],
            StockPoint::TopCenter => [mid(min[0], max[0]), mid(min[1], max[1]), max[2]],
            StockPoint::BottomFrontLeft => [min[0], min[1], min[2]],
            StockPoint::BottomCenter => [mid(min[0], max[0]), mid(min[1], max[1]), min[2]],
        }
    }
}

/// The stock: a box the size of the setup's bodies with offsets added (Fusion's "relative size
/// box", adding stock to the sides and to the top and bottom).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    /// Added on every side in X and Y.
    #[serde(default)]
    pub side: f64,
    /// Added over the bodies' top.
    #[serde(default)]
    pub top: f64,
    /// Added under the bodies' bottom.
    #[serde(default)]
    pub bottom: f64,
}

impl Default for Stock {
    fn default() -> Self {
        // 1 mm round and on top: a face pass has something to cut (Fusion's default is 0.04 in).
        Stock { side: 1.0, top: 1.0, bottom: 0.0 }
    }
}

/// The program a setup's post-processing writes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamProgram {
    /// The program's name or number (`O1001`, a file name's stem).
    pub number: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// The work offset: 1 to 6 for G54 to G59 (0 in the dialog, as Fusion counts, is G54 too).
    pub work_offset: u8,
}

impl Default for CamProgram {
    fn default() -> Self {
        CamProgram { number: "1001".into(), comment: String::new(), work_offset: 1 }
    }
}

/// One clamping of the stock and the operations cut in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamSetup {
    pub id: u64,
    pub name: String,
    /// The bodies it machines, by name; none: every shown body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<String>,
    #[serde(default)]
    pub stock: Stock,
    #[serde(default)]
    pub origin: StockPoint,
    /// The post-processor (`solidcraft_cam::dialects`' ids: grbl, grblhal, linuxcnc, …).
    pub dialect: String,
    #[serde(default)]
    pub post: solidcraft_cam::PostSettings,
    #[serde(default)]
    pub program: CamProgram,
    /// Clearance and retract heights over the stock's top for every operation (mm).
    #[serde(default = "default_clearance")]
    pub clearance: f64,
    #[serde(default = "default_retract")]
    pub retract: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<CamOperation>,
}

fn default_clearance() -> f64 {
    10.0
}

fn default_retract() -> f64 {
    5.0
}

impl CamSetup {
    pub fn new(id: u64, name: String) -> Self {
        CamSetup {
            id,
            name,
            bodies: Vec::new(),
            stock: Stock::default(),
            origin: StockPoint::default(),
            dialect: "grbl".into(),
            post: solidcraft_cam::PostSettings::default(),
            program: CamProgram::default(),
            clearance: default_clearance(),
            retract: default_retract(),
            operations: Vec::new(),
        }
    }
}

/// The cutting tool an operation uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamTool {
    /// The tool number (`T`).
    pub number: u32,
    #[serde(default)]
    pub shape: CamToolShape,
    /// Cutting diameter (mm).
    pub diameter: f64,
    /// Flute length (mm): the deepest cut in one pass.
    pub flute_length: f64,
    #[serde(default = "two")]
    pub flutes: u32,
    pub spindle_rpm: f64,
    /// Cutting feed (mm/min).
    pub feed: f64,
    /// Plunge and ramp feed (mm/min).
    pub plunge_feed: f64,
}

fn two() -> u32 {
    2
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CamToolShape {
    #[default]
    FlatEndMill,
    BallEndMill,
    Drill,
}

impl CamTool {
    /// A flat end mill of `diameter` with conservative speeds for wood and plastics on a router.
    pub fn end_mill(number: u32, diameter: f64) -> Self {
        CamTool {
            number,
            shape: CamToolShape::FlatEndMill,
            diameter,
            flute_length: (diameter * 3.0).max(6.0),
            flutes: 2,
            spindle_rpm: 18000.0,
            feed: 1000.0,
            plunge_feed: 300.0,
        }
    }

    pub fn drill(number: u32, diameter: f64) -> Self {
        CamTool {
            number,
            shape: CamToolShape::Drill,
            diameter,
            flute_length: (diameter * 8.0).max(20.0),
            flutes: 2,
            spindle_rpm: 6000.0,
            feed: 200.0,
            plunge_feed: 200.0,
        }
    }

    /// As the CAM crate takes it.
    pub fn as_cam(&self) -> solidcraft_cam::Tool {
        use solidcraft_cam::ToolShape;
        let shape = match self.shape {
            CamToolShape::FlatEndMill => ToolShape::FlatEndMill,
            CamToolShape::BallEndMill => ToolShape::BallEndMill,
            CamToolShape::Drill => ToolShape::Drill { point_angle: 118.0 },
        };
        let what = match self.shape {
            CamToolShape::FlatEndMill => "flat end mill",
            CamToolShape::BallEndMill => "ball end mill",
            CamToolShape::Drill => "drill",
        };
        solidcraft_cam::Tool {
            number: self.number,
            name: format!("Ø{} mm {what}", trim(self.diameter)),
            shape,
            diameter: self.diameter,
            flute_length: self.flute_length,
            length: self.flute_length + 10.0,
            flutes: self.flutes,
            cutting: Some(self.cutting()),
        }
    }

    pub fn cutting(&self) -> solidcraft_cam::Cutting {
        solidcraft_cam::Cutting { spindle_rpm: self.spindle_rpm, feed: self.feed, plunge_feed: self.plunge_feed }
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Profiles of one sketch: the outlines an operation cuts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamProfiles {
    /// The sketch feature's id.
    pub sketch: u64,
    #[serde(default = "all_profiles")]
    pub profiles: ProfileSel,
}

fn all_profiles() -> ProfileSel {
    ProfileSel::All
}

/// What an operation does, with what it needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CamOperationKind {
    /// Face the stock's top down to the bodies' top (or `depth` under the stock's top).
    Face {
        /// How far under the stock's top; none: down to the bodies' top.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<f64>,
        /// Width of a pass (mm); none: the CAM crate's default for the tool.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stepover: Option<f64>,
    },
    /// Cut round outlines, outside or inside them or on them.
    Contour {
        geometry: CamProfiles,
        #[serde(default)]
        side: ContourSide,
        /// Down from the stock's top (mm).
        depth: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tabs: Option<CamTabs>,
    },
    /// Clear the inside of closed outlines, keeping their islands.
    Pocket {
        geometry: CamProfiles,
        depth: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stepover: Option<f64>,
    },
    /// Clear the inside of closed outlines at a constant load on the tool.
    Adaptive {
        geometry: CamProfiles,
        depth: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stepover: Option<f64>,
    },
    /// Drill at the centres of a sketch's circles.
    Drill {
        /// The sketch whose circles' centres are drilled.
        sketch: u64,
        depth: f64,
        #[serde(default)]
        peck: bool,
    },
}

impl CamOperationKind {
    pub fn kind(&self) -> &'static str {
        match self {
            CamOperationKind::Face { .. } => "face",
            CamOperationKind::Contour { .. } => "contour",
            CamOperationKind::Pocket { .. } => "pocket",
            CamOperationKind::Adaptive { .. } => "adaptive",
            CamOperationKind::Drill { .. } => "drill",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContourSide {
    #[default]
    Outside,
    Inside,
    On,
}

/// Holding tabs left on a contour so a part cut through stays in the stock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamTabs {
    pub count: u32,
    pub width: f64,
    pub height: f64,
}

/// One operation of a setup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamOperation {
    pub id: u64,
    pub name: String,
    pub tool: CamTool,
    /// Depth of one pass (mm); none: the whole depth at once (the tool's flute length at most).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_down: Option<f64>,
    /// Left on the walls for a finishing pass (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stock_to_leave: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    #[serde(flatten)]
    pub kind: CamOperationKind,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_round_trips_through_json() {
        let mut setup = CamSetup::new(3, "Setup1".into());
        setup.operations.push(CamOperation {
            id: 4,
            name: "Pocket1".into(),
            tool: CamTool::end_mill(1, 6.0),
            step_down: Some(2.0),
            stock_to_leave: 0.0,
            suppressed: false,
            kind: CamOperationKind::Pocket { geometry: CamProfiles { sketch: 2, profiles: ProfileSel::All }, depth: 5.0, stepover: None },
        });
        let plan = CamPlan { setups: vec![setup] };
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["setups"][0]["operations"][0]["type"], "pocket");
        let back: CamPlan = serde_json::from_value(json).unwrap();
        assert_eq!(back, plan);
        assert_eq!(plan.ids().collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn stock_points_sit_on_the_box() {
        let (min, max) = ([0.0, 0.0, 0.0], [100.0, 50.0, 20.0]);
        assert_eq!(StockPoint::TopFrontLeft.on(min, max), [0.0, 0.0, 20.0]);
        assert_eq!(StockPoint::TopCenter.on(min, max), [50.0, 25.0, 20.0]);
        assert_eq!(StockPoint::BottomCenter.on(min, max), [50.0, 25.0, 0.0]);
        for p in StockPoint::ALL {
            assert_eq!(StockPoint::from_id(p.id()), Some(*p));
        }
    }
}
