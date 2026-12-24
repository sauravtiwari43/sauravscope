//! Start screen: pick a drive, a recent folder, or any folder.

use crate::theme::{self, Colors, mix};
use crate::widgets::{elided, glyph, plain_button, primary_button, stacked_bar};
use eframe::egui::{self, Align2, Color32, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use sauravscope::category::Category;
use sauravscope::format;
use sauravscope::os::{Drive, DriveKind};
use std::path::MAIN_SEPARATOR;

pub enum Pick {
    Path(String),
    Browse,
    /// Look for a file by name on every drive.
    Search,
}

pub fn show(ui: &mut Ui, drives: Option<&[Drive]>, recent: &[String]) -> Option<Pick> {
    let c = Colors::of(ui.ctx());
    let mut pick = None;
    let width = (ui.available_width() - 64.0).min(860.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        ui.horizontal_top(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.add_space(44.0);
                ui.label(egui::RichText::new("See what fills your disk").font(theme::bold(28.0)));
                ui.label(
                    egui::RichText::new("Pick a drive or folder. Bigger blocks take more space.")
                        .size(14.5)
                        .color(c.dim),
                );
                ui.add_space(22.0);

                match drives {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new("Looking for drives").color(c.dim));
                        });
                    }
                    Some([]) => {
                        ui.label("No drives found. Choose a folder instead.");
                    }
                    Some(list) => {
                        let gap = 14.0;
                        let columns = if width > 760.0 { 3 } else { 2 };
                        let w = (width - gap * (columns - 1) as f32) / columns as f32;
                        for row in list.chunks(columns) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for d in row {
                                    if drive_card(ui, d, w) {
                                        pick = Some(Pick::Path(d.root.clone()));
                                    }
                                }
                            });
                            ui.add_space(gap - ui.spacing().item_spacing.y);
                        }
                    }
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, "Choose a folder").clicked() {
                        pick = Some(Pick::Browse);
                    }
                    ui.label(egui::RichText::new("or drop one anywhere in this window").color(c.dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if plain_button(ui, "Search every file by name").clicked() {
                            pick = Some(Pick::Search);
                        }
                    });
                });

                if !recent.is_empty() {
                    ui.add_space(28.0);
                    ui.label(egui::RichText::new("Recent").font(theme::bold(14.0)));
                    ui.add_space(2.0);
                    for r in recent {
                        if recent_row(ui, r, width) {
                            pick = Some(Pick::Path(r.clone()));
                        }
                    }
                }
                ui.add_space(32.0);
            });
        });
    });
    pick
}

fn drive_card(ui: &mut Ui, d: &Drive, width: f32) -> bool {
    let c = Colors::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(width, 126.0), Sense::click());
    let letter = if d.root.len() > 1 { d.root.trim_end_matches(MAIN_SEPARATOR) } else { &d.root };
    let fallback = match d.kind {
        DriveKind::Fixed => "Local disk",
        DriveKind::Removable => "Removable disk",
        DriveKind::Network => "Network drive",
        DriveKind::Optical => "Disc",
    };
    let label = if d.label.is_empty() { fallback } else { &d.label };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Scan {label} ({letter})")));
    let t = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
    let p = ui.painter();
    p.rect_filled(rect, 12, mix(Color32::TRANSPARENT, c.raised, t));
    p.rect_stroke(rect, 12, egui::Stroke::new(1.0, mix(c.line, c.dim, t * 0.6)), egui::StrokeKind::Inside);
    let inner = rect.shrink(16.0);
    let icon = match d.kind {
        DriveKind::Fixed => glyph::DRIVE,
        DriveKind::Removable => glyph::USB,
        DriveKind::Network => glyph::NETWORK,
        DriveKind::Optical => glyph::DISC,
    };
    p.text(inner.min + vec2(0.0, 1.0), Align2::LEFT_TOP, icon, theme::icon(20.0), c.dim);
    let name = elided(p, label, theme::bold(15.0), c.text, inner.width() - 32.0);
    p.galley(inner.min + vec2(32.0, -2.0), name, c.text);
    let sub = if d.file_system.is_empty() { letter.to_owned() } else { format!("{letter}  {}", d.file_system) };
    p.text(inner.min + vec2(32.0, 19.0), Align2::LEFT_TOP, sub, theme::regular(12.0), c.dim);

    let used = d.used() as f32 / d.total.max(1) as f32;
    let bar = Rect::from_min_size(pos2(inner.left(), inner.bottom() - 28.0), vec2(inner.width(), 6.0));
    let color = if used > 0.92 { c.danger } else { c.category(Category::Video) };
    stacked_bar(p, bar, &[(used, color)], c.raised_hover);
    let free = format!("{} free of {}", format::bytes(d.free), format::bytes(d.total));
    p.text(inner.left_bottom(), Align2::LEFT_BOTTOM, free, theme::regular(12.5), c.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn recent_row(ui: &mut Ui, path: &str, width: f32) -> bool {
    let c = Colors::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Scan {path}")));
    let p = ui.painter();
    if r.hovered() || r.has_focus() {
        p.rect_filled(rect, 6, c.raised);
    }
    p.text(rect.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, glyph::FOLDER, theme::icon(15.0), c.dim);
    let g = elided(p, path, theme::regular(13.5), c.text, width - 50.0);
    p.galley(rect.left_center() + vec2(38.0, -g.size().y / 2.0), g, c.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
