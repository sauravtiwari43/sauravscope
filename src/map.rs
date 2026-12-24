//! Draws the treemap and animates between layouts.
//!
//! Two kinds of motion: when the data changes, each block glides to its new
//! place; when the view changes, a camera flies into or out of the folder.

use crate::theme::{self, Colors, mix};
use crate::widgets::{elided, glyph};
use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};
use sauravscope::format;
use sauravscope::layout::{Kind, Tile};
use sauravscope::paint::Paint;
use sauravscope::tree::{NodeId, Tree, flag};
use std::collections::HashMap;

pub enum Change {
    /// Jump straight to the new layout.
    Instant,
    /// Same view, new sizes.
    Morph,
    /// A view with no spatial link to the last one.
    Fade,
    /// `hole` is where the new view sits in the old layout.
    ZoomIn { hole: Rect },
    /// `hole` is where the old view sits in the new layout.
    ZoomOut { hole: Rect },
}

struct Zoom {
    other: Vec<Tile>,
    other_paints: Vec<Option<Paint>>,
    hole: Rect,
    inward: bool,
    t: f32,
}

#[derive(Default)]
pub struct MapView {
    pub tiles: Vec<Tile>,
    /// Colour group of each tile; None for a neutral one.
    paints: Vec<Option<Paint>>,
    /// The pointer is on a block right now.
    pub pointed: bool,
    /// Where each tile is drawn right now, and how opaque it is.
    now: Vec<(Rect, f32)>,
    area: Option<Rect>,
    settling: bool,
    zoom: Option<Zoom>,
}

pub struct Look<'a> {
    pub tree: &'a Tree,
    pub colors: &'a Colors,
    pub hover: Option<(NodeId, bool)>,
    pub selected: Option<NodeId>,
    /// Height of a folder's title.
    pub header: f32,
    /// Picture to show on a file's block, once there is one.
    pub picture: &'a dyn Fn(NodeId, Rect) -> Option<TextureHandle>,
}

/// Blocks at least this large show a picture.
pub const PICTURE_SIDE: f32 = 30.0;

const ZOOM_SECONDS: f32 = 0.38;

/// Maps `r` from the space of `from` to the space of `to`.
fn remap(r: Rect, from: Rect, to: Rect) -> Rect {
    let s = to.size() / from.size().max(Vec2::splat(0.001));
    let at = |p: Pos2| to.min + (p - from.min) * s;
    Rect::from_min_max(at(r.min), at(r.max))
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The part of `area` the camera sees: all of it at `s = 0`, only `hole` at 1.
/// The size shrinks by a constant factor over time, which looks like steady speed.
fn camera(area: Rect, hole: Rect, s: f32) -> Rect {
    let axis = |a0: f32, a1: f32, h0: f32, h1: f32| {
        let (aw, hw) = (a1 - a0, (h1 - h0).max(1.0));
        if aw - hw < 0.5 {
            return (a0, a1);
        }
        let w = aw * (hw / aw).powf(s);
        let start = a0 + (h0 - a0) * (aw - w) / (aw - hw);
        (start, start + w)
    };
    let (x0, x1) = axis(area.min.x, area.max.x, hole.min.x, hole.max.x);
    let (y0, y1) = axis(area.min.y, area.max.y, hole.min.y, hole.max.y);
    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
}

impl MapView {
    pub fn clear(&mut self) {
        *self = MapView::default();
    }

    pub fn set(&mut self, tiles: Vec<Tile>, paints: Vec<Option<Paint>>, area: Rect, change: Change) {
        let targets = |tiles: &[Tile]| tiles.iter().map(|t| (t.rect, 1.0)).collect::<Vec<_>>();
        let old = std::mem::take(&mut self.tiles);
        let old_now = std::mem::take(&mut self.now);
        let old_paints = std::mem::replace(&mut self.paints, paints);
        self.area = Some(area);
        match change {
            Change::Instant => {
                self.now = targets(&tiles);
                self.zoom = None;
                self.settling = false;
            }
            Change::Fade => {
                self.now = tiles
                    .iter()
                    .map(|t| (Rect::from_center_size(t.rect.center(), t.rect.size() * 0.92), 0.0))
                    .collect();
                self.zoom = None;
                self.settling = true;
            }
            Change::ZoomIn { hole } | Change::ZoomOut { hole } => {
                self.now = targets(&tiles);
                self.settling = false;
                let inward = matches!(change, Change::ZoomIn { .. });
                self.zoom = Some(Zoom { other: old, other_paints: old_paints, hole, inward, t: 0.0 });
            }
            // Mid-flight the camera is already moving everything; just swap in
            // the fresh numbers.
            Change::Morph if self.zoom.is_some() => self.now = targets(&tiles),
            Change::Morph => {
                let before: HashMap<_, _> = old.iter().map(Tile::key).zip(old_now).collect();
                let mut now: Vec<(Rect, f32)> = Vec::with_capacity(tiles.len());
                for t in &tiles {
                    now.push(before.get(&t.key()).copied().unwrap_or_else(|| {
                        // New blocks appear in place inside their moving parent.
                        let r = match t.parent {
                            Some(p) => remap(t.rect, tiles[p as usize].rect, now[p as usize].0),
                            None => t.rect,
                        };
                        (r, 0.0)
                    }));
                }
                self.now = now;
                self.settling = true;
            }
        }
        self.tiles = tiles;
    }

    /// Advances animations. Returns whether another frame is needed.
    pub fn step(&mut self, dt: f32) -> bool {
        if let Some(z) = &mut self.zoom {
            z.t += dt / ZOOM_SECONDS;
            if z.t >= 1.0 {
                self.zoom = None;
            }
        }
        if self.settling {
            let k = 1.0 - (-dt * 16.0).exp();
            let mut far = 0.0f32;
            for (t, (r, a)) in self.tiles.iter().zip(&mut self.now) {
                r.min += (t.rect.min - r.min) * k;
                r.max += (t.rect.max - r.max) * k;
                *a += (1.0 - *a) * k;
                let d = (t.rect.min - r.min).abs().max((t.rect.max - r.max).abs());
                far = far.max(d.x).max(d.y).max((1.0 - *a) * 20.0);
            }
            if far < 0.25 {
                for (t, n) in self.tiles.iter().zip(&mut self.now) {
                    *n = (t.rect, 1.0);
                }
                self.settling = false;
            }
        }
        self.settling || self.zoom.is_some()
    }

    pub fn zooming(&self) -> bool {
        self.zoom.is_some()
    }

    /// Innermost tile under `pos`.
    pub fn hit(&self, pos: Pos2) -> Option<&Tile> {
        if self.zoom.is_some() {
            return None;
        }
        self.now.iter().rposition(|(r, _)| r.contains(pos)).map(|i| &self.tiles[i])
    }

    /// Where `id`, or the closest folder around it that is drawn, sits now.
    pub fn rect_of(&self, tree: &Tree, id: NodeId) -> Option<Rect> {
        let chain = tree.chain(id);
        chain.iter().rev().find_map(|&n| self.tiles.iter().find(|t| t.node == n && !t.is_rest()).map(|t| t.rect))
    }

    pub fn paint(&self, p: &Painter, look: &Look) {
        let Some(area) = self.area else { return };
        let Some(z) = &self.zoom else {
            for ((t, paint), &(r, a)) in self.tiles.iter().zip(&self.paints).zip(&self.now) {
                tile(p, look, t, *paint, r, a, true);
            }
            self.trail(p, look);
            return;
        };
        let s = if z.inward { ease_in_out(z.t) } else { 1.0 - ease_in_out(z.t) };
        let cam = camera(area, z.hole, s);
        let (then, now) = ((&z.other, &z.other_paints), (&self.tiles, &self.paints));
        let (outer, inner) = if z.inward { (then, now) } else { (now, then) };
        for (t, paint) in outer.0.iter().zip(outer.1) {
            tile(p, look, t, *paint, remap(t.rect, cam, area), 1.0, true);
        }
        let alpha = smooth(0.05, 0.6, s);
        if alpha > 0.0 {
            // A backdrop keeps the old contents of the folder from showing through.
            let hole = remap(z.hole, cam, area);
            p.rect_filled(hole, 4, look.colors.canvas.gamma_multiply(alpha));
            for (t, paint) in inner.0.iter().zip(inner.1) {
                let r = remap(remap(t.rect, area, z.hole), cam, area);
                tile(p, look, t, *paint, r, alpha, s > 0.4);
            }
        }
    }

    /// Outlines every folder around the block under the pointer.
    fn trail(&self, p: &Painter, look: &Look) {
        let Some(key) = look.hover else { return };
        let Some(i) = self.tiles.iter().position(|t| t.key() == key) else { return };
        let mut up = self.tiles[i].parent;
        let mut strength = 0.75;
        while let Some(i) = up {
            let (rect, alpha) = self.now[i as usize];
            let line = Stroke::new(1.5, look.colors.text.gamma_multiply(strength * alpha));
            p.rect_stroke(rect, 5.0, line, StrokeKind::Inside);
            strength = (strength * 0.8).max(0.35);
            up = self.tiles[i as usize].parent;
        }
    }
}

fn tile(p: &Painter, look: &Look, t: &Tile, paint: Option<Paint>, rect: Rect, alpha: f32, text: bool) {
    let c = look.colors;
    if !rect.intersects(p.clip_rect()) || rect.width() < 0.5 || rect.height() < 0.5 {
        return;
    }
    let node = look.tree.node(t.node);
    let hovered = look.hover == Some(t.key());
    let selected = !t.is_rest() && look.selected == Some(t.node);
    let round = (rect.width().min(rect.height()) * 0.18).min(if t.kind == Kind::Folder { 6.0 } else { 4.0 });
    // Cloud-only files look hollow: they are listed but not stored here.
    let hollow = t.is_rest() || node.has(flag::ONLINE);
    let mut pictured = false;
    let block = if t.kind == Kind::Folder { None } else { paint };
    if let Some(of) = block {
        c.paint_block(p, rect, round, of, alpha, hollow, hovered);
        if rect.width() >= PICTURE_SIDE
            && rect.height() >= PICTURE_SIDE
            && let Some(picture) = (look.picture)(t.node, rect)
        {
            pictured = true;
            let inside = rect.shrink(1.5);
            let size = picture.resolution_vec2();
            // Fill the block and cut what sticks out, like a cover.
            let share = inside.size() / size;
            let shown = share / share.x.max(share.y);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
            let tint = Color32::WHITE.gamma_multiply(alpha * if hovered { 0.85 } else { 1.0 });
            p.add(eframe::egui::epaint::RectShape::filled(inside, round, tint).with_texture(picture.id(), uv));
        }
    } else {
        let mut fill = match t.kind {
            Kind::Rest { .. } => c.rest(t.depth),
            _ => c.folder(t.depth),
        };
        if let Some(of) = paint {
            fill = mix(fill, c.paint(of), 0.22);
        }
        if hovered {
            fill = mix(fill, if c.dark { Color32::WHITE } else { Color32::BLACK }, 0.10);
        }
        p.rect_filled(rect, round, fill.gamma_multiply(alpha));
        if t.kind == Kind::Folder && c.outlines_folders() {
            p.rect_stroke(rect, round, Stroke::new(1.0, c.line.gamma_multiply(alpha)), StrokeKind::Inside);
        }
    }
    if selected {
        p.rect_stroke(rect, round, Stroke::new(2.0, c.text.gamma_multiply(alpha)), StrokeKind::Inside);
    } else if hovered {
        p.rect_stroke(rect, round, Stroke::new(1.0, c.text.gamma_multiply(alpha * 0.55)), StrokeKind::Inside);
    }
    if !text || t.kind == Kind::Untitled || rect.width() < 40.0 || rect.height() < 17.0 {
        return;
    }

    let ink = match block {
        _ if pictured => Color32::WHITE,
        Some(of) if !hollow => c.ink(of),
        _ => c.text,
    };
    let soft = if pictured || block.is_some() && !hollow { ink.gamma_multiply(0.86) } else { c.dim };
    let (ink, soft) = (ink.gamma_multiply(alpha), soft.gamma_multiply(alpha));
    // Whole steps of width, so an animating block reuses its cached text.
    let room = ((rect.width() - 12.0) / 6.0).floor() * 6.0;
    let clip = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let left = rect.left() + 6.0;

    if pictured {
        // One line along the bottom, so that the picture stays the main thing.
        if rect.height() >= 64.0 && rect.width() >= 64.0 {
            let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 21.0), rect.max).shrink(1.5);
            p.rect_filled(band, round, Color32::from_black_alpha((160.0 * alpha) as u8));
            let g = elided(&clip, look.tree.name(t.node), theme::regular(11.5), ink, room);
            clip.galley(pos2(left, band.center().y - g.size().y / 2.0), g, ink);
        }
        return;
    }

    if t.kind == Kind::Folder {
        let y = rect.top() + look.header * 0.55;
        let mut name_room = room;
        if room > 130.0 {
            let g = clip.layout_no_wrap(format::bytes(t.bytes), theme::regular(11.0), soft);
            name_room -= g.size().x + 10.0;
            clip.galley(pos2(rect.right() - 7.0 - g.size().x, y - g.size().y / 2.0), g, soft);
        }
        let g = elided(&clip, look.tree.name(t.node), theme::bold(12.0), ink, name_room);
        clip.galley(pos2(left, y - g.size().y / 2.0), g, ink);
        return;
    }

    let owned;
    let name = match t.kind {
        Kind::Rest { items } => {
            owned = format::plural(items as u64, "small item", "small items");
            owned.as_str()
        }
        _ => look.tree.name(t.node),
    };
    let font = if t.kind == Kind::ClosedFolder { theme::bold(11.5) } else { theme::regular(11.5) };
    let g = elided(&clip, name, font, ink, room);
    let line = g.size().y;
    let two = rect.height() >= line * 2.0 + 8.0 && !t.is_rest() || rect.height() >= 48.0;
    let top = if two { rect.top() + 5.0 } else { rect.center().y - line / 2.0 };
    let ink_text = if t.is_rest() { soft } else { ink };
    clip.galley_with_override_text_color(pos2(left, top), g, ink_text);
    if two {
        let g = elided(&clip, &format::bytes(t.bytes), theme::regular(11.0), soft, room);
        clip.galley(pos2(left, top + line), g, soft);
    }
    let mark = if node.has(flag::ONLINE) { Some(glyph::CLOUD) } else { None };
    let mark = if t.kind == Kind::ClosedFolder && block.is_some() { Some(glyph::FOLDER) } else { mark };
    if let (Some(m), true) = (mark, !t.is_rest() && rect.height() > 54.0 && rect.width() > 54.0) {
        clip.text(rect.max - vec2(7.0, 6.0), Align2::RIGHT_BOTTOM, m, theme::icon(13.0), soft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0))
    }

    #[test]
    fn camera_starts_on_everything_and_ends_on_the_folder() {
        let hole = Rect::from_min_size(pos2(200.0, 300.0), vec2(80.0, 90.0));
        let close = |a: Rect, b: Rect| (a.min - b.min).length() + (a.max - b.max).length() < 0.01;
        assert!(close(camera(area(), hole, 0.0), area()));
        assert!(close(camera(area(), hole, 1.0), hole));
        // Never looks outside the map on the way.
        for i in 0..=20 {
            assert!(area().expand(0.01).contains_rect(camera(area(), hole, i as f32 / 20.0)));
        }
    }

    fn one(rect: Rect) -> Vec<Tile> {
        vec![Tile { node: 1, kind: Kind::File, rect, depth: 0, parent: None, bytes: 1 }]
    }

    #[test]
    fn morph_starts_where_the_block_was_and_settles_on_target() {
        let (a, b) = (area(), Rect::from_min_size(pos2(50.0, 50.0), vec2(40.0, 40.0)));
        let mut m = MapView::default();
        m.set(one(a), vec![None], a, Change::Instant);
        m.set(one(b), vec![None], a, Change::Morph);
        assert_eq!(m.now[0].0, a);
        let mut frames = 0;
        while m.step(1.0 / 60.0) {
            frames += 1;
            assert!(frames < 120, "never settles");
        }
        assert_eq!(m.now[0], (b, 1.0));
    }

    #[test]
    fn zoom_ends() {
        let mut m = MapView::default();
        m.set(one(area()), vec![None], area(), Change::Instant);
        m.set(one(area()), vec![None], area(), Change::ZoomIn { hole: area().shrink(200.0) });
        assert!(m.zooming());
        for _ in 0..60 {
            m.step(1.0 / 60.0);
        }
        assert!(!m.zooming());
    }
}
