//! New…: "What do you want to create?" with a card each for a design (in the units it asks for),
//! a drawing of the open design and an import. Ctrl+N, File › New… and the + beside the document
//! tabs open it; File › New Design still makes a design at once.

use crate::SolveApp;
use solidcraft_ui_kit as ui_kit;

/// The units the window offers, inches first (PureCAD's default).
const UNITS: [&str; 5] = ["in", "mm", "cm", "m", "ft"];

/// What the window would create.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Design,
    Drawing,
    Import,
}

const KINDS: [Kind; 3] = [Kind::Design, Kind::Drawing, Kind::Import];

/// The window's state, kept while it is open and for its next opening.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub open: bool,
    pub kind: Kind,
    /// The units a new design starts in; empty: Units of new designs.
    pub units: String,
    /// Whether the units chosen here also become Units of new designs.
    pub remember: bool,
}

/// Open the window with the units of new designs chosen.
pub fn open(app: &mut SolveApp) {
    if app.file_picker_busy() {
        return;
    }
    app.new_chooser.open = true;
    app.new_chooser.units = app.preferences.default_units.clone();
    app.new_chooser.remember = false;
    if app.new_chooser.kind == Kind::Drawing && !app.session.doc.has_something_to_draw() {
        app.new_chooser.kind = Kind::Design;
    }
}

fn paint_design(p: &egui::Painter, rect: egui::Rect) {
    ui_kit::paint_navigation_cube(p, rect);
}

fn paint_drawing(p: &egui::Painter, rect: egui::Rect) {
    let t = solidcraft_theme::Tokens::get();
    let h = rect.height() * 0.78;
    let sheet = egui::Rect::from_center_size(rect.center(), egui::vec2(h * 1.4, h));
    let line = egui::Stroke::new(1.3, t.figure_line);
    p.rect(sheet, 2.0, t.navigator_face, line, egui::StrokeKind::Inside);
    let block = egui::Rect::from_min_max(sheet.right_bottom() - egui::vec2(sheet.width() * 0.34, sheet.height() * 0.2), sheet.right_bottom());
    p.rect_stroke(block, 0.0, line, egui::StrokeKind::Inside);
    let view = egui::Rect::from_min_size(
        sheet.min + egui::vec2(sheet.width() * 0.12, sheet.height() * 0.16),
        egui::vec2(sheet.width() * 0.3, sheet.height() * 0.4),
    );
    p.rect_stroke(view, 0.0, line, egui::StrokeKind::Inside);
    let side = view.translate(egui::vec2(view.width() * 1.35, 0.0));
    p.rect_stroke(side, 0.0, line, egui::StrokeKind::Inside);
}

fn paint_import(p: &egui::Painter, rect: egui::Rect) {
    let t = solidcraft_theme::Tokens::get();
    let line = egui::Stroke::new(1.5, t.figure_line);
    let s = rect.height() * 0.36;
    let tray = rect.center() + egui::vec2(0.0, s * 0.55);
    p.add(egui::Shape::line(
        vec![tray + egui::vec2(-s, -s * 0.35), tray + egui::vec2(-s, s * 0.35), tray + egui::vec2(s, s * 0.35), tray + egui::vec2(s, -s * 0.35)],
        line,
    ));
    let top = rect.center() - egui::vec2(0.0, s * 1.1);
    let tip = tray + egui::vec2(0.0, s * 0.05);
    p.line_segment([top, tip], egui::Stroke::new(1.8, t.accent));
    p.add(egui::Shape::convex_polygon(
        vec![tip + egui::vec2(0.0, s * 0.1), tip + egui::vec2(-s * 0.35, -s * 0.35), tip + egui::vec2(s * 0.35, -s * 0.35)],
        t.accent,
        egui::Stroke::NONE,
    ));
}

/// Draw the window while it is open, and create what it was asked for.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.new_chooser.open {
        return;
    }
    let can_draw = app.session.doc.has_something_to_draw();
    let title = solidcraft_ui_text::tr_by_id("new_chooser.title");
    let (closed, action) = ui_kit::Window::new(egui::Id::unique("pc_new_chooser"), "new", title)
        .cards(2.2)
        .actions("new_chooser.create", "ui.cancel", None)
        .show(ctx, true, |ui| {
            let t = solidcraft_theme::Tokens::get();
            ui_kit::text(ui, solidcraft_ui_text::tr_by_id("new_chooser.heading"), ui_kit::Text::Heading("new_chooser_heading"));
            let options = [
                ui_kit::PictureChoice { key: "design", label: solidcraft_ui_text::tr_by_id("new_chooser.design"), figure: paint_design },
                ui_kit::PictureChoice { key: "drawing", label: solidcraft_ui_text::tr_by_id("new_chooser.drawing"), figure: paint_drawing },
                ui_kit::PictureChoice { key: "import", label: solidcraft_ui_text::tr_by_id("new_chooser.import"), figure: paint_import },
            ];
            let selected = KINDS.iter().position(|k| *k == app.new_chooser.kind).unwrap_or_default();
            if let Some(index) = ui_kit::settings_picture_choices_sized(
                ui,
                "new_chooser",
                "",
                &options,
                selected,
                true,
                ui_kit::PictureChoiceSize { width: t.space_24 * 6.0, aspect: 178.0 / 115.0, caption: true },
            ) && let Some(kind) = KINDS.get(index)
            {
                app.new_chooser.kind = if *kind == Kind::Drawing && !can_draw { app.new_chooser.kind } else { *kind };
            }
            ui.add_space(t.space_8);
            let about = match app.new_chooser.kind {
                Kind::Design => "new_chooser.design_about",
                Kind::Drawing if can_draw => "new_chooser.drawing_about",
                Kind::Drawing => "new_chooser.drawing_needs_design",
                Kind::Import => "new_chooser.import_about",
            };
            ui_kit::text(ui, solidcraft_ui_text::tr_by_id(about), ui_kit::Text::Note("new_chooser_about"));
            if app.new_chooser.kind == Kind::Design {
                ui.add_space(t.space_8);
                ui_kit::row(ui, solidcraft_ui_text::tr_by_id("new_chooser.units"), |ui| {
                    let mut index = UNITS.iter().position(|u| *u == app.new_chooser.units).unwrap_or_default();
                    ui_kit::segmented(
                        ui,
                        &mut index,
                        &UNITS,
                        ui_kit::Segments {
                            intrinsic: true,
                            targets: &["new_chooser:in", "new_chooser:mm", "new_chooser:cm", "new_chooser:m", "new_chooser:ft"],
                            ..Default::default()
                        },
                    );
                    if let Some(unit) = UNITS.get(index) {
                        app.new_chooser.units = (*unit).into();
                    }
                });
                ui.checkbox(&mut app.new_chooser.remember, solidcraft_ui_text::tr_by_id("new_chooser.remember"));
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        app.new_chooser.open = false;
        return;
    }
    if action != ui_kit::Action::Ok {
        return;
    }
    app.new_chooser.open = false;
    match app.new_chooser.kind {
        Kind::Design => {
            let units = app.new_chooser.units.clone();
            if app.new_chooser.remember && UNITS.contains(&units.as_str()) && app.preferences.default_units != units {
                app.preferences.default_units = units.clone();
                crate::prefs::default_units_changed(app);
            }
            crate::documents::new_design(app);
            if let Some(unit) = UNITS.iter().find(|u| **u == units)
                && crate::documents::active_is_blank(app)
            {
                crate::prefs::apply_new_design_units(app, unit);
            }
        }
        Kind::Drawing if can_draw => crate::toolbar::FileAction::NewDrawing.run(app),
        Kind::Drawing => {}
        Kind::Import => app.pick_open_for(&solidcraft_engine::io::formats::import_extensions(true), |app, path| {
            if let Some(path) = path {
                app.open_path_async(&path);
            }
        }),
    }
}
