//! Deletes only a temp file made here, and only into the Recycle Bin.

#![cfg(windows)]

use std::sync::mpsc;

fn recycle(path: &std::path::Path) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    sauravscope::os::recycle(path.to_str().unwrap().into(), move |r| tx.send(r).unwrap());
    rx.recv().unwrap()
}

#[test]
fn file_goes_to_the_recycle_bin() {
    let p = std::env::temp_dir().join(format!("sauravscope-recycle-test-{}.txt", std::process::id()));
    let text = format!("made by SauravScope test {}", std::process::id());
    std::fs::write(&p, &text).unwrap();
    recycle(&p).unwrap();
    assert!(!p.exists());
    // The bin keeps contents in $R files; one of them must hold our text.
    let sid_dirs = std::fs::read_dir(p.ancestors().last().unwrap().join("$Recycle.Bin")).unwrap();
    let found = sid_dirs.flatten().filter_map(|d| std::fs::read_dir(d.path()).ok()).flatten().flatten().find(|f| {
        f.file_name().to_string_lossy().starts_with("$R")
            && f.metadata().is_ok_and(|m| m.len() == text.len() as u64)
            && std::fs::read_to_string(f.path()).is_ok_and(|s| s == text)
    });
    let found = found.expect("not in the Recycle Bin").path();
    // Leave the bin as it was: remove our own entry and its $I record.
    let record = found.file_name().unwrap().to_string_lossy().replacen("$R", "$I", 1);
    std::fs::remove_file(found.with_file_name(record)).unwrap();
    std::fs::remove_file(&found).unwrap();
}

#[test]
fn important_folders_are_refused() {
    use sauravscope::os::protected;
    for p in [r"C:\", r"C:\Windows", r"C:\Windows\System32\drivers", r"c:\users", r"C:\Program Files"] {
        assert!(protected(p).is_some(), "{p}");
    }
    assert!(protected(&std::env::var("USERPROFILE").unwrap()).is_some());
    assert!(protected(r"C:\WindowsOld-backup\x.zip").is_none());
    assert!(protected(&(std::env::var("USERPROFILE").unwrap() + r"\Downloads\x.zip")).is_none());
}

#[test]
fn erased_for_good_but_never_what_the_system_needs() {
    let dir = std::env::temp_dir().join(format!("sauravscope-erase-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("inside")).unwrap();
    std::fs::write(dir.join("inside/a.txt"), "x").unwrap();
    std::fs::write(dir.join("b.txt"), "x").unwrap();
    let erase = |p: &std::path::Path| {
        let (tx, rx) = std::sync::mpsc::channel();
        sauravscope::os::erase(p.to_string_lossy().into_owned(), move |r| tx.send(r).unwrap());
        rx.recv().unwrap()
    };
    erase(&dir.join("b.txt")).unwrap();
    assert!(!dir.join("b.txt").exists() && dir.join("inside/a.txt").exists());
    erase(&dir).unwrap();
    assert!(!dir.exists());
    assert!(erase(&dir).is_err(), "already gone");
    for p in [r"C:\Windows", r"C:\", r"C:\Users"] {
        assert!(sauravscope::os::protected(p).is_some(), "{p}");
    }
}
