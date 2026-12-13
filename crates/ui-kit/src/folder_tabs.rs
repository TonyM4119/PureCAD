//! Folder tabs: a row of tabs standing on a rule, the picked one outlined and open into the page
//! below, as Fusion's CAM forms switch their pages (PureCAD). Each tab is an icon, and its word
//! beside it unless the row is icons only; an icon-only tab names itself on hover.

use egui::{Ui, vec2};
use solidcraft_theme::Tokens;

/// One tab: its icon and its word.
#[derive(Clone, Copy, Debug)]
pub struct FolderTab<'a> {
    pub icon: &'a str,
    pub label: &'a str,
    /// A stable scenario target, independent of the translated word.
    pub target: &'a str,
}

/// Draws the tabs and switches `selected` on a click. `words`: the word beside each icon (else
/// icons only, the word on hover). Icons are drawn in their own colours. Returns whether
/// `selected` changed. Tokens: `control_height, form_icon_size, space_4/8/12, dialog_rule,
/// dialog_bg, form_ink, form_dim, font_label, hover, radius_sm`.
pub fn folder_tabs(ui: &mut Ui, selected: &mut usize, tabs: &[FolderTab<'_>], words: bool) -> bool {
    let t = Tokens::get();
    let height = t.control_height + t.space_8;
    let width = crate::metrics::dimension(ui.available_width());
    let (row, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let font = egui::FontId::proportional(t.font_label);
    let icon = t.form_icon_size;
    let mut x = row.left() + t.space_4;
    let mut changed = false;
    let mut picked_rect = None;
    for (k, tab) in tabs.iter().enumerate() {
        let label = solidcraft_ui_text::tr_label(tab.label);
        let text_width = if words { ui.painter().layout_no_wrap(label.to_owned(), font.clone(), t.form_ink).size().x.ceil() } else { 0.0 };
        let tab_width = t.space_12 * 2.0 + icon + if words { t.space_8 + text_width } else { 0.0 };
        let rect = egui::Rect::from_min_size(egui::pos2(x, row.top() + t.space_4), vec2(tab_width, height - t.space_4));
        if rect.left() >= row.right() {
            break;
        }
        let rect = rect.intersect(row);
        x += tab_width;
        let id = ui.make_persistent_id(("folder_tab", tab.target, k));
        let response = ui.interact(rect, id, egui::Sense::click());
        let response = if words { response } else { crate::BackingTooltipExt::backing_on_hover_text(response, label) };
        let on = *selected == k;
        if on {
            picked_rect = Some(rect);
            ui.painter().rect_filled(rect, egui::CornerRadius { nw: t.radius_sm, ne: t.radius_sm, sw: 0, se: 0 }, t.dialog_bg);
            let stroke = egui::Stroke::new(1.0, t.dialog_rule);
            let (l, r, top, bottom) = (rect.left(), rect.right(), rect.top(), rect.bottom());
            ui.painter().line_segment([egui::pos2(l, bottom), egui::pos2(l, top)], stroke);
            ui.painter().line_segment([egui::pos2(l, top), egui::pos2(r, top)], stroke);
            ui.painter().line_segment([egui::pos2(r, top), egui::pos2(r, bottom)], stroke);
        } else if response.hovered() {
            ui.painter().rect_filled(rect.shrink(1.0), t.radius_sm, t.hover);
        }
        // In their own colours, as the ribbon draws them, so each page is told by its picture.
        let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + t.space_12 + icon / 2.0, rect.center().y), vec2(icon, icon));
        crate::icons::paint_icon(ui.painter(), icon_rect, tab.icon, 1.0);
        if words {
            let text_rect = egui::Rect::from_min_max(egui::pos2(icon_rect.right() + t.space_8, rect.top()), rect.max);
            crate::text::paint_text(ui, text_rect, label, font.clone(), if on { t.form_ink } else { t.form_dim }, false);
        }
        solidcraft_ui_registry::publish_target(&format!("dialog:tab:{}", tab.target), rect);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), on, label));
        if response.clicked() && !on {
            *selected = k;
            changed = true;
        }
    }
    // The rule the tabs stand on, open under the picked one.
    let stroke = egui::Stroke::new(1.0, t.dialog_rule);
    let y = row.bottom() - 0.5;
    match picked_rect {
        Some(r) => {
            ui.painter().line_segment([egui::pos2(row.left(), y), egui::pos2(r.left(), y)], stroke);
            ui.painter().line_segment([egui::pos2(r.right(), y), egui::pos2(row.right(), y)], stroke);
        }
        None => {
            ui.painter().line_segment([egui::pos2(row.left(), y), egui::pos2(row.right(), y)], stroke);
        }
    }
    changed
}
