//! Outlines picked on the model for a CAM operation, as Fusion's contour selection picks them:
//! the loops round faces flat to the tool, edges joined into a chain (closed, or open and carried
//! on past its ends), and the silhouette of bodies seen along the tool. Each comes out in the
//! setup's work X and Y with the side the tool cuts it on.
//!
//! Every curve is read exactly: an edge flat to the tool is projected as its lines and arcs
//! (`Body::planar_edges`); only a free-form edge is followed as short lines along its exact
//! curve. Nothing here reads a display mesh.

use solidcraft_cam as cam;
use solidcraft_doc::ModelBody;
use solidcraft_doc::cam::{CamChain, CamChainKind, ChainExtension, ChainLoops, ChainSide};
use solidcraft_doc::cam_outline::{self as outline, Piece, WorkPlane};
use solidcraft_doc::construct::GeoRef;

use super::cam::{Frame, contour_in};
use crate::params::bad;
use crate::{Result, Session};

/// Most loops or pieces one chain may bring (a hostile model must not run away).
const MAX_PIECES: usize = 20_000;

/// Which side of an outline the tool cuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    Outside,
    Inside,
    /// The operation's own side (a closed chain of edges); `true`: the other way (reversed).
    Operation(bool),
    /// An open chain, already moved to the side it is cut on: the tool's centre runs on it.
    Open,
}

/// One outline picked on the model, in work X and Y.
#[derive(Clone, Debug)]
pub(crate) struct ChainLoop {
    pub contour: cam::Contour,
    pub cut: Cut,
}

/// Whether the part lies on the left of open chain `path`: probed a little to either side of
/// its first piece's middle, inside the outer loop of a face flat to the tool next to a picked
/// edge (a box's bottom face for its bottom edge). False when no such face says.
fn part_on_left(
    cmd: &str,
    picked: &[(&ModelBody, usize)],
    plane: &WorkPlane,
    frame: &Frame,
    z: [f64; 3],
    path: &cam::Contour,
    tolerance: f64,
) -> bool {
    let Some(seg) = path.segments().into_iter().next() else { return false };
    let (d, len) = {
        let d = [seg.end[0] - seg.start[0], seg.end[1] - seg.start[1]];
        let len = cam::plane::length(d[0], d[1]);
        (d, len)
    };
    if len <= 1e-9 {
        return false;
    }
    let mid = [(seg.start[0] + seg.end[0]) / 2.0, (seg.start[1] + seg.end[1]) / 2.0];
    let left = [-d[1] / len, d[0] / len];
    let eps = (tolerance * 20.0).clamp(0.05, len / 4.0);
    let probe = |k: f64| [mid[0] + left[0] * eps * k, mid[1] + left[1] * eps * k];
    for &(body, ei) in picked {
        for fi in outline::edge_faces(body, ei).into_iter().filter(|&fi| outline::flat_to(body, fi, z)) {
            let Ok(loops) = face_loops(cmd, body, fi, plane, frame, tolerance) else { continue };
            let Some((outer, _)) = loops.first() else { continue };
            match (outer.contains(probe(1.0)), outer.contains(probe(-1.0))) {
                (true, false) => return true,
                (false, true) => return false,
                _ => {}
            }
        }
    }
    false
}

/// How an open chain's path is moved off it: to its left by `offset` (negative: its right).
#[derive(Clone, Copy, Debug)]
pub(crate) struct OpenCut {
    pub offset: f64,
}

/// The work plane at the work origin: pieces projected into it have work X and Y as their
/// plane coordinates.
fn work_plane(frame: &Frame) -> WorkPlane {
    outline::work_plane(frame.origin, frame.axes[0], frame.axes[1])
}

fn pieces(cmd: &str, body: &ModelBody, plane: &WorkPlane, ids: &[usize]) -> Result<Vec<Piece>> {
    outline::edge_pieces(body, plane, ids, MAX_PIECES).map_err(|e| bad(cmd, e))
}

/// An open run as an open outline in work X and Y.
fn open_contour(plane: &WorkPlane, frame: &Frame, run: &[Piece], tolerance: f64) -> cam::Contour {
    let mut c = contour_in(plane, frame, run, tolerance);
    c.closed = false;
    if let Some((u, v)) = outline::run_end(run) {
        let w = frame.to_work(outline::at(plane, u, v));
        c.vertices.push(cam::Vertex::new(w[0], w[1], 0.0));
    }
    c
}

/// The closed loops round face `fi` of `body`: the outer one (the biggest) first.
fn face_loops(cmd: &str, body: &ModelBody, fi: usize, plane: &WorkPlane, frame: &Frame, tolerance: f64) -> Result<Vec<(cam::Contour, bool)>> {
    let ids = outline::face_edges(body, fi);
    let runs = outline::join(pieces(cmd, body, plane, &ids)?, outline::join_tolerance(body));
    let mut loops: Vec<cam::Contour> =
        runs.into_iter().filter(|(_, closed)| *closed).map(|(run, _)| contour_in(plane, frame, &run, tolerance)).collect();
    loops.sort_by(|a, b| b.area().abs().total_cmp(&a.area().abs()));
    Ok(loops.into_iter().enumerate().map(|(i, c)| (c, i == 0)).collect())
}

fn keep(loops: ChainLoops, outer: bool) -> bool {
    match loops {
        ChainLoops::All => true,
        ChainLoops::Outer => outer,
        ChainLoops::Inner => !outer,
    }
}

fn sided(side: ChainSide, outer: bool) -> Cut {
    if side.outside(outer) { Cut::Outside } else { Cut::Inside }
}

/// The outlines `chain` picks, in work X and Y. `open` says how an open chain is moved to the
/// side it is cut on.
pub(crate) fn chain_loops(s: &Session, cmd: &str, frame: &Frame, chain: &CamChain, tolerance: f64, open: OpenCut) -> Result<Vec<ChainLoop>> {
    let st = s.world_state()?;
    let plane = work_plane(frame);
    let z = frame.axes[2];
    let mut out = Vec::new();
    match &chain.kind {
        CamChainKind::FaceContours { faces, same_plane, loops, side } => {
            let mut picked: Vec<(&ModelBody, usize)> = Vec::new();
            for g in faces {
                let (body, fi) = solidcraft_doc::construct::face_index_in(&st, g).map_err(|e| bad(cmd, e.to_string()))?;
                if !outline::flat_to(body, fi, z) {
                    return Err(bad(cmd, format!("a picked face of `{}` is not flat to the tool axis", body.name)));
                }
                picked.push((body, fi));
            }
            if *same_plane {
                // Every other flat face of the same bodies at the same height.
                let level = |body: &ModelBody, fi: usize| outline::face_level(body, fi, frame.origin, z);
                let mut more = Vec::new();
                for &(body, fi) in &picked {
                    let Some(h) = level(body, fi) else { continue };
                    let reach = outline::join_tolerance(body).max(1e-4);
                    for other in 0..body.body.face_count() {
                        let seen = |list: &[(&ModelBody, usize)]| list.iter().any(|(b, f)| b.name == body.name && *f == other);
                        if !seen(&picked)
                            && !seen(&more)
                            && outline::flat_to(body, other, z)
                            && level(body, other).is_some_and(|o| (o - h).abs() <= reach)
                        {
                            more.push((body, other));
                        }
                    }
                }
                picked.extend(more);
            }
            for (body, fi) in picked {
                for (contour, outer) in face_loops(cmd, body, fi, &plane, frame, tolerance)? {
                    if keep(*loops, outer) {
                        out.push(ChainLoop { contour, cut: sided(*side, outer) });
                    }
                }
            }
        }
        CamChainKind::Chain { edges, open: is_open, reverse, extension, start_extension, end_extension } => {
            let mut picked: Vec<(&ModelBody, usize)> = Vec::new();
            for g in edges {
                let (body, ei) = edge_ref(&st, cmd, g)?;
                picked.push((body, ei));
            }
            let Some(&(body, first)) = picked.first() else { return Err(bad(cmd, "a chain needs at least one edge")) };
            if picked.iter().any(|(b, _)| b.name != body.name) {
                return Err(bad(cmd, "the edges of one chain must be on one body"));
            }
            let ids: Vec<usize> = picked.iter().map(|(_, e)| *e).collect();
            let tol = outline::join_tolerance(body);
            let mut runs = outline::join(pieces(cmd, body, &plane, &ids)?, tol);
            if !*is_open {
                let closed = runs.len() == 1 && runs[0].1;
                if !closed {
                    // One edge picked (or a few): the loop of a flat face that runs through them.
                    let mut found = None;
                    let mid = outline::first_mid(&pieces(cmd, body, &plane, &[first])?);
                    for fi in outline::edge_faces(body, first).into_iter().filter(|&fi| outline::flat_to(body, fi, z)) {
                        let face_runs = outline::join(pieces(cmd, body, &plane, &outline::face_edges(body, fi))?, tol);
                        // The loop holding the picked edge's middle.
                        if let Some(run) = face_runs
                            .into_iter()
                            .filter(|(_, c)| *c)
                            .find(|(run, _)| mid.is_some_and(|m| outline::passes_near(run, m, tol * 10.0 + 1e-6)))
                        {
                            found = Some(run);
                            break;
                        }
                    }
                    runs = vec![found.ok_or_else(|| {
                        bad(cmd, "the picked edges make no closed loop and bound no face flat to the tool: pick more edges, or make the chain open")
                    })?];
                }
                let (run, _) = &runs[0];
                out.push(ChainLoop { contour: contour_in(&plane, frame, run, tolerance), cut: Cut::Operation(*reverse) });
            } else {
                let [(run, closed)] = runs.as_slice() else {
                    return Err(bad(cmd, "the picked edges don't join end to end into one chain"));
                };
                if *closed {
                    return Err(bad(cmd, "the picked edges close into a loop: make the chain closed"));
                }
                let mut path = open_contour(&plane, frame, run, tolerance);
                // As Fusion's: the part on the chain's right, so Left compensation (climbing)
                // cuts outside it and its arrow points the way Fusion's does.
                if part_on_left(cmd, &picked, &plane, frame, z, &path, tolerance) {
                    path = path.reversed();
                }
                if *reverse {
                    path = path.reversed();
                }
                let path = merged_lines(extend(frame, &path, *extension, *start_extension, *end_extension));
                let moved = path.offset_open(open.offset).ok_or_else(|| bad(cmd, "the open chain is too tight for the tool on its side"))?;
                out.push(ChainLoop { contour: moved, cut: Cut::Open });
            }
        }
        CamChainKind::Silhouette { bodies, loops, side, tolerance: own } => {
            let tolerance = tolerance.min(own.max(1e-4));
            let chosen: Vec<&ModelBody> =
                st.bodies.iter().filter(|b| !b.body.is_mesh()).filter(|b| bodies.is_empty() || bodies.contains(&b.name)).collect();
            if chosen.is_empty() {
                return Err(bad(cmd, "the silhouette has no solid body to outline"));
            }
            // Every face flat to the tool, as its outer loop and holes.
            let mut faces: Vec<(cam::Contour, Vec<cam::Contour>)> = Vec::new();
            for body in chosen {
                for fi in (0..body.body.face_count()).filter(|&fi| outline::flat_to(body, fi, z)) {
                    let mut l = face_loops(cmd, body, fi, &plane, frame, tolerance)?.into_iter();
                    if let Some((outer, _)) = l.next() {
                        faces.push((outer, l.map(|(c, _)| c).collect()));
                    }
                    if faces.len() > MAX_PIECES {
                        return Err(bad(cmd, "the silhouette has too many faces"));
                    }
                }
            }
            let covered = |p: [f64; 2]| faces.iter().any(|(o, holes)| o.contains(p) && !holes.iter().any(|h| h.contains(p)));
            let outers: Vec<cam::Contour> = faces.iter().map(|(o, _)| o.clone()).collect();
            for c in cam::geom::union(&outers) {
                let outer = c.is_ccw();
                if keep(*loops, outer) {
                    out.push(ChainLoop { contour: c, cut: sided(*side, outer) });
                }
            }
            // A face's hole no other face covers goes right through.
            if keep(*loops, false) {
                for (_, holes) in &faces {
                    for h in holes {
                        if h.inner_point().is_some_and(|p| !covered(p)) && !out.iter().any(|l| same_loop(&l.contour, h)) {
                            out.push(ChainLoop { contour: h.oriented(false), cut: sided(*side, false) });
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err(bad(
            cmd,
            format!("{}: no outline to cut (check the loops it keeps)", if chain.name.is_empty() { "a chain" } else { &chain.name }),
        ));
    }
    Ok(out)
}

/// Whether two closed outlines enclose the same area in the same place.
fn same_loop(a: &cam::Contour, b: &cam::Contour) -> bool {
    (a.area().abs() - b.area().abs()).abs() <= 1e-6 * a.area().abs().max(1.0) && a.inner_point().is_some_and(|p| b.contains(p) || a.contains(p))
}

fn edge_ref<'a>(st: &'a solidcraft_doc::ModelState, cmd: &str, g: &GeoRef) -> Result<(&'a ModelBody, usize)> {
    solidcraft_doc::construct::edge_index_in(st, g).map_err(|e| bad(cmd, e.to_string()))
}

/// An open chain carried on past its ends: along its ends (tangent), along them to the stock's
/// side and then the extension past it (closest boundary), or along the nearer work axis
/// (parallel).
/// `path` with each vertex between two straight pieces that run on in one line left out, so an
/// extension carried on along the chain is one move with it, as Fusion writes it.
fn merged_lines(mut path: cam::Contour) -> cam::Contour {
    let mut i = 1;
    while i + 1 < path.vertices.len() {
        let (a, m, b) = (path.vertices[i - 1], path.vertices[i], path.vertices[i + 1]);
        let (u, v) = ([m.x - a.x, m.y - a.y], [b.x - m.x, b.y - m.y]);
        let (lu, lv) = (cam::plane::length(u[0], u[1]), cam::plane::length(v[0], v[1]));
        let straight = a.bulge.abs() < 1e-12 && m.bulge.abs() < 1e-12;
        let on = lu > 1e-12 && lv > 1e-12 && (u[0] * v[1] - u[1] * v[0]).abs() <= 1e-9 * lu * lv && u[0] * v[0] + u[1] * v[1] > 0.0;
        if straight && on {
            path.vertices.remove(i);
        } else {
            i += 1;
        }
    }
    path
}

fn extend(frame: &Frame, path: &cam::Contour, how: ChainExtension, start: f64, end: f64) -> cam::Contour {
    let Some((ds, de)) = path.end_directions() else { return path.clone() };
    let first = path.vertices.first().map(cam::Vertex::pos).unwrap_or_default();
    let last = path.vertices.last().map(cam::Vertex::pos).unwrap_or_default();
    let (lo, hi) = (frame.stock.0, frame.stock.1);
    // How far from `p` along `d` the stock's side is (0 when outside it already).
    let to_side = |p: [f64; 2], d: [f64; 2]| -> f64 {
        let mut t = f64::INFINITY;
        for k in 0..2 {
            if d[k] > 1e-12 {
                t = t.min((hi[k] - p[k]) / d[k]);
            } else if d[k] < -1e-12 {
                t = t.min((lo[k] - p[k]) / d[k]);
            }
        }
        if t.is_finite() { t.max(0.0) } else { 0.0 }
    };
    let axis = |d: [f64; 2]| if d[0].abs() >= d[1].abs() { [d[0].signum(), 0.0] } else { [0.0, d[1].signum()] };
    match how {
        ChainExtension::Tangent => path.extended((start, ds), (end, de)),
        ChainExtension::Parallel => path.extended((start, axis(ds)), (end, axis(de))),
        ChainExtension::ClosestBoundary => path.extended((to_side(first, ds) + start, ds), (to_side(last, de) + end, de)),
    }
}

/// The closed outlines among `loops` grouped into regions to clear: an outline inside an even
/// number of others bounds a region, and the outlines just inside it are its islands.
pub(crate) fn regions_of(loops: &[ChainLoop]) -> Vec<cam::Region> {
    let closed: Vec<&cam::Contour> = loops.iter().map(|l| &l.contour).filter(|c| c.closed).collect();
    let inside = |i: usize, j: usize| {
        i != j && closed[i].inner_point().is_some_and(|p| closed[j].contains(p)) && closed[j].area().abs() > closed[i].area().abs()
    };
    let depth: Vec<usize> = (0..closed.len()).map(|i| (0..closed.len()).filter(|&j| inside(i, j)).count()).collect();
    let mut out = Vec::new();
    for i in (0..closed.len()).filter(|&i| depth[i].is_multiple_of(2)) {
        let islands = (0..closed.len()).filter(|&k| depth[k] == depth[i] + 1 && inside(k, i)).map(|k| closed[k].oriented(false)).collect();
        out.push(cam::Region::new(closed[i].oriented(true), islands));
    }
    out
}
