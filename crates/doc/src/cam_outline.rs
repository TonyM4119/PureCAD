//! A body's edges read as flat outlines for CAM's contour selection: edges projected into the
//! work plane as their exact lines and arcs, and pieces joined end to end into runs. The engine
//! groups these into the chains an operation cuts (`cmd/cam_chains.rs`).
//!
//! Every curve is read exactly: an edge flat to the plane is projected as its lines and arcs
//! (`Body::planar_edges`); only a free-form edge is followed as short lines along its exact
//! curve. Nothing here reads a display mesh.

use solidcraft_geom::{Seg2Geom, Vec2Geom};
use solidcraft_kernel::api::{Plane, Seg2, Vec2, Vec3};

use crate::ModelBody;

/// The plane outlines are read in: work X and Y at the work origin.
pub type WorkPlane = Plane;

/// A piece of an outline in a [`WorkPlane`].
pub type Piece = Seg2;

/// The plane at `origin` with axes `x` and `y` (unit, square to each other).
pub fn work_plane(origin: [f64; 3], x: [f64; 3], y: [f64; 3]) -> WorkPlane {
    let v = |a: [f64; 3]| Vec3::new(a[0], a[1], a[2]);
    Plane { origin: v(origin), x: v(x), y: v(y) }
}

/// The point of `plane` at `(u, v)`, in model coordinates.
pub fn at(plane: &WorkPlane, u: f64, v: f64) -> [f64; 3] {
    let p = plane.origin + plane.x * u + plane.y * v;
    [p.x, p.y, p.z]
}

/// The record edges of `body` that bound face `fi`.
pub fn face_edges(body: &ModelBody, fi: usize) -> Vec<usize> {
    body.body.edge_faces_and_points().iter().enumerate().filter(|(_, (faces, _))| faces.contains(&(fi as u32))).map(|(i, _)| i).collect()
}

/// The edges of the closed chain one picked edge stands for, as a closed chain is picked from
/// one edge: the loop round a face flat to `z` that holds edge `ei`, else the edges level with
/// it joined end to end. Edge `ei` comes first; empty when they don't close into one loop (a
/// dead end, a fork, or an edge not level across `z`).
pub fn closed_chain(body: &ModelBody, ei: usize, z: [f64; 3]) -> Vec<usize> {
    let all = body.body.edge_faces_and_points();
    let Some((faces, points)) = all.get(ei) else { return Vec::new() };
    let tol = join_tolerance(body) * 10.0;
    let level = |p: &Vec3| p.x * z[0] + p.y * z[1] + p.z * z[2];
    let Some(at) = points.first().map(level) else { return Vec::new() };
    let level_with = |i: usize| all.get(i).is_some_and(|(_, pts)| !pts.is_empty() && pts.iter().all(|p| (level(p) - at).abs() <= tol));
    if !level_with(ei) {
        return Vec::new();
    }
    let mut pools: Vec<Vec<usize>> = faces.iter().map(|&f| f as usize).filter(|&f| flat_to(body, f, z)).map(|f| face_edges(body, f)).collect();
    pools.push((0..all.len()).filter(|&i| level_with(i)).collect());
    pools.into_iter().find_map(|pool| walk_loop(&all, ei, &pool, tol)).unwrap_or_default()
}

/// From edge `start`, the edges of `pool` joined end to end until they come back to its start:
/// none at a dead end or a fork.
fn walk_loop(all: &[(Vec<u32>, Vec<Vec3>)], start: usize, pool: &[usize], tol: f64) -> Option<Vec<usize>> {
    let ends = |i: usize| all.get(i).and_then(|(_, p)| Some((*p.first()?, *p.last()?)));
    let near = |a: Vec3, b: Vec3| {
        let d = [a.x - b.x, a.y - b.y, a.z - b.z];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= tol * tol
    };
    let (first, mut end) = ends(start)?;
    let mut chain = vec![start];
    if near(first, end) {
        return Some(chain);
    }
    while chain.len() <= pool.len() {
        let next: Vec<(usize, Vec3)> = pool
            .iter()
            .filter(|i| !chain.contains(i))
            .filter_map(|&i| {
                let (a, b) = ends(i)?;
                if near(a, end) {
                    Some((i, b))
                } else if near(b, end) {
                    Some((i, a))
                } else {
                    None
                }
            })
            .collect();
        let [(i, far)] = next.as_slice() else { return None };
        chain.push(*i);
        end = *far;
        if near(end, first) {
            return Some(chain);
        }
    }
    None
}

/// The faces edge `ei` of `body` bounds.
pub fn edge_faces(body: &ModelBody, ei: usize) -> Vec<usize> {
    body.body.edge_faces_and_points().get(ei).map(|(f, _)| f.iter().map(|&f| f as usize).collect()).unwrap_or_default()
}

/// The height along `z` (from `origin`) of a point on face `fi`, read off one of its edges.
pub fn face_level(body: &ModelBody, fi: usize, origin: [f64; 3], z: [f64; 3]) -> Option<f64> {
    let all = body.body.edge_faces_and_points();
    let p = all.iter().find(|(f, _)| f.contains(&(fi as u32))).and_then(|(_, p)| p.first())?;
    Some((p.x - origin[0]) * z[0] + (p.y - origin[1]) * z[1] + (p.z - origin[2]) * z[2])
}

/// Whether face `fi` of `body` is flat and square to `z`.
pub fn flat_to(body: &ModelBody, fi: usize, z: [f64; 3]) -> bool {
    matches!(body.body.face_plane_normal(fi), Ok(Some(n)) if (n.value[0] * z[0] + n.value[1] * z[1] + n.value[2] * z[2]).abs() > 1.0 - 1e-9)
}

/// Edges `ids` of `body` as pieces in `plane`: lines and arcs where the edge is one, otherwise
/// straight pieces along its exact points. `Err` names the first edge not flat to the plane.
pub fn edge_pieces(body: &ModelBody, plane: &WorkPlane, ids: &[usize], max: usize) -> Result<Vec<Piece>, String> {
    let all = body.body.edge_faces_and_points();
    let mut out = Vec::new();
    for (id, read) in ids.iter().zip(body.body.planar_edges(plane, ids)) {
        let Some(found) = read else {
            return Err(format!("an edge of `{}` is not flat to the tool axis: pick edges the tool looks straight down on", body.name));
        };
        for piece in found {
            match piece {
                crate::kernel::PlanarPiece::Seg(seg) => out.push(seg),
                crate::kernel::PlanarPiece::Spline(_) => out.extend(along(plane, all.get(*id).map(|(_, p)| p.as_slice()).unwrap_or_default())),
            }
        }
        if out.len() > max {
            return Err("the picked outline has too many pieces".into());
        }
    }
    Ok(out)
}

/// Straight pieces through `points` in `plane`'s coordinates.
fn along(plane: &WorkPlane, points: &[Vec3]) -> Vec<Piece> {
    let uv = |p: &Vec3| {
        let d = *p - plane.origin;
        Vec2::new(
            solidcraft_cam::plane::dot3([d.x, d.y, d.z], [plane.x.x, plane.x.y, plane.x.z]),
            solidcraft_cam::plane::dot3([d.x, d.y, d.z], [plane.y.x, plane.y.y, plane.y.z]),
        )
    };
    points.windows(2).map(|w| Seg2::Line { a: uv(&w[0]), b: uv(&w[1]) }).filter(|s| s.start().dist(s.end()) > 1e-12).collect()
}

/// Pieces joined end to end into runs, each with whether it closes on itself. A piece is turned
/// round where that joins it.
pub fn join(mut segs: Vec<Piece>, tol: f64) -> Vec<(Vec<Piece>, bool)> {
    let mut runs = Vec::new();
    while let Some(first) = segs.pop() {
        let mut run = std::collections::VecDeque::from([first]);
        while let (Some(head), Some(tail)) = (run.front().map(Seg2Geom::start), run.back().map(Seg2Geom::end)) {
            if run.len() > 1 && head.dist(tail) <= tol {
                break;
            }
            if let Some(i) = segs.iter().position(|s| s.start().dist(tail) <= tol || s.end().dist(tail) <= tol) {
                let s = segs.swap_remove(i);
                run.push_back(if s.start().dist(tail) <= tol { s } else { s.reversed() });
                continue;
            }
            match segs.iter().position(|s| s.end().dist(head) <= tol || s.start().dist(head) <= tol) {
                Some(i) => {
                    let s = segs.swap_remove(i);
                    run.push_front(if s.end().dist(head) <= tol { s } else { s.reversed() });
                }
                None => break,
            }
        }
        let run: Vec<Piece> = run.into();
        let closed = match (run.first(), run.last()) {
            (Some(a), Some(b)) => a.start().dist(b.end()) <= tol && (run.len() > 1 || a.start().dist(a.mid()) > tol),
            _ => false,
        };
        runs.push((run, closed));
    }
    runs
}

/// How near two piece ends must be to join, for a body of this size.
pub fn join_tolerance(body: &ModelBody) -> f64 {
    (body.body.size() * 1e-6).max(1e-6).max(body.body.planar_edges_tolerance() * 10.0)
}

/// Whether the closed run passes within `reach` of `p`.
pub fn passes_near(run: &[Piece], p: Vec2, reach: f64) -> bool {
    run.iter().any(|seg| seg.point_at(seg.closest_param(p)).dist(p) <= reach)
}

/// The middle of the first piece of `pieces`.
pub fn first_mid(pieces: &[Piece]) -> Option<Vec2> {
    pieces.first().map(Seg2Geom::mid)
}

/// The end of the last piece of `run`.
pub fn run_end(run: &[Piece]) -> Option<(f64, f64)> {
    run.last().map(|s| {
        let e = s.end();
        (e.x, e.y)
    })
}
