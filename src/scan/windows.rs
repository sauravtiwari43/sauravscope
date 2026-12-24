//! Lists folders with `GetFileInformationByHandleEx`, which returns sizes,
//! allocation, attributes and file ids for a whole folder at once.

use super::{Job, Shared};
use crate::tree::{Batch, ROOT, flag};
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::core::PCWSTR;

/// UTF-16, so names that are not valid Unicode still work.
pub type Folder = Vec<u16>;

pub fn folder(root: &str) -> Folder {
    verbatim(root)
}

pub fn has_hard_links(root: &str) -> bool {
    crate::os::supports_hard_links(root)
}

/// Readable form of a folder's path.
pub fn describe(path: &Folder, out: &mut String) {
    let skip = if path.starts_with(&wide(r"\\?\")) { 4 } else { 0 };
    out.extend(char::decode_utf16(path[skip..].iter().copied()).map(|r| r.unwrap_or('\u{fffd}')));
}

/// One per worker thread.
pub struct Reader {
    /// u64 elements give the 8-byte alignment the API needs.
    buf: Vec<u64>,
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

const ATTR_HIDDEN: u32 = 0x2;
const ATTR_DIRECTORY: u32 = 0x10;
const ATTR_REPARSE: u32 = 0x400;
const ATTR_OFFLINE: u32 = 0x1000;
const ATTR_RECALL_ON_OPEN: u32 = 0x4_0000;
const ATTR_RECALL_ON_DATA: u32 = 0x40_0000;
/// Set in the tag of links that point somewhere else (junctions, symlinks,
/// mount points). Cloud and compression tags do not have it.
const TAG_NAME_SURROGATE: u32 = 0x2000_0000;

impl Reader {
    pub fn new() -> Reader {
        Reader { buf: vec![0; 16 * 1024] }
    }

    /// Lists one folder into `batch`. On failure returns the Win32 error code and
    /// leaves whatever had been read so far.
    pub fn list(
        &mut self,
        job: &Job,
        s: &Shared,
        batch: &mut Batch,
        subdirs: &mut Vec<(u32, Folder)>,
    ) -> Result<(), u32> {
        let buf = self.buf.as_mut_slice();
        const ERROR_INVALID_FUNCTION: u32 = 1;
        const ERROR_NO_MORE_FILES: u32 = 18;
        const ERROR_FILE_NOT_FOUND: u32 = 2;
        const ERROR_NOT_SUPPORTED: u32 = 50;
        const ERROR_INVALID_PARAMETER: u32 = 87;

        let mut path = job.path.clone();
        path.push(0);
        // If a folder is swapped for a link mid-scan, this opens the link itself
        // rather than following it. The chosen root may legitimately be a link.
        let no_follow = if job.id == ROOT { FILE_FLAGS_AND_ATTRIBUTES(0) } else { FILE_FLAG_OPEN_REPARSE_POINT };
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | no_follow,
                None,
            )
        }
        .map(Handle)
        .map_err(|e| win32_code(&e))?;

        let bytes = std::mem::size_of_val(buf) as u32;
        // Some network and FAT drivers do not offer the variant with file ids.
        let mut with_ids = true;
        let mut restart = true;
        let mut name = String::new();
        loop {
            if s.cancel.load(Relaxed) {
                return Ok(());
            }
            let class = match (with_ids, restart) {
                (true, true) => FileIdBothDirectoryRestartInfo,
                (true, false) => FileIdBothDirectoryInfo,
                (false, true) => FileFullDirectoryRestartInfo,
                (false, false) => FileFullDirectoryInfo,
            };
            let r = unsafe { GetFileInformationByHandleEx(handle.0, class, buf.as_mut_ptr().cast(), bytes) };
            if let Err(e) = r {
                match win32_code(&e) {
                    ERROR_NO_MORE_FILES => return Ok(()),
                    // An empty drive root reports this.
                    ERROR_FILE_NOT_FOUND if restart => return Ok(()),
                    ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_INVALID_PARAMETER if with_ids && restart => {
                        with_ids = false;
                        continue;
                    }
                    code => return Err(code),
                }
            }
            restart = false;

            let base = buf.as_ptr().cast::<u8>();
            let limit = bytes as usize;
            let mut at = 0usize;
            loop {
                // Field offsets of FILE_ID_BOTH_DIR_INFO; FILE_FULL_DIR_INFO is the
                // same up to the reparse tag at 64.
                let name_at = if with_ids { 104 } else { 68 };
                if at + name_at > limit {
                    break;
                }
                let u32_at = |o: usize| unsafe { base.add(at + o).cast::<u32>().read_unaligned() };
                let u64_at = |o: usize| unsafe { base.add(at + o).cast::<u64>().read_unaligned() };
                let next = u32_at(0) as usize;
                let written = u64_at(24);
                let size = u64_at(40);
                let alloc = u64_at(48);
                let attrs = u32_at(56);
                let name_len = u32_at(60) as usize / 2;
                let tag = if attrs & ATTR_REPARSE != 0 { u32_at(64) } else { 0 };
                if at + name_at + name_len * 2 > limit {
                    break;
                }
                // Entries are 8-byte aligned and the name offset is even.
                let units = unsafe { std::slice::from_raw_parts(base.add(at + name_at).cast::<u16>(), name_len) };

                if units != [46] && units != [46, 46] {
                    name.clear();
                    name.extend(char::decode_utf16(units.iter().copied()).map(|r| r.unwrap_or('\u{fffd}')));
                    let is_dir = attrs & ATTR_DIRECTORY != 0;
                    let is_link = tag & TAG_NAME_SURROGATE != 0;
                    let mut flags = 0;
                    if is_dir {
                        flags |= flag::DIR;
                    }
                    if is_link {
                        flags |= flag::LINK;
                    }
                    if attrs & ATTR_HIDDEN != 0 {
                        flags |= flag::HIDDEN;
                    }
                    let (mut size, mut alloc) = (size, alloc);
                    if is_dir {
                        // A folder whose listing itself lives in the cloud would be
                        // fetched by opening it, so it is shown but not entered.
                        if attrs & ATTR_RECALL_ON_OPEN != 0 {
                            flags |= flag::ONLINE;
                        } else if !is_link {
                            let mut p = job.path.clone();
                            if p.last() != Some(&92) {
                                p.push(92);
                            }
                            p.extend_from_slice(units);
                            subdirs.push((batch.entries.len() as u32, p));
                        }
                    } else {
                        if attrs & (ATTR_OFFLINE | ATTR_RECALL_ON_OPEN | ATTR_RECALL_ON_DATA) != 0 {
                            flags |= flag::ONLINE;
                        }
                        let first_name = !with_ids || s.links.as_ref().is_none_or(|l| l.first_seen(u64_at(96)));
                        if !first_name {
                            flags |= flag::HARDLINK;
                        }
                        if is_link || !first_name {
                            (size, alloc) = (0, 0);
                        }
                    }
                    batch.push(&name, size, alloc, unix_seconds(written), flags);
                }
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
    }
}

fn win32_code(e: &windows::core::Error) -> u32 {
    e.code().0 as u32 & 0xffff
}

fn unix_seconds(filetime: u64) -> u32 {
    (filetime / 10_000_000).saturating_sub(11_644_473_600).min(u32::MAX as u64) as u32
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `\\?\` form of an absolute path, which lifts the 260-character limit.
fn verbatim(path: &str) -> Vec<u16> {
    if path.starts_with(r"\\?\") || path.starts_with(r"\\.\") {
        wide(path)
    } else if let Some(share) = path.strip_prefix(r"\\") {
        wide(&format!(r"\\?\UNC\{share}"))
    } else {
        wide(&format!(r"\\?\{path}"))
    }
}
