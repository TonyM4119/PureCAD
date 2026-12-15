// SPDX-License-Identifier: MIT
//! PureCAD's CAM phase 2, 3D finishing: Scallop and Pencil as commands, and the 3D operations'
//! toolpaths with their further settings: Steep and Shallow's overlap and scallop passes, Radial's
//! and Spiral's radii and angles, the Machining Boundary with its Tool Containment and Contact
//! Point Boundary, rest machining from previous operations or a tool's diameter, and 3D
//! Adaptive's optimal load.
//!
//! - **Boundary.** None: the box round the bodies, where the tool's center may go. Bounding Box,
//!   Silhouette (the bodies' outline seen from above) or Selection (a sketch's profiles, the
//!   largest of them): moved by the containment (the tool's radius in for Tool Inside, out for
//!   Tool Outside, none for Tool Center) and the additional offset. With Contact Point Boundary
//!   the boundary moved by the additional offset limits where the tool touches the surface,
//!   and the tool's center may go as far again as the tool reaches; the waterlines and the
//!   roughing keep the center boundary (they have no contact points).
//! - **Rest machining.** From the previous operations: the stock box swept by the toolpaths of
//!   the operations before this one in the setup; from a tool's diameter: the stock box as a
//!   ball (or bull nose, with a corner radius) of that diameter leaves it finishing the bodies.
//!   The operation is then cut down to where it takes more than the threshold off that stock
//!   (`solidcraft_cam::ops::rest3d`).
//! - **3D Adaptive's optimal load** is its stepover, the width of cut on a straight wall: the
//!   engagement angle that width makes, `acos(1 - 2 load / diameter)`.

use serde_json::Value;
use solidcraft_cam as cam;
use solidcraft_doc::cam::{CamOperation, CamOperationKind, CamSetup, Surface3dMethod};
use solidcraft_doc::cam_3d::{BoundaryMode, Containment, RestSource, Surface3dOptions};

use super::CommandSpec;
use super::cam::{Frame, Kind, operation_new};
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam::OperationParams;
use crate::{Result, Session};

const MILLING: &str = "CAM MILLING";
const OPERATION: TypedContract<OperationParams> = TypedContract::new();

/// The parameters of Scallop and Pencil.
const PARAMS: &str = "setup?: id; tool_diameter?: mm (a ball end mill); depth?: mm under the stock's top (none: to the bodies' \
     bottom); stepover?: mm (Scallop: between passes along the surface; Pencil: between its extra passes); tolerance?: mm; \
     surface3d?: {bitangency_angle?: degrees (Pencil, default 160), stepovers?: Pencil's extra passes either side, boundary?: \
     none | bounding_box | silhouette | selection, boundary_sketch?, boundary_profiles?, containment?: inside | center | outside, \
     boundary_offset?: mm, contact_point?: bool, rest?: stock | previous_operations | tool_diameter, rest_tool_diameter?: mm, \
     rest_corner_radius?: mm, rest_threshold?: mm}; and the other operations' tool, heights and passes parameters → operation: \
     id, setup: id";

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("cam.3d.scallop", "Scallop", crate::checked!("cam.3d.scallop", scallop_new))
        .at(MILLING, "3D")
        .icon("cam_scallop")
        .contract(&OPERATION)
        .params(PARAMS),
    CommandSpec::new("cam.3d.pencil", "Pencil", crate::checked!("cam.3d.pencil", pencil_new))
        .at(MILLING, "3D")
        .icon("cam_pencil")
        .contract(&OPERATION)
        .params(PARAMS),
];

fn scallop_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.scallop", Kind::Surface(Surface3dMethod::Scallop))
}

fn pencil_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.pencil", Kind::Surface(Surface3dMethod::Pencil))
}

/// A length in mm from `lo` to `hi`, checked.
fn mm(cmd: &str, what: &str, v: f64, lo: f64, hi: f64) -> Result<f64> {
    if v.is_finite() && (lo..=hi).contains(&v) { Ok(v) } else { Err(bad(cmd, format!("`{what}` must be from {lo} to {hi}"))) }
}

/// Sets a 3D operation's further settings from `surface3d` (cam.operation.edit and the new
/// operations); refuses them for other operations.
pub(super) fn apply(s: &Session, cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    let Some(p) = &r.surface3d else { return Ok(()) };
    let CamOperationKind::Surface3d { options, .. } = &mut op.kind else {
        return Err(bad(cmd, "`surface3d` is for 3D operations"));
    };
    let o: &mut Surface3dOptions = options;
    if let Some(v) = p.overlap {
        o.overlap = mm(cmd, "overlap", v, 0.0, 1000.0)?;
    }
    if let Some(v) = p.shallow_scallop {
        o.shallow_scallop = v;
    }
    if let Some(v) = p.bitangency_angle {
        o.bitangency_angle = Some(mm(cmd, "bitangency_angle", v, 90.0, 175.0)?);
    }
    if let Some(v) = p.stepovers {
        if v > 100 {
            return Err(bad(cmd, "`stepovers` must be from 0 to 100"));
        }
        o.stepovers = v;
    }
    if let Some(v) = p.inner_radius {
        o.inner_radius = mm(cmd, "inner_radius", v, 0.0, 100_000.0)?;
    }
    if let Some(v) = p.outer_radius {
        let v = mm(cmd, "outer_radius", v, 0.0, 100_000.0)?;
        o.outer_radius = (v > 0.0).then_some(v);
    }
    if let Some(v) = p.start_angle {
        o.start_angle = mm(cmd, "start_angle", v, -360.0, 360.0)?;
    }
    if let Some(v) = p.end_angle {
        let v = mm(cmd, "end_angle", v, -360.0, 720.0)?;
        o.end_angle = ((v - o.start_angle).abs() > 1e-9).then_some(v);
    }
    if let Some(o_end) = o.end_angle
        && !(o_end > o.start_angle && o_end - o.start_angle <= 360.0 + 1e-9)
    {
        return Err(bad(cmd, "the end angle must be after the start angle and at most a turn from it"));
    }
    if o.outer_radius.is_some_and(|outer| outer <= o.inner_radius) {
        return Err(bad(cmd, "the outer radius must be more than the inner radius"));
    }
    if let Some(v) = &p.rest {
        o.rest = RestSource::from_id(v).ok_or_else(|| bad(cmd, "`rest` must be stock, previous_operations or tool_diameter"))?;
    }
    if let Some(v) = p.rest_tool_diameter {
        o.rest_tool_diameter = Some(mm(cmd, "rest_tool_diameter", v, 0.05, 200.0)?);
    }
    if let Some(v) = p.rest_corner_radius {
        o.rest_corner_radius = Some(mm(cmd, "rest_corner_radius", v, 0.0, 100.0)?);
    }
    if let Some(v) = p.rest_threshold {
        o.rest_threshold = Some(mm(cmd, "rest_threshold", v, 0.0, 100.0)?);
    }
    if o.rest == RestSource::ToolDiameter && o.rest_tool_diameter.is_none() {
        return Err(bad(cmd, "rest machining from a tool's diameter needs `rest_tool_diameter`"));
    }
    if let Some(v) = &p.boundary {
        o.boundary = BoundaryMode::from_id(v).ok_or_else(|| bad(cmd, "`boundary` must be none, bounding_box, silhouette or selection"))?;
    }
    if let Some(sketch) = p.boundary_sketch {
        let setup = s
            .doc
            .cam
            .setups
            .iter()
            .find(|x| x.operations.iter().any(|q| q.id == op.id))
            .or_else(|| r.setup.and_then(|id| s.doc.cam.setup(id)))
            .or_else(|| s.doc.cam.setups.last())
            .ok_or_else(|| bad(cmd, "no setup"))?;
        o.boundary_geometry = Some(super::cam::profiles_of(s, cmd, sketch, p.boundary_profiles.as_deref(), super::cam::tool_axis(setup))?);
    }
    if o.boundary == BoundaryMode::Selection && o.boundary_geometry.is_none() {
        return Err(bad(cmd, "a selected boundary needs `boundary_sketch`"));
    }
    if let Some(v) = &p.containment {
        o.containment = Containment::from_id(v).ok_or_else(|| bad(cmd, "`containment` must be inside, center or outside"))?;
    }
    if let Some(v) = p.boundary_offset {
        o.boundary_offset = mm(cmd, "boundary_offset", v, -1000.0, 1000.0)?;
    }
    if let Some(v) = p.contact_point {
        o.contact_point = v;
    }
    Ok(())
}

/// What `cam::toolpath` has worked out for every operation.
pub(super) struct Ctx {
    pub tool: cam::Tool,
    pub cutting: cam::Cutting,
    pub heights: cam::ops::Heights,
    pub top: f64,
    pub bottom: f64,
    pub direction: cam::ops::Direction,
    pub entry: cam::ops::Entry,
    pub tolerance: f64,
}

/// Where the tool's center may go and where it may touch (see the module documentation).
struct Bounds {
    center: Option<cam::Region>,
    contact: Option<cam::Region>,
}

fn bounds(s: &Session, cmd: &str, frame: &Frame, surface: &cam::ops::Surface, o: &Surface3dOptions, c: &Ctx) -> Result<Bounds> {
    let fail = |e: cam::CamError| bad(cmd, e.to_string());
    let base = match o.boundary {
        BoundaryMode::None => return Ok(Bounds { center: None, contact: None }),
        BoundaryMode::BoundingBox => {
            let (min, max) = surface.bounds();
            cam::Region::new(cam::Contour::rectangle([min[0], min[1]], [max[0], max[1]]), Vec::new())
        }
        BoundaryMode::Silhouette => cam::ops::silhouette(surface, c.tolerance).map_err(fail)?,
        BoundaryMode::Selection => {
            let g = o.boundary_geometry.as_ref().ok_or_else(|| bad(cmd, "the selected boundary has no sketch"))?;
            super::cam::regions(s, cmd, frame, g, c.tolerance)?
                .into_iter()
                .max_by(|a, b| a.outer.area().abs().total_cmp(&b.outer.area().abs()))
                .ok_or_else(|| bad(cmd, "the selected boundary has no closed profile"))?
        }
    };
    let reach = match cam::ops::SurfaceCutter::of_tool(&c.tool) {
        Ok(cutter) => cutter.reach(),
        Err(_) => c.tool.radius(),
    };
    if o.contact_point {
        let contact = cam::ops::offset_region(&base, o.boundary_offset).map_err(fail)?;
        let center = cam::ops::offset_region(&contact, reach).map_err(fail)?;
        return Ok(Bounds { center: Some(center), contact: Some(contact) });
    }
    let by = match o.containment {
        Containment::Inside => -c.tool.radius(),
        Containment::Center => 0.0,
        Containment::Outside => c.tool.radius(),
    } + o.boundary_offset;
    Ok(Bounds { center: Some(cam::ops::offset_region(&base, by).map_err(fail)?), contact: None })
}

/// The toolpath of a 3D operation.
pub(super) fn surface_toolpath(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation, c: &Ctx) -> Result<cam::Toolpath> {
    use Surface3dMethod as M;
    let CamOperationKind::Surface3d { method, stepover, angle, slope, center, options, .. } = &op.kind else {
        return Err(bad(cmd, format!("{} is not a 3D operation", op.name)));
    };
    let fail = |e: cam::CamError| bad(cmd, format!("{}: {e}", op.name));
    let surface = super::cam_surface::surface(s, cmd, setup, frame, c.tolerance)?;
    let b = bounds(s, cmd, frame, &surface, options, c).map_err(|e| bad(cmd, format!("{}: {e}", op.name)))?;
    let (tool, cutting, heights, top, bottom, tolerance) = (&c.tool, c.cutting, c.heights, c.top, c.bottom, c.tolerance);
    let stock_to_leave = op.stock_to_leave;
    // The step down: as asked (no deeper than the flutes), else the tool's diameter roughing and
    // a tenth of it for waterlines.
    let step_down = match op.step_down {
        Some(v) => v.min(tool.flute_length),
        None if method.roughs() => tool.diameter.min(tool.flute_length),
        None => (tool.diameter / 10.0).max(0.05),
    };
    let depths = cam::ops::Depths { top, bottom, step_down };
    let raster = |max_slope: Option<f64>| cam::ops::RasterOp {
        boundary: b.center.clone(),
        angle: *angle,
        stepover: *stepover,
        max_slope,
        top,
        bottom,
        heights,
        stock_to_leave,
        cutting,
        tolerance: Some(tolerance),
        contact_boundary: b.contact.clone(),
    };
    let round = cam::ops::RoundFinishOp {
        center: *center,
        inner_radius: options.inner_radius,
        outer_radius: options.outer_radius,
        stepover: *stepover,
        max_slope: None,
        top,
        bottom,
        heights,
        stock_to_leave,
        cutting,
        tolerance: Some(tolerance),
        start_angle: options.start_angle,
        end_angle: options.end_angle,
        contact_boundary: b.contact.clone(),
        boundary: b.center.clone(),
    };
    let rough = |adaptive: Option<cam::ops::Adaptive>| cam::ops::Roughing3dOp {
        boundary: b.center.clone(),
        stepover: *stepover,
        direction: c.direction,
        depths,
        heights,
        stock_to_leave,
        cutting,
        entry: c.entry,
        adaptive,
        tolerance: Some(tolerance),
    };
    let path = match method {
        M::Pocket => cam::ops::roughing(&rough(None), &surface, tool),
        M::Adaptive => {
            // The optimal load (the stepover) as the engagement on a straight wall.
            let engagement = match stepover {
                Some(load) if *load > 0.0 => cam::ops::adaptive::engagement_of_depth(load.min(tool.diameter), tool.radius()).clamp(1.0, 179.0),
                _ => 45.0,
            };
            let rough = cam::ops::Roughing3dOp { stepover: None, ..rough(Some(cam::ops::Adaptive { max_engagement: engagement })) };
            cam::ops::roughing(&rough, &surface, tool)
        }
        M::Parallel => cam::ops::raster(&raster(*slope), &surface, tool),
        M::Horizontal => cam::ops::horizontal(&raster(None), &surface, tool),
        M::Contour => cam::ops::waterline(
            &cam::ops::WaterlineOp {
                boundary: b.center.clone(),
                depths,
                heights,
                min_slope: *slope,
                stock_to_leave,
                direction: c.direction,
                cutting,
                tolerance: Some(tolerance),
            },
            &surface,
            tool,
        ),
        M::SteepShallow => cam::ops::steep_and_shallow(
            &cam::ops::SteepShallowOp {
                boundary: b.center.clone(),
                threshold: slope.unwrap_or(45.0),
                angle: *angle,
                stepover: *stepover,
                depths,
                heights,
                stock_to_leave,
                direction: c.direction,
                cutting,
                tolerance: Some(tolerance),
                overlap: options.overlap,
                shallow_scallop: options.shallow_scallop,
                contact_boundary: b.contact.clone(),
            },
            &surface,
            tool,
        ),
        M::Radial => cam::ops::radial(&round, &surface, tool),
        M::Spiral => cam::ops::spiral(&round, &surface, tool),
        M::Scallop => cam::ops::scallop(
            &cam::ops::ScallopOp {
                boundary: b.center.clone(),
                stepover: *stepover,
                top,
                bottom,
                heights,
                stock_to_leave,
                direction: c.direction,
                cutting,
                tolerance: Some(tolerance),
                contact_boundary: b.contact.clone(),
            },
            &surface,
            tool,
        ),
        M::Pencil => cam::ops::pencil(
            &cam::ops::PencilOp {
                boundary: b.center.clone(),
                bitangency_angle: options.bitangency_angle,
                stepovers: options.stepovers,
                stepover: *stepover,
                top,
                bottom,
                heights,
                stock_to_leave,
                direction: c.direction,
                cutting,
                tolerance: Some(tolerance),
                contact_boundary: b.contact.clone(),
            },
            &surface,
            tool,
        ),
    }
    .map_err(fail)?;
    // Rest machining: only where material is left.
    let stock = match options.rest {
        RestSource::Stock => return Ok(path),
        RestSource::PreviousOperations => left_by_previous(s, cmd, setup, frame, op, tool)?,
        RestSource::ToolDiameter => {
            let diameter = options.rest_tool_diameter.ok_or_else(|| bad(cmd, format!("{}: rest machining needs a tool diameter", op.name)))?;
            let mut reference = cam::Tool::flat_end_mill(0, diameter);
            reference.flute_length = tool.flute_length.max(diameter);
            reference.length = reference.flute_length + 10.0;
            let corner = options.rest_corner_radius.unwrap_or(diameter / 2.0).min(diameter / 2.0);
            reference.shape = if corner >= diameter / 2.0 - 1e-9 {
                cam::ToolShape::BallEndMill
            } else if corner > 0.0 {
                cam::ToolShape::BullNose { corner_radius: corner }
            } else {
                cam::ToolShape::FlatEndMill
            };
            cam::ops::left_by_tool(&surface, &reference, &stock_box(frame, tool), stock_to_leave).map_err(fail)?
        }
    };
    let threshold = options.rest_threshold.unwrap_or(0.05);
    cam::ops::rest_only(&path, &stock, tool, &heights, &cutting, threshold).map_err(fail)
}

/// The setup's stock box as a height map, its nodes an eighth of the tool's diameter apart where
/// a million of them cover it.
fn stock_box(frame: &Frame, tool: &cam::Tool) -> cam::stock::HeightMap {
    let (min, max) = frame.stock;
    let finest = (tool.diameter / 8.0).max(cam::stock::MIN_STEP);
    cam::stock::HeightMap::of_box(&cam::machine::Bounds { min, max }, finest, cam::stock::MAX_NODES)
}

/// The stock as the operations before `op` in the setup leave it.
fn left_by_previous(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation, tool: &cam::Tool) -> Result<cam::stock::HeightMap> {
    // The stock is simulated with the tool upright: not yet round an operation with a tool
    // orientation of its own (3+2 indexed, `cam_multiaxis`).
    let before = setup.operations.iter().take_while(|o| o.id != op.id).filter(|o| !o.suppressed);
    if super::cam_multiaxis::is_tilted(op) || before.clone().any(super::cam_multiaxis::is_tilted) {
        return Err(bad(cmd, format!("{}: rest machining with a tool orientation of its own, or after one, is not supported yet", op.name)));
    }
    let mut map = stock_box(frame, tool);
    for before in before {
        let path = super::cam::toolpath(s, cmd, setup, frame, before)?;
        let cutter = cam::stock::Cutter::of(&before.tool.as_cam());
        let mut at: Option<[f64; 3]> = None;
        for m in &path.moves {
            if let Some(from) = at {
                map.cut_move(&cutter, from, m);
            }
            at = Some(m.to());
        }
    }
    Ok(map)
}

#[cfg(test)]
#[path = "cam_3d_tests.rs"]
mod tests;
