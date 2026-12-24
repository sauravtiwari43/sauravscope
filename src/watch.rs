//! Notices drives filling up, says which folder grew, and keeps the index of
//! file names fresh.

use crate::format;
use crate::history::{self, Changes};
use crate::index::Index;
use crate::os::{self, Drive, DriveKind};
use crate::scan::Scan;
use crate::tree::{Metric, ROOT, Tree};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

const GB: u64 = 1 << 30;
const DAY: u32 = 86_400;

pub fn index_file() -> Option<PathBuf> {
    Some(os::cache_dir()?.join("names.index"))
}

pub fn history_dir() -> Option<PathBuf> {
    Some(os::settings_dir()?.join("history"))
}

/// How full a drive is, from 0 for fine to 3 for almost no space left. `slack`
/// makes the limits a little wider.
fn level(total: u64, free: u64, slack: f64) -> u8 {
    let below = |share: f64, most: u64| (free as f64) < (total as f64 * share).min(most as f64) * slack;
    [(0.10, 50 * GB), (0.05, 20 * GB), (0.02, 5 * GB)].iter().filter(|x| below(x.0, x.1)).count() as u8
}

/// Remembers which drives were already warned about.
#[derive(Default)]
pub struct Watch {
    told: HashMap<String, u8>,
}

impl Watch {
    pub fn load(file: &Path) -> Watch {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let told =
            text.lines().filter_map(|l| l.rsplit_once('=')).filter_map(|(r, n)| Some((r.into(), n.parse().ok()?)));
        Watch { told: told.collect() }
    }

    pub fn save(&self, file: &Path) {
        let text: String = self.told.iter().map(|(r, n)| format!("{r}={n}\n")).collect();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(file));
        let _ = std::fs::write(file, text);
    }

    /// The drives that just became fuller than anyone was told.
    pub fn check<'a>(&mut self, drives: &'a [Drive]) -> Vec<&'a Drive> {
        let mut out = Vec::new();
        for d in drives.iter().filter(|d| d.kind == DriveKind::Fixed && d.total > 0) {
            let told = self.told.get(&d.root).copied().unwrap_or(0);
            let now = level(d.total, d.free, 1.0);
            if now > told {
                out.push(d);
                self.told.insert(d.root.clone(), now);
            } else {
                // Only a clear improvement counts, so that a drive right at the
                // limit does not warn over and over.
                let calm = level(d.total, d.free, 1.25);
                if calm < told {
                    self.told.insert(d.root.clone(), calm);
                }
            }
        }
        out
    }
}

/// Words for the folder that grew the most, like `“Videos” grew by 12 GB`.
pub fn growth(c: &Changes, since: u32, now: u32) -> Option<String> {
    let top = c.items.iter().filter(|i| i.delta() > 0).max_by_key(|i| i.delta())?;
    let grew = top.delta() as u64;
    if grew < 100 << 20 {
        return None;
    }
    let days = (now.saturating_sub(since) / DAY).max(1) as u64;
    let place = if top.place.is_empty() {
        &top.name
    } else {
        &format!("{}{}{}", top.place, std::path::MAIN_SEPARATOR, top.name)
    };
    Some(format!("“{place}” grew by {} in {}.", format::bytes(grew), format::plural(days, "day", "days")))
}

/// The record to compare with: about a week old, or else the oldest.
fn reference(times: &[u32], now: u32) -> Option<u32> {
    times.iter().copied().find(|&t| now.saturating_sub(t) >= 7 * DAY).or(times.last().copied())
}

/// What grew on a drive since about a week ago, judging by a fresh scan of it.
pub fn what_grew(root: &str, tree: &RwLock<Tree>, now: u32) -> Option<String> {
    let dir = history_dir()?;
    let time = reference(&history::list(&dir, root), now)?;
    let past = history::load(&dir, root, time)?;
    let changes = history::compare(&tree.read(), ROOT, &past, Metric::OnDisk, &os::shared_storage())?;
    growth(&changes, time, now)
}

/// Text of a warning about a drive.
pub fn warning(d: &Drive, grew: Option<&str>) -> (String, String) {
    let name = d.root.trim_end_matches(['\\', ':']);
    let name = if cfg!(windows) { format!("Drive {name}") } else { d.label.clone() };
    let mut text = format!("{} free of {}.", format::bytes(d.free), format::bytes(d.total));
    if let Some(g) = grew {
        text = format!("{text} {g}");
    }
    (format!("{name} is nearly full"), text)
}

/// Scans a folder and waits for it. None if `stop` was set meanwhile.
pub fn scan(root: &str, stop: &AtomicBool) -> Option<Scan> {
    let scan = Scan::start(root, || {});
    while !scan.is_finished() {
        if stop.load(Relaxed) {
            scan.cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    (!scan.was_cancelled()).then_some(scan)
}

/// Reads the names of everything on the fixed drives and saves the index. `each`
/// sees every finished scan.
pub fn refresh(now: u32, stop: &AtomicBool, each: impl Fn(&Drive, &Scan)) -> Option<Index> {
    let mut index = Index::new(now);
    for d in os::drives().iter().filter(|d| d.kind == DriveKind::Fixed) {
        let s = scan(&d.root, stop)?;
        index.add(&s.tree().read());
        each(d, &s);
    }
    if let Some(file) = index_file() {
        // Without the file the next search is only slower to start.
        let _ = index.save(&file);
    }
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Change;

    fn drive(free_gb: u64) -> Drive {
        Drive {
            root: "C:\\".into(),
            label: "Disk".into(),
            file_system: String::new(),
            kind: DriveKind::Fixed,
            total: 500 * GB,
            free: free_gb * GB,
        }
    }

    #[test]
    fn warns_once_per_level() {
        let mut w = Watch::default();
        let mut warned = |gb| !w.check(&[drive(gb)]).is_empty();
        assert!(!warned(200));
        assert!(warned(49));
        assert!(!warned(48) && !warned(51) && !warned(49), "wavers around the limit");
        assert!(warned(19) && warned(4) && !warned(3));
        assert!(!warned(100));
        assert!(warned(40), "it filled up again");
    }

    #[test]
    fn remembers_over_a_restart() {
        let file = std::env::temp_dir().join(format!("sauravscope-watch-{}", std::process::id()));
        let mut w = Watch::default();
        assert_eq!(w.check(&[drive(30)]).len(), 1);
        w.save(&file);
        let mut again = Watch::load(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(again.check(&[drive(30)]).is_empty());
        assert!(Watch::load(&file).told.is_empty());
    }

    #[test]
    fn names_the_folder_that_grew() {
        let c = |name: &str, place: &str, before: u64, now: u64| Change {
            node: None,
            name: name.into(),
            place: place.into(),
            before: before * GB,
            now: now * GB,
            is_new: false,
        };
        let all = |items| Changes { before: 0, now: 0, items };
        let v = all(vec![c("Old", "", 90, 1), c("Videos", "", 10, 22), c("x", "", 0, 2)]);
        assert_eq!(growth(&v, 1000, 1000 + 6 * DAY).unwrap(), "“Videos” grew by 12.0 GB in 6 days.");
        assert_eq!(growth(&all(vec![c("Old", "", 90, 1)]), 0, 0), None);
        assert_eq!(reference(&[90 * DAY, 88 * DAY, 80 * DAY, 10 * DAY], 90 * DAY), Some(80 * DAY));
        assert_eq!(reference(&[90 * DAY, 88 * DAY], 90 * DAY), Some(88 * DAY));
        assert_eq!(reference(&[], 5), None);
    }
}
