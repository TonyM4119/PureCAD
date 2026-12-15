//! PureCAD: the bodies' surfaces as CAM's 3D operations and stock comparison cut against them.
//!
//! The one place CAM decides with a mesh, as Fusion's 3D operations do: each model body of the
//! setup meshed within the operation's tolerance and put in work coordinates. The drop-cutter on
//! it ([`cam::ops::Surface`]) is exact for the triangles, so the toolpath is within the tolerance
//! of the true surface. Listed with its reason in `xtask/src/mesh_decisions.rs`.

use solidcraft_cam as cam;
use solidcraft_doc::cam::CamSetup;

use super::cam::Frame;
use crate::params::bad;
use crate::{Result, Session};

/// The most triangles a setup's surface may have.
const MAX_TRIANGLES: usize = 4_000_000;

/// The setup's model bodies (not the stock body or the fixtures), meshed within `tolerance` (mm),
/// in work coordinates.
pub(super) fn model_mesh(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, tolerance: f64) -> Result<cam::collision::TriMesh> {
    let st = s.world_state()?;
    let wf = cad_geom::cam_holes::WorkFrame { origin: frame.origin, axes: frame.axes };
    // The mesh stands off the surface by at most half the tolerance; the path's own points take
    // the other half.
    let chord = (tolerance / 2.0).clamp(0.001, 1.0);
    let stock_body = if setup.stock.mode.from_body() { setup.stock.body.as_str() } else { "" };
    let mut mesh = cam::collision::TriMesh::default();
    let mut count = 0usize;
    for body in &st.bodies {
        let is_stock = !stock_body.is_empty() && body.name == stock_body;
        let in_model = !is_stock
            && !setup.fixtures.contains(&body.name)
            && if setup.bodies.is_empty() { s.body_visible(&body.name) } else { setup.bodies.contains(&body.name) };
        if !in_model {
            continue;
        }
        let made = body.body.mesh(&solidcraft_kernel::MeshTolerance::chord(chord)).map_err(|e| bad(cmd, format!("{}: {e}", body.name)))?;
        count += made.triangle_count();
        if count > MAX_TRIANGLES {
            return Err(bad(cmd, "the model is too detailed for this tolerance: a larger tolerance makes fewer triangles"));
        }
        mesh.append(cad_geom::cam_holes::work_points(&wf, &made.positions), made.triangle_indices());
    }
    if count == 0 {
        return Err(bad(cmd, "the setup has no model body to machine in 3D"));
    }
    Ok(mesh)
}

/// The surface a 3D operation's tool is dropped on.
pub(super) fn surface(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, tolerance: f64) -> Result<cam::ops::Surface> {
    let mesh = model_mesh(s, cmd, setup, frame, tolerance)?;
    cam::ops::Surface::new(&mesh).map_err(|e| bad(cmd, e.to_string()))
}
