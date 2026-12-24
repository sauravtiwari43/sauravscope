//! Deletes only a temp file made here, and only into the Trash.

#![cfg(target_os = "macos")]

use sauravscope::os;
use std::fs;
use std::io::ErrorKind::PermissionDenied;

#[test]
fn file_goes_to_the_trash() {
    let p = std::env::temp_dir().join(format!("sauravscope-trash-test-{}.txt", std::process::id()));
    let text = format!("made by SauravScope test {}", std::process::id());
    fs::write(&p, &text).unwrap();
    let to = os::trash(p.to_str().unwrap()).unwrap().expect("macOS did not say where the item went");
    assert!(!p.exists());
    assert!(to.to_string_lossy().contains("Trash"), "{to:?}");
    // The Trash itself is private unless the terminal has Full Disk Access.
    match fs::read_to_string(&to) {
        Ok(found) => {
            assert_eq!(found, text);
            fs::remove_file(&to).unwrap();
        }
        Err(e) => assert_eq!(e.kind(), PermissionDenied),
    }
}

#[test]
fn missing_file_is_an_error() {
    assert!(os::trash("/private/tmp/no-such-file-sauravscope").is_err());
}

#[test]
fn important_folders_are_refused() {
    let home = std::env::var("HOME").unwrap();
    for p in [
        "/",
        "/System/Library/Fonts",
        "/usr/bin/true",
        "/usr/local",
        "/private",
        "/private/etc/hosts",
        "/Applications",
        "/applications/",
        "/Library",
        "/Users",
        "/Volumes",
        "/Volumes/Backup",
        "/System/Volumes/Data",
        "/System/Volumes/Data/Users",
        &home,
        &format!("{home}/Library"),
        &format!("{home}/Library/Application Support"),
        &format!("{home}/Documents"),
        &format!("/System/Volumes/Data{home}/Documents"),
    ] {
        assert!(os::protected(p).is_some(), "{p}");
    }
    for p in [
        "/Applications/Some Game.app",
        "/usr/local/share/old",
        "/Volumes/Backup/2019",
        &format!("{home}/Downloads/x.dmg"),
        &format!("{home}/Library/Caches/some.app"),
        &format!("{home}/Systems"),
    ] {
        assert!(os::protected(p).is_none(), "{p}");
    }
}

#[test]
fn startup_disk_is_listed_first() {
    let drives = os::drives();
    let first = &drives[0];
    assert_eq!(first.root, "/");
    assert!(!first.label.is_empty() && first.label != "/");
    assert!(first.free > 0 && first.free < first.total);
    assert!(os::is_drive("/") && !os::is_drive("/Users"));
    assert!(drives.iter().all(|d| !d.root.starts_with("/System/")));
}

#[test]
fn labels_and_errors_read_well() {
    assert_eq!(os::root_label("/Users/someone/Movies"), "Movies");
    assert_eq!(os::error_text(2), "No such file or directory");
    os::prefers_reduced_motion();
}
