//! The Data Panel: the designs on this computer, by project. The app bar's `|||` button shows and
//! hides it, as a tab beside the Browser. Its folder is Documents/PureCAD unless another is chosen;
//! each folder in it is a project, picked from the list at the top. Inside a project it browses
//! folders, shows each design's picture, opens a design with a double click, makes a new project,
//! folder or design, and copies files in (Upload). Files the Parts library lists (designs, STEP
//! and mesh files) are what it shows. Built from kit pieces only.

use std::path::{Path, PathBuf};

use crate::SolveApp;
use crate::parts_library::{Entry, Kind, LibraryState};
use crate::ui_kit::{PartCard, PartCardSize, PartFace};
use solidcraft_theme::Tokens;

/// A folder's listing is read again after this long (ms), so files saved from elsewhere show up.
const RESCAN_MS: f64 = 15_000.0;
/// The project made in an empty data folder, so there is always one to save into.
const FIRST_PROJECT: &str = "My Project";
const SCROLL_BAR: f32 = 14.0;

/// What a listing brings back: the folder it read, its entries, and the projects.
type Listing = (PathBuf, Result<Vec<Entry>, String>, Vec<String>);

/// What a name being typed is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Naming {
    Project,
    Folder,
    Design,
}

#[derive(Default)]
pub struct DataState {
    entries: Vec<Entry>,
    projects: Vec<String>,
    error: Option<String>,
    filter: String,
    /// The card picked last (a click).
    selected: Option<PathBuf>,
    listed: Option<(PathBuf, f64)>,
    listing: Option<std::sync::mpsc::Receiver<Listing>>,
    /// The cards' pictures, drawn as the Parts library draws them.
    pictures: LibraryState,
    /// A new project, folder or design's name being typed.
    naming: Option<(Naming, String)>,
}

/// Documents/PureCAD, or the folder chosen instead.
pub(crate) fn root(app: &SolveApp) -> Option<PathBuf> {
    let chosen = app.preferences.data_folder.trim();
    if !chosen.is_empty() {
        return Some(PathBuf::from(chosen));
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|home| !home.is_empty())?;
    Some(PathBuf::from(home).join("Documents").join("PureCAD"))
}

/// A name that is one plain path part: no separators, no `..`, nothing a folder can't be called.
fn plain(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
}

/// The project shown: the remembered one while it is listed, else the first.
fn project(app: &SolveApp) -> Option<String> {
    let state = &app.data_panel;
    let remembered = app.preferences.data_project.trim();
    if state.projects.iter().any(|p| p == remembered) {
        Some(remembered.to_string())
    } else {
        state.projects.first().cloned().or_else(|| plain(remembered).then(|| remembered.to_string()))
    }
}

/// The folder shown: the project, and the folder browsed into inside it.
fn current(app: &SolveApp) -> Option<PathBuf> {
    let project = root(app)?.join(project(app)?);
    let sub = app.preferences.data_subfolder.trim();
    let inside = Path::new(sub).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    Some(if !sub.is_empty() && inside { project.join(sub) } else { project })
}

/// Read the data folder's projects (making the folder and a first project when there are none)
/// and the folder shown. Off the window thread: the folder may be a synced or network drive.
fn read(root: &Path, project: Option<String>, sub: &str) -> Listing {
    let _ = std::fs::create_dir_all(root);
    let mut projects: Vec<String> = std::fs::read_dir(root)
        .map(|read| {
            read.flatten()
                .filter(|item| item.path().is_dir())
                .map(|item| item.file_name().to_string_lossy().to_string())
                .filter(|name| !name.starts_with('.') && !name.starts_with('~'))
                .collect()
        })
        .unwrap_or_default();
    if projects.is_empty() && std::fs::create_dir_all(root.join(FIRST_PROJECT)).is_ok() {
        projects.push(FIRST_PROJECT.to_string());
    }
    projects.sort_by_key(|name| name.to_lowercase());
    let project = project.filter(|p| projects.contains(p)).or_else(|| projects.first().cloned());
    let Some(project) = project else {
        return (root.to_path_buf(), Err(format!("{}: no project", root.display())), projects);
    };
    let inside = Path::new(sub).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let dir = if !sub.is_empty() && inside { root.join(&project).join(sub) } else { root.join(&project) };
    let listing = crate::parts_library::list(&dir);
    (dir, listing, projects)
}

/// Read again when the folder shown changed or its listing is old.
fn refresh(app: &mut SolveApp, ctx: &egui::Context, force: bool) {
    let Some(root) = root(app) else { return };
    let dir = current(app).unwrap_or_else(|| root.clone());
    let now = crate::now_ms();
    let fresh = app.data_panel.listed.as_ref().is_some_and(|(d, at)| *d == dir && now - at < RESCAN_MS);
    if (fresh || app.data_panel.listing.is_some()) && !force {
        return;
    }
    app.data_panel.listed = Some((dir, now));
    let project = project(app);
    let sub = app.preferences.data_subfolder.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let repaint = ctx.clone();
    let (root_copy, project_copy, sub_copy) = (root.clone(), project.clone(), sub.clone());
    let spawned = std::thread::Builder::new().name("data panel".into()).spawn(move || {
        let _ = tx.send(read(&root_copy, project_copy, &sub_copy));
        repaint.request_repaint();
    });
    if spawned.is_ok() {
        app.data_panel.listing = Some(rx);
    } else {
        take_listing(app, read(&root, project, &sub));
    }
}

fn take_listing(app: &mut SolveApp, (dir, listing, projects): Listing) {
    app.data_panel.projects = projects;
    if app.preferences.data_project.is_empty()
        && let Some(first) = app.data_panel.projects.first()
    {
        app.preferences.data_project = first.clone();
    }
    // Moved on to another folder while this one was read: read that one. With no project at all
    // (the data folder can't be read), the error shows and waits for the next scheduled read.
    let shown = current(app);
    if shown.is_some() && shown.as_deref() != Some(dir.as_path()) {
        app.data_panel.listed = None;
        return;
    }
    match listing {
        Ok(entries) => {
            app.data_panel.error = None;
            app.data_panel.entries = entries;
        }
        Err(_) if !app.preferences.data_subfolder.is_empty() => {
            // The folder browsed into is gone: the project instead.
            app.preferences.data_subfolder.clear();
            app.data_panel.listed = None;
        }
        Err(e) => {
            app.data_panel.error = Some(e);
            app.data_panel.entries.clear();
        }
    }
}

/// Per frame: a listing that came in, the pictures, and a fresh read when one is due.
pub fn tick(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.preferences.data_open {
        return;
    }
    if let Some(rx) = &app.data_panel.listing
        && let Ok(listing) = rx.try_recv()
    {
        app.data_panel.listing = None;
        take_listing(app, listing);
    }
    crate::parts_library::tick_pictures(&mut app.data_panel.pictures, ctx);
    refresh(app, ctx, false);
}

/// Browse into `dir` (inside the project) and remember it.
fn enter(app: &mut SolveApp, ctx: &egui::Context, dir: &Path) {
    let Some(project) = root(app).zip(project(app)).map(|(root, project)| root.join(project)) else { return };
    app.preferences.data_subfolder = dir.strip_prefix(&project).map(|rel| rel.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    app.data_panel.entries.clear();
    app.data_panel.filter.clear();
    refresh(app, ctx, true);
}

fn switch_project(app: &mut SolveApp, ctx: &egui::Context, name: &str) {
    app.preferences.data_project = name.to_string();
    app.preferences.data_subfolder.clear();
    app.data_panel.entries.clear();
    app.data_panel.filter.clear();
    refresh(app, ctx, true);
}

/// Whether the app bar's `|||` button is there: a desktop build, outside the Start page.
pub(crate) fn available(app: &SolveApp) -> bool {
    !cfg!(target_arch = "wasm32") && !app.home.open
}

pub(crate) fn toggle(app: &mut SolveApp) {
    app.preferences.data_open = !app.preferences.data_open;
}

pub(crate) fn toggle_label(app: &SolveApp) -> &'static str {
    if app.preferences.data_open { tr!("data_panel.hide") } else { tr!("data_panel.show") }
}

/// The app bar's `|||` button: shows and hides the Data Panel. Returns whether it is there.
pub(crate) fn app_bar_toggle(app: &mut SolveApp, ui: &mut egui::Ui, rect: egui::Rect) -> bool {
    if !available(app) {
        return false;
    }
    let t = Tokens::get();
    let id = ui.scope_id().with("data_panel_toggle");
    let response = ui.interact(rect, id, egui::Sense::click());
    let label = toggle_label(app);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    crate::scenario::publish_handle("data:toggle", rect.center());
    crate::scenario::publish_rect("data:toggle", rect);
    if response.hovered() || response.has_focus() || app.preferences.data_open {
        ui.painter().rect_filled(rect, 4.0, t.app_bar_hover);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 4.0, egui::Stroke::new(1.0, t.app_bar_text), egui::StrokeKind::Inside);
    }
    crate::icons::paint_app_bar(ui.painter(), rect.shrink(4.0), "document_browser", 1.0);
    if response.on_hover_text(label).clicked() {
        ui.memory_mut(|memory| memory.request_focus(id));
        toggle(app);
    }
    true
}

/// The panel header's buttons: read again, choose another data folder, show the folder.
pub(crate) fn header_action(app: &mut SolveApp, id: &str) {
    match id {
        "refresh" => app.data_panel.listed = None,
        "choose-folder" => {
            let current = root(app).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
            app.pick_folder(&current, |app, path| {
                if let Some(path) = path {
                    app.preferences.data_folder = path;
                    app.preferences.data_project.clear();
                    app.preferences.data_subfolder.clear();
                    app.data_panel.entries.clear();
                    app.data_panel.listed = None;
                }
            });
        }
        "reveal" => reveal(app),
        _ => {}
    }
}

/// Open the folder shown in the system's file manager.
fn reveal(app: &mut SolveApp) {
    let Some(dir) = current(app) else { return };
    if let Some(open) = app.services.open_path.as_ref()
        && let Err(e) = open(&dir.to_string_lossy())
    {
        app.set_status(e, true);
    }
}

/// The header's status: how many items the folder shown holds.
pub(crate) fn status(app: &SolveApp) -> Option<String> {
    let n = app.data_panel.entries.len();
    root(app).map(|_| solidcraft_ui_text::format(if n == 1 { "parts_library.items_one" } else { "parts_library.items" }, &[("n", &n.to_string())]))
}

/// What the panel asked for this frame, done once it is drawn.
#[derive(Default)]
struct Acts {
    project: Option<String>,
    enter: Option<PathBuf>,
    open: Option<PathBuf>,
    insert: Option<PathBuf>,
    select: Option<PathBuf>,
    upload: bool,
    reveal: bool,
    named: Option<(Naming, String)>,
}

/// The shared panel's body.
pub(crate) fn shared_content(app: &mut SolveApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut acts = Acts::default();
    let top = ui.cursor().top();
    let t = Tokens::get();
    let inset = egui::Margin::symmetric(t.space_12 as i8, t.space_6 as i8);
    let natural = egui::Frame::NONE.inner_margin(inset).show(ui, |ui| crate::ui_kit::catalog_scope(ui, |ui| contents(app, ui, &mut acts))).inner;
    crate::panel_runtime::report_content_extent(ui, top, natural + 2.0 * t.space_6, true);
    take(app, &ctx, acts);
}

fn take(app: &mut SolveApp, ctx: &egui::Context, acts: Acts) {
    if let Some(name) = acts.project {
        switch_project(app, ctx, &name);
    }
    if let Some(dir) = acts.enter {
        enter(app, ctx, &dir);
    }
    if let Some(p) = acts.select {
        app.data_panel.selected = if app.data_panel.selected.as_ref() == Some(&p) { None } else { Some(p) };
    }
    if let Some(p) = acts.open {
        crate::home::open_recent(app, &p.to_string_lossy());
    }
    if let Some(p) = acts.insert
        && let Err(e) = crate::parts_library::insert(app, &p, cad_values::Vec3::ZERO)
    {
        app.set_status(e, true);
    }
    if acts.reveal {
        reveal(app);
    }
    if acts.upload {
        upload(app);
    }
    if let Some((naming, name)) = acts.named {
        make(app, ctx, naming, name.trim());
    }
}

/// Copy files picked from anywhere into the folder shown, as Upload does. A file already there by
/// that name is kept, and the copy is numbered.
fn upload(app: &mut SolveApp) {
    let Some(dir) = current(app) else { return };
    app.pick_files(tr!("data_panel.upload"), &[], move |app, paths| {
        let mut copied = 0;
        for path in paths {
            let from = PathBuf::from(&path);
            let Some(name) = from.file_name() else { continue };
            let target = free_name(&dir, &name.to_string_lossy());
            match std::fs::copy(&from, &target) {
                Ok(_) => copied += 1,
                Err(e) => app.set_status(format!("{}: {e}", from.display()), true),
            }
        }
        if copied > 0 {
            app.set_status(solidcraft_ui_text::format("data_panel.uploaded", &[("n", &copied.to_string())]), false);
        }
        app.data_panel.listed = None;
    });
}

/// `name` in `dir`, or `name (2)`, `name (3)`, ... where that is taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string());
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Make the project, folder or design that was named.
fn make(app: &mut SolveApp, ctx: &egui::Context, naming: Naming, name: &str) {
    if !plain(name) {
        app.set_status(tr!("data_panel.bad_name"), true);
        return;
    }
    let Some(root) = root(app) else { return };
    match naming {
        Naming::Project => match std::fs::create_dir_all(root.join(name)) {
            Ok(()) => switch_project(app, ctx, name),
            Err(e) => app.set_status(e.to_string(), true),
        },
        Naming::Folder => {
            let Some(dir) = current(app) else { return };
            match std::fs::create_dir(dir.join(name)) {
                Ok(()) => refresh(app, ctx, true),
                Err(e) => app.set_status(e.to_string(), true),
            }
        }
        Naming::Design => {
            let Some(dir) = current(app) else { return };
            let ext = solidcraft_engine::io::DESIGN_EXTS.first().copied().unwrap_or("sc");
            let path = free_name(&dir, &format!("{name}.{ext}"));
            if let Err(e) = app.run("file.new", serde_json::json!({ "name": name })) {
                app.set_status(e, true);
                return;
            }
            if let Err(e) = app.run("file.save_as", serde_json::json!({ "path": path.to_string_lossy() })) {
                app.set_status(e, true);
            }
            app.data_panel.listed = None;
        }
    }
}

/// The body: the project, Upload and New folder, a name being typed, the search, where in the
/// project, the cards and the folder's path. Returns its natural height.
fn contents(app: &mut SolveApp, ui: &mut egui::Ui, acts: &mut Acts) -> f32 {
    let t = Tokens::get();
    let top = ui.cursor().top();
    let Some(root) = root(app) else {
        ui.label(egui::RichText::new(tr!("data_panel.no_folder")).size(t.font_small).color(t.text_dim));
        return ui.cursor().top() - top;
    };
    project_row(app, ui, acts);
    ui.horizontal(|ui| {
        let upload = crate::ui_kit::button(ui, tr!("data_panel.upload"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("data:upload", upload.rect.center());
        if upload.clicked() {
            acts.upload = true;
        }
        let folder = crate::ui_kit::button(ui, tr!("data_panel.new_folder"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("data:new_folder", folder.rect.center());
        if folder.clicked() {
            app.data_panel.naming = Some((Naming::Folder, String::new()));
        }
        let design = crate::ui_kit::button(ui, tr!("data_panel.new_design"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("data:new_design", design.rect.center());
        if design.clicked() {
            app.data_panel.naming = Some((Naming::Design, String::new()));
        }
    });
    naming_row(app, ui, acts);
    crate::ui_kit::search_field(ui, egui::Id::unique("data_panel_search"), &mut app.data_panel.filter, tr!("data_panel.search"));
    let project = current(app);
    if let Some(here) = &project {
        breadcrumb(app, ui, &root, here, acts);
    }
    let room = ui.available_height() - t.control_height - t.space_8;
    let mut hidden = 0.0;
    if let Some(error) = app.data_panel.error.clone() {
        ui.label(egui::RichText::new(error).size(t.font_small).color(t.error));
    } else if app.data_panel.entries.is_empty() {
        let text = if app.data_panel.listing.is_some() { tr!("data_panel.reading") } else { tr!("data_panel.empty") };
        ui.label(egui::RichText::new(text).size(t.font_small).color(t.text_dim));
    } else {
        let filter = app.data_panel.filter.to_lowercase();
        let entries: Vec<Entry> =
            app.data_panel.entries.iter().filter(|e| filter.is_empty() || e.name.to_lowercase().contains(&filter)).cloned().collect();
        let entries = crate::parts_library::sorted(entries, app.preferences.library_sort);
        let out = egui::ScrollArea::vertical()
            .id_salt("data_panel_list")
            .max_height(room.max(t.control_height * 3.0))
            .auto_shrink([false, true])
            .show(ui, |ui| cards(app, ui, acts, &entries));
        hidden = (out.content_size.y - out.inner_rect.height()).max(0.0);
    }
    if let Some(here) = project {
        let shown = here.to_string_lossy().to_string();
        let r = ui
            .add(egui::Label::new(egui::RichText::new(&shown).size(t.font_small).color(t.text_dim)).truncate().sense(egui::Sense::click()))
            .on_hover_text(format!("{shown}\n{}", tr!("data_panel.reveal")));
        if r.clicked() {
            acts.reveal = true;
        }
    }
    ui.cursor().top() - top + hidden
}

/// The project list, with New project at its end.
fn project_row(app: &mut SolveApp, ui: &mut egui::Ui, acts: &mut Acts) {
    let projects = app.data_panel.projects.clone();
    let shown = project(app);
    let mut options: Vec<&str> = projects.iter().map(String::as_str).collect();
    let new_project = tr!("data_panel.new_project");
    options.push(new_project);
    let mut selected = shown.as_ref().and_then(|s| projects.iter().position(|p| p == s)).unwrap_or(0);
    let before = selected;
    crate::ui_kit::dropdown(ui, "data_panel_project", &mut selected, &options);
    if selected != before {
        if selected == projects.len() {
            app.data_panel.naming = Some((Naming::Project, String::new()));
        } else if let Some(name) = projects.get(selected) {
            acts.project = Some(name.clone());
        }
    }
}

/// The name of a new project, folder or design, with OK and Cancel; Enter is OK, Esc Cancel.
fn naming_row(app: &mut SolveApp, ui: &mut egui::Ui, acts: &mut Acts) {
    let Some((naming, mut name)) = app.data_panel.naming.take() else { return };
    let hint = match naming {
        Naming::Project => tr!("data_panel.project_name"),
        Naming::Folder => tr!("data_panel.folder_name"),
        Naming::Design => tr!("data_panel.design_name"),
    };
    let mut done = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        let (enter, _) = crate::ui_kit::text_field(ui, &mut name, hint);
        if enter || crate::ui_kit::button(ui, tr!("data_panel.create"), crate::ui_kit::Button::Primary).clicked() {
            done = true;
        }
        if crate::ui_kit::button(ui, tr!("ui.cancel"), crate::ui_kit::Button::Normal).clicked() {
            cancel = true;
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.esc_handled = true;
        cancel = true;
    }
    if done && !name.trim().is_empty() {
        acts.named = Some((naming, name));
    } else if !cancel {
        app.data_panel.naming = Some((naming, name));
    }
}

/// Up a level, then the project and the folders below it, and List or Cards on the right.
fn breadcrumb(app: &mut SolveApp, ui: &mut egui::Ui, root: &Path, here: &Path, acts: &mut Acts) {
    let t = Tokens::get();
    let Some(project) = project(app) else { return };
    let top = root.join(&project);
    let levels: Vec<String> =
        here.strip_prefix(&top).map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect()).unwrap_or_default();
    let mut list = app.preferences.data_list;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = t.space_4;
        if here != top {
            let up = crate::ui_kit::compact_button(ui, crate::ui_kit::MOVE_UP, tr!("parts_library.up"), true, false)
                .on_hover_text(tr!("parts_library.up"));
            crate::scenario::publish_handle("data:up", up.rect.center());
            if up.clicked() {
                acts.enter = here.parent().map(Path::to_path_buf).filter(|p| p.starts_with(&top)).or_else(|| Some(top.clone()));
            }
        }
        let dim = |s: &str| egui::RichText::new(s).size(t.font_small).color(t.text_dim);
        if ui.add(egui::Label::new(dim(&project)).sense(egui::Sense::click())).clicked() {
            acts.enter = Some(top.clone());
        }
        for level in &levels {
            ui.label(dim("/"));
            ui.label(egui::RichText::new(level).size(t.font_small).color(t.form_ink));
        }
    });
    let mut view = usize::from(list);
    if crate::ui_kit::segmented(
        ui,
        &mut view,
        &[tr!("data_panel.cards"), tr!("data_panel.list")],
        crate::ui_kit::Segments { targets: &["data:cards", "data:list"], ..Default::default() },
    ) {
        list = view == 1;
    }
    app.preferences.data_list = list;
}

/// The folder's cards (or rows), the open design marked.
fn cards(app: &mut SolveApp, ui: &mut egui::Ui, acts: &mut Acts, entries: &[Entry]) {
    let t = Tokens::get();
    let accent = crate::workspace::tab_accent(&t, "MODEL");
    let open = app.session.path.clone().map(PathBuf::from);
    let room = ui.available_width() - SCROLL_BAR;
    let size = PartCardSize::Medium;
    let columns = if app.preferences.data_list { 1 } else { size.columns_in(room) };
    let width = ((room - PartCardSize::gap() * (columns - 1) as f32) / columns as f32).max(t.space_24);
    for row in entries.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = PartCardSize::gap();
            for e in row {
                let badge = match e.kind {
                    Kind::Step => Some("STEP"),
                    Kind::Mesh => Some("MESH"),
                    _ => None,
                };
                let selected = app.data_panel.selected.as_ref() == Some(&e.path) || open.as_ref() == Some(&e.path);
                let r = if app.preferences.data_list {
                    let icon = match e.kind {
                        Kind::Folder => "folder",
                        Kind::Mesh => "mesh_body",
                        _ => "body",
                    };
                    ui.set_width(room);
                    crate::ui_kit::part_row(ui, &e.name, icon, badge, selected, accent)
                } else {
                    let id = if e.count == 1 { "parts_library.folder_parts_one" } else { "parts_library.folder_parts" };
                    let parts = solidcraft_ui_text::format(id, &[("n", &e.count.to_string())]);
                    let face = if e.kind == Kind::Folder {
                        PartFace::Folder { count: &parts }
                    } else {
                        let key = e.path.to_string_lossy().to_string();
                        PartFace::Part { picture: crate::parts_library::thumb(&mut app.data_panel.pictures, &key, e.stamp()), badge }
                    };
                    crate::ui_kit::part_card(ui, PartCard { name: &e.name, face, size, width, selected, dragging: false, accent })
                };
                crate::scenario::publish_handle(&format!("data:{}", e.name), r.rect.center());
                if e.kind == Kind::Folder {
                    if r.clicked() {
                        acts.enter = Some(e.path.clone());
                    }
                    continue;
                }
                if r.clicked() {
                    acts.select = Some(e.path.clone());
                }
                if r.double_clicked() {
                    acts.open = Some(e.path.clone());
                }
                let mut open_item = crate::ui_kit::Item::action("data:menu_open", tr!("parts_library.open"), "");
                open_item.aliases.push("data:menu_open".into());
                let insert = if e.kind == Kind::Design { tr!("parts_library.insert") } else { tr!("parts_library.import") };
                let mut insert_item = crate::ui_kit::Item::action("data:menu_insert", insert, "");
                insert_item.aliases.push("data:menu_insert".into());
                if let Some(picked) = crate::ui_kit::Menu::context_items(&r, &[open_item, insert_item]) {
                    match picked.id.as_str() {
                        "data:menu_open" => acts.open = Some(e.path.clone()),
                        "data:menu_insert" => acts.insert = Some(e.path.clone()),
                        _ => {}
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_is_one_plain_folder_name() {
        for good in ["Shop jigs", "Bracket v2", "Ünïcode"] {
            assert!(plain(good), "{good}");
        }
        for bad in ["", "  ", ".", "..", "a/b", "a\\b", "c:", "what?", "x\ny"] {
            assert!(!plain(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_taken_name_is_numbered() {
        let dir = std::env::temp_dir().join(format!("purecad-data-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "Part.sc"), dir.join("Part.sc"));
        std::fs::write(dir.join("Part.sc"), b"").unwrap();
        assert_eq!(free_name(&dir, "Part.sc"), dir.join("Part (2).sc"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_empty_data_folder_gets_a_first_project_and_lists_it() {
        let dir = std::env::temp_dir().join(format!("purecad-data-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (shown, listing, projects) = read(&dir, None, "");
        assert_eq!(projects, vec![FIRST_PROJECT.to_string()]);
        assert_eq!(shown, dir.join(FIRST_PROJECT));
        assert!(listing.unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
