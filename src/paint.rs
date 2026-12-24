//! What a block's colour stands for: its type, its main folder, or its age.

use crate::category::{CATEGORY_COUNT, Category};
use crate::tree::{Metric, NodeId, Tree, flag};
use std::cmp::Reverse;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum By {
    #[default]
    Type,
    Folder,
    Age,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    Type(Category),
    /// Place among the largest folders of the view; `SLOTS` is everything else.
    Folder(u8),
    /// Index into `AGE_LABELS`.
    Age(u8),
}

/// Folders with a colour of their own.
pub const SLOTS: usize = CATEGORY_COUNT - 1;
pub const AGES: usize = 5;
/// Label, and the filter that shows just this group.
pub const AGE_LABELS: [(&str, &str); AGES] = [
    ("This month", "newer:30d"),
    ("1 to 6 months", "older:30d newer:6m"),
    ("6 to 12 months", "older:6m newer:1y"),
    ("1 to 3 years", "older:1y newer:3y"),
    ("Over 3 years", "older:3y"),
];
const DAY: u32 = 86_400;

/// Age group of a file. Files with no date count as new, so they never look
/// like something to clean up.
pub fn age(mtime: u32, now: u32) -> u8 {
    if mtime == 0 {
        return 0;
    }
    match now.saturating_sub(mtime) / DAY {
        0..30 => 0,
        30..180 => 1,
        180..365 => 2,
        365..1095 => 3,
        _ => 4,
    }
}

/// The largest folders in `view`, which get their own colours. The order ignores
/// any filter, so a folder keeps its colour while searching.
pub fn main_folders(t: &Tree, view: NodeId) -> Vec<NodeId> {
    let mut v: Vec<NodeId> = t
        .node(view)
        .children()
        .filter(|&c| t.node(c).is_dir() && !t.node(c).has(flag::REMOVED) && t.node(c).size > 0)
        .collect();
    v.sort_by_key(|&c| (Reverse(t.node(c).size), c));
    v.truncate(SLOTS);
    v
}

/// The group that takes up most of a folder.
pub fn main_paint(t: &Tree, by: By, id: NodeId, metric: Metric, now: u32) -> Paint {
    let mut sums = [0u64; CATEGORY_COUNT];
    let mut todo = vec![id];
    while let Some(dir) = todo.pop() {
        for c in t.node(dir).children() {
            let n = t.node(c);
            if n.has(flag::REMOVED) {
            } else if n.is_dir() {
                todo.push(c);
            } else {
                let i = if by == By::Age { age(n.mtime, now) as usize } else { n.cat as usize };
                sums[i] += n.bytes(metric);
            }
        }
    }
    let top = (0..CATEGORY_COUNT).rev().max_by_key(|&i| sums[i]).unwrap_or(0);
    if by == By::Age { Paint::Age(top as u8) } else { Paint::Type(Category::ALL[top]) }
}

/// The colour group of any item inside `view`.
pub fn paint(t: &Tree, by: By, view: NodeId, folders: &[NodeId], id: NodeId, now: u32) -> Paint {
    match by {
        By::Type => Paint::Type(t.node(id).cat),
        By::Age => Paint::Age(age(t.node(id).mtime, now)),
        By::Folder => {
            let mut at = id;
            while at > view && t.node(at).parent != view {
                at = t.node(at).parent;
            }
            Paint::Folder(folders.iter().position(|&f| f == at).unwrap_or(SLOTS) as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Batch, ROOT};

    fn tree() -> Tree {
        let mut t = Tree::new("r");
        let mut b = Batch::default();
        b.push("big", 0, 0, 0, flag::DIR);
        b.push("small", 0, 0, 0, flag::DIR);
        b.push("loose.txt", 5, 5, 0, 0);
        let first = t.append_children(ROOT, &b);
        b.clear();
        b.push("film.mp4", 900, 900, 1000, 0);
        b.push("song.mp3", 90, 90, 1000, 0);
        t.append_children(first, &b);
        b.clear();
        b.push("a.zip", 50, 50, 1000, 0);
        t.append_children(first + 1, &b);
        t
    }

    fn at(t: &Tree, path: &str) -> NodeId {
        t.find(&path.split('/').map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn groups() {
        let t = tree();
        let at = |p| at(&t, p);
        let mains = main_folders(&t, ROOT);
        assert_eq!(mains, [at("big"), at("small")]);
        let of = |p, by| paint(&t, by, ROOT, &mains, at(p), 1000 + 400 * DAY);
        assert_eq!(of("small/a.zip", By::Folder), Paint::Folder(1));
        assert_eq!(of("loose.txt", By::Folder), Paint::Folder(SLOTS as u8));
        assert_eq!(of("big/film.mp4", By::Type), Paint::Type(Category::Video));
        assert_eq!(of("big/film.mp4", By::Age), Paint::Age(3));
        assert_eq!(main_paint(&t, By::Type, at("big"), Metric::OnDisk, 0), Paint::Type(Category::Video));
    }

    #[test]
    fn age_groups_match_their_filters() {
        use crate::filter::Filter;
        let t = tree();
        let film = at(&t, "big/film.mp4");
        for days in [0, 29, 31, 179, 181, 364, 366, 1094, 1096, 9000] {
            let now = 1000 + days * DAY + 10;
            let group = age(1000, now) as usize;
            for (i, (_, query)) in AGE_LABELS.iter().enumerate() {
                let hit = Filter::parse(query).matches_file(t.node(film), "mp4", 900, now);
                assert_eq!(hit, i == group, "{days} days, {query}");
            }
        }
    }
}
