//! The search window: type part of a name, then Enter shows it in the file
//! manager.

use crate::background;
use crate::settings::Settings;
use crate::theme::{self, Colors};
use crate::widgets::{self, elided, glyph, icon_button_on, menu_item};
use eframe::egui::{
    self, Align, Align2, Context, Event, Frame, Id, Key, Layout, Margin, Modifiers, Panel, Rect, RichText, Sense,
    Stroke, Ui, ViewportCommand, pos2, vec2,
};
use raw_window_handle::HasWindowHandle;
use sauravscope::format;
use sauravscope::index::{Hit, Index};
use sauravscope::os::{self, BIN, FILES, MOD};
use sauravscope::watch;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub const TITLE: &str = "SauravScope Search";
pub const SIZE: [f32; 2] = [720.0, 500.0];
const ROW: f32 = 46.0;
const LIMIT: usize = 100;
/// Seconds after which names are read again when the window opens.
const FRESH: u32 = 600;

enum Ask {
    Find(u64, String),
    Fresh(Box<Index>),
}
enum Answer {
    Found(u64, Vec<Hit>),
    Ready(usize),
    Refreshed,
    Done(Result<String, String>),
    Recycled(String, Result<(), String>),
}

pub struct Finder {
    settings: Settings,
    behind: bool,
    query: String,
    asked: u64,
    hits: Vec<Hit>,
    /// The query the results on screen belong to.
    shown: u64,
    chosen: usize,
    scroll: bool,
    count: Option<usize>,
    refreshing: bool,
    asking: Option<Hit>,
    note: Option<(String, bool, Instant)>,
    was_focused: bool,
    leaving: bool,
    ask: Sender<Ask>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

/// Answers queries, always the latest one.
fn serve(asks: Receiver<Ask>, tx: Sender<Answer>, ask: Sender<Ask>, ctx: Context) {
    os::never_download();
    let mut index = watch::index_file().and_then(|f| Index::load(&f)).unwrap_or_default();
    let _ = tx.send(Answer::Ready(index.len()));
    ctx.request_repaint();
    if format::now().saturating_sub(index.time) > FRESH {
        let (tx, ctx) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(i) = watch::refresh(format::now(), &AtomicBool::new(false), |_, _| {}) {
                let _ = ask.send(Ask::Fresh(Box::new(i)));
            }
            let _ = tx.send(Answer::Refreshed);
            ctx.request_repaint();
        });
    } else {
        drop(ask);
        let _ = tx.send(Answer::Refreshed);
    }
    let mut last = (0, String::new());
    while let Ok(first) = asks.recv() {
        for a in std::iter::once(first).chain(asks.try_iter()) {
            match a {
                Ask::Find(n, q) => last = (n, q),
                Ask::Fresh(i) => {
                    index = *i;
                    let _ = tx.send(Answer::Ready(index.len()));
                }
            }
        }
        let mut hits = index.find(&last.1, LIMIT, format::now());
        // Some may have been moved or deleted since.
        hits.retain(|h| std::fs::symlink_metadata(&h.path).is_ok());
        if tx.send(Answer::Found(last.0, hits)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

impl Finder {
    pub fn new(cc: &eframe::CreationContext, query: String) -> Finder {
        let ctx = &cc.egui_ctx;
        let settings = Settings::load();
        theme::install_fonts(ctx, settings.font, true);
        let window = cc.window_handle().ok().map(|h| h.as_raw());
        let behind = !cfg!(feature = "tour") && window.is_some_and(|w| os::glass(w, settings.skin.is_glass()));
        if let Some(w) = window {
            os::round_corners(w);
        }
        theme::install_style(ctx, &settings.choice(behind), settings.theme);
        let (tx, rx) = channel();
        let (ask, asks) = channel();
        let (tx2, ask2, ctx2) = (tx.clone(), ask.clone(), ctx.clone());
        std::thread::spawn(move || serve(asks, tx2, ask2, ctx2));
        let mut f = Finder {
            settings,
            behind,
            query,
            asked: 0,
            hits: vec![],
            shown: 0,
            chosen: 0,
            scroll: false,
            count: None,
            refreshing: true,
            asking: None,
            note: None,
            was_focused: false,
            leaving: false,
            ask,
            tx,
            rx,
        };
        if !cfg!(feature = "tour") {
            // Windows may keep a new window behind the one in use.
            #[cfg(target_os = "macos")]
            os::stay_out_of_dock();
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if !f.query.is_empty() {
            f.search();
        }
        f
    }

    fn search(&mut self) {
        self.asked += 1;
        let _ = self.ask.send(Ask::Find(self.asked, self.query.clone()));
    }

    fn say(&mut self, text: String, bad: bool) {
        self.note = Some((text, bad, Instant::now()));
    }

    fn poll(&mut self, ctx: &Context) {
        while let Ok(a) = self.rx.try_recv() {
            match a {
                Answer::Found(n, hits) if n == self.asked => {
                    // Fresh results for the same words keep the choice.
                    let same = self.shown == n;
                    let kept = self.hits.get(self.chosen).map(|h| h.path.clone()).filter(|_| same);
                    self.hits = hits;
                    self.shown = n;
                    self.chosen = kept.and_then(|p| self.hits.iter().position(|h| h.path == p)).unwrap_or(0);
                    self.scroll = !same;
                }
                Answer::Found(..) => {}
                Answer::Ready(n) => self.count = Some(n).filter(|&n| n > 0),
                Answer::Refreshed => self.refreshing = false,
                Answer::Done(Ok(_)) => ctx.send_viewport_cmd(ViewportCommand::Close),
                Answer::Done(Err(e)) => {
                    self.leaving = false;
                    self.say(e, true);
                }
                Answer::Recycled(path, Ok(())) => {
                    self.hits.retain(|h| h.path != path);
                    self.chosen = self.chosen.min(self.hits.len().saturating_sub(1));
                    self.say(format!("Moved to the {BIN}"), false);
                }
                Answer::Recycled(_, Err(e)) => self.say(format!("It was not deleted. {e}"), true),
            }
        }
    }

    /// Runs something that ends the search if it works.
    fn leave(&mut self, ctx: &Context, h: &Hit, open: bool) {
        if open && h.online {
            self.say(format!("Opening this online-only file would download it. Show it in {FILES} instead."), true);
            return;
        }
        self.leaving = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        let done = move |r: Result<(), String>| {
            let _ = tx.send(Answer::Done(r.map(|()| String::new())));
            ctx.request_repaint();
        };
        if open { os::open(h.path.clone(), done) } else { os::reveal(h.path.clone(), done) }
    }

    fn delete(&mut self, h: &Hit) {
        if let Some(why) = os::protected(&h.path) {
            self.say(why.into(), true);
        } else if h.online || h.is_dir && has_online(&h.path) {
            self.say("Online-only files can not be deleted from here.".into(), true);
        } else {
            self.asking = Some(h.clone());
        }
    }

    fn keys(&mut self, ctx: &Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::NONE, Key::Escape) {
            if self.asking.take().is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if self.asking.is_some() {
            return;
        }
        let last = self.hits.len().saturating_sub(1);
        let before = self.chosen;
        for (key, by) in [(Key::ArrowDown, 1i32), (Key::ArrowUp, -1), (Key::PageDown, 8), (Key::PageUp, -8)] {
            if hit(Modifiers::NONE, key) {
                self.chosen = self.chosen.saturating_add_signed(by as isize).min(last);
            }
        }
        self.scroll |= before != self.chosen;
        let Some(h) = self.hits.get(self.chosen).cloned() else { return };
        if hit(Modifiers::COMMAND, Key::Enter) {
            self.leave(ctx, &h, true);
        } else if hit(Modifiers::NONE, Key::Enter) {
            self.leave(ctx, &h, false);
        }
        // Copying and deleting belong to the text while some of it is selected
        // or the cursor is inside it.
        let state = egui::TextEdit::load_state(ctx, Id::unique("find"));
        let range = state.and_then(|s| s.cursor.char_range());
        let none_selected = range.is_none_or(|r| r.is_empty());
        let at_end = range.is_none_or(|r| r.primary.index.0 >= self.query.chars().count());
        if none_selected && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            ctx.copy_text(h.path.clone());
            self.say("Path copied".into(), false);
        }
        if none_selected && at_end && hit(Modifiers::NONE, Key::Delete) {
            self.delete(&h);
        }
    }

    fn row(&mut self, ui: &mut Ui, i: usize) {
        let ctx = ui.ctx().clone();
        let c = Colors::of(&ctx);
        let h = self.hits[i].clone();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == self.chosen, &h.name));
        if r.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.chosen = i;
        }
        let on = i == self.chosen;
        let p = ui.painter();
        if on {
            p.rect_filled(rect.shrink2(vec2(8.0, 1.0)), 7, c.raised_hover);
        }
        let x = rect.left() + 22.0;
        if h.is_dir {
            p.text(pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, glyph::FOLDER, theme::icon(17.0), c.dim);
        } else {
            let dot = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(14.0, 14.0));
            p.rect_filled(dot, 4, c.category(h.cat));
        }
        let left = x + 30.0;
        let right = rect.right() - if on { 124.0 } else { 20.0 };
        let folder = std::path::Path::new(&h.path).parent().map(|p| p.to_string_lossy()).unwrap_or_default();
        let facts = p.layout_no_wrap(
            format!("{}   {}", format::bytes(h.size), format::age(h.mtime, format::now())),
            theme::regular(12.0),
            c.dim,
        );
        let room = right - left - facts.size().x - 14.0;
        p.galley(pos2(right - facts.size().x, rect.center().y - facts.size().y / 2.0), facts, c.dim);
        let name = elided(p, &h.name, theme::bold(13.5), c.text, room);
        p.galley(pos2(left, rect.top() + 6.0), name, c.text);
        let place = elided(p, &folder, theme::regular(11.5), c.dim, room);
        p.galley(pos2(left, rect.top() + 25.0), place, c.dim);

        if on {
            let spot = Rect::from_min_size(pos2(rect.right() - 116.0, rect.top() + 7.0), vec2(104.0, 32.0));
            let mut act = 0;
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(spot).layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (n, icon, label) in [
                        (1, glyph::OPEN, format!("Open ({MOD}+Enter)")),
                        (2, glyph::COPY, format!("Copy path ({MOD}+C)")),
                        (3, glyph::DELETE, format!("Move to {BIN} (Delete)")),
                    ] {
                        if icon_button_on(ui, icon, &label, true, false).clicked() {
                            act = n;
                        }
                    }
                },
            );
            self.pick(&ctx, &h, act);
        }
        if r.clicked() {
            self.leave(&ctx, &h, false);
        }
        r.context_menu(|ui| {
            self.chosen = i;
            let mut act = 0;
            if menu_item(ui, glyph::FOLDER_OPEN, &format!("Show in {FILES}"), "Enter", true) {
                act = 4;
            }
            if menu_item(ui, glyph::OPEN, "Open", &format!("{MOD}+Enter"), !h.online) {
                act = 1;
            }
            if menu_item(ui, glyph::COPY, "Copy path", &format!("{MOD}+C"), true) {
                act = 2;
            }
            if menu_item(ui, glyph::ZOOM, "See its folder on the map", "", true) {
                act = 5;
            }
            ui.separator();
            if menu_item(ui, glyph::DELETE, &format!("Move to {BIN}"), "Delete", true) {
                act = 3;
            }
            self.pick(&ctx, &h, act);
        });
    }

    fn pick(&mut self, ctx: &Context, h: &Hit, act: u8) {
        match act {
            1 => self.leave(ctx, h, true),
            2 => {
                ctx.copy_text(h.path.clone());
                self.say("Path copied".into(), false);
            }
            3 => self.delete(h),
            4 => self.leave(ctx, h, false),
            5 => {
                let path = std::path::Path::new(&h.path);
                let folder = if h.is_dir { path } else { path.parent().unwrap_or(path) };
                background::launch(&[&folder.to_string_lossy()]);
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn footer(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let c = Colors::of(&ctx);
        let small = |s: String, ink| RichText::new(s).size(12.0).color(ink);
        if self.note.as_ref().is_some_and(|n| n.2.elapsed() > Duration::from_secs(4)) {
            self.note = None;
        }
        ui.horizontal_centered(|ui| {
            if let Some((text, bad, _)) = &self.note {
                ui.label(small(text.clone(), if *bad { c.warn } else { c.text }));
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
            let text = match self.count {
                Some(n) if self.refreshing => format!("{} items, looking for new ones", format::count(n as u64)),
                Some(n) => format!("{} items", format::count(n as u64)),
                None if self.refreshing => "Reading file names for the first time".into(),
                None => "No drives could be read".into(),
            };
            if self.refreshing {
                ui.add(egui::Spinner::new().size(12.0).color(c.dim));
            }
            ui.label(small(text, c.dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.settings.anywhere {
                    ui.label(small(format!("Enter shows it in {FILES}"), c.dim));
                } else {
                    let label = format!("Open this from any app with {}", widgets::keys(&self.settings.shortcut));
                    if ui.add(egui::Button::new(small(label, c.text)).min_size(vec2(0.0, 24.0))).clicked() {
                        // Another window may have changed other settings.
                        self.settings = Settings::load();
                        self.settings.anywhere = true;
                        self.settings.save();
                        background::ensure(&self.settings);
                        self.say(format!("Press {} in any app", widgets::keys(&self.settings.shortcut)), false);
                    }
                }
            });
        });
    }

    fn ask_delete(&mut self, ctx: &Context) {
        let Some(h) = self.asking.clone() else { return };
        let c = Colors::of(ctx);
        let shown = egui::Modal::new(Id::unique("ask")).frame(widgets::dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(format!("Move to the {BIN}?")).font(theme::bold(17.0)));
            ui.add_space(4.0);
            ui.label(RichText::new(&h.name).font(theme::bold(13.5)));
            let inside = if h.is_dir { " and everything in it" } else { "" };
            ui.label(RichText::new(format!("{}{inside}", format::bytes(h.size))).color(c.dim));
            ui.label(RichText::new(&h.path).size(12.0).color(c.dim));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let go = widgets::danger_button(ui, &format!("Move to {BIN}")).clicked();
                let cancel = widgets::plain_button(ui, "Cancel");
                if ui.memory(|m| m.focused().is_none_or(|f| f == Id::unique("find"))) {
                    cancel.request_focus();
                }
                (go, cancel.clicked())
            })
            .inner
        });
        let (go, cancel) = shown.inner;
        if go {
            let (tx, ctx, path) = (self.tx.clone(), ctx.clone(), h.path.clone());
            os::recycle(h.path.clone(), move |r| {
                let _ = tx.send(Answer::Recycled(path, r));
                ctx.request_repaint();
            });
        }
        if go || cancel || shown.should_close() {
            self.asking = None;
        }
    }
}

/// Whether a folder holds files that are only online. Stops at the first.
fn has_online(path: &str) -> bool {
    let scan = watch::scan(path, &AtomicBool::new(false));
    scan.is_none_or(|s| s.tree().read().any_inside(sauravscope::tree::ROOT, sauravscope::tree::flag::ONLINE))
}

const TIPS: [(&str, &str); 5] = [
    ("holiday 2024", "words from the name, or from its folders"),
    ("*.pdf", "one kind of file"),
    (">1gb", "larger than this"),
    ("type:video", "video, image, audio, document, archive, code, app"),
    ("newer:7d", "changed in the last week"),
];

impl eframe::App for Finder {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.behind { [0.0; 4] } else { visuals.panel_fill.to_opaque().to_normalized_gamma_f32() }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let focused = ctx.input(|i| i.focused);
        // Clicking anywhere else puts the search away.
        if self.was_focused && !focused && !self.leaving && !cfg!(feature = "tour") {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.was_focused |= focused;
        self.keys(&ctx);

        let c = Colors::of(&ctx);
        let all = ctx.content_rect();
        c.paint_backdrop(ui.painter(), all, self.behind && !focused);
        let top = Frame::new().fill(c.bar).inner_margin(Margin::symmetric(18, 0));
        Panel::top("find-top").exact_size(58.0).frame(top).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(glyph::SEARCH).font(theme::icon(18.0)).color(c.dim));
                ui.add_space(6.0);
                let id = Id::unique("find");
                let edit = egui::TextEdit::singleline(&mut self.query)
                    .id(id)
                    .hint_text(RichText::new("Search every file and folder").font(theme::regular(20.0)))
                    .font(theme::regular(20.0))
                    .frame(Frame::NONE)
                    .desired_width(ui.available_width());
                if ui.add(edit).changed() {
                    self.search();
                }
                if self.asking.is_none() {
                    ui.memory_mut(|m| m.request_focus(id));
                }
            });
        });
        let foot = Frame::new().fill(c.bar).inner_margin(Margin::symmetric(16, 0));
        Panel::bottom("find-foot").exact_size(34.0).frame(foot).show(ui, |ui| self.footer(ui));
        egui::CentralPanel::default().frame(Frame::new().fill(c.bar)).show(ui, |ui| {
            ui.painter().hline(all.x_range(), ui.max_rect().top(), Stroke::new(1.0, c.line));
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.query.trim().is_empty() {
                ui.add_space(18.0);
                for (try_it, what) in TIPS {
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, try_it));
                    if r.hovered() {
                        ui.painter().rect_filled(rect.shrink2(vec2(8.0, 0.0)), 7, c.raised);
                    }
                    let y = rect.center().y;
                    let p = ui.painter();
                    p.text(pos2(rect.left() + 24.0, y), Align2::LEFT_CENTER, try_it, theme::bold(13.0), c.text);
                    p.text(pos2(rect.left() + 160.0, y), Align2::LEFT_CENTER, what, theme::regular(13.0), c.dim);
                    if r.clicked() {
                        self.query = try_it.to_owned();
                        self.search();
                    }
                }
            } else if self.hits.is_empty() {
                if self.shown == self.asked {
                    let text = if self.count.is_none() && self.refreshing {
                        "Results appear once the names have been read."
                    } else {
                        "Nothing found."
                    };
                    let at = ui.max_rect().center();
                    ui.painter().text(at, Align2::CENTER_CENTER, text, theme::regular(14.0), c.dim);
                }
            } else {
                ui.add_space(6.0);
                let area = egui::ScrollArea::vertical().auto_shrink(false);
                area.show_viewport(ui, |ui, view| {
                    ui.set_height(self.hits.len() as f32 * ROW);
                    let top = ui.max_rect().top();
                    let spot = |i: usize| {
                        Rect::from_min_size(
                            pos2(ui.max_rect().left(), top + i as f32 * ROW),
                            vec2(ui.max_rect().width(), ROW),
                        )
                    };
                    let chosen = spot(self.chosen);
                    if std::mem::take(&mut self.scroll) {
                        ui.scroll_to_rect(chosen, None);
                    }
                    let from = (view.top() / ROW) as usize;
                    let to = ((view.bottom() / ROW).ceil() as usize).min(self.hits.len());
                    let spots: Vec<_> = (from..to).map(|i| (i, spot(i))).collect();
                    for (i, rect) in spots {
                        if i < self.hits.len() {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(i), |ui| self.row(ui, i));
                        }
                    }
                });
            }
        });
        let edge = all.shrink(0.5);
        ui.painter().rect_stroke(edge, 8, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
        self.ask_delete(&ctx);
    }
}
