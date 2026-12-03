//! A Fusion design's extrusions, as the design's timeline holds them (Mitcad's decoding of the
//! design streams): the sketch each extrudes, how many of its profiles, the operation and the
//! extent, in millimetres.
//!
//! The decoding names the sketch of the selected profiles and how many there are, not which
//! ones: the caller finds them by building each choice and comparing with the file's bodies.

use mitcad_f3d::design::ir::{Definition, Detail, Dump, ExtrudeDetail, Reference};

/// Millimetres in one of the file's units (cm).
const MM: f64 = 10.0;

/// An extrusion of the design.
#[derive(Clone, Debug, PartialEq)]
pub struct Extrude {
    pub name: String,
    /// The timeline place of the sketch whose profiles it extrudes.
    pub sketch: i64,
    /// How many of that sketch's profiles it extrudes.
    pub profiles: usize,
    pub operation: Operation,
    pub extent: Extent,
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

/// A side's distance (mm), or through all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Distance(f64),
    ThroughAll,
}

/// The design's extrusions, in timeline order, leaving out those rolled back or suppressed.
/// An error for anything else that makes or changes a body, and for an extrusion PureCAD does
/// not rebuild (tapered, thin, to an object, from an offset).
pub fn extrudes(dump: &Dump) -> Result<Vec<Extrude>, String> {
    let items = dump.timeline.as_ref().and_then(|t| t.items.as_deref()).unwrap_or(&[]);
    let mut out = Vec::new();
    for item in items.iter().filter(|i| i.is_rolled_back != Some(true) && i.is_suppressed != Some(true)) {
        let name = item.name.clone().flatten().unwrap_or_else(|| "Extrude".into());
        match &item.detail {
            Some(Detail::Extrude(d)) => out.push(extrude(d, &name)?),
            Some(
                Detail::Sketch(_)
                | Detail::ConstructionPlane(_)
                | Detail::ConstructionAxis(_)
                | Detail::ConstructionPoint(_)
                | Detail::JointOrigin(_),
            ) => {}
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
    if out.is_empty() {
        return Err("the design has no extrusion to rebuild".into());
    }
    Ok(out)
}

fn extrude(d: &ExtrudeDetail, name: &str) -> Result<Extrude, String> {
    let no = |what: &str| format!("{name}: {what} is not rebuilt yet");
    if d.is_thin_extrude == Some(true) {
        return Err(no("a thin extrusion"));
    }
    if d.is_solid == Some(false) {
        return Err(no("a surface extrusion"));
    }
    for taper in [&d.taper_angle_one, &d.taper_angle_two] {
        if value(taper.as_ref()).is_some_and(|a| a.abs() > 1e-12) {
            return Err(no("a tapered extrusion"));
        }
    }
    if let Some(start) = &d.start_extent
        && start.definition_type.as_deref().is_some_and(|t| t != "ProfilePlaneStartDefinition")
    {
        return Err(no("an extrusion that starts off its sketch plane"));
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
    Ok(Extrude { name: name.to_string(), sketch, profiles: profiles.len(), operation, extent })
}

/// A parameter's value, in the file's units (cm, rad).
fn value(r: Option<&Reference>) -> Option<f64> {
    match r? {
        Reference::Parameter(p) => p.value.filter(|v| v.is_finite()),
        _ => None,
    }
}
