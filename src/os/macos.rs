//! macOS integration: volumes, Finder, Trash, motion setting.

use super::{Drive, DriveKind, Places};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSFileManager, NSString, NSURL};
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[path = "macos_ui.rs"]
mod ui;
pub use ui::*;

pub const SYSTEM: &str = "macOS";
pub const FILES: &str = "Finder";
pub const BIN: &str = "Trash";
pub const COMPUTER: &str = "this Mac";
/// Main shortcut key.
pub const MOD: &str = "Cmd";
pub const DELETE_KEYS: &str = "Cmd+Backspace";
pub const MORE_ACCESS: &str = "To include more of them, turn on Full Disk Access for SauravScope in System Settings, under Privacy & Security, then open the app again.";
/// EPERM (privacy protection) and EACCES (file permissions).
pub const ERROR_ACCESS_DENIED: &[u32] = &[1, 13];

/// The writable half of the startup disk. macOS shows its folders in `/`.
pub(crate) const DATA_VOLUME: &str = "/System/Volumes/Data";

/// Where preferences are kept.
pub fn settings_dir() -> Option<PathBuf> {
    Some(home()?.join("Library/Application Support/SauravScope"))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute())
}

pub fn places() -> Places {
    let mut p = Places {
        apps: ["/System", "/Library", "/Applications", "/usr", "/bin", "/sbin", "/opt", "/private", "/cores"]
            .map(str::to_owned)
            .to_vec(),
        ..Default::default()
    };
    if let Some(h) = home() {
        let at = |s: &str| h.join(s).to_string_lossy().into_owned();
        p.downloads = Some(at("Downloads"));
        p.temp = vec![at("Library/Caches"), at("Library/Logs")];
        p.apps.extend([at("Library"), at("Applications")]);
    }
    p
}

/// Folders where files share storage under several names, so only their total is
/// the same from one scan to the next.
pub fn shared_storage() -> Vec<String> {
    vec!["/System".to_owned()]
}

unsafe extern "C" {
    // From <sys/resource.h>.
    fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
}

/// From now on, this thread gets an error instead of a download when it touches
/// a file whose contents are in iCloud.
pub fn never_download() {
    const VFS_MATERIALIZE_DATALESS_FILES: c_int = 3;
    const SCOPE_THREAD: c_int = 1;
    const OFF: c_int = 1;
    unsafe { setiopolicy_np(VFS_MATERIALIZE_DATALESS_FILES, SCOPE_THREAD, OFF) };
}

/// Opens a file for reading, but never fetches one from the cloud.
pub fn open_local(path: &str) -> std::io::Result<std::fs::File> {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    let m = std::fs::symlink_metadata(path)?;
    // Opening anything but a plain file, such as a pipe, could wait forever.
    if !m.is_file() || m.st_flags() & SF_DATALESS != 0 {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    std::fs::File::open(path)
}

fn text(chars: &[c_char]) -> String {
    // The kernel always ends these fixed-size fields with a zero.
    unsafe { CStr::from_ptr(chars.as_ptr()) }.to_string_lossy().into_owned()
}

fn stat(path: &str) -> Option<libc::statfs> {
    let c = CString::new(path).ok()?;
    let mut s = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // `s` is only read once the call says it was filled in.
    unsafe { (libc::statfs(c.as_ptr(), s.as_mut_ptr()) == 0).then(|| s.assume_init()) }
}

fn space(s: &libc::statfs) -> (u64, u64) {
    let block = s.f_bsize as u64;
    (s.f_blocks * block, s.f_bavail * block)
}

/// The startup disk and everything Finder shows in its sidebar. Can be slow for
/// a disconnected network volume, so call it off the UI thread.
pub fn drives() -> Vec<Drive> {
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    // A little room in case something is mounted between the two calls.
    let mut list: Vec<libc::statfs> = Vec::with_capacity(count as usize + 8);
    let bytes = list.capacity() * size_of::<libc::statfs>();
    let filled = unsafe { libc::getfsstat(list.as_mut_ptr(), bytes as i32, libc::MNT_NOWAIT) };
    // The kernel wrote `filled` whole entries, never more than fit.
    unsafe { list.set_len(filled.max(0) as usize) };
    let mut out: Vec<Drive> = list
        .iter()
        .filter_map(|s| {
            let root = text(&s.f_mntonname);
            let startup = root == "/";
            let flags = s.f_flags as i64;
            if !startup && (!root.starts_with("/Volumes/") || flags & libc::MNT_DONTBROWSE as i64 != 0) {
                return None;
            }
            let fs = text(&s.f_fstypename);
            let kind = match fs.as_str() {
                "cd9660" | "udf" | "cddafs" => DriveKind::Optical,
                _ if flags & libc::MNT_LOCAL as i64 == 0 => DriveKind::Network,
                _ if startup => DriveKind::Fixed,
                _ => DriveKind::Removable,
            };
            let (total, free) = if startup { disk_space(&root)? } else { space(s) };
            let label = root_label(&root);
            let file_system = match fs.as_str() {
                "hfs" => "Mac OS Extended".to_owned(),
                "msdos" => "FAT32".to_owned(),
                "exfat" => "exFAT".to_owned(),
                other => other.to_uppercase(),
            };
            Some(Drive { root, label, file_system, kind, total, free })
        })
        .collect();
    out.sort_by_key(|d| d.root != "/");
    out
}

/// Total and free bytes of the volume that holds `path`.
pub fn disk_space(path: &str) -> Option<(u64, u64)> {
    // The two halves of the startup disk share their space.
    stat(if path == "/" { DATA_VOLUME } else { path }).or_else(|| stat(path)).as_ref().map(space)
}

/// Whether a scan of `root` covers a whole volume.
pub fn is_drive(root: &str) -> bool {
    root == "/" || root.starts_with("/Volumes/") && stat(root).is_some_and(|s| text(&s.f_mntonname) == root)
}

/// Short name for a scanned folder. `/` gets the name Finder shows for it.
pub fn root_label(root: &str) -> String {
    static STARTUP: OnceLock<String> = OnceLock::new();
    if root == "/" {
        let find = || {
            // The startup disk is the entry in /Volumes that links back to `/`.
            std::fs::read_dir("/Volumes")
                .into_iter()
                .flatten()
                .flatten()
                .find(|e| std::fs::read_link(e.path()).is_ok_and(|t| t == Path::new("/")))
                .map_or_else(|| "Startup disk".to_owned(), |e| e.file_name().to_string_lossy().into_owned())
        };
        return STARTUP.get_or_init(find).clone();
    }
    root.trim_end_matches('/').rsplit('/').next().unwrap_or(root).to_owned()
}

/// Whether "Reduce motion" is on in the Accessibility settings.
pub fn prefers_reduced_motion() -> bool {
    autoreleasepool(|_| NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
}

pub fn error_text(code: u32) -> String {
    let m = std::io::Error::from_raw_os_error(code as i32).to_string();
    m.split(" (os error").next().unwrap_or(&m).to_owned()
}

/// `path` is absolute, so it can never be mistaken for an option.
fn run_open(args: &[&str], done: impl FnOnce(Result<(), String>) + Send + 'static) {
    let mut c = Command::new("/usr/bin/open");
    c.args(args);
    std::thread::spawn(move || {
        done(match c.output() {
            Ok(o) if o.status.success() => Ok(()),
            _ => Err("macOS could not open this item.".into()),
        });
    });
}

/// Opens a file or folder with its default app.
pub fn open(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    run_open(&[&path], done);
}

/// Opens the parent folder in Finder with the item selected.
pub fn reveal(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    run_open(&["-R", &path], done);
}

/// Shows the Full Disk Access list in System Settings.
pub fn open_privacy_settings() {
    run_open(&["x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"], |_| {});
}

/// A reason not to delete this path, if there is one.
pub fn protected(path: &str) -> Option<&'static str> {
    // Most Mac disks ignore case, so compare that way everywhere.
    let norm = |s: &str| s.trim_end_matches('/').to_lowercase();
    let mut p = norm(path);
    // The same folder has a second path through the data volume.
    if let Some(rest) = p.strip_prefix(&norm(DATA_VOLUME)) {
        p = rest.to_owned();
    }
    if p.is_empty() || p.strip_prefix("/volumes/").is_some_and(|v| !v.contains('/')) {
        return Some("A whole disk cannot be moved to the Trash.");
    }
    let holds = |outer: &str, inner: &str| inner == outer || inner.starts_with(&format!("{outer}/"));
    let own = ["/system", "/usr", "/bin", "/sbin", "/dev", "/etc", "/private/etc"];
    if own.iter().any(|s| holds(s, &p)) && !p.starts_with("/usr/local/") {
        return Some("This is part of macOS.");
    }
    let mut needed: Vec<String> =
        ["/system", "/usr/local", "/private/var/db", "/private/tmp", "/tmp", "/var/db", "/library", "/applications"]
            .map(str::to_owned)
            .to_vec();
    needed.extend(["/users/shared", "/volumes/x", "/library/application support"].map(str::to_owned));
    if let Some(h) = home() {
        let h = norm(&h.to_string_lossy());
        for d in
            ["application support", "containers", "group containers", "preferences", "keychains", "mobile documents"]
        {
            needed.push(format!("{h}/library/{d}"));
        }
        for d in ["desktop", "documents", "downloads", "movies", "music", "pictures", ".trash"] {
            needed.push(format!("{h}/{d}"));
        }
    }
    if needed.iter().any(|n| holds(&p, n)) {
        return Some("macOS and your apps need this folder.");
    }
    None
}

/// Moves one item to the Trash, or fails without deleting anything.
pub fn recycle(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || done(trash(&path).map(|_| ())));
}

/// Moves items one after another. `ready` has the last word on each.
pub fn recycle_all(
    paths: Vec<String>,
    ready: impl Fn(usize) -> Result<(), String> + Send + 'static,
    done: impl FnOnce(Vec<Result<(), String>>) + Send + 'static,
) {
    std::thread::spawn(move || {
        done(paths.iter().enumerate().map(|(i, p)| ready(i).and_then(|_| trash(p)).map(|_| ())).collect());
    });
}

/// Like [`recycle`], but waits and returns where the item went, if macOS says.
/// The system call either moves the item or fails; it never erases.
pub fn trash(path: &str) -> Result<Option<PathBuf>, String> {
    if let Some(why) = protected(path) {
        return Err(why.into());
    }
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let mut to = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut to))
            .map_err(|e| e.localizedDescription().to_string())?;
        Ok(to.and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string())))
    })
}
