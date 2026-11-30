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
use crate::ui_kit::{choice_row, expr_row, text_row};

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
}

/// The contour selection: its chains, the one whose options are shown (new picks go into it),
/// and what a click picks.
#[derive(Clone, Debug, Default)]
pub struct Chains {
    pub list: Vec<ChainForm>,
    pub open: Option<usize>,
    pub mode: ChainKind,
}

const LOOPS: [&str; 3] = ["All loops", "Outer loops", "Inner loops"];
const SIDES: [&str; 4] = ["Start outside", "Start inside", "Always outside", "Always inside"];
const EXTENSIONS: [&str; 3] = ["Tangent", "Closest boundary", "Parallel"];

/// An edited operation's chains, as the dialog shows them.
pub fn from_saved(app: &SolveApp, chains: &[CamChain]) -> Chains {
    let len = |v: f64| crate::dialogs_tool_library::shown(app, v);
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
    Chains { list, open: None, mode: ChainKind::Sketch }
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
    let open = c.open;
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
                let tolerance = crate::dialogs_tool_library::shown(app, 0.01);
                c.list.push(ChainForm { kind, items: vec![sel], picked: true, tolerance, ..Default::default() });
            }
        }
    }
    // A silhouette's picked bodies are its bodies.
    for ch in c.list.iter_mut().filter(|ch| ch.kind == ChainKind::Silhouette && !ch.items.is_empty()) {
        ch.bodies = ch.items.iter().filter_map(|s| if let Sel::Body { name } = s { Some(name.clone()) } else { None }).collect();
    }
    // A chain made of picks goes with its last pick; a saved one and an all-bodies silhouette stay.
    let kept: Vec<bool> = c.list.iter().map(|ch| !(ch.picked && ch.items.is_empty())).collect();
    c.open = c.open.filter(|&o| kept.get(o).copied().unwrap_or(false)).map(|o| kept[..o].iter().filter(|k| **k).count());
    let mut k = kept.into_iter();
    c.list.retain(|_| k.next().unwrap_or(true));
    if c.open.is_some_and(|o| o >= c.list.len()) {
        c.open = None;
    }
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

/// The contour selection's rows: what a click picks, the chains with their buttons, and the open
/// chain's options. `open_chains`: whether a chain may be open (a contour; a pocket clears
/// closed outlines only).
pub fn rows(app: &SolveApp, ui: &mut egui::Ui, c: &mut Chains, input: &mut SelInput, open_chains: bool) -> bool {
    let mut enter = false;
    let t = solidcraft_theme::Tokens::get();
    // What a click picks: Fusion's Face contours, Chain and Silhouette buttons. Pressed again,
    // back to profiles, edges and faces.
    ui.horizontal_wrapped(|ui| {
        for (mode, text) in [(ChainKind::Faces, "Face contours"), (ChainKind::Edges, "Chain"), (ChainKind::Silhouette, "Silhouette")] {
            let style = if c.mode == mode { crate::ui_kit::Button::SmallSelected } else { crate::ui_kit::Button::Small };
            let pressed = crate::ui_kit::button(ui, app.tr_label(text), style);
            crate::ui_kit::Container::tooltip(&pressed, app.tr_label(mode_tip(mode)));
            if pressed.clicked() {
                c.mode = if c.mode == mode { ChainKind::Sketch } else { mode };
                input.accept = accept(c.mode);
                // A new kind of pick starts a new chain.
                if c.open.is_some_and(|i| c.list.get(i).is_none_or(|ch| ch.kind != c.mode)) {
                    c.open = None;
                }
            }
        }
        // Every body's silhouette, without picking any.
        if c.mode == ChainKind::Silhouette
            && !c.list.iter().any(|ch| ch.kind == ChainKind::Silhouette && ch.items.is_empty() && ch.bodies.is_empty())
            && crate::ui_kit::button(ui, app.tr_label("All bodies"), crate::ui_kit::Button::Small).clicked()
        {
            c.list.push(ChainForm { kind: ChainKind::Silhouette, tolerance: crate::dialogs_tool_library::shown(app, 0.01), ..Default::default() });
            c.open = Some(c.list.len() - 1);
        }
    });
    if c.list.is_empty() {
        crate::ui_kit::text(ui, app.tr_label("Pick profiles, edges or faces in the view"), crate::ui_kit::Text::Hint("cam_chains_empty"));
        return enter;
    }
    let mut action: Option<(usize, i32)> = None;
    for i in 0..c.list.len() {
        let text = label(app, &c.list, i);
        let selected = c.open == Some(i);
        ui.horizontal(|ui| {
            let row = egui::vec2((ui.available_width() - t.control_height * 4.5).max(t.control_height * 3.0), t.control_height);
            if ui.add_sized(row, egui::Button::selectable(selected, text)).clicked() {
                c.open = if selected { None } else { Some(i) };
            }
            for (glyph, tip, enabled, step) in [("↑", "Move up", i > 0, -1), ("↓", "Move down", i + 1 < c.list.len(), 1), ("×", "Remove", true, 0)] {
                let pressed = crate::ui_kit::button(ui, glyph, crate::ui_kit::Button::Enabled(enabled));
                crate::ui_kit::Container::tooltip(&pressed, app.tr_label(tip));
                if pressed.clicked() {
                    action = Some((i, step));
                }
            }
        });
    }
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
    // The open chain's options, as Fusion's Face Contours, Chain and Silhouette dialogs.
    if let Some(ch) = c.open.and_then(|i| c.list.get_mut(i)) {
        let title = match ch.kind {
            ChainKind::Sketch => "Sketch profiles",
            ChainKind::Faces => "Face contours",
            ChainKind::Edges => "Chain",
            ChainKind::Silhouette => "Silhouette",
        };
        crate::ui_kit::section(ui, "cam_chain_options", title, true, |ui| {
            if ch.kind != ChainKind::Sketch {
                enter |= text_row(ui, "Name", &mut ch.name, "").0;
            }
            let loops: Vec<&str> = LOOPS.iter().map(|l| app.tr_label(l)).collect();
            let sides: Vec<&str> = SIDES.iter().map(|s| app.tr_label(s)).collect();
            match ch.kind {
                ChainKind::Sketch => {}
                ChainKind::Faces => {
                    crate::ui_kit::row(ui, app.tr_label("Select same plane"), |ui| ui.checkbox(&mut ch.same_plane, ""));
                    choice_row(ui, "Loops", "cam_chain_loops", &mut ch.loops, &loops);
                    choice_row(ui, "Side", "cam_chain_side", &mut ch.side, &sides);
                }
                ChainKind::Edges => {
                    let modes = [app.tr_label("Closed"), app.tr_label("Open")];
                    let mut mode = usize::from(ch.open && open_chains);
                    if open_chains {
                        choice_row(ui, "Mode", "cam_chain_mode", &mut mode, &modes);
                    }
                    ch.open = mode == 1;
                    if ch.open {
                        let ext: Vec<&str> = EXTENSIONS.iter().map(|e| app.tr_label(e)).collect();
                        choice_row(ui, "Extension type", "cam_chain_ext", &mut ch.extension, &ext);
                        enter |= expr_row(ui, "Start extension", &mut ch.start_extension);
                        enter |= expr_row(ui, "End extension", &mut ch.end_extension);
                    }
                    crate::ui_kit::row(ui, app.tr_label("Reverse"), |ui| ui.checkbox(&mut ch.reverse, ""));
                }
                ChainKind::Silhouette => {
                    let mut all = ch.items.is_empty() && ch.bodies.is_empty();
                    crate::ui_kit::row(ui, app.tr_label("Select all bodies"), |ui| ui.checkbox(&mut all, ""));
                    if all && !ch.items.is_empty() {
                        input.items.retain(|s| !ch.items.contains(s));
                        ch.items.clear();
                        ch.bodies.clear();
                    }
                    enter |= expr_row(ui, "Tolerance", &mut ch.tolerance);
                    choice_row(ui, "Loops", "cam_chain_loops", &mut ch.loops, &loops);
                    choice_row(ui, "Side", "cam_chain_side", &mut ch.side, &sides);
                }
            }
        });
    }
    enter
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
        crate::prefs::parse_length_mm(text, crate::prefs::unit_scale(&app.session.doc.units).0).ok_or_else(|| format!("{}: {text}", app.tr_label(label)))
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
            ChainKind::Faces => json!({"chain": "face_contours", "name": name, "faces": refs, "same_plane": ch.same_plane, "loops": loops, "side": side}),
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
