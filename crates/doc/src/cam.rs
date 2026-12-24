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

/// The design's CAM setups and its tool library (`Document::cam`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamPlan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setups: Vec<CamSetup>,
    /// The design's tool library, by tool number: what an operation's tool is picked from. An
    /// operation keeps its own copy, so changing the library changes no toolpath.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<CamTool>,
    /// The design's lathe tools, by turret station (PureCAD, CAM phase 3): what a turning
    /// operation's tool is picked from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lathe_tools: Vec<crate::cam_turning::LatheTool>,
}

impl CamPlan {
    pub fn is_empty(&self) -> bool {
        self.setups.is_empty() && self.tools.is_empty() && self.lathe_tools.is_empty()
    }

    pub fn tool(&self, number: u32) -> Option<&CamTool> {
        self.tools.iter().find(|t| t.number == number)
    }

    /// Adds a tool, or replaces the one with its number; the library stays in number order.
    pub fn put_tool(&mut self, tool: CamTool) {
        match self.tools.iter_mut().find(|t| t.number == tool.number) {
            Some(t) => *t = tool,
            None => {
                self.tools.push(tool);
                self.tools.sort_by_key(|t| t.number);
            }
        }
    }

    pub fn setup(&self, id: u64) -> Option<&CamSetup> {
        self.setups.iter().find(|s| s.id == id)
    }

    pub fn setup_mut(&mut self, id: u64) -> Option<&mut CamSetup> {
        self.setups.iter_mut().find(|s| s.id == id)
    }

    /// Every id the plan holds: its setups' and their operations'.
    pub fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.setups.iter().flat_map(|s| {
            let turning = s.turning.iter().flat_map(|t| t.operations.iter().map(|o| o.id));
            std::iter::once(s.id).chain(s.operations.iter().map(|o| o.id)).chain(turning)
        })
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
    TopFront,
    TopBack,
    TopLeft,
    TopRight,
    BottomFrontRight,
    BottomBackLeft,
    BottomBackRight,
    BottomFront,
    BottomBack,
    BottomLeft,
    BottomRight,
}

impl StockPoint {
    /// The top's nine points, then the bottom's, each from front left to back right.
    pub const ALL: &[StockPoint] = &[
        StockPoint::TopFrontLeft,
        StockPoint::TopFront,
        StockPoint::TopFrontRight,
        StockPoint::TopLeft,
        StockPoint::TopCenter,
        StockPoint::TopRight,
        StockPoint::TopBackLeft,
        StockPoint::TopBack,
        StockPoint::TopBackRight,
        StockPoint::BottomFrontLeft,
        StockPoint::BottomFront,
        StockPoint::BottomFrontRight,
        StockPoint::BottomLeft,
        StockPoint::BottomCenter,
        StockPoint::BottomRight,
        StockPoint::BottomBackLeft,
        StockPoint::BottomBack,
        StockPoint::BottomBackRight,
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
            StockPoint::TopFront => "top_front",
            StockPoint::TopBack => "top_back",
            StockPoint::TopLeft => "top_left",
            StockPoint::TopRight => "top_right",
            StockPoint::BottomFrontRight => "bottom_front_right",
            StockPoint::BottomBackLeft => "bottom_back_left",
            StockPoint::BottomBackRight => "bottom_back_right",
            StockPoint::BottomFront => "bottom_front",
            StockPoint::BottomBack => "bottom_back",
            StockPoint::BottomLeft => "bottom_left",
            StockPoint::BottomRight => "bottom_right",
        }
    }

    pub fn from_id(id: &str) -> Option<StockPoint> {
        StockPoint::ALL.iter().copied().find(|p| p.id() == id)
    }

    /// Where it is on a box, as fractions of the box in X, Y and Z (0 the low side, 1 the high).
    pub fn fractions(self) -> [f64; 3] {
        use StockPoint as P;
        let (x, y, top) = match self {
            P::TopFrontLeft => (0.0, 0.0, true),
            P::TopFront => (0.5, 0.0, true),
            P::TopFrontRight => (1.0, 0.0, true),
            P::TopLeft => (0.0, 0.5, true),
            P::TopCenter => (0.5, 0.5, true),
            P::TopRight => (1.0, 0.5, true),
            P::TopBackLeft => (0.0, 1.0, true),
            P::TopBack => (0.5, 1.0, true),
            P::TopBackRight => (1.0, 1.0, true),
            P::BottomFrontLeft => (0.0, 0.0, false),
            P::BottomFront => (0.5, 0.0, false),
            P::BottomFrontRight => (1.0, 0.0, false),
            P::BottomLeft => (0.0, 0.5, false),
            P::BottomCenter => (0.5, 0.5, false),
            P::BottomRight => (1.0, 0.5, false),
            P::BottomBackLeft => (0.0, 1.0, false),
            P::BottomBack => (0.5, 1.0, false),
            P::BottomBackRight => (1.0, 1.0, false),
        };
        [x, y, if top { 1.0 } else { 0.0 }]
    }

    /// The point on the box `min`..`max` (millimetres, Z up; front is -Y).
    pub fn on(self, min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
        let f = self.fractions();
        std::array::from_fn(|k| min[k] + (max[k] - min[k]) * f[k])
    }
}

/// A direction along one of the model's axes: how a setup's work axes are turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisDir {
    PlusX,
    MinusX,
    PlusY,
    MinusY,
    PlusZ,
    MinusZ,
}

impl AxisDir {
    pub const ALL: &[AxisDir] = &[AxisDir::PlusX, AxisDir::MinusX, AxisDir::PlusY, AxisDir::MinusY, AxisDir::PlusZ, AxisDir::MinusZ];

    pub fn id(self) -> &'static str {
        match self {
            AxisDir::PlusX => "+x",
            AxisDir::MinusX => "-x",
            AxisDir::PlusY => "+y",
            AxisDir::MinusY => "-y",
            AxisDir::PlusZ => "+z",
            AxisDir::MinusZ => "-z",
        }
    }

    pub fn from_id(id: &str) -> Option<AxisDir> {
        AxisDir::ALL.iter().copied().find(|a| a.id().eq_ignore_ascii_case(id))
    }

    pub fn vector(self) -> [f64; 3] {
        match self {
            AxisDir::PlusX => [1.0, 0.0, 0.0],
            AxisDir::MinusX => [-1.0, 0.0, 0.0],
            AxisDir::PlusY => [0.0, 1.0, 0.0],
            AxisDir::MinusY => [0.0, -1.0, 0.0],
            AxisDir::PlusZ => [0.0, 0.0, 1.0],
            AxisDir::MinusZ => [0.0, 0.0, -1.0],
        }
    }

    /// Along the same line (either way).
    pub fn parallel(self, other: AxisDir) -> bool {
        let (a, b) = (self.vector(), other.vector());
        (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).abs() > 0.5
    }
}

/// Which way the setup's work coordinates point (Fusion's WCS orientation): the tool looks down
/// work -Z, so `z` is the side of the model the tool comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Orientation {
    pub z: AxisDir,
    pub x: AxisDir,
}

impl Default for Orientation {
    fn default() -> Self {
        Orientation { z: AxisDir::PlusZ, x: AxisDir::PlusX }
    }
}

impl Orientation {
    pub fn is_default(&self) -> bool {
        *self == Orientation::default()
    }

    /// The work X, Y and Z axes as model directions (right-handed), or `None` when X is along Z.
    pub fn axes(self) -> Option<[[f64; 3]; 3]> {
        if self.x.parallel(self.z) {
            return None;
        }
        let (x, z) = (self.x.vector(), self.z.vector());
        let y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
        Some([x, y, z])
    }
}

/// How a setup's work axes are given (Fusion's WCS orientation choices).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WcsMode {
    /// The model's own axes ([`CamSetup::orientation`], +Z and +X unless an older design turned
    /// them).
    #[default]
    Model,
    /// Work Z along [`Wcs::first`], work X along [`Wcs::second`].
    ZX,
    /// Work Z along the first pick, work Y along the second.
    ZY,
    /// Work X along the first pick, work Y along the second.
    XY,
    /// A placed component's axes and origin ([`Wcs::placement`]).
    CoordinateSystem,
}

impl WcsMode {
    pub const ALL: &[WcsMode] = &[WcsMode::Model, WcsMode::ZX, WcsMode::ZY, WcsMode::XY, WcsMode::CoordinateSystem];

    pub fn id(self) -> &'static str {
        match self {
            WcsMode::Model => "model",
            WcsMode::ZX => "z_x",
            WcsMode::ZY => "z_y",
            WcsMode::XY => "x_y",
            WcsMode::CoordinateSystem => "coordinate_system",
        }
    }

    pub fn from_id(id: &str) -> Option<WcsMode> {
        WcsMode::ALL.iter().copied().find(|m| m.id() == id)
    }

    /// Which work axes the two picks give (0 X, 1 Y, 2 Z); none for the model's axes and a
    /// coordinate system.
    pub fn picked_axes(self) -> Option<(usize, usize)> {
        match self {
            WcsMode::ZX => Some((2, 0)),
            WcsMode::ZY => Some((2, 1)),
            WcsMode::XY => Some((0, 1)),
            WcsMode::Model | WcsMode::CoordinateSystem => None,
        }
    }
}

/// The work axes picked on the model: a face (its outward normal when flat, its axis when round),
/// an edge (its line, or a circle's axis) or an axis, found again on each generate so the setup
/// follows the model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wcs {
    pub mode: WcsMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_first: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_second: bool,
    /// [`WcsMode::CoordinateSystem`]: the placed component (occurrence ids from the root) whose
    /// axes and origin are the work axes and origin; empty: the design's origin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placement: Vec<u64>,
}

/// What the work origin is placed on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginOn {
    /// A point of the stock box ([`CamSetup::origin`]).
    #[default]
    Stock,
    /// The same point of the model's box.
    Model,
    /// A point picked on the model ([`CamSetup::origin_point`]).
    Point,
    /// The design's origin (0, 0, 0).
    ModelOrigin,
}

impl OriginOn {
    pub fn is_stock(&self) -> bool {
        *self == OriginOn::Stock
    }
}

/// A point picked on the model: a body's vertex (the body empty: the design's origin point).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamPoint {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    pub point: [f64; 3],
}

/// What shape the stock is, and how its size is given. Sizes are in the setup's work axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockMode {
    /// The model's box with [`Stock::side`], [`Stock::top`] and [`Stock::bottom`] added.
    #[default]
    RelativeBox,
    /// A box of [`Stock::size`], the model centred in X and Y and [`Stock::top`] under its top.
    FixedBox,
    /// A round bar along work Z: [`Stock::diameter`] (none: round the model with
    /// [`Stock::side`] to spare) and [`Stock::height`] (none: the model's with the top and
    /// bottom offsets), centred on the model.
    Cylinder,
    /// A cylinder with a hole of [`Stock::inner_diameter`] down its middle.
    Tube,
    /// The box round another body ([`Stock::body`]): stock modelled as its own body.
    FromSolid,
    /// A round bar fitted round the model: [`Stock::side`] added to the radius, [`Stock::top`]
    /// on the front (tool) end and [`Stock::bottom`] on the back.
    RelativeCylinder,
    /// A relative cylinder with a hole of [`Stock::inner_diameter`].
    RelativeTube,
    /// The box round another body ([`Stock::body`]), in the setup's work axes.
    FromBoundingSolid,
    /// What the setup before this one started from (its stock box).
    FromPrecedingSetup,
}

impl StockMode {
    pub const ALL: &[StockMode] = &[
        StockMode::FixedBox,
        StockMode::RelativeBox,
        StockMode::Cylinder,
        StockMode::RelativeCylinder,
        StockMode::Tube,
        StockMode::RelativeTube,
        StockMode::FromSolid,
        StockMode::FromBoundingSolid,
        StockMode::FromPrecedingSetup,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StockMode::RelativeBox => "relative_box",
            StockMode::FixedBox => "fixed_box",
            StockMode::Cylinder => "cylinder",
            StockMode::Tube => "tube",
            StockMode::FromSolid => "from_solid",
            StockMode::RelativeCylinder => "relative_cylinder",
            StockMode::RelativeTube => "relative_tube",
            StockMode::FromBoundingSolid => "from_bounding_solid",
            StockMode::FromPrecedingSetup => "from_preceding_setup",
        }
    }

    pub fn from_id(id: &str) -> Option<StockMode> {
        StockMode::ALL.iter().copied().find(|m| m.id() == id)
    }

    /// A cylinder or a tube, fixed or relative.
    pub fn is_round(self) -> bool {
        matches!(self, StockMode::Cylinder | StockMode::Tube | StockMode::RelativeCylinder | StockMode::RelativeTube)
    }

    pub fn is_tube(self) -> bool {
        matches!(self, StockMode::Tube | StockMode::RelativeTube)
    }

    /// Taken from another body.
    pub fn from_body(self) -> bool {
        matches!(self, StockMode::FromSolid | StockMode::FromBoundingSolid)
    }
}

/// Which offsets a relative box adds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockOffsetMode {
    /// [`Stock::side`] round the sides, [`Stock::top`] and [`Stock::bottom`] over and under.
    #[default]
    SidesAndTopBottom,
    /// The top and bottom offsets only.
    TopBottom,
    /// The model's box as it is.
    None,
}

impl StockOffsetMode {
    pub fn is_default(&self) -> bool {
        *self == StockOffsetMode::SidesAndTopBottom
    }
}

/// Where the model sits in a fixed stock along one work axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "at", content = "offset")]
pub enum StockPosition {
    /// In the middle.
    #[default]
    Centre,
    /// The model's low side (left, front, bottom) this far in from the stock's.
    Low(f64),
    /// The model's high side (right, back, top) this far in from the stock's.
    High(f64),
}

/// The stock the setup cuts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    #[serde(default, skip_serializing_if = "is_relative_box")]
    pub mode: StockMode,
    /// Added on every side in X and Y.
    #[serde(default)]
    pub side: f64,
    /// Added over the bodies' top (in a fixed box, cylinder and tube: the room over the model).
    #[serde(default)]
    pub top: f64,
    /// Added under the bodies' bottom.
    #[serde(default)]
    pub bottom: f64,
    /// A fixed box's size in work X, Y and Z (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
    /// A cylinder's or tube's outside diameter (mm); none: fitted round the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
    /// A tube's hole (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_diameter: Option<f64>,
    /// A cylinder's or tube's length along work Z (mm); none: the model's with the offsets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// From solid: the body that is the stock.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    /// A relative box: which offsets it adds.
    #[serde(default, skip_serializing_if = "StockOffsetMode::is_default")]
    pub offset_mode: StockOffsetMode,
    /// The stock's sizes rounded up to a multiple of this (mm); 0: not rounded.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub round_up: f64,
    /// A fixed box, cylinder or tube: where the model sits along work X, Y and Z (a cylinder or
    /// tube: along its axis in the Z place, wherever the axis runs). None (older designs):
    /// centred in X and Y, [`Stock::top`] under the stock's top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[StockPosition; 3]>,
    /// A fixed box: its bottom on the design's origin (work Z of the origin) rather than placed
    /// by `position`'s Z.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ground: bool,
    /// A cylinder or tube: the axis it runs along (an edge, face or axis along work X, Y or Z);
    /// none: work Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<crate::construct::GeoRef>,
    /// What the stock is made of ("Hardwood"), for the setup's record.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

fn is_relative_box(m: &StockMode) -> bool {
    *m == StockMode::RelativeBox
}

impl Default for Stock {
    fn default() -> Self {
        // 1 mm round and on top: a face pass has something to cut (Fusion's default is 0.04 in).
        Stock {
            mode: StockMode::RelativeBox,
            side: 1.0,
            top: 1.0,
            bottom: 0.0,
            size: None,
            diameter: None,
            inner_diameter: None,
            height: None,
            body: String::new(),
            offset_mode: StockOffsetMode::SidesAndTopBottom,
            round_up: 0.0,
            position: None,
            ground: false,
            axis: None,
            material: String::new(),
        }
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
    /// How many work offsets the program cuts in, from [`CamProgram::work_offset`] on (several
    /// parts clamped side by side, each with its own zero): 1, or up to G59.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub work_offsets: u8,
    /// With several work offsets: each operation in every offset before the next operation
    /// (fewer tool changes), rather than the whole program in one offset before the next.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub by_operation: bool,
}

fn one() -> u8 {
    1
}

fn is_one(v: &u8) -> bool {
    *v == 1
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl Default for CamProgram {
    fn default() -> Self {
        CamProgram { number: "1001".into(), comment: String::new(), work_offset: 1, work_offsets: 1, by_operation: true }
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
    /// The work origin's point on the stock's or the model's box.
    #[serde(default)]
    pub origin: StockPoint,
    #[serde(default, skip_serializing_if = "OriginOn::is_stock")]
    pub origin_on: OriginOn,
    /// The picked origin, when [`CamSetup::origin_on`] is [`OriginOn::Point`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_point: Option<CamPoint>,
    #[serde(default, skip_serializing_if = "Orientation::is_default")]
    pub orientation: Orientation,
    /// [`OriginOn::Point`] picked on the model: a vertex, an edge (its middle, or a circle's
    /// centre) or a face, found again on each generate. None: [`CamSetup::origin_point`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_pick: Option<crate::construct::GeoRef>,
    /// The work axes picked on the model or a component (none: [`CamSetup::orientation`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wcs: Option<Wcs>,
    /// Bodies that hold the stock (clamps, a vice): never machined, and the toolpaths are
    /// checked against them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<String>,
    /// How close the tool may come to a fixture, round its sides and over its top (mm).
    #[serde(default = "default_fixture_clearance")]
    pub fixture_radial: f64,
    #[serde(default = "default_fixture_clearance")]
    pub fixture_axial: f64,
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
    /// Operations cut again at other places (toolpath patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<CamPattern>,
    /// G-code written as it is between operations (manual NC).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<CamManualNc>,
    /// Fusion's Operation Type Turning (PureCAD, CAM phase 3): the lathe's setup and its turning
    /// operations; none for a milling setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turning: Option<crate::cam_turning::TurningSetup>,
    /// Fusion's Operation Type Cutting: a sheet cut by a laser, plasma or waterjet cutter
    /// (`crate::cam_cutting`); none: milling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutting: Option<crate::cam_cutting::CamCuttingSetup>,
    /// The machine's rotary axes, for operations with a tool orientation of their own (PureCAD's
    /// CAM phase 6): with every axis at zero they leave the setup's work axes as the machine's.
    /// None: a three-axis machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinematics: Option<solidcraft_cam::kinematics::Kinematics>,
}

/// A toolpath pattern: its operations (by id, cut in the setup's order) again at each copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamPattern {
    pub name: String,
    pub operations: Vec<u64>,
    #[serde(flatten)]
    pub pattern: solidcraft_cam::pattern::Pattern,
}

/// Manual NC: lines written into the program as they are, before an operation (by id) or, with
/// none, at the program's end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamManualNc {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    pub lines: Vec<String>,
}

fn default_fixture_clearance() -> f64 {
    5.0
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
            origin_on: OriginOn::default(),
            origin_point: None,
            orientation: Orientation::default(),
            origin_pick: None,
            wcs: None,
            fixtures: Vec::new(),
            fixture_radial: default_fixture_clearance(),
            fixture_axial: default_fixture_clearance(),
            dialect: "grbl".into(),
            post: solidcraft_cam::PostSettings::default(),
            program: CamProgram::default(),
            clearance: default_clearance(),
            retract: default_retract(),
            operations: Vec::new(),
            patterns: Vec::new(),
            manual: Vec::new(),
            turning: None,
            cutting: None,
            kinematics: None,
        }
    }
}

/// The cutting tool an operation uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamTool {
    /// The tool number (`T`).
    pub number: u32,
    /// What people call it ("1/4 in upcut"); empty: made from its shape and diameter.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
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
    /// The rest of what a tool library keeps: where it is from, its shape's details, its holder
    /// lengths, more cutting data and its post-processor numbers.
    #[serde(flatten)]
    pub extra: CamToolExtra,
}

fn two() -> u32 {
    2
}

/// A library tool's further details; every one optional (mm, mm/min and degrees).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamToolExtra {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vendor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub product_id: String,
    /// A note for the post processor's tool list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// A bull nose's corner radius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// A drill's point angle or a V-bit's included angle; a tapered mill's taper angle, per side
    /// (PureCAD).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_angle: Option<f64>,
    /// A V-bit's flat tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_diameter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft_diameter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overall_length: Option<f64>,
    /// How far it sticks out of the holder: the tool length the CAM engine checks against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_below_holder: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoulder_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_out_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepover: Option<f64>,
    /// The step down an operation with this tool starts at (none: not set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepdown: Option<f64>,
    /// The spindle speed while ramping (rpm; none: the spindle speed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_spindle_speed: Option<f64>,
    /// The feed between passes (none: the cutting feed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_feed: Option<f64>,
    /// The coolant the tool is run with: flood, mist or air (empty: none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coolant: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_offset: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_offset: Option<u32>,
    /// Fusion's presets: named feeds and speeds (one material or job each) an operation can pick.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<CamToolPreset>,
    /// The holder the tool sits in, `length_below_holder` above the tip: checked for running into
    /// the stock and the fixtures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<CamHolder>,
    /// A laser, plasma or waterjet cutter's data (`crate::cam_cutting`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutting: Option<crate::cam_cutting::CamCutting>,
}

/// A tool preset: its feeds and speeds under a name (Fusion's Preset).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamToolPreset {
    pub name: String,
    pub spindle_rpm: f64,
    /// Cutting feed (mm/min).
    pub feed: f64,
    /// Plunge feed (mm/min).
    pub plunge_feed: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_out_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepover: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepdown: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coolant: String,
}

/// A tool holder, as a cylinder over the tool (mm).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamHolder {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub diameter: f64,
    pub length: f64,
}

impl CamTool {
    /// How far the tool sticks out of its holder (mm): its length below the holder, else its
    /// shoulder or flute length and a little more.
    pub fn stick_out(&self) -> f64 {
        let e = &self.extra;
        e.length_below_holder.unwrap_or_else(|| e.shoulder_length.unwrap_or(self.flute_length) + self.diameter.max(3.0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CamToolShape {
    #[default]
    FlatEndMill,
    BallEndMill,
    BullNose,
    /// A V-bit or chamfer mill.
    VBit,
    Drill,
    /// A tapered end mill (PureCAD): `diameter` at the tip, its corner rounded by the corner radius
    /// (as much as the radius: a ball tip), its sides leaning out by the tip angle (per side).
    TaperedMill,
    /// Cutting tools (Fabrication): their data in [`CamToolExtra::cutting`].
    Laser,
    Plasma,
    Waterjet,
}

impl CamToolShape {
    pub const ALL: &[CamToolShape] = &[
        CamToolShape::FlatEndMill,
        CamToolShape::BallEndMill,
        CamToolShape::BullNose,
        CamToolShape::VBit,
        CamToolShape::Drill,
        CamToolShape::TaperedMill,
        CamToolShape::Laser,
        CamToolShape::Plasma,
        CamToolShape::Waterjet,
    ];

    /// A laser, plasma or waterjet cutter rather than a milling tool.
    pub fn cuts_sheet(self) -> bool {
        matches!(self, CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet)
    }

    pub fn id(self) -> &'static str {
        match self {
            CamToolShape::FlatEndMill => "flat_end_mill",
            CamToolShape::BallEndMill => "ball_end_mill",
            CamToolShape::BullNose => "bull_nose",
            CamToolShape::VBit => "v_bit",
            CamToolShape::Drill => "drill",
            CamToolShape::TaperedMill => "tapered_mill",
            CamToolShape::Laser => "laser",
            CamToolShape::Plasma => "plasma",
            CamToolShape::Waterjet => "waterjet",
        }
    }

    pub fn from_id(id: &str) -> Option<CamToolShape> {
        CamToolShape::ALL.iter().copied().find(|s| s.id() == id)
    }

    /// What the tool library calls it.
    pub fn label(self) -> &'static str {
        match self {
            CamToolShape::FlatEndMill => "Flat end mill",
            CamToolShape::BallEndMill => "Ball end mill",
            CamToolShape::BullNose => "Bull nose end mill",
            CamToolShape::VBit => "Chamfer / V-bit",
            CamToolShape::Drill => "Drill",
            CamToolShape::TaperedMill => "Tapered mill",
            CamToolShape::Laser => "Laser cutter",
            CamToolShape::Plasma => "Plasma cutter",
            CamToolShape::Waterjet => "Waterjet cutter",
        }
    }
}

impl CamTool {
    /// A flat end mill of `diameter` with conservative speeds for wood and plastics on a router.
    pub fn end_mill(number: u32, diameter: f64) -> Self {
        CamTool {
            number,
            name: String::new(),
            shape: CamToolShape::FlatEndMill,
            diameter,
            flute_length: (diameter * 3.0).max(6.0),
            flutes: 2,
            spindle_rpm: 18000.0,
            feed: 1000.0,
            plunge_feed: 300.0,
            extra: CamToolExtra::default(),
        }
    }

    pub fn drill(number: u32, diameter: f64) -> Self {
        CamTool {
            number,
            name: String::new(),
            shape: CamToolShape::Drill,
            diameter,
            flute_length: (diameter * 8.0).max(20.0),
            flutes: 2,
            spindle_rpm: 6000.0,
            feed: 200.0,
            plunge_feed: 200.0,
            extra: CamToolExtra::default(),
        }
    }

    /// Its name, or one made from its shape and diameter.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        let what = match self.shape {
            CamToolShape::FlatEndMill => "flat end mill",
            CamToolShape::BallEndMill => "ball end mill",
            CamToolShape::BullNose => "bull nose end mill",
            CamToolShape::VBit => "V-bit",
            CamToolShape::Drill => "drill",
            CamToolShape::TaperedMill => "tapered mill",
            CamToolShape::Laser => "laser",
            CamToolShape::Plasma => "plasma",
            CamToolShape::Waterjet => "waterjet",
        };
        if self.shape.cuts_sheet() {
            return format!("{} mm kerf {what}", trim(self.diameter));
        }
        format!("Ø{} mm {what}", trim(self.diameter))
    }

    /// Router tools to start a library with: common inch and metric end mills and a drill, at
    /// feeds and speeds for wood and plastics on a router (check them for your material).
    pub fn starter_set() -> Vec<CamTool> {
        let inch = 25.4;
        let mill = |number: u32, name: &str, shape: CamToolShape, diameter: f64, flute: f64, flutes: u32, rpm: f64, feed: f64| CamTool {
            number,
            name: name.to_string(),
            shape,
            diameter,
            flute_length: flute,
            flutes,
            spindle_rpm: rpm,
            feed,
            plunge_feed: feed / 3.0,
            extra: CamToolExtra::default(),
        };
        vec![
            mill(1, "1/4 in flat end mill, 2 flute", CamToolShape::FlatEndMill, inch / 4.0, inch, 2, 18000.0, 2540.0),
            mill(2, "1/8 in flat end mill, 2 flute", CamToolShape::FlatEndMill, inch / 8.0, inch / 2.0, 2, 18000.0, 1270.0),
            mill(3, "1/2 in flat end mill, 2 flute", CamToolShape::FlatEndMill, inch / 2.0, inch * 1.25, 2, 16000.0, 3810.0),
            mill(4, "1/4 in ball end mill, 2 flute", CamToolShape::BallEndMill, inch / 4.0, inch, 2, 18000.0, 2030.0),
            mill(5, "6 mm flat end mill, 2 flute", CamToolShape::FlatEndMill, 6.0, 22.0, 2, 18000.0, 2400.0),
            mill(6, "3 mm flat end mill, 2 flute", CamToolShape::FlatEndMill, 3.0, 12.0, 2, 18000.0, 1200.0),
            mill(7, "1/4 in drill", CamToolShape::Drill, inch / 4.0, inch * 2.0, 2, 6000.0, 760.0),
        ]
    }

    /// As the CAM crate takes it.
    pub fn as_cam(&self) -> solidcraft_cam::Tool {
        use solidcraft_cam::ToolShape;
        let shape = match self.shape {
            CamToolShape::FlatEndMill => ToolShape::FlatEndMill,
            CamToolShape::BallEndMill => ToolShape::BallEndMill,
            CamToolShape::BullNose => {
                ToolShape::BullNose { corner_radius: self.extra.corner_radius.unwrap_or(self.diameter / 10.0).min(self.diameter / 2.0) }
            }
            CamToolShape::VBit => {
                ToolShape::VBit { angle: self.extra.tip_angle.unwrap_or(90.0), tip_diameter: self.extra.tip_diameter.unwrap_or(0.0) }
            }
            CamToolShape::Drill => ToolShape::Drill { point_angle: self.extra.tip_angle.unwrap_or(118.0) },
            CamToolShape::TaperedMill => ToolShape::Tapered {
                taper_angle: self.extra.tip_angle.unwrap_or(3.0),
                corner_radius: self.extra.corner_radius.unwrap_or(0.0).min(self.diameter / 2.0),
            },
            // A cutter never runs a milling operation: drawn as a flat end the kerf wide.
            CamToolShape::Laser | CamToolShape::Plasma | CamToolShape::Waterjet => ToolShape::FlatEndMill,
        };
        solidcraft_cam::Tool {
            number: self.number,
            name: self.label(),
            shape,
            diameter: self.diameter,
            flute_length: self.flute_length,
            length: self.extra.length_below_holder.unwrap_or(self.flute_length + 10.0),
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

/// The outlines an operation cuts: profiles of one sketch, and chains picked on the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamProfiles {
    /// The sketch feature's id; 0: no sketch, only `chains`.
    #[serde(default, skip_serializing_if = "is_zero_id")]
    pub sketch: u64,
    #[serde(default = "all_profiles")]
    pub profiles: ProfileSel,
    /// Outlines picked on the model, cut in this order after the sketch's profiles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<CamChain>,
}

fn is_zero_id(v: &u64) -> bool {
    *v == 0
}

/// One outline, or a set of them, picked on the model for an operation to cut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamChain {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(flatten)]
    pub kind: CamChainKind,
}

/// How a chain is found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "chain", rename_all = "snake_case")]
pub enum CamChainKind {
    /// The loops round faces flat to the tool (and, with `same_plane`, every face in their
    /// planes).
    FaceContours {
        faces: Vec<crate::construct::GeoRef>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        same_plane: bool,
        #[serde(default)]
        loops: ChainLoops,
        #[serde(default)]
        side: ChainSide,
    },
    /// Edges joined end to end. Closed: a loop (one edge picked brings the loop of the flat
    /// face it bounds); open: cut on one side, with extensions at its ends.
    Chain {
        edges: Vec<crate::construct::GeoRef>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        open: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reverse: bool,
        #[serde(default)]
        extension: ChainExtension,
        #[serde(default, skip_serializing_if = "is_zero")]
        start_extension: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        end_extension: f64,
    },
    /// The outline of bodies seen along the tool: every body, or those named.
    Silhouette {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<String>,
        /// How far a curve may be cut short by straight pieces (mm).
        #[serde(default = "silhouette_tolerance")]
        tolerance: f64,
        #[serde(default)]
        loops: ChainLoops,
        #[serde(default)]
        side: ChainSide,
    },
}

fn silhouette_tolerance() -> f64 {
    0.01
}

/// Which loops of a face (or a silhouette) are cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainLoops {
    #[default]
    All,
    Outer,
    Inner,
}

impl ChainLoops {
    pub const ALL: &[ChainLoops] = &[ChainLoops::All, ChainLoops::Outer, ChainLoops::Inner];
}

/// Which side of its loops the tool runs: the outer loop outside and holes inside (start
/// outside), the other way round, or every loop the same side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainSide {
    #[default]
    StartOutside,
    StartInside,
    AlwaysOutside,
    AlwaysInside,
}

impl ChainSide {
    pub const ALL: &[ChainSide] = &[ChainSide::StartOutside, ChainSide::StartInside, ChainSide::AlwaysOutside, ChainSide::AlwaysInside];

    /// Whether a loop is cut outside: `outer` for a face's outer loop.
    pub fn outside(self, outer: bool) -> bool {
        match self {
            ChainSide::StartOutside => outer,
            ChainSide::StartInside => !outer,
            ChainSide::AlwaysOutside => true,
            ChainSide::AlwaysInside => false,
        }
    }
}

/// How an open chain is carried on past its ends: along its end (tangent), along it until the
/// stock's edge (closest boundary), or along the nearer work axis (parallel).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainExtension {
    #[default]
    Tangent,
    ClosestBoundary,
    Parallel,
}

impl ChainExtension {
    pub const ALL: &[ChainExtension] = &[ChainExtension::Tangent, ChainExtension::ClosestBoundary, ChainExtension::Parallel];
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
        /// Fusion's Stock Contours: where the material to face is; none: the whole stock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stock_contours: Option<CamProfiles>,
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
        /// What the tool does in each hole; drilling when left out.
        #[serde(default, skip_serializing_if = "CamHoleCycle::is_drill")]
        cycle: CamHoleCycle,
        /// Hole selection: every hole of this diameter (mm) in the setup's model, found from its
        /// cylindrical faces each time, rather than a sketch's circles.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hole_diameter: Option<f64>,
    },
    /// Bore holes larger than the tool down a helix (PureCAD's CAM roadmap, phase 1).
    Bore {
        /// The sketch whose circles are bored, each at its own diameter.
        sketch: u64,
        depth: f64,
        /// How far the helix goes down in a turn (mm); none: a quarter of the tool's diameter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pitch: Option<f64>,
    },
    /// Circular pockets, or bosses, cut by whole circles level by level.
    Circular {
        sketch: u64,
        depth: f64,
        /// The circles are bosses that stay, not pockets.
        #[serde(default, skip_serializing_if = "is_false")]
        boss: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stepover: Option<f64>,
    },
    /// Mill threads at a sketch's circles: inside holes, or on studs when `external`.
    Thread {
        sketch: u64,
        /// The thread's length down from the top (mm).
        depth: f64,
        pitch: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        external: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        left_hand: bool,
    },
    /// Cut slots down their middle: their outlines (two sides and two round ends) or center lines.
    Slot { geometry: CamProfiles, depth: f64 },
    /// Run the tool along outlines, on them or beside them; with a V-bit, engraving.
    Trace {
        geometry: CamProfiles,
        depth: f64,
        #[serde(default, skip_serializing_if = "TraceSide::is_center")]
        side: TraceSide,
    },
    /// Chamfer the top edges of outlines with a V-bit or chamfer mill.
    Chamfer {
        geometry: CamProfiles,
        #[serde(default)]
        side: ContourSide,
        /// The chamfer's width across the top (mm).
        width: f64,
        /// How far the tip goes below the chamfer (mm).
        #[serde(default)]
        tip_offset: f64,
    },
    /// A 3D toolpath over the bodies' surfaces (PureCAD). Cut against the bodies' mesh within the
    /// operation's tolerance, as Fusion's 3D operations are: the one place CAM decides with a mesh
    /// (`xtask/src/mesh_decisions.rs`, `crates/engine/src/cmd/cam_surface.rs`).
    Surface3d {
        method: Surface3dMethod,
        /// The distance between passes (mm); none: the method's default for the tool.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stepover: Option<f64>,
        /// Parallel and Steep and Shallow: the passes' direction (degrees from work X).
        #[serde(default, skip_serializing_if = "is_zero")]
        angle: f64,
        /// Parallel: cut only where the surface is at most this steep; 3D Contour: only where it
        /// is at least this steep; Steep and Shallow: where waterlines give way to passes (degrees
        /// from the horizontal).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slope: Option<f64>,
        /// Radial and Spiral: the center in work X and Y; none: the middle of the bodies.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center: Option<[f64; 2]>,
        /// How far under the stock's top; none: down to the bodies' bottom.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<f64>,
        /// The rest of the 3D operations' settings (PureCAD's CAM phase 2: scallop, pencil, rest
        /// machining, boundaries, more of steep and shallow, radial and spiral).
        #[serde(default, skip_serializing_if = "crate::cam_3d::Surface3dOptions::is_default")]
        options: crate::cam_3d::Surface3dOptions,
    },
    /// Fabrication's 2D Profile: closed outlines cut through by a laser, plasma or waterjet cutter
    /// (the operation's tool), outer outlines outside and holes inside (`crate::cam_cutting`).
    ProfileCut {
        geometry: CamProfiles,
        /// Where the kerf is compensated: in the program, in the control (G41), both, or off.
        #[serde(default)]
        compensation: solidcraft_cam::cutting::Compensation,
        lead_in: solidcraft_cam::cutting::CutLead,
        lead_out: solidcraft_cam::cutting::CutLead,
        /// The least distance from a pierce to its outline (mm).
        #[serde(default, skip_serializing_if = "is_zero")]
        pierce_clearance: f64,
        /// Holes cut slower.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        small_holes: Option<solidcraft_cam::cutting::SmallHoles>,
    },
}

/// The ways a 3D operation runs over the bodies' surfaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface3dMethod {
    /// 3D Pocket: levels of offset loops, clearing the stock down round the bodies.
    #[default]
    Pocket,
    /// 3D Adaptive: levels cleared at a steady engagement.
    Adaptive,
    /// Parallel: passes back and forth over the surface.
    Parallel,
    /// 3D Contour: waterlines round the walls.
    Contour,
    /// Steep and Shallow: waterlines on steep walls, passes on shallow areas.
    SteepShallow,
    /// Horizontal: the flat floors only.
    Horizontal,
    /// Radial: rays out from a center.
    Radial,
    /// Spiral: one pass round and out from a center.
    Spiral,
    /// Scallop: passes a constant distance apart along the surface (PureCAD).
    Scallop,
    /// Pencil: along the inside corners the tool touches two surfaces in (PureCAD).
    Pencil,
}

impl Surface3dMethod {
    pub const ALL: &[Surface3dMethod] = &[
        Surface3dMethod::Pocket,
        Surface3dMethod::Adaptive,
        Surface3dMethod::Parallel,
        Surface3dMethod::Contour,
        Surface3dMethod::SteepShallow,
        Surface3dMethod::Horizontal,
        Surface3dMethod::Radial,
        Surface3dMethod::Spiral,
        Surface3dMethod::Scallop,
        Surface3dMethod::Pencil,
    ];

    /// Its id in commands and saved designs.
    pub fn id(self) -> &'static str {
        match self {
            Surface3dMethod::Pocket => "pocket",
            Surface3dMethod::Adaptive => "adaptive",
            Surface3dMethod::Parallel => "parallel",
            Surface3dMethod::Contour => "contour",
            Surface3dMethod::SteepShallow => "steep_shallow",
            Surface3dMethod::Horizontal => "horizontal",
            Surface3dMethod::Radial => "radial",
            Surface3dMethod::Spiral => "spiral",
            Surface3dMethod::Scallop => "scallop",
            Surface3dMethod::Pencil => "pencil",
        }
    }

    /// The name operations of it are given ("Parallel1").
    pub fn label(self) -> &'static str {
        match self {
            Surface3dMethod::Pocket => "3D Pocket",
            Surface3dMethod::Adaptive => "3D Adaptive",
            Surface3dMethod::Parallel => "Parallel",
            Surface3dMethod::Contour => "3D Contour",
            Surface3dMethod::SteepShallow => "Steep and Shallow",
            Surface3dMethod::Horizontal => "Horizontal",
            Surface3dMethod::Radial => "Radial",
            Surface3dMethod::Spiral => "Spiral",
            Surface3dMethod::Scallop => "Scallop",
            Surface3dMethod::Pencil => "Pencil",
        }
    }

    /// Whether it roughs (a flat end mill, clearing levels) rather than finishes (a ball).
    pub fn roughs(self) -> bool {
        matches!(self, Surface3dMethod::Pocket | Surface3dMethod::Adaptive | Surface3dMethod::Horizontal)
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// What a drilling operation does in each hole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CamHoleCycle {
    /// Drilling, in one go or pecking.
    #[default]
    Drill,
    /// Pecking, backing off a little after each peck to break the chip (G73) rather than
    /// coming out of the hole.
    ChipBreak,
    /// In one go and a pause at the bottom (seconds): spot drills, counterbores.
    Dwell { seconds: f64 },
    /// Tapping at the speed times the pitch (mm), right- or left-hand.
    Tap {
        pitch: f64,
        #[serde(default)]
        left_hand: bool,
    },
    /// Boring or reaming, fed in and out, with a pause at the bottom (seconds; 0 none).
    Bore {
        #[serde(default)]
        dwell: f64,
    },
}

impl CamHoleCycle {
    pub fn is_drill(&self) -> bool {
        *self == CamHoleCycle::Drill
    }
}

/// Where a trace's tool runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceSide {
    #[default]
    Center,
    Left,
    Right,
}

impl TraceSide {
    pub fn is_center(&self) -> bool {
        *self == TraceSide::Center
    }
}

impl CamOperationKind {
    pub fn kind(&self) -> &'static str {
        match self {
            CamOperationKind::Face { .. } => "face",
            CamOperationKind::Contour { .. } => "contour",
            CamOperationKind::Pocket { .. } => "pocket",
            CamOperationKind::Adaptive { .. } => "adaptive",
            CamOperationKind::Drill { .. } => "drill",
            CamOperationKind::Bore { .. } => "bore",
            CamOperationKind::Circular { .. } => "circular",
            CamOperationKind::Thread { .. } => "thread",
            CamOperationKind::Slot { .. } => "slot",
            CamOperationKind::Trace { .. } => "trace",
            CamOperationKind::Chamfer { .. } => "chamfer",
            CamOperationKind::Surface3d { .. } => "surface3d",
            CamOperationKind::ProfileCut { .. } => "profile_cut",
        }
    }

    /// The outlines it cuts, for the kinds that cut a sketch's profiles and chains.
    pub fn geometry(&self) -> Option<&CamProfiles> {
        match self {
            CamOperationKind::Contour { geometry, .. }
            | CamOperationKind::Pocket { geometry, .. }
            | CamOperationKind::Adaptive { geometry, .. }
            | CamOperationKind::Slot { geometry, .. }
            | CamOperationKind::Trace { geometry, .. }
            | CamOperationKind::Chamfer { geometry, .. }
            | CamOperationKind::ProfileCut { geometry, .. } => Some(geometry),
            CamOperationKind::Face { stock_contours, .. } => stock_contours.as_ref(),
            _ => None,
        }
    }

    pub fn geometry_mut(&mut self) -> Option<&mut CamProfiles> {
        match self {
            CamOperationKind::Contour { geometry, .. }
            | CamOperationKind::Pocket { geometry, .. }
            | CamOperationKind::Adaptive { geometry, .. }
            | CamOperationKind::Slot { geometry, .. }
            | CamOperationKind::Trace { geometry, .. }
            | CamOperationKind::Chamfer { geometry, .. }
            | CamOperationKind::ProfileCut { geometry, .. } => Some(geometry),
            // A face's stock contours, made when first picked.
            CamOperationKind::Face { stock_contours, .. } => {
                Some(stock_contours.get_or_insert_with(|| CamProfiles { sketch: 0, profiles: all_profiles(), chains: Vec::new() }))
            }
            _ => None,
        }
    }

    /// The sketch whose circles it works at, for the kinds that work at circles.
    pub fn circles_sketch(&self) -> Option<u64> {
        match self {
            CamOperationKind::Drill { sketch, .. }
            | CamOperationKind::Bore { sketch, .. }
            | CamOperationKind::Circular { sketch, .. }
            | CamOperationKind::Thread { sketch, .. } => Some(*sketch),
            _ => None,
        }
    }

    pub fn circles_sketch_mut(&mut self) -> Option<&mut u64> {
        match self {
            CamOperationKind::Drill { sketch, .. }
            | CamOperationKind::Bore { sketch, .. }
            | CamOperationKind::Circular { sketch, .. }
            | CamOperationKind::Thread { sketch, .. } => Some(sketch),
            _ => None,
        }
    }

    /// How deep under the stock's top it cuts (mm), for the kinds that have a depth.
    pub fn depth_mut(&mut self) -> Option<&mut f64> {
        match self {
            CamOperationKind::Contour { depth, .. }
            | CamOperationKind::Pocket { depth, .. }
            | CamOperationKind::Adaptive { depth, .. }
            | CamOperationKind::Drill { depth, .. }
            | CamOperationKind::Bore { depth, .. }
            | CamOperationKind::Circular { depth, .. }
            | CamOperationKind::Thread { depth, .. }
            | CamOperationKind::Slot { depth, .. }
            | CamOperationKind::Trace { depth, .. } => Some(depth),
            CamOperationKind::Face { .. }
            | CamOperationKind::Chamfer { .. }
            | CamOperationKind::Surface3d { .. }
            | CamOperationKind::ProfileCut { .. } => None,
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

/// What a height is measured from (work Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightFrom {
    StockTop,
    StockBottom,
    ModelTop,
    ModelBottom,
    /// The plane of the sketch the operation cuts.
    Sketch,
    /// The work origin (Z0).
    Origin,
    /// Clearance only: the retract height.
    Retract,
    /// Feed only: the top height.
    TopHeight,
    /// Another height of the same operation: its clearance, feed or bottom height.
    ClearanceHeight,
    FeedHeight,
    BottomHeight,
    /// The fixtures' highest and lowest point (none: the stock's bottom).
    FixtureTop,
    FixtureBottom,
    /// Feed only: no feed height; the tool feeds in from the retract height.
    Disabled,
    /// The top and the bottom of the holes a bore, circular or thread works at: the circles'
    /// plane, and as deep under the stock's top as the operation's depth.
    HoleTop,
    HoleBottom,
}

impl HeightFrom {
    pub const ALL: &[HeightFrom] = &[
        HeightFrom::StockTop,
        HeightFrom::StockBottom,
        HeightFrom::ModelTop,
        HeightFrom::ModelBottom,
        HeightFrom::Sketch,
        HeightFrom::Origin,
        HeightFrom::Retract,
        HeightFrom::TopHeight,
        HeightFrom::ClearanceHeight,
        HeightFrom::FeedHeight,
        HeightFrom::BottomHeight,
        HeightFrom::FixtureTop,
        HeightFrom::FixtureBottom,
        HeightFrom::Disabled,
        HeightFrom::HoleTop,
        HeightFrom::HoleBottom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            HeightFrom::StockTop => "stock_top",
            HeightFrom::StockBottom => "stock_bottom",
            HeightFrom::ModelTop => "model_top",
            HeightFrom::ModelBottom => "model_bottom",
            HeightFrom::Sketch => "sketch",
            HeightFrom::Origin => "origin",
            HeightFrom::Retract => "retract",
            HeightFrom::TopHeight => "top_height",
            HeightFrom::ClearanceHeight => "clearance_height",
            HeightFrom::FeedHeight => "feed_height",
            HeightFrom::BottomHeight => "bottom_height",
            HeightFrom::FixtureTop => "fixture_top",
            HeightFrom::FixtureBottom => "fixture_bottom",
            HeightFrom::Disabled => "disabled",
            HeightFrom::HoleTop => "hole_top",
            HeightFrom::HoleBottom => "hole_bottom",
        }
    }

    pub fn from_id(id: &str) -> Option<HeightFrom> {
        HeightFrom::ALL.iter().copied().find(|h| h.id() == id)
    }
}

/// A height: a reference and how far above it (negative: below).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Height {
    pub from: HeightFrom,
    #[serde(default)]
    pub offset: f64,
}

/// An operation's heights (Fusion's Heights tab), each one it leaves out as the setup and the
/// depth say: clearance and retract over the stock's top ([`CamSetup::clearance`],
/// [`CamSetup::retract`]), the top at the stock's top and the bottom the depth under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamHeights {
    /// Rapids between features, clear of the stock and the clamps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance: Option<Height>,
    /// Between cuts the tool lifts to here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retract: Option<Height>,
    /// Rapids down stop here; the tool feeds in from here at the plunge feed (none: from the
    /// retract height).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed: Option<Height>,
    /// Where the material starts: the first pass is under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<Height>,
    /// The final floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Height>,
}

impl CamHeights {
    pub fn is_empty(&self) -> bool {
        *self == CamHeights::default()
    }
}

/// Which way the tool goes round the material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutDirection {
    /// The material on the right of the travel (the usual choice).
    #[default]
    Climb,
    Conventional,
}

/// How the tool goes down into the material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CamEntry {
    /// Straight down at the plunge feed.
    #[default]
    Plunge,
    /// Down along the cut at `angle` degrees.
    Ramp { angle: f64 },
    /// Down round a helix of `radius` (mm) at `angle` degrees.
    Helix { radius: f64, angle: f64 },
}

/// A contour's lead-in and lead-out: an arc of `radius` (mm), with a straight `length` before it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamLead {
    pub radius: f64,
    #[serde(default)]
    pub length: f64,
    /// How far round the arc turns (degrees; none: a quarter circle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<f64>,
    /// The straight part square to the cut rather than along the arc.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub perpendicular: bool,
}

impl CamLead {
    pub fn new(radius: f64, length: f64) -> CamLead {
        CamLead { radius, length, sweep: None, perpendicular: false }
    }
}

/// Which rapids the post writes as rapids (Fusion's High Feedrate Mode); the others go at the
/// high feedrate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighFeedMode {
    #[default]
    PreserveRapid,
    PreserveAxialAndRadial,
    PreserveAxial,
    PreserveRadial,
    PreserveSingleAxis,
    AlwaysHighFeed,
}

impl HighFeedMode {
    pub const ALL: &[HighFeedMode] = &[
        HighFeedMode::PreserveRapid,
        HighFeedMode::PreserveAxialAndRadial,
        HighFeedMode::PreserveAxial,
        HighFeedMode::PreserveRadial,
        HighFeedMode::PreserveSingleAxis,
        HighFeedMode::AlwaysHighFeed,
    ];

    pub fn id(self) -> &'static str {
        match self {
            HighFeedMode::PreserveRapid => "preserve_rapid",
            HighFeedMode::PreserveAxialAndRadial => "preserve_axial_and_radial",
            HighFeedMode::PreserveAxial => "preserve_axial",
            HighFeedMode::PreserveRadial => "preserve_radial",
            HighFeedMode::PreserveSingleAxis => "preserve_single_axis",
            HighFeedMode::AlwaysHighFeed => "always_high_feed",
        }
    }

    pub fn from_id(id: &str) -> Option<HighFeedMode> {
        HighFeedMode::ALL.iter().copied().find(|m| m.id() == id)
    }
}

fn is_preserve_rapid(m: &HighFeedMode) -> bool {
    *m == HighFeedMode::PreserveRapid
}

/// Points an operation is told about (Fusion's Positions): where holes were drilled to plunge
/// in, where it should rather start, and where it should leave.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamPositions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predrill: Vec<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lead_in: Vec<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit: Vec<crate::construct::GeoRef>,
}

impl CamPositions {
    pub fn is_empty(&self) -> bool {
        *self == CamPositions::default()
    }
}

/// A contour's lead out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CamLeadOut {
    /// The lead in mirrored.
    #[default]
    Same,
    Off,
    Own {
        radius: f64,
        #[serde(default)]
        length: f64,
    },
}

fn is_same(l: &CamLeadOut) -> bool {
    *l == CamLeadOut::Same
}

/// How an operation links its cuts (Fusion's Linking tab).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamLinking {
    #[serde(default, skip_serializing_if = "is_climb")]
    pub direction: CutDirection,
    #[serde(default, skip_serializing_if = "is_plunge")]
    pub entry: CamEntry,
    /// The lead in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<CamLead>,
    #[serde(default, skip_serializing_if = "is_same")]
    pub lead_out: CamLeadOut,
    /// A quarter circle in the upright plane down into the lead in (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_radius: Option<f64>,
    /// Stay down between the passes of an outline, lifted by the lift height (at least the safe
    /// distance) over the cut, instead of going up to the retract height.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_tool_down: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift_height: Option<f64>,
    /// Fusion's Maximum Stay-Down Distance: the tool stays down only when the way back to the
    /// next pass is no longer than this (mm; default 50.8, 2 in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay_down_distance: Option<f64>,
    /// The least the tool lifts over the cut when it stays down (mm; default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_distance: Option<f64>,
    #[serde(default, skip_serializing_if = "is_preserve_rapid")]
    pub high_feed: HighFeedMode,
    /// Fusion's Allow Rapid Retract turned off: retracts at the plunge feed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_rapid_retract: bool,
    /// Fusion's Transition Type, how a face moves over to the next row while it stays down;
    /// none (older designs): straight across, staying down whatever Keep Tool Down says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<CamTransition>,
    /// Fusion's Extend Before Retract: a face runs on by the tool's radius before it lifts out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extend_before_retract: bool,
}

/// Fusion's Transition Type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CamTransition {
    NoContact,
    StraightLine,
    ShortestPath,
    Smooth,
}

impl CamTransition {
    pub const ALL: &[CamTransition] = &[CamTransition::NoContact, CamTransition::StraightLine, CamTransition::ShortestPath, CamTransition::Smooth];

    pub fn id(self) -> &'static str {
        match self {
            CamTransition::NoContact => "no_contact",
            CamTransition::StraightLine => "straight_line",
            CamTransition::ShortestPath => "shortest_path",
            CamTransition::Smooth => "smooth",
        }
    }
}

fn is_climb(d: &CutDirection) -> bool {
    *d == CutDirection::Climb
}

fn is_plunge(e: &CamEntry) -> bool {
    *e == CamEntry::Plunge
}

impl CamLinking {
    pub fn is_empty(&self) -> bool {
        *self == CamLinking::default()
    }
}

/// How the tool is kept off the wall (Fusion's compensation type).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compensation {
    /// The toolpath is offset by the tool's radius (and the stock to leave).
    #[default]
    InComputer,
    /// The tool's center runs on the outline.
    Off,
}

/// Several cuts side by side down a wall: roughing steps toward it, finishing passes at it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamRadialPasses {
    /// How many (at least 1).
    pub count: u32,
    /// How far apart (mm).
    pub stepover: f64,
}

/// An operation's passes beyond its step down and stock to leave (Fusion's Passes tab).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamPasses {
    /// How closely curves are followed (mm; default 0.01).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "is_in_computer")]
    pub compensation: Compensation,
    /// Roughing steps toward the wall before the finishing passes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughing: Option<CamRadialPasses>,
    /// Finishing passes at the wall (none: one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing: Option<CamRadialPasses>,
    /// The finishing passes' feed (mm/min; none: the cutting feed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_feed: Option<f64>,
    /// The last finishing pass again (a spring pass).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat_finishing: bool,
    /// The last depth cut on its own, this thick (mm), after the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing_step_down: Option<f64>,
    /// The rest of Fusion's Passes tab.
    #[serde(default, skip_serializing_if = "CamMorePasses::is_empty")]
    pub more: CamMorePasses,
}

/// How a contour's path goes round an outer corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerMode {
    #[default]
    Roll,
    Sharp,
    SharpLoop,
}

/// How each depth is come to on a wall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApproachMode {
    #[default]
    AlongWall,
    Perpendicular,
}

/// The feed slowed where the tool turns sharply (Fusion's Feed Optimization).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamFeedOptimization {
    /// A turn sharper than this is slowed (degrees).
    pub max_angle: f64,
    /// An arc tighter than this is slowed (mm).
    pub radius: f64,
    /// How far before and after a sharp turn (mm).
    pub distance: f64,
    /// The slower feed (mm/min).
    pub feed: f64,
    /// Only corners that turn into the material.
    #[serde(default)]
    pub inner_only: bool,
}

/// Fusion's Passes tab beyond what [`CamPasses`] holds. Every one is left out when unset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamMorePasses {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cutting_radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing_smoothing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing_overlap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_end_distance: Option<f64>,
    #[serde(default, skip_serializing_if = "is_roll")]
    pub outer_corner: CornerMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangential_extension: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preserve_order: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub both_ways: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughing_smoothing: Option<f64>,
    /// How many finishing depths of `finishing_step_down` (none: one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing_step_downs: Option<u32>,
    /// Degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_taper: Option<f64>,
    #[serde(default, skip_serializing_if = "is_along_wall")]
    pub approach: ApproachMode,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finish_final_only: bool,
    /// Fusion's Rough Final turned off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_rough_final: bool,
    /// Fusion's Use Even Stepdowns turned off: whole step downs, the rest at the bottom.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uneven_step_downs: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub order_by_depth: bool,
    /// Fusion's Order by Islands turned off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_order_by_islands: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_on_islands: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub order_by_step: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub thin_wall: bool,
    /// Stock left on the floor (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axial_stock: Option<f64>,
    /// Smoothing's tolerance (mm); none: off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smoothing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_optimization: Option<CamFeedOptimization>,
    /// Face: the rows' direction (degrees from work X; kept, the rows still run along X).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_direction: Option<f64>,
    /// Face: how far the rows run on past the area at each end (mm), beyond the tool's radius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_extension: Option<f64>,
    /// Face: how far the area to face reaches past the stock all round (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_offset: Option<f64>,
    /// 2D Adaptive: a first slot of this width (mm) before the clearing (kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_clearing: Option<f64>,
    /// 2D Adaptive: the areas cut in order of their size (kept).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub order_by_area: bool,
    /// 2D Pocket: spiral passes that morph from the middle to the walls (kept).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub morphed_spiral: bool,
    /// 2D Pocket: cusps between passes allowed for fewer of them (kept).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stepover_cusps: bool,
    /// Contour and Pocket: leads on every finishing pass, not only the last (kept).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leads_all_finishing: bool,
}

fn is_roll(c: &CornerMode) -> bool {
    *c == CornerMode::Roll
}

fn is_along_wall(a: &ApproachMode) -> bool {
    *a == ApproachMode::AlongWall
}

impl CamMorePasses {
    pub fn is_empty(&self) -> bool {
        *self == CamMorePasses::default()
    }
}

fn is_in_computer(c: &Compensation) -> bool {
    *c == Compensation::InComputer
}

impl CamPasses {
    pub fn is_empty(&self) -> bool {
        *self == CamPasses::default()
    }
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
    #[serde(default, skip_serializing_if = "CamHeights::is_empty")]
    pub heights: CamHeights,
    #[serde(default, skip_serializing_if = "CamLinking::is_empty")]
    pub linking: CamLinking,
    #[serde(default, skip_serializing_if = "CamPasses::is_empty")]
    pub passes: CamPasses,
    #[serde(default, skip_serializing_if = "CamPositions::is_empty")]
    pub positions: CamPositions,
    /// The operation's own tool orientation and origin (Fusion's Tool Orientation group on the
    /// Geometry tab); none: the setup's work axes and origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_orientation: Option<CamToolOrientation>,
    #[serde(flatten)]
    pub kind: CamOperationKind,
}

/// Which way an operation's own tool axis points (Fusion's Tool Orientation choices).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOrientationMode {
    /// The setup's work axes, as they are.
    #[default]
    Setup,
    /// The design's own axes.
    Model,
    /// Tool Z along [`CamToolOrientation::first`], X along [`CamToolOrientation::second`].
    ZX,
    /// Tool Z along the first pick, Y along the second.
    ZY,
    /// Tool X along the first pick, Y along the second.
    XY,
    /// A placed component's axes ([`CamToolOrientation::placement`]).
    CoordinateSystem,
    /// Axes given as numbers ([`CamToolOrientation::axes`]): the multi-axis commands' explicit
    /// `{z, x?, origin?}`; not offered in the dialog.
    Axes,
}

impl ToolOrientationMode {
    pub const ALL: &[ToolOrientationMode] = &[
        ToolOrientationMode::Setup,
        ToolOrientationMode::Model,
        ToolOrientationMode::ZX,
        ToolOrientationMode::ZY,
        ToolOrientationMode::XY,
        ToolOrientationMode::CoordinateSystem,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ToolOrientationMode::Setup => "setup",
            ToolOrientationMode::Model => "model",
            ToolOrientationMode::ZX => "z_x",
            ToolOrientationMode::ZY => "z_y",
            ToolOrientationMode::XY => "x_y",
            ToolOrientationMode::CoordinateSystem => "coordinate_system",
            ToolOrientationMode::Axes => "axes",
        }
    }

    pub fn from_id(id: &str) -> Option<ToolOrientationMode> {
        ToolOrientationMode::ALL.iter().copied().chain([ToolOrientationMode::Axes]).find(|m| m.id() == id)
    }

    /// The setup's way of giving the same axes, for the modes that pick them.
    pub fn wcs(self) -> Option<WcsMode> {
        match self {
            ToolOrientationMode::Setup => None,
            ToolOrientationMode::Model => Some(WcsMode::Model),
            ToolOrientationMode::ZX => Some(WcsMode::ZX),
            ToolOrientationMode::ZY => Some(WcsMode::ZY),
            ToolOrientationMode::XY => Some(WcsMode::XY),
            ToolOrientationMode::CoordinateSystem => Some(WcsMode::CoordinateSystem),
            ToolOrientationMode::Axes => None,
        }
    }
}

/// Where an operation's own origin is (Fusion's Origin choices under Tool Orientation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOriginMode {
    /// The setup's work origin.
    #[default]
    Setup,
    /// The design's origin (0, 0, 0).
    ModelOrigin,
    /// A point picked on the model ([`CamToolOrientation::origin_pick`]).
    Point,
    /// A point of the stock's box in the operation's axes ([`CamToolOrientation::box_point`]).
    StockBox,
    /// The same point of the model's box.
    ModelBox,
}

impl ToolOriginMode {
    pub const ALL: &[ToolOriginMode] =
        &[ToolOriginMode::Setup, ToolOriginMode::ModelOrigin, ToolOriginMode::Point, ToolOriginMode::StockBox, ToolOriginMode::ModelBox];

    pub fn id(self) -> &'static str {
        match self {
            ToolOriginMode::Setup => "setup",
            ToolOriginMode::ModelOrigin => "model_origin",
            ToolOriginMode::Point => "point",
            ToolOriginMode::StockBox => "stock_box",
            ToolOriginMode::ModelBox => "model_box",
        }
    }

    pub fn from_id(id: &str) -> Option<ToolOriginMode> {
        ToolOriginMode::ALL.iter().copied().find(|m| m.id() == id)
    }
}

/// An operation's own tool axis and origin: 3+2 machining from one setup, the tool tilted to a
/// face and locked there for the operation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CamToolOrientation {
    #[serde(default)]
    pub orientation: ToolOrientationMode,
    /// The axis picks of [`ToolOrientationMode::ZX`], `ZY` and `XY` (found again on each
    /// generate, as the setup's); none: the model's axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_first: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<crate::construct::GeoRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_second: bool,
    /// [`ToolOrientationMode::CoordinateSystem`]: the placed component (occurrence ids from the
    /// root); empty: the design's origin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placement: Vec<u64>,
    #[serde(default)]
    pub origin: ToolOriginMode,
    /// [`ToolOriginMode::StockBox`] and [`ToolOriginMode::ModelBox`]: which point of the box.
    #[serde(default)]
    pub box_point: StockPoint,
    /// [`ToolOriginMode::Point`]: a vertex, an edge or a face, found again on each generate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_pick: Option<crate::construct::GeoRef>,
    /// [`ToolOrientationMode::Axes`]: the frame as numbers in the setup's work coordinates, its
    /// origin with it ([`Self::origin`] is then not used).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<solidcraft_cam::frame::WorkFrame>,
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
            heights: CamHeights::default(),
            linking: CamLinking {
                direction: CutDirection::Conventional,
                entry: CamEntry::Ramp { angle: 2.0 },
                lead: Some(CamLead::new(2.0, 1.0)),
                lead_out: CamLeadOut::Off,
                vertical_radius: Some(1.0),
                keep_tool_down: true,
                lift_height: Some(0.5),
                safe_distance: None,
                ..Default::default()
            },
            passes: CamPasses { tolerance: Some(0.005), roughing: Some(CamRadialPasses { count: 2, stepover: 3.0 }), ..Default::default() },
            positions: CamPositions::default(),
            tool_orientation: None,
            kind: CamOperationKind::Pocket {
                geometry: CamProfiles { sketch: 2, profiles: ProfileSel::All, chains: Vec::new() },
                depth: 5.0,
                stepover: None,
            },
        });
        let plan = CamPlan { setups: vec![setup], tools: CamTool::starter_set(), lathe_tools: Vec::new() };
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
        assert_eq!(StockPoint::TopRight.on(min, max), [100.0, 25.0, 20.0]);
        assert_eq!(StockPoint::ALL.len(), 18);
        for p in StockPoint::ALL {
            assert_eq!(StockPoint::from_id(p.id()), Some(*p));
        }
    }

    #[test]
    fn orientations_are_right_handed_and_refuse_x_along_z() {
        assert_eq!(Orientation::default().axes(), Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]));
        // The tool from the front (work Z is model -Y), work X along model X: work Y is model +Z.
        let front = Orientation { z: AxisDir::MinusY, x: AxisDir::PlusX };
        assert_eq!(front.axes(), Some([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]));
        assert_eq!(Orientation { z: AxisDir::PlusZ, x: AxisDir::MinusZ }.axes(), None);
    }

    #[test]
    fn older_setups_read_with_the_new_fields_defaulted() {
        let old = serde_json::json!({ "id": 1, "name": "Setup1", "dialect": "grbl", "stock": { "side": 2.0, "top": 1.0, "bottom": 0.0 }, "origin": "top_center" });
        let s: CamSetup = serde_json::from_value(old).unwrap();
        assert_eq!(s.stock.mode, StockMode::RelativeBox);
        assert_eq!(s.origin_on, OriginOn::Stock);
        assert!(s.orientation.is_default());
        assert_eq!(s.origin, StockPoint::TopCenter);
    }
}
