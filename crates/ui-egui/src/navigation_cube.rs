//! Original, code-drawn navigation cube. Flat faces share invisible picking regions.
use super::navigator_controls::{arrows, control, home, navigate};
use super::*;
use crate::icons::navigation::{Facet, paint_cube};
use cad_geom::det::DetMath;
use solidcraft_engine::geom::Ring;

use super::navigator_controls::DESIGN_SIZE;
const HALF: f64 = 40.0;
// Corner squares lie on the six flat faces, preserving a sharp cube silhouette.
// The remaining regions belong to the face, including the middle of each edge.
const INSET: f64 = 0.68;

fn camera(app: &SolveApp) -> Camera {
    let mut cam = app.cam;
    if !crate::render_workspace::active(app) {
        cam.fov = app.view_fov();
    }
    cam
}

fn inverse_focal_length(cam: &Camera) -> f64 {
    // The field of view spans the whole navigator, including the margin around its cube.
    let half_height = f64::from(DESIGN_SIZE) / (2.0 * HALF);
    if cam.fov.is_finite() { (cam.fov.clamp(0.0, std::f64::consts::FRAC_PI_2) * 0.5).det_tan() / half_height } else { 0.0 }
}

fn project(cam: &Camera, v: Vec3, scale: f64) -> egui::Vec2 {
    let (r, u, b) = cam.basis();
    let v = cam.from_frame(v);
    // A unit cube has its own camera, independent of model size and zoom. Place its eye
    // one unit beyond the focal distance: the front face keeps its size beside the arrows.
    // At the maximum 90-degree field of view the eye is still outside the cube's sphere,
    // so every vertex stays in front of it. Zero fov gives the original parallel projection.
    let denominator = 1.0 + inverse_focal_length(cam) * (1.0 - v.dot(b));
    vec2((v.dot(r) * scale / denominator) as f32, -(v.dot(u) * scale / denominator) as f32)
}

/// Local projected axes at a label's centre; a direction alone has no perspective position.
fn project_direction(cam: &Camera, at: Vec3, direction: Vec3) -> egui::Vec2 {
    let (r, u, b) = cam.basis();
    let inverse_focal = inverse_focal_length(cam);
    let direction = cam.from_frame(direction);
    let denominator = 1.0 + inverse_focal * (1.0 - cam.from_frame(at).dot(b));
    let parallel = vec2(direction.dot(r) as f32, -direction.dot(u) as f32);
    (parallel + project(cam, at, 1.0) * (inverse_focal * direction.dot(b)) as f32) / denominator as f32
}

fn direction_label(d: Vec3) -> String {
    [(d.z, "BOTTOM", "TOP"), (d.y, "FRONT", "BACK"), (d.x, "LEFT", "RIGHT")]
        .into_iter()
        .filter_map(|(v, neg, pos)| {
            if v < 0.0 {
                Some(neg)
            } else if v > 0.0 {
                Some(pos)
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn facets(cam: &Camera, c: Pos2, half: f64) -> Vec<Facet> {
    if !cam.is_valid() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let inverse_focal = inverse_focal_length(cam);
    let inverse_eye_distance = inverse_focal / (1.0 + inverse_focal);
    let mut add = |d: Vec3, normal: Vec3, mut vertices: Vec<Vec3>, axes: Option<(Vec3, Vec3)>| {
        let depth = cam.from_frame(normal).dot(cam.back());
        // All face planes are one unit from the origin. In perspective a face must look
        // toward the finite eye, not merely toward the parallel view direction.
        if depth <= inverse_eye_distance + 1e-5 {
            return;
        }
        let centre = vertices.iter().copied().fold(Vec3::ZERO, |sum, p| sum + p) / vertices.len() as f64;
        let projected_centre = project(cam, centre, half);
        let at = c + projected_centre;
        vertices.sort_by(|a, b| {
            let a = project(cam, *a, half) - projected_centre;
            let b = project(cam, *b, half) - projected_centre;
            a.y.det_atan2(a.x).total_cmp(&b.y.det_atan2(b.x))
        });
        let vertices = Ring::new(vertices);
        let outer_edges = vertices
            .edges()
            .map(|(a, b)| [(a.x, b.x), (a.y, b.y), (a.z, b.z)].into_iter().filter(|(a, b)| a.abs() == 1.0 && a == b).count() >= 2)
            .collect();
        let points = vertices.into_iter().map(|v| c + project(cam, v, half)).collect();
        out.push(Facet {
            direction: d,
            points,
            outer_edges,
            centre: at,
            label: direction_label(d),
            text_axes: axes.map(|(r, u)| (project_direction(cam, centre, r), -project_direction(cam, centre, u))),
            depth,
        });
    };
    // Nine coplanar patches per square face. The middle and four side patches
    // share the face target; three corner squares share one isometric target.
    for (n, r, u) in [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (-Vec3::X, -Vec3::Y, Vec3::Z),
        (Vec3::Y, -Vec3::X, Vec3::Z),
        (-Vec3::Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (-Vec3::Z, Vec3::X, -Vec3::Y),
    ] {
        let bands = [(-1.0, -INSET, -1.0), (-INSET, INSET, 0.0), (INSET, 1.0, 1.0)];
        for (x0, x1, sx) in bands {
            for (y0, y1, sy) in bands {
                add(
                    if sx != 0.0 && sy != 0.0 { n + r * sx + u * sy } else { n },
                    n,
                    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].into_iter().map(|(x, y)| n + r * x + u * y).collect(),
                    if sx == 0.0 && sy == 0.0 { Some((r, u)) } else { None },
                );
            }
        }
    }
    out.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    out
}

fn contains(points: &Ring<Pos2>, p: Pos2) -> bool {
    if !p.is_finite() || points.len() < 3 {
        return false;
    }
    let mut sign = 0.0_f32;
    for (a, b) in points.edges() {
        let edge = *b - *a;
        let offset = p - *a;
        let cross = edge.x * offset.y - edge.y * offset.x;
        if cross.abs() > 1e-3 {
            if sign != 0.0 && sign.signum() != cross.signum() {
                return false;
            }
            sign = cross;
        }
    }
    sign != 0.0
}

fn hit(faces: &[Facet], p: Pos2) -> Option<usize> {
    faces.iter().enumerate().rev().find(|(_, f)| contains(&f.points, p)).map(|(i, _)| i)
}

pub(super) fn drag_origin(app: &SolveApp, centre: Pos2, pointer: Pos2, scale: f32) -> bool {
    hit(&facets(&camera(app), centre, HALF * f64::from(scale)), pointer).is_some()
}

pub(super) fn show(app: &mut SolveApp, ui: &mut egui::Ui, rect: Rect) {
    let outer = axis_rect(app, rect);
    if !outer.is_positive() {
        app.viewport.axis_drag = None;
        crate::scenario::publish_count("axis_view_highlights", 0.0);
        return;
    }
    crate::scenario::publish_rect("axis_view:outer", outer);
    let scale = outer.width() / DESIGN_SIZE;
    let c = axis_center(app, rect);
    let orbiting = axis_view_orbit(app, ui, rect, false);
    let active = orbiting || ui.rect_contains_pointer(outer);
    let t = Tokens::get().navigator(active);
    crate::scenario::publish_count("navigation_cube:active", f64::from(u8::from(active)));
    let faces = facets(&camera(app), c, HALF * f64::from(scale));
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| ui.is_enabled() && ui.rect_contains_pointer(rect) && !crate::shell::covered(app, *p));
    let hovered = if orbiting { None } else { hover.and_then(|p| hit(&faces, p)) };
    let painter = ui.painter_at(outer);
    paint_cube(&painter, &faces, hovered, t, true, scale);
    for (i, face) in faces.iter().enumerate() {
        if faces.iter().take(i).any(|f| f.direction == face.direction) {
            continue;
        }
        let pieces: Vec<_> = faces.iter().filter(|f| f.direction == face.direction).collect();
        let centre = pieces.iter().fold(egui::Vec2::ZERO, |sum, f| sum + f.centre.to_vec2()) / pieces.len() as f32;
        crate::scenario::publish_handle(&format!("navigation_cube:{}", face.label.to_ascii_lowercase().replace(" · ", "_")), centre.to_pos2());
        // Keep principal-axis handles for existing automation, using only visible faces.
        let world = app.cam.from_frame(face.direction);
        let axis = match (world.x, world.y, world.z) {
            (1.0, 0.0, 0.0) => Some("x"),
            (-1.0, 0.0, 0.0) => Some("-x"),
            (0.0, 1.0, 0.0) => Some("y"),
            (0.0, -1.0, 0.0) => Some("-y"),
            (0.0, 0.0, 1.0) => Some("z"),
            (0.0, 0.0, -1.0) => Some("-z"),
            _ => None,
        };
        if let Some(axis) = axis {
            crate::scenario::publish_handle(&format!("axis_view:{axis}"), centre.to_pos2());
        }
    }
    crate::scenario::publish_count("axis_view_highlights", f64::from(u8::from(hovered.is_some())));
    if let Some(face) = hovered.and_then(|i| faces.get(i)) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.interact(Rect::from_center_size(hover.unwrap_or(face.centre), vec2(2.0, 2.0)), ui.scope_id().with("navigation_cube_tip"), Sense::hover())
            .backing_on_hover_text(format!(
                "{} view. Drag to orbit{}.",
                face.label,
                if app.preferences.free_orbit { "" } else { "; hold Shift to snap" }
            ));
        if ui.input(|i| i.pointer.primary_clicked()) {
            navigate(app, None, Some(face.direction), None, None);
        }
    }
    arrows(app, ui, &painter, c, scale, active, t);
    home(app, ui, &painter, c, scale, active, t);
    let fit = Rect::from_center_size(c + vec2(67.0, 67.0) * scale, vec2(22.0, 22.0) * scale);
    let fit_hover = control(app, ui, fit, "fit", None, "Fit model in view");
    if active {
        painter.circle(fit.center(), 6.0 * scale, if fit_hover { t.accent_soft } else { t.navigator_face }, Stroke::new(1.0, t.navigator_border));
    }
    // A settings button under the right arrow opens the cube's menu (projection, Home view,
    // orientation, size), the same as a right-click on the cube.
    let settings = Rect::from_center_size(c + vec2(67.0, 40.0) * scale, vec2(18.0, 18.0) * scale);
    crate::scenario::publish_handle("navigation_cube:settings", settings.center());
    let menu = ui
        .interact(settings, ui.scope_id().with("navigation_cube_settings"), Sense::click())
        .backing_on_hover_text(solidcraft_ui_text::tr_label("View settings"));
    if active {
        let ink = if menu.hovered() { t.accent } else { t.navigator_border };
        crate::icons::paint_icon(&painter, settings.shrink(2.0 * scale), "settings", f32::from(ink.a()) / 255.0);
    }
    if menu.clicked() && app.dialog.is_none() {
        crate::context_menu::open_for(app, settings.left_bottom(), crate::context_menu::Target::ViewGizmo);
    }
    // The axes along the cube's edges from its front-left-bottom corner, each running past the
    // cube to its letter, in the full axis colours (as Fusion's view cube); they follow the
    // selected up-axis frame.
    let cam = camera(app);
    let half = HALF * f64::from(scale);
    let corner = Vec3::new(-1.0, -1.0, -1.0);
    let origin = c + project(&cam, corner, half);
    let full = Tokens::get();
    for (d, color, label) in [(Vec3::X, full.axis_x, "X"), (Vec3::Y, full.axis_y, "Y"), (Vec3::Z, full.axis_z, "Z")] {
        let end = c + project(&cam, corner + d * 2.45, half);
        let tip = end + (end - origin).normalized() * 8.0 * scale;
        painter.line_segment([origin, end], Stroke::new(1.5 * scale.max(1.0), color));
        painter.text(tip, Align2::CENTER_CENTER, label, FontId::proportional(full.font_triad * 1.4), color);
    }
}
