//! An operation's contour selection, laid out as Fusion's: a list of chains, each picked on the
//! model as face contours (the loops round faces), a chain of edges (closed, or open and carried
//! on past its ends) or a silhouette (the outline of bodies seen along the tool), next to a
//! sketch's profiles. Each chain can be moved up or down, taken out, and opened for its options;
//! new picks go into the chain that is open, or start a chain of their own.
//!
//! The picks live in the operation's one pick input, so they show in the view as picked; this
//! groups them into chains. The engine reads the chains (`cmd/cam_chains.rs`).
use serde_json::{Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::cam::{CamChain, CamChainKind, ChainExtension, ChainLoops, ChainSide};

use crate::SolveApp;
use crate::selection::{BODIES, EDGES, FACES, PROFILES, SelInput};
use crate::ui_kit::{choice_row, expr_row};

/// What a chain is picked as; `Sketch` is a sketch's profiles, as before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChainKind {
    #[default]
    Sketch,
    Faces,
    Edges,
    Silhouette,
}

/// One row of the contour selection.
#[derive(Clone, Debug, Default)]
pub struct ChainForm {
    pub kind: ChainKind,
    pub name: String,
    /// Picked in this dialog.
    pub items: Vec<Sel>,
    /// A saved chain's picks, as the engine reads them back (an edited operation).
    pub saved: Vec<Value>,
    /// A silhouette's bodies by name; none: every body.
    pub bodies: Vec<String>,
    pub same_plane: bool,
    /// An index into [`ChainLoops::ALL`].
    pub loops: usize,
    /// An index into [`ChainSide::ALL`].
    pub side: usize,
    pub open: bool,
    pub reverse: bool,
    /// An index into [`ChainExtension::ALL`].
    pub extension: usize,
    pub start_extension: String,
    pub end_extension: String,
    pub tolerance: String,
    /// Made from picks in this dialog: it goes when they are all taken out.
    pub picked: bool,
    /// A closed chain's first picked edge has brought its loop (as Fusion's Chain does).
    pub looped: bool,
}

/// The contour selection: its chains, the one whose options are shown (new picks go into it),
/// and what a click picks.
#[derive(Clone, Debug, Default)]
pub struct Chains {
    pub list: Vec<ChainForm>,
    pub open: Option<usize>,
    pub mode: ChainKind,
    /// The chain open in its own window (Fusion's Face Contours, Chain and Silhouette), and the
    /// chain as it was before (none: made in the window, so Cancel takes it out).
    pub editing: Option<(usize, Option<ChainForm>)>,
}

const SIDES: [&str; 4] = ["Start outside", "Start inside", "Always outside", "Always inside"];
const EXTENSIONS: [&str; 3] = ["Tangent", "Closest boundary", "Parallel"];

/// An edited operation's chains, as the dialog shows them.
pub fn from_saved(app: &SolveApp, chains: &[CamChain]) -> Chains {
    let len = |v: f64| crate::dialogs_tool_library::shown_len(app, v);
    let list = chains
        .iter()
        .map(|c| {
            let mut f = ChainForm { name: c.name.clone(), ..Default::default() };
            match &c.kind {
                CamChainKind::FaceContours { faces, same_plane, loops, side } => {
                    f.kind = ChainKind::Faces;
                    f.saved = faces.iter().filter_map(|g| serde_json::to_value(g).ok()).collect();
                    f.same_plane = *same_plane;
                    f.loops = ChainLoops::ALL.iter().position(|l| l == loops).unwrap_or(0);
                    f.side = ChainSide::ALL.iter().position(|s| s == side).unwrap_or(0);
                }
                CamChainKind::Chain { edges, open, reverse, extension, start_extension, end_extension } => {
                    f.kind = ChainKind::Edges;
                    f.saved = edges.iter().filter_map(|g| serde_json::to_value(g).ok()).collect();
                    f.open = *open;
                    f.reverse = *reverse;
                    f.extension = ChainExtension::ALL.iter().position(|e| e == extension).unwrap_or(0);
                    f.start_extension = len(*start_extension);
                    f.end_extension = len(*end_extension);
                }
                CamChainKind::Silhouette { bodies, tolerance, loops, side } => {
                    f.kind = ChainKind::Silhouette;
                    f.bodies = bodies.clone();
                    f.tolerance = len(*tolerance);
                    f.loops = ChainLoops::ALL.iter().position(|l| l == loops).unwrap_or(0);
                    f.side = ChainSide::ALL.iter().position(|s| s == side).unwrap_or(0);
                }
            }
            f
        })
        .collect();
    Chains { list, open: None, mode: ChainKind::Sketch, editing: None }
}

fn kind_of(sel: &Sel) -> Option<ChainKind> {
    match sel {
        Sel::Profile { .. } => Some(ChainKind::Sketch),
        Sel::Face { .. } => Some(ChainKind::Faces),
        Sel::Edge { .. } => Some(ChainKind::Edges),
        Sel::Body { .. } => Some(ChainKind::Silhouette),
        _ => None,
    }
}

/// What a click picks in each mode: a sketch's profiles, edges and faces by default.
fn accept(mode: ChainKind) -> crate::selection::Accept {
    match mode {
        ChainKind::Sketch => PROFILES | EDGES | FACES,
        ChainKind::Faces => FACES,
        ChainKind::Edges => EDGES | PROFILES,
        ChainKind::Silhouette => BODIES,
    }
}

/// Groups the input's picks into chains: a pick taken out of the view leaves its chain (and a
/// chain left with nothing goes), and a new pick goes into the open chain of its kind or starts
/// one. The sketch's profiles all go into one row.
pub fn sync(app: &SolveApp, c: &mut Chains, input: &mut SelInput) {
    input.accept = accept(c.mode);
    for chain in &mut c.list {
        chain.items.retain(|s| input.items.contains(s));
    }
    let open = c.editing.as_ref().map(|e| e.0).or(c.open);
    let new: Vec<Sel> = input.items.iter().filter(|s| !c.list.iter().any(|ch| ch.items.contains(s))).cloned().collect();
    for sel in new {
        let Some(kind) = kind_of(&sel) else { continue };
        let target = match (kind, open) {
            (ChainKind::Sketch, _) => c.list.iter().position(|ch| ch.kind == ChainKind::Sketch),
            (k, Some(i)) if c.list.get(i).is_some_and(|ch| ch.kind == k) => Some(i),
            _ => None,
        };
        match target {
            Some(i) => {
                if let Some(ch) = c.list.get_mut(i) {
                    ch.items.push(sel);
                }
            }
            None => {
                let tolerance = crate::dialogs_tool_library::shown_len(app, 0.01);
                c.list.push(ChainForm { kind, items: vec![sel], picked: true, tolerance, ..Default::default() });
            }
        }
    }
    // A silhouette's picked bodies are its bodies.
    for ch in c.list.iter_mut().filter(|ch| ch.kind == ChainKind::Silhouette && !ch.items.is_empty()) {
        ch.bodies = ch.items.iter().filter_map(|s| if let Sel::Body { name } = s { Some(name.clone()) } else { None }).collect();
    }
    // A chain made of picks goes with its last pick; a saved one and an all-bodies silhouette stay.
    let editing = c.editing.as_ref().map(|e| e.0);
    let kept: Vec<bool> = c.list.iter().enumerate().map(|(i, ch)| Some(i) == editing || !(ch.picked && ch.items.is_empty())).collect();
    c.editing = c.editing.take().filter(|(i, _)| kept.get(*i).copied().unwrap_or(false)).map(|(i, b)| (kept[..i].iter().filter(|k| **k).count(), b));
    c.open = c.open.filter(|&o| kept.get(o).copied().unwrap_or(false)).map(|o| kept[..o].iter().filter(|k| **k).count());
    let mut k = kept.into_iter();
    c.list.retain(|_| k.next().unwrap_or(true));
    if c.open.is_some_and(|o| o >= c.list.len()) {
        c.open = None;
    }
}

/// As Fusion's Chain in Closed mode: the first edge picked into a closed chain (in its window,
/// or clicked straight into the list) brings the rest of its loop, so the whole chain shows picked.
pub fn close_loop(app: &mut SolveApp, c: &mut Chains, input: &mut SelInput, setup: Option<u64>) {
    for i in 0..c.list.len() {
        close_one(app, c, i, input, setup);
    }
}

/// [`close_loop`] for chain `i`: in its window, or an edge clicked straight into the list.
fn close_one(app: &mut SolveApp, c: &mut Chains, i: usize, input: &mut SelInput, setup: Option<u64>) {
    let Some(ch) = c.list.get_mut(i) else { return };
    if ch.items.is_empty() {
        ch.looped = false;
    }
    if ch.kind != ChainKind::Edges || ch.open || ch.looped || !ch.saved.is_empty() {
        return;
    }
    let [Sel::Edge { body, index, .. }] = ch.items.as_slice() else { return };
    let (body, index) = (body.clone(), *index);
    ch.looped = true;
    let mut args = json!({ "body": body, "edge": index });
    if let Some(setup) = setup {
        args["setup"] = json!(setup);
    }
    let Ok(reply) = app.session.execute("cam.chain.loop", &args) else { return };
    for e in reply["edges"].as_array().into_iter().flatten() {
        let (Some(i), Some(m)) = (e["index"].as_u64().and_then(|i| usize::try_from(i).ok()), e["mid"].as_array()) else { continue };
        if i == index {
            continue;
        }
        let at = |k: usize| m.get(k).and_then(Value::as_f64).unwrap_or_default();
        let sel = Sel::Edge { body: body.clone(), index: i, point: cad_values::Vec3::new(at(0), at(1), at(2)) };
        if !input.items.contains(&sel) {
            input.items.push(sel.clone());
        }
        ch.items.push(sel);
    }
}

/// The icon a chain's row shows: how it was picked.
fn kind_icon(kind: ChainKind) -> &'static str {
    match kind {
        ChainKind::Faces => "cam_face",
        ChainKind::Edges => "chain",
        ChainKind::Silhouette => "silhouette",
        ChainKind::Sketch => "sketch",
    }
}

/// Fusion's selection row: the field's name, a Select button (lit while it takes the clicks in
/// the view) and a cross that clears every pick and chain.
pub fn select_row(app: &SolveApp, ui: &mut egui::Ui, label: &str, active: bool, c: &mut Chains, input: &mut SelInput) -> bool {
    let t = solidcraft_theme::Tokens::get();
    let mut take = false;
    crate::ui_kit::row(ui, app.tr_label(label), |ui| {
        ui.horizontal(|ui| {
            let text = format!("      {}", app.tr_label("Select"));
            let pressed = ui.add(egui::Button::selectable(active, text).min_size(egui::vec2(t.control_height * 3.0, t.control_height)));
            let side = t.form_icon_size * 0.8;
            let icon = egui::Rect::from_center_size(
                egui::pos2(pressed.rect.left() + t.space_8 + side / 2.0, pressed.rect.center().y),
                egui::vec2(side, side),
            );
            crate::icons::paint_icon(ui.painter(), icon, "select", 1.0);
            take = pressed.clicked();
            let any = !input.items.is_empty() || !c.list.is_empty();
            let clear = ui.add_enabled(any, egui::Button::new("×").frame(false).min_size(egui::vec2(t.control_height, t.control_height)));
            crate::ui_kit::Container::tooltip(&clear, app.tr_label("Clear"));
            if clear.clicked() {
                input.items.clear();
                c.list.clear();
                c.open = None;
                c.editing = None;
            }
        });
    });
    take
}

fn label(app: &SolveApp, list: &[ChainForm], i: usize) -> String {
    let Some(ch) = list.get(i) else { return String::new() };
    if !ch.name.trim().is_empty() {
        return ch.name.trim().to_string();
    }
    // Numbered within its kind, as Fusion's "Closed Chain 1".
    let n = list[..i].iter().filter(|o| o.kind == ch.kind && o.open == ch.open).count() + 1;
    match ch.kind {
        ChainKind::Sketch => format!("{} ({})", app.tr_label("Sketch profiles"), ch.items.len()),
        ChainKind::Faces => format!("{} {n}", app.tr_label("Face contours")),
        ChainKind::Edges if ch.open => format!("{} {n}", app.tr_label("Open chain")),
        ChainKind::Edges => format!("{} {n}", app.tr_label("Closed chain")),
        ChainKind::Silhouette => format!("{} {n}", app.tr_label("Silhouette")),
    }
}

/// The contour selection's rows: Fusion's Face contours, Chain and Silhouette buttons (each opens
/// its window), the chains with their buttons, and the window of the chain being edited, beside
/// the operation's card (`beside`, its rect).
pub fn rows(app: &SolveApp, ui: &mut egui::Ui, c: &mut Chains, input: &mut SelInput, open_chains: bool, beside: Option<egui::Rect>) -> bool {
    let enter = false;
    let t = solidcraft_theme::Tokens::get();
    // Fusion's selection box: the list of chains, and under it the toolbar: a button for each
    // way to pick (each opens its window), then move up, move down, remove and edit for the
    // chain selected in the list.
    let start = ui.cursor().min;
    let backdrop = ui.painter().add(egui::Shape::Noop);
    ui.add_space(t.space_4);
    let mut action: Option<(usize, i32)> = None;
    let width = ui.available_width() - t.space_8;
    // Each chain a row as Fusion's: the icon of how it was picked, its name, left-aligned; the
    // chosen one filled.
    for i in 0..c.list.len() {
        let text = label(app, &c.list, i);
        let selected = c.open == Some(i);
        let icon = c.list.get(i).map_or("sketch", |ch| kind_icon(ch.kind));
        ui.horizontal(|ui| {
            ui.add_space(t.space_4);
            let size = egui::vec2(width.max(t.control_height * 3.0), t.control_height);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let fill = if selected {
                Some(t.accent_soft)
            } else if response.hovered() {
                Some(t.hover)
            } else {
                None
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(rect, t.radius_sm, fill);
            }
            let side = t.form_icon_size;
            let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + t.space_8 + side / 2.0, rect.center().y), egui::vec2(side, side));
            crate::icons::paint_icon(ui.painter(), icon_rect, icon, 1.0);
            ui.painter().text(
                egui::pos2(icon_rect.right() + t.space_8, rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                egui::FontId::proportional(t.font_label),
                t.form_ink,
            );
            if response.clicked() {
                c.open = if selected { None } else { Some(i) };
            }
        });
    }
    if c.list.is_empty() {
        // An empty list keeps its height, as Fusion's.
        ui.add_space(t.control_height);
    }
    let size = egui::vec2(t.control_height, t.control_height);
    let free = c.editing.is_none();
    ui.horizontal(|ui| {
        ui.add_space(t.space_4);
        let kinds: &[(ChainKind, &str, &str)] = if open_chains {
            &[
                (ChainKind::Faces, "cam_face", "Face contours"),
                (ChainKind::Edges, "chain", "Chain"),
                (ChainKind::Silhouette, "silhouette", "Silhouette"),
            ]
        } else {
            &[(ChainKind::Faces, "cam_face", "Face contours"), (ChainKind::Edges, "chain", "Chain")]
        };
        for &(mode, icon, text) in kinds {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let pressed = ui.add_enabled_ui(free, |ui| crate::ui_kit::full_colour_icon_button_at(ui, rect, icon, app.tr_label(text))).inner;
            crate::ui_kit::Container::tooltip(&pressed, app.tr_label(mode_tip(mode)));
            if pressed.clicked() && free {
                let tolerance = crate::dialogs_tool_library::shown_len(app, 0.01);
                c.list.push(ChainForm { kind: mode, picked: true, tolerance, ..Default::default() });
                c.open = Some(c.list.len() - 1);
                c.editing = Some((c.list.len() - 1, None));
            }
        }
        ui.add_space(t.space_8);
        let at = c.open.filter(|i| *i < c.list.len());
        let editable = at.and_then(|i| c.list.get(i)).is_some_and(|ch| ch.kind != ChainKind::Sketch);
        for (glyph, tip, enabled, step) in [
            ("↑", "Move up", at.is_some_and(|i| i > 0), -1),
            ("↓", "Move down", at.is_some_and(|i| i + 1 < c.list.len()), 1),
            ("×", "Remove", at.is_some(), 0),
            ("⚙", "Edit", editable, 2),
        ] {
            // Plain glyphs, as Fusion's arrows, cross and gear: no box round them.
            let pressed =
                ui.add_enabled(enabled && free, egui::Button::new(egui::RichText::new(glyph).size(t.font_label * 1.3)).frame(false).min_size(size));
            crate::ui_kit::Container::tooltip(&pressed, app.tr_label(tip));
            if pressed.clicked()
                && let Some(i) = at
            {
                action = Some((i, step));
            }
        }
    });
    ui.add_space(t.space_4);
    let rect = egui::Rect::from_min_max(start, egui::pos2(start.x + width + t.space_8, ui.min_rect().bottom()));
    ui.painter().set(
        backdrop,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect, t.control_radius, t.control_fill),
            egui::Shape::rect_stroke(rect, t.control_radius, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside),
        ]),
    );
    match action {
        Some((i, 0)) => {
            let gone = c.list.remove(i);
            input.items.retain(|s| !gone.items.contains(s));
            c.open = match c.open {
                Some(o) if o == i => None,
                Some(o) if o > i => Some(o - 1),
                o => o,
            };
        }
        Some((i, 2)) => {
            c.open = Some(i);
            c.editing = Some((i, c.list.get(i).cloned()));
        }
        Some((i, d)) => {
            let j = if d < 0 { i.saturating_sub(1) } else { (i + 1).min(c.list.len() - 1) };
            c.list.swap(i, j);
            if c.open == Some(i) {
                c.open = Some(j);
            } else if c.open == Some(j) {
                c.open = Some(i);
            }
        }
        None => {}
    }
    // What a click picks follows the chain being edited.
    c.mode = c.editing.as_ref().and_then(|(i, _)| c.list.get(*i)).map_or(ChainKind::Sketch, |ch| ch.kind);
    input.accept = accept(c.mode);
    if c.editing.is_some() {
        chain_window(app, ui.ctx(), c, input, open_chains, beside);
    }
    enter
}

/// The window of the chain being edited, as Fusion's Face Contours, Chain and Silhouette: its
/// name, what is picked, and its options; OK keeps it, Cancel puts it back as it was.
fn chain_window(app: &SolveApp, ctx: &egui::Context, c: &mut Chains, input: &mut SelInput, open_chains: bool, beside: Option<egui::Rect>) {
    let Some((index, backup)) = c.editing.clone() else { return };
    let Some(ch) = c.list.get_mut(index) else {
        c.editing = None;
        return;
    };
    let t = solidcraft_theme::Tokens::get();
    let title = match ch.kind {
        ChainKind::Sketch => "Sketch profiles",
        ChainKind::Faces => "Face contours",
        ChainKind::Edges => "Chain",
        ChainKind::Silhouette => "Silhouette",
    };
    let title = app.tr_label(title).to_uppercase();
    // Beside the operation's card, on its left and lower down, as Fusion opens it.
    let at = beside.map_or(egui::pos2(t.space_24 * 20.0, t.space_24 * 10.0), |r| egui::pos2(r.left() - t.space_12, r.top() + r.height() * 0.45));
    let loops: Vec<&str> = ["All loops", "Outer loops", "Inner loops"].iter().map(|l| app.tr_label(l)).collect();
    let sides: Vec<&str> = SIDES.iter().map(|s| app.tr_label(s)).collect();
    let (closed, action) = crate::ui_kit::Window::new(egui::Id::unique("sc_cam_chain_window"), "cam_2d_contour", &title)
        .placed(egui::Align2::RIGHT_TOP, at)
        .fields()
        .actions(app.tr_label("OK"), app.tr_label("Cancel"), None)
        .show(ctx, true, |ui| {
            crate::ui_kit::text_row(ui, "Name", &mut ch.name, "");
            // What is picked: a click in the view adds to it; × takes it all out.
            let picked = ch.items.len() + ch.saved.len();
            let what = match (ch.kind, picked) {
                (ChainKind::Silhouette, 0) if ch.bodies.is_empty() => app.tr_label("Setup model").to_string(),
                (_, 0) => app.tr_label("Select").to_string(),
                (ChainKind::Faces, n) => format!("{n} {}", app.tr_label(if n == 1 { "Face" } else { "Faces" })),
                (ChainKind::Edges, n) => format!("{n} {}", app.tr_label(if n == 1 { "Edge" } else { "Edges" })),
                (_, n) => format!("{n} {}", app.tr_label(if n == 1 { "Body" } else { "Bodies" })),
            };
            let label = if ch.kind == ChainKind::Silhouette { "Bodies" } else { "Selection" };
            crate::ui_kit::row(ui, app.tr_label(label), |ui| {
                ui.horizontal(|ui| {
                    let _ = crate::ui_kit::button(ui, format!("↖ {what}"), crate::ui_kit::Button::SmallSelected);
                    if picked > 0 && crate::ui_kit::button(ui, "×", crate::ui_kit::Button::Small).clicked() {
                        input.items.retain(|s| !ch.items.contains(s));
                        ch.items.clear();
                        ch.saved.clear();
                        ch.bodies.clear();
                    }
                });
            });
            let segments = crate::ui_kit::Segments { compact: true, ..Default::default() };
            match ch.kind {
                ChainKind::Sketch => {}
                ChainKind::Faces => {
                    crate::ui_kit::row(ui, app.tr_label("Select same plane faces"), |ui| ui.checkbox(&mut ch.same_plane, ""));
                    crate::ui_kit::row(ui, app.tr_label("Loops"), |ui| crate::ui_kit::segmented(ui, &mut ch.loops, &loops, segments));
                    choice_row(ui, "Side", "cam_chain_side", &mut ch.side, &sides);
                }
                ChainKind::Edges => {
                    let modes = [app.tr_label("Closed chain"), app.tr_label("Open chain")];
                    let mut mode = usize::from(ch.open && open_chains);
                    if open_chains {
                        crate::ui_kit::row(ui, app.tr_label("Mode"), |ui| crate::ui_kit::segmented(ui, &mut mode, &modes, segments));
                    }
                    ch.open = mode == 1;
                    if ch.open {
                        let ext: Vec<&str> = EXTENSIONS.iter().map(|e| app.tr_label(e)).collect();
                        choice_row(ui, "Extension Method", "cam_chain_ext", &mut ch.extension, &ext);
                        let mut kind = 0;
                        choice_row(ui, "Extension Type", "cam_chain_ext_kind", &mut kind, &[app.tr_label("Distance")]);
                        expr_row(ui, "Start Extension Length", &mut ch.start_extension);
                        expr_row(ui, "End Extension Length", &mut ch.end_extension);
                    }
                    crate::ui_kit::row(ui, app.tr_label("Reverse"), |ui| ui.checkbox(&mut ch.reverse, ""));
                }
                ChainKind::Silhouette => {
                    let mut all = ch.items.is_empty() && ch.bodies.is_empty();
                    crate::ui_kit::row(ui, app.tr_label("Select setup model"), |ui| ui.checkbox(&mut all, ""));
                    if all && !ch.items.is_empty() {
                        input.items.retain(|s| !ch.items.contains(s));
                        ch.items.clear();
                        ch.bodies.clear();
                    }
                    expr_row(ui, "Tolerance", &mut ch.tolerance);
                    crate::ui_kit::row(ui, app.tr_label("Loops"), |ui| crate::ui_kit::segmented(ui, &mut ch.loops, &loops, segments));
                    choice_row(ui, "Side", "cam_chain_side", &mut ch.side, &sides);
                }
            }
        });
    // The header's × closes it as Cancel does.
    let cancelled = action == crate::ui_kit::Action::Cancel || (closed && action != crate::ui_kit::Action::Ok);
    if action == crate::ui_kit::Action::Ok {
        c.editing = None;
        // A chain made here with nothing picked is no chain (a silhouette of the setup model is).
        if c.list.get(index).is_some_and(|ch| ch.kind != ChainKind::Silhouette && ch.items.is_empty() && ch.saved.is_empty()) {
            c.list.remove(index);
            c.open = None;
        }
    } else if cancelled {
        c.editing = None;
        match backup {
            // Made in the window: it goes, with its picks.
            None => {
                let gone = c.list.remove(index);
                input.items.retain(|s| !gone.items.contains(s));
                c.open = None;
            }
            // Edited: as it was, with its picks.
            Some(before) => {
                if let Some(ch) = c.list.get_mut(index) {
                    input.items.retain(|s| !ch.items.contains(s));
                    input.items.extend(before.items.iter().cloned());
                    *ch = before;
                }
            }
        }
    }
}

fn mode_tip(mode: ChainKind) -> &'static str {
    match mode {
        ChainKind::Faces => "Pick faces: the loops round them are cut",
        ChainKind::Edges => "Pick edges: joined into a chain, closed or open",
        ChainKind::Silhouette => "Pick bodies: their outline seen along the tool is cut",
        ChainKind::Sketch => "",
    }
}

/// The chains as the engine takes them (`chains`); the sketch's profiles go as before.
pub fn args(app: &SolveApp, c: &Chains) -> Result<Vec<Value>, String> {
    let mm = |label: &str, text: &str| -> Result<f64, String> {
        if text.trim().is_empty() {
            return Ok(0.0);
        }
        crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0)
            .ok_or_else(|| format!("{}: {text}", app.tr_label(label)))
    };
    let mut out = Vec::new();
    for ch in &c.list {
        let mut refs = ch.saved.clone();
        for sel in &ch.items {
            if matches!(sel, Sel::Face { .. } | Sel::Edge { .. }) {
                refs.push(crate::dialogs::construct_ref(app, sel)?);
            }
        }
        let loops = ["all", "outer", "inner"].get(ch.loops).copied().unwrap_or("all");
        let side = ["start_outside", "start_inside", "always_outside", "always_inside"].get(ch.side).copied().unwrap_or("start_outside");
        let name = ch.name.trim();
        let v = match ch.kind {
            ChainKind::Sketch => continue,
            ChainKind::Faces => {
                json!({"chain": "face_contours", "name": name, "faces": refs, "same_plane": ch.same_plane, "loops": loops, "side": side})
            }
            ChainKind::Edges => {
                let extension = ["tangent", "closest_boundary", "parallel"].get(ch.extension).copied().unwrap_or("tangent");
                let (start, end) = (mm("Start extension", &ch.start_extension)?, mm("End extension", &ch.end_extension)?);
                json!({
                    "chain": "chain", "name": name, "edges": refs, "open": ch.open, "reverse": ch.reverse,
                    "extension": extension, "start_extension": start, "end_extension": end,
                })
            }
            ChainKind::Silhouette => {
                let tolerance = mm("Tolerance", &ch.tolerance)?;
                json!({"chain": "silhouette", "name": name, "bodies": ch.bodies, "tolerance": if tolerance > 0.0 { tolerance } else { 0.01 }, "loops": loops, "side": side})
            }
        };
        out.push(v);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Harness;

    /// A chain's window stays open frame after frame until OK or Cancel (it once shut on its
    /// first frame).
    #[test]
    fn a_chain_window_stays_open_until_ok_or_cancel() {
        let h = Harness::new();
        let mut c = Chains::default();
        c.list.push(ChainForm { kind: ChainKind::Silhouette, picked: true, ..Default::default() });
        c.editing = Some((0, None));
        let mut input = SelInput::new("ui.cam.geometry", crate::selection::PROFILES, true);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let mut out = ctx.run_ui(Default::default(), |ui| chain_window(&h.app, ui.ctx(), &mut c, &mut input, true, None));
            // No painter takes the frame's textures here.
            out.textures_delta.clear();
        }
        assert!(c.editing.is_some());
        assert_eq!(c.list.len(), 1);
    }
}
