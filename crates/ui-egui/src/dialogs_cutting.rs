//! Fabrication's forms (PureCAD): the cutting setup (Fusion's setup with Operation Type Cutting)
//! and the 2D Profile cut, with Fusion's tabs (Tool, Geometry, Passes, Linking). Thin:
//! `cam.cutting.setup` and `cam.cutting.profile` check everything and say what is wrong.

use serde_json::{Map, Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::cam::cutting::{Compensation, CutLead, CuttingKind, LeadKind, TorchCodes};
use solidcraft_engine::doc::cam::{CamOperationKind, CamSetup};

use crate::SolveApp;
use crate::cam_field_menu::{choice_row, text_row};
use crate::dialogs::{Dialog, Kind};
use crate::dialogs_tool_library::{shown_feed, shown_len};
use crate::selection::{PROFILES, SelInput};

/// Which form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    Setup,
    Profile,
}

/// A lead's fields.
#[derive(Clone, Debug, Default)]
pub struct LeadFields {
    /// None, Line or Arc ([`LeadKind::ALL`]'s order).
    pub kind: usize,
    pub length: String,
    pub radius: String,
    pub perpendicular: bool,
}

/// The fields of either form.
#[derive(Clone, Debug, Default)]
pub struct CuttingForm {
    pub which: Which,
    pub tab: usize,
    pub name: String,
    // The setup.
    /// Plasma, laser or waterjet ([`CuttingKind::ALL`]'s order).
    pub kind: usize,
    /// The Arrange features with sheets (id, name); 0 in `arrange` is none.
    pub arranges: Vec<(u64, String)>,
    pub arrange: usize,
    pub sheet: String,
    pub clearance: String,
    pub torch: usize,
    pub thc: bool,
    pub thc_on: String,
    pub thc_off: String,
    pub z_moves: bool,
    // The 2D Profile.
    pub setup: Option<u64>,
    /// The library's cutters (number, label); 0 in `tool` keeps the operation's own.
    pub tools: Vec<(u32, String)>,
    pub tool: usize,
    pub kerf: String,
    pub feed: String,
    pub pierce_height: String,
    pub pierce_time: String,
    pub cut_height: String,
    pub every_part: bool,
    pub compensation: usize,
    pub lead_in: LeadFields,
    pub lead_out: LeadFields,
    pub pierce_clearance: String,
    pub small_holes: bool,
    pub small_hole_diameter: String,
    pub small_hole_feed: String,
}

impl CuttingForm {
    pub fn title(&self) -> &'static str {
        match self.which {
            Which::Setup => "Setup",
            Which::Profile => "2D Profile",
        }
    }
}

fn number(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn arranges(app: &SolveApp) -> Vec<(u64, String)> {
    let st = app.session.model.state();
    let mut ids: Vec<u64> = st.arrange_sheets.iter().map(|(id, _)| *id).collect();
    ids.dedup();
    ids.into_iter()
        .map(|id| {
            let name = app.session.doc.features.iter().find(|f| f.id == id).map_or_else(|| format!("Arrange {id}"), |f| f.name.clone());
            (id, name)
        })
        .collect()
}

fn setup_form(app: &SolveApp, setup: Option<&CamSetup>) -> CuttingForm {
    let c = setup.and_then(|s| s.cutting.clone()).unwrap_or_default();
    let kind = setup
        .and_then(|s| solidcraft_engine::cam::cutting::cutting_dialect(&s.dialect))
        .map_or(0, |d| CuttingKind::ALL.iter().position(|k| *k == d.kind).unwrap_or(0));
    let arranges = arranges(app);
    let arrange = arranges.iter().position(|(id, _)| *id == c.arrange).map_or(0, |i| i + 1);
    CuttingForm {
        which: Which::Setup,
        name: setup.map_or_else(|| format!("Setup{}", app.session.doc.cam.setups.len() + 1), |s| s.name.clone()),
        kind,
        arranges,
        arrange,
        sheet: (c.sheet + 1).to_string(),
        clearance: shown_len(app, setup.map_or(10.0, |s| s.clearance)),
        torch: TorchCodes::ALL.iter().position(|t| *t == c.post.torch).unwrap_or(0),
        thc: c.post.thc,
        thc_on: c.post.thc_on.clone(),
        thc_off: c.post.thc_off.clone(),
        z_moves: c.post.z_moves,
        ..CuttingForm::default()
    }
}

fn lead_fields(app: &SolveApp, l: &CutLead) -> LeadFields {
    LeadFields {
        kind: LeadKind::ALL.iter().position(|k| *k == l.kind).unwrap_or(1),
        length: shown_len(app, l.length),
        radius: shown_len(app, l.radius),
        perpendicular: l.perpendicular,
    }
}

fn profile_form(app: &SolveApp, setup: Option<u64>, existing: Option<&solidcraft_engine::doc::cam::CamOperation>) -> CuttingForm {
    let tools: Vec<(u32, String)> =
        app.session.doc.cam.tools.iter().filter(|t| t.shape.cuts_sheet()).map(|t| (t.number, format!("T{} {}", t.number, t.label()))).collect();
    let setup_kind = setup
        .and_then(|id| app.session.doc.cam.setup(id))
        .and_then(|s| solidcraft_engine::cam::cutting::cutting_dialect(&s.dialect))
        .map_or(CuttingKind::Plasma, |d| d.kind);
    let tool = existing.and_then(|o| o.tool.as_cutting()).unwrap_or_else(|| {
        let library = app.session.doc.cam.tools.iter().find(|t| solidcraft_engine::doc::cam_cutting::kind_of(t.shape) == Some(setup_kind));
        library.and_then(|t| t.as_cutting()).unwrap_or_else(|| solidcraft_engine::cam::cutting::CuttingTool::new(1, setup_kind))
    });
    let (every_part, compensation, lead_in, lead_out, clearance, small) = match existing.map(|o| &o.kind) {
        Some(CamOperationKind::ProfileCut { geometry, compensation, lead_in, lead_out, pierce_clearance, small_holes }) => {
            (geometry.sketch == 0 && geometry.chains.is_empty(), *compensation, *lead_in, *lead_out, *pierce_clearance, *small_holes)
        }
        _ => (true, Compensation::Computer, CutLead::line(tool.lead_in), CutLead::line(tool.lead_out), 0.0, None),
    };
    CuttingForm {
        which: Which::Profile,
        name: existing.map(|o| o.name.clone()).unwrap_or_default(),
        setup,
        tools,
        kerf: shown_len(app, tool.kerf),
        feed: shown_feed(app, tool.feed),
        pierce_height: shown_len(app, tool.pierce_height),
        pierce_time: number(tool.pierce_time),
        cut_height: shown_len(app, tool.cut_height),
        every_part,
        compensation: Compensation::ALL.iter().position(|c| *c == compensation).unwrap_or(0),
        lead_in: lead_fields(app, &lead_in),
        lead_out: lead_fields(app, &lead_out),
        pierce_clearance: shown_len(app, clearance),
        small_holes: small.is_some(),
        small_hole_diameter: shown_len(app, small.map_or(10.0, |s| s.diameter)),
        small_hole_feed: number(small.map_or(50.0, |s| s.feed_percent)),
        ..CuttingForm::default()
    }
}

/// The setup picked in the browser if it cuts, else the last cutting setup.
fn cutting_setup(app: &SolveApp) -> Option<u64> {
    let cam = &app.session.doc.cam;
    let picked = app.manufacture.picked.as_ref().map(|(id, _)| *id).filter(|id| cam.setup(*id).is_some_and(|s| s.cutting.is_some()));
    picked.or_else(|| cam.setups.iter().rev().find(|s| s.cutting.is_some()).map(|s| s.id))
}

fn profile_inputs() -> Vec<SelInput> {
    vec![SelInput::new("ui.cam.contour_selection", PROFILES, true)]
}

/// The form a ribbon button opens.
pub fn start(app: &SolveApp, id: &str) -> Option<(Kind, Vec<SelInput>)> {
    let form = match id {
        "cam.cutting.setup" => (setup_form(app, None), Vec::new()),
        "cam.cutting.profile" => (profile_form(app, cutting_setup(app), None), profile_inputs()),
        _ => return None,
    };
    Some((Kind::Cam(crate::dialogs_manufacture::Cam::Cutting(Box::new(form.0))), form.1))
}

/// The form of a cutting setup (the browser's Edit).
pub fn for_setup(app: &SolveApp, setup: &CamSetup) -> Dialog {
    let mut d = Dialog::new(Kind::Cam(crate::dialogs_manufacture::Cam::Cutting(Box::new(setup_form(app, Some(setup))))), Vec::new());
    d.extra.insert("setup".into(), json!(setup.id));
    d
}

/// The form of a 2D Profile cut (the browser's Edit).
pub fn for_operation(app: &SolveApp, setup: u64, op: &solidcraft_engine::doc::cam::CamOperation) -> Dialog {
    let mut d =
        Dialog::new(Kind::Cam(crate::dialogs_manufacture::Cam::Cutting(Box::new(profile_form(app, Some(setup), Some(op))))), profile_inputs());
    d.extra.insert("operation".into(), json!(op.id));
    d
}

/// Fusion's tabs: a setup's Setup and Post Process; a 2D Profile's Tool, Geometry, Passes and
/// Linking.
pub fn tabs(app: &SolveApp, ui: &mut egui::Ui, f: &mut CuttingForm) {
    use crate::ui_kit::FolderTab;
    match f.which {
        Which::Setup => {
            let tabs = [
                FolderTab { icon: "cam_setup", label: app.tr_label("Setup"), target: "cam_tab_setup" },
                FolderTab { icon: "cam_post", label: app.tr_label("Post Process"), target: "cam_tab_post" },
            ];
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, true);
        }
        Which::Profile => {
            let tabs = [
                FolderTab { icon: "cam_form_mill", label: app.tr_label("Tool"), target: "cam_form_mill" },
                FolderTab { icon: "cam_2d_contour", label: app.tr_by_id("ui.cam.geometry"), target: "cam_2d_contour" },
                FolderTab { icon: "cam_2d_pocket", label: app.tr_label("Passes"), target: "cam_2d_pocket" },
                FolderTab { icon: "cam_leads_links", label: app.tr_label("Linking"), target: "cam_leads_links" },
            ];
            crate::ui_kit::folder_tabs(ui, &mut f.tab, &tabs, false);
        }
    }
}

fn lead_rows(app: &SolveApp, ui: &mut egui::Ui, key: &str, l: &mut LeadFields) -> bool {
    let kinds = [app.tr_label("None"), app.tr_label("Line"), app.tr_label("Arc")];
    choice_row(ui, app.tr_label("Lead Type"), &format!("cam_cut_{key}_kind"), &mut l.kind, &kinds);
    let mut enter = false;
    if l.kind != 0 {
        enter |= text_row(ui, app.tr_label("Lead Length"), &mut l.length, "").0;
    }
    if l.kind == 2 {
        enter |= text_row(ui, app.tr_label("Lead Radius"), &mut l.radius, "").0;
    }
    if l.kind == 1 && crate::ui_kit::checkbox_row(ui, &format!("cam_cut_{key}_perpendicular"), app.tr_label("Perpendicular"), l.perpendicular) {
        l.perpendicular = !l.perpendicular;
    }
    enter
}

/// The form's rows for its tab; true when Enter was pressed in a field.
pub fn rows(app: &mut SolveApp, ui: &mut egui::Ui, f: &mut CuttingForm, d: &mut Dialog) -> bool {
    let command = if f.which == Which::Setup { "cam.cutting.setup" } else { "cam.cutting.profile" };
    crate::dialogs_cam_items::untested_notice(app, ui, command);
    let mut enter = false;
    match (f.which, f.tab) {
        (Which::Setup, 0) => {
            enter |= text_row(ui, app.tr_label("Name"), &mut f.name, "").0;
            choice_row(ui, app.tr_label("Operation Type"), "cam_cut_operation_type", &mut 0, &[app.tr_label("Cutting")]);
            let kinds = [app.tr_label("Plasma"), app.tr_label("Laser"), app.tr_label("Waterjet")];
            choice_row(ui, app.tr_label("Post Processor"), "cam_cut_kind", &mut f.kind, &kinds);
            let mut sheets: Vec<String> = vec![app.tr_label("None").to_string()];
            sheets.extend(f.arranges.iter().map(|(_, n)| n.clone()));
            let sheets: Vec<&str> = sheets.iter().map(String::as_str).collect();
            choice_row(ui, app.tr_label("Arrange Sheet"), "cam_cut_arrange", &mut f.arrange, &sheets);
            if f.arrange > 0 {
                enter |= text_row(ui, app.tr_label("Sheet Number"), &mut f.sheet, "1").0;
            }
            enter |= text_row(ui, app.tr_label("Clearance Height"), &mut f.clearance, "").0;
        }
        (Which::Setup, _) => {
            let codes = ["M3 / M5", "M07 / M08"];
            choice_row(ui, app.tr_label("Torch Codes"), "cam_cut_torch", &mut f.torch, &codes);
            if crate::ui_kit::checkbox_row(ui, "cam_cut_thc", app.tr_label("Torch Height Control"), f.thc) {
                f.thc = !f.thc;
            }
            if f.thc {
                enter |= text_row(ui, app.tr_label("THC On Code"), &mut f.thc_on, "M64 P0").0;
                enter |= text_row(ui, app.tr_label("THC Off Code"), &mut f.thc_off, "M65 P0").0;
            }
            if crate::ui_kit::checkbox_row(ui, "cam_cut_z", app.tr_label("Z Moves"), f.z_moves) {
                f.z_moves = !f.z_moves;
            }
        }
        (Which::Profile, 0) => {
            let mut names: Vec<String> = vec![app.tr_label("New Tool").to_string()];
            names.extend(f.tools.iter().map(|(_, n)| n.clone()));
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            choice_row(ui, app.tr_label("Library Tool"), "cam_cut_tool", &mut f.tool, &names);
            enter |= text_row(ui, app.tr_label("Kerf Width"), &mut f.kerf, "").0;
            enter |= text_row(ui, app.tr_label("Cutting Feed (per minute)"), &mut f.feed, "").0;
            enter |= text_row(ui, app.tr_label("Pierce Height"), &mut f.pierce_height, "").0;
            enter |= text_row(ui, app.tr_label("Pierce Time (seconds)"), &mut f.pierce_time, "").0;
            enter |= text_row(ui, app.tr_label("Cut Height"), &mut f.cut_height, "").0;
        }
        (Which::Profile, 1) => {
            crate::ui_kit::section(ui, "cam_cut_geometry", app.tr_label("Contour Selection"), true, |ui| {
                if crate::ui_kit::checkbox_row(ui, "cam_cut_every_part", app.tr_label("Cut Every Part"), f.every_part) {
                    f.every_part = !f.every_part;
                }
                if !f.every_part && !d.inputs.is_empty() {
                    crate::dialogs::input_rows_range(d, ui, &app.session, app.preferences.origin_plane_names, 0..1);
                }
            });
        }
        (Which::Profile, 2) => {
            let modes = [app.tr_label("In computer"), app.tr_label("In control"), app.tr_label("Wear"), app.tr_label("Off")];
            choice_row(ui, app.tr_label("Compensation Type"), "cam_cut_compensation", &mut f.compensation, &modes);
            if crate::ui_kit::checkbox_row(ui, "cam_cut_small_holes", app.tr_label("Small Holes"), f.small_holes) {
                f.small_holes = !f.small_holes;
            }
            if f.small_holes {
                enter |= text_row(ui, app.tr_label("Small Hole Diameter"), &mut f.small_hole_diameter, "").0;
                enter |= text_row(ui, app.tr_label("Small Hole Feed (percent)"), &mut f.small_hole_feed, "50").0;
            }
        }
        (Which::Profile, _) => {
            crate::ui_kit::section(ui, "cam_cut_lead_in", app.tr_label("Lead-In (Entry)"), true, |ui| {
                enter |= lead_rows(app, ui, "in", &mut f.lead_in)
            });
            crate::ui_kit::section(ui, "cam_cut_lead_out", app.tr_label("Lead-Out (Exit)"), true, |ui| {
                enter |= lead_rows(app, ui, "out", &mut f.lead_out)
            });
            enter |= text_row(ui, app.tr_label("Pierce Clearance"), &mut f.pierce_clearance, "0").0;
        }
    }
    enter
}

fn length(app: &SolveApp, label: &str, text: &str) -> Result<f64, String> {
    crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
        .ok_or_else(|| format!("{}: {}", app.tr_label(label), text.trim()))
}

fn plain(app: &SolveApp, label: &str, text: &str) -> Result<f64, String> {
    text.trim().parse::<f64>().map_err(|_| format!("{}: {}", app.tr_label(label), text.trim()))
}

fn lead_arg(app: &SolveApp, l: &LeadFields) -> Result<Value, String> {
    let kind = LeadKind::ALL.get(l.kind).copied().unwrap_or(LeadKind::Line);
    let mut v = json!({ "kind": kind.id(), "perpendicular": l.perpendicular });
    if kind != LeadKind::None {
        v["length"] = json!(length(app, "Lead Length", &l.length)?);
    }
    if kind == LeadKind::Arc {
        v["radius"] = json!(length(app, "Lead Radius", &l.radius)?);
    }
    Ok(v)
}

/// The command the form runs.
pub fn commands(app: &SolveApp, f: &CuttingForm, inputs: &[SelInput], extra: &Map<String, Value>) -> Result<Vec<(String, Value)>, String> {
    let mut args = Map::new();
    match f.which {
        Which::Setup => {
            if let Some(id) = extra.get("setup") {
                args.insert("setup".into(), id.clone());
            }
            args.insert("name".into(), json!(f.name.trim()));
            args.insert("kind".into(), json!(CuttingKind::ALL.get(f.kind).copied().unwrap_or_default().id()));
            let arrange = f.arrange.checked_sub(1).and_then(|i| f.arranges.get(i)).map_or(0, |(id, _)| *id);
            args.insert("arrange".into(), json!(arrange));
            if arrange != 0 {
                let sheet: u32 = f.sheet.trim().parse().map_err(|_| format!("{}: {}", app.tr_label("Sheet Number"), f.sheet.trim()))?;
                args.insert("sheet".into(), json!(sheet.saturating_sub(1)));
            }
            args.insert("clearance".into(), json!(length(app, "Clearance Height", &f.clearance)?));
            args.insert("torch".into(), json!(TorchCodes::ALL.get(f.torch).copied().unwrap_or_default().id()));
            args.insert("thc".into(), json!(f.thc));
            if f.thc {
                args.insert("thc_on".into(), json!(f.thc_on.trim()));
                args.insert("thc_off".into(), json!(f.thc_off.trim()));
            }
            args.insert("z_moves".into(), json!(f.z_moves));
            Ok(vec![("cam.cutting.setup".into(), Value::Object(args))])
        }
        Which::Profile => {
            if let Some(id) = extra.get("operation") {
                args.insert("operation".into(), id.clone());
            } else if let Some(id) = f.setup {
                args.insert("setup".into(), json!(id));
            }
            if !f.name.trim().is_empty() {
                args.insert("name".into(), json!(f.name.trim()));
            }
            if let Some((n, _)) = f.tool.checked_sub(1).and_then(|i| f.tools.get(i)) {
                args.insert("tool_number".into(), json!(n));
            }
            let k = crate::prefs::unit_scale(&app.session.doc.units).0;
            args.insert("kerf".into(), json!(length(app, "Kerf Width", &f.kerf)?));
            args.insert("feed".into(), json!(plain(app, "Cutting Feed (per minute)", &f.feed)? / k));
            args.insert("pierce_height".into(), json!(length(app, "Pierce Height", &f.pierce_height)?));
            args.insert("pierce_time".into(), json!(plain(app, "Pierce Time (seconds)", &f.pierce_time)?));
            args.insert("cut_height".into(), json!(length(app, "Cut Height", &f.cut_height)?));
            if f.every_part {
                args.insert("sketch".into(), json!(0));
                args.insert("chains".into(), json!([]));
            } else {
                let picked: Vec<(u64, usize)> = crate::selection::items(inputs, 0)
                    .iter()
                    .filter_map(|s| match s {
                        Sel::Profile { sketch, index } => Some((*sketch, *index)),
                        _ => None,
                    })
                    .collect();
                match picked.first() {
                    Some(&(sketch, _)) => {
                        if picked.iter().any(|(s, _)| *s != sketch) {
                            return Err(app.tr_by_id("ui.cam.one_sketch").to_string());
                        }
                        args.insert("sketch".into(), json!(sketch));
                        args.insert("profiles".into(), json!(picked.iter().map(|(_, i)| *i).collect::<Vec<_>>()));
                    }
                    None if extra.contains_key("operation") => {}
                    None => return Err(app.tr_by_id("ui.cam.pick_geometry").to_string()),
                }
            }
            args.insert("compensation".into(), json!(Compensation::ALL.get(f.compensation).copied().unwrap_or_default().id()));
            args.insert("lead_in".into(), lead_arg(app, &f.lead_in)?);
            args.insert("lead_out".into(), lead_arg(app, &f.lead_out)?);
            args.insert("pierce_clearance".into(), json!(length(app, "Pierce Clearance", &f.pierce_clearance)?));
            if f.small_holes {
                args.insert("small_hole_diameter".into(), json!(length(app, "Small Hole Diameter", &f.small_hole_diameter)?));
                args.insert("small_hole_feed".into(), json!(plain(app, "Small Hole Feed (percent)", &f.small_hole_feed)?));
            } else {
                args.insert("small_hole_diameter".into(), json!(0.0));
            }
            Ok(vec![("cam.cutting.profile".into(), Value::Object(args))])
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::dialogs::Kind;
    use crate::dialogs_manufacture::Cam;
    use crate::scenario::Harness;

    fn run_form(h: &mut Harness, id: &str) {
        let (kind, inputs) = super::start(&h.app, id).unwrap();
        let Kind::Cam(Cam::Cutting(f)) = kind else { panic!("{id} opens no cutting form") };
        for (cmd, args) in super::commands(&h.app, &f, &inputs, &serde_json::Map::new()).unwrap() {
            h.app.session.execute(&cmd, &args).unwrap_or_else(|e| panic!("{cmd} {args}: {e}"));
        }
    }

    /// The Fabrication forms' defaults make a cutting setup and a 2D Profile cut of every part
    /// that the engine takes and generates.
    #[test]
    fn the_cutting_forms_make_a_setup_and_a_profile_that_generate() {
        let mut h = Harness::new();
        h.app.session.execute("solid.box", &json!({"length": 50, "width": 40, "height": 2, "corner": [0, 0, 0]})).unwrap();
        run_form(&mut h, "cam.cutting.setup");
        run_form(&mut h, "cam.cutting.profile");
        let setup = &h.app.session.doc.cam.setups[0];
        assert!(setup.cutting.is_some());
        assert_eq!(setup.operations.len(), 1);
        let generated = h.app.session.execute("cam.generate", &json!({})).unwrap();
        assert_eq!(generated["operations"][0]["ok"], true, "{generated}");
        // Editing it opens the same form, on its own operation.
        let id = setup.operations[0].id;
        let d = crate::dialogs_manufacture::for_operation(&h.app, id).unwrap();
        assert!(matches!(d.kind, Kind::Cam(Cam::Cutting(_))));
    }
}
