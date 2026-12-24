//! Treemap layout, filters and side-panel totals over a hand-made tree.

use eframe::egui::{Rect, pos2, vec2};
use parking_lot::RwLock;
use sauravscope::analysis::{Analysis, analyse};
use sauravscope::category::Category;
use sauravscope::filter::Filter;
use sauravscope::layout::{Kind, Style, layout, squarify};
use sauravscope::tree::{Batch, Metric, NodeId, ROOT, Tree, flag};

const NOW: u32 = 2_000_000_000;
const DAY: u32 = 86_400;
const MB: u64 = 1 << 20;

fn area() -> Rect {
    Rect::from_min_size(pos2(5.0, 7.0), vec2(900.0, 600.0))
}

/// root: Movies/{trip.mp4 700, clip.mkv 100, notes.txt 1}, Work/{old.zip 300, cloud.pdf 0 on disk / 50},
/// a.jpg 40
fn tree() -> Tree {
    let mut t = Tree::new(r"D:\Data");
    let mut b = Batch::default();
    b.push("Movies", 0, 0, 0, flag::DIR);
    b.push("Work", 0, 0, 0, flag::DIR);
    b.push("a.jpg", 40 * MB, 40 * MB, NOW - DAY, 0);
    let first = t.append_children(ROOT, &b);
    b.clear();
    b.push("Trip.MP4", 700 * MB, 700 * MB, NOW - 400 * DAY, 0);
    b.push("clip.mkv", 100 * MB, 100 * MB, NOW - 2 * DAY, 0);
    b.push("notes.txt", MB, MB, NOW - 2 * DAY, 0);
    t.append_children(first, &b);
    b.clear();
    b.push("old.zip", 300 * MB, 300 * MB, NOW - 800 * DAY, 0);
    b.push("cloud.pdf", 50 * MB, 0, NOW - 3 * DAY, flag::ONLINE);
    t.append_children(first + 1, &b);
    t
}

fn run(query: &str, view: NodeId, metric: Metric) -> Analysis {
    analyse(&RwLock::new(tree()), &Filter::parse(query), view, metric, NOW)
}

/// Names of the files that match, largest first.
fn matches(query: &str) -> Vec<String> {
    let t = tree();
    run(query, ROOT, Metric::Logical).largest.iter().map(|&i| t.name(i).to_owned()).collect()
}

#[test]
fn squarify_fills_the_area_in_proportion() {
    let mut w: Vec<f64> = (1..=60).map(|i| (i * i) as f64).collect();
    w.reverse();
    let total: f64 = w.iter().sum();
    let rects = squarify(&w, area());
    assert_eq!(rects.len(), w.len());
    let whole = area().area() as f64;
    for (r, w) in rects.iter().zip(&w) {
        assert!(area().expand(0.05).contains_rect(*r));
        assert!((r.area() as f64 - w / total * whole).abs() < whole * 1e-4);
    }
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let o = a.intersect(*b);
            assert!(o.width() < 0.02 || o.height() < 0.02, "{a:?} overlaps {b:?}");
        }
    }
    let aspect = |r: &Rect| (r.width() / r.height()).max(r.height() / r.width());
    let mean = rects.iter().map(aspect).sum::<f32>() / rects.len() as f32;
    assert!(mean < 2.0, "blocks too thin: {mean}");
}

#[test]
fn squarify_edge_cases() {
    assert!(squarify(&[], area()).is_empty());
    assert_eq!(squarify(&[3.0], area()), [area()]);
    assert_eq!(squarify(&[1.0, 1.0], Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 50.0))).len(), 2);
    // A huge spread must not produce NaN or escape the area.
    for r in squarify(&[1e15, 1.0, 1.0], area()) {
        assert!(r.is_finite() && area().expand(0.05).contains_rect(r));
    }
}

#[test]
fn nested_layout_keeps_children_inside_parents() {
    let t = tree();
    let tiles = layout(&t, ROOT, area(), Metric::OnDisk, None, Style::default());
    for tile in &tiles {
        let outer = tile.parent.map_or(area(), |p| tiles[p as usize].rect);
        assert!(outer.expand(0.01).contains_rect(tile.rect), "{:?}", t.name(tile.node));
    }
    let of = |name: &str| tiles.iter().find(|x| t.name(x.node) == name && !x.is_rest());
    assert_eq!(of("Movies").unwrap().kind, Kind::Folder);
    assert_eq!(of("Movies").unwrap().bytes, 801 * MB);
    assert!(of("Trip.MP4").is_some());
    // Nothing on disk, so no block; it has one when showing logical size.
    assert!(of("cloud.pdf").is_none());
    let logical = layout(&t, ROOT, area(), Metric::Logical, None, Style::default());
    assert!(logical.iter().any(|x| t.name(x.node) == "cloud.pdf"));
}

#[test]
fn tiny_items_are_merged_not_dropped() {
    let mut t = Tree::new("X:\\");
    let mut b = Batch::default();
    b.push("big.bin", 1_000_000, 1_000_000, 0, 0);
    for i in 0..5000 {
        b.push(&format!("{i}.txt"), 20, 20, 0, 0);
    }
    t.append_children(ROOT, &b);
    let tiles = layout(&t, ROOT, area(), Metric::OnDisk, None, Style::default());
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[1].kind, Kind::Rest { items: 5000 });
    assert_eq!(tiles.iter().map(|x| x.bytes).sum::<u64>(), t.node(ROOT).alloc);
}

#[test]
fn filters() {
    assert_eq!(matches("*.mp4"), ["Trip.MP4"]);
    assert_eq!(matches("trip"), ["Trip.MP4"]);
    assert_eq!(matches("type:video"), ["Trip.MP4", "clip.mkv"]);
    assert_eq!(matches("ext:zip,jpg"), ["old.zip", "a.jpg"]);
    assert_eq!(matches("type:video .jpg"), ["Trip.MP4", "clip.mkv", "a.jpg"]);
    assert_eq!(matches(">100mb"), ["Trip.MP4", "old.zip", "clip.mkv"]);
    assert_eq!(matches("size:>40mb <300mb"), ["old.zip", "clip.mkv", "cloud.pdf", "a.jpg"]);
    assert_eq!(matches("older:1y"), ["Trip.MP4", "old.zip"]);
    assert_eq!(matches("newer:1d"), ["a.jpg"]);
    assert_eq!(matches("is:online"), ["cloud.pdf"]);
    assert_eq!(matches("nothing-like-this"), [""; 0]);
}

#[test]
fn words_match_folders_and_exclusions_reach_inside_them() {
    assert_eq!(matches("movies"), ["Trip.MP4", "clip.mkv", "notes.txt"]);
    assert_eq!(matches("movies clip"), ["clip.mkv"]);
    assert_eq!(matches("-movies"), ["old.zip", "cloud.pdf", "a.jpg"]);
    // The scanned folder's own name does not count as a match.
    assert_eq!(matches("data"), [""; 0]);
}

#[test]
fn filtered_weights_add_up_and_drive_the_layout() {
    let a = run("type:video", ROOT, Metric::OnDisk);
    let w = a.weights.as_ref().unwrap();
    assert_eq!(w.bytes[ROOT as usize], 800 * MB);
    assert_eq!(w.files[ROOT as usize], 2);
    let t = tree();
    let tiles = layout(&t, ROOT, area(), Metric::OnDisk, Some(w), Style::default());
    let names: Vec<_> = tiles.iter().map(|x| t.name(x.node)).collect();
    assert_eq!(names, ["Movies", "Trip.MP4", "clip.mkv"]);
}

#[test]
fn side_panel_totals_follow_the_view() {
    let all = run("", ROOT, Metric::OnDisk);
    assert!(all.weights.is_none());
    assert_eq!(all.total.bytes, 1141 * MB);
    assert_eq!(all.total.files, 6);
    assert_eq!(all.categories[Category::Video as usize].bytes, 800 * MB);
    assert_eq!(all.categories.iter().map(|c| c.bytes).sum::<u64>(), all.total.bytes);
    assert_eq!(all.extensions[0].0, "mp4");

    let t = tree();
    let work = t.node(ROOT).children().find(|&c| t.name(c) == "Work").unwrap();
    let inside = run("", work, Metric::Logical);
    assert_eq!(inside.total.bytes, 350 * MB);
    assert_eq!(inside.largest.len(), 2);
}

#[test]
fn removed_items_leave_layout_and_totals() {
    let mut t = tree();
    let movies = t.node(ROOT).first;
    t.remove(movies);
    let tiles = layout(&t, ROOT, area(), Metric::OnDisk, None, Style::default());
    assert!(tiles.iter().all(|x| t.name(x.node) != "Movies"));
    let a = analyse(&RwLock::new(t), &Filter::default(), ROOT, Metric::OnDisk, NOW);
    assert_eq!(a.total.bytes, 340 * MB);
}
