//! Duplicates, clean-up suggestions, history and export, on made-up files.

use parking_lot::RwLock;
use sauravscope::analysis::analyse;
use sauravscope::cleanup::{Reason, suggest};
use sauravscope::dupes::{self, Progress};
use sauravscope::export;
use sauravscope::filter::Filter;
use sauravscope::history;
use sauravscope::os::Places;
use sauravscope::scan::Scan;
use sauravscope::tree::{Batch, Metric, NodeId, ROOT, Tree, flag};
use std::path::{MAIN_SEPARATOR_STR as SEP, Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

const MB: u64 = 1 << 20;
const DAY: u32 = 86_400;
const NOW: u32 = 2_000_000_000;

/// A folder of our own that is removed again.
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("sauravscope-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
    fn file(&self, path: &str, data: &[u8]) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    fn scan(&self) -> Scan {
        let s = Scan::start(self.0.to_str().unwrap(), || {});
        s.wait();
        s
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(t: &Tree, ids: &[NodeId]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(|&n| t.name(n).to_owned()).collect();
    v.sort();
    v
}

/// Adds a folder's contents: name, size, age in days, flags.
fn fill(t: &mut Tree, at: NodeId, items: &[(&str, u64, u32, u16)]) -> NodeId {
    let mut b = Batch::default();
    for &(name, size, days, flags) in items {
        b.push(name, size, size, NOW - days * DAY, flags);
    }
    t.append_children(at, &b)
}

fn data(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[3] ^ seed).collect()
}

// ---- duplicates ----

#[test]
fn only_identical_files_are_duplicates() {
    let d = Temp::new("dupes");
    let len = 300 * 1024;
    let a = data(len, 1);
    d.file("a.bin", &a);
    d.file("sub/b.bin", &a);
    d.file("sub/deep/c.bin", &a);
    // Same size and same ends, different in the middle only.
    let mut middle = a.clone();
    middle[len / 2] ^= 1;
    d.file("middle.bin", &middle);
    d.file("other.bin", &data(len, 2));
    // Too small to bother, and copies that a program looks after.
    d.file("small1.bin", b"same");
    d.file("small2.bin", b"same");
    d.file("node_modules/a.bin", &a);
    d.file("Programs/a.bin", &a);
    // A bigger set comes later in the list only if it frees less.
    let big = data(2 * MB as usize, 3);
    d.file("big1.bin", &big);
    d.file("big2.bin", &big);

    let s = d.scan();
    let apps = [d.0.join("Programs").to_str().unwrap().to_owned()];
    let p = Progress::default();
    let found = dupes::find(s.tree(), ROOT, &apps, dupes::MIN_SIZE, &p);
    let t = s.tree().read();
    let groups: Vec<_> = found.groups.iter().map(|g| names(&t, &g.files)).collect();
    assert_eq!(groups, [vec!["big1.bin", "big2.bin"], vec!["a.bin", "b.bin", "c.bin"]]);
    assert_eq!(found.unread, 0);
    assert_eq!(p.done.load(Relaxed), p.total.load(Relaxed));
    drop(t);

    // Only the chosen folder is searched.
    let sub = s.tree().read().find(&["sub".to_owned()]);
    let found = dupes::find(s.tree(), sub, &apps, dupes::MIN_SIZE, &Progress::default());
    assert_eq!(names(&s.tree().read(), &found.groups[0].files), ["b.bin", "c.bin"]);

    // A file that changed since the scan is never called a duplicate.
    d.file("big2.bin", b"now something else");
    let found = dupes::find(s.tree(), ROOT, &apps, dupes::MIN_SIZE, &Progress::default());
    assert_eq!((found.groups.len(), found.unread), (1, 1));

    let stopped = Progress::default();
    stopped.cancel.store(true, Relaxed);
    assert!(dupes::find(s.tree(), ROOT, &apps, dupes::MIN_SIZE, &stopped).groups.is_empty());
}

#[test]
fn several_names_of_one_file_are_not_duplicates() {
    let d = Temp::new("dupes-links");
    d.file("a.bin", &data(200 * 1024, 1));
    std::fs::hard_link(d.0.join("a.bin"), d.0.join("b.bin")).unwrap();
    let s = d.scan();
    assert!(dupes::find(s.tree(), ROOT, &[], dupes::MIN_SIZE, &Progress::default()).groups.is_empty());
}

// ---- clean-up ----

#[test]
fn suggestions_follow_their_rules() {
    let home = if cfg!(windows) { r"C:\Users\x" } else { "/Users/x" };
    let mut t = Tree::new(home);
    let top = fill(
        &mut t,
        ROOT,
        &[
            ("Downloads", 0, 1, flag::DIR),
            ("Temp", 0, 1, flag::DIR),
            ("Videos", 0, 1, flag::DIR),
            ("Apps", 0, 1, flag::DIR),
        ],
    );
    let first = fill(
        &mut t,
        top,
        &[
            ("setup.exe", MB, 8, 0),
            ("fresh.exe", MB, 6, 0),
            ("film.mkv.crdownload", MB, 31, 0),
            ("old.pdf", MB, 200, 0),
            ("new.pdf", MB, 100, 0),
            ("cloud.pdf", MB, 200, flag::ONLINE),
            ("used folder", 0, 300, flag::DIR),
            ("old folder", 0, 300, flag::DIR),
            ("forgotten.iso", 900 * MB, 900, 0),
        ],
    );
    fill(&mut t, first + 6, &[("a", MB, 300, 0), ("b", MB, 2, 0)]);
    fill(&mut t, first + 7, &[("a", MB, 300, 0)]);
    fill(&mut t, top + 1, &[("stale.log", MB, 40, 0), ("busy.log", MB, 3, 0), ("empty.log", 0, 40, 0)]);
    fill(
        &mut t,
        top + 2,
        &[("holiday.mov", 600 * MB, 400, 0), ("recent.mov", 600 * MB, 300, 0), ("clip.mov", 400 * MB, 400, 0)],
    );
    fill(&mut t, top + 3, &[("game.dat", 600 * MB, 400, 0)]);

    let at = |s: &str| format!("{home}{SEP}{s}");
    // Case must not matter for a known folder.
    let places =
        Places { downloads: Some(at("downloads")), temp: vec![at("Temp"), at("Missing")], apps: vec![at("Apps")] };
    let t = RwLock::new(t);
    let got: Vec<_> =
        suggest(&t, &places, Metric::OnDisk, NOW).into_iter().map(|s| (s.reason, names(&t.read(), &s.items))).collect();
    let want = |r, v: &[&str]| (r, v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(
        got,
        [
            want(Reason::Temporary, &["film.mkv.crdownload", "stale.log"]),
            want(Reason::Installer, &["forgotten.iso", "setup.exe"]),
            want(Reason::OldDownload, &["old folder", "old.pdf"]),
            want(Reason::Forgotten, &["holiday.mov"]),
        ]
    );
}

// ---- history ----

fn snapshot(d: &Temp, t: &RwLock<Tree>, time: u32) -> history::Past {
    history::save(&d.0, "root", t, time).unwrap();
    history::load(&d.0, "ROOT", time).expect("reads back")
}

#[test]
fn changes_point_to_where_they_happened() {
    let d = Temp::new("history");
    let build = |movie: u64, extra: bool| {
        let mut t = Tree::new("root");
        let top =
            fill(&mut t, ROOT, &[("Users", 0, 1, flag::DIR), ("System", 0, 1, flag::DIR), ("same.bin", 5 * MB, 1, 0)]);
        let me = fill(&mut t, top, &[("me", 0, 1, flag::DIR)]);
        let v = fill(&mut t, me, &[("Videos", 0, 1, flag::DIR), ("tiny.txt", if extra { 900 } else { 100 }, 1, 0)]);
        fill(&mut t, v, &[("film.mkv", movie, 1, 0)]);
        let mut sys = vec![("a", if extra { 50 * MB } else { 30 * MB }, 1, 0)];
        if !extra {
            sys.push(("gone.log", 12 * MB, 1, 0));
        }
        fill(&mut t, top + 1, &sys);
        RwLock::new(t)
    };
    let past = snapshot(&d, &build(100 * MB, false), 1000);
    let now = build(400 * MB, true);
    let t = now.read();
    let c = history::compare(&t, ROOT, &past, Metric::OnDisk, &[]).unwrap();
    assert_eq!((c.before, c.now), (147 * MB + 100, 455 * MB + 900));
    let show = |c: &history::Changes| -> Vec<(String, i64)> {
        c.items.iter().map(|x| (format!("{}|{}", x.place.replace(SEP, "/"), x.name), x.delta() / MB as i64)).collect()
    };
    // Two unrelated changes in one folder are reported as the folder.
    assert_eq!(show(&c), [("Users/me/Videos|film.mkv".to_owned(), 300), ("|System".to_owned(), 8)]);

    let sys = t.find(&["System".to_owned()]);
    let c = history::compare(&t, sys, &past, Metric::OnDisk, &[]).unwrap();
    assert_eq!(show(&c), [("|a".to_owned(), 20), ("|gone.log".to_owned(), -12)]);
    assert!(c.items[1].node.is_none());

    // Folders that count as a whole are not looked into.
    let whole = [format!("root{SEP}Users")];
    let c = history::compare(&t, ROOT, &past, Metric::OnDisk, &whole).unwrap();
    assert_eq!(show(&c)[0], ("|Users".to_owned(), 300));

    // The same scan has no changes.
    assert!(history::compare(&t, ROOT, &snapshot(&d, &now, 2000), Metric::Logical, &[]).unwrap().items.is_empty());
}

#[test]
fn a_new_folder_and_a_folder_that_was_not_there() {
    let d = Temp::new("history-new");
    let mut t = Tree::new("root");
    fill(&mut t, ROOT, &[("a.bin", 5 * MB, 1, 0)]);
    let past = snapshot(&d, &RwLock::new(t), 1000);
    let mut t = Tree::new("root");
    let new = fill(&mut t, ROOT, &[("New", 0, 1, flag::DIR), ("a.bin", 5 * MB, 1, 0)]);
    fill(&mut t, new, &[("x.bin", 9 * MB, 1, 0)]);
    let c = history::compare(&t, ROOT, &past, Metric::OnDisk, &[]).unwrap();
    assert_eq!(c.items.len(), 1);
    assert!(c.items[0].is_new && c.items[0].name == "New");
    assert!(history::compare(&t, new, &past, Metric::OnDisk, &[]).is_none());
}

#[test]
fn history_is_thinned_but_reaches_far_back() {
    let d = Temp::new("history-thin");
    let t = RwLock::new(Tree::new("root"));
    for i in 0..40 {
        history::save(&d.0, "root", &t, 1000 + i * 100).unwrap();
    }
    history::save(&d.0, "elsewhere", &t, 5).unwrap();
    let times = history::list(&d.0, "Root");
    assert_eq!((times.len(), times[0], times[11]), (12, 4900, 1000));
    assert_eq!(history::list(&d.0, "elsewhere"), [5]);
    std::fs::write(d.0.join("keep.txt"), "not ours").unwrap();
    history::clear(&d.0);
    assert!(history::list(&d.0, "root").is_empty());
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1);
}

// ---- export ----

#[test]
fn spreadsheet_lists_everything_or_what_matches() {
    let mut t = Tree::new("root");
    let top = fill(&mut t, ROOT, &[("Fotos, été", 0, 1, flag::DIR), ("=1+1.txt", 7, 0, 0), ("gone.txt", 99, 0, 0)]);
    fill(&mut t, top, &[("a.jpg", 500, 0, 0)]);
    t.remove(top + 2);
    let t = RwLock::new(t);
    let mut out = Vec::new();
    let w = export::csv(&t, ROOT, Metric::OnDisk, None, &mut out).unwrap();
    assert_eq!((w.rows, w.left_out), (3, 0));
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<_> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(lines[0], "Name,Kind,File size (bytes),Space on disk (bytes),Files inside,Last changed (UTC),Folder");
    assert_eq!(lines[1], "\"Fotos, été\",Folder,500,500,1,2033-05-17 03:33,root");
    assert_eq!(lines[2], format!("a.jpg,Images,500,500,,2033-05-18 03:33,\"root{SEP}Fotos, été\""));
    assert_eq!(lines[3], "\"'=1+1.txt\",Documents,7,7,,2033-05-18 03:33,root");

    let a = analyse(&t, &Filter::parse(".jpg"), ROOT, Metric::OnDisk, NOW);
    let mut out = Vec::new();
    let w = export::csv(&t, ROOT, Metric::OnDisk, a.weights.as_ref(), &mut out).unwrap();
    assert_eq!(w.rows, 1);
}

// ---- known places ----

#[test]
fn known_folders_exist() {
    let p = sauravscope::os::places();
    assert!(p.downloads.is_some_and(|d| Path::new(&d).is_absolute()));
    assert!(!p.temp.is_empty() && p.apps.len() > 3);
}

/// Reads the real disk but changes nothing on it. Run it with
/// `cargo test --release --test tools -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn whole_disk() {
    use std::time::Instant;
    let root = if cfg!(windows) { r"C:\" } else { "/" };
    let d = Temp::new("whole-disk");
    let scan = || {
        let s = Scan::start(root, || {});
        s.wait();
        s
    };
    let s = scan();
    let at = Instant::now();
    history::save(&d.0, root, s.tree(), 1000).unwrap();
    let bytes = std::fs::read_dir(&d.0).unwrap().flatten().next().unwrap().metadata().unwrap().len();
    println!("saved {} files as {} KB in {:?}", s.tree().read().node(ROOT).files, bytes / 1024, at.elapsed());
    let at = Instant::now();
    let past = history::load(&d.0, root, 1000).unwrap();
    println!("loaded in {:?}", at.elapsed());

    // Two scans in a row must look nearly the same.
    let s = scan();
    let at = Instant::now();
    let t = s.tree().read();
    let c = history::compare(&t, ROOT, &past, Metric::OnDisk, &sauravscope::os::shared_storage()).unwrap();
    println!("compared in {:?}: {} -> {} MB", at.elapsed(), c.before / MB, c.now / MB);
    for x in c.items.iter().take(8) {
        println!("  {:+} MB  {} | {}", x.delta() / MB as i64, x.place, x.name);
    }
    drop(t);

    let places = sauravscope::os::places();
    let at = Instant::now();
    let ideas = suggest(s.tree(), &places, Metric::OnDisk, sauravscope::format::now());
    println!("suggested in {:?}", at.elapsed());
    for i in &ideas {
        let t = s.tree().read();
        println!(
            "  {}: {}, {} MB",
            i.reason.title(),
            i.items.len(),
            i.items.iter().map(|&n| t.node(n).alloc).sum::<u64>() / MB
        );
    }
    let at = Instant::now();
    let p = Progress::default();
    let found = std::thread::scope(|sc| {
        let h = sc.spawn(|| dupes::find(s.tree(), ROOT, &places.apps, 5 * MB, &p));
        while !h.is_finished() && at.elapsed().as_secs() < 25 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        p.cancel.store(true, Relaxed);
        h.join().unwrap()
    });
    let (done, total) = (p.done.load(Relaxed) / MB, p.total.load(Relaxed) / MB);
    println!(
        "duplicates over 5 MB: {:?}, read {done} of {total} MB, {} groups, {} unread",
        at.elapsed(),
        found.groups.len(),
        found.unread
    );
}
