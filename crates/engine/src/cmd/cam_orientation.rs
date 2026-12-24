//! An operation's own tool orientation (Fusion's Tool Orientation group on an operation's
//! Geometry tab): its work axes and origin apart from the setup's, for 3+2 machining from one
//! setup. The toolpath is made in the operation's frame, then given back in the setup's work
//! coordinates, so the checks, the simulation and the setup's other operations read it as any
//! other. A tool axis tilted off the setup's Z cannot be written by the 3-axis posts yet (the
//! multi-axis output is its own work); turning X or moving the origin can.
// PureCAD: CAM keeps the platform's maths, as crates/cam does (see its lib.rs).
#![allow(clippy::disallowed_methods)]

use solidcraft_cam as cam;
use solidcraft_doc::cam::{
    CamOperation, CamSetup, CamToolOrientation, Orientation, OriginOn, StockPoint, ToolOrientationMode, ToolOriginMode, Wcs, WcsMode,
};

use super::cam::Frame;
use crate::params::bad;
use crate::schema::cam::ToolOrientationParams;
use crate::{Result, Session};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether the parameter is `{}`: the setup's axes and origin again.
fn is_empty(r: &ToolOrientationParams) -> bool {
    r.enabled.is_none()
        && r.orientation.is_none()
        && r.first.is_none()
        && r.flip_first.is_none()
        && r.second.is_none()
        && r.flip_second.is_none()
        && r.placement.is_none()
        && r.origin.is_none()
        && r.box_point.is_none()
        && r.origin_pick.is_none()
        && r.z.is_none()
        && r.x.is_none()
}

/// Sets `op`'s tool orientation from the command's `tool_orientation`.
pub(super) fn apply(s: &Session, cmd: &str, op: &mut CamOperation, r: &ToolOrientationParams) -> Result<()> {
    if r.enabled == Some(false) || is_empty(r) {
        op.tool_orientation = None;
        return Ok(());
    }
    let t = op.tool_orientation.get_or_insert_with(Default::default);
    fill(s, cmd, t, r)?;
    // The setup's axes and origin: nothing of its own to keep.
    if t.orientation == ToolOrientationMode::Setup && t.origin == ToolOriginMode::Setup {
        op.tool_orientation = None;
    }
    Ok(())
}

/// The tool axis (model directions) an operation made with these parameters cuts along: its
/// sketch must be square to it.
pub(super) fn creation_axis(s: &Session, cmd: &str, setup: &CamSetup, r: &ToolOrientationParams, setup_axis: [f64; 3]) -> Result<[f64; 3]> {
    if r.enabled == Some(false) || is_empty(r) || setup.turning.is_some() || setup.cutting.is_some() {
        return Ok(setup_axis);
    }
    let mut t = CamToolOrientation::default();
    fill(s, cmd, &mut t, r)?;
    match (t.orientation, &t.axes) {
        (ToolOrientationMode::Setup, _) => Ok(setup_axis),
        (ToolOrientationMode::Axes, Some(wf)) => {
            let f3 = wf.checked().map_err(|e| bad(cmd, format!("`tool_orientation`: {e}")))?;
            let base = super::cam::frame(s, cmd, setup)?;
            Ok(f3.placed_in(base.axes, base.origin).0[2])
        }
        _ => Ok(super::cam::frame(s, cmd, &turned_setup(setup, &t))?.axes[2]),
    }
}

/// `own` placed in `base`: its origin and axes in `base`'s work coordinates, as the posts and
/// the rotary axes read an operation's tool orientation.
pub(super) fn relative(base: &Frame, own: &Frame) -> cam::frame::Frame3 {
    cam::frame::Frame3 { origin: base.to_work(own.origin), axes: std::array::from_fn(|k| std::array::from_fn(|j| dot(own.axes[k], base.axes[j]))) }
}

/// The parameters into `t`.
fn fill(s: &Session, cmd: &str, t: &mut CamToolOrientation, r: &ToolOrientationParams) -> Result<()> {
    // Axes as numbers (3+2 machining's explicit frame), the origin then a point.
    if let Some(z) = &r.z {
        let mut m = serde_json::Map::new();
        m.insert("z".into(), z.clone());
        if let Some(x) = &r.x {
            m.insert("x".into(), x.clone());
        }
        if let Some(o) = r.origin.as_ref().filter(|o| !o.is_string()) {
            m.insert("origin".into(), o.clone());
        }
        t.orientation = ToolOrientationMode::Axes;
        t.axes = super::cam_multiaxis::tool_orientation(cmd, &serde_json::Value::Object(m))?;
        t.origin = ToolOriginMode::Setup;
        return Ok(());
    }
    if r.x.is_some() {
        return Err(bad(cmd, "`tool_orientation.x` needs `tool_orientation.z`"));
    }
    if let Some(id) = &r.orientation {
        t.orientation = ToolOrientationMode::from_id(id)
            .ok_or_else(|| bad(cmd, "`tool_orientation.orientation` must be setup, model, z_x, z_y, x_y or coordinate_system"))?;
    }
    if let Some(v) = &r.first {
        t.first = super::cam::axis_pick(s, cmd, "tool_orientation.first", v)?;
    }
    if let Some(v) = &r.second {
        t.second = super::cam::axis_pick(s, cmd, "tool_orientation.second", v)?;
    }
    if let Some(v) = r.flip_first {
        t.flip_first = v;
    }
    if let Some(v) = r.flip_second {
        t.flip_second = v;
    }
    if let Some(path) = &r.placement {
        if path.len() > 64 {
            return Err(bad(cmd, "`tool_orientation.placement` is too deep"));
        }
        t.placement = path.clone();
    }
    if t.orientation != ToolOrientationMode::Axes {
        t.axes = None;
    }
    if let Some(v) = &r.origin {
        let id = v.as_str().ok_or_else(|| bad(cmd, "`tool_orientation.origin` is a point only with `tool_orientation.z`"))?;
        t.origin = ToolOriginMode::from_id(id)
            .ok_or_else(|| bad(cmd, "`tool_orientation.origin` must be setup, model_origin, point, stock_box or model_box"))?;
    }
    if let Some(id) = &r.box_point {
        t.box_point = StockPoint::from_id(id).ok_or_else(|| bad(cmd, format!("`tool_orientation.box_point`: no point {id}")))?;
    }
    if let Some(v) = &r.origin_pick {
        t.origin_pick = if v.as_object().is_some_and(serde_json::Map::is_empty) {
            None
        } else {
            let st = s.world_state()?;
            Some(super::construct::geo_in(s, Some(v), cmd, "tool_orientation.origin_pick", &st)?)
        };
    }
    if t.origin == ToolOriginMode::Point && t.origin_pick.is_none() {
        return Err(bad(cmd, "`tool_orientation.origin` is point: give `tool_orientation.origin_pick`"));
    }
    if t.orientation == ToolOrientationMode::Axes && t.axes.is_none() {
        return Err(bad(cmd, "`tool_orientation.orientation` axes: give `tool_orientation.z`"));
    }
    Ok(())
}

/// The setup an operation with its own orientation is made in: the setup's, with the
/// operation's axes.
fn turned_setup(setup: &CamSetup, t: &CamToolOrientation) -> CamSetup {
    let mut out = setup.clone();
    match t.orientation.wcs() {
        None => {}
        Some(WcsMode::Model) => {
            out.wcs = None;
            out.orientation = Orientation::default();
        }
        Some(mode) => {
            out.wcs = Some(Wcs {
                mode,
                first: t.first.clone(),
                flip_first: t.flip_first,
                second: t.second.clone(),
                flip_second: t.flip_second,
                placement: t.placement.clone(),
            });
        }
    }
    // Placed below; the design's origin needs no pick.
    out.origin_on = OriginOn::ModelOrigin;
    out
}

/// The frame moved to a new origin (model mm), its boxes with it.
fn rebase(f: &mut Frame, origin: [f64; 3]) {
    let d = f.to_work(origin);
    let shift = |p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| p[k] - d[k]) };
    f.stock = (shift(f.stock.0), shift(f.stock.1));
    f.model = (shift(f.model.0), shift(f.model.1));
    for (_, b) in &mut f.fixtures {
        *b = (shift(b.0), shift(b.1));
    }
    if let Some(r) = &mut f.round {
        let (i, j) = super::cam::Round::across(r.axis);
        r.centre = [r.centre[0] - d[i], r.centre[1] - d[j]];
    }
    f.origin = origin;
}

fn same_axes(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> bool {
    (0..3).all(|k| dot(a[k], b[k]) > 1.0 - 1e-9)
}

/// The frame an operation's toolpath is made in, and the setup it is made with: the setup's
/// own when the operation keeps the setup's axes and origin.
pub(super) fn op_frame(s: &Session, cmd: &str, setup: &CamSetup, base: &Frame, op: &CamOperation) -> Result<Option<(CamSetup, Frame)>> {
    let Some(t) = op.tool_orientation.as_ref() else { return Ok(None) };
    if setup.turning.is_some() || setup.cutting.is_some() {
        return Ok(None);
    }
    // Axes given as numbers: placed in the setup's frame (`cam_multiaxis`).
    if t.orientation == ToolOrientationMode::Axes {
        let Some(wf) = &t.axes else { return Ok(None) };
        return Ok(super::cam_multiaxis::axes_frame(s, cmd, setup, base, op, wf)?.map(|f| (setup.clone(), f)));
    }
    let turned = turned_setup(setup, t);
    let mut f = super::cam::frame(s, cmd, &turned)?;
    // The stock is the setup's, seen along the operation's axes.
    let (lo, hi) = base.stock;
    let mut slo = [f64::INFINITY; 3];
    let mut shi = [f64::NEG_INFINITY; 3];
    for c in 0..8 {
        let w = f.to_work(base.to_world([
            if c & 1 == 0 { lo[0] } else { hi[0] },
            if c & 2 == 0 { lo[1] } else { hi[1] },
            if c & 4 == 0 { lo[2] } else { hi[2] },
        ]));
        for k in 0..3 {
            slo[k] = slo[k].min(w[k]);
            shi[k] = shi[k].max(w[k]);
        }
    }
    f.stock = (slo, shi);
    // A bar keeps its round shape only along the setup's own axes.
    f.round = None;
    if same_axes(&f.axes, &base.axes) {
        let d = base.to_work(f.origin);
        f.round = base.round.map(|r| {
            let (i, j) = super::cam::Round::across(r.axis);
            super::cam::Round { centre: [r.centre[0] - d[i], r.centre[1] - d[j]], ..r }
        });
    }
    let origin = match t.origin {
        ToolOriginMode::Setup => base.origin,
        ToolOriginMode::ModelOrigin => [0.0; 3],
        ToolOriginMode::Point => match &t.origin_pick {
            Some(g) => super::cam::picked_origin(s, cmd, g)?,
            None => return Err(bad(cmd, format!("{}: the tool orientation's origin point is not picked", op.name))),
        },
        ToolOriginMode::StockBox => f.to_world(t.box_point.on(f.stock.0, f.stock.1)),
        ToolOriginMode::ModelBox => f.to_world(t.box_point.on(f.model.0, f.model.1)),
    };
    rebase(&mut f, origin);
    Ok(Some((turned, f)))
}

/// Whether the operation's tool axis is off the setup's Z: a 3+2 operation, which a 3-axis
/// program cannot cut.
pub(super) fn tilted(base: &Frame, f: &Frame) -> bool {
    dot(base.axes[2], f.axes[2]) < 1.0 - 1e-9
}

/// A toolpath made in `from` given in `to`'s work coordinates. Along the same Z the arcs and
/// drilling cycles stay as they are; a tilted tool's arcs become lines (within `tolerance`) and
/// its cycles are left to the moves they stand for.
pub(super) fn into_frame(from: &Frame, to: &Frame, path: cam::Toolpath, tolerance: f64) -> cam::Toolpath {
    let map = |p: [f64; 3]| to.to_work(from.to_world(p));
    if !tilted(to, from) {
        let dz = map([0.0; 3])[2];
        let moves = path
            .moves
            .iter()
            .map(|m| match *m {
                cam::Move::Rapid { to } => cam::Move::Rapid { to: map(to) },
                cam::Move::Line { to, feed } => cam::Move::Line { to: map(to), feed },
                cam::Move::Arc { to, center, ccw, feed } => {
                    let c = map([center[0], center[1], 0.0]);
                    cam::Move::Arc { to: map(to), center: [c[0], c[1]], ccw, feed }
                }
            })
            .collect();
        let cycles = path
            .cycles
            .into_iter()
            .map(|mut c| {
                c.holes = c
                    .holes
                    .iter()
                    .map(|h| {
                        let p = map([h[0], h[1], 0.0]);
                        [p[0], p[1]]
                    })
                    .collect();
                c.clearance += dz;
                c.retract += dz;
                c.bottom += dz;
                c
            })
            .collect();
        return cam::Toolpath { moves, cycles, dwells: path.dwells, links: path.links };
    }
    let mut moves = Vec::with_capacity(path.moves.len());
    let mut links = Vec::new();
    let mut last = Vec::with_capacity(path.moves.len());
    let linked: std::collections::BTreeSet<usize> = path.links.iter().copied().collect();
    let mut at = path.moves.first().map_or([0.0; 3], cam::Move::to);
    for (i, m) in path.moves.iter().enumerate() {
        let start = moves.len();
        match *m {
            cam::Move::Rapid { to } => moves.push(cam::Move::Rapid { to: map(to) }),
            cam::Move::Line { to, feed } => moves.push(cam::Move::Line { to: map(to), feed }),
            cam::Move::Arc { feed, .. } => {
                for p in cam::toolpath::move_points(at, m, tolerance.max(1e-4)) {
                    moves.push(cam::Move::Line { to: map(p), feed });
                }
            }
        }
        if linked.contains(&i) {
            links.extend(start..moves.len());
        }
        last.push(moves.len().saturating_sub(1));
        at = m.to();
    }
    let dwells = path.dwells.iter().filter_map(|d| last.get(d.after).map(|&after| cam::toolpath::Dwell { after, seconds: d.seconds })).collect();
    cam::Toolpath { moves, cycles: Vec::new(), dwells, links }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(axes: [[f64; 3]; 3], origin: [f64; 3]) -> Frame {
        Frame { axes, origin, stock: ([0.0; 3], [10.0; 3]), model: ([0.0; 3], [10.0; 3]), round: None, fixtures: Vec::new() }
    }

    const MODEL: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    #[test]
    fn a_moved_origin_moves_the_path_and_keeps_its_arcs() {
        let setup = frame(MODEL, [0.0; 3]);
        let op = frame(MODEL, [5.0, 0.0, -2.0]);
        let path = cam::Toolpath {
            moves: vec![cam::Move::Rapid { to: [0.0, 0.0, 5.0] }, cam::Move::Arc { to: [2.0, 0.0, 0.0], center: [1.0, 0.0], ccw: true, feed: 100.0 }],
            ..Default::default()
        };
        let out = into_frame(&op, &setup, path, 0.01);
        assert_eq!(out.moves[0], cam::Move::Rapid { to: [5.0, 0.0, 3.0] });
        assert_eq!(out.moves[1], cam::Move::Arc { to: [7.0, 0.0, -2.0], center: [6.0, 0.0], ccw: true, feed: 100.0 });
        assert!(!tilted(&setup, &op));
    }

    #[test]
    fn a_tool_tilted_to_a_side_cuts_along_the_setup_s_x() {
        // The operation's tool comes from +X: its work Z along the model's X.
        let setup = frame(MODEL, [0.0; 3]);
        let op = frame([[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], [10.0, 0.0, 0.0]);
        assert!(tilted(&setup, &op));
        let path = cam::Toolpath {
            moves: vec![
                cam::Move::Rapid { to: [0.0, 0.0, 5.0] },
                cam::Move::Line { to: [0.0, 0.0, -1.0], feed: 50.0 },
                cam::Move::Arc { to: [2.0, 0.0, -1.0], center: [1.0, 0.0], ccw: true, feed: 100.0 },
            ],
            links: vec![1],
            dwells: vec![cam::toolpath::Dwell { after: 2, seconds: 1.0 }],
            ..Default::default()
        };
        let out = into_frame(&op, &setup, path, 0.01);
        // Five above the side at X 10, then one into it.
        assert_eq!(out.moves[0], cam::Move::Rapid { to: [15.0, 0.0, 0.0] });
        assert_eq!(out.moves[1], cam::Move::Line { to: [9.0, 0.0, 0.0], feed: 50.0 });
        // The half circle is lines now, ending at Y 2 on the side.
        assert!(out.moves.len() > 4);
        assert!(out.moves.iter().all(|m| !matches!(m, cam::Move::Arc { .. })));
        let end = out.moves.last().map(cam::Move::to).unwrap_or_default();
        assert!((end[0] - 9.0).abs() < 1e-9 && (end[1] - 2.0).abs() < 1e-9 && end[2].abs() < 1e-9);
        assert_eq!(out.links, [1]);
        assert_eq!(out.dwells[0].after, out.moves.len() - 1);
    }

    #[test]
    fn a_new_origin_moves_the_boxes() {
        let mut f = frame(MODEL, [0.0; 3]);
        rebase(&mut f, [10.0, 10.0, 10.0]);
        assert_eq!(f.stock, ([-10.0; 3], [0.0; 3]));
        assert_eq!(f.origin, [10.0; 3]);
    }
}
