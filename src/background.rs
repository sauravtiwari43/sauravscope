//! The part that keeps running without a window: an icon beside the clock, the
//! search shortcut, and the disk watch.

use crate::settings::Settings;
use sauravscope::format;
use sauravscope::history;
use sauravscope::os;
use sauravscope::scan::Scan;
use sauravscope::watch::{self, Watch};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
#[path = "background/macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "background/windows.rs"]
mod imp;
pub use imp::{run, stop};

const CHECK_EVERY: Duration = Duration::from_secs(60);
const REFRESH_EVERY: u32 = 86_400;

/// Starts another copy of the app with these arguments.
pub fn launch(args: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    // On a Mac, only apps opened this way come to the front.
    if cfg!(target_os = "macos")
        && args != ["--background"]
        && let Some(app) = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app"))
    {
        return Command::new("/usr/bin/open").arg("-n").arg(app).arg("--args").args(args).spawn().is_ok();
    }
    Command::new(exe).args(args).spawn().is_ok()
}

/// Whether the settings ask for something to keep running.
pub fn wanted(s: &Settings) -> bool {
    s.anywhere || s.watch || os::autostart()
}

/// Makes sure it runs if it should. It ends by itself when no longer wanted, and
/// a second copy ends right away.
pub fn ensure(s: &Settings) {
    if wanted(s) && !cfg!(feature = "tour") {
        launch(&["--background"]);
    }
}

/// Watches the disks until told to stop. Runs on a thread of its own.
/// `tell` shows a message: title, text, and the drive it is about.
fn keep_watch(stop: &AtomicBool, tell: impl Fn(String, String, String)) {
    os::never_download();
    let file = os::settings_dir().map(|d| d.join("watch.txt"));
    let mut seen = file.as_deref().map(Watch::load).unwrap_or_default();
    // Signing in is busy enough already.
    let mut next = Instant::now() + Duration::from_secs(20);
    while !stop.load(Relaxed) {
        if Instant::now() < next {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        next = Instant::now() + CHECK_EVERY;
        let s = Settings::load();
        let now = format::now();
        if s.watch {
            let drives = os::drives();
            let full = seen.check(&drives);
            if let Some(f) = &file {
                seen.save(f);
            }
            for d in full {
                let grew = watch::scan(&d.root, stop).and_then(|x| watch::what_grew(&d.root, x.tree(), now));
                let (title, text) = watch::warning(d, grew.as_deref());
                tell(title, text, d.root.clone());
            }
        }
        let made = watch::index_file().and_then(|f| std::fs::metadata(f).ok()?.modified().ok());
        let age = made.map_or(u64::MAX, |t| t.elapsed().map_or(0, |d| d.as_secs()));
        if (s.watch || s.anywhere) && age > REFRESH_EVERY as u64 {
            let keep = |d: &os::Drive, scan: &Scan| {
                if let (true, true, Some(dir)) = (s.watch, s.history, watch::history_dir()) {
                    let _ = history::save(&dir, &d.root, scan.tree(), now);
                }
            };
            watch::refresh(now, stop, keep);
        }
    }
}
