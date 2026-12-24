//! Scans real folders built in the temp directory.

use sauravscope::scan::Scan;
use sauravscope::tree::{NodeId, ROOT, Tree, flag};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// A temp folder that is removed at the end of the test.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Temp {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("sauravscope-test-{}-{n}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
    fn file(&self, rel: &str, len: usize) -> PathBuf {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut f = fs::File::create(&p).unwrap();
        f.write_all(&vec![7u8; len]).unwrap();
        // Some file systems only decide the size on disk when data is flushed.
        #[cfg(not(windows))]
        f.sync_all().unwrap();
        p
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(verbatim(&self.0));
    }
}

/// Lifts the path length limit on Windows.
fn verbatim(p: &Path) -> PathBuf {
    if cfg!(windows) { PathBuf::from(format!(r"\\?\{}", p.display())) } else { p.to_owned() }
}

fn scan(p: &Path) -> Scan {
    let s = Scan::start(p.to_str().unwrap(), || {});
    s.wait();
    s
}

fn child(t: &Tree, dir: NodeId, name: &str) -> NodeId {
    t.node(dir).children().find(|&c| t.name(c) == name).unwrap_or_else(|| panic!("{name} missing"))
}

#[test]
fn totals_match_a_plain_walk() {
    let tmp = Temp::new();
    let mut expected = 0;
    for d in 0..12 {
        for f in 0..25 {
            let len = d * 1000 + f * 37;
            tmp.file(&format!("dir{d}/sub{}/file{f}.bin", f % 3), len);
            expected += len as u64;
        }
    }
    tmp.file("top.txt", 5000);
    fs::create_dir(tmp.0.join("empty")).unwrap();
    let s = scan(&tmp.0);
    let t = s.tree().read();
    let root = t.node(ROOT);
    assert_eq!(root.size, expected + 5000);
    assert_eq!(root.files, 12 * 25 + 1);
    assert_eq!(root.dirs, 12 + 36 + 1);
    assert!(root.alloc >= root.size / 2);
    assert!(t.errors.is_empty());

    // Every folder equals the sum of what is directly inside it.
    for id in 0..t.nodes.len() as NodeId {
        let n = t.node(id);
        if n.is_dir() {
            assert_eq!(n.size, n.children().map(|c| t.node(c).size).sum::<u64>());
            assert_eq!(n.files, n.children().map(|c| t.node(c).files).sum::<u32>());
        }
    }
    let f = child(&t, ROOT, "top.txt");
    assert_eq!(t.path(f), tmp.0.join("top.txt").to_str().unwrap());
    assert!(sauravscope::format::now() - t.node(f).mtime < 600);
}

#[test]
fn hard_links_count_once() {
    let tmp = Temp::new();
    let a = tmp.file("a/data.bin", 200_000);
    fs::create_dir(tmp.0.join("b")).unwrap();
    fs::hard_link(&a, tmp.0.join("b/same.bin")).unwrap();
    let s = scan(&tmp.0);
    let t = s.tree().read();
    assert_eq!(t.node(ROOT).size, 200_000);
    assert_eq!(t.node(ROOT).files, 2);
    let linked = (0..t.nodes.len() as NodeId).filter(|&i| t.node(i).has(flag::HARDLINK)).count();
    assert_eq!(linked, 1);
}

#[cfg(windows)]
#[test]
fn junctions_are_not_followed() {
    let tmp = Temp::new();
    tmp.file("real/data.bin", 50_000);
    // One junction to a sibling, one straight back up to make a loop.
    for (link, target) in [("alias", tmp.0.join("real")), ("real\\loop", tmp.0.clone())] {
        let ok = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(tmp.0.join(link))
            .arg(target)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok);
    }
    let s = scan(&tmp.0);
    {
        let t = s.tree().read();
        assert_eq!(t.node(ROOT).size, 50_000);
        assert_eq!(t.node(ROOT).files, 1);
        let alias = child(&t, ROOT, "alias");
        assert!(t.node(alias).has(flag::LINK));
        assert_eq!(t.node(alias).count, 0);
    }
    // A junction the user picks on purpose is scanned.
    let via = scan(&tmp.0.join("alias"));
    assert_eq!(via.tree().read().node(ROOT).size, 50_000);
}

#[test]
fn long_paths() {
    let tmp = Temp::new();
    let mut deep = tmp.0.clone();
    for _ in 0..8 {
        deep.push("a-rather-long-folder-name-to-get-past-the-old-limit");
    }
    assert!(deep.as_os_str().len() > 260);
    fs::create_dir_all(verbatim(&deep)).unwrap();
    fs::write(verbatim(&deep.join("end.bin")), vec![1; 12_345]).unwrap();
    let s = scan(&tmp.0);
    assert_eq!(s.tree().read().node(ROOT).size, 12_345);
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed() {
    use std::os::unix::fs::symlink;
    let tmp = Temp::new();
    let data = tmp.file("real/data.bin", 50_000);
    symlink(tmp.0.join("real"), tmp.0.join("alias")).unwrap();
    symlink(&tmp.0, tmp.0.join("real/loop")).unwrap();
    symlink(&data, tmp.0.join("file-link")).unwrap();
    symlink("nowhere", tmp.0.join("broken")).unwrap();
    let s = scan(&tmp.0);
    {
        let t = s.tree().read();
        assert_eq!(t.node(ROOT).size, 50_000);
        assert!(t.errors.is_empty());
        for name in ["alias", "file-link", "broken"] {
            let id = child(&t, ROOT, name);
            assert!(t.node(id).has(flag::LINK), "{name}");
            assert_eq!(t.node(id).count, 0);
        }
    }
    // A link the user picks on purpose is scanned.
    let via = scan(&tmp.0.join("alias"));
    assert_eq!(via.tree().read().node(ROOT).size, 50_000);
}

#[cfg(unix)]
#[test]
fn sparse_and_hidden_files() {
    let tmp = Temp::new();
    fs::File::create(tmp.0.join("sparse.bin")).unwrap().set_len(50_000_000).unwrap();
    tmp.file(".secret", 10);
    let s = scan(&tmp.0);
    let t = s.tree().read();
    let sparse = t.node(child(&t, ROOT, "sparse.bin"));
    assert_eq!(sparse.size, 50_000_000);
    assert!(sparse.alloc < 1_000_000, "{}", sparse.alloc);
    assert!(t.node(child(&t, ROOT, ".secret")).has(flag::HIDDEN));
}

/// Reads the whole startup disk, so it only runs when asked for.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "slow: scans the startup disk"]
fn startup_disk_is_counted_once() {
    let s = scan(Path::new("/"));
    let t = s.tree().read();
    let users = child(&t, ROOT, "Users");
    assert!(t.node(users).files > 0, "the data volume was skipped");
    // The same files are also reachable here and must not count again.
    let volumes = child(&t, child(&t, ROOT, "System"), "Volumes");
    assert_eq!(t.node(volumes).size, 0);
    assert_eq!(t.node(child(&t, volumes, "Data")).count, 0);
    assert!(t.node(child(&t, ROOT, "dev")).has(flag::LINK));
    let (total, free) = sauravscope::os::disk_space("/").unwrap();
    println!(
        "{} files, {} on disk, {} in use, {} not read, {:?}",
        t.node(ROOT).files,
        sauravscope::format::bytes(t.node(ROOT).alloc),
        sauravscope::format::bytes(total - free),
        t.errors.len(),
        s.elapsed()
    );
}

#[cfg(windows)]
fn lock(dir: &Path, on: bool) {
    let args = if on { ["/deny", "*S-1-1-0:(RD)"] } else { ["/remove:d", "*S-1-1-0"] };
    assert!(Command::new("icacls").arg(dir).args(args).output().unwrap().status.success());
}

#[cfg(unix)]
fn lock(dir: &Path, on: bool) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(if on { 0 } else { 0o755 })).unwrap();
}

#[test]
fn denied_folder_is_reported_and_the_rest_still_counts() {
    let tmp = Temp::new();
    tmp.file("locked/secret.bin", 9_000);
    tmp.file("open/ok.bin", 4_000);
    let locked = tmp.0.join("locked");
    lock(&locked, true);
    let s = scan(&tmp.0);
    lock(&locked, false);
    let t = s.tree().read();
    assert_eq!(t.node(ROOT).size, 4_000);
    assert_eq!(t.errors.len(), 1);
    assert!(sauravscope::os::ERROR_ACCESS_DENIED.contains(&t.errors[0].code));
    assert!(t.node(child(&t, ROOT, "locked")).has(flag::DENIED));
}

#[test]
fn missing_folder_is_a_root_error() {
    let s =
        scan(Path::new(if cfg!(windows) { r"C:\no-such-folder-sauravscope" } else { "/no-such-folder-sauravscope" }));
    assert!(matches!(s.root_error(), Some(2 | 3)));
}

#[test]
fn unusual_names() {
    let tmp = Temp::new();
    tmp.file("प्रिया/写真 📷.jpg", 100);
    tmp.file("-dash & 'quote'.TXT", 10);
    let s = scan(&tmp.0);
    let t = s.tree().read();
    assert_eq!(t.node(ROOT).size, 110);
    assert!(t.wide_text);
    let dir = child(&t, ROOT, "प्रिया");
    child(&t, dir, "写真 📷.jpg");
}

#[test]
fn cancel_stops_soon_and_keeps_partial_results() {
    let tmp = Temp::new();
    for d in 0..150 {
        tmp.file(&format!("d{d}/x.bin"), 10);
    }
    let s = Scan::start(tmp.0.to_str().unwrap(), || {});
    s.cancel();
    let begun = std::time::Instant::now();
    s.wait();
    assert!(begun.elapsed().as_secs() < 5);
    assert!(s.was_cancelled());
    let t = s.tree().read();
    assert!(t.node(ROOT).size <= 1500);
}

#[test]
fn removing_an_item_updates_every_total_above_it() {
    let tmp = Temp::new();
    tmp.file("a/b/one.bin", 1_000);
    tmp.file("a/b/two.bin", 2_000);
    tmp.file("a/three.bin", 4_000);
    let s = scan(&tmp.0);
    let mut t = s.tree().write();
    let a = child(&t, ROOT, "a");
    let b = child(&t, a, "b");
    let one = child(&t, b, "one.bin");
    t.remove(b);
    t.remove(b);
    t.remove(one); // already gone with its folder
    assert_eq!((t.node(ROOT).size, t.node(ROOT).files, t.node(ROOT).dirs), (4_000, 1, 1));
    assert_eq!(t.node(a).size, 4_000);
}
