//! Lists folders with `readdir` and `lstat`, neither of which opens a file.

use super::{Job, Shared};
use crate::os::DATA_VOLUME;
use crate::tree::{Batch, flag};
use std::ffi::c_int;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

pub type Folder = PathBuf;

pub fn folder(root: &str) -> Folder {
    PathBuf::from(root)
}

pub fn has_hard_links(_: &str) -> bool {
    true
}

/// Readable form of a folder's path.
pub fn describe(path: &Folder, out: &mut String) {
    out.push_str(&path.to_string_lossy());
}

/// The disk being scanned. Other disks mounted inside it are not entered.
pub struct Disk {
    devices: Vec<u64>,
    /// Set when scanning from `/`, whose folders already show this one's contents.
    twin: Option<&'static Path>,
}

impl Disk {
    pub fn of(root: &str) -> Disk {
        let device = |p: &str| std::fs::metadata(p).map(|m| m.dev()).ok();
        let mut devices: Vec<u64> = device(root).into_iter().collect();
        let mut twin = None;
        // The startup disk is a read-only system volume and a data volume shown
        // as one. Seen from the system side, /Users and others are on the second.
        if !devices.is_empty() && device(root) == device("/") {
            devices.extend(device(DATA_VOLUME));
            twin = Some(Path::new(DATA_VOLUME));
        }
        Disk { devices, twin }
    }
}

/// Content is in the cloud only (`SF_DATALESS` in <sys/stat.h>).
const DATALESS: u32 = 0x4000_0000;
/// Hidden in Finder.
const HIDDEN: u32 = 0x8000;

unsafe extern "C" {
    // From <sys/resource.h>.
    fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
}

/// One per worker thread.
pub struct Reader;

impl Reader {
    pub fn new() -> Reader {
        const VFS_MATERIALIZE_DATALESS_FILES: c_int = 3;
        const SCOPE_THREAD: c_int = 1;
        const OFF: c_int = 1;
        // A second guard: even by mistake, this thread cannot start a download.
        unsafe { setiopolicy_np(VFS_MATERIALIZE_DATALESS_FILES, SCOPE_THREAD, OFF) };
        Reader
    }

    /// Lists one folder into `batch`. On failure returns the system error code
    /// and leaves whatever had been read so far.
    pub fn list(
        &mut self,
        job: &Job,
        s: &Shared,
        batch: &mut Batch,
        subdirs: &mut Vec<(u32, Folder)>,
    ) -> Result<(), u32> {
        let code = |e: std::io::Error| e.raw_os_error().unwrap_or(libc::EIO) as u32;
        for entry in std::fs::read_dir(&job.path).map_err(code)? {
            if s.cancel.load(Relaxed) {
                return Ok(());
            }
            let entry = entry.map_err(code)?;
            // Describes a link itself, not what it points to.
            let Ok(m) = entry.metadata() else { continue };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_dir = m.is_dir();
            let mut flags = 0;
            if m.st_flags() & HIDDEN != 0 || name.starts_with('.') {
                flags |= flag::HIDDEN;
            }
            if m.st_flags() & DATALESS != 0 {
                flags |= flag::ONLINE;
            }
            if m.is_symlink() {
                flags |= flag::LINK;
            }
            let (mut size, mut alloc) = (0, 0);
            if is_dir {
                flags |= flag::DIR;
                let path = entry.path();
                if !s.disk.devices.contains(&m.dev()) || s.disk.twin.is_some_and(|t| t == path) {
                    flags |= flag::LINK;
                } else if flags & flag::ONLINE == 0 {
                    // Reading an online-only folder would fetch its listing.
                    subdirs.push((batch.entries.len() as u32, path));
                }
            } else if !m.is_symlink() {
                let id = m.ino() ^ m.dev().rotate_left(48);
                if m.nlink() > 1 && s.links.as_ref().is_some_and(|l| !l.first_seen(id)) {
                    flags |= flag::HARDLINK;
                } else {
                    (size, alloc) = (m.size(), m.blocks() * 512);
                }
            }
            batch.push(&name, size, alloc, m.mtime().clamp(0, u32::MAX as i64) as u32, flags);
        }
        Ok(())
    }
}
