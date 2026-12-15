//! The Tool Orientation group of an operation's Geometry tab, as Fusion lays it out: a checkbox
//! heading that, when on, gives the operation its own tool axis (the setup's, the model's, two
//! picked axes or a coordinate system, each axis with its flip) and its own origin. The engine
//! keeps them in the operation (`tool_orientation`, `cmd/cam_orientation.rs`).
use serde_json::{Map, Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::cam::{CamToolOrientation, StockPoint, ToolOrientationMode, ToolOriginMode};

use crate::SolveApp;
use crate::cam_field_menu::choice_row;
use crate::dialogs::Dialog;
use crate::selection::{AXIS_PICKS, EDGES, FACES, OCCURRENCES, ORIGIN, SelInput, VERTICES};

/// The group's picks, after the operation's own: the first and second axis, the origin point
/// and the coordinate system.
pub const PICKS: usize = 4;
const FIRST: usize = 0;
const SECOND: usize = 1;
const POINT: usize = 2;
const CSYS: usize = 3;

/// The orientation choices' names, in [`ToolOrientationMode::ALL`]'s order.
const MODES: &[&str] = &[
    "Setup WCS orientation",
    "Model orientation",
    "Select Z axis/plane & X axis",
    "Select Z axis/plane & Y axis",
    "Select X & Y axes",
    "Select coordinate system",
];

/// The origin choices' names, in [`ToolOriginMode::ALL`]'s order.
const ORIGINS: &[&str] = &["Setup WCS origin", "Model origin", "Selected point", "Stock box point", "Model box point"];

#[derive(Clone, Debug, Default)]
pub struct OrientationFields {
    /// The checkbox heading: the operation has its own orientation.
    pub on: bool,
    /// An index into [`ToolOrientationMode::ALL`].
    pub mode: usize,
    pub flip_first: bool,
    pub flip_second: bool,
    /// An index into [`ToolOriginMode::ALL`].
    pub origin: usize,
    /// 0 the box's top, 1 its bottom.
    pub level: usize,
    /// An index into the box's nine points (the setup's Stock Point list).
    pub point: usize,
}

impl OrientationFields {
    fn mode(&self) -> ToolOrientationMode {
        ToolOrientationMode::ALL.get(self.mode).copied().unwrap_or_default()
    }
    fn origin(&self) -> ToolOriginMode {
        ToolOriginMode::ALL.get(self.origin).copied().unwrap_or_default()
    }
}

/// The two axes a mode picks, by label, and their flips' labels.
fn axes(mode: ToolOrientationMode) -> Option<[(&'static str, &'static str); 2]> {
    match mode {
        ToolOrientationMode::ZX => Some([("ui.cam.z_axis", "Flip Z Axis"), ("ui.cam.x_axis", "Flip X Axis")]),
        ToolOrientationMode::ZY => Some([("ui.cam.z_axis", "Flip Z Axis"), ("ui.cam.y_axis", "Flip Y Axis")]),
        ToolOrientationMode::XY => Some([("ui.cam.x_axis", "Flip X Axis"), ("ui.cam.y_axis", "Flip Y Axis")]),
        _ => None,
    }
}

pub fn fields(existing: Option<&CamToolOrientation>) -> OrientationFields {
    let Some(t) = existing else { return OrientationFields::default() };
    let point = StockPoint::ALL.iter().position(|p| *p == t.box_point).unwrap_or(0);
    OrientationFields {
        on: true,
        mode: ToolOrientationMode::ALL.iter().position(|m| *m == t.orientation).unwrap_or(0),
        flip_first: t.flip_first,
        flip_second: t.flip_second,
        origin: ToolOriginMode::ALL.iter().position(|m| *m == t.origin).unwrap_or(0),
        level: point / 9,
        point: point % 9,
    }
}

/// The group's picks, with an existing operation's shown again.
pub fn inputs(app: &SolveApp, existing: Option<&CamToolOrientation>) -> Vec<SelInput> {
    let mode = existing.map(|t| t.orientation).unwrap_or_default();
    let [first, second] = axes(mode).unwrap_or([("ui.cam.z_axis", ""), ("ui.cam.x_axis", "")]);
    let mut out = vec![
        SelInput::new(first.0, AXIS_PICKS, false),
        SelInput::new(second.0, AXIS_PICKS, false),
        SelInput::new("ui.cam.origin_point", VERTICES | ORIGIN | EDGES | FACES, false),
        SelInput::new("ui.cam.coordinate_system", OCCURRENCES | ORIGIN, false),
    ];
    if let Some(t) = existing {
        for (k, g) in [(FIRST, &t.first), (SECOND, &t.second)] {
            if let (Some(input), Some(sel)) = (out.get_mut(k), g.as_ref().and_then(|g| crate::dialogs_manufacture::axis_sel(app, g))) {
                input.items = vec![sel];
            }
        }
        if let (Some(input), Some(g)) = (out.get_mut(POINT), &t.origin_pick) {
            input.items =
                crate::dialogs::point_sel(&app.session, g).or_else(|| crate::dialogs::model_axis_sel(&app.session, g)).into_iter().collect();
        }
        if t.orientation == ToolOrientationMode::CoordinateSystem
            && let Some(input) = out.get_mut(CSYS)
        {
            input.items = vec![if t.placement.is_empty() {
                Sel::Vertex { body: String::new(), point: Default::default() }
            } else {
                Sel::Occurrence { path: t.placement.clone() }
            }];
        }
    }
    out
}

/// Whether the dialog's pick `index` (the group's picks start at `start`) is one an ended pick
/// should not move on to: all but the second axis, which follows the first.
pub fn skips(start: usize, index: usize) -> bool {
    index != start + SECOND
}

/// The group's rows: the checkbox heading, then (when on) the orientation, its picks and flips,
/// and the origin.
pub fn rows(app: &SolveApp, ui: &mut egui::Ui, f: &mut OrientationFields, d: &mut Dialog, start: usize) {
    ui.add_space(solidcraft_theme::Tokens::get().space_4);
    let was = f.on;
    ui.checkbox(&mut f.on, egui::RichText::new(app.tr_label("Tool Orientation")).strong());
    if !f.on {
        // Off: a pick of the group's no longer takes the view's clicks.
        if was && (start..start + PICKS).contains(&d.active) {
            d.active = 0;
        }
        return;
    }
    let pick = |app: &SolveApp, ui: &mut egui::Ui, d: &mut Dialog, k: usize| {
        if start + k < d.inputs.len() {
            crate::dialogs::input_rows_range(d, ui, &app.session, app.preferences.origin_plane_names, start + k..start + k + 1);
        }
    };
    let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| crate::cam_field_menu::check(ui, app.tr_label(label), label, on);
    let modes: Vec<&str> = MODES.iter().map(|m| app.tr_label(m)).collect();
    // Each choice with the picture of what it turns the tool to, as Fusion's menu.
    let icons = ["cam_setup", "origin", "axis_edge", "axis_normal_to_face", "axis_two_planes", "joint_origin"];
    let before = f.mode;
    crate::dialogs_manufacture::icon_choice(ui, "Orientation", "cam_tool_orientation", &mut f.mode, &modes, &icons);
    let mode = f.mode();
    if f.mode != before
        && let Some([first, second]) = axes(mode)
    {
        // The axis picks take the names of the axes this choice picks.
        for (k, label) in [(FIRST, first.0), (SECOND, second.0)] {
            if let Some(input) = d.inputs.get_mut(start + k) {
                input.label = label;
            }
        }
    }
    if let Some([first, second]) = axes(mode) {
        pick(app, ui, d, FIRST);
        check(ui, first.1, &mut f.flip_first);
        pick(app, ui, d, SECOND);
        check(ui, second.1, &mut f.flip_second);
    }
    if mode == ToolOrientationMode::CoordinateSystem {
        pick(app, ui, d, CSYS);
    }
    let origins: Vec<&str> = ORIGINS.iter().map(|o| app.tr_label(o)).collect();
    let origin_icons = ["cam_setup", "origin", "point", "cam_stock_materials", "cam_manufacturing_model"];
    crate::dialogs_manufacture::icon_choice(ui, "Origin", "cam_tool_origin", &mut f.origin, &origins, &origin_icons);
    match f.origin() {
        ToolOriginMode::Point => pick(app, ui, d, POINT),
        ToolOriginMode::StockBox | ToolOriginMode::ModelBox => {
            let levels = [app.tr_label("Top"), app.tr_label("Bottom")];
            choice_row(ui, "Box Face", "cam_tool_origin_level", &mut f.level, &levels);
            let points: Vec<&str> = crate::dialogs_manufacture::BOX_POINTS.iter().map(|p| app.tr_label(p)).collect();
            choice_row(ui, "Stock Point", "cam_tool_origin_point", &mut f.point, &points);
        }
        ToolOriginMode::Setup | ToolOriginMode::ModelOrigin => {}
    }
}

/// The command's `tool_orientation`: none for a new operation that keeps the setup's; an
/// edited one is told when its own was turned off.
pub fn args(
    app: &SolveApp,
    f: &OrientationFields,
    inputs: &[SelInput],
    start: usize,
    editing: bool,
    out: &mut Map<String, Value>,
) -> Result<(), String> {
    if !f.on {
        if editing {
            out.insert("tool_orientation".into(), json!({ "enabled": false }));
        }
        return Ok(());
    }
    let mode = f.mode();
    let mut t = Map::new();
    t.insert("orientation".into(), json!(mode.id()));
    if axes(mode).is_some() {
        for (k, key) in [(FIRST, "first"), (SECOND, "second")] {
            let pick = match crate::selection::items(inputs, start + k).first() {
                Some(sel) => crate::dialogs::construct_ref(app, sel)?,
                None => json!({}),
            };
            t.insert(key.into(), pick);
        }
        t.insert("flip_first".into(), json!(f.flip_first));
        t.insert("flip_second".into(), json!(f.flip_second));
    }
    if mode == ToolOrientationMode::CoordinateSystem {
        let path = match crate::selection::items(inputs, start + CSYS).first() {
            Some(Sel::Occurrence { path }) => path.clone(),
            _ => Vec::new(),
        };
        t.insert("placement".into(), json!(path));
    }
    let origin = f.origin();
    t.insert("origin".into(), json!(origin.id()));
    match origin {
        ToolOriginMode::Point => match crate::selection::items(inputs, start + POINT).first() {
            Some(sel) => {
                t.insert("origin_pick".into(), crate::dialogs::construct_ref(app, sel)?);
            }
            None => return Err(app.tr_by_id("ui.cam.pick_origin").to_string()),
        },
        ToolOriginMode::StockBox | ToolOriginMode::ModelBox => {
            if let Some(p) = StockPoint::ALL.get(f.level.min(1) * 9 + f.point.min(8)) {
                t.insert("box_point".into(), json!(p.id()));
            }
        }
        ToolOriginMode::Setup | ToolOriginMode::ModelOrigin => {}
    }
    out.insert("tool_orientation".into(), Value::Object(t));
    Ok(())
}
