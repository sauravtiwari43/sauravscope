//! Finds files with the same contents.
//!
//! Only files of equal size are opened. A quick look at both ends rules most of
//! them out; the rest are read in full. Online-only files are never opened.

use crate::os;
use crate::tree::{NodeId, ROOT, Tree, flag};
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Smaller files are left out: they are many and free little.
pub const MIN_SIZE: u64 = 100 * 1024;
const END: usize = 16 * 1024;

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    /// Bytes to read and bytes read, once it is known what has to be read.
    pub total: AtomicU64,
    pub done: AtomicU64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub size: u64,
    /// Oldest first.
    pub files: Vec<NodeId>,
}

#[derive(Default, Debug)]
pub struct Found {
    /// Most reclaimable space first.
    pub groups: Vec<Group>,
    /// Files that could not be read or changed since the scan.
    pub unread: usize,
}

/// Folders whose contents belong to a program, wherever they are.
fn is_managed(name: &str) -> bool {
    const NAMES: [&str; 8] = [
        "node_modules",
        ".git",
        "$recycle.bin",
        "system volume information",
        ".trash",
        ".trashes",
        ".venv",
        "windowsapps",
    ];
    let n = name.to_lowercase();
    NAMES.contains(&n.as_str()) || n.ends_with(".app") || n.ends_with("library") && n.contains('.')
}

/// Marks everything that is inside `folders` or a folder managed by a program.
pub(crate) fn managed(tree: &RwLock<Tree>, folders: &[String]) -> Vec<bool> {
    let n = tree.read().nodes.len();
    let roots: Vec<NodeId> = {
        let t = tree.read();
        let inside = |f: &String| t.is_path_within(ROOT, f).then_some(ROOT);
        folders.iter().filter_map(|f| t.locate(f).or_else(|| inside(f))).collect()
    };
    let mut out = vec![false; n];
    const STEP: usize = 1 << 15;
    for start in (0..n).step_by(STEP) {
        let t = tree.read();
        for i in start..(start + STEP).min(n) {
            let id = i as NodeId;
            let node = t.node(id);
            out[i] = roots.contains(&id)
                || id != ROOT && (out[node.parent as usize] || node.is_dir() && is_managed(t.name(id)));
        }
    }
    out
}

pub fn find(tree: &RwLock<Tree>, view: NodeId, app_folders: &[String], min: u64, progress: &Progress) -> Found {
    let skip = managed(tree, app_folders);
    let mut by_size: HashMap<u64, Vec<NodeId>> = HashMap::new();
    {
        let t = tree.read();
        let mut stack = vec![view];
        while let Some(id) = stack.pop() {
            let n = t.node(id);
            if skip[id as usize] || n.has(flag::REMOVED | flag::LINK | flag::ONLINE | flag::HARDLINK) {
                continue;
            }
            if n.is_dir() {
                stack.extend(n.children());
            } else if n.size >= min.max(1) {
                by_size.entry(n.size).or_default().push(id);
            }
        }
    }
    by_size.retain(|_, v| v.len() > 1);
    let candidates: Vec<(NodeId, u64)> = by_size.iter().flat_map(|(&s, v)| v.iter().map(move |&n| (n, s))).collect();

    let unread = AtomicUsize::new(0);
    // Random keys: nobody can prepare two files that only look the same here.
    let keys = (RandomState::new(), RandomState::new());
    let quick = regroup(tree, &candidates, &unread, progress, |path, size| {
        let mut f = open(path, size)?;
        let mut h = keys.0.build_hasher();
        let mut buf = vec![0; END.min(size as usize)];
        f.read_exact(&mut buf)?;
        h.write(&buf);
        f.seek(SeekFrom::End(-(buf.len() as i64)))?;
        f.read_exact(&mut buf)?;
        h.write(&buf);
        Ok(h.finish())
    });
    let left: Vec<(NodeId, u64)> = quick.into_iter().flat_map(|(s, v)| v.into_iter().map(move |n| (n, s))).collect();
    progress.total.store(left.iter().map(|x| x.1).sum::<u64>().max(1), Relaxed);
    let same = regroup(tree, &left, &unread, progress, |path, size| {
        let mut f = open(path, size)?;
        let (mut a, mut b) = (keys.0.build_hasher(), keys.1.build_hasher());
        let mut buf = vec![0; 1 << 20];
        let mut read = 0;
        loop {
            if progress.cancel.load(Relaxed) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            a.write(&buf[..n]);
            b.write(&buf[..n]);
            read += n as u64;
            progress.done.fetch_add(n as u64, Relaxed);
        }
        if read != size {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok((a.finish(), b.finish()))
    });

    let t = tree.read();
    let mut groups: Vec<Group> = same
        .into_iter()
        .map(|(size, mut files)| {
            files.sort_by_key(|&n| (t.node(n).mtime, n));
            Group { size, files }
        })
        .collect();
    groups.sort_by_key(|g| (std::cmp::Reverse(g.size * (g.files.len() as u64 - 1)), g.files[0]));
    Found { groups, unread: unread.into_inner() }
}

fn open(path: &str, size: u64) -> std::io::Result<std::fs::File> {
    let f = os::open_local(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.len() != size {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(f)
}

/// Splits `files` into groups with the same size and the same `key`, dropping
/// files that are alone. A few threads, which suits both hard disks and SSDs.
fn regroup<K: Hash + Eq + Send>(
    tree: &RwLock<Tree>,
    files: &[(NodeId, u64)],
    unread: &AtomicUsize,
    progress: &Progress,
    key: impl Fn(&str, u64) -> std::io::Result<K> + Sync,
) -> Vec<(u64, Vec<NodeId>)> {
    let next = AtomicUsize::new(0);
    let groups: Mutex<HashMap<(u64, K), Vec<NodeId>>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..4.min(files.len()) {
            s.spawn(|| {
                os::never_download();
                while !progress.cancel.load(Relaxed)
                    && let Some(&(node, size)) = files.get(next.fetch_add(1, Relaxed))
                {
                    let path = tree.read().path(node);
                    match key(&path, size) {
                        Ok(k) => groups.lock().entry((size, k)).or_default().push(node),
                        Err(_) => {
                            unread.fetch_add(1, Relaxed);
                        }
                    }
                }
            });
        }
    });
    groups.into_inner().into_iter().filter(|(_, v)| v.len() > 1).map(|((s, _), v)| (s, v)).collect()
}
