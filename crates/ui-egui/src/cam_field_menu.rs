//! The ⋮ menu beside each field of a CAM operation, as Fusion's: Save as User Default, Reset to
//! User Default, Reset to System Default, Edit Expression and Copy Parameter Name.
//!
//! The operation's rows go through the wrappers here ([`text_row`], [`expr_row`],
//! [`choice_row`], [`check`]), which note where each row was drawn under its English label. After
//! the rows, [`finish`] puts a ⋮ button at the end of each noted row that has a parameter, in a
//! strip [`rows`] keeps free at the card's right. User defaults are kept in the app's persisted
//! memory, one for each kind of operation, and fill a new operation's fields.

use egui::{Id, Rect};

/// How wide the strip for the ⋮ buttons is.
fn strip(t: &solidcraft_theme::Tokens) -> f32 {
    t.control_height * 0.75
}

fn rows_id() -> Id {
    Id::unique("sc_cam_field_rows")
}

/// A field the menu reads and sets, as text.
pub enum FieldRef<'a> {
    Text(&'a mut String),
    Choice(&'a mut usize),
    Flag(&'a mut bool),
    From(&'a mut solidcraft_engine::doc::cam::HeightFrom),
}

impl FieldRef<'_> {
    pub fn get(&self) -> String {
        match self {
            FieldRef::Text(s) => (*s).clone(),
            FieldRef::Choice(i) => i.to_string(),
            FieldRef::Flag(b) => b.to_string(),
            FieldRef::From(h) => h.id().to_string(),
        }
    }

    pub fn set(&mut self, v: &str) {
        match self {
            FieldRef::Text(s) => v.clone_into(s),
            FieldRef::Choice(i) => {
                if let Ok(n) = v.parse() {
                    **i = n;
                }
            }
            FieldRef::Flag(b) => {
                if let Ok(x) = v.parse() {
                    **b = x;
                }
            }
            FieldRef::From(h) => {
                if let Some(x) = solidcraft_engine::doc::cam::HeightFrom::from_id(v) {
                    **h = x;
                }
            }
        }
    }
}

/// Draws the rows in `add`, in a child that keeps the strip for the ⋮ buttons free at the right,
/// and forgets the last frame's rows. A child, not `set_max_width`: a scroll area's content has
/// already used its whole width, and egui will not shrink a ui below what it has used.
pub fn rows<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = solidcraft_theme::Tokens::get();
    ui.ctx().data_mut(|d| d.insert_temp::<Vec<(String, Rect)>>(rows_id(), Vec::new()));
    let mut at = ui.available_rect_before_wrap();
    at.max.x = (at.max.x - strip(&t)).max(at.min.x + t.control_height * 4.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(at), add).inner
}

/// Notes that the row `label` was drawn from `top` to where the cursor is now.
fn note(ui: &egui::Ui, label: &str, top: f32) {
    let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
    if rect.height() <= 0.0 {
        return;
    }
    // Only between `rows` and `finish`: other dialogs' rows are not noted.
    ui.ctx().data_mut(|d| {
        if let Some(mut rows) = d.get_temp::<Vec<(String, Rect)>>(rows_id()) {
            rows.push((label.to_string(), rect));
            d.insert_temp(rows_id(), rows);
        }
    });
}

pub fn text_row(ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str) -> (bool, bool) {
    let top = ui.cursor().top();
    let r = crate::ui_kit::text_row(ui, label, text, hint);
    note(ui, label, top);
    r
}

pub fn expr_row(ui: &mut egui::Ui, label: &str, text: &mut String) -> bool {
    let top = ui.cursor().top();
    let r = crate::ui_kit::expr_row(ui, label, text);
    note(ui, label, top);
    r
}

pub fn choice_row(ui: &mut egui::Ui, label: &str, id: &str, index: &mut usize, choices: &[&str]) {
    choice_row_as(ui, label, label, id, index, choices);
}

/// [`choice_row`] noted under `key` rather than its label (rows with the same label).
pub fn choice_row_as(ui: &mut egui::Ui, label: &str, key: &str, id: &str, index: &mut usize, choices: &[&str]) {
    let top = ui.cursor().top();
    crate::ui_kit::choice_row(ui, label, id, index, choices);
    note(ui, key, top);
}

/// [`choice_row_as`] whose choices each show an icon.
pub fn icon_choice_row_as(ui: &mut egui::Ui, label: &str, key: &str, id: &str, index: &mut usize, choices: &[(&str, &str)]) {
    let top = ui.cursor().top();
    crate::ui_kit::row(ui, label, |ui| crate::ui_kit::dropdown_icons(ui, id, index, choices));
    note(ui, key, top);
}

/// [`expr_row`] noted under `key` rather than its label.
pub fn expr_row_as(ui: &mut egui::Ui, label: &str, key: &str, text: &mut String) -> bool {
    let top = ui.cursor().top();
    let r = crate::ui_kit::expr_row(ui, label, text);
    note(ui, key, top);
    r
}

/// A checkbox row.
pub fn check(ui: &mut egui::Ui, text: &str, label: &str, on: &mut bool) {
    let top = ui.cursor().top();
    crate::ui_kit::row(ui, text, |ui| ui.checkbox(on, ""));
    note(ui, label, top);
}

/// A checkbox with its whole label beside it, for a label too long for the label column.
pub fn check_wide(ui: &mut egui::Ui, text: &str, label: &str, on: &mut bool) {
    let top = ui.cursor().top();
    ui.checkbox(on, text);
    note(ui, label, top);
}

/// Where a user default is kept: one for each kind of operation and parameter.
fn default_id(kind: &str, param: &str) -> Id {
    Id::unique("sc_cam_user_default").with(kind).with(param)
}

/// The user default of `param` for operations of `kind`, if one was saved.
pub fn user_default(ctx: &egui::Context, kind: &str, param: &str) -> Option<String> {
    ctx.data_mut(|d| d.get_persisted::<String>(default_id(kind, param)))
}

/// What a menu asked for.
pub enum Action {
    SaveUser,
    ResetUser,
    ResetSystem,
    Expression,
    CopyName,
}

/// The ⋮ buttons for the rows noted in [`rows`]: `param` names a row's parameter (none: no
/// menu), and `act` does what its menu asked.
pub fn finish(ui: &mut egui::Ui, param: impl Fn(&str) -> Option<&'static str>, mut act: impl FnMut(&str, &'static str, Action)) {
    let t = solidcraft_theme::Tokens::get();
    let rows: Vec<(String, Rect)> = ui.ctx().data_mut(|d| d.remove_temp(rows_id())).unwrap_or_default();
    let text_of = |s: &str| solidcraft_ui_text::tr_label(s).to_string();
    for (label, rect) in rows {
        let Some(name) = param(&label) else { continue };
        let at = Rect::from_center_size(egui::pos2(rect.right() + strip(&t) / 2.0, rect.center().y), egui::vec2(strip(&t), t.control_height * 0.8));
        let tip = text_of("More");
        // A child of its own: the buttons sit beside rows already drawn and must not move the
        // cursor back up over the rows that follow (Ramp, Positions).
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt(("cam_field_more", &label)));
        let more = crate::ui_kit::compact_button(&mut child, "⋮", &tip, true, false);
        let mut chosen = None;
        crate::ui_kit::Container::new(ui.ctx(), crate::ui_kit::Surface::Popup)
            .menu(&more)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                for (text, action) in [
                    ("Save as User Default", Action::SaveUser),
                    ("Reset to User Default", Action::ResetUser),
                    ("Reset to System Default", Action::ResetSystem),
                    ("Edit Expression", Action::Expression),
                    ("Copy Parameter Name", Action::CopyName),
                ] {
                    if crate::ui_kit::menu::button(ui, &text_of(text), "").clicked() {
                        chosen = Some(action);
                        ui.close();
                    }
                }
            });
        if let Some(a) = chosen {
            act(&label, name, a);
        }
    }
}

/// Saves `value` as the user default of `param` for operations of `kind`.
pub fn save_user_default(ctx: &egui::Context, kind: &str, param: &str, value: String) {
    ctx.data_mut(|d| d.insert_persisted(default_id(kind, param), value));
}
