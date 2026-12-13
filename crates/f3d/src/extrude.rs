//! A Fusion design's extrusions, fillets and chamfers, as the design's timeline holds them
//! (Mitcad's decoding of the design streams): for an extrusion the sketch it extrudes, how many
//! of its profiles, the operation and the extent; for a fillet or chamfer its edges (a point on
//! each, found in the body's history) and its size. In millimetres and radians.
//!
//! The decoding names the sketch of the selected profiles and how many there are, not which
//! ones: the caller finds them by building each choice and comparing with the file's bodies.

use mitcad_f3d::design::ir::{
    ChamferDetail, CircularPatternDetail, ConstructionRef, Definition, Detail, Dump, EdgeSet, ExtrudeDetail, FilletDetail, Geometry, HoleDetail,
    RectangularPatternDetail, Reference, RevolveDetail, ShellDetail,
};

/// A feature of the design PureCAD rebuilds.
#[derive(Clone, Debug, PartialEq)]
pub enum Feature {
    Extrude(Extrude),
    Edges(Edges),
    Pattern(Pattern),
    Move(Move),
    Hole(Hole),
    Shell(Shell),
    /// A construction plane or axis.
    Construct(crate::construct::Construct),
}

/// A body hollowed out, open at some of its faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Shell {
    pub name: String,
    pub index: Option<i64>,
    /// A point on each face it opens (mm); none: the whole body hollowed, closed.
    pub faces: Vec<[f64; 3]>,
    /// The wall's thickness (mm), and whether it grows outside the body instead of inside.
    pub thickness: f64,
    pub outside: bool,
    pub tangent_chain: bool,
    /// The thickness's expression as typed in Fusion.
    pub expression: Option<String>,
}

/// A hole's seat at its start (mm, radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seat {
    None,
    Counterbore { diameter: f64, depth: f64 },
    Countersink { diameter: f64, angle: f64 },
}

/// A simple hole drilled into a face.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    pub name: String,
    pub index: Option<i64>,
    /// Where it starts, on the face (mm).
    pub at: [f64; 3],
    /// The way it drills (unit; into the material, as the file gives it).
    pub direction: [f64; 3],
    /// Its diameter (mm).
    pub diameter: f64,
    /// Its depth to the shoulder (mm); `None`: through all.
    pub depth: Option<f64>,
    /// A blind hole's drill point angle (radians).
    pub tip: Option<f64>,
    /// A counterbore or countersink at its start.
    pub seat: Seat,
    /// The diameter's and the depth's expressions as typed in Fusion.
    pub expressions: [Option<String>; 2],
}

/// A move of bodies: a turn about an axis through the origin, then a shift.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub name: String,
    pub index: Option<i64>,
    /// Each body by the timeline place of the feature that made it (where the file gives it).
    pub bodies: Vec<Option<i64>>,
    /// The shift (mm).
    pub translate: [f64; 3],
    /// The turn before it: a unit axis through the origin and an angle (radians).
    pub turn: Option<([f64; 3], f64)>,
    /// The bodies are copied, the originals kept where they are (Fusion's Copy/Paste Bodies).
    pub copy: bool,
}

/// A rectangular or circular pattern, or a mirror, of features or bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub name: String,
    /// Its place in the timeline.
    pub index: Option<i64>,
    /// What it copies.
    pub copies: Copies,
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Copies {
    /// Features, by their places in the timeline.
    Features(Vec<i64>),
    /// Bodies, each by the timeline place of the feature that made it (where the file gives it).
    Bodies(Vec<Option<i64>>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    /// Along one or two directions: a unit direction, the count (the original included) and the
    /// spacing between neighbours (mm).
    Rectangular { one: ([f64; 3], u32, f64), two: Option<([f64; 3], u32, f64)> },
    /// About an axis through `origin` (mm) along unit `axis`: the count and the total angle
    /// (radians; a whole turn spaces them evenly).
    /// `on`: the construction axis it turns about, by its timeline place.
    Circular { origin: [f64; 3], axis: [f64; 3], count: u32, angle: f64, on: Option<i64> },
    /// In the plane through `origin` (mm) square to unit `normal`; `combine`: a mirrored body is
    /// joined with its original. `on`: what the plane is in Fusion.
    Mirror { origin: [f64; 3], normal: [f64; 3], combine: bool, on: MirrorPlane },
}

/// What a mirror's plane is in Fusion, so the rebuilt mirror refers to the same thing.
#[derive(Clone, Debug, PartialEq)]
pub enum MirrorPlane {
    /// An origin plane: `XY`, `XZ` or `YZ`.
    Origin(String),
    /// A planar face of a body, with a point on it (mm).
    Face { at: [f64; 3] },
    /// A construction plane, by its timeline place where the file gives it.
    Construction(Option<i64>),
}

/// A fillet or chamfer: one group of edges for each of Fusion's edge sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Edges {
    pub name: String,
    /// Its place in the timeline.
    pub index: Option<i64>,
    pub fillet: bool,
    pub groups: Vec<EdgeGroup>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeGroup {
    /// A point on each edge (the middle of it), in model space (mm).
    pub edges: Vec<[f64; 3]>,
    /// The timeline place of the feature that made the body the edges are on, where the file
    /// gives it.
    pub producer: Option<i64>,
    pub size: Size,
    pub tangent_chain: bool,
    /// An uneven chamfer's sides swapped.
    pub flipped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Radius(f64),
    Distance(f64),
    TwoDistances(f64, f64),
    /// A distance and an angle (radians).
    DistanceAngle(f64, f64),
}

/// Millimetres in one of the file's units (cm).
const MM: f64 = 10.0;

/// An extrusion of the design.
#[derive(Clone, Debug, PartialEq)]
pub struct Extrude {
    pub name: String,
    /// Its place in the timeline, by which a fillet's edges name the body it made.
    pub index: Option<i64>,
    /// The timeline place of the sketch whose profiles it extrudes.
    pub sketch: i64,
    /// How many of that sketch's profiles it extrudes.
    pub profiles: usize,
    pub operation: Operation,
    pub extent: Extent,
    /// The expressions of its distances as typed in Fusion (`border / 2`), first side then the
    /// second, where the file has them (a revolve's: its angles).
    pub expressions: [Option<String>; 2],
    /// A revolve: its profiles turned about an axis instead of pushed along the normal (its
    /// `extent` is then not used).
    pub turn: Option<Turn>,
    /// The first side's taper angle (radians, as Fusion signs it).
    pub taper: Option<f64>,
    /// A thin extrusion's wall.
    pub thin: Option<Thin>,
    /// Where it starts off its sketch plane, along the normal (mm).
    pub start_offset: Option<f64>,
}

/// A thin extrusion's wall: its thickness (mm) and which side of the curves it lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thin {
    pub thickness: f64,
    pub side: ThinSide,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThinSide {
    One,
    Two,
    Center,
}

/// How a revolve turns its profiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub axis: TurnAxis,
    pub angle: TurnAngle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TurnAxis {
    /// An origin axis: `X`, `Y` or `Z`.
    Origin(String),
    /// A line of a sketch: its sketch's timeline place and its two ends in model space (mm).
    Line { sketch: i64, a: [f64; 3], b: [f64; 3] },
}

/// A revolve's angles (radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TurnAngle {
    One(f64),
    /// Half each way.
    Symmetric(f64),
    /// One way, then the other.
    Two(f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    NewBody,
    Join,
    Cut,
    Intersect,
}

/// How far an extrusion goes. `None` for a side: through all.
#[derive(Clone, Debug, PartialEq)]
pub enum Extent {
    /// One side. `positive`: along the sketch normal (its x axis crossed with its y axis), or
    /// `None` where the file does not say.
    One { side: Side, positive: Option<bool> },
    /// Both sides: `one` along the sketch normal, `two` against it.
    Two { one: Side, two: Side },
    /// Both sides alike; `whole`: the distance is the whole length, else each side's.
    Symmetric { side: Side, whole: bool },
}

/// A side's distance (mm), through all, or up to a face or body ("To Object").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Distance(f64),
    ThroughAll,
    /// Up to an object the decoding does not name: the caller builds it through all, which is the
    /// same where the object is the far face of the body, and keeps it only if it matches.
    ToObject,
}

/// The design's extrusions, fillets and chamfers, in timeline order, leaving out those rolled
/// back or suppressed. An error for anything else that makes or changes a body, and for one
/// PureCAD does not rebuild (a tapered extrusion, a variable fillet, an edge not found, ...).
pub fn features(dump: &Dump) -> Result<Vec<Feature>, String> {
    let items = dump.timeline.as_ref().and_then(|t| t.items.as_deref()).unwrap_or(&[]);
    let mut out = Vec::new();
    for item in items.iter().filter(|i| i.is_rolled_back != Some(true) && i.is_suppressed != Some(true)) {
        let name = item.name.clone().flatten().unwrap_or_else(|| "Extrude".into());
        match &item.detail {
            Some(Detail::Extrude(d)) => out.push(Feature::Extrude(extrude(d, &name, item.index)?)),
            Some(Detail::Revolve(d)) => out.push(Feature::Extrude(revolve(d, &name, item.index, dump)?)),
            Some(Detail::Hole(d)) => out.push(Feature::Hole(hole(d, &name, item.index)?)),
            Some(Detail::Shell(d)) => out.push(Feature::Shell(shell(d, &name, item.index)?)),
            Some(Detail::Fillet(d)) => out.push(Feature::Edges(Edges { index: item.index, ..fillet(d, &name)? })),
            Some(Detail::Chamfer(d)) => out.push(Feature::Edges(Edges { index: item.index, ..chamfer(d, &name)? })),
            Some(Detail::RectangularPattern(d)) => out.push(Feature::Pattern(Pattern { index: item.index, ..rectangular(d, &name)? })),
            Some(Detail::CircularPattern(d)) => out.push(Feature::Pattern(Pattern { index: item.index, ..circular(d, &name)? })),
            Some(Detail::Other(map)) if item.object_type.clone().flatten().as_deref() == Some("MoveFeature") => {
                out.push(Feature::Move(Move { index: item.index, ..moved(map, &name)? }))
            }
            Some(Detail::Other(map)) if item.object_type.clone().flatten().as_deref() == Some("CopyPasteBodies") => {
                out.push(Feature::Move(Move { index: item.index, ..pasted(map, &name)? }))
            }
            Some(Detail::Other(map)) if item.object_type.clone().flatten().as_deref() == Some("MirrorFeature") => {
                out.push(Feature::Pattern(Pattern { index: item.index, ..mirror(map, &name)? }))
            }
            Some(d @ (Detail::ConstructionPlane(_) | Detail::ConstructionAxis(_))) => {
                if let Some(c) = crate::construct::construct(d, &name, item.index) {
                    out.push(Feature::Construct(c));
                }
            }
            Some(Detail::Sketch(_) | Detail::ConstructionPoint(_) | Detail::JointOrigin(_)) => {}
            Some(Detail::Other(_)) | None => {
                let kind = item.object_type.clone().flatten().unwrap_or_default();
                if kind.ends_with("Feature") {
                    return Err(format!("{name}: a {kind} is not rebuilt yet"));
                }
            }
            Some(_) => {
                let kind = item.object_type.clone().flatten().unwrap_or_else(|| "feature".into());
                return Err(format!("{name}: a {kind} is not rebuilt yet"));
            }
        }
    }
    // No feature but construction planes and axes: the design is only sketches (any other
    // feature stopped above). The caller brings the sketches in, with the construction features.
    let solid = out.iter().filter(|f| !matches!(f, Feature::Construct(_))).count();
    if solid > 0 && !out.iter().any(|f| matches!(f, Feature::Extrude(_))) {
        return Err("the design has no extrusion to rebuild".into());
    }
    let mut constructs: Vec<&mut crate::construct::Construct> = out
        .iter_mut()
        .filter_map(|f| match f {
            Feature::Construct(c) => Some(c),
            _ => None,
        })
        .collect();
    crate::construct::attach_sketches(dump, &mut constructs);
    Ok(out)
}

fn extrude(d: &ExtrudeDetail, name: &str, index: Option<i64>) -> Result<Extrude, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    let thin = if d.is_thin_extrude == Some(true) {
        if d.has_two_extents == Some(true) {
            return Err(no("a thin extrusion of two sides"));
        }
        let thickness =
            value(d.thin_extrude_wall_thickness_one.as_ref()).map(|cm| cm.abs() * MM).ok_or_else(|| format!("{name}: no wall thickness"))?;
        let side = match d.thin_extrude_wall_location_one.as_deref().unwrap_or("") {
            l if l.contains("Center") => ThinSide::Center,
            l if l.contains('2') || l.contains("Two") => ThinSide::Two,
            _ => ThinSide::One,
        };
        Some(Thin { thickness, side })
    } else {
        None
    };
    if d.is_solid == Some(false) {
        return Err(no("a surface extrusion"));
    }
    let taper = value(d.taper_angle_one.as_ref()).filter(|a| a.abs() > 1e-12);
    if value(d.taper_angle_two.as_ref()).is_some_and(|a| a.abs() > 1e-12) {
        return Err(no("a second side's taper"));
    }
    // A start offset by nothing is on the profile's plane (the file can hold a zero offset, or a
    // start on the face the sketch is drawn on); the comparison with the file's bodies catches
    // one that is not.
    let mut start_offset = None;
    if let Some(start) = &d.start_extent
        && start.definition_type.as_deref().is_some_and(|t| t != "ProfilePlaneStartDefinition")
    {
        match (start.definition_type.as_deref(), value(start.offset.as_ref())) {
            (_, Some(o)) if o.abs() <= 1e-9 => {}
            (Some("OffsetStartDefinition"), Some(o)) => start_offset = Some(o * MM),
            _ => return Err(no("an extrusion that starts on an object")),
        }
    }
    let profiles = d.profile.as_deref().unwrap_or(&[]);
    let mut sketch = None;
    for p in profiles {
        match p {
            Reference::Profile(r) => match r.sketch_timeline_index.flatten() {
                Some(i) if sketch.is_none_or(|s| s == i) => sketch = Some(i),
                Some(_) => return Err(no("an extrusion of profiles of several sketches")),
                None => return Err(format!("{name}: its sketch was not found")),
            },
            _ => return Err(no("an extrusion of a face")),
        }
    }
    let sketch = sketch.ok_or_else(|| format!("{name}: no profile"))?;
    let operation = match d.operation.as_deref() {
        Some("NewBodyFeatureOperation") => Operation::NewBody,
        Some("JoinFeatureOperation") => Operation::Join,
        Some("CutFeatureOperation") => Operation::Cut,
        Some("IntersectFeatureOperation") => Operation::Intersect,
        Some(other) => return Err(no(&format!("the {} operation", other.trim_end_matches("FeatureOperation")))),
        None => Operation::NewBody,
    };
    let side = |def: Option<&Definition>| -> Result<Side, String> {
        let def = def.ok_or_else(|| format!("{name}: no extent"))?;
        match def.definition_type.as_deref() {
            Some("DistanceExtentDefinition" | "SymmetricExtentDefinition") => {
                value(def.distance.as_ref()).map(|cm| Side::Distance(cm.abs() * MM)).ok_or_else(|| format!("{name}: no distance"))
            }
            Some("ThroughAllExtentDefinition") => Ok(Side::ThroughAll),
            Some("ToEntityExtentDefinition") => Ok(Side::ToObject),
            Some(other) => Err(no(&format!("an extent {}", other.trim_end_matches("ExtentDefinition")))),
            None => Err(format!("{name}: no extent")),
        }
    };
    let extent = if d.extent_type.as_deref() == Some("SymmetricFeatureExtentType") {
        let def = d.symmetric_extent.as_ref().or(d.extent_one.as_ref());
        Extent::Symmetric { side: side(def)?, whole: def.and_then(|x| x.is_full_length).unwrap_or(false) }
    } else if d.has_two_extents == Some(true) || d.extent_type.as_deref() == Some("TwoSidesFeatureExtentType") {
        let (one, two) = (d.extent_one.as_ref(), d.extent_two.as_ref());
        // The second side runs the other way from the first.
        match (one.and_then(|x| x.is_positive_direction), side(one)?, side(two)?) {
            (Some(false), a, b) => Extent::Two { one: b, two: a },
            (_, a, b) => Extent::Two { one: a, two: b },
        }
    } else {
        let one = d.extent_one.as_ref();
        Extent::One { side: side(one)?, positive: one.and_then(|x| x.is_positive_direction) }
    };
    let expression = |def: Option<&Definition>| match def.and_then(|d| d.distance.as_ref()) {
        Some(Reference::Parameter(p)) => p.expression.clone(),
        _ => None,
    };
    let expressions = if d.extent_type.as_deref() == Some("SymmetricFeatureExtentType") {
        [expression(d.symmetric_extent.as_ref().or(d.extent_one.as_ref())), None]
    } else if matches!(extent, Extent::Two { .. }) && d.extent_one.as_ref().and_then(|x| x.is_positive_direction) == Some(false) {
        [expression(d.extent_two.as_ref()), expression(d.extent_one.as_ref())]
    } else {
        [expression(d.extent_one.as_ref()), expression(d.extent_two.as_ref())]
    };
    Ok(Extrude {
        name: name.to_string(),
        index,
        sketch,
        expressions,
        profiles: profiles.len(),
        operation,
        extent,
        turn: None,
        taper,
        thin,
        start_offset,
    })
}

/// A shell: its open faces by a point on each, and one wall, inside or outside.
fn shell(d: &ShellDetail, name: &str, index: Option<i64>) -> Result<Shell, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    let mut faces = Vec::new();
    for r in d.input_entities.as_deref().unwrap_or(&[]) {
        match r {
            Reference::Face(f) => match f.point_on_face {
                Some(p) => faces.push(p.map(|v| v * MM)),
                // Read from the history on the second look.
                None => return Err(format!("{name}: a face was not found in the body's history")),
            },
            Reference::Body(_) => {}
            _ => return Err(no("a shell of this kind of input")),
        }
    }
    let typed = |r: Option<&Reference>| match r {
        Some(Reference::Parameter(p)) => p.expression.clone(),
        _ => None,
    };
    let inside = value(d.inside_thickness.as_ref()).filter(|t| t.abs() > 1e-9);
    let outside = value(d.outside_thickness.as_ref()).filter(|t| t.abs() > 1e-9);
    let (thickness, outside, expression) = match (inside, outside) {
        (Some(t), None) => (t.abs() * MM, false, typed(d.inside_thickness.as_ref())),
        (None, Some(t)) => (t.abs() * MM, true, typed(d.outside_thickness.as_ref())),
        (Some(_), Some(_)) => return Err(no("a shell with walls both inside and outside")),
        (None, None) => return Err(format!("{name}: no thickness")),
    };
    Ok(Shell { name: name.to_string(), index, faces, thickness, outside, tangent_chain: d.is_tangent_chain.unwrap_or(true), expression })
}

/// A simple hole: one position, on a planar face whose normal the history gives.
fn hole(d: &HoleDetail, name: &str, index: Option<i64>) -> Result<Hole, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    let mm = |r: Option<&Reference>, what: &str| value(r).map(|cm| cm.abs() * MM).ok_or_else(|| format!("{name}: no {what}"));
    let seat = match d.hole_type.as_deref() {
        Some("SimpleHoleType") | None => Seat::None,
        Some("CounterboreHoleType") => Seat::Counterbore {
            diameter: mm(d.counterbore_diameter.as_ref(), "counterbore diameter")?,
            depth: mm(d.counterbore_depth.as_ref(), "counterbore depth")?,
        },
        Some("CountersinkHoleType") => Seat::Countersink {
            diameter: mm(d.countersink_diameter.as_ref(), "countersink diameter")?,
            angle: value(d.countersink_angle.as_ref()).map(f64::abs).ok_or_else(|| format!("{name}: no countersink angle"))?,
        },
        Some(other) => return Err(no(&format!("a {other}"))),
    };
    if d.is_tapped == Some(true) || d.thread.as_ref().is_some_and(|t| !t.is_null()) {
        return Err(no("a tapped hole"));
    }
    if d.other.get("_f3d_positions").and_then(|p| p.as_array()).is_some_and(|p| p.len() > 1) {
        return Err(no("a hole at several points"));
    }
    let at = d.position.map(|p| p.map(|v| v * MM)).ok_or_else(|| format!("{name}: its position was not found"))?;
    let normal = match d.hole_position_definition.as_ref().and_then(|h| h.planar_entity.as_ref()) {
        Some(Reference::Face(f)) => f.normal_at_point.or_else(|| f.geometry.as_ref().and_then(|g| g.normal)),
        _ => None,
    };
    let normal = normal.and_then(|n| {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        (len > 1e-9 && len.is_finite()).then(|| n.map(|v| v / len))
    });
    // Without the history read (the first look), the face is not known yet: the caller reads it
    // and looks again.
    let normal = normal.ok_or_else(|| format!("{name}: the hole's face was not found in the body's history"))?;
    // Into the material, against the face's outward normal, unless the hole is flipped.
    let direction = if d.is_default_direction == Some(false) { normal } else { normal.map(|v| -v) };
    let diameter = value(d.hole_diameter.as_ref()).map(|cm| cm * MM).ok_or_else(|| format!("{name}: no diameter"))?;
    let def = d.extent_definition.as_ref();
    let depth = match def.and_then(|x| x.definition_type.as_deref()) {
        Some("DistanceExtentDefinition") | None => {
            Some(value(def.and_then(|x| x.distance.as_ref())).map(|cm| cm.abs() * MM).ok_or_else(|| format!("{name}: no depth"))?)
        }
        // Up to an object: through all, kept only where it builds the file's body.
        Some("AllExtentDefinition" | "OneSideToExtentDefinition") => None,
        Some(other) => return Err(no(&format!("a hole extent {}", other.trim_end_matches("ExtentDefinition")))),
    };
    let tip = depth.and(value(d.tip_angle.as_ref())).filter(|a| *a > 1e-6 && *a < std::f64::consts::PI - 1e-6);
    let typed = |r: Option<&Reference>| match r {
        Some(Reference::Parameter(p)) => p.expression.clone(),
        _ => None,
    };
    Ok(Hole {
        name: name.to_string(),
        index,
        at,
        direction,
        diameter,
        depth,
        tip,
        seat,
        expressions: [typed(d.hole_diameter.as_ref()), typed(def.and_then(|x| x.distance.as_ref()))],
    })
}

/// A revolve, as an [`Extrude`] with its [`Turn`].
fn revolve(d: &RevolveDetail, name: &str, index: Option<i64>, dump: &Dump) -> Result<Extrude, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    if d.is_solid == Some(false) {
        return Err(no("a surface revolve"));
    }
    let profiles = d.profile.as_deref().unwrap_or(&[]);
    let mut sketch = None;
    for p in profiles {
        match p {
            Reference::Profile(r) => match r.sketch_timeline_index.flatten() {
                Some(i) if sketch.is_none_or(|s| s == i) => sketch = Some(i),
                Some(_) => return Err(no("a revolve of profiles of several sketches")),
                None => return Err(format!("{name}: its sketch was not found")),
            },
            _ => return Err(no("a revolve of a face")),
        }
    }
    let sketch = sketch.ok_or_else(|| format!("{name}: no profile"))?;
    let operation = match d.operation.as_deref() {
        Some("NewBodyFeatureOperation") | None => Operation::NewBody,
        Some("JoinFeatureOperation") => Operation::Join,
        Some("CutFeatureOperation") => Operation::Cut,
        Some("IntersectFeatureOperation") => Operation::Intersect,
        Some(other) => return Err(no(&format!("the {} operation", other.trim_end_matches("FeatureOperation")))),
    };
    let axis = match d.axis.as_ref() {
        Some(Reference::ConstructionAxis(c)) => match c.origin.clone().flatten() {
            Some(o) if matches!(o.as_str(), "X" | "Y" | "Z") => TurnAxis::Origin(o),
            _ => return Err(no("a revolve about a construction axis")),
        },
        Some(Reference::SketchEntity(r)) => {
            let (Some(at), Some(id)) = (r.sketch_timeline_index.flatten(), r.id.clone().flatten()) else {
                return Err(format!("{name}: its axis was not found"));
            };
            let (a, b) = crate::sketch::line_in_model(dump, at, &id).ok_or_else(|| no("a revolve about a curve that is not a line"))?;
            TurnAxis::Line { sketch: at, a, b }
        }
        Some(_) => return Err(no("a revolve about an edge or face")),
        None => return Err(format!("{name}: its axis was not found")),
    };
    let angle = |r: Option<&Reference>| value(r).map(f64::abs).ok_or_else(|| format!("{name}: no angle"));
    let typed = |r: Option<&Reference>| match r {
        Some(Reference::Parameter(p)) => p.expression.clone(),
        _ => None,
    };
    let def = d.extent_definition.as_ref().or(d.extent_one.as_ref()).ok_or_else(|| format!("{name}: no angle"))?;
    let (angle, expressions) = match def.definition_type.as_deref() {
        Some("TwoSidesAngleExtentDefinition") => (
            TurnAngle::Two(angle(def.angle_one.as_ref())?, angle(def.angle_two.as_ref())?),
            [typed(def.angle_one.as_ref()), typed(def.angle_two.as_ref())],
        ),
        Some("AngleExtentDefinition") | None => {
            let a = angle(def.angle.as_ref())?;
            let turn = if def.is_symmetric == Some(true) { TurnAngle::Symmetric(a) } else { TurnAngle::One(a) };
            (turn, [typed(def.angle.as_ref()), None])
        }
        Some(other) => return Err(no(&format!("a revolve extent {}", other.trim_end_matches("ExtentDefinition")))),
    };
    Ok(Extrude {
        name: name.to_string(),
        index,
        sketch,
        profiles: profiles.len(),
        operation,
        extent: Extent::One { side: Side::Distance(0.0), positive: None },
        expressions,
        turn: Some(Turn { axis, angle }),
        taper: None,
        thin: None,
        start_offset: None,
    })
}

fn fillet(d: &FilletDetail, name: &str) -> Result<Edges, String> {
    let sets = d.edge_sets.as_deref().filter(|s| !s.is_empty()).ok_or_else(|| format!("{name}: no edges"))?;
    let groups = sets
        .iter()
        .map(|set| {
            if set.edge_set_type.as_deref().is_some_and(|t| t != "ConstantRadiusFilletEdgeSet") {
                return Err(format!("{name}: a {} is not rebuilt yet", set.edge_set_type.as_deref().unwrap_or("fillet")));
            }
            let r = value(set.radius.as_ref()).ok_or_else(|| format!("{name}: no radius"))?;
            group(set, name, Size::Radius(r * MM), d.is_tangent_chain)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Edges { name: name.to_string(), index: None, fillet: true, groups })
}

fn chamfer(d: &ChamferDetail, name: &str) -> Result<Edges, String> {
    let sets = d.edge_sets.as_deref().filter(|s| !s.is_empty()).ok_or_else(|| format!("{name}: no edges"))?;
    let groups = sets
        .iter()
        .map(|set| {
            let length = |r: &Option<Reference>| value(r.as_ref()).map(|cm| cm * MM).ok_or_else(|| format!("{name}: no size"));
            let size = match d.chamfer_type.as_deref() {
                Some("TwoDistancesChamferType") => Size::TwoDistances(length(&set.distance_one)?, length(&set.distance_two)?),
                Some("DistanceAndAngleChamferType") => {
                    Size::DistanceAngle(length(&set.distance)?, value(set.angle.as_ref()).ok_or_else(|| format!("{name}: no angle"))?)
                }
                _ => Size::Distance(length(&set.distance)?),
            };
            group(set, name, size, d.is_tangent_chain)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Edges { name: name.to_string(), index: None, fillet: false, groups })
}

/// A set's edges, each a point on it as the file's history placed it.
fn group(set: &EdgeSet, name: &str, size: Size, chain: Option<bool>) -> Result<EdgeGroup, String> {
    let mut edges = Vec::new();
    let mut producer = None;
    for e in set.edges.as_deref().unwrap_or(&[]) {
        let Reference::Edge(fp) = e else { return Err(format!("{name}: an input that is not an edge is not rebuilt yet")) };
        let mid = fp.mid_point.ok_or_else(|| format!("{name}: an edge it acts on was not found in the body's history"))?;
        if mid.iter().any(|v| !v.is_finite()) {
            return Err(format!("{name}: an edge it acts on was not found in the body's history"));
        }
        if fp.f3d.as_ref().and_then(|f| f.component).is_some() {
            return Err(format!("{name}: an edge in another component is not rebuilt yet"));
        }
        producer = producer.or(fp.f3d.as_ref().and_then(|f| f.producer));
        edges.push([mid[0] * MM, mid[1] * MM, mid[2] * MM]);
    }
    if edges.is_empty() {
        return Err(format!("{name}: no edges"));
    }
    Ok(EdgeGroup { edges, producer, size, tangent_chain: set.is_tangent_chain.or(chain).unwrap_or(true), flipped: set.is_flipped.unwrap_or(false) })
}

/// What a pattern or mirror copies: features or bodies, not faces.
fn copies(inputs: Option<&[Reference]>, name: &str) -> Result<Copies, String> {
    let inputs = inputs.filter(|i| !i.is_empty()).ok_or_else(|| format!("{name}: nothing to copy"))?;
    if inputs.iter().all(|r| matches!(r, Reference::Feature(_))) {
        let features = inputs
            .iter()
            .map(|r| match r {
                Reference::Feature(f) => f.timeline_index.flatten().ok_or_else(|| format!("{name}: a feature it copies was not found")),
                _ => Err(format!("{name}: nothing to copy")),
            })
            .collect::<Result<Vec<_>, String>>()?;
        return Ok(Copies::Features(features));
    }
    if inputs.iter().all(|r| matches!(r, Reference::Body(_))) {
        let bodies = inputs
            .iter()
            .map(|r| match r {
                Reference::Body(b) => b.f3d.as_ref().and_then(|f| f.producer),
                _ => None,
            })
            .collect();
        return Ok(Copies::Bodies(bodies));
    }
    Err(format!("{name}: a pattern or mirror of faces is not rebuilt yet"))
}

/// A count parameter's value.
fn count(r: Option<&Reference>, name: &str) -> Result<u32, String> {
    let n = value(r).ok_or_else(|| format!("{name}: no quantity"))?.round();
    if (1.0..=10_000.0).contains(&n) { Ok(n as u32) } else { Err(format!("{name}: a quantity of {n}")) }
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (l.is_finite() && l > 1e-12).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

/// An origin axis's direction, or a construction axis's or straight edge's line (origin in mm).
fn line(r: Option<&Reference>) -> Option<([f64; 3], [f64; 3])> {
    let from_geometry = |g: &Geometry| -> Option<([f64; 3], [f64; 3])> {
        let (origin, direction) = match (g.origin, g.direction, g.start_point, g.end_point) {
            (Some(o), Some(d), _, _) => (o, d),
            (_, _, Some(a), Some(b)) => (a, [b[0] - a[0], b[1] - a[1], b[2] - a[2]]),
            _ => return None,
        };
        Some(([origin[0] * MM, origin[1] * MM, origin[2] * MM], unit(direction)?))
    };
    match r? {
        Reference::ConstructionAxis(c) => origin_axis(c).or_else(|| c.geometry.as_ref().and_then(from_geometry)),
        Reference::Edge(e) => e.geometry.as_ref().and_then(from_geometry),
        _ => None,
    }
}

fn origin_axis(c: &ConstructionRef) -> Option<([f64; 3], [f64; 3])> {
    let d = match c.origin.clone().flatten()?.as_str() {
        "X" => [1.0, 0.0, 0.0],
        "Y" => [0.0, 1.0, 0.0],
        "Z" => [0.0, 0.0, 1.0],
        _ => return None,
    };
    Some(([0.0; 3], d))
}

fn rectangular(d: &RectangularPatternDetail, name: &str) -> Result<Pattern, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    if d.suppressed_elements_ids.as_ref().is_some_and(|s| !s.is_empty()) {
        return Err(no("a pattern with copies left out"));
    }
    if d.is_symmetric_in_direction_one == Some(true) || d.is_symmetric_in_direction_two == Some(true) {
        return Err(no("a symmetric pattern"));
    }
    let extent = d.pattern_distance_type.as_deref() == Some("ExtentPatternDistanceType");
    let direction = |vector: Option<[f64; 3]>, entity: Option<&Reference>, quantity: Option<&Reference>, distance: Option<&Reference>| {
        let n = count(quantity, name)?;
        let along = vector.and_then(unit).or_else(|| line(entity).map(|l| l.1)).ok_or_else(|| format!("{name}: no direction"))?;
        let d = value(distance).ok_or_else(|| format!("{name}: no distance"))? * MM;
        // A distance below zero runs the other way; an extent runs from the first copy to the last.
        let along = if d < 0.0 { along.map(|v| -v) } else { along };
        let spacing = if extent && n > 1 { d.abs() / f64::from(n - 1) } else { d.abs() };
        Ok::<_, String>((along, n, spacing))
    };
    let one = direction(d.direction_one, d.direction_one_entity.as_ref(), d.quantity_one.as_ref(), d.distance_one.as_ref())?;
    let two = if d.direction_two_entity.is_some() && count(d.quantity_two.as_ref(), name).is_ok_and(|n| n > 1) {
        Some(direction(d.direction_two, d.direction_two_entity.as_ref(), d.quantity_two.as_ref(), d.distance_two.as_ref())?)
    } else {
        None
    };
    Ok(Pattern { name: name.to_string(), index: None, copies: copies(d.input_entities.as_deref(), name)?, layout: Layout::Rectangular { one, two } })
}

fn circular(d: &CircularPatternDetail, name: &str) -> Result<Pattern, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    if d.suppressed_elements_ids.as_ref().is_some_and(|s| !s.is_empty()) {
        return Err(no("a pattern with copies left out"));
    }
    if d.is_symmetric == Some(true) {
        return Err(no("a symmetric pattern"));
    }
    // The axis' line, where the decoding stored it with the pattern.
    let stored = d.other.get("_f3d_axis").and_then(|a| {
        let v = |k: &str| -> Option<[f64; 3]> {
            let a = a.get(k)?.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
        };
        Some((v("origin")?.map(|x| x * MM), unit(v("direction")?)?))
    });
    let (origin, axis) = line(d.axis.as_ref()).or(stored).ok_or_else(|| format!("{name}: no axis"))?;
    let angle = value(d.total_angle.as_ref()).unwrap_or(std::f64::consts::TAU);
    let on = match d.axis.as_ref() {
        Some(Reference::ConstructionAxis(c)) if c.origin.clone().flatten().is_none() => c.timeline_index.flatten(),
        _ => None,
    };
    let layout = Layout::Circular { origin, axis, count: count(d.quantity.as_ref(), name)?, angle, on };
    Ok(Pattern { name: name.to_string(), index: None, copies: copies(d.input_entities.as_deref(), name)?, layout })
}

fn mirror(map: &serde_json::Map<String, serde_json::Value>, name: &str) -> Result<Pattern, String> {
    let reference = |k: &str| map.get(k).and_then(|v| v.as_object()).map(|m| Reference::from_map(m.clone()));
    let inputs: Vec<Reference> = map
        .get("inputEntities")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_object()).map(|m| Reference::from_map(m.clone())).collect())
        .unwrap_or_default();
    let plane = |g: &Geometry| -> Option<([f64; 3], [f64; 3])> {
        let o = g.origin?;
        Some(([o[0] * MM, o[1] * MM, o[2] * MM], unit(g.normal?)?))
    };
    let origin_plane = |n: &str, normal: [f64; 3]| Some(([0.0; 3], normal, MirrorPlane::Origin(n.to_string())));
    let (origin, normal, on) = match reference("mirrorPlane") {
        Some(Reference::ConstructionPlane(c)) => match c.origin.clone().flatten().as_deref() {
            Some("XY") => origin_plane("XY", [0.0, 0.0, 1.0]),
            Some("XZ") => origin_plane("XZ", [0.0, 1.0, 0.0]),
            Some("YZ") => origin_plane("YZ", [1.0, 0.0, 0.0]),
            _ => c.geometry.as_ref().and_then(plane).map(|(o, n)| (o, n, MirrorPlane::Construction(c.timeline_index.flatten()))),
        },
        Some(Reference::Face(f)) => f.geometry.as_ref().and_then(plane).map(|(o, n)| {
            // A point on the face (the plane's own origin can lie outside it).
            let at = f.point_on_face.or(f.point).map_or(o, |p| [p[0] * MM, p[1] * MM, p[2] * MM]);
            (o, n, MirrorPlane::Face { at })
        }),
        _ => None,
    }
    .ok_or_else(|| format!("{name}: no mirror plane"))?;
    let combine = map.get("isCombine").and_then(|v| v.as_bool()).unwrap_or(false);
    let layout = Layout::Mirror { origin, normal, combine, on };
    Ok(Pattern { name: name.to_string(), index: None, copies: copies(Some(&inputs), name)?, layout })
}

fn moved(map: &serde_json::Map<String, serde_json::Value>, name: &str) -> Result<Move, String> {
    let inputs: Vec<Reference> = map
        .get("inputEntities")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_object()).map(|m| Reference::from_map(m.clone())).collect())
        .unwrap_or_default();
    let Copies::Bodies(bodies) = copies(Some(&inputs), name)? else {
        return Err(format!("{name}: a move of something other than bodies is not rebuilt yet"));
    };
    // The 4×4 matrix, rows of a turn and a shift (cm).
    let rows: Vec<Vec<f64>> = map
        .get("transform")
        .and_then(|v| v.as_array())
        .map(|rows| rows.iter().map(|r| r.as_array().map(|r| r.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect())
        .unwrap_or_default();
    let m = |r: usize, c: usize| rows.get(r).and_then(|row| row.get(c)).copied().filter(|v| v.is_finite());
    let at = |r: usize, c: usize| m(r, c).ok_or_else(|| format!("{name}: how it moves was not found"));
    let translate = [at(0, 3)? * MM, at(1, 3)? * MM, at(2, 3)? * MM];
    let r = [[at(0, 0)?, at(0, 1)?, at(0, 2)?], [at(1, 0)?, at(1, 1)?, at(1, 2)?], [at(2, 0)?, at(2, 1)?, at(2, 2)?]];
    let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    // Standalone crate, so cad_geom::det is out of reach; det::acos is this same call today.
    #[allow(clippy::disallowed_methods)]
    let angle = cos.acos();
    let turn = if angle < 1e-9 {
        None
    } else if std::f64::consts::PI - angle < 1e-6 {
        return Err(format!("{name}: a half-turn move is not rebuilt yet"));
    } else {
        let axis = unit([r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]]).ok_or_else(|| format!("{name}: how it turns was not found"))?;
        Some((axis, angle))
    };
    Ok(Move { name: name.to_string(), index: None, bodies, translate, turn, copy: false })
}

/// Fusion's Copy/Paste Bodies: a copy of each body where it is.
fn pasted(map: &serde_json::Map<String, serde_json::Value>, name: &str) -> Result<Move, String> {
    let inputs: Vec<Reference> = map
        .get("sourceBody")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_object()).map(|m| Reference::from_map(m.clone())).collect())
        .unwrap_or_default();
    let Copies::Bodies(bodies) = copies(Some(&inputs), name)? else {
        return Err(format!("{name}: a paste of something other than bodies is not rebuilt yet"));
    };
    if bodies.is_empty() {
        return Err(format!("{name}: the bodies it copies were not found"));
    }
    Ok(Move { name: name.to_string(), index: None, bodies, translate: [0.0; 3], turn: None, copy: true })
}

/// A parameter's value, in the file's units (cm, rad).
fn value(r: Option<&Reference>) -> Option<f64> {
    match r? {
        Reference::Parameter(p) => p.value.filter(|v| v.is_finite()),
        _ => None,
    }
}
