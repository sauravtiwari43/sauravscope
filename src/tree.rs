//! Compact, append-only file tree built for millions of nodes.
//!
//! Children of a folder are contiguous, and a child's id is always greater than
//! its parent's, so one linear pass can carry facts down or totals up.

use crate::category::Category;
use std::collections::HashMap;
use std::ops::{Index, IndexMut};
use std::path::MAIN_SEPARATOR;

pub type NodeId = u32;
pub const ROOT: NodeId = 0;

pub mod flag {
    pub const DIR: u16 = 1;
    /// Junction, symlink or mount point: shown, never followed, counts as zero.
    pub const LINK: u16 = 1 << 1;
    /// Contents are in the cloud; reading them would start a download.
    pub const ONLINE: u16 = 1 << 2;
    /// Another name for a file that was already counted.
    pub const HARDLINK: u16 = 1 << 3;
    pub const DENIED: u16 = 1 << 4;
    pub const ERROR: u16 = 1 << 5;
    pub const REMOVED: u16 = 1 << 6;
    pub const HIDDEN: u16 = 1 << 7;
}

#[derive(Clone, Debug)]
pub struct Node {
    /// Logical bytes. For a folder, the total of everything inside.
    pub size: u64,
    /// Bytes allocated on disk.
    pub alloc: u64,
    pub parent: NodeId,
    pub first: NodeId,
    pub count: u32,
    /// Files inside (for a file: 1).
    pub files: u32,
    pub dirs: u32,
    /// Seconds since 1970, or 0 if unknown.
    pub mtime: u32,
    name: u32,
    name_len: u16,
    pub ext: u16,
    pub flags: u16,
    pub cat: Category,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.flags & flag::DIR != 0
    }
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
    pub fn children(&self) -> std::ops::Range<NodeId> {
        self.first..self.first + self.count
    }
    pub fn bytes(&self, metric: Metric) -> u64 {
        match metric {
            Metric::OnDisk => self.alloc,
            Metric::Logical => self.size,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Metric {
    #[default]
    OnDisk,
    Logical,
}

/// Grows in fixed blocks so adding a node never copies the existing ones
/// (a plain Vec would stall readers while it moves hundreds of megabytes).
pub struct Chunked<T> {
    chunks: Vec<Vec<T>>,
    len: usize,
}

const CHUNK: usize = 1 << 16;

impl<T> Default for Chunked<T> {
    fn default() -> Self {
        Self { chunks: Vec::new(), len: 0 }
    }
}

impl<T> Chunked<T> {
    pub fn push(&mut self, value: T) {
        if self.len == self.chunks.len() * CHUNK {
            self.chunks.push(Vec::with_capacity(CHUNK));
        }
        self.chunks.last_mut().unwrap().push(value);
        self.len += 1;
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<T> Index<NodeId> for Chunked<T> {
    type Output = T;
    fn index(&self, i: NodeId) -> &T {
        &self.chunks[i as usize / CHUNK][i as usize % CHUNK]
    }
}

impl<T> IndexMut<NodeId> for Chunked<T> {
    fn index_mut(&mut self, i: NodeId) -> &mut T {
        &mut self.chunks[i as usize / CHUNK][i as usize % CHUNK]
    }
}

const NAME_CHUNK: usize = 1 << 20;

#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    fn push(&mut self, name: &str) -> u32 {
        debug_assert!(name.len() < NAME_CHUNK);
        if self.0.last().is_none_or(|c| c.len() + name.len() > NAME_CHUNK) {
            self.0.push(String::with_capacity(NAME_CHUNK));
        }
        let chunk = self.0.len() - 1;
        let s = &mut self.0[chunk];
        let off = chunk * NAME_CHUNK + s.len();
        s.push_str(name);
        off as u32
    }
    fn get(&self, off: u32, len: u16) -> &str {
        if len == 0 {
            return "";
        }
        let start = off as usize % NAME_CHUNK;
        &self.0[off as usize / NAME_CHUNK][start..start + len as usize]
    }
}

/// One folder listing, stored without an allocation per entry.
#[derive(Default)]
pub struct Batch {
    names: String,
    pub entries: Vec<Entry>,
}

pub struct Entry {
    name: (u32, u16),
    pub size: u64,
    pub alloc: u64,
    pub mtime: u32,
    pub flags: u16,
}

impl Batch {
    pub fn clear(&mut self) {
        self.names.clear();
        self.entries.clear();
    }
    pub fn push(&mut self, name: &str, size: u64, alloc: u64, mtime: u32, flags: u16) {
        let off = self.names.len() as u32;
        self.names.push_str(name);
        self.entries.push(Entry { name: (off, name.len() as u16), size, alloc, mtime, flags });
    }
    pub fn name(&self, e: &Entry) -> &str {
        &self.names[e.name.0 as usize..e.name.0 as usize + e.name.1 as usize]
    }
}

pub struct ScanError {
    pub node: NodeId,
    pub code: u32,
}

pub struct Tree {
    pub nodes: Chunked<Node>,
    names: Names,
    ext_ids: HashMap<Box<str>, u16>,
    exts: Vec<Box<str>>,
    pub errors: Vec<ScanError>,
    /// Bumped on every change, so views know when to refresh.
    pub version: u64,
    /// True once a name needs more than the Latin fonts.
    pub wide_text: bool,
}

/// Lower-case extension without the dot; empty if there is no usable one.
pub fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let e = &name[i + 1..];
            if e.is_empty() || e.len() > 16 || e.contains(' ') { String::new() } else { e.to_lowercase() }
        }
        _ => String::new(),
    }
}

impl Tree {
    pub fn new(root_name: &str) -> Self {
        let mut t = Tree {
            nodes: Chunked::default(),
            names: Names::default(),
            ext_ids: HashMap::new(),
            exts: vec!["".into()],
            errors: Vec::new(),
            version: 1,
            wide_text: false,
        };
        t.ext_ids.insert("".into(), 0);
        let name = t.names.push(root_name);
        t.nodes.push(Node {
            size: 0,
            alloc: 0,
            parent: ROOT,
            first: 0,
            count: 0,
            files: 0,
            dirs: 0,
            mtime: 0,
            name,
            name_len: root_name.len() as u16,
            ext: 0,
            flags: flag::DIR,
            cat: Category::Other,
        });
        t
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn name(&self, id: NodeId) -> &str {
        let n = &self.nodes[id];
        self.names.get(n.name, n.name_len)
    }

    pub fn ext_name(&self, ext: u16) -> &str {
        &self.exts[ext as usize]
    }

    pub fn ext_count(&self) -> usize {
        self.exts.len()
    }

    fn intern_ext(&mut self, name: &str) -> u16 {
        let e = extension(name);
        if let Some(&id) = self.ext_ids.get(e.as_str()) {
            return id;
        }
        if self.exts.len() >= u16::MAX as usize {
            return 0;
        }
        let id = self.exts.len() as u16;
        self.exts.push(e.as_str().into());
        self.ext_ids.insert(e.into(), id);
        id
    }

    /// Attaches a folder's listing and adds its totals to every ancestor.
    /// Returns the id of the first child; the rest follow in order.
    pub fn append_children(&mut self, parent: NodeId, batch: &Batch) -> NodeId {
        let first = self.nodes.len() as NodeId;
        let (mut size, mut alloc, mut files, mut dirs) = (0u64, 0u64, 0u32, 0u32);
        for e in &batch.entries {
            let text = batch.name(e);
            let is_dir = e.flags & flag::DIR != 0;
            let (ext, cat) = if is_dir {
                (0, Category::Other)
            } else {
                let id = self.intern_ext(text);
                (id, Category::from_ext(&self.exts[id as usize]))
            };
            if !self.wide_text && text.chars().any(|c| c as u32 >= 0x0900) {
                self.wide_text = true;
            }
            let name = self.names.push(text);
            if is_dir {
                dirs += 1;
            } else {
                files += 1;
                size += e.size;
                alloc += e.alloc;
            }
            self.nodes.push(Node {
                size: if is_dir { 0 } else { e.size },
                alloc: if is_dir { 0 } else { e.alloc },
                parent,
                first: 0,
                count: 0,
                files: !is_dir as u32,
                dirs: 0,
                mtime: e.mtime,
                name,
                name_len: text.len() as u16,
                ext,
                flags: e.flags,
                cat,
            });
        }
        let p = &mut self.nodes[parent];
        p.first = first;
        p.count = batch.entries.len() as u32;
        self.for_ancestors(parent, |n| {
            n.size += size;
            n.alloc += alloc;
            n.files += files;
            n.dirs += dirs;
        });
        self.version += 1;
        first
    }

    /// Runs `f` on `id` and everything above it.
    fn for_ancestors(&mut self, mut id: NodeId, mut f: impl FnMut(&mut Node)) {
        loop {
            let n = &mut self.nodes[id];
            f(n);
            if id == ROOT {
                break;
            }
            id = n.parent;
        }
    }

    pub fn mark_error(&mut self, id: NodeId, code: u32) {
        self.nodes[id].flags |= if crate::os::ERROR_ACCESS_DENIED.contains(&code) { flag::DENIED } else { flag::ERROR };
        self.errors.push(ScanError { node: id, code });
        self.version += 1;
    }

    /// Takes a deleted item out of the totals. Its nodes stay allocated but hidden.
    pub fn remove(&mut self, id: NodeId) {
        if id == ROOT || self.is_removed(id) {
            return;
        }
        let n = self.nodes[id].clone();
        self.nodes[id].flags |= flag::REMOVED;
        self.for_ancestors(n.parent, |p| {
            p.size -= n.size;
            p.alloc -= n.alloc;
            p.files -= n.files;
            p.dirs -= n.dirs + n.is_dir() as u32;
        });
        self.version += 1;
    }

    /// Whether this item, or a folder that holds it, was removed.
    pub fn is_removed(&self, mut id: NodeId) -> bool {
        loop {
            if self.nodes[id].has(flag::REMOVED) {
                return true;
            }
            if id == ROOT {
                return false;
            }
            id = self.nodes[id].parent;
        }
    }

    pub fn path(&self, id: NodeId) -> String {
        let chain = self.chain(id);
        let mut out = self.name(ROOT).to_owned();
        for &n in &chain[1..] {
            if !out.ends_with(MAIN_SEPARATOR) {
                out.push(MAIN_SEPARATOR);
            }
            out.push_str(self.name(n));
        }
        out
    }

    /// Ids from the root down to `id`, both included.
    pub fn chain(&self, mut id: NodeId) -> Vec<NodeId> {
        let mut v = vec![id];
        while id != ROOT {
            id = self.nodes[id].parent;
            v.push(id);
        }
        v.reverse();
        v
    }

    pub fn is_within(&self, mut id: NodeId, ancestor: NodeId) -> bool {
        // Parents always have smaller ids, so the walk can stop early.
        while id > ancestor {
            id = self.nodes[id].parent;
        }
        id == ancestor
    }

    /// Follows names from the root as far as they still exist.
    pub fn find(&self, names: &[String]) -> NodeId {
        let mut at = ROOT;
        for name in names {
            match self.nodes[at].children().find(|&c| self.name(c) == name && !self.nodes[c].has(flag::REMOVED)) {
                Some(c) => at = c,
                None => break,
            }
        }
        at
    }

    /// The item at a full path, if the scan covers it. Ignores case.
    pub fn locate(&self, path: &str) -> Option<NodeId> {
        let split =
            |s: &str| s.split(MAIN_SEPARATOR).filter(|p| !p.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
        let (root, path) = (split(self.name(ROOT)), split(path));
        let mut at = ROOT;
        for name in path.strip_prefix(root.as_slice())? {
            let found = |c: &NodeId| !self.nodes[*c].has(flag::REMOVED) && self.name(*c).to_lowercase() == *name;
            at = self.nodes[at].children().find(found)?;
        }
        Some(at)
    }

    /// Whether an item is in the folder at `path`, or is that folder.
    pub fn is_path_within(&self, id: NodeId, path: &str) -> bool {
        let norm = |s: &str| s.trim_end_matches(MAIN_SEPARATOR).to_lowercase() + std::path::MAIN_SEPARATOR_STR;
        norm(&self.path(id)).starts_with(&norm(path))
    }

    /// Whether `id` or anything inside it has any of `flags`.
    pub fn any_inside(&self, id: NodeId, flags: u16) -> bool {
        let mut stack = vec![id];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if n.has(flag::REMOVED) {
                continue;
            }
            if n.has(flags) {
                return true;
            }
            stack.extend(n.children());
        }
        false
    }
}
