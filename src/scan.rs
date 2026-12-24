//! Parallel, cancellable folder scanner.
//!
//! Files are never opened, so online-only files are never downloaded.

use crate::tree::{Batch, NodeId, ROOT, Tree};
use parking_lot::{Condvar, Mutex, RwLock};
use std::collections::{HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Lists one folder, the way each system does it best.
#[cfg(target_os = "macos")]
#[path = "scan/macos.rs"]
mod list;
#[cfg(windows)]
#[path = "scan/windows.rs"]
mod list;

struct Job {
    id: NodeId,
    path: list::Folder,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    busy: usize,
    workers: usize,
}

struct Shared {
    tree: Arc<RwLock<Tree>>,
    queue: Mutex<Queue>,
    wake: Condvar,
    cancel: AtomicBool,
    finished: AtomicBool,
    /// Milliseconds the scan took, once finished.
    took_ms: AtomicU64,
    started: Instant,
    links: Option<LinkSet>,
    #[cfg(target_os = "macos")]
    disk: list::Disk,
    current: Mutex<String>,
    root_error: Mutex<Option<u32>>,
    notify: Box<dyn Fn() + Send + Sync>,
}

/// A running or finished scan. Dropping it stops the workers.
pub struct Scan {
    shared: Arc<Shared>,
    pub root: String,
}

impl Scan {
    /// Starts scanning in the background. `notify` runs once when it ends.
    pub fn start(root: &str, notify: impl Fn() + Send + Sync + 'static) -> Scan {
        let root =
            std::path::absolute(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| root.to_owned());
        let shared = Arc::new(Shared {
            tree: Arc::new(RwLock::new(Tree::new(&root))),
            queue: Mutex::default(),
            wake: Condvar::new(),
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            took_ms: AtomicU64::new(0),
            started: Instant::now(),
            links: list::has_hard_links(&root).then(LinkSet::default),
            #[cfg(target_os = "macos")]
            disk: list::Disk::of(&root),
            current: Mutex::new(root.clone()),
            root_error: Mutex::new(None),
            notify: Box::new(notify),
        });
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16);
        {
            let mut q = shared.queue.lock();
            q.jobs.push_back(Job { id: ROOT, path: list::folder(&root) });
            q.workers = threads;
        }
        for i in 0..threads {
            let s = shared.clone();
            std::thread::Builder::new()
                .name(format!("scan-{i}"))
                .spawn(move || worker(&s))
                .expect("could not start a scan thread");
        }
        Scan { shared, root }
    }

    pub fn tree(&self) -> &Arc<RwLock<Tree>> {
        &self.shared.tree
    }
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Relaxed);
        // Take the lock so a worker about to sleep cannot miss the wake-up.
        drop(self.shared.queue.lock());
        self.shared.wake.notify_all();
    }
    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Relaxed)
    }
    pub fn was_cancelled(&self) -> bool {
        self.shared.cancel.load(Relaxed)
    }
    pub fn elapsed(&self) -> Duration {
        if self.is_finished() {
            Duration::from_millis(self.shared.took_ms.load(Relaxed))
        } else {
            self.shared.started.elapsed()
        }
    }
    /// A folder being read right now.
    pub fn current(&self) -> String {
        self.shared.current.lock().clone()
    }
    /// Set when the chosen folder itself could not be read.
    pub fn root_error(&self) -> Option<u32> {
        *self.shared.root_error.lock()
    }
    /// Blocks until the workers stop. For tests and command-line use.
    pub fn wait(&self) {
        while !self.is_finished() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn worker(s: &Shared) {
    let mut reader = list::Reader::new();
    let mut batch = Batch::default();
    let mut subdirs: Vec<(u32, list::Folder)> = Vec::new();
    loop {
        let job = {
            let mut q = s.queue.lock();
            loop {
                if s.cancel.load(Relaxed) || (q.jobs.is_empty() && q.busy == 0) {
                    q.workers -= 1;
                    let last = q.workers == 0;
                    drop(q);
                    s.wake.notify_all();
                    if last {
                        s.took_ms.store(s.started.elapsed().as_millis() as u64, Relaxed);
                        s.finished.store(true, Relaxed);
                        (s.notify)();
                    }
                    return;
                }
                if let Some(j) = q.jobs.pop_front() {
                    q.busy += 1;
                    break j;
                }
                s.wake.wait(&mut q);
            }
        };

        if let Some(mut c) = s.current.try_lock() {
            c.clear();
            list::describe(&job.path, &mut c);
        }

        batch.clear();
        subdirs.clear();
        let result = reader.list(&job, s, &mut batch, &mut subdirs);

        let mut tree = s.tree.write();
        let first = tree.append_children(job.id, &batch);
        if let Err(code) = result {
            tree.mark_error(job.id, code);
            if job.id == ROOT {
                *s.root_error.lock() = Some(code);
            }
        }
        drop(tree);

        let mut q = s.queue.lock();
        q.busy -= 1;
        let added = subdirs.len();
        q.jobs.extend(subdirs.drain(..).map(|(i, path)| Job { id: first + i, path }));
        let idle = q.jobs.is_empty() && q.busy == 0;
        drop(q);
        if idle || added > 1 {
            s.wake.notify_all();
        } else if added == 1 {
            s.wake.notify_one();
        }
    }
}

/// File ids seen so far, so a file with several names is counted once.
struct LinkSet {
    shards: Vec<Mutex<HashSet<u64, BuildHasherDefault<IdHasher>>>>,
}

impl Default for LinkSet {
    fn default() -> Self {
        Self { shards: (0..64).map(|_| Mutex::default()).collect() }
    }
}

impl LinkSet {
    fn first_seen(&self, id: u64) -> bool {
        // 0 and all-ones mean "no usable id".
        if id == 0 || id == u64::MAX {
            return true;
        }
        self.shards[(id % 64) as usize].lock().insert(id)
    }
}

/// File ids are already well spread; one multiply is enough.
#[derive(Default)]
struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    fn write_u64(&mut self, v: u64) {
        let x = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 32);
    }
}
