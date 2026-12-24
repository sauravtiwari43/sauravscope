//! Remembers the sizes from earlier scans, and works out what changed since.
//!
//! A record holds every folder and every file of 1 MB or more. It stays on this
//! computer, next to the preferences.

use crate::tree::{Metric, NodeId, ROOT, Tree, flag};
use parking_lot::RwLock;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"SauravScope scan 1\n";
const SMALL: u64 = 1 << 20;
/// Records kept for one place.
const KEEP: usize = 12;

struct Rec {
    name: (u32, u32),
    size: u64,
    alloc: u64,
    dir: bool,
    /// Index after the last thing inside this one.
    end: u32,
}

/// An earlier scan, read back.
pub struct Past {
    pub time: u32,
    names: String,
    recs: Vec<Rec>,
}

impl Past {
    fn name(&self, i: usize) -> &str {
        let (a, b) = self.recs[i].name;
        &self.names[a as usize..b as usize]
    }
    fn bytes(&self, i: usize, m: Metric) -> u64 {
        if m == Metric::OnDisk { self.recs[i].alloc } else { self.recs[i].size }
    }
    fn children(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let end = self.recs[i].end as usize;
        let mut at = i + 1;
        std::iter::from_fn(move || {
            (at < end).then(|| {
                let now = at;
                at = self.recs[now].end as usize;
                now
            })
        })
    }
}

/// Drive letters and names ignore case on Windows, and usually on a Mac.
fn key(root: &str) -> String {
    // FNV-1a: must give the same answer in every version of the app.
    let h = root
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

/// Times of the records for `root`, newest first.
pub fn list(dir: &Path, root: &str) -> Vec<u32> {
    let prefix = key(root) + "-";
    let mut v: Vec<u32> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix(&prefix)?.strip_suffix(".scan")?.parse().ok())
        .collect();
    v.sort_by_key(|&t| Reverse(t));
    v
}

fn file(dir: &Path, root: &str, time: u32) -> PathBuf {
    dir.join(format!("{}-{time}.scan", key(root)))
}

/// Forgets every record.
pub fn clear(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "scan") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn number(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Saves the scan and thins out old records.
pub fn save(dir: &Path, root: &str, tree: &RwLock<Tree>, time: u32) -> io::Result<()> {
    let mut out = MAGIC.to_vec();
    {
        let t = tree.read();
        // A folder's children follow it, and a closing entry ends them.
        let mut stack = vec![Some(ROOT)];
        while let Some(next) = stack.pop() {
            let Some(id) = next else {
                out.push(0);
                continue;
            };
            let n = t.node(id);
            if n.has(flag::REMOVED | flag::LINK) || !n.is_dir() && n.size.max(n.alloc) < SMALL {
                continue;
            }
            out.push(if n.is_dir() { 2 } else { 1 });
            let name = t.name(id).as_bytes();
            number(&mut out, name.len() as u64);
            out.extend_from_slice(name);
            number(&mut out, n.size);
            number(&mut out, n.alloc);
            if n.is_dir() {
                stack.push(None);
                stack.extend(n.children().map(Some));
            }
        }
    }
    std::fs::create_dir_all(dir)?;
    // Written under another name first, so a crash never leaves half a record.
    let temp = dir.join(format!("{}.new", key(root)));
    let mut f = std::fs::File::create(&temp)?;
    f.write_all(&out)?;
    drop(f);
    std::fs::rename(&temp, file(dir, root, time))?;

    let mut times = list(dir, root);
    while times.len() > KEEP {
        // Drop the record whose neighbours are closest together, so the rest
        // still reach far back. The newest and the oldest always stay.
        let i = (1..times.len() - 1).min_by_key(|&i| times[i - 1] - times[i + 1]).unwrap();
        let _ = std::fs::remove_file(file(dir, root, times.remove(i)));
    }
    Ok(())
}

pub fn load(dir: &Path, root: &str, time: u32) -> Option<Past> {
    parse(&std::fs::read(file(dir, root, time)).ok()?, time)
}

fn parse(data: &[u8], time: u32) -> Option<Past> {
    let mut d = data.strip_prefix(MAGIC)?;
    fn num(d: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&b, rest) = d.split_first()?;
            *d = rest;
            v |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }
    let mut p = Past { time, names: String::new(), recs: Vec::new() };
    let mut open: Vec<usize> = Vec::new();
    while let Some((&kind, rest)) = d.split_first() {
        d = rest;
        if kind == 0 {
            let i = open.pop()?;
            p.recs[i].end = p.recs.len() as u32;
            continue;
        }
        // Only the root stands outside a folder.
        if kind > 2 || open.is_empty() && !p.recs.is_empty() {
            return None;
        }
        let len = usize::try_from(num(&mut d)?).ok()?;
        let name = std::str::from_utf8(d.get(..len)?).ok()?;
        d = &d[len..];
        let from = p.names.len() as u32;
        p.names.push_str(name);
        let (size, alloc) = (num(&mut d)?, num(&mut d)?);
        let i = p.recs.len();
        p.recs.push(Rec { name: (from, p.names.len() as u32), size, alloc, dir: kind == 2, end: i as u32 + 1 });
        if kind == 2 {
            open.push(i);
        }
    }
    (open.is_empty() && !p.recs.is_empty()).then_some(p)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The item now, or None if it is gone.
    pub node: Option<NodeId>,
    pub name: String,
    /// Where it is, below the compared folder.
    pub place: String,
    pub before: u64,
    pub now: u64,
    pub is_new: bool,
}

impl Change {
    pub fn delta(&self) -> i64 {
        self.now as i64 - self.before as i64
    }
}

pub struct Changes {
    pub before: u64,
    pub now: u64,
    /// Largest change first, whether up or down.
    pub items: Vec<Change>,
}

/// What changed inside `view`, or None if the folder did not exist back then.
///
/// Each item directly in `view` is followed down to the place that explains most
/// of its change. `whole` lists folders that are never entered.
pub fn compare(t: &Tree, view: NodeId, past: &Past, metric: Metric, whole: &[String]) -> Option<Changes> {
    let mut at = 0;
    for &n in &t.chain(view)[1..] {
        at = past.children(at).find(|&i| past.recs[i].dir && past.name(i) == t.name(n))?;
    }
    let whole: Vec<NodeId> = whole.iter().filter_map(|p| t.locate(p)).collect();
    let mut items = Vec::new();
    for mut c in step(t, view, past, at, metric, "") {
        while let (Some(node), Some(old)) = (c.0.node, c.1)
            && t.node(node).is_dir()
            && past.recs[old].dir
            && !whole.contains(&node)
        {
            let place = join(&c.0.place, &c.0.name);
            let best = step(t, node, past, old, metric, &place).into_iter().max_by_key(|x| x.0.delta().unsigned_abs());
            match best {
                // The rest of the change must be small, and in the same direction.
                Some(b)
                    if b.0.delta().signum() == c.0.delta().signum()
                        && b.0.delta().abs_diff(c.0.delta()) <= c.0.delta().unsigned_abs() / 5 =>
                {
                    c = b
                }
                _ => break,
            }
        }
        items.push(c.0);
    }
    // Changes too small to matter only hide the others.
    items.retain(|c| c.delta().unsigned_abs() >= SMALL);
    items.sort_by_key(|c| Reverse(c.delta().unsigned_abs()));
    Some(Changes { before: past.bytes(at, metric), now: t.node(view).bytes(metric), items })
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() { b.to_owned() } else { format!("{a}{}{b}", std::path::MAIN_SEPARATOR) }
}

/// Changes of the items directly inside one folder, with their old record.
fn step(t: &Tree, node: NodeId, past: &Past, at: usize, m: Metric, place: &str) -> Vec<(Change, Option<usize>)> {
    let mut old: HashMap<&str, usize> = past.children(at).map(|i| (past.name(i), i)).collect();
    let mut out = Vec::new();
    for c in t.node(node).children() {
        let n = t.node(c);
        if n.has(flag::REMOVED | flag::LINK) {
            continue;
        }
        let name = t.name(c);
        let o = old.remove(name);
        // A small file has no record, so it cannot be called new.
        if o.is_none() && !n.is_dir() && n.size.max(n.alloc) < SMALL {
            continue;
        }
        let (before, now) = (o.map_or(0, |i| past.bytes(i, m)), n.bytes(m));
        if before != now {
            let ch = Change {
                node: Some(c),
                name: name.to_owned(),
                place: place.to_owned(),
                before,
                now,
                is_new: o.is_none(),
            };
            out.push((ch, o));
        }
    }
    for (name, i) in old {
        let before = past.bytes(i, m);
        if before > 0 {
            let ch =
                Change { node: None, name: name.to_owned(), place: place.to_owned(), before, now: 0, is_new: false };
            out.push((ch, Some(i)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_records_are_refused() {
        let good = [MAGIC, &[2, 1, b'r', 5, 5, 1, 1, b'f', 5, 5, 0]].concat();
        assert_eq!(parse(&good, 1).unwrap().recs.len(), 2);
        for n in 0..good.len() {
            assert!(parse(&good[..n], 1).is_none(), "{n}");
        }
        let mut two_roots = good.clone();
        two_roots.extend([1, 1, b'x', 0, 0]);
        assert!(parse(&two_roots, 1).is_none());
        assert!(parse(&[MAGIC, &[0]].concat(), 1).is_none());
        assert!(parse(&[MAGIC, &[2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1]].concat(), 1).is_none());
    }
}
