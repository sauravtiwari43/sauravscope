//! What differs between systems: drives, file manager, bin, settings, wording.

#[cfg(target_os = "macos")]
#[path = "os/macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "os/windows.rs"]
mod imp;

pub use imp::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Optical,
}

/// Folders with a known purpose.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub downloads: Option<String>,
    /// Apps leave files here that nobody needs for long.
    pub temp: Vec<String>,
    /// Contents belong to the system or to apps, which need their own copies.
    pub apps: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// Like `C:\` or `/Volumes/Photos`.
    pub root: String,
    pub label: String,
    pub file_system: String,
    pub kind: DriveKind,
    pub total: u64,
    pub free: u64,
}

impl Drive {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
}
