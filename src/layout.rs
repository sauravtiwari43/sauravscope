//! Nested squarified treemap layout.

use crate::analysis::Weights;
use crate::tree::{Metric, NodeId, Tree, flag};
use eframe::egui::{Rect, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    File,
    /// A folder drawn with a title and its contents.
    Folder,
    /// A folder with no room for a title: only its contents show.
    Untitled,
    /// A folder too small to show anything inside it.
    ClosedFolder,
    /// Everything in a folder that is too small to draw, as one block.
    Rest {
        items: u32,
    },
}

#[derive(Clone, Debug)]
pub struct Tile {
    /// For `Rest`, the folder that holds the items.
    pub node: NodeId,
    pub kind: Kind,
    pub rect: Rect,
    pub depth: u16,
    /// Index of the enclosing tile, if any. Always earlier in the list.
    pub parent: Option<u32>,
    pub bytes: u64,
}

impl Tile {
    pub fn is_rest(&self) -> bool {
        matches!(self.kind, Kind::Rest { .. })
    }
    /// Identity across layouts.
    pub fn key(&self) -> (NodeId, bool) {
        (self.node, self.is_rest())
    }
}

#[derive(Clone, Copy)]
pub struct Style {
    pub header: f32,
    pub pad: f32,
    pub gap: f32,
    /// Blocks with less area than this are merged into a `Rest` block.
    pub min_area: f32,
    /// Folders this deep are shown closed.
    pub levels: u16,
}

/// Steps of detail, from the main folders alone to the smallest blocks.
pub const DETAILS: usize = 7;
pub const DETAIL: usize = 4;

impl Style {
    pub fn detail(step: usize) -> Style {
        let plain = Style::default();
        match step {
            0..=3 => Style { levels: [1, 2, 3, 5][step], ..plain },
            5 => Style { header: 17.0, pad: 2.0, gap: 1.5, min_area: 28.0, ..plain },
            6.. => Style { header: 15.0, pad: 1.5, gap: 1.0, min_area: 14.0, ..plain },
            _ => plain,
        }
    }
}

impl Default for Style {
    fn default() -> Self {
        Self { header: 19.0, pad: 3.0, gap: 2.0, min_area: 48.0, levels: u16::MAX }
    }
}

/// Lays out `weights` (largest first, all positive) inside `area`. Each block's
/// area is proportional to its weight, and together they fill `area` exactly.
pub fn squarify(weights: &[f64], area: Rect) -> Vec<Rect> {
    let mut out = Vec::with_capacity(weights.len());
    let total: f64 = weights.iter().sum();
    let (mut x, mut y) = (area.min.x as f64, area.min.y as f64);
    let (mut w, mut h) = (area.width() as f64, area.height() as f64);
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        out.resize(weights.len(), Rect::from_min_size(area.min, vec2(0.0, 0.0)));
        return out;
    }
    let scale = w * h / total;
    let mut i = 0;
    while i < weights.len() {
        let side = w.min(h);
        // Grow the row while it makes the worst block squarer.
        let largest = weights[i] * scale;
        let worst = |sum: f64, smallest: f64| {
            let (s2, side2) = (sum * sum, side * side);
            (side2 * largest / s2).max(s2 / (side2 * smallest))
        };
        let mut sum = largest;
        let mut score = worst(sum, largest);
        let mut end = i + 1;
        while end < weights.len() {
            let a = weights[end] * scale;
            let next = worst(sum + a, a);
            if next > score {
                break;
            }
            sum += a;
            score = next;
            end += 1;
        }
        let last = end == weights.len();
        let thick = if last { w.max(h) } else { (sum / side).min(w.max(h)) };
        let mut along = 0.0;
        for (k, weight) in weights[i..end].iter().enumerate() {
            let len = if i + k + 1 == end { side - along } else { weight * scale / sum * side };
            let r = if w >= h {
                Rect::from_min_max(
                    pos2(x as f32, (y + along) as f32),
                    pos2((x + thick) as f32, (y + along + len) as f32),
                )
            } else {
                Rect::from_min_max(
                    pos2((x + along) as f32, y as f32),
                    pos2((x + along + len) as f32, (y + thick) as f32),
                )
            };
            out.push(r);
            along += len;
        }
        if w >= h {
            x += thick;
            w = (w - thick).max(0.0);
        } else {
            y += thick;
            h = (h - thick).max(0.0);
        }
        i = end;
    }
    out
}

/// Tiles for the contents of `view`, folders before what they hold.
pub fn layout(
    tree: &Tree,
    view: NodeId,
    area: Rect,
    metric: Metric,
    weights: Option<&Weights>,
    style: Style,
) -> Vec<Tile> {
    let bytes_of = |id: NodeId| match weights {
        Some(w) => w.bytes.get(id as usize).copied().unwrap_or(0),
        None => tree.node(id).bytes(metric),
    };
    let mut tiles: Vec<Tile> = Vec::new();
    // Folders whose contents still need placing: node, area, enclosing tile.
    let mut open = std::collections::VecDeque::from([(view, area, None::<u32>)]);
    let mut kept: Vec<(u64, NodeId)> = Vec::new();
    while let Some((dir, area, parent)) = open.pop_front() {
        let depth = parent.map_or(0, |p| tiles[p as usize].depth + 1);
        let node = tree.node(dir);
        let total: u64 = node.children().filter(|&c| !tree.node(c).has(flag::REMOVED)).map(bytes_of).sum();
        if total == 0 || area.width() < 4.0 || area.height() < 4.0 {
            continue;
        }
        let per_byte = area.area() as f64 / total as f64;
        kept.clear();
        let (mut rest, mut rest_items) = (0u64, 0u32);
        for c in node.children() {
            if tree.node(c).has(flag::REMOVED) {
                continue;
            }
            let b = bytes_of(c);
            if b == 0 {
                continue;
            }
            if b as f64 * per_byte < style.min_area as f64 {
                rest += b;
                rest_items += 1;
            } else {
                kept.push((b, c));
            }
        }
        kept.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        // The merged block goes last whatever its size: a steady place is easier
        // to follow than one that moves as the scan goes on.
        let mut sizes: Vec<f64> = kept.iter().map(|k| k.0 as f64).collect();
        if rest > 0 {
            sizes.push(rest as f64);
        }
        for (i, r) in squarify(&sizes, area).into_iter().enumerate() {
            let g = (style.gap / 2.0).min(r.width() * 0.2).min(r.height() * 0.2);
            let rect = r.shrink(g);
            let (id, bytes, kind) = match kept.get(i) {
                None => (dir, rest, Kind::Rest { items: rest_items }),
                Some(&(b, c)) if !tree.node(c).is_dir() => (c, b, Kind::File),
                Some(&(b, c)) => {
                    let kind = if depth + 1 >= style.levels {
                        Kind::ClosedFolder
                    } else if rect.width() >= 44.0 && rect.height() >= style.header + 16.0 {
                        Kind::Folder
                    } else if rect.width() >= 9.0 && rect.height() >= 9.0 {
                        Kind::Untitled
                    } else {
                        Kind::ClosedFolder
                    };
                    (c, b, kind)
                }
            };
            let index = tiles.len() as u32;
            match kind {
                Kind::Folder => open.push_back((id, contents_area(rect, style), Some(index))),
                Kind::Untitled => open.push_back((id, rect, Some(index))),
                _ => {}
            }
            tiles.push(Tile { node: id, kind, rect, depth, parent, bytes });
        }
    }
    tiles
}

fn contents_area(folder: Rect, style: Style) -> Rect {
    Rect::from_min_max(
        pos2(folder.min.x + style.pad, folder.min.y + style.header),
        pos2(folder.max.x - style.pad, folder.max.y - style.pad),
    )
}
