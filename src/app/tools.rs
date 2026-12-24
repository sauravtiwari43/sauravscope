//! The tools beside the map: duplicates, clean-up, changes and export.

use super::*;
use sauravscope::cleanup::{Suggestion, suggest};
use sauravscope::dupes::{self, Found, Progress};
use sauravscope::export;
use sauravscope::history::{self, Changes, Past};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

const ROW: f32 = 40.0;
/// More groups than anyone would go through by hand.
const MAX_GROUPS: usize = 1000;

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Page {
    #[default]
    Overview,
    Duplicates,
    Cleanup,
    Changes,
}

/// Everything the tools know about the current scan.
#[derive(Default)]
pub(super) struct Tools {
    pub page: Page,
    /// Items chosen for the bin on the open page.
    ticked: HashSet<NodeId>,
    pub moving: bool,

    search: Option<Arc<Progress>>,
    found: Option<Found>,
    /// Name of the folder that was searched.
    place: String,

    ideas: Option<Vec<Suggestion>>,

    /// When this scan went into the history.
    pub saved: Option<u32>,
    times: Vec<u32>,
    chosen: Option<u32>,
    past: Option<Box<Past>>,
    changes: Option<((NodeId, Metric, u64), Option<Changes>)>,
}

impl Drop for Tools {
    fn drop(&mut self) {
        if let Some(p) = &self.search {
            p.cancel.store(true, Relaxed);
        }
    }
}

impl Tools {
    /// Forgets the duplicates found so far.
    pub fn search_again(&mut self) {
        if let Some(p) = self.search.take() {
            p.cancel.store(true, Relaxed);
        }
        self.found = None;
    }

    pub fn forget_history(&mut self) {
        // The current scan is then remembered afresh.
        self.saved = None;
        self.times.clear();
        self.chosen = None;
        self.past = None;
        self.changes = None;
    }
}

pub(super) enum Answer {
    Dupes(Arc<Progress>, Found),
    Ideas(Vec<Suggestion>),
    Past(u32, Option<Box<Past>>),
    Moved(Vec<(NodeId, String, Result<(), String>)>),
}

pub(super) use sauravscope::watch::history_dir;

impl App {
    fn in_background(&self, ctx: &Context, work: impl FnOnce() -> Answer + Send + 'static) {
        let (tx, ctx, scan) = (self.tx.clone(), ctx.clone(), self.scan_no);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Tool { scan, answer: work() });
            ctx.request_repaint();
        });
    }

    /// Adds a finished scan to the history, once.
    pub(super) fn remember_scan(&mut self) {
        let Some(scan) = &self.scan else { return };
        let complete = scan.is_finished() && !scan.was_cancelled() && scan.root_error().is_none();
        if !complete || !self.settings.history || self.tools.saved.is_some() {
            return;
        }
        let now = format::now();
        self.tools.saved = Some(now);
        if let Some(dir) = history_dir() {
            let (tree, root) = (scan.tree().clone(), scan.root.clone());
            // Losing a record is not worth interrupting anyone.
            std::thread::spawn(move || drop(history::save(&dir, &root, &tree, now)));
        }
    }

    pub(super) fn open_page(&mut self, ctx: &Context, page: Page) {
        let Some(scan) = &self.scan else { return };
        self.tools.page = page;
        self.tools.ticked.clear();
        if !self.settings.sidebar {
            self.settings.sidebar = true;
            self.settings.save();
        }
        let tree = scan.tree().clone();
        match page {
            Page::Overview => {}
            Page::Duplicates => {
                if self.tools.search.is_none() && self.tools.found.is_none() {
                    self.find_duplicates(ctx);
                }
            }
            Page::Cleanup => {
                self.tools.ideas = None;
                let metric = self.settings.metric;
                self.in_background(ctx, move || Answer::Ideas(suggest(&tree, &os::places(), metric, format::now())));
            }
            Page::Changes => {
                let mut times = history_dir().map(|d| history::list(&d, &scan.root)).unwrap_or_default();
                times.retain(|&t| Some(t) != self.tools.saved);
                let first = times.first().copied();
                self.tools.times = times;
                if self.tools.chosen.is_none()
                    && let Some(t) = first
                {
                    self.compare_with(ctx, t);
                }
            }
        }
    }

    fn compare_with(&mut self, ctx: &Context, time: u32) {
        let (Some(dir), Some(scan)) = (history_dir(), &self.scan) else { return };
        self.tools.chosen = Some(time);
        self.tools.past = None;
        self.tools.changes = None;
        let root = scan.root.clone();
        self.in_background(ctx, move || Answer::Past(time, history::load(&dir, &root, time).map(Box::new)));
    }

    fn find_duplicates(&mut self, ctx: &Context) {
        let Some(scan) = &self.scan else { return };
        let (tree, view) = (scan.tree().clone(), self.view);
        self.tools.place = if view == ROOT { os::root_label(&scan.root) } else { tree.read().name(view).to_owned() };
        self.stop_search();
        self.tools.found = None;
        self.tools.ticked.clear();
        let progress = Arc::new(Progress::default());
        self.tools.search = Some(progress.clone());
        self.in_background(ctx, move || {
            let found = dupes::find(&tree, view, &os::places().apps, dupes::MIN_SIZE, &progress);
            Answer::Dupes(progress, found)
        });
    }

    fn stop_search(&mut self) {
        if let Some(p) = self.tools.search.take() {
            p.cancel.store(true, Relaxed);
        }
    }

    pub(super) fn tool_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Dupes(run, found) => {
                // An earlier search may still report after it was stopped.
                if self.tools.search.as_ref().is_some_and(|s| Arc::ptr_eq(s, &run)) {
                    self.tools.search = None;
                    self.tools.found = Some(found);
                }
            }
            Answer::Ideas(v) => self.tools.ideas = Some(v),
            Answer::Past(time, past) => {
                if self.tools.chosen == Some(time) {
                    if past.is_none() {
                        self.tools.chosen = None;
                        self.tools.times.retain(|&t| t != time);
                        self.say("That earlier scan could not be read.".into(), true);
                    }
                    self.tools.past = past;
                }
            }
            Answer::Moved(results) => {
                self.tools.moving = false;
                self.tools.ticked.clear();
                let mut failed = Vec::new();
                let mut moved = 0;
                for (node, name, r) in results {
                    match r {
                        Ok(()) => {
                            self.forget(node);
                            moved += 1;
                        }
                        Err(e) => failed.push(format!("“{name}”: {e}")),
                    }
                }
                let mut text = format!("Moved {} to the {BIN}", format::plural(moved, "item", "items"));
                if let Some(first) = failed.first() {
                    text = format!("{text}. {} not moved. {first}", format::count(failed.len() as u64));
                }
                self.say(text, !failed.is_empty());
            }
        }
    }

    /// Moves the chosen items to the bin. Each is looked at once more first.
    pub(super) fn move_all(&mut self, ctx: &Context, nodes: &[NodeId]) {
        let Some(scan) = &self.scan else { return };
        let t = scan.tree().read();
        let stamp = |n: NodeId| (t.path(n), t.node(n).size, t.node(n).mtime);
        struct Item {
            node: NodeId,
            name: String,
            /// Files only: size and time the scan saw.
            check: Option<(String, u64, u32)>,
            /// Copies that stay. One of them must still be there.
            keep: Option<Vec<(String, u64, u32)>>,
        }
        let items: Vec<Item> = nodes
            .iter()
            .map(|&n| Item {
                node: n,
                name: t.name(n).to_owned(),
                check: (!t.node(n).is_dir()).then(|| stamp(n)),
                keep: (self.tools.page == Page::Duplicates).then(|| {
                    let group = self.tools.found.iter().flat_map(|f| &f.groups).find(|g| g.files.contains(&n));
                    let stays = |k: &&NodeId| !nodes.contains(k) && !t.is_removed(**k);
                    group.map_or_else(Vec::new, |g| g.files.iter().filter(stays).map(|&k| stamp(k)).collect())
                }),
            })
            .collect();
        let paths = nodes.iter().map(|&n| t.path(n)).collect();
        drop(t);
        let items = Arc::new(items);
        let (tx, repaint, scan) = (self.tx.clone(), ctx.clone(), self.scan_no);
        let list = items.clone();
        self.tools.moving = true;
        os::recycle_all(
            paths,
            move |i| {
                if list[i].check.as_ref().is_some_and(|s| !unchanged(s)) {
                    return Err("It changed since the scan.".into());
                }
                if list[i].keep.as_ref().is_some_and(|k| !k.iter().any(unchanged)) {
                    return Err("Its other copy changed or is gone.".into());
                }
                Ok(())
            },
            move |results| {
                let moved = items.iter().zip(results).map(|(i, r)| (i.node, i.name.clone(), r)).collect();
                let _ = tx.send(Msg::Tool { scan, answer: Answer::Moved(moved) });
                repaint.request_repaint();
            },
        );
    }

    /// Asks where to save, then writes what the map shows as a spreadsheet.
    pub(super) fn export(&mut self, ctx: &Context) {
        let Some(scan) = &self.scan else { return };
        if self.picking {
            return;
        }
        self.picking = true;
        let (tree, view, filter, metric) = (scan.tree().clone(), self.view, self.filter.clone(), self.settings.metric);
        let place = if view == ROOT { os::root_label(&scan.root) } else { tree.read().name(view).to_owned() };
        let name = format!("SauravScope {place}").replace([':', '\\', '/', '*', '?', '"', '<', '>', '|'], "");
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = save_as(&format!("{}.csv", name.trim())).map(|mut path| {
                if path.extension().is_none() && !path.with_extension("csv").exists() {
                    path.set_extension("csv");
                }
                let write = || {
                    let found = (!filter.is_empty()).then(|| analyse(&tree, &filter, view, metric, format::now()));
                    let weights = found.as_ref().and_then(|a| a.weights.as_ref());
                    export::csv(&tree, view, metric, weights, &mut std::fs::File::create(&path)?)
                };
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match write() {
                    Ok(w) => {
                        let mut text = format!("Saved {} in {file}", format::plural(w.rows as u64, "row", "rows"));
                        if w.left_out > 0 {
                            text += &format!(
                                ". The smallest {} did not fit on one sheet.",
                                format::plural(w.left_out as u64, "item", "items")
                            );
                        }
                        Ok(text)
                    }
                    Err(e) => Err(format!("{file} was not saved. {e}")),
                }
            });
            let _ = tx.send(Msg::Exported(result));
            ctx.request_repaint();
        });
    }

    // ---- interface ----

    pub(super) fn tools_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let on = self.tools.page != Page::Overview;
        let button = icon_button_on(ui, glyph::TOOLS, "Tools", true, on);
        Popup::menu(&button).show(|ui| {
            let Some(scan) = &self.scan else { return };
            let (done, whole) = (scan.is_finished(), !scan.was_cancelled());
            if !done {
                let c = Colors::of(ui.ctx());
                ui.label(RichText::new("Ready when the scan is finished").size(12.0).color(c.dim));
            }
            if menu_item(ui, glyph::COPY, "Find duplicate files", "", done) {
                self.open_page(&ctx, Page::Duplicates);
            }
            if menu_item(ui, glyph::BROOM, "Suggest what to clean up", "", done) {
                self.open_page(&ctx, Page::Cleanup);
            }
            if menu_item(ui, glyph::HISTORY, "See what changed", "", done && whole) {
                self.open_page(&ctx, Page::Changes);
            }
            ui.separator();
            if menu_item(ui, glyph::SEARCH, "Search every file on this computer", "", true) {
                background::launch(&["--search"]);
            }
            if menu_item(ui, glyph::SAVE, "Save as spreadsheet", &format!("{MOD}+S"), done) {
                self.export(&ctx);
            }
        });
    }

    pub(super) fn tool_page(&mut self, ui: &mut Ui) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let tree = self.scan.as_ref()?.tree().clone();
        let width = SIDE_WIDTH - 32.0;
        let mut act = None;
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if icon_button(ui, glyph::BACK, "Close (Esc)", true).clicked() {
                self.tools.page = Page::Overview;
            }
            let title = match self.tools.page {
                Page::Duplicates => "Duplicate files",
                Page::Cleanup => "Clean-up ideas",
                _ => "What changed",
            };
            ui.label(RichText::new(title).font(theme::bold(16.0)));
        });
        let t = tree.read();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                act = match self.tools.page {
                    Page::Overview => None,
                    Page::Duplicates => self.duplicates(ui, &ctx, &t, width),
                    Page::Cleanup => self.ideas(ui, &t, width),
                    Page::Changes => self.changes(ui, &ctx, &t, width),
                };
            });
        });
        act
    }

    fn duplicates(&mut self, ui: &mut Ui, ctx: &Context, t: &Tree, width: f32) -> Option<Act> {
        let c = Colors::of(ctx);
        if let Some(p) = &self.tools.search {
            let (total, done) = (p.total.load(Relaxed), p.done.load(Relaxed));
            let text = if total == 0 {
                format!("Looking for files of the same size in {}", self.tools.place)
            } else {
                format!("Comparing contents, {} of {}", format::bytes(done), format::bytes(total))
            };
            ui.label(RichText::new(text).color(c.dim));
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
            let share = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            widgets::stacked_bar(ui.painter(), rect, &[(share.min(1.0), c.text)], c.raised);
            ui.add_space(8.0);
            ctx.request_repaint_after(Duration::from_millis(100));
            if widgets::plain_button(ui, "Stop").clicked() {
                self.stop_search();
                self.tools.page = Page::Overview;
            }
            return None;
        }
        let found = self.tools.found.as_ref()?;
        let groups: Vec<(u64, Vec<NodeId>)> = found
            .groups
            .iter()
            .map(|g| (g.size, g.files.iter().copied().filter(|&n| !t.is_removed(n)).collect::<Vec<_>>()))
            .filter(|g| g.1.len() > 1)
            .collect();
        let spare: u64 = groups.iter().map(|g| g.0 * (g.1.len() as u64 - 1)).sum();
        let mut again = false;
        let mut tick_all = false;
        if groups.is_empty() {
            ui.label(format!("No duplicates in {}.", self.tools.place));
        } else {
            ui.label(RichText::new(format::bytes(spare)).font(theme::bold(26.0)));
            ui.label(
                RichText::new(format!(
                    "in extra copies of {} in {}",
                    format::plural(groups.len() as u64, "file", "files"),
                    self.tools.place
                ))
                .color(c.dim),
            );
        }
        ui.label(
            RichText::new("Files under 100 KB, online-only files, and app and system folders are left out.")
                .size(12.0)
                .color(c.dim),
        );
        if found.unread > 0 {
            let n = format::plural(found.unread as u64, "file", "files");
            ui.label(RichText::new(format!("{n} could not be compared.")).size(12.0).color(c.dim));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !groups.is_empty() {
                tick_all = ui
                    .add(egui::Button::new("Select extra copies").min_size(vec2(0.0, 30.0)))
                    .on_hover_text("Keeps the oldest copy of each file")
                    .clicked();
            }
            again = ui
                .add(egui::Button::new("Search again").min_size(vec2(0.0, 30.0)))
                .on_hover_text("Searches the folder open in the map")
                .clicked();
        });
        ui.add_space(6.0);
        if tick_all {
            self.tools.ticked = groups.iter().take(MAX_GROUPS).flat_map(|g| g.1[1..].iter().copied()).collect();
        }

        let mut rows: Vec<Row> = Vec::new();
        for (size, files) in groups.iter().take(MAX_GROUPS) {
            rows.push(Row::Head {
                title: t.name(files[0]).to_owned(),
                note: format!("{} copies, {} each", files.len(), format::bytes(*size)),
                right: String::new(),
            });
            rows.extend(files.iter().map(|&n| Row::Item { node: n, by_folder: true }));
        }
        let (act, tick) = self.rows(ui, t, width, &rows);
        if let Some(n) = tick
            && !self.tools.ticked.remove(&n)
        {
            let group = groups.iter().find(|g| g.1.contains(&n));
            if group.is_some_and(|g| g.1.iter().all(|x| *x == n || self.tools.ticked.contains(x))) {
                self.say("Keep at least one copy.".into(), true);
            } else {
                self.tools.ticked.insert(n);
            }
        }
        if again {
            self.find_duplicates(ctx);
        }
        act
    }

    fn ideas(&mut self, ui: &mut Ui, t: &Tree, width: f32) -> Option<Act> {
        let c = Colors::of(ui.ctx());
        let Some(ideas) = &self.tools.ideas else {
            ui.label(RichText::new("Looking").color(c.dim));
            return None;
        };
        let metric = self.settings.metric;
        let mut rows = Vec::new();
        let mut total = 0;
        for s in ideas {
            let items: Vec<NodeId> = s.items.iter().copied().filter(|&n| !t.is_removed(n)).collect();
            if items.is_empty() {
                continue;
            }
            let bytes: u64 = items.iter().map(|&n| t.node(n).bytes(metric)).sum();
            total += bytes;
            rows.push(Row::Head {
                title: s.reason.title().to_owned(),
                note: s.reason.why().to_owned(),
                right: format::bytes(bytes),
            });
            rows.extend(items.into_iter().map(|n| Row::Item { node: n, by_folder: false }));
        }
        if rows.is_empty() {
            ui.label("Nothing stands out here.");
            let text = "Scan your whole drive to check Downloads, temporary files and large files you have not used for a long time.";
            ui.label(RichText::new(text).color(c.dim));
            return None;
        }
        ui.label(RichText::new(format::bytes(total)).font(theme::bold(26.0)));
        ui.label(RichText::new("worth a look. Nothing is selected until you select it.").color(c.dim));
        ui.add_space(8.0);
        let (act, tick) = self.rows(ui, t, width, &rows);
        if let Some(n) = tick
            && !self.tools.ticked.remove(&n)
        {
            self.tools.ticked.insert(n);
        }
        act
    }

    fn changes(&mut self, ui: &mut Ui, ctx: &Context, t: &Tree, width: f32) -> Option<Act> {
        let c = Colors::of(ctx);
        if self.tools.times.is_empty() {
            let text = if self.settings.history {
                "There is no earlier scan of this folder yet. This one is remembered, so scan again another day to see what grew."
            } else {
                "Scan history is off. Turn it on in Settings, and later scans can be compared."
            };
            ui.label(RichText::new(text).color(c.dim));
            return None;
        }
        ui.label(RichText::new("Compared with the scan from").size(12.5).color(c.dim));
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &time in &self.tools.times {
                let on = self.tools.chosen == Some(time);
                if chip(ui, &format::age(time, format::now()), on) && !on {
                    pick = Some(time);
                }
            }
        });
        if let Some(time) = pick {
            self.compare_with(ctx, time);
        }
        let past = self.tools.past.as_ref()?;
        let key = (self.view, self.settings.metric, t.version);
        if self.tools.changes.as_ref().is_none_or(|x| x.0 != key) {
            let found = history::compare(t, self.view, past, self.settings.metric, &os::shared_storage());
            self.tools.changes = Some((key, found));
        }
        ui.add_space(8.0);
        let Some((_, Some(found))) = &self.tools.changes else {
            ui.label("This folder was not there yet.");
            return None;
        };
        let delta = found.now as i64 - found.before as i64;
        ui.label(RichText::new(signed(delta)).font(theme::bold(26.0)));
        let line = format!("from {} to {}", format::bytes(found.before), format::bytes(found.now));
        ui.label(RichText::new(line).color(c.dim));
        ui.add_space(8.0);
        if found.items.is_empty() {
            ui.label("Nothing changed by 1 MB or more.");
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut act = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, found.items.len(), |ui, range| {
            for x in &found.items[range] {
                let selected = x.node.is_some() && x.node == self.selected;
                let (rect, r) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                r.widget_info(|| {
                    let label = format!("{} {}", x.name, signed(x.delta()));
                    egui::WidgetInfo::labeled(egui::Role::Button, x.node.is_some(), label)
                });
                if selected || r.hovered() || r.has_focus() {
                    let fill = if selected { c.raised_hover } else { c.raised };
                    ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 6, fill);
                }
                let note = match (x.node, x.is_new) {
                    (None, _) => "Gone",
                    (_, true) => "New",
                    _ => "",
                };
                let sub = match (note, x.place.as_str()) {
                    ("", p) => p.to_owned(),
                    (n, "") => n.to_owned(),
                    (n, p) => format!("{n}, {p}"),
                };
                two_lines(ui, rect, &x.name, &sub, &signed(x.delta()), if x.delta() > 0 { c.text } else { c.dim });
                let Some(n) = x.node.filter(|&n| !t.is_removed(n)) else { continue };
                if r.clicked() {
                    act = Some(Act::Select(n));
                }
                if r.double_clicked() {
                    act = Some(Act::Go(n));
                }
                r.on_hover_text(t.path(n)).context_menu(|ui| {
                    if let Some(a) = item_menu(ui, t, n, true) {
                        act = Some(a);
                    }
                });
            }
        });
        act
    }

    /// The list, and below it what to do with the chosen items. Returns the item
    /// whose box was clicked.
    fn rows(&mut self, ui: &mut Ui, t: &Tree, width: f32, rows: &[Row]) -> (Option<Act>, Option<NodeId>) {
        let c = Colors::of(ui.ctx());
        let (mut act, mut tick) = (None, None);
        let metric = self.settings.metric;
        ui.spacing_mut().item_spacing.y = 0.0;
        self.tools.ticked.retain(|&n| !t.is_removed(n));
        let foot = if self.tools.ticked.is_empty() { 0.0 } else { 56.0 };
        let height = (ui.available_height() - foot).max(60.0);
        let list = egui::ScrollArea::vertical().auto_shrink(false).max_height(height);
        list.show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                let (node, by_folder) = match row {
                    Row::Head { title, note, right } => {
                        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
                        let p = ui.painter();
                        let size = p.layout_no_wrap(right.clone(), theme::bold(13.0), c.text);
                        let room = width - size.size().x - 8.0;
                        let g = elided(p, title, theme::bold(13.5), c.text, room);
                        p.galley(rect.min + vec2(0.0, 5.0), g, c.text);
                        p.galley(pos2(rect.right() - size.size().x, rect.top() + 5.0), size, c.text);
                        let g = elided(p, note, theme::regular(11.5), c.dim, width);
                        p.galley(rect.min + vec2(0.0, 22.0), g, c.dim);
                        continue;
                    }
                    Row::Item { node, by_folder } => (*node, *by_folder),
                };
                let selected = self.selected == Some(node);
                let (rect, r) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                let n = t.node(node);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.path(node)));
                if selected || r.hovered() || r.has_focus() {
                    let fill = if selected { c.raised_hover } else { c.raised };
                    ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 6, fill);
                }
                // The box takes clicks well beyond its edge.
                let hit = Rect::from_min_size(rect.min - vec2(8.0, 0.0), vec2(34.0, ROW));
                let on = self.tools.ticked.contains(&node);
                let b = ui.interact(hit, r.id.with(node), Sense::click());
                b.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, t.name(node)));
                let square = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(16.0, 16.0));
                if on {
                    ui.painter().rect_filled(square, 4, c.text);
                    ui.painter().text(square.center(), Align2::CENTER_CENTER, glyph::CHECK, theme::icon(11.0), c.panel);
                } else {
                    let edge = if b.hovered() || b.has_focus() { c.text } else { c.dim };
                    ui.painter().rect_stroke(square, 4, Stroke::new(1.5, edge), egui::StrokeKind::Inside);
                }
                let inner = Rect::from_min_max(rect.min + vec2(28.0, 0.0), rect.max);
                let folder = t.path(n.parent);
                let age = format::age(n.mtime, format::now());
                if by_folder {
                    // Copies often share a name, so where they are comes first.
                    let end = folder.rsplit(std::path::MAIN_SEPARATOR).find(|s| !s.is_empty()).unwrap_or(&folder);
                    let (path, root) = (t.path(node), t.path(ROOT));
                    let below = path.strip_prefix(&root).unwrap_or(&path).trim_start_matches(std::path::MAIN_SEPARATOR);
                    two_lines(ui, inner, end, below, &age, c.dim);
                } else {
                    let size = format::bytes(n.bytes(metric));
                    two_lines(ui, inner, t.name(node), &format!("Changed {age}"), &size, c.text);
                }
                if b.clicked() {
                    tick = Some(node);
                }
                if r.clicked() {
                    act = Some(Act::Select(node));
                }
                r.on_hover_text(t.path(node)).context_menu(|ui| {
                    if let Some(a) = item_menu(ui, t, node, true) {
                        act = Some(a);
                    }
                });
            }
        });
        if !self.tools.ticked.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let bytes: u64 = self.tools.ticked.iter().map(|&n| t.node(n).alloc).sum();
                let text = format!("{} selected\n{}", self.tools.ticked.len(), format::bytes(bytes));
                ui.label(RichText::new(text).size(12.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.tools.moving {
                        ui.label(RichText::new("Moving").color(c.dim));
                    } else if widgets::danger_button(ui, &format!("Move to {BIN}")).clicked() {
                        let mut nodes: Vec<NodeId> = self.tools.ticked.iter().copied().collect();
                        nodes.sort_by_key(|&n| (std::cmp::Reverse(t.node(n).alloc), n));
                        self.modal = Some(Modal::DeleteMany(nodes));
                    }
                });
            });
        }
        (act, tick)
    }
}

enum Row {
    Head { title: String, note: String, right: String },
    Item { node: NodeId, by_folder: bool },
}

/// Whether a file still has the size and time the scan saw.
fn unchanged((path, size, mtime): &(String, u64, u32)) -> bool {
    let Ok(m) = std::fs::symlink_metadata(path) else { return false };
    let secs = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    m.is_file() && m.len() == *size && secs == *mtime as u64
}

fn signed(n: i64) -> String {
    let sign = if n > 0 {
        "+"
    } else if n < 0 {
        "\u{2212}"
    } else {
        ""
    };
    format!("{sign}{}", format::bytes(n.unsigned_abs()))
}

/// Name and value on one line, a note below.
fn two_lines(ui: &Ui, rect: Rect, name: &str, note: &str, value: &str, ink: egui::Color32) {
    let c = Colors::of(ui.ctx());
    let p = ui.painter();
    let value = p.layout_no_wrap(value.to_owned(), theme::regular(13.0), ink);
    let room = rect.width() - value.size().x - 10.0;
    // With nothing below, the line sits in the middle.
    let top = if note.is_empty() { 12.0 } else { 4.0 };
    p.galley(pos2(rect.right() - value.size().x, rect.top() + top), value, ink);
    p.galley(rect.min + vec2(0.0, top), elided(p, name, theme::regular(13.0), c.text, room), c.text);
    p.galley(rect.min + vec2(0.0, 21.0), elided(p, note, theme::regular(11.0), c.dim, rect.width()), c.dim);
}

#[cfg(not(feature = "tour"))]
fn save_as(name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Save as spreadsheet")
        .set_file_name(name)
        .add_filter("Spreadsheet (CSV)", &["csv"])
        .save_file()
}
#[cfg(feature = "tour")]
fn save_as(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("TOUR_OUT")?).join(name))
}
