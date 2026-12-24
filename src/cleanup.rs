//! Suggests things that can probably go. It only suggests: nothing is chosen
//! or removed without the user.

use crate::dupes::managed;
use crate::os::Places;
use crate::tree::{Metric, NodeId, Tree, flag};
use parking_lot::RwLock;
use std::cmp::Reverse;

const DAY: u32 = 86_400;
const FORGOTTEN: u64 = 500 << 20;
/// More would only make the list harder to use.
const MAX_ITEMS: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    Temporary,
    Installer,
    OldDownload,
    Forgotten,
}

impl Reason {
    pub const ALL: [Reason; 4] = [Reason::Temporary, Reason::Installer, Reason::OldDownload, Reason::Forgotten];

    pub fn title(self) -> &'static str {
        match self {
            Reason::Temporary => "Temporary files",
            Reason::Installer => "Installers",
            Reason::OldDownload => "Old downloads",
            Reason::Forgotten => "Large and old",
        }
    }
    pub fn why(self) -> &'static str {
        match self {
            Reason::Temporary => "Left by apps, unchanged for a month",
            Reason::Installer => "In Downloads for over a week",
            Reason::OldDownload => "Unchanged for 6 months",
            Reason::Forgotten => "Over 500 MB, unchanged for a year",
        }
    }
}

pub struct Suggestion {
    pub reason: Reason,
    /// Largest first.
    pub items: Vec<NodeId>,
}

const INSTALLERS: [&str; 10] = ["exe", "msi", "msix", "msixbundle", "appx", "dmg", "pkg", "iso", "apk", "deb"];
const PARTIAL: [&str; 5] = ["crdownload", "part", "partial", "download", "tmp"];

pub fn suggest(tree: &RwLock<Tree>, places: &Places, metric: Metric, now: u32) -> Vec<Suggestion> {
    let skip = managed(tree, &places.apps);
    let t = tree.read();
    let old = |id: NodeId, days: u32| {
        let m = newest(&t, id);
        m > 0 && now.saturating_sub(m) > days * DAY
    };
    let mut found: Vec<(Reason, NodeId)> = Vec::new();
    for folder in places.temp.iter().filter_map(|p| t.locate(p)) {
        found.extend(t.node(folder).children().filter(|&c| old(c, 30)).map(|c| (Reason::Temporary, c)));
    }
    let downloads = places.downloads.as_ref().and_then(|p| t.locate(p));
    if let Some(folder) = downloads {
        for c in t.node(folder).children() {
            let ext = t.ext_name(t.node(c).ext);
            let file = !t.node(c).is_dir();
            if file && PARTIAL.contains(&ext) && old(c, 30) {
                found.push((Reason::Temporary, c));
            } else if file && INSTALLERS.contains(&ext) && old(c, 7) {
                found.push((Reason::Installer, c));
            } else if old(c, 183) {
                found.push((Reason::OldDownload, c));
            }
        }
    }
    for i in 0..skip.len() as NodeId {
        let n = t.node(i);
        if !n.is_dir()
            && n.bytes(metric) >= FORGOTTEN
            && !skip[i as usize]
            && old(i, 365)
            && downloads.is_none_or(|d| !t.is_within(i, d))
        {
            found.push((Reason::Forgotten, i));
        }
    }
    // Online-only files cannot be restored from the bin, so they never qualify.
    found.retain(|&(_, i)| {
        t.node(i).bytes(metric) > 0
            && !t.is_removed(i)
            && !t.any_inside(i, flag::ONLINE | flag::LINK)
            && crate::os::protected(&t.path(i)).is_none()
    });
    found.sort_by_key(|&(_, i)| Reverse(t.node(i).bytes(metric)));
    Reason::ALL
        .into_iter()
        .map(|reason| Suggestion {
            reason,
            items: found.iter().filter(|f| f.0 == reason).map(|f| f.1).take(MAX_ITEMS).collect(),
        })
        .filter(|s| !s.items.is_empty())
        .collect()
}

/// Last change of an item or anything inside it.
fn newest(t: &Tree, id: NodeId) -> u32 {
    let mut stack = vec![id];
    let mut best = 0;
    while let Some(i) = stack.pop() {
        let n = t.node(i);
        best = best.max(n.mtime);
        stack.extend(n.children());
    }
    best
}
