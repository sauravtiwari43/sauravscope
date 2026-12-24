//! Small shared pieces of interface.

use crate::theme::{self, Colors};
use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, FontId, Painter, Rect, Response, RichText, Role, Sense, Ui,
    WidgetInfo, text::LayoutJob, vec2,
};
use std::sync::Arc;

pub mod glyph {
    pub const HOME: &str = "\u{E80F}";
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const UP: &str = "\u{E74A}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SEARCH: &str = "\u{E721}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const FOLDER_OPEN: &str = "\u{E838}";
    pub const DELETE: &str = "\u{E74D}";
    pub const COPY: &str = "\u{E8C8}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const CLOSE: &str = "\u{E711}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const USB: &str = "\u{E88E}";
    pub const NETWORK: &str = "\u{E968}";
    pub const DISC: &str = "\u{E958}";
    pub const FILTER: &str = "\u{E71C}";
    pub const CHEVRON: &str = "\u{E76C}";
    pub const CLOUD: &str = "\u{E753}";

    pub const PANEL: &str = "\u{E90D}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const CHECK: &str = "\u{E73E}";
    pub const ZOOM: &str = "\u{E8A3}";
    pub const TOOLS: &str = "\u{E90F}";
    pub const BROOM: &str = "\u{EA99}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const SAVE: &str = "\u{E74E}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const FILE: &str = "\u{E8A5}";
    pub const LESS: &str = "\u{E949}";
    pub const MORE: &str = "\u{E948}";
    pub const TERMINAL: &str = "\u{E756}";
    pub const INFO: &str = "\u{E946}";
}

/// One line of text, cut with an ellipsis at `width`.
pub fn elided(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    p.layout_job(job)
}

/// Square button with only a glyph. `label` names it in the tooltip and for
/// screen readers.
pub fn icon_button(ui: &mut Ui, glyph: &str, label: &str, enabled: bool) -> Response {
    icon_button_on(ui, glyph, label, enabled, false)
}

pub fn icon_button_on(ui: &mut Ui, glyph: &str, label: &str, enabled: bool, on: bool) -> Response {
    let c = Colors::of(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 32.0), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let t = ui.ctx().animate_bool(r.id, enabled && (r.hovered() || r.has_focus()));
    let base = if on { c.raised } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 6, theme::mix(base, c.raised_hover, t));
    let ink = if enabled { c.text } else { theme::mix(c.panel, c.dim, 0.45) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, theme::icon(15.0), ink);
    r.on_hover_text(label)
}

/// The one button on a screen that matters most.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let c = Colors::of(ui.ctx());
    let b =
        Button::new(RichText::new(text).color(c.panel).font(theme::bold(13.5))).fill(c.text).min_size(vec2(0.0, 34.0));
    ui.add(b)
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let fill = Color32::from_rgb(0xc6, 0x2f, 0x30);
    let b = Button::new(RichText::new(text).color(Color32::WHITE).font(theme::bold(13.5)))
        .fill(fill)
        .min_size(vec2(0.0, 34.0));
    ui.add(b)
}

pub fn plain_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(text).min_size(vec2(0.0, 34.0)))
}

/// Menu row with a glyph and an optional shortcut.
pub fn menu_item(ui: &mut Ui, glyph: &str, text: &str, keys: &str, enabled: bool) -> bool {
    let c = Colors::of(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width().clamp(240.0, 260.0), 30.0), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if enabled && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, 5, c.raised_hover);
    }
    let ink = if enabled { c.text } else { theme::mix(c.panel, c.dim, 0.6) };
    let y = rect.center().y;
    ui.painter().text(egui::pos2(rect.left() + 18.0, y), Align2::CENTER_CENTER, glyph, theme::icon(14.0), ink);
    ui.painter().text(egui::pos2(rect.left() + 36.0, y), Align2::LEFT_CENTER, text, theme::regular(13.5), ink);
    ui.painter().text(egui::pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, keys, theme::regular(11.5), c.dim);
    if r.clicked() {
        ui.close();
    }
    r.clicked()
}

/// A shortcut in the words of this system.
pub fn keys(shortcut: &str) -> String {
    if cfg!(target_os = "macos") { shortcut.replace("Alt", "Option") } else { shortcut.to_owned() }
}

pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(22)).corner_radius(12)
}

/// Horizontal bar made of parts, with a surface-coloured gap between them.
pub fn stacked_bar(p: &Painter, rect: Rect, parts: &[(f32, Color32)], track: Color32) {
    p.rect_filled(rect, CornerRadius::same(3), track);
    let shown: Vec<_> = parts.iter().filter(|x| x.0 * rect.width() >= 1.0).collect();
    let mut x = rect.left();
    for (i, &&(share, color)) in shown.iter().enumerate() {
        let w = share * rect.width();
        let gap = if i + 1 < shown.len() && w > 4.0 { 2.0 } else { 0.0 };
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w - gap, rect.height()));
        let side = |on: bool| if on { 3 } else { 0 };
        let (l, e) = (side(i == 0), side(i + 1 == shown.len() && x + w >= rect.right() - 1.0));
        p.rect_filled(r, CornerRadius { nw: l, sw: l, ne: e, se: e }, color);
        x += w;
    }
}
