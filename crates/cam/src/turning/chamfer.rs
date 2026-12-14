//! Turning Chamfer (PureCAD, CAM phase 3): a chamfer cut on a square corner of the profile where
//! the face (or a shoulder) meets a diameter, outside or at the mouth of the bore, by a turning
//! tool or a boring bar in one pass along the chamfer's line.
//!
//! The corner is a vertex of the profile with a level piece (the face, constant Z) on the face's
//! side and a piece of constant radius on the other. The chamfer runs from `width` along the face
//! to `width` along the diameter, at `angle` to the axis (45 degrees: as wide as deep). The nose's
//! centre runs along the line offset by the nose radius away from the material; the controlled
//! point is the imaginary tip, as in the other turning operations.

use serde::{Deserialize, Serialize};

use super::ops::TurnSide;
use super::profile::PV;
use super::tool::{TurningTool, TurningToolKind};
use super::{PXZ, TurnMove, TurnPart, TurnPath};
use crate::CamError;

/// A chamfer on a corner of the outside or the bore.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChamferOp {
    pub side: TurnSide,
    /// The Z of the corner; none: the corner at the part's face.
    #[serde(default)]
    pub corner_z: Option<f64>,
    /// How far the chamfer reaches along the face (radius, mm).
    pub width: f64,
    /// Its angle from the spindle axis (degrees, more than 0 and less than 90; 45 by default).
    #[serde(default = "forty_five")]
    pub angle: f64,
    pub clearance: f64,
    /// mm/rev.
    pub feed: f64,
}

fn forty_five() -> f64 {
    45.0
}

fn err(text: &str) -> CamError {
    CamError::new(text)
}

/// The square corner of `chain` at `corner_z` (none: the first one from the face): where a level
/// piece towards the face meets a piece of constant radius towards the chuck. Its `[x, z]`.
pub fn chamfer_corner(chain: &[PV], corner_z: Option<f64>) -> Option<PXZ> {
    let mut best: Option<(f64, PXZ)> = None;
    for w in chain.windows(3) {
        let (a, v, b) = (w[0], w[1], w[2]);
        let (pa, pv, pb) = (a.pos(), v.pos(), b.pos());
        let level = a.bulge.abs() < 1e-12 && (pa[1] - pv[1]).abs() < 1e-9 && (pa[0] - pv[0]).abs() > 1e-9;
        let along = v.bulge.abs() < 1e-12 && (pb[0] - pv[0]).abs() < 1e-9 && pb[1] < pv[1] - 1e-9;
        if !(level && along) {
            continue;
        }
        let Some(z) = corner_z else {
            return Some(v.pos());
        };
        let d = (pv[1] - z).abs();
        if best.is_none_or(|(e, _)| d < e) {
            best = Some((d, v.pos()));
        }
    }
    best.filter(|(d, _)| *d < 1e-3).map(|(_, p)| p)
}

/// The chamfer's toolpath.
pub fn chamfer(part: &TurnPart, op: &ChamferOp, tool: &TurningTool) -> Result<TurnPath, CamError> {
    part.validate().map_err(CamError::new)?;
    let inside = op.side == TurnSide::Inside;
    match tool.kind {
        TurningToolKind::Turning if !inside => {}
        TurningToolKind::Boring { .. } if inside => {}
        _ => {
            return Err(err(if inside { "A chamfer in the bore needs a boring bar." } else { "An outside chamfer needs a turning tool." }));
        }
    }
    let ok = |v: f64| v.is_finite() && v > 0.0;
    if !(ok(op.width) && ok(op.clearance) && ok(op.feed)) {
        return Err(err("Turning Chamfer needs a width, a clearance and a feed above zero."));
    }
    if !(op.angle.is_finite() && op.angle > 0.5 && op.angle < 89.5) {
        return Err(err("The chamfer's angle must be between 0 and 90 degrees."));
    }
    let chain = if inside { &part.inside } else { &part.outside };
    // The corner where the face side meets the diameter; for the bore the chain starts on the
    // face, so its first vertex is the corner when the bore runs straight in.
    let corner = if inside {
        match chain.as_slice() {
            [v, w, ..]
                if op.corner_z.is_none_or(|z| (z - v.pos()[1]).abs() < 1e-3)
                    && (w.pos()[0] - v.pos()[0]).abs() < 1e-9
                    && w.pos()[1] < v.pos()[1]
                    && v.bulge.abs() < 1e-12 =>
            {
                Some(v.pos())
            }
            _ => chamfer_corner(chain, op.corner_z),
        }
    } else {
        chamfer_corner(chain, op.corner_z)
    };
    let Some([xc, zc]) = corner else {
        return Err(err("Turning Chamfer needs a square corner of the profile there."));
    };
    // How far it reaches along the diameter, from its angle to the axis.
    let depth_z = op.width / op.angle.to_radians().tan();
    // s: the side away from the material across the axis (+1 outside, -1 in the bore).
    let s = if inside { -1.0 } else { 1.0 };
    let a = [xc - s * op.width, zc];
    let b = [xc, zc - depth_z];
    if !inside && a[0] < -1e-9 {
        return Err(err("The chamfer is wider than the corner's radius."));
    }
    // The unit normal away from the material and the line's direction from a to b.
    let len = f64::hypot(b[0] - a[0], b[1] - a[1]);
    let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let normal = [s * dir[1].abs(), dir[0].abs()];
    // The nose's centre on the offset line, then the imaginary tip: for an outside tool the
    // centre is a nose radius above and towards the face of the tip, for a bar below and towards
    // the face.
    let r = tool.nose_radius;
    let tip = |p: PXZ| [p[0] + r * normal[0] - s * r, p[1] + r * normal[1] - r];
    let e = op.clearance;
    let start = tip([a[0] - dir[0] * e, a[1] - dir[1] * e]);
    let end = tip([b[0] + dir[0] * e, b[1] + dir[1] * e]);
    let front = part.stock_face.max(part.face_z()) + op.clearance;
    let away = if inside { part.stock_inner_radius.min(start[0]) - op.clearance } else { part.stock_radius.max(end[0]) + op.clearance };
    let away = if inside { away.max(0.0) } else { away };
    let moves = vec![
        TurnMove::Rapid { to: [if inside { away } else { start[0] }, front] },
        TurnMove::Rapid { to: [start[0], front.max(start[1])] },
        TurnMove::Rapid { to: start },
        TurnMove::Line { to: end, feed: op.feed },
        TurnMove::Rapid { to: [away, end[1]] },
        TurnMove::Rapid { to: [away, front] },
    ];
    Ok(TurnPath { moves, cycle: None })
}
