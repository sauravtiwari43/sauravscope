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
