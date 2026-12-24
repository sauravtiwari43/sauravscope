//! Speed of the file search on a real drive. Reads names only.

use sauravscope::index::Index;
use sauravscope::watch;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[test]
#[ignore = "reads the whole drive"]
fn search_speed() {
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    let t = Instant::now();
    let scan = watch::scan(root, &AtomicBool::new(false)).unwrap();
    let read = t.elapsed();
    let t = Instant::now();
    let mut index = Index::new(1);
    index.add(&scan.tree().read());
    println!("{} items, read in {read:?}, index made in {:?}", index.len(), t.elapsed());
    let file = std::env::temp_dir().join(format!("sauravscope-names-{}", std::process::id()));
    index.save(&file).unwrap();
    let size = std::fs::metadata(&file).unwrap().len();
    let t = Instant::now();
    let index = Index::load(&file).unwrap();
    println!("{} MB, loaded in {:?}", size >> 20, t.elapsed());
    std::fs::remove_file(&file).unwrap();
    for q in ["a", "report", "holiday 2024", "*.pdf", "type:video >10mb", "zzqqxx"] {
        let t = Instant::now();
        let n = index.find(q, 100, sauravscope::format::now()).len();
        let took = t.elapsed();
        println!("{q}: {n} in {took:?}");
        assert!(took.as_millis() < 1000);
    }
}
