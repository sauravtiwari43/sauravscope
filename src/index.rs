//! Names of every file on the computer, for finding one from any app.
//!
//! The index is one file that loads in a moment. It holds names, places, sizes
//! and dates, never anything from inside a file.

use crate::category::Category;
use crate::filter::Filter;
use crate::tree::{NodeId, ROOT, Tree, extension, flag};
use std::collections::BinaryHeap;
use std::io;
use std::path::Path;

const MAGIC: &[u8] = b"SauravScope index 1\n";
/// Bytes of one item in the file.
const SIZE: usize = 24;
/// Inside a folder that people seldom look in.
const LOW: u16 = 1 << 15;

#[derive(Clone, Copy)]
struct Item {
    size: u64,
    parent: u32,
    name: u32,
    mtime: u32,
    len: u16,
    flags: u16,
}

#[derive(Default)]
pub struct Index {
    /// When it was made.
    pub time: u32,
    names: Vec<u8>,
    items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub online: bool,
    /// Bytes; for a folder, everything inside.
    pub size: u64,
    pub mtime: u32,
    pub cat: Category,
}

/// Folders that hold what programs keep for themselves.
fn is_low(name: &str, parent_is_root: bool) -> bool {
    let n = name.to_ascii_lowercase();
    match n.as_str() {
        "appdata" | "node_modules" | "$recycle.bin" | "system volume information" | "__pycache__" => true,
        "windows" | "programdata" | "program files" | "program files (x86)" | "windows.old" => parent_is_root,
        "system" | "private" | "usr" | "opt" | "bin" | "sbin" => parent_is_root,
        "library" | "caches" => cfg!(target_os = "macos"),
        _ => n.starts_with('.') && n.len() > 1,
    }
}

impl Index {
    pub fn new(time: u32) -> Index {
        Index { time, ..Index::default() }
    }

    /// Adds everything a scan found.
    pub fn add(&mut self, t: &Tree) {
        let mut todo: Vec<(NodeId, u32)> = vec![(ROOT, u32::MAX)];
        while let Some((id, parent)) = todo.pop() {
            let n = t.node(id);
            if n.has(flag::REMOVED) {
                continue;
            }
            let name = t.name(id);
            let mut flags = n.flags & (flag::DIR | flag::ONLINE | flag::HIDDEN | flag::LINK);
            if parent != u32::MAX {
                let up = self.items[parent as usize];
                if up.flags & LOW != 0 || n.has(flag::HIDDEN) || n.is_dir() && is_low(name, up.parent == u32::MAX) {
                    flags |= LOW;
                }
            }
            let (Ok(at), Ok(here)) = (u32::try_from(self.names.len()), u32::try_from(self.items.len())) else {
                return;
            };
            let len = name.len().min(u16::MAX as usize);
            self.names.extend_from_slice(&name.as_bytes()[..len]);
            self.items.push(Item { size: n.size, parent, name: at, mtime: n.mtime, len: len as u16, flags });
            todo.extend(n.children().map(|c| (c, here)));
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn name(&self, i: &Item) -> &str {
        std::str::from_utf8(&self.names[i.name as usize..][..i.len as usize]).unwrap_or("")
    }

    fn path(&self, mut i: usize) -> String {
        let mut parts = Vec::new();
        loop {
            let item = &self.items[i];
            parts.push(self.name(item));
            if item.parent == u32::MAX {
                break;
            }
            i = item.parent as usize;
        }
        let mut path = String::new();
        for p in parts.iter().rev() {
            if !path.is_empty() && !path.ends_with(std::path::MAIN_SEPARATOR) {
                path.push(std::path::MAIN_SEPARATOR);
            }
            path.push_str(p);
        }
        path
    }

    /// The best `limit` items for a query in the language of the search box.
    pub fn find(&self, query: &str, limit: usize, now: u32) -> Vec<Hit> {
        let filter = Filter::parse(query);
        if filter.is_empty() {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
        let step = self.items.len().div_ceil(threads).max(1);
        let mut best: Vec<(i64, u32)> = std::thread::scope(|s| {
            let parts: Vec<_> = (0..self.items.len())
                .step_by(step)
                .map(|from| {
                    let filter = &filter;
                    s.spawn(move || self.find_in(filter, from..(from + step).min(self.items.len()), limit, now))
                })
                .collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        best.sort_unstable_by(|a, b| b.cmp(a));
        best.truncate(limit);
        best.into_iter()
            .map(|(_, i)| {
                let item = &self.items[i as usize];
                let name = self.name(item);
                Hit {
                    path: self.path(i as usize),
                    name: name.to_owned(),
                    is_dir: item.flags & flag::DIR != 0,
                    online: item.flags & flag::ONLINE != 0,
                    size: item.size,
                    mtime: item.mtime,
                    cat: Category::from_ext(&extension(name)),
                }
            })
            .collect()
    }

    fn find_in(&self, f: &Filter, range: std::ops::Range<usize>, limit: usize, now: u32) -> Vec<(i64, u32)> {
        let files_only = f.is_about_files();
        let excludes = f.terms.iter().any(|t| t.exclude);
        let mut top = BinaryHeap::new();
        for i in range {
            let item = &self.items[i];
            let is_dir = item.flags & flag::DIR != 0;
            if is_dir && files_only || item.parent == u32::MAX {
                continue;
            }
            let name = self.name(item);
            let mut bits = f.match_terms(name);
            // Words may be spread over the name and the folders around it. A name
            // with none of them only counts if something else picks files.
            if !excludes && !f.terms_ok(bits) && (bits == 0 && !files_only || f.terms.len() < 2 && bits != 0) {
                continue;
            }
            if files_only {
                let ext = extension(name);
                if !f.matches(Category::from_ext(&ext), &ext, item.flags, item.mtime, item.size, now) {
                    continue;
                }
            }
            if excludes || !f.terms_ok(bits) {
                let mut up = item.parent;
                while up != u32::MAX && (excludes || !f.terms_ok(bits)) {
                    let folder = &self.items[up as usize];
                    bits |= f.match_terms(self.name(folder));
                    up = folder.parent;
                }
                if !f.terms_ok(bits) {
                    continue;
                }
            }
            let score = (rank(f, name) - if item.flags & LOW != 0 { 40 } else { 0 }) + if is_dir { 2 } else { 0 };
            // Among equals, short names and recent changes come first.
            let score = (score << 40) - ((item.len as i64) << 32) + item.mtime as i64;
            top.push(std::cmp::Reverse((score, i as u32)));
            if top.len() > limit {
                top.pop();
            }
        }
        top.into_iter().map(|r| r.0).collect()
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        let mut out = Vec::with_capacity(MAGIC.len() + 12 + self.names.len() + self.items.len() * SIZE);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.time.to_le_bytes());
        out.extend_from_slice(&(self.names.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.items.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.names);
        for i in &self.items {
            out.extend_from_slice(&i.size.to_le_bytes());
            for v in [i.parent, i.name, i.mtime] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&i.len.to_le_bytes());
            out.extend_from_slice(&i.flags.to_le_bytes());
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written under another name first, so a crash never leaves half a file.
        let temp = file.with_extension(format!("{}.new", std::process::id()));
        std::fs::write(&temp, out)?;
        std::fs::rename(&temp, file).inspect_err(|_| drop(std::fs::remove_file(&temp)))
    }

    pub fn load(file: &Path) -> Option<Index> {
        Index::parse(&std::fs::read(file).ok()?)
    }

    fn parse(data: &[u8]) -> Option<Index> {
        let d = data.strip_prefix(MAGIC)?;
        let (head, d) = d.split_first_chunk::<12>()?;
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let (names, d) = d.split_at_checked(word(head, 4) as usize)?;
        let count = word(head, 8) as usize;
        if d.len() != count.checked_mul(SIZE)? {
            return None;
        }
        let mut items = Vec::with_capacity(count);
        for (n, b) in d.as_chunks::<SIZE>().0.iter().enumerate() {
            let i = Item {
                size: u64::from_le_bytes(b[..8].try_into().unwrap()),
                parent: word(b, 8),
                name: word(b, 12),
                mtime: word(b, 16),
                len: u16::from_le_bytes([b[20], b[21]]),
                flags: u16::from_le_bytes([b[22], b[23]]),
            };
            // A parent always comes first, so walking up always ends.
            let up = i.parent == u32::MAX || (i.parent as usize) < n;
            if !up || i.name as usize + i.len as usize > names.len() {
                return None;
            }
            items.push(i);
        }
        Some(Index { time: word(head, 0), names: names.to_vec(), items })
    }
}

/// How well a name fits the words looked for.
fn rank(f: &Filter, name: &str) -> i64 {
    let lower = name.to_lowercase();
    let stem = lower.rsplit_once('.').map_or(lower.as_str(), |s| if s.0.is_empty() { &lower } else { s.0 });
    f.terms
        .iter()
        .filter_map(|t| t.word())
        .map(|w| {
            let Some(at) = lower.find(w) else { return 0 };
            if lower == w || stem == w {
                return 100;
            }
            if at == 0 {
                return 60;
            }
            let starts = lower
                .match_indices(w)
                .any(|(i, _)| lower[..i].chars().next_back().is_some_and(|c| !c.is_alphanumeric()));
            if starts { 40 } else { 10 }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Batch;

    fn index() -> Index {
        let mut t = Tree::new("X:");
        let mut b = Batch::default();
        b.push("Users", 0, 0, 0, flag::DIR);
        b.push("Windows", 0, 0, 0, flag::DIR);
        let first = t.append_children(ROOT, &b);
        b.clear();
        b.push("Holiday photos", 0, 0, 50, flag::DIR);
        b.push("report.pdf", 900, 900, 100, 0);
        b.push("my report.docx", 10, 10, 200, 0);
        b.push("Sportreporter.txt", 10, 10, 300, 0);
        b.push("Résumé.pdf", 10, 10, 300, 0);
        let users = t.append_children(first, &b);
        b.clear();
        b.push("beach.jpg", 5000, 5000, 100, 0);
        t.append_children(users, &b);
        b.clear();
        b.push("report.exe", 77, 77, 900, 0);
        t.append_children(first + 1, &b);
        let mut i = Index { time: 5, ..Index::default() };
        i.add(&t);
        i
    }

    fn names(i: &Index, q: &str) -> Vec<String> {
        i.find(q, 10, 1000).into_iter().map(|h| h.name).collect()
    }

    #[test]
    fn best_match_first() {
        let i = index();
        assert_eq!(names(&i, "report"), ["report.pdf", "report.exe", "my report.docx", "Sportreporter.txt"]);
        assert_eq!(names(&i, "RÉSUMÉ"), ["Résumé.pdf"]);
        assert_eq!(names(&i, "report -my .pdf"), ["report.pdf"]);
        assert_eq!(names(&i, "holiday"), ["Holiday photos"]);
        assert_eq!(names(&i, "beach holiday"), ["beach.jpg"]);
        assert_eq!(names(&i, "type:image >1kb"), ["beach.jpg"]);
        assert_eq!(names(&i, "holiday .jpg"), ["beach.jpg"]);
        assert_eq!(names(&i, "report -windows -my"), ["report.pdf", "Sportreporter.txt"]);
        assert!(names(&i, "").is_empty() && names(&i, "nowhere").is_empty());
        assert_eq!(i.find("report", 1, 1000).len(), 1);
    }

    #[test]
    fn paths_lead_to_the_file() {
        let hit = &index().find("beach", 5, 1000)[0];
        let sep = std::path::MAIN_SEPARATOR_STR;
        assert_eq!(hit.path, ["X:", "Users", "Holiday photos", "beach.jpg"].join(sep));
        assert_eq!((hit.size, hit.cat, hit.is_dir), (5000, Category::Image, false));
    }

    #[test]
    fn saved_and_loaded_the_same() {
        let i = index();
        let file = std::env::temp_dir().join(format!("sauravscope-index-{}", std::process::id()));
        i.save(&file).unwrap();
        let again = Index::load(&file).unwrap();
        let data = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!((again.time, again.len()), (5, i.len()));
        assert_eq!(names(&again, "report"), names(&i, "report"));
        // Damaged files are refused, never read past the end.
        for cut in [0, 5, 25, 40, data.len() - 1] {
            assert!(Index::parse(&data[..cut]).is_none());
        }
        for at in 0..data.len() {
            let mut bad = data.clone();
            bad[at] ^= 0xff;
            if let Some(i) = Index::parse(&bad) {
                i.find("report beach", 5, 1000);
            }
        }
    }
}
