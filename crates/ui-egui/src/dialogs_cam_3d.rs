// SPDX-License-Identifier: MIT
//! The 3D operations' further fields in the operation dialog (PureCAD's CAM phase 2, 3D
//! finishing): the Geometry tab's Machining Boundary and Rest Machining, and the Passes tab's
//! rows of Steep and Shallow, Pencil, Radial and Spiral. The dialog (`dialogs_manufacture`) keeps
//! them in [`SurfaceFields`] and sends them as the operation's `surface3d` parameters.

use serde_json::{Map, Value, json};
use solidcraft_engine::doc::FeatureKind;
use solidcraft_engine::doc::cam::{CamOperation, CamOperationKind, Surface3dMethod};
use solidcraft_engine::doc::cam_3d::{BoundaryMode, Containment, RestSource};

use crate::SolveApp;
use crate::cam_field_menu::{choice_row, expr_row, text_row};
use crate::dialogs_tool_library::shown_len;

/// The 3D fields as typed.
#[derive(Clone, Debug, Default)]
pub struct SurfaceFields {
    /// Index into [`BoundaryMode::ALL`].
    pub boundary: usize,
    /// The selected boundary's sketch: an index into the design's sketches, 0 none.
    pub boundary_sketch: usize,
    /// Index into [`Containment::ALL`].
    pub containment: usize,
    pub boundary_offset: String,
    pub contact_point: bool,
    /// Index into [`RestSource::ALL`].
    pub rest: usize,
    pub rest_tool_diameter: String,
    pub rest_corner_radius: String,
    pub rest_threshold: String,
    pub overlap: String,
    pub shallow_scallop: bool,
    pub bitangency_angle: String,
    pub stepovers: String,
    pub inner_radius: String,
    pub outer_radius: String,
    pub start_angle: String,
    pub end_angle: String,
    pub center_x: String,
    pub center_y: String,
}

/// The design's sketches: (feature id, name).
fn sketches(app: &SolveApp) -> Vec<(u64, String)> {
    app.session.doc.features.iter().filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| (f.id, f.name.clone())).collect()
}

/// The fields of an operation being changed, or a new one's.
pub fn fields(app: &SolveApp, existing: Option<&CamOperation>) -> SurfaceFields {
    let Some(CamOperationKind::Surface3d { options: o, center, .. }) = existing.map(|op| &op.kind) else {
        return SurfaceFields { boundary_offset: shown_len(app, 0.0), rest_threshold: shown_len(app, 0.05), containment: 1, ..Default::default() };
    };
    let sketch = o.boundary_geometry.as_ref().map(|g| g.sketch).and_then(|id| sketches(app).iter().position(|(s, _)| *s == id)).map_or(0, |i| i + 1);
    SurfaceFields {
        boundary: BoundaryMode::ALL.iter().position(|b| *b == o.boundary).unwrap_or(0),
        boundary_sketch: sketch,
        containment: Containment::ALL.iter().position(|c| *c == o.containment).unwrap_or(1),
        boundary_offset: shown_len(app, o.boundary_offset),
        contact_point: o.contact_point,
        rest: RestSource::ALL.iter().position(|r| *r == o.rest).unwrap_or(0),
        rest_tool_diameter: o.rest_tool_diameter.map(|v| shown_len(app, v)).unwrap_or_default(),
        rest_corner_radius: o.rest_corner_radius.map(|v| shown_len(app, v)).unwrap_or_default(),
        rest_threshold: shown_len(app, o.rest_threshold.unwrap_or(0.05)),
        overlap: if o.overlap > 0.0 { shown_len(app, o.overlap) } else { String::new() },
        shallow_scallop: o.shallow_scallop,
        bitangency_angle: o.bitangency_angle.map(|v| format!("{v}")).unwrap_or_default(),
        stepovers: if o.stepovers > 0 { o.stepovers.to_string() } else { String::new() },
        inner_radius: if o.inner_radius > 0.0 { shown_len(app, o.inner_radius) } else { String::new() },
        outer_radius: o.outer_radius.map(|v| shown_len(app, v)).unwrap_or_default(),
        start_angle: if o.start_angle != 0.0 { format!("{}", o.start_angle) } else { String::new() },
        end_angle: o.end_angle.map(|v| format!("{v}")).unwrap_or_default(),
        center_x: center.map(|c| shown_len(app, c[0])).unwrap_or_default(),
        center_y: center.map(|c| shown_len(app, c[1])).unwrap_or_default(),
    }
}

fn boundary_label(b: BoundaryMode) -> &'static str {
    match b {
        BoundaryMode::None => "None",
        BoundaryMode::BoundingBox => "Bounding Box",
        BoundaryMode::Silhouette => "Silhouette",
        BoundaryMode::Selection => "Selection",
    }
}

fn containment_label(c: Containment) -> &'static str {
    match c {
        Containment::Inside => "Tool Inside Boundary",
        Containment::Center => "Tool Center on Boundary",
        Containment::Outside => "Tool Outside Boundary",
    }
}

fn rest_label(r: RestSource) -> &'static str {
    match r {
        RestSource::Stock => "From Stock",
        RestSource::PreviousOperations => "From Previous Operation(s)",
        RestSource::ToolDiameter => "From Tool Diameter",
    }
}

/// The Geometry tab of a 3D operation: Machining Boundary, then Rest Machining (its Tool
/// Orientation follows, `dialogs_cam_orientation`).
pub fn geometry_rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut SurfaceFields) -> bool {
    let mut enter = false;
    let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
    crate::ui_kit::section(ui, "cam_3d_boundary", "Machining Boundary", true, |ui| {
        let modes: Vec<&str> = BoundaryMode::ALL.iter().map(|b| app.tr_label(boundary_label(*b))).collect();
        choice_row(ui, "Boundary Mode", "cam_3d_boundary_mode", &mut f.boundary, &modes);
        let mode = BoundaryMode::ALL.get(f.boundary).copied().unwrap_or_default();
        if mode == BoundaryMode::Selection {
            let all = sketches(app);
            let mut names: Vec<&str> = vec![app.tr_label("None")];
            names.extend(all.iter().map(|(_, n)| n.as_str()));
            choice_row(ui, "Boundary Sketch", "cam_3d_boundary_sketch", &mut f.boundary_sketch, &names);
        }
        if mode != BoundaryMode::None {
            let containments: Vec<&str> = Containment::ALL.iter().map(|c| app.tr_label(containment_label(*c))).collect();
            choice_row(ui, "Tool Containment", "cam_3d_containment", &mut f.containment, &containments);
            enter |= expr_row(ui, "Additional Offset", &mut f.boundary_offset);
            check(ui, "Contact Point Boundary", &mut f.contact_point);
        }
    });
    // Fusion's Rest Machining: a checkbox heading; off, the stock is cut as it is.
    ui.add_space(solidcraft_theme::Tokens::get().space_4);
    let mut on = RestSource::ALL.get(f.rest).copied().unwrap_or_default() != RestSource::Stock;
    ui.checkbox(&mut on, egui::RichText::new(app.tr_label("Rest Machining")).strong());
    if !on {
        f.rest = RestSource::ALL.iter().position(|r| *r == RestSource::Stock).unwrap_or(0);
        return enter;
    }
    // The sources besides the stock itself.
    let sources: Vec<RestSource> = RestSource::ALL.iter().copied().filter(|r| *r != RestSource::Stock).collect();
    let labels: Vec<&str> = sources.iter().map(|r| app.tr_label(rest_label(*r))).collect();
    let was = RestSource::ALL.get(f.rest).copied().unwrap_or_default();
    let mut shown = sources.iter().position(|r| *r == was).unwrap_or(0);
    choice_row(ui, "Source", "cam_3d_rest_source", &mut shown, &labels);
    let rest = sources.get(shown).copied().unwrap_or(RestSource::PreviousOperations);
    f.rest = RestSource::ALL.iter().position(|r| *r == rest).unwrap_or(0);
    if rest == RestSource::ToolDiameter {
        enter |= expr_row(ui, "Tool Diameter", &mut f.rest_tool_diameter);
        enter |= expr_row(ui, "Tool Corner Radius", &mut f.rest_corner_radius);
    }
    enter |= expr_row(ui, "Rest Material Thickness", &mut f.rest_threshold);
    enter
}

/// The Passes tab's rows of the 3D methods that have more than every method's.
pub fn passes_rows(app: &SolveApp, ui: &mut egui::Ui, method: Surface3dMethod, f: &mut SurfaceFields) -> bool {
    let mut enter = false;
    let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
    match method {
        Surface3dMethod::SteepShallow => {
            enter |= expr_row(ui, "Overlap", &mut f.overlap);
            check(ui, "Scallop Shallow Passes", &mut f.shallow_scallop);
        }
        Surface3dMethod::Pencil => {
            enter |= text_row(ui, "Bitangency Angle (degrees)", &mut f.bitangency_angle, "160").0;
            enter |= text_row(ui, "Number of Stepovers", &mut f.stepovers, "0").0;
        }
        Surface3dMethod::Radial | Surface3dMethod::Spiral => {
            enter |= expr_row(ui, "Center X", &mut f.center_x);
            enter |= expr_row(ui, "Center Y", &mut f.center_y);
            enter |= expr_row(ui, "Inner Radius", &mut f.inner_radius);
            enter |= expr_row(ui, "Outer Radius", &mut f.outer_radius);
            if method == Surface3dMethod::Radial {
                enter |= text_row(ui, "Start Angle (degrees)", &mut f.start_angle, "0").0;
                enter |= text_row(ui, "End Angle (degrees)", &mut f.end_angle, "360").0;
            }
        }
        _ => {}
    }
    enter
}

/// A length typed in the document's units, in mm; none when empty.
fn length(app: &SolveApp, label: &str, text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
        .map(Some)
        .ok_or_else(|| format!("{}: {text}", app.tr_label(label)))
}

/// A plain number; none when empty.
fn number<T: std::str::FromStr>(app: &SolveApp, label: &str, text: &str) -> Result<Option<T>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.trim().parse().map(Some).map_err(|_| format!("{}: {text}", app.tr_label(label)))
}

/// The operation's `surface3d` parameters, and Radial's and Spiral's `center`.
pub fn args(app: &SolveApp, method: Surface3dMethod, f: &SurfaceFields, args: &mut Map<String, Value>) -> Result<(), String> {
    let mut p = Map::new();
    let boundary = BoundaryMode::ALL.get(f.boundary).copied().unwrap_or_default();
    p.insert("boundary".into(), json!(boundary.id()));
    if boundary == BoundaryMode::Selection {
        let all = sketches(app);
        let (id, _) =
            f.boundary_sketch.checked_sub(1).and_then(|i| all.get(i)).ok_or_else(|| app.tr_label("Pick the boundary's sketch").to_string())?;
        p.insert("boundary_sketch".into(), json!(id));
    }
    p.insert("containment".into(), json!(Containment::ALL.get(f.containment).copied().unwrap_or_default().id()));
    p.insert("boundary_offset".into(), json!(length(app, "Additional Offset", &f.boundary_offset)?.unwrap_or(0.0)));
    p.insert("contact_point".into(), json!(f.contact_point));
    let rest = RestSource::ALL.get(f.rest).copied().unwrap_or_default();
    p.insert("rest".into(), json!(rest.id()));
    if rest == RestSource::ToolDiameter {
        let d = length(app, "Tool Diameter", &f.rest_tool_diameter)?
            .ok_or_else(|| app.tr_label("Give the rest machining's tool diameter").to_string())?;
        p.insert("rest_tool_diameter".into(), json!(d));
        if let Some(r) = length(app, "Tool Corner Radius", &f.rest_corner_radius)? {
            p.insert("rest_corner_radius".into(), json!(r));
        }
    }
    if let Some(t) = length(app, "Rest Material Thickness", &f.rest_threshold)? {
        p.insert("rest_threshold".into(), json!(t));
    }
    match method {
        Surface3dMethod::SteepShallow => {
            p.insert("overlap".into(), json!(length(app, "Overlap", &f.overlap)?.unwrap_or(0.0)));
            p.insert("shallow_scallop".into(), json!(f.shallow_scallop));
        }
        Surface3dMethod::Pencil => {
            if let Some(a) = number::<f64>(app, "Bitangency Angle (degrees)", &f.bitangency_angle)? {
                p.insert("bitangency_angle".into(), json!(a));
            }
            p.insert("stepovers".into(), json!(number::<u32>(app, "Number of Stepovers", &f.stepovers)?.unwrap_or(0)));
        }
        Surface3dMethod::Radial | Surface3dMethod::Spiral => {
            p.insert("inner_radius".into(), json!(length(app, "Inner Radius", &f.inner_radius)?.unwrap_or(0.0)));
            p.insert("outer_radius".into(), json!(length(app, "Outer Radius", &f.outer_radius)?.unwrap_or(0.0)));
            if method == Surface3dMethod::Radial {
                let start = number::<f64>(app, "Start Angle (degrees)", &f.start_angle)?.unwrap_or(0.0);
                p.insert("start_angle".into(), json!(start));
                p.insert("end_angle".into(), json!(number::<f64>(app, "End Angle (degrees)", &f.end_angle)?.unwrap_or(start)));
            }
            match (length(app, "Center X", &f.center_x)?, length(app, "Center Y", &f.center_y)?) {
                (Some(x), Some(y)) => {
                    args.insert("center".into(), json!([x, y]));
                }
                (None, None) => {}
                _ => return Err(app.tr_label("Give the center both an X and a Y").to_string()),
            }
        }
        _ => {}
    }
    args.insert("surface3d".into(), Value::Object(p));
    Ok(())
}
