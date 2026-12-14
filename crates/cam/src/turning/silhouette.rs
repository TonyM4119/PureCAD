//! The part's turning profile from its exact section (PureCAD, CAM phase 3).
//!
//! The model is cut by a plane through the spindle axis; each face of revolution gives lines and
//! arcs there ([`SectionPiece`], in the lathe's `[x, z]`, x the signed distance from the axis
//! across the plane). This module keeps the half with `x >= 0`, closes it along the axis where it
//! meets it, chains the pieces into the section's outline and reads the outline as the lathe sees
//! it ([`TurnPart`]): the outside from the face towards the chuck, the bore from the face inwards.
//!
//! Nothing here is sampled: lines stay lines and arcs keep their centres, so the profile the
//! toolpaths follow is the model's own.
//!
//! The grooves ([`grooves`]) are where a tool cutting towards the chuck cannot follow the outside:
//! where the profile's envelope bridges a dip.

use super::profile::{PV, envelope, piece_at, pieces};
use super::{PXZ, TurnPart};
use crate::CamError;

/// How close two ends must be to join (mm).
const JOIN: f64 = 1e-5;
/// Pieces shorter than this are dropped (mm).
const SHORT: f64 = 1e-7;
/// Pieces the section may hold, and loops it may make.
const MAX_PIECES: usize = 5_000;

/// A piece of the section in the lathe's plane, `[x, z]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SectionPiece {
    Line {
        a: PXZ,
        b: PXZ,
    },
    /// An arc about `centre` from `a` to `b`, counter-clockwise as drawn with Z right and X up
    /// when `ccw`.
    Arc {
        centre: PXZ,
        a: PXZ,
        b: PXZ,
        ccw: bool,
    },
    /// A whole circle.
    Circle {
        centre: PXZ,
        radius: f64,
    },
}

/// One piece once cut to the half plane: its ends and, for an arc, its signed sweep.
#[derive(Clone, Copy, Debug)]
struct Edge {
    a: PXZ,
    b: PXZ,
    /// 0 for a line; positive counter-clockwise.
    sweep: f64,
}

fn dist(a: PXZ, b: PXZ) -> f64 {
    f64::hypot(a[0] - b[0], a[1] - b[1])
}

/// The angle of `p` about `c`: from +Z towards +X.
fn angle_of(p: PXZ, c: PXZ) -> f64 {
    f64::atan2(p[0] - c[0], p[1] - c[1])
}

fn on_circle(c: PXZ, r: f64, phi: f64) -> PXZ {
    [c[0] + r * phi.sin(), c[1] + r * phi.cos()]
}

/// The sweep from angle `a0` to `a1`, in `(0, 2π]` counter-clockwise or `[-2π, 0)` clockwise.
fn sweep_between(a0: f64, a1: f64, ccw: bool) -> f64 {
    use std::f64::consts::TAU;
    let mut d = (a1 - a0).rem_euclid(TAU);
    if d < 1e-12 {
        d = TAU;
    }
    if ccw { d } else { d - TAU }
}

/// The arc's parts on the half with `x >= 0`.
fn clip_arc(c: PXZ, r: f64, a0: f64, sweep: f64, out: &mut Vec<Edge>) {
    use std::f64::consts::TAU;
    // The angles where the circle crosses the axis (x = 0): sin(phi) = -cx / r.
    let mut cuts: Vec<f64> = Vec::new();
    let s = -c[0] / r;
    if s.abs() < 1.0 {
        let base = s.asin();
        for phi in [base, std::f64::consts::PI - base] {
            // Its place along the sweep, as a fraction.
            let mut d = (phi - a0).rem_euclid(TAU);
            if sweep < 0.0 {
                d = -((a0 - phi).rem_euclid(TAU));
            }
            let t = d / sweep;
            if t > 1e-9 && t < 1.0 - 1e-9 {
                cuts.push(t);
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    let mut ts = vec![0.0];
    ts.extend(cuts);
    ts.push(1.0);
    for w in ts.windows(2) {
        let (t0, t1) = (w[0], w[1]);
        let mid = on_circle(c, r, a0 + sweep * 0.5 * (t0 + t1));
        if mid[0] < 0.0 {
            continue;
        }
        let mut a = on_circle(c, r, a0 + sweep * t0);
        let mut b = on_circle(c, r, a0 + sweep * t1);
        // Ends on the axis exactly on it.
        for p in [&mut a, &mut b] {
            if p[0].abs() < JOIN {
                p[0] = 0.0;
            }
        }
        if dist(a, b) > SHORT || (sweep * (t1 - t0)).abs() > 1e-6 {
            out.push(Edge { a, b, sweep: sweep * (t1 - t0) });
        }
    }
}

/// The section's pieces on the half with `x >= 0`.
fn half(pieces: &[SectionPiece]) -> Vec<Edge> {
    let mut out = Vec::new();
    for p in pieces {
        match *p {
            SectionPiece::Line { a, b } => {
                let (mut a, mut b) = (a, b);
                if a[0] < 0.0 && b[0] < 0.0 {
                    continue;
                }
                if a[0] < 0.0 || b[0] < 0.0 {
                    let t = a[0] / (a[0] - b[0]);
                    let cross = [0.0, a[1] + t * (b[1] - a[1])];
                    if a[0] < 0.0 {
                        a = cross;
                    } else {
                        b = cross;
                    }
                }
                for q in [&mut a, &mut b] {
                    if q[0].abs() < JOIN {
                        q[0] = 0.0;
                    }
                }
                if dist(a, b) > SHORT {
                    out.push(Edge { a, b, sweep: 0.0 });
                }
            }
            SectionPiece::Arc { centre, a, b, ccw } => {
                let r = dist(a, centre);
                if !(r > SHORT) {
                    continue;
                }
                let a0 = angle_of(a, centre);
                let sweep = sweep_between(a0, angle_of(b, centre), ccw);
                clip_arc(centre, r, a0, sweep, &mut out);
            }
            SectionPiece::Circle { centre, radius } => {
                if radius > SHORT {
                    clip_arc(centre, radius, 0.0, std::f64::consts::TAU, &mut out);
                }
            }
        }
    }
    out
}

/// The edges without repeats: two faces that meet along a seam in the cutting plane both give
/// the seam's piece.
fn distinct(edges: Vec<Edge>) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::with_capacity(edges.len());
    for e in edges {
        let same = out.iter().any(|o| {
            (dist(o.a, e.a) < JOIN && dist(o.b, e.b) < JOIN && (o.sweep - e.sweep).abs() < 1e-9)
                || (dist(o.a, e.b) < JOIN && dist(o.b, e.a) < JOIN && (o.sweep + e.sweep).abs() < 1e-9)
        });
        if !same {
            out.push(e);
        }
    }
    out
}

fn finite(p: PXZ) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

/// A closed outline of the half section: its vertices with the bulge of the piece to the next.
type Outline = Vec<PV>;

/// The signed area of an outline (positive counter-clockwise as drawn with Z right, X up).
fn area(outline: &[PV]) -> f64 {
    let n = outline.len();
    let mut total = 0.0;
    for i in 0..n {
        let (v, w) = (outline[i].pos(), outline[(i + 1) % n].pos());
        // The chord's share (u = z, v = x), then the arc's segment beyond the chord.
        total += 0.5 * (v[1] * w[0] - w[1] * v[0]);
        let bulge = outline[i].bulge;
        if bulge.abs() > 1e-12 {
            let sweep = 4.0 * bulge.atan();
            let chord = dist(v, w);
            let r = chord / (2.0 * (0.5 * sweep).sin().abs());
            total += 0.5 * r * r * (sweep - sweep.sin());
        }
    }
    total
}

/// Joins the half section's pieces into closed outlines, closing them along the axis.
fn outlines(mut edges: Vec<Edge>) -> Result<Vec<Outline>, CamError> {
    // The axis closes the outline between the points where it meets it, in pairs along Z.
    let mut on_axis: Vec<f64> = Vec::new();
    for e in &edges {
        for p in [e.a, e.b] {
            if p[0] == 0.0 && !on_axis.iter().any(|z| (z - p[1]).abs() < JOIN) {
                on_axis.push(p[1]);
            }
        }
    }
    on_axis.sort_by(f64::total_cmp);
    // A point where the outline only touches the axis (a cone's tip) is met twice: by the piece
    // in and the piece out; a point where the section crosses the axis is met once.
    let met = |z: f64| edges.iter().flat_map(|e| [e.a, e.b]).filter(|p| p[0] == 0.0 && (p[1] - z).abs() < JOIN).count();
    let open: Vec<f64> = on_axis.into_iter().filter(|&z| met(z) % 2 == 1).collect();
    for pair in open.chunks(2) {
        if let [z0, z1] = *pair {
            edges.push(Edge { a: [0.0, z0], b: [0.0, z1], sweep: 0.0 });
        }
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let first = edges[start];
        let mut outline = vec![PV::arc(first.a[0], first.a[1], (first.sweep / 4.0).tan())];
        let mut at = first.b;
        let mut closed = dist(at, first.a) < JOIN;
        let mut guard = 0;
        while !closed {
            guard += 1;
            if guard > MAX_PIECES {
                return Err(CamError::new("The section through the spindle axis does not close."));
            }
            // The next piece from here, either way round.
            let next = (0..edges.len()).find(|&k| !used[k] && (dist(edges[k].a, at) < JOIN || dist(edges[k].b, at) < JOIN));
            let Some(k) = next else {
                return Err(CamError::new("The section through the spindle axis is open: the model is not a closed solid there."));
            };
            used[k] = true;
            let e = edges[k];
            let (a, b, sweep) = if dist(e.a, at) < JOIN { (e.a, e.b, e.sweep) } else { (e.b, e.a, -e.sweep) };
            outline.push(PV::arc(a[0], a[1], (sweep / 4.0).tan()));
            at = b;
            closed = dist(at, first.a) < JOIN;
        }
        if outline.len() >= 2 || outline.first().is_some_and(|v| v.bulge != 0.0) {
            out.push(outline);
        }
    }
    Ok(out)
}

/// The bulge of the piece from `v` with its direction turned round.
fn reversed(chain: &[PV]) -> Vec<PV> {
    let n = chain.len();
    (0..n)
        .map(|i| {
            let v = chain[n - 1 - i];
            let bulge = if i + 1 < n { -chain[n - 2 - i].bulge } else { 0.0 };
            PV::arc(v.x, v.z, bulge)
        })
        .collect()
}

/// The part's profile from its section through the spindle axis, `[x, z]` in work coordinates.
/// `stock_radius`, `stock_inner_radius` and `stock_face` are the stock's (see [`TurnPart`]).
///
/// The outline of the largest region on the `x >= 0` half is read from its frontmost point
/// nearest the axis: forwards to the back for the outside, backwards into the bore for the inside
/// (empty when the part is solid at its face).
pub fn part_from_section(pieces: &[SectionPiece], stock_radius: f64, stock_inner_radius: f64, stock_face: f64) -> Result<TurnPart, CamError> {
    if pieces.len() > MAX_PIECES {
        return Err(CamError::new("The section through the spindle axis has too many pieces."));
    }
    let ok = pieces.iter().all(|p| match *p {
        SectionPiece::Line { a, b } => finite(a) && finite(b),
        SectionPiece::Arc { centre, a, b, .. } => finite(centre) && finite(a) && finite(b),
        SectionPiece::Circle { centre, radius } => finite(centre) && radius.is_finite(),
    });
    if !ok {
        return Err(CamError::new("The section through the spindle axis has a point that is not a number."));
    }
    let loops = outlines(distinct(half(pieces)))?;
    let mut sized: Vec<(f64, Outline)> = loops.into_iter().map(|o| (area(&o), o)).collect();
    sized.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let Some((signed, outline)) = sized.first().cloned() else {
        return Err(CamError::new("The model has no faces of revolution about the spindle axis."));
    };
    if signed.abs() < 1e-9 {
        return Err(CamError::new("The model's section through the spindle axis has no area."));
    }
    if sized.get(1).is_some_and(|(a, _)| a.abs() > 1e-6 * signed.abs()) {
        return Err(CamError::new("The model is in more than one piece along the spindle axis: turn one part per setup."));
    }
    // Counter-clockwise, the outline runs along the outside from the face to the back.
    let outline = if signed > 0.0 { outline } else { reversed_loop(&outline) };
    let n = outline.len();
    let z_max = outline.iter().map(|v| v.z).fold(f64::NEG_INFINITY, f64::max);
    let z_min = outline.iter().map(|v| v.z).fold(f64::INFINITY, f64::min);
    let start = (0..n).filter(|&i| outline[i].z >= z_max - JOIN).min_by(|&i, &j| outline[i].x.total_cmp(&outline[j].x)).unwrap_or(0);
    let mut outside = vec![outline[start]];
    let mut i = start;
    for _ in 0..n {
        i = (i + 1) % n;
        let v = outline[i];
        let last = v.z <= z_min + JOIN;
        outside.push(if last { PV::new(v.x, v.z) } else { v });
        if last {
            break;
        }
    }
    let mut inside = Vec::new();
    if outline[start].x > JOIN {
        // Backwards from the face's inner corner, into the bore.
        let mut back = vec![outline[start]];
        let mut i = start;
        for _ in 0..n {
            i = (i + n - 1) % n;
            let v = outline[i];
            back.push(v);
            if v.x <= JOIN || v.z <= z_min + JOIN {
                break;
            }
        }
        // `back` holds each vertex with the bulge of the piece after it going forwards; read
        // backwards, a vertex's piece is the one before it, turned round.
        inside = back
            .iter()
            .enumerate()
            .map(|(k, v)| {
                let bulge = back.get(k + 1).map_or(0.0, |w| -w.bulge);
                PV::arc(v.x, v.z, bulge)
            })
            .collect();
    }
    let part = TurnPart { outside, inside, stock_radius, stock_inner_radius, stock_face };
    part.validate().map_err(CamError::new)?;
    Ok(part)
}

/// The outline turned round, as a closed loop.
fn reversed_loop(outline: &[PV]) -> Outline {
    let mut closed = outline.to_vec();
    if let Some(first) = outline.first() {
        closed.push(*first);
    }
    let mut r = reversed(&closed);
    r.pop();
    r
}

/// The part's widest radius and the Z its outside spans, `(radius, front, back)`.
pub fn part_extent(part: &TurnPart) -> (f64, f64, f64) {
    let widest = pieces(&part.outside).iter().map(|p| p.a[0].max(p.b[0])).fold(0.0, f64::max);
    (widest, part.face_z(), part.back_z())
}

/// The grooves of a side of the part: the Z ranges, `(towards the face, towards the chuck)`,
/// where a tool cutting towards the chuck cannot follow the profile, in order from the face.
pub fn grooves(chain: &[PV], inside: bool) -> Vec<(f64, f64)> {
    let filled = envelope(chain, inside);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for p in pieces(&filled) {
        // A level piece of the envelope may bridge dips: look between the profile's own corners.
        if (p.a[0] - p.b[0]).abs() > 1e-9 || p.center.is_some() {
            continue;
        }
        let (hi, lo) = (p.a[1].max(p.b[1]), p.a[1].min(p.b[1]));
        let mut zs: Vec<f64> = chain.iter().map(|v| v.z).filter(|z| *z < hi - 1e-9 && *z > lo + 1e-9).collect();
        zs.push(hi);
        zs.push(lo);
        zs.sort_by(|a, b| b.total_cmp(a));
        zs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        for w in zs.windows(2) {
            let mid = 0.5 * (w[0] + w[1]);
            let Some(r) = radius_at(chain, mid, inside) else { continue };
            let dip = if inside { r - p.a[0] } else { p.a[0] - r };
            if dip > 1e-6 {
                match out.last_mut() {
                    Some(last) if (last.1 - w[0]).abs() < 1e-9 => last.1 = w[1],
                    _ => out.push((w[0], w[1])),
                }
            }
        }
    }
    out
}

/// The radius of a chain at `z`: its largest there outside, its smallest in the bore (`inside`);
/// none where it does not reach.
pub fn radius_at(chain: &[PV], z: f64, inside: bool) -> Option<f64> {
    let found = pieces(chain).iter().filter_map(|p| piece_at(p, 1, z)).map(|q| q[0]).collect::<Vec<_>>();
    if inside { found.into_iter().reduce(f64::min) } else { found.into_iter().reduce(f64::max) }
}
