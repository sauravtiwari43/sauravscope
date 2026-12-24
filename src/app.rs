//! The window: state, input, and the panels around the map.

use crate::background;
use crate::home::{self, Pick};
use crate::map::{Change, Look, MapView};
use crate::pictures::Pictures;
use crate::settings::{Motion, Settings};
use crate::theme::{self, Colors, Face, Skin, TINTS};
use crate::widgets::{self, elided, glyph, icon_button, icon_button_on, menu_item};
use eframe::egui::{
    self, Align, Align2, Context, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, Panel, Popup,
    PopupCloseBehavior, Rect, RichText, Sense, Stroke, ThemePreference, Ui, pos2, vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sauravscope::analysis::{Analysis, analyse};
use sauravscope::category::Category;
use sauravscope::filter::{Filter, replace_token};
use sauravscope::format;
use sauravscope::layout::{DETAILS, Kind, Style, Tile, layout};
use sauravscope::os::{self, BIN, DELETE_KEYS, Drive, FILES, MOD};
use sauravscope::paint::{self, AGE_LABELS, By, Paint, SLOTS};
use sauravscope::scan::Scan;
use sauravscope::tree::{Metric, NodeId, ROOT, Tree, flag};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

mod tools;
mod updates;
use tools::{Answer, Page, Tools};
use updates::Update;

const SIDE_WIDTH: f32 = 312.0;

enum Msg {
    Picked(Option<String>),
    Drives(Vec<Drive>),
    Analysis {
        scan: u64,
        epoch: u64,
        result: Box<Analysis>,
    },
    Failed(String),
    Recycled {
        scan: u64,
        node: NodeId,
        name: String,
        forever: bool,
        result: Result<(), String>,
    },
    Tool {
        scan: u64,
        answer: Answer,
    },
    Update(updates::Step),
    /// None if the user changed their mind.
    Exported(Option<Result<String, String>>),
}

enum Modal {
    Delete { node: NodeId, blocked: Option<String>, forever: bool },
    DeleteMany(Vec<NodeId>),
    Errors,
    Shortcuts,
    Update,
}

struct Toast {
    text: String,
    bad: bool,
    since: Instant,
}

/// How to animate the next layout.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Keep,
    Refresh,
    Went { from: NodeId },
}

/// One line of the legend.
struct Group {
    paint: Paint,
    label: String,
    bytes: u64,
    on: bool,
    hint: String,
    act: Option<Act>,
}

enum Act {
    By(By),
    Go(NodeId),
    Open(NodeId),
    Reveal(NodeId),
    Copy(NodeId),
    CopyName(NodeId),
    Delete(NodeId),
    /// Delete without the bin.
    Erase(NodeId),
    /// Scan just this folder.
    Scan(NodeId),
    Duplicates(NodeId),
    Terminal(NodeId),
    Properties(NodeId),
    Select(NodeId),
    Query(String),
    Rescan,
    Home,
    Metric(Metric),
}

pub struct App {
    settings: Settings,
    reduced: bool,
    motion_checked: Instant,
    wide_fonts: bool,
    window: Option<RawWindowHandle>,
    /// The system shows a blurred view of what is behind the window.
    behind: bool,
    /// Settings that still have to be written.
    unsaved: bool,
    update: Update,
    /// Waiting for a new shortcut to be pressed.
    recording: bool,
    /// Show what changed once the scan is finished.
    then_changes: bool,
    pictures: Pictures,
    /// When an item was last dragged out. It is not then dropped on ourselves.
    dragged: Option<Instant>,

    scan: Option<Scan>,
    /// Tells results of an earlier scan from the current one.
    scan_no: u64,
    volume: Option<(u64, u64)>,
    view: NodeId,
    back: Vec<NodeId>,
    forward: Vec<NodeId>,
    selected: Option<NodeId>,
    hover: Option<(NodeId, bool)>,
    /// Folder names to return to once a rescan has found them.
    restore: Option<Vec<String>>,

    query: String,
    filter: Filter,
    analysis: Option<Box<Analysis>>,
    /// Bumped when the question changes; older answers only fill in gaps.
    epoch: u64,
    stale: bool,
    analysing: bool,
    analysed_version: u64,
    analysed_at: Instant,

    map: MapView,
    laid_out: Option<(Rect, u64)>,
    /// The largest folders here, which have their own colours.
    mains: Vec<NodeId>,
    /// What closed folders mostly hold, for one version of the tree.
    contents: (u64, HashMap<NodeId, Paint>),
    layout_at: Instant,
    next: Next,

    drives: Option<Vec<Drive>>,
    picking: bool,
    tools: Tools,
    modal: Option<Modal>,
    toast: Option<Toast>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, start: Option<String>, changes: bool) -> App {
        let ctx = &cc.egui_ctx;
        let settings = Settings::load();
        theme::install_fonts(ctx, settings.font, false);
        let (tx, rx) = channel();
        let now = Instant::now();
        let mut app = App {
            settings,
            reduced: os::prefers_reduced_motion(),
            motion_checked: now,
            wide_fonts: false,
            window: cc.window_handle().ok().map(|h| h.as_raw()),
            behind: false,
            unsaved: false,
            update: Update::default(),
            recording: false,
            then_changes: changes,
            pictures: Pictures::default(),
            dragged: None,
            scan: None,
            scan_no: 0,
            volume: None,
            view: ROOT,
            back: vec![],
            forward: vec![],
            selected: None,
            hover: None,
            restore: None,
            query: String::new(),
            filter: Filter::default(),
            analysis: None,
            epoch: 0,
            stale: false,
            analysing: false,
            analysed_version: 0,
            analysed_at: now,
            map: MapView::default(),
            laid_out: None,
            mains: vec![],
            contents: Default::default(),
            layout_at: now,
            next: Next::Keep,
            drives: None,
            picking: false,
            tools: Tools::default(),
            modal: None,
            toast: None,
            tx,
            rx,
        };
        app.apply_look(ctx);
        if !cfg!(feature = "tour") {
            os::refresh_integration();
            std::thread::spawn(sauravscope::update::tidy);
            background::ensure(&app.settings);
        }
        #[cfg(target_os = "macos")]
        {
            let ctx = ctx.clone();
            os::answer_service(move || ctx.request_repaint());
        }
        match start {
            Some(path) => app.start(ctx, &path),
            None => app.find_drives(ctx),
        }
        app
    }

    // ---- background work ----

    fn find_drives(&self, ctx: &Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Drives(os::drives()));
            ctx.request_repaint();
        });
    }

    fn browse(&mut self, ctx: &Context) {
        if self.picking {
            return;
        }
        self.picking = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let p = rfd::FileDialog::new().set_title("Choose a folder to scan").pick_folder();
            let _ = tx.send(Msg::Picked(p.map(|p| p.to_string_lossy().into_owned())));
            ctx.request_repaint();
        });
    }

    fn start(&mut self, ctx: &Context, path: &str) {
        let repaint = ctx.clone();
        let scan = Scan::start(path, move || repaint.request_repaint());
        self.settings.remember(&scan.root);
        self.volume = if os::is_drive(&scan.root) { os::disk_space(&scan.root) } else { None };
        self.scan = Some(scan);
        self.scan_no += 1;
        self.pictures.clear();
        self.contents = Default::default();
        self.tools = Tools::default();
        self.view = ROOT;
        self.back.clear();
        self.forward.clear();
        self.selected = None;
        self.hover = None;
        self.restore = None;
        self.analysis = None;
        self.analysed_version = 0;
        self.epoch += 1;
        self.stale = true;
        self.map.clear();
        self.laid_out = None;
        self.next = Next::Refresh;
        self.modal = None;
    }

    fn rescan(&mut self, ctx: &Context) {
        let Some(scan) = &self.scan else { return };
        let root = scan.root.clone();
        let names = {
            let t = scan.tree().read();
            t.chain(self.view)[1..].iter().map(|&n| t.name(n).to_owned()).collect::<Vec<_>>()
        };
        self.start(ctx, &root);
        self.restore = (!names.is_empty()).then_some(names);
    }

    fn close_scan(&mut self, ctx: &Context) {
        self.scan = None;
        self.scan_no += 1;
        self.tools = Tools::default();
        self.map.clear();
        self.analysis = None;
        self.set_query(String::new());
        self.modal = None;
        self.find_drives(ctx);
    }

    fn set_query(&mut self, q: String) {
        self.query = q;
        self.filter = Filter::parse(&self.query);
        self.epoch += 1;
        self.stale = true;
    }

    fn poll(&mut self, ctx: &Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Picked(p) => {
                    self.picking = false;
                    if let Some(p) = p {
                        self.start(ctx, &p);
                    }
                }
                Msg::Drives(d) => self.drives = Some(d),
                Msg::Analysis { scan, epoch, result } => {
                    self.analysing = false;
                    if scan == self.scan_no {
                        // An answer to an old question may still say where the
                        // filter stood, but must not hide a cleared filter.
                        if epoch == self.epoch {
                            self.analysis = Some(result);
                            if self.next == Next::Keep {
                                self.next = Next::Refresh;
                            }
                        }
                    }
                }
                Msg::Failed(text) => self.say(text, true),
                Msg::Recycled { scan, node, name, forever, result } => match result {
                    Ok(()) => {
                        if scan == self.scan_no {
                            self.forget(node);
                        }
                        self.say(
                            if forever {
                                format!("Deleted “{name}”")
                            } else {
                                format!("Moved “{name}” to the {BIN}")
                            },
                            false,
                        );
                    }
                    Err(e) => self.say(format!("“{name}” was not deleted. {e}"), true),
                },
                Msg::Tool { scan, answer } => {
                    if scan == self.scan_no {
                        self.tool_answer(answer);
                    }
                }
                Msg::Update(step) => self.update_answer(ctx, step),
                Msg::Exported(result) => {
                    self.picking = false;
                    match result {
                        Some(Ok(text)) => self.say(text, false),
                        Some(Err(text)) => self.say(text, true),
                        None => {}
                    }
                }
            }
        }

        self.remember_scan();
        let Some(scan) = &self.scan else { return };
        let (version, wide) = {
            let t = scan.tree().read();
            (t.version, t.wide_text)
        };
        if wide && !self.wide_fonts {
            self.wide_fonts = true;
            theme::install_fonts(ctx, self.settings.font, true);
        }
        let done = scan.is_finished();
        if done && std::mem::take(&mut self.then_changes) {
            self.open_page(ctx, Page::Changes);
        }
        let Some(scan) = &self.scan else { return };
        if done && let Some(names) = self.restore.take() {
            let to = scan.tree().read().find(&names);
            self.go(to, false);
        }
        let scan = self.scan.as_ref().unwrap();
        let moved_on = version != self.analysed_version;
        let due = done || self.analysed_at.elapsed() > Duration::from_millis(600);
        if !self.analysing && (self.stale || (moved_on && due)) {
            self.stale = false;
            self.analysing = true;
            self.analysed_version = version;
            self.analysed_at = Instant::now();
            let (tree, filter, view, metric) =
                (scan.tree().clone(), self.filter.clone(), self.view, self.settings.metric);
            let (tx, ctx, scan, epoch) = (self.tx.clone(), ctx.clone(), self.scan_no, self.epoch);
            std::thread::spawn(move || {
                let result = Box::new(analyse(&tree, &filter, view, metric, format::now()));
                let _ = tx.send(Msg::Analysis { scan, epoch, result });
                ctx.request_repaint();
            });
        }
        if !done {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Takes a deleted item out of the map.
    fn forget(&mut self, node: NodeId) {
        let Some(s) = &self.scan else { return };
        let mut t = s.tree().write();
        t.remove(node);
        let parent = t.node(node).parent;
        if t.is_removed(self.view) {
            self.view = parent;
        }
        self.back.retain(|&n| !t.is_removed(n));
        self.forward.retain(|&n| !t.is_removed(n));
        drop(t);
        self.selected = None;
        self.stale = true;
        self.epoch += 1;
        self.next = Next::Refresh;
    }

    fn say(&mut self, text: String, bad: bool) {
        self.toast = Some(Toast { text, bad, since: Instant::now() });
    }

    // ---- navigation ----

    fn go(&mut self, to: NodeId, remember: bool) {
        if to == self.view {
            return;
        }
        if remember {
            self.back.push(self.view);
            self.forward.clear();
        }
        self.next = Next::Went { from: self.view };
        self.view = to;
        self.hover = None;
        self.epoch += 1;
        self.stale = true;
    }

    fn go_back(&mut self) {
        if let Some(to) = self.back.pop() {
            self.forward.push(self.view);
            self.go(to, false);
        }
    }

    fn go_forward(&mut self) {
        if let Some(to) = self.forward.pop() {
            self.back.push(self.view);
            self.go(to, false);
        }
    }

    fn go_up(&mut self) {
        let Some(s) = &self.scan else { return };
        let from = self.view;
        let up = s.tree().read().node(from).parent;
        self.go(up, true);
        if from != up {
            self.selected = Some(from);
        }
    }

    fn act(&mut self, ctx: &Context, act: Act) {
        let Some(scan) = &self.scan else { return };
        let tree = scan.tree().clone();
        let tx = self.tx.clone();
        let repaint = ctx.clone();
        let done = move |r: Result<(), String>| {
            if let Err(e) = r {
                let _ = tx.send(Msg::Failed(e));
                repaint.request_repaint();
            }
        };
        match act {
            Act::Go(n) => {
                // A file has no inside, so go to the folder that holds it.
                let t = tree.read();
                let to = if t.node(n).is_dir() { n } else { t.node(n).parent };
                if t.node(to).count == 0 {
                    let why = if t.node(to).has(flag::LINK) {
                        "This is a link to another place, so its contents are not counted here."
                    } else if t.node(to).has(flag::DENIED) {
                        DENIED
                    } else {
                        "This folder is empty."
                    };
                    drop(t);
                    self.say(why.into(), false);
                    return;
                }
                drop(t);
                self.go(to, true);
            }
            Act::Open(n) => {
                let t = tree.read();
                if t.node(n).has(flag::ONLINE) {
                    drop(t);
                    self.say(
                        format!("Opening this online-only file would download it. Use Show in {FILES} instead."),
                        true,
                    );
                } else {
                    os::open(t.path(n), done);
                }
            }
            Act::Reveal(n) => os::reveal(tree.read().path(n), done),
            Act::Copy(n) => {
                ctx.copy_text(tree.read().path(n));
                self.say("Path copied".into(), false);
            }
            Act::CopyName(n) => {
                ctx.copy_text(tree.read().name(n).to_owned());
                self.say("Name copied".into(), false);
            }
            Act::Scan(n) => {
                let path = tree.read().path(n);
                self.start(ctx, &path);
            }
            Act::Duplicates(n) => {
                self.go(n, true);
                self.tools.search_again();
                self.open_page(ctx, Page::Duplicates);
            }
            Act::Terminal(n) => {
                let t = tree.read();
                let folder = if t.node(n).is_dir() { n } else { t.node(n).parent };
                done(os::terminal(&t.path(folder)));
            }
            Act::Properties(n) => done(os::properties(&tree.read().path(n))),
            Act::Delete(n) | Act::Erase(n) => {
                let forever = matches!(act, Act::Erase(_));
                let blocked = if !scan.is_finished() {
                    Some("Wait for the scan to finish, or stop it, before deleting.".to_owned())
                } else {
                    let t = tree.read();
                    if n == ROOT {
                        Some("The scanned folder itself cannot be deleted from here.".to_owned())
                    } else if t.node(n).has(flag::LINK) {
                        Some(format!("This is a link to another place. Remove it in {FILES}."))
                    } else if t.any_inside(n, flag::ONLINE) {
                        let kept = if forever { "" } else { " without keeping one in the bin" };
                        Some(format!(
                            "This includes online-only files. Deleting them would remove the cloud copy{kept}."
                        ))
                    } else {
                        os::protected(&t.path(n)).map(str::to_owned)
                    }
                };
                self.modal = Some(Modal::Delete { node: n, blocked, forever });
            }
            Act::Select(n) => {
                let t = tree.read();
                self.selected = Some(n);
                let inside = t.is_within(n, self.view);
                let parent = t.node(n).parent;
                drop(t);
                if !inside {
                    self.go(parent, true);
                }
            }
            Act::Query(q) => self.set_query(q),
            Act::By(by) => {
                self.contents.1.clear();
                self.settings.by = by;
                self.settings.save();
                self.next = Next::Refresh;
            }
            Act::Rescan => self.rescan(ctx),
            Act::Home => self.close_scan(ctx),
            Act::Metric(m) => {
                self.contents.1.clear();
                self.settings.metric = m;
                self.settings.save();
                self.epoch += 1;
                self.stale = true;
                self.next = Next::Refresh;
            }
        }
    }

    fn keys(&mut self, ctx: &Context) {
        if self.modal.is_some() || Popup::is_any_open(ctx) {
            return;
        }
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let search = Id::unique("search");
        let mac = cfg!(target_os = "macos");
        if hit(Modifiers::COMMAND, Key::O) {
            self.browse(ctx);
        }
        if hit(Modifiers::NONE, Key::F1) || mac && hit(Modifiers::COMMAND, Key::Slash) {
            self.modal = Some(Modal::Shortcuts);
        }
        if self.scan.is_none() {
            return;
        }
        if hit(Modifiers::COMMAND, Key::F) {
            ctx.memory_mut(|m| m.request_focus(search));
        }
        if hit(Modifiers::COMMAND, Key::B) {
            self.settings.sidebar ^= true;
            self.settings.save();
        }
        if hit(Modifiers::NONE, Key::F5) || mac && hit(Modifiers::COMMAND, Key::R) {
            self.rescan(ctx);
            return;
        }
        if hit(Modifiers::COMMAND, Key::S) && self.scan.as_ref().is_some_and(|s| s.is_finished()) {
            self.export(ctx);
        }
        if hit(Modifiers::ALT, Key::ArrowLeft) || mac && hit(Modifiers::COMMAND, Key::OpenBracket) {
            self.go_back();
        }
        if hit(Modifiers::ALT, Key::ArrowRight) || mac && hit(Modifiers::COMMAND, Key::CloseBracket) {
            self.go_forward();
        }
        if hit(Modifiers::ALT, Key::ArrowUp) || mac && hit(Modifiers::COMMAND, Key::ArrowUp) {
            self.go_up();
        }
        let typing = ctx.memory(|m| m.focused()) == Some(search);
        if hit(Modifiers::NONE, Key::Escape) {
            if !self.query.is_empty() {
                self.set_query(String::new());
            } else if typing {
                ctx.memory_mut(|m| m.surrender_focus(search));
            } else if self.scan.as_ref().is_some_and(|s| !s.is_finished()) {
                self.scan.as_ref().unwrap().cancel();
            } else if self.tools.page != Page::Overview {
                self.tools.page = Page::Overview;
            } else {
                self.selected = None;
            }
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if hit(Modifiers::NONE, Key::Slash) {
            // Also drop the typed character, or it would land in the box.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == "/")));
            ctx.memory_mut(|m| m.request_focus(search));
        }
        if hit(Modifiers::NONE, Key::Backspace) {
            self.go_up();
        }
        if hit(Modifiers::NONE, Key::Home) {
            self.go(ROOT, true);
        }
        if hit(Modifiers::NONE, Key::M) {
            let m = if self.settings.metric == Metric::OnDisk { Metric::Logical } else { Metric::OnDisk };
            self.act(ctx, Act::Metric(m));
        }
        let less = hit(Modifiers::NONE, Key::Minus);
        let more = hit(Modifiers::NONE, Key::Equals) || hit(Modifiers::NONE, Key::Plus);
        if less || more {
            self.change_detail(more);
        }
        for (key, dir) in [
            (Key::ArrowLeft, vec2(-1.0, 0.0)),
            (Key::ArrowRight, vec2(1.0, 0.0)),
            (Key::ArrowUp, vec2(0.0, -1.0)),
            (Key::ArrowDown, vec2(0.0, 1.0)),
        ] {
            if hit(Modifiers::NONE, key) {
                self.select_towards(dir);
            }
        }
        let Some(n) = self.selected else { return };
        if hit(Modifiers::COMMAND, Key::Enter) {
            self.act(ctx, Act::Open(n));
        }
        if hit(Modifiers::NONE, Key::Enter) {
            self.act(ctx, Act::Go(n));
        }
        if hit(Modifiers::COMMAND, Key::E) {
            self.act(ctx, Act::Reveal(n));
        }
        // Ctrl+C reaches the app as a copy event, not a key press.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            self.act(ctx, Act::Copy(n));
        }
        if hit(Modifiers::SHIFT, Key::Delete) || mac && hit(Modifiers::COMMAND | Modifiers::ALT, Key::Backspace) {
            self.act(ctx, Act::Erase(n));
        }
        if hit(Modifiers::NONE, Key::Delete) || mac && hit(Modifiers::COMMAND, Key::Backspace) {
            self.act(ctx, Act::Delete(n));
        }
    }

    /// Moves the selection to the nearest block in a direction, staying at the
    /// same nesting level where there is one.
    fn select_towards(&mut self, dir: egui::Vec2) {
        let tiles = &self.map.tiles;
        let at = self.selected.and_then(|n| tiles.iter().find(|t| t.node == n && !t.is_rest()));
        let Some(at) = at else {
            self.selected = tiles.iter().find(|t| !t.is_rest()).map(|t| t.node);
            return;
        };
        let from = at.rect.center();
        let best = |same_depth: bool| {
            tiles
                .iter()
                .filter(|t| !t.is_rest() && t.node != at.node && (!same_depth || t.depth == at.depth))
                .filter_map(|t| {
                    let d = t.rect.center() - from;
                    let along = d.x * dir.x + d.y * dir.y;
                    let across = (d.x * dir.y).abs() + (d.y * dir.x).abs();
                    (along > 1.0).then_some((along + across * 2.0, t.node))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|x| x.1)
        };
        if let Some(n) = best(true).or_else(|| best(false)) {
            self.selected = Some(n);
        }
    }

    /// Shows more or fewer levels of subfolders.
    fn change_detail(&mut self, more: bool) {
        let d = self.settings.detail;
        let to = if more { (d + 1).min(DETAILS - 1) } else { d.saturating_sub(1) };
        if to != d {
            self.settings.detail = to;
            self.settings.save();
            self.next = Next::Refresh;
        }
    }

    /// Puts the chosen theme in place.
    fn apply_look(&mut self, ctx: &Context) {
        // Pictures of the window can not include what is behind it.
        self.behind =
            !cfg!(feature = "tour") && self.window.is_some_and(|w| os::glass(w, self.settings.skin.is_glass()));
        theme::install_style(ctx, &self.settings.choice(self.behind), self.settings.theme);
        self.apply_motion(ctx);
    }

    fn apply_motion(&self, ctx: &Context) {
        let still = self.reduced_motion();
        ctx.all_styles_mut(|s| {
            s.animation_time = if still { 0.0 } else { 0.14 };
            s.scroll_animation =
                if still { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
        });
    }

    fn reduced_motion(&self) -> bool {
        match self.settings.motion {
            Motion::System => self.reduced,
            Motion::Full => false,
            Motion::Reduced => true,
        }
    }

    // ---- top bar ----

    fn top_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut act = None;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if self.scan.is_none() {
                ui.add_space(6.0);
                ui.label(RichText::new("SauravScope").font(theme::bold(16.0)));
            } else {
                if icon_button(ui, glyph::HOME, "All drives", true).clicked() {
                    act = Some(Act::Home);
                }
                if icon_button(ui, glyph::BACK, "Back (Alt+Left)", !self.back.is_empty()).clicked() {
                    self.go_back();
                }
                if icon_button(ui, glyph::FORWARD, "Forward (Alt+Right)", !self.forward.is_empty()).clicked() {
                    self.go_forward();
                }
                if icon_button(ui, glyph::UP, "Up one folder (Backspace)", self.view != ROOT).clicked() {
                    self.go_up();
                }
                ui.add_space(4.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.settings_menu(ui);
                if self.scan.is_none() {
                    return;
                }
                if icon_button_on(ui, glyph::PANEL, &format!("Side panel ({MOD}+B)"), true, self.settings.sidebar)
                    .clicked()
                {
                    self.settings.sidebar ^= true;
                    self.settings.save();
                }
                if icon_button(ui, glyph::REFRESH, "Scan again (F5)", true).clicked() {
                    act = Some(Act::Rescan);
                }
                self.tools_menu(ui);
                self.filter_menu(ui);
                let detail = self.settings.detail;
                if icon_button(ui, glyph::MORE, "More subfolders (+)", detail + 1 < DETAILS).clicked() {
                    self.change_detail(true);
                }
                if icon_button(ui, glyph::LESS, "Fewer subfolders (-)", detail > 0).clicked() {
                    self.change_detail(false);
                }
                self.search_box(ui);
                ui.add_space(8.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(a) = self.breadcrumbs(ui) {
                        act = Some(a);
                    }
                });
            });
        });
        if let Some(a) = act {
            self.act(&ctx, a);
        }
    }

    fn search_box(&mut self, ui: &mut Ui) {
        let c = Colors::of(ui.ctx());
        let width = (ui.available_width() * 0.42).clamp(170.0, 300.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
        let id = Id::unique("search");
        let focused = ui.memory(|m| m.has_focus(id));
        ui.painter().rect_filled(rect, 6, c.raised);
        let edge = if !self.filter.problems.is_empty() {
            Stroke::new(1.5, c.warn)
        } else if focused {
            Stroke::new(1.5, c.dim)
        } else {
            Stroke::NONE
        };
        ui.painter().rect_stroke(rect, 6, edge, egui::StrokeKind::Inside);
        ui.painter().text(
            rect.left_center() + vec2(16.0, 0.0),
            Align2::CENTER_CENTER,
            glyph::SEARCH,
            theme::icon(13.0),
            c.dim,
        );
        let clear = !self.query.is_empty();
        let field =
            Rect::from_min_max(rect.min + vec2(30.0, 0.0), rect.max - vec2(if clear { 32.0 } else { 8.0 }, 0.0));
        let mut text = self.query.clone();
        let edit = egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text("Search or filter")
            .frame(Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(field.width());
        let r = ui.put(field, edit);
        if r.changed() {
            self.set_query(text);
        }
        if !self.filter.problems.is_empty() {
            r.on_hover_text(format!("Not understood: {}", self.filter.problems.join(", ")));
        } else if !focused {
            r.on_hover_text(format!("Try  *.mp4   >100mb   older:1y   type:video   -backup\n{MOD}+F"));
        }
        if clear {
            let spot = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(24.0, 24.0));
            let r = ui.interact(spot, id.with("clear"), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear search"));
            let ink = if r.hovered() { c.text } else { c.dim };
            ui.painter().text(spot.center(), Align2::CENTER_CENTER, glyph::CLOSE, theme::icon(11.0), ink);
            if r.clicked() {
                self.set_query(String::new());
            }
        }
    }

    fn filter_menu(&mut self, ui: &mut Ui) {
        let button = icon_button_on(ui, glyph::FILTER, "Filters", true, !self.filter.is_empty());
        let mut query = None;
        Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(300.0);
            let current = sauravscope::filter::tokens(&self.query.to_lowercase());
            let mut group = |ui: &mut Ui, title: &str, same: fn(&str) -> bool, options: &[(&str, &str)]| {
                ui.add_space(4.0);
                ui.label(RichText::new(title).font(theme::bold(12.5)));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (label, token) in options {
                        let on = if token.is_empty() {
                            !current.iter().any(|t| same(t))
                        } else {
                            current.iter().any(|t| t == token)
                        };
                        if chip(ui, label, on) {
                            let new = (!token.is_empty() && !on).then_some(*token);
                            query = Some(replace_token(&self.query, same, new));
                        }
                    }
                });
            };
            group(
                ui,
                "Size",
                |t| t.trim_start_matches("size:").starts_with(['<', '>']),
                &[("Any", ""), ("Over 10 MB", ">10mb"), ("Over 100 MB", ">100mb"), ("Over 1 GB", ">1gb")],
            );
            group(
                ui,
                "Last changed",
                |t| t.starts_with("older:") || t.starts_with("newer:"),
                &[
                    ("Any time", ""),
                    ("This week", "newer:7d"),
                    ("Over 6 months ago", "older:6m"),
                    ("Over 1 year ago", "older:1y"),
                    ("Over 3 years ago", "older:3y"),
                ],
            );
            let types: Vec<(&str, String)> =
                Category::ALL.iter().map(|k| (k.label(), format!("type:{}", k.keyword()))).collect();
            let mut options = vec![("Any", "")];
            options.extend(types.iter().map(|(l, t)| (*l, t.as_str())));
            group(ui, "Type", |t| t.starts_with("type:"), &options);
            group(
                ui,
                "Location",
                |t| t.starts_with("is:"),
                &[("Any", ""), (ON_COMPUTER, "is:local"), ("Online only", "is:online")],
            );
            ui.add_space(4.0);
        });
        if let Some(q) = query {
            self.set_query(q);
        }
    }

    fn settings_menu(&mut self, ui: &mut Ui) {
        let button = icon_button(ui, glyph::SETTINGS, "Settings", true);
        let ctx = ui.ctx().clone();
        let room = (ctx.content_rect().height() - 90.0).max(240.0);
        Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(330.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .show(ui, |ui| self.settings_rows(ui, &ctx));
        });
    }

    fn settings_rows(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.set_width(316.0);
        let before = self.settings.clone();
        let row = |ui: &mut Ui, title: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).font(theme::bold(12.5)));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                add(ui);
            });
        };
        let s = &mut self.settings;
        row(ui, "Theme", &mut |ui| {
            for skin in Skin::ALL {
                if skin_card(ui, s, skin) {
                    s.skin = skin;
                }
            }
        });
        if s.skin.dark().is_none() {
            row(ui, "Light or dark", &mut |ui| {
                pick(
                    ui,
                    &mut s.theme,
                    &[
                        ("System", ThemePreference::System),
                        ("Light", ThemePreference::Light),
                        ("Dark", ThemePreference::Dark),
                    ],
                );
            });
        }
        if s.skin.is_glass() {
            row(ui, "Glass tint", &mut |ui| {
                for (i, (name, color)) in TINTS.iter().enumerate() {
                    if swatch(ui, name, *color, s.tint == i) {
                        s.tint = i;
                    }
                }
            });
            row(ui, "See-through", &mut |ui| {
                ui.spacing_mut().slider_width = 220.0;
                ui.add(egui::Slider::new(&mut s.clear, 0..=100).suffix("%"));
            });
        }
        row(ui, "Easier to tell apart when colour-blind", &mut |ui| {
            pick(ui, &mut s.distinct, &[("On", true), ("Off", false)]);
        });
        row(ui, "Font", &mut |ui| {
            pick(ui, &mut s.font, &Face::ALL.map(|f| (f.label(), f)));
        });
        row(ui, "Show images as thumbnails", &mut |ui| {
            pick(ui, &mut s.pictures, &[("On", true), ("Off", false)]);
        });
        row(ui, "Animation", &mut |ui| {
            pick(
                ui,
                &mut s.motion,
                &[("System", Motion::System), ("Full", Motion::Full), ("Reduced", Motion::Reduced)],
            );
        });
        row(ui, "Block size shows", &mut |ui| {
            pick(ui, &mut s.metric, &[("Space on disk", Metric::OnDisk), ("File size", Metric::Logical)]);
        });
        let on_off = [("On", true), ("Off", false)];
        row(ui, "Search files from any app", &mut |ui| {
            pick(ui, &mut s.anywhere, &on_off);
            let label = if self.recording {
                "Press the new shortcut".into()
            } else {
                format!("Shortcut: {}", widgets::keys(&s.shortcut))
            };
            if chip(ui, &label, self.recording) {
                self.recording ^= true;
            }
        });
        if self.recording
            && let Some(new) = pressed(ctx)
        {
            self.recording = false;
            if let Some(new) = new {
                s.shortcut = new;
                s.anywhere = true;
            }
        }
        row(ui, "Warn when a drive is nearly full", &mut |ui| {
            pick(ui, &mut s.watch, &on_off);
        });
        let mut auto = os::autostart();
        row(ui, START_WITH, &mut |ui| {
            if pick(ui, &mut auto, &on_off) {
                os::set_autostart(auto);
                background::ensure(s);
            }
        });
        #[cfg(windows)]
        row(ui, "“Scan with SauravScope” in folder menus", &mut |ui| {
            let mut on = os::folder_menu();
            if pick(ui, &mut on, &on_off) {
                os::set_folder_menu(on);
            }
        });
        row(ui, "Remember scans, to see what changed", &mut |ui| {
            pick(ui, &mut s.history, &[("On", true), ("Off", false)]);
        });
        let s = &self.settings;
        if *s != before {
            self.unsaved = true;
            if s.font != before.font {
                theme::install_fonts(ctx, s.font, self.wide_fonts);
            }
            if s.metric != before.metric {
                self.act(ctx, Act::Metric(s.metric));
            }
            self.apply_look(ctx);
            if (self.settings.anywhere, self.settings.watch) != (before.anywhere, before.watch) {
                self.settings.save();
                background::ensure(&self.settings);
            }
        }
        {
            let ctx = ctx.clone();
            ui.add_space(4.0);
            ui.separator();
            if menu_item(ui, glyph::FOLDER_OPEN, "Choose a folder", &format!("{MOD}+O"), true) {
                self.browse(&ctx);
            }
            if menu_item(ui, glyph::HISTORY, "Forget earlier scans", "", true) {
                if let Some(dir) = tools::history_dir() {
                    sauravscope::history::clear(&dir);
                }
                self.tools.forget_history();
                self.say("Earlier scans forgotten".into(), false);
            }
            if menu_item(ui, glyph::DOWNLOAD, "Check for updates", env!("CARGO_PKG_VERSION"), true) {
                self.look_for_update(&ctx);
            }
            if menu_item(ui, glyph::KEYBOARD, "Keyboard shortcuts", "F1", true) {
                self.modal = Some(Modal::Shortcuts);
            }
        }
    }

    fn breadcrumbs(&self, ui: &mut Ui) -> Option<Act> {
        let c = Colors::of(ui.ctx());
        let scan = self.scan.as_ref()?;
        let t = scan.tree().read();
        let chain = t.chain(self.view);
        let label = |n: NodeId| {
            if n == ROOT { os::root_label(&scan.root) } else { t.name(n).to_owned() }
        };
        // Measure from the end, so the current folder always fits.
        let font = theme::regular(13.5);
        let measure =
            |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), c.text).size().x.min(180.0) + 30.0;
        let mut room = ui.available_width() - 40.0;
        let mut from = chain.len();
        while from > 0 {
            let w = measure(&label(chain[from - 1]));
            if from < chain.len() && w > room {
                break;
            }
            room -= w;
            from -= 1;
        }
        let mut act = None;
        ui.spacing_mut().item_spacing.x = 0.0;
        if from > 0 {
            let r = icon_button(ui, "\u{E712}", "Folders above", true);
            Popup::menu(&r).show(|ui| {
                for &n in &chain[..from] {
                    if menu_item(ui, glyph::FOLDER, &label(n), "", true) {
                        act = Some(Act::Go(n));
                    }
                }
            });
        }
        for (i, &n) in chain.iter().enumerate().skip(from) {
            if i > 0 {
                ui.label(RichText::new(glyph::CHEVRON).font(theme::icon(9.0)).color(c.dim));
            }
            let last = i + 1 == chain.len();
            let font = if last { theme::bold(13.5) } else { font.clone() };
            let g = elided(ui.painter(), &label(n), font, c.text, 180.0);
            let (rect, r) = ui.allocate_exact_size(g.size() + vec2(14.0, 10.0), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label(n)));
            if !last && (r.hovered() || r.has_focus()) {
                ui.painter().rect_filled(rect, 6, c.raised);
            }
            ui.painter().galley_with_override_text_color(
                rect.min + vec2(7.0, 5.0),
                g,
                if last { c.text } else { c.dim },
            );
            if r.on_hover_text(t.path(n)).clicked() && !last {
                act = Some(Act::Go(n));
            }
        }
        act
    }

    // ---- status bar ----

    fn status_bar(&mut self, ui: &mut Ui) {
        let Some(scan) = &self.scan else { return };
        let c = Colors::of(ui.ctx());
        let t = scan.tree().read();
        let root = t.node(ROOT);
        let small = |s: String| RichText::new(s).size(12.0).color(c.dim);
        let done = scan.is_finished();
        let mut stop = false;
        let mut show_errors = false;
        ui.horizontal_centered(|ui| {
            // Where the pointer is on the map.
            let over = self.hover.filter(|h| h.0 as usize != ROOT as usize || !done);
            if let (Some((n, _)), true) = (over, self.map.pointed) {
                ui.spacing_mut().item_spacing.x = 6.0;
                let icon = if t.node(n).is_dir() { glyph::FOLDER } else { glyph::FILE };
                ui.label(RichText::new(icon).font(theme::icon(12.0)).color(c.dim));
                let room = ui.available_width() - if t.errors.is_empty() { 8.0 } else { 150.0 };
                trail(ui, &t, &scan.root, n, room);
            } else if done {
                let head = if scan.was_cancelled() { "Stopped. Sizes are incomplete." } else { "Scanned" };
                ui.label(small(format!(
                    "{head} {} and {} in {}",
                    format::plural(root.files as u64, "file", "files"),
                    format::plural(root.dirs as u64, "folder", "folders"),
                    format::duration(scan.elapsed())
                )));
            } else {
                if ui.add(egui::Button::new(RichText::new("Stop").size(12.0)).min_size(vec2(0.0, 22.0))).clicked() {
                    stop = true;
                }
                let text = format!(
                    "{} files, {}",
                    format::count(root.files as u64),
                    format::bytes(root.bytes(self.settings.metric))
                );
                ui.label(RichText::new(text).size(12.0).color(c.text));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !t.errors.is_empty() {
                    let text = format::plural(t.errors.len() as u64, "folder not read", "folders not read");
                    let b = egui::Button::new(RichText::new(text).size(12.0).color(c.warn)).min_size(vec2(0.0, 22.0));
                    show_errors = ui.add(b).on_hover_text("See which folders, and why").clicked();
                }
                if !done && !self.map.pointed {
                    let g =
                        elided(ui.painter(), &scan.current(), theme::regular(12.0), c.dim, ui.available_width() - 8.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
                    ui.painter().galley(pos2(rect.left() + 8.0, rect.top()), g, c.dim);
                }
            });
        });
        // A drive has a known amount in use, so progress there is a real share.
        if !done {
            let full = ui.max_rect().expand2(vec2(12.0, 0.0));
            let line = Rect::from_min_size(full.min, vec2(full.width(), 2.0));
            let p = ui.painter().with_clip_rect(full);
            let blue = c.category(Category::Video);
            match self.volume {
                Some((total, free)) if total > free => {
                    let share = (root.alloc as f32 / (total - free) as f32).min(1.0);
                    p.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * share, 2.0)), 0, blue);
                }
                _ if self.reduced_motion() => {
                    p.rect_filled(line, 0, blue.gamma_multiply(0.5));
                }
                _ => {
                    let phase = (ui.input(|i| i.time) as f32 * 0.6).fract();
                    let w = line.width() * 0.25;
                    let x = line.left() - w + (line.width() + w) * phase;
                    p.rect_filled(Rect::from_min_size(pos2(x, line.top()), vec2(w, 2.0)), 0, blue);
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
            }
        }
        drop(t);
        if stop {
            scan.cancel();
        }
        if show_errors {
            self.modal = Some(Modal::Errors);
        }
    }

    // ---- side panel ----

    fn side_panel(&self, ui: &mut Ui) -> Option<Act> {
        let c = Colors::of(ui.ctx());
        let scan = self.scan.as_ref()?;
        let t = scan.tree().read();
        let mut act = None;
        let metric = self.settings.metric;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = SIDE_WIDTH - 32.0;
            ui.add_space(16.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let subject = self.selected.unwrap_or(self.view);
                    if let Some(a) = self.details(ui, &t, scan, subject) {
                        act = Some(a);
                    }

                    let Some(a) = &self.analysis else { return };
                    if a.total.files == 0 {
                        return;
                    }
                    ui.add_space(20.0);
                    ui.label(RichText::new("Colours show").font(theme::bold(14.0)));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mut by = self.settings.by;
                        if pick(ui, &mut by, &[("Type", By::Type), ("Main folder", By::Folder), ("Age", By::Age)]) {
                            act = Some(Act::By(by));
                        }
                    });
                    ui.add_space(6.0);
                    let groups = self.groups(&t, a);
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
                    let whole = a.total.bytes.max(1);
                    let parts: Vec<_> =
                        groups.iter().map(|g| (g.bytes as f32 / whole as f32, c.paint(g.paint))).collect();
                    widgets::stacked_bar(ui.painter(), rect, &parts, c.raised);
                    ui.add_space(2.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for g in groups {
                        let r = type_row(ui, width, c.paint(g.paint), &g.label, g.bytes, a.total.bytes, g.on);
                        if r.on_hover_text(g.hint).clicked() && g.act.is_some() {
                            act = g.act;
                        }
                    }
                    if !a.extensions.is_empty() {
                        ui.add_space(8.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (name, _, s) in a.extensions.iter().filter(|e| !e.0.is_empty()).take(8) {
                                let token = format!(".{name}");
                                let on = sauravscope::filter::tokens(&self.query.to_lowercase()).contains(&token);
                                let text = format!(".{name}  {}", format::bytes(s.bytes));
                                if chip(ui, &text, on) {
                                    let new = (!on).then_some(token.as_str());
                                    act = Some(Act::Query(replace_token(&self.query, |t| t.starts_with('.'), new)));
                                }
                            }
                        });
                    }

                    ui.add_space(20.0);
                    ui.label(RichText::new("Largest files").font(theme::bold(14.0)));
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for &n in &a.largest {
                        if t.is_removed(n) {
                            continue;
                        }
                        let paint = paint::paint(&t, self.settings.by, self.view, &self.mains, n, format::now());
                        let r = file_row(ui, width, &t, n, metric, c.paint(paint), self.selected == Some(n));
                        if r.clicked() {
                            act = Some(Act::Select(n));
                        }
                        if r.double_clicked() {
                            act = Some(Act::Go(n));
                        }
                        r.on_hover_text(t.path(n)).context_menu(|ui| {
                            if let Some(a) = item_menu(ui, &t, n, scan.is_finished()) {
                                act = Some(a);
                            }
                        });
                    }
                    ui.add_space(20.0);
                });
            });
        });
        act
    }

    /// The groups that colours stand for, with their sizes.
    fn groups(&self, t: &Tree, a: &Analysis) -> Vec<Group> {
        let tokens = sauravscope::filter::tokens(&self.query.to_lowercase());
        let mut out = Vec::new();
        match self.settings.by {
            By::Type => {
                for k in Category::ALL {
                    let s = a.categories[k as usize];
                    let token = format!("type:{}", k.keyword());
                    let on = tokens.contains(&token);
                    let hint = if on { "Click to show all types" } else { "Click to show only this type" };
                    out.push(Group {
                        paint: Paint::Type(k),
                        label: k.label().into(),
                        bytes: s.bytes,
                        on,
                        hint: format!("{}\n{hint}", format::plural(s.files, "file", "files")),
                        act: Some(Act::Query(replace_token(
                            &self.query,
                            |t| t.starts_with("type:"),
                            (!on).then_some(token.as_str()),
                        ))),
                    });
                }
                out.sort_by_key(|g| std::cmp::Reverse(g.bytes));
            }
            By::Age => {
                for (i, (label, query)) in AGE_LABELS.iter().enumerate() {
                    let s = a.ages[i];
                    let on = tokens.iter().filter(|t| is_age(t)).map(String::as_str).eq(query.split(' '));
                    let hint = if on { "Click to show all ages" } else { "Click to show only these" };
                    out.push(Group {
                        paint: Paint::Age(i as u8),
                        label: (*label).into(),
                        bytes: s.bytes,
                        on,
                        hint: format!("{}\n{hint}", format::plural(s.files, "file", "files")),
                        act: Some(Act::Query(replace_token(&self.query, is_age, (!on).then_some(*query)))),
                    });
                }
            }
            By::Folder => {
                let size = |n: NodeId| match &a.weights {
                    Some(w) => w.bytes.get(n as usize).copied().unwrap_or(0),
                    None => t.node(n).bytes(self.settings.metric),
                };
                let mut rest = a.total.bytes;
                for (i, &n) in self.mains.iter().enumerate().filter(|m| !t.is_removed(*m.1)) {
                    let bytes = size(n);
                    rest = rest.saturating_sub(bytes);
                    out.push(Group {
                        paint: Paint::Folder(i as u8),
                        label: t.name(n).into(),
                        bytes,
                        on: false,
                        hint: format!("{}\nClick to zoom in", t.path(n)),
                        act: Some(Act::Go(n)),
                    });
                }
                out.sort_by_key(|g| std::cmp::Reverse(g.bytes));
                out.push(Group {
                    paint: Paint::Folder(SLOTS as u8),
                    label: "Everything else".into(),
                    bytes: rest,
                    on: false,
                    hint: "Smaller folders, and files next to them".into(),
                    act: None,
                });
            }
        }
        out.retain(|g| g.bytes > 0);
        out
    }

    fn details(&self, ui: &mut Ui, t: &Tree, scan: &Scan, id: NodeId) -> Option<Act> {
        let c = Colors::of(ui.ctx());
        let node = t.node(id);
        let metric = self.settings.metric;
        let mut act = None;
        let name = if id == ROOT { os::root_label(&scan.root) } else { t.name(id).to_owned() };
        ui.add(egui::Label::new(RichText::new(name).font(theme::bold(16.0))).truncate()).on_hover_text(t.path(id));
        ui.label(RichText::new(kind_text(t, id)).size(12.0).color(c.dim));
        ui.add_space(4.0);
        ui.label(RichText::new(format::bytes(node.bytes(metric))).font(theme::bold(30.0)));
        let (other, bytes) = match metric {
            Metric::OnDisk => ("File size", node.size),
            Metric::Logical => ("Space on disk", node.alloc),
        };
        ui.spacing_mut().item_spacing.y = 3.0;
        let fact = |ui: &mut Ui, k: &str, v: String| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(k).size(12.5).color(c.dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(v).size(12.5));
                });
            });
        };
        fact(ui, other, format::bytes(bytes));
        if let (false, Some(w)) = (self.filter.is_empty(), self.analysis.as_ref().and_then(|a| a.weights.as_ref())) {
            fact(ui, "Matches the filter", format::bytes(w.bytes.get(id as usize).copied().unwrap_or(0)));
        }
        if node.is_dir() {
            fact(
                ui,
                "Contains",
                format!(
                    "{}, {}",
                    format::plural(node.files as u64, "file", "files"),
                    format::plural(node.dirs as u64, "folder", "folders")
                ),
            );
        }
        if id != ROOT {
            let p = t.node(node.parent);
            fact(ui, "Share of its folder", format::percent(node.bytes(metric), p.bytes(metric)));
            fact(ui, "Last changed", format::age(node.mtime, format::now()));
        } else if let Some((total, free)) = self.volume {
            ui.add_space(6.0);
            let used = total.saturating_sub(free);
            let missing = used.saturating_sub(node.alloc);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            let share = |b: u64| b as f32 / total.max(1) as f32;
            widgets::stacked_bar(
                ui.painter(),
                rect,
                &[(share(node.alloc.min(used)), c.text), (share(missing), c.dim)],
                c.raised_hover,
            );
            ui.add_space(3.0);
            fact(ui, "Free on this drive", format!("{} of {}", format::bytes(free), format::bytes(total)));
            if scan.is_finished() && missing > total / 200 {
                fact(ui, "In use but not visible", format::bytes(missing));
                ui.label(
                    RichText::new("System files, restore points and folders you cannot read.").size(11.5).color(c.dim),
                );
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button_on(ui, glyph::FOLDER_OPEN, &format!("Show in {FILES} ({MOD}+E)"), true, true).clicked() {
                act = Some(Act::Reveal(id));
            }
            let can_open = !node.has(flag::ONLINE);
            if icon_button_on(ui, glyph::OPEN, &format!("Open ({MOD}+Enter)"), can_open, can_open).clicked() {
                act = Some(Act::Open(id));
            }
            if icon_button_on(ui, glyph::COPY, &format!("Copy path ({MOD}+C)"), true, true).clicked() {
                act = Some(Act::Copy(id));
            }
            if id != ROOT
                && icon_button_on(ui, glyph::DELETE, &format!("Move to {BIN} ({DELETE_KEYS})"), true, true).clicked()
            {
                act = Some(Act::Delete(id));
            }
        });
        act
    }

    // ---- map ----

    fn refresh_layout(&mut self, ctx: &Context, area: Rect) {
        let Some(scan) = &self.scan else { return };
        let t = scan.tree().read();
        let resized = self.laid_out.is_none_or(|(a, _)| a != area);
        let grew = self.laid_out.is_none_or(|(_, v)| v != t.version);
        let scanning_tick = grew && self.layout_at.elapsed() > Duration::from_millis(450);
        if !resized && self.next == Next::Keep && !scanning_tick {
            return;
        }
        // With a filter on, wait for its result instead of flashing everything.
        let weights = if self.filter.is_empty() {
            None
        } else {
            match self.analysis.as_ref().and_then(|a| a.weights.as_ref()) {
                Some(w) => Some(w),
                None if !self.map.tiles.is_empty() && !resized && !matches!(self.next, Next::Went { .. }) => {
                    return;
                }
                None => None,
            }
        };
        let (by, metric, detail) = (self.settings.by, self.settings.metric, self.settings.detail);
        let tiles = layout(&t, self.view, area, metric, weights, Style::detail(detail));
        self.mains = if by == By::Folder { paint::main_folders(&t, self.view) } else { vec![] };
        if self.contents.0 != t.version {
            self.contents = (t.version, HashMap::new());
        }
        let now = format::now();
        let paints = tiles
            .iter()
            .map(|x| match (x.kind, by) {
                (Kind::Rest { .. } | Kind::Untitled, _) => None,
                (Kind::Folder, By::Folder) if x.depth == 0 => {
                    Some(paint::paint(&t, by, self.view, &self.mains, x.node, now))
                }
                (Kind::Folder, _) => None,
                // With few levels shown, closed folders are what there is to see.
                (Kind::ClosedFolder, By::Type | By::Age) => (x.depth + 1 >= Style::detail(detail).levels).then(|| {
                    let key = x.node;
                    *self.contents.1.entry(key).or_insert_with(|| paint::main_paint(&t, by, key, metric, now))
                }),
                _ => Some(paint::paint(&t, by, self.view, &self.mains, x.node, now)),
            })
            .collect();
        let change = if self.reduced_motion() {
            Change::Instant
        } else {
            match self.next {
                Next::Went { from } if !self.map.tiles.is_empty() => {
                    if t.is_within(self.view, from) {
                        match self.map.rect_of(&t, self.view) {
                            Some(hole) => Change::ZoomIn { hole },
                            None => Change::Fade,
                        }
                    } else if t.is_within(from, self.view) {
                        let chain = t.chain(from);
                        let hole = chain
                            .iter()
                            .rev()
                            .find_map(|&n| tiles.iter().find(|x| x.node == n && !x.is_rest()).map(|x| x.rect));
                        hole.map_or(Change::Fade, |hole| Change::ZoomOut { hole })
                    } else {
                        Change::Fade
                    }
                }
                Next::Went { .. } => Change::Fade,
                _ if resized && self.laid_out.is_some() => Change::Instant,
                _ => Change::Morph,
            }
        };
        self.laid_out = Some((area, t.version));
        self.layout_at = Instant::now();
        self.next = Next::Keep;
        drop(t);
        self.map.set(tiles, paints, area, change);
        ctx.request_repaint();
    }

    fn map_area(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let c = Colors::of(&ctx);
        let full = ui.max_rect();
        let area = full.shrink(8.0);
        self.refresh_layout(&ctx, area);
        // The first frame after idling reports a long gap; do not skip ahead.
        let dt = ctx.input(|i| i.stable_dt).min(1.0 / 30.0);
        if self.map.step(dt) {
            ctx.request_repaint();
        }

        let response = ui.interact(full, Id::unique("map"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, "Disk map"));
        let menu_open = response.context_menu_opened();
        let pointer = response.hover_pos();
        if !menu_open {
            let hover = pointer.and_then(|p| self.map.hit(p)).map(Tile::key);
            self.map.pointed = hover.is_some();
            if hover != self.hover {
                self.hover = hover;
                // The status bar shows it too, and is already drawn.
                ctx.request_repaint();
            }
        }
        let grabbed =
            response.drag_started_by(egui::PointerButton::Primary).then(|| ctx.input(|i| i.pointer.press_origin()));
        let grabbed = grabbed.flatten().and_then(|p| self.map.hit(p)).map(Tile::key);
        self.pictures.step(&ctx);
        let mut act = None;
        if response.clicked() || response.secondary_clicked() {
            ctx.memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
            // A block of small items stands for the folder that holds them.
            self.selected = self.hover.map(|h| h.0).filter(|&n| n != self.view);
        }
        if response.double_clicked()
            && let Some((n, _)) = self.hover
        {
            act = Some(Act::Go(n));
        }
        let (go_back, go_forward) = ctx.input(|i| {
            (
                i.pointer.button_clicked(egui::PointerButton::Extra1),
                i.pointer.button_clicked(egui::PointerButton::Extra2),
            )
        });

        let Some(scan) = &self.scan else { return };
        let t = scan.tree().read();
        let painter = ui.painter().with_clip_rect(full);
        let picture = |n: NodeId, _: Rect| self.picture(&ctx, &t, n);
        let header = Style::detail(self.settings.detail).header;
        self.map.paint(
            &painter,
            &Look { tree: &t, colors: &c, hover: self.hover, selected: self.selected, header, picture: &picture },
        );

        if self.map.tiles.is_empty() && !self.map.zooming() {
            if let Some(a) = self.empty_state(ui, scan, &t, full) {
                act = Some(a);
            }
        } else if let (Some(p), false, Some(h)) = (pointer, menu_open, self.hover)
            && self.modal.is_none()
        {
            self.hover_card(&ctx, &t, h, p, full);
        }
        response.context_menu(|ui| match self.selected {
            Some(n) => {
                if let Some(a) = item_menu(ui, &t, n, scan.is_finished()) {
                    act = Some(a);
                }
            }
            None => {
                if menu_item(ui, glyph::REFRESH, "Scan again", "F5", true) {
                    act = Some(Act::Rescan);
                }
                if menu_item(ui, glyph::HOME, "All drives", "", true) {
                    act = Some(Act::Home);
                }
            }
        });
        let out =
            grabbed.filter(|&(n, rest)| !rest && n != ROOT).map(|(n, _)| (t.path(n), t.any_inside(n, flag::ONLINE)));
        drop(t);
        match (out, self.window) {
            (Some((_, true)), _) => self.say("Online-only files can not be dragged out.".into(), true),
            (Some((path, false)), Some(window)) => {
                if let Err(e) = os::drag(window, &path) {
                    self.say(e, true);
                }
                self.dragged = Some(Instant::now());
                // The other app saw the button go up, not this one.
                ctx.stop_dragging();
                ctx.input_mut(|i| i.pointer = Default::default());
            }
            _ => {}
        }
        if let Some(a) = act {
            self.act(&ctx, a);
        }
        if go_back {
            self.go_back();
        }
        if go_forward {
            self.go_forward();
        }
    }

    /// The picture of an image file, if pictures are on.
    fn picture(&self, ctx: &Context, t: &Tree, n: NodeId) -> Option<egui::TextureHandle> {
        let node = t.node(n);
        let fit = self.settings.pictures && node.cat == Category::Image && !node.is_dir() && node.size > 0;
        // Making a picture of an online-only file would download it.
        (fit && !node.has(flag::ONLINE)).then(|| self.pictures.get(ctx, n, || t.path(n))).flatten()
    }

    /// Message for a map with nothing in it.
    fn empty_state(&self, ui: &mut Ui, scan: &Scan, t: &Tree, area: Rect) -> Option<Act> {
        let node = t.node(self.view);
        let metric = self.settings.metric;
        let (icon, title, text, button): (&str, &str, String, Option<(&str, Act)>) = if let Some(code) =
            scan.root_error().filter(|_| node.count == 0)
        {
            (glyph::WARNING, "This folder could not be read", os::error_text(code), Some(("Try again", Act::Rescan)))
        } else if !scan.is_finished() {
            (glyph::SEARCH, "Reading folders", "Blocks appear as they are found.".into(), None)
        } else if !self.filter.is_empty() && node.files > 0 {
            (
                glyph::FILTER,
                "Nothing matches here",
                "Try a wider filter, or go up a folder.".into(),
                Some(("Clear the filter", Act::Query(String::new()))),
            )
        } else if metric == Metric::OnDisk && node.size > 0 {
            (
                glyph::CLOUD,
                "Nothing here takes up space on this disk",
                format!("The files add up to {}, but their contents are elsewhere.", format::bytes(node.size)),
                Some(("Show file sizes instead", Act::Metric(Metric::Logical))),
            )
        } else if scan.was_cancelled() {
            (glyph::CLOSE, "Stopped before anything was found", String::new(), Some(("Scan again", Act::Rescan)))
        } else {
            (glyph::FOLDER, "Nothing to show", "This folder has no files with any size.".into(), None)
        };
        let c = Colors::of(ui.ctx());
        let mut act = None;
        let spot = Rect::from_center_size(area.center(), vec2(area.width().min(440.0), 210.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(spot).layout(Layout::top_down(Align::Center)), |ui| {
            ui.label(RichText::new(icon).font(theme::icon(34.0)).color(c.dim));
            ui.add_space(8.0);
            ui.label(RichText::new(title).font(theme::bold(18.0)));
            ui.label(RichText::new(text).color(c.dim));
            ui.add_space(10.0);
            if let Some((label, a)) = button
                && widgets::primary_button(ui, label).clicked()
            {
                act = Some(a);
            }
        });
        act
    }

    fn hover_card(&self, ctx: &Context, t: &Tree, (id, rest): (NodeId, bool), at: egui::Pos2, bounds: Rect) {
        let c = Colors::of(ctx);
        let node = t.node(id);
        let metric = self.settings.metric;
        let tile = self.map.tiles.iter().find(|x| x.key() == (id, rest));
        let Some(tile) = tile else { return };
        let picture = if rest { None } else { self.picture(ctx, t, id) };
        let shown = picture.as_ref().map(|p| p.resolution_vec2() * (266.0 / p.resolution_vec2().max_elem()).min(1.0));
        let size = vec2(290.0, 96.0 + shown.map_or(0.0, |s| s.y + 6.0));
        let mut pos = at + vec2(16.0, 18.0);
        if pos.x + size.x > bounds.right() {
            pos.x = at.x - size.x - 10.0;
        }
        if pos.y + size.y > bounds.bottom() {
            pos.y = at.y - size.y - 10.0;
        }
        egui::Area::new(Id::unique("hover-card")).order(egui::Order::Tooltip).interactable(false).fixed_pos(pos).show(
            ctx,
            |ui| {
                Frame::popup(ui.style()).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
                    ui.set_width(size.x - 24.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if let (Some(p), Some(size)) = (&picture, shown) {
                        ui.vertical_centered(|ui| ui.add(egui::Image::new((p.id(), size)).corner_radius(4)));
                        ui.add_space(4.0);
                    }
                    let small = |s: String| RichText::new(s).size(12.0).color(c.dim);
                    if let Kind::Rest { items } = tile.kind {
                        ui.label(
                            RichText::new(format::plural(items as u64, "small item", "small items"))
                                .font(theme::bold(13.5)),
                        );
                        ui.label(format::bytes(tile.bytes));
                        ui.label(small("Too small to draw one by one. Zoom into the folder to see more.".into()));
                        return;
                    }
                    ui.add(egui::Label::new(RichText::new(t.name(id)).font(theme::bold(13.5))).truncate());
                    let share = format::percent(node.bytes(metric), t.node(self.view).bytes(metric));
                    ui.label(format!("{}, {share} of this view", format::bytes(tile.bytes)));
                    if node.size != node.alloc && node.size.abs_diff(node.alloc) > node.size / 50 {
                        ui.label(small(format!(
                            "File size {}, on disk {}",
                            format::bytes(node.size),
                            format::bytes(node.alloc)
                        )));
                    }
                    ui.label(small(kind_text(t, id)));
                    ui.label(small(format!("Changed {}", format::age(node.mtime, format::now()))));
                });
            },
        );
    }

    // ---- overlays ----

    fn modals(&mut self, ctx: &Context) {
        if let Some(Modal::Update) = self.modal {
            let shown = egui::Modal::new(Id::unique("update"))
                .frame(widgets::dialog_frame(ctx))
                .show(ctx, |ui| self.update_dialog(ui));
            // While installing there is nothing to go back to.
            if shown.inner || shown.should_close() && !matches!(self.update, Update::Loading(_)) {
                self.modal = None;
            }
            return;
        }
        let Some(modal) = &self.modal else { return };
        let c = Colors::of(ctx);
        let mut close = false;
        let mut go = None;
        let mut go_all = None;
        let frame = Frame::window(&ctx.global_style()).inner_margin(Margin::same(22));
        let shown = egui::Modal::new(Id::unique("modal")).frame(frame).show(ctx, |ui| match modal {
            Modal::Shortcuts => {
                ui.set_width(430.0);
                ui.label(RichText::new("Keyboard shortcuts").font(theme::bold(18.0)));
                ui.add_space(8.0);
                for (keys, what) in SHORTCUTS {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(150.0, 20.0), Sense::hover());
                        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, keys, theme::bold(12.5), c.text);
                        ui.label(RichText::new(*what).color(c.dim));
                    });
                }
                ui.add_space(12.0);
                close = widgets::plain_button(ui, "Close").clicked();
            }
            Modal::Update => {}
            Modal::Errors => {
                ui.set_width(560.0);
                let Some(scan) = &self.scan else { return };
                let t = scan.tree().read();
                ui.label(RichText::new("Folders that could not be read").font(theme::bold(18.0)));
                ui.label(
                    RichText::new(format!("Their contents are missing from the totals. {}", os::MORE_ACCESS))
                        .color(c.dim),
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show_rows(
                    ui,
                    34.0,
                    t.errors.len(),
                    |ui, rows| {
                        for e in &t.errors[rows] {
                            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                            let p = ui.painter();
                            let g = elided(p, &t.path(e.node), theme::regular(13.0), c.text, rect.width());
                            p.galley(rect.min, g, c.text);
                            let why = elided(p, &os::error_text(e.code), theme::regular(11.5), c.dim, rect.width());
                            p.galley(rect.min + vec2(0.0, 16.0), why, c.dim);
                        }
                    },
                );
                ui.add_space(12.0);
                #[cfg(target_os = "macos")]
                if widgets::plain_button(ui, "Open System Settings").clicked() {
                    os::open_privacy_settings();
                }
                close = widgets::plain_button(ui, "Close").clicked();
            }
            Modal::DeleteMany(nodes) => {
                ui.set_width(430.0);
                let Some(scan) = &self.scan else { return };
                let t = scan.tree().read();
                let count = format::plural(nodes.len() as u64, "item", "items");
                ui.label(RichText::new(format!("Move {count} to the {BIN}?")).font(theme::bold(18.0)));
                ui.add_space(6.0);
                Frame::new().fill(c.raised).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let bytes: u64 = nodes.iter().map(|&n| t.node(n).alloc).sum();
                        ui.label(RichText::new(format::bytes(bytes)).font(theme::bold(13.5)));
                        egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show_rows(
                            ui,
                            17.0,
                            nodes.len(),
                            |ui, rows| {
                                for &n in &nodes[rows] {
                                    let (rect, _) =
                                        ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
                                    let g = elided(ui.painter(), &t.path(n), theme::regular(12.0), c.dim, rect.width());
                                    ui.painter().galley(rect.min, g, c.dim);
                                }
                            },
                        );
                    },
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "You can restore them from the {BIN}. The space is freed once you empty it."
                    ))
                    .color(c.dim),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::danger_button(ui, &format!("Move to {BIN}")).clicked() {
                        go_all = Some(nodes.clone());
                    }
                    let cancel = widgets::plain_button(ui, "Cancel");
                    if ui.memory(|m| m.focused().is_none()) {
                        cancel.request_focus();
                    }
                    close = cancel.clicked();
                });
            }
            Modal::Delete { node, blocked, forever } => {
                ui.set_width(430.0);
                let Some(scan) = &self.scan else { return };
                let t = scan.tree().read();
                let n = t.node(*node);
                let title = if blocked.is_some() {
                    "This cannot be deleted here".into()
                } else if *forever {
                    "Delete permanently?".into()
                } else {
                    format!("Move to the {BIN}?")
                };
                ui.label(RichText::new(title).font(theme::bold(18.0)));
                ui.add_space(6.0);
                Frame::new().fill(c.raised).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(t.name(*node)).font(theme::bold(13.5)));
                        let mut line = format::bytes(n.alloc);
                        if n.is_dir() {
                            line += &format!(" in {}", format::plural(n.files as u64, "file", "files"));
                        }
                        ui.label(line);
                        ui.label(RichText::new(t.path(*node)).size(12.0).color(c.dim));
                    },
                );
                ui.add_space(6.0);
                match blocked {
                    Some(why) => {
                        ui.label(why);
                        ui.add_space(12.0);
                        close = widgets::plain_button(ui, "Close").clicked();
                    }
                    None => {
                        if *forever {
                            ui.label(
                                RichText::new(format!("This cannot be undone. It will not be in the {BIN}."))
                                    .color(c.danger),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "You can restore it from the {BIN}. The space is freed once you empty it."
                                ))
                                .color(c.dim),
                            );
                        }
                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if *forever { "Delete permanently".into() } else { format!("Move to {BIN}") };
                            if widgets::danger_button(ui, &label).clicked() {
                                go = Some((*node, t.path(*node), t.name(*node).to_owned(), *forever));
                            }
                            let cancel = widgets::plain_button(ui, "Cancel");
                            // Enter should never delete by accident.
                            if ui.memory(|m| m.focused().is_none()) {
                                cancel.request_focus();
                            }
                            close = cancel.clicked();
                        });
                    }
                }
            }
        });
        if let Some((node, path, name, forever)) = go {
            let (tx, repaint, scan) = (self.tx.clone(), ctx.clone(), self.scan_no);
            let done = move |result| {
                let _ = tx.send(Msg::Recycled { scan, node, name, forever, result });
                repaint.request_repaint();
            };
            if forever {
                os::erase(path, done);
            } else {
                os::recycle(path, done);
            }
            close = true;
        }
        if let Some(nodes) = go_all {
            self.move_all(ctx, &nodes);
            close = true;
        }
        if close || shown.should_close() {
            self.modal = None;
        }
    }

    fn toasts(&mut self, ctx: &Context) {
        let Some(toast) = &self.toast else { return };
        let c = Colors::of(ctx);
        let age = toast.since.elapsed().as_secs_f32();
        let life = if toast.bad { 6.0 } else { 3.0 };
        if age > life {
            self.toast = None;
            return;
        }
        let still = self.reduced_motion();
        let show = if still { 1.0 } else { (age / 0.18).min(1.0) * ((life - age) / 0.3).min(1.0) };
        let lift = 48.0 - (1.0 - show) * 10.0;
        egui::Area::new(Id::unique("toast"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -lift))
            .show(ctx, |ui| {
                ui.set_opacity(show);
                Frame::popup(ui.style()).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.set_max_width(460.0);
                    ui.horizontal(|ui| {
                        let (icon, ink) = if toast.bad { (glyph::WARNING, c.warn) } else { (glyph::CHECK, c.dim) };
                        ui.label(RichText::new(icon).font(theme::icon(14.0)).color(ink));
                        ui.label(&toast.text);
                    });
                });
            });
        let fading = age < 0.2 || life - age < 0.35;
        let wait = if fading { 0.016 } else { life - age - 0.3 };
        ctx.request_repaint_after(Duration::from_secs_f32(wait.max(0.016)));
    }

    fn drops(&mut self, ctx: &Context) {
        if os::dragging() {
            self.dragged = Some(Instant::now());
        }
        // An item let go of over this window did not come from elsewhere.
        if self.dragged.is_some_and(|d| d.elapsed() < Duration::from_millis(600)) {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(folder) = os::asked_folder() {
            if self.scan.is_none() {
                self.start(ctx, &folder);
            } else {
                background::launch(&[&folder]);
            }
        }
        let (hovering, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        if hovering {
            let c = Colors::of(ctx);
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            let r = ctx.content_rect();
            p.rect_filled(r, 0, c.canvas.gamma_multiply(0.85));
            p.rect_stroke(r.shrink(16.0), 14, Stroke::new(2.0, c.text), egui::StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, "Drop to scan this folder", theme::bold(22.0), c.text);
        }
        if let Some(path) = dropped.into_iter().next().map(|f| f.path().to_path_buf()) {
            let dir = if path.is_dir() { Some(path.as_path()) } else { path.parent() };
            if let Some(d) = dir {
                self.start(ctx, &d.to_string_lossy());
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.behind { [0.0; 4] } else { visuals.panel_fill.to_opaque().to_normalized_gamma_f32() }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.motion_checked.elapsed() > Duration::from_secs(2) {
            self.motion_checked = Instant::now();
            let now = os::prefers_reduced_motion();
            if now != self.reduced {
                self.reduced = now;
                self.apply_motion(&ctx);
            }
        }
        self.poll(&ctx);
        self.drops(&ctx);
        self.keys(&ctx);

        let c = Colors::of(&ctx);
        if self.unsaved && !ctx.input(|i| i.pointer.any_down()) {
            self.unsaved = false;
            self.settings.save();
        }
        // Windows shows plain grey behind a window that is not in use.
        let solid = self.behind && !ctx.input(|i| i.focused);
        c.paint_backdrop(ui.painter(), ctx.content_rect(), solid);
        let bar = Frame::new().fill(c.bar).inner_margin(Margin::symmetric(8, 0));
        Panel::top("top").exact_size(48.0).frame(bar).show(ui, |ui| self.top_bar(ui));
        let mut picked = None;
        if self.scan.is_some() {
            let foot = Frame::new().fill(c.bar).inner_margin(Margin::symmetric(12, 0));
            Panel::bottom("status").exact_size(30.0).frame(foot).show(ui, |ui| self.status_bar(ui));
            let open = ctx.animate_bool_with_time_and_easing(
                Id::unique("side"),
                self.settings.sidebar,
                if self.reduced_motion() { 0.0 } else { 0.2 },
                egui::emath::easing::cubic_out,
            );
            if open > 0.0 {
                let mut act = None;
                Panel::right("side")
                    .exact_size(SIDE_WIDTH * open)
                    .resizable(false)
                    .frame(Frame::new().fill(c.bar))
                    .show(ui, |ui| {
                        // Contents keep their full width and slide, not squeeze.
                        let r = ui.max_rect();
                        let inside = Rect::from_min_size(r.min, vec2(SIDE_WIDTH, r.height()));
                        ui.set_clip_rect(r);
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inside));
                        act = if self.tools.page == Page::Overview {
                            self.side_panel(&mut child)
                        } else {
                            self.tool_page(&mut child)
                        };
                    });
                if let Some(a) = act {
                    self.act(&ctx, a);
                }
            }
            egui::CentralPanel::default().frame(Frame::new().fill(c.ground)).show(ui, |ui| self.map_area(ui));
        } else {
            egui::CentralPanel::default().frame(Frame::new().fill(c.bar)).show(ui, |ui| {
                picked = home::show(ui, self.drives.as_deref(), &self.settings.recent);
            });
        }
        match picked {
            Some(Pick::Path(p)) => self.start(&ctx, &p),
            Some(Pick::Browse) => self.browse(&ctx),
            Some(Pick::Search) => {
                background::launch(&["--search"]);
            }
            None => {}
        }
        self.modals(&ctx);
        self.toasts(&ctx);
    }
}

#[cfg(windows)]
const START_WITH: &str = "Start with Windows, quietly beside the clock";
#[cfg(target_os = "macos")]
const START_WITH: &str = "Open at login, quietly in the menu bar";
#[cfg(windows)]
const PROPERTIES: &str = "Properties";
#[cfg(target_os = "macos")]
const PROPERTIES: &str = "Get Info";
#[cfg(windows)]
const ERASE_KEYS: &str = "Shift+Delete";
#[cfg(target_os = "macos")]
const ERASE_KEYS: &str = "Cmd+Option+Backspace";
#[cfg(windows)]
const DENIED: &str = "Windows did not allow reading this folder.";
#[cfg(target_os = "macos")]
const DENIED: &str = "macOS did not allow reading this folder.";
#[cfg(windows)]
const ON_COMPUTER: &str = "On this PC";
#[cfg(target_os = "macos")]
const ON_COMPUTER: &str = "On this Mac";

#[cfg(windows)]
const SHORTCUTS: &[(&str, &str)] = &[
    ("Arrow keys", "Move between blocks"),
    ("Enter", "Zoom into the selected folder"),
    ("Backspace, Alt+Up", "Up one folder"),
    ("Alt+Left, Alt+Right", "Back and forward"),
    ("Home", "Back to the scanned folder"),
    ("Ctrl+F or /", "Search or filter"),
    ("Esc", "Clear the search, stop the scan, or deselect"),
    ("M", "Switch between space on disk and file size"),
    ("Ctrl+Enter", "Open the selected item"),
    ("Ctrl+E", "Show it in Explorer"),
    ("Ctrl+C", "Copy its path"),
    ("Delete", "Move it to the Recycle Bin, after asking"),
    ("Shift+Delete", "Delete it permanently, after asking"),
    ("+ and -", "Show more or fewer levels of subfolders"),
    ("F5", "Scan again"),
    ("Ctrl+B", "Show or hide the side panel"),
    ("Ctrl+O", "Choose a folder"),
    ("Ctrl+S", "Save as spreadsheet"),
    ("F1", "This list"),
];
#[cfg(target_os = "macos")]
const SHORTCUTS: &[(&str, &str)] = &[
    ("Arrow keys", "Move between blocks"),
    ("Enter", "Zoom into the selected folder"),
    ("Backspace, Cmd+Up", "Up one folder"),
    ("Cmd+[, Cmd+]", "Back and forward"),
    ("Home, Fn+Left", "Back to the scanned folder"),
    ("Cmd+F or /", "Search or filter"),
    ("Esc", "Clear the search, stop the scan, or deselect"),
    ("M", "Switch between space on disk and file size"),
    ("Cmd+Enter", "Open the selected item"),
    ("Cmd+E", "Show it in Finder"),
    ("Cmd+C", "Copy its path"),
    ("Cmd+Backspace", "Move it to the Trash, after asking"),
    ("Cmd+Option+Backspace", "Delete it permanently, after asking"),
    ("+ and -", "Show more or fewer levels of subfolders"),
    ("Cmd+R", "Scan again"),
    ("Cmd+B", "Show or hide the side panel"),
    ("Cmd+O", "Choose a folder"),
    ("Cmd+S", "Save as spreadsheet"),
    ("Cmd+/", "This list"),
];

/// What an item is, including anything unusual about it.
fn kind_text(t: &Tree, id: NodeId) -> String {
    let n = t.node(id);
    let mut s = if n.has(flag::LINK) {
        "Link to another place, not counted".to_owned()
    } else if n.is_dir() {
        format!("Folder with {}", format::plural(n.files as u64, "file", "files"))
    } else if n.ext == 0 {
        n.cat.label().to_owned()
    } else {
        format!("{} (.{})", n.cat.label(), t.ext_name(n.ext))
    };
    for (f, text) in [
        (flag::ONLINE, "online only"),
        (flag::HARDLINK, "hard link, counted elsewhere"),
        (flag::DENIED, "no permission to read"),
        (flag::ERROR, "could not be read fully"),
        (flag::HIDDEN, "hidden"),
    ] {
        if n.has(f) {
            s += ", ";
            s += text;
        }
    }
    s
}

fn item_menu(ui: &mut Ui, t: &Tree, n: NodeId, done: bool) -> Option<Act> {
    let node = t.node(n);
    let mut act = None;
    if node.is_dir() && menu_item(ui, glyph::ZOOM, "Zoom in", "Enter", node.count > 0) {
        act = Some(Act::Go(n));
    }
    if menu_item(ui, glyph::OPEN, "Open", &format!("{MOD}+Enter"), !node.has(flag::ONLINE)) {
        act = Some(Act::Open(n));
    }
    if menu_item(ui, glyph::FOLDER_OPEN, &format!("Show in {FILES}"), &format!("{MOD}+E"), true) {
        act = Some(Act::Reveal(n));
    }
    if menu_item(ui, glyph::COPY, "Copy path", &format!("{MOD}+C"), true) {
        act = Some(Act::Copy(n));
    }
    if menu_item(ui, glyph::COPY, "Copy name", "", true) {
        act = Some(Act::CopyName(n));
    }
    ui.separator();
    let inside = node.is_dir() && node.count > 0;
    if inside && n != ROOT && menu_item(ui, glyph::SEARCH, "Scan only this folder", "", true) {
        act = Some(Act::Scan(n));
    }
    if inside && menu_item(ui, glyph::BROOM, "Find duplicates in here", "", done) {
        act = Some(Act::Duplicates(n));
    }
    if !node.is_dir() && node.ext != 0 {
        let ext = t.ext_name(node.ext);
        if menu_item(ui, glyph::FILTER, &format!("Show only .{ext} files"), "", true) {
            act = Some(Act::Query(format!(".{ext}")));
        }
    }
    if menu_item(ui, glyph::TERMINAL, "Open a terminal here", "", true) {
        act = Some(Act::Terminal(n));
    }
    if menu_item(ui, glyph::INFO, PROPERTIES, "", true) {
        act = Some(Act::Properties(n));
    }
    ui.separator();
    if menu_item(ui, glyph::DELETE, &format!("Move to {BIN}"), DELETE_KEYS, n != ROOT) {
        act = Some(Act::Delete(n));
    }
    if menu_item(ui, glyph::CLOSE, "Delete permanently", ERASE_KEYS, n != ROOT) {
        act = Some(Act::Erase(n));
    }
    act
}

/// The folders down to `n`, cut from the left if there is no room for all.
fn trail(ui: &mut Ui, t: &Tree, root: &str, n: NodeId, room: f32) {
    let c = Colors::of(ui.ctx());
    let chain = t.chain(n);
    let mut job = egui::text::LayoutJob::default();
    let small = |color| egui::TextFormat::simple(theme::regular(12.0), color);
    let wide = |text: &str| ui.painter().layout_no_wrap(text.to_owned(), theme::regular(12.0), c.text).size().x;
    let gap = wide("  \u{203A}  ");
    let mut left = room;
    let mut from = chain.len();
    let label = |n: NodeId| if n == ROOT { os::root_label(root) } else { t.name(n).to_owned() };
    while from > 0 {
        let w = wide(&label(chain[from - 1])) + gap;
        if w > left && from < chain.len() {
            break;
        }
        left -= w;
        from -= 1;
    }
    if from > 0 {
        job.append("\u{2026}  \u{203A}  ", 0.0, small(c.dim));
    }
    for (i, &n) in chain.iter().enumerate().skip(from) {
        let last = i + 1 == chain.len();
        job.append(&label(n), 0.0, small(if last { c.text } else { c.dim }));
        if !last {
            job.append("  \u{203A}  ", 0.0, small(c.dim));
        }
    }
    ui.add(egui::Label::new(job).truncate().selectable(false));
}

/// The combination that was just pressed; Some(None) if the person gave up.
fn pressed(ctx: &Context) -> Option<Option<String>> {
    use sauravscope::shortcut::Shortcut;
    ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            egui::Event::Key { key: Key::Escape, pressed: true, .. } => Some(None),
            egui::Event::Key { key, pressed: true, modifiers: m, .. } => {
                let mut text = String::new();
                let cmd = cfg!(target_os = "macos") && m.mac_cmd;
                for (on, name) in [(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+"), (cmd, "Cmd+")] {
                    if on {
                        text += name;
                    }
                }
                Shortcut::parse(&(text + key.name())).map(|s| Some(s.to_string()))
            }
            _ => None,
        });
        if found.is_some() {
            i.events.clear();
        }
        found
    })
}

fn is_age(token: &str) -> bool {
    token.starts_with("older:") || token.starts_with("newer:")
}

/// A small map in the look it stands for.
fn skin_card(ui: &mut Ui, s: &Settings, skin: Skin) -> bool {
    let c = Colors::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(99.0, 76.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, s.skin == skin, skin.label()));
    if !ui.is_rect_visible(rect) {
        return r.clicked();
    }
    let look = Colors::new(&theme::Choice { skin, ..s.choice(false) }, c.dark);
    let face = Rect::from_min_size(rect.min, vec2(rect.width(), 54.0));
    let p = ui.painter().with_clip_rect(face.intersect(ui.clip_rect()));
    p.rect_filled(face, 6, look.canvas);
    look.paint_backdrop(&p, face.shrink(1.0), true);
    p.rect_filled(face, 6, look.ground);
    let inside = face.shrink(5.0);
    p.rect_filled(inside, 3, look.folder(0));
    let at = |x: f32, y: f32, w: f32, h: f32| {
        let i = inside.shrink(2.0);
        Rect::from_min_size(i.min + vec2(x * i.width(), y * i.height()), vec2(w * i.width(), h * i.height()))
            .shrink(1.0)
    };
    for (spot, cat) in [
        (at(0.0, 0.0, 0.46, 1.0), Category::Video),
        (at(0.46, 0.0, 0.30, 0.56), Category::Archive),
        (at(0.76, 0.0, 0.24, 0.56), Category::Image),
        (at(0.46, 0.56, 0.22, 0.44), Category::App),
        (at(0.68, 0.56, 0.32, 0.44), Category::Document),
    ] {
        look.paint_block(&p, spot, 2.0, Paint::Type(cat), 1.0, false, false);
    }
    let on = s.skin == skin;
    let edge = if on { Stroke::new(2.0, c.text) } else { Stroke::new(1.0, if r.hovered() { c.dim } else { c.line }) };
    ui.painter().rect_stroke(face, 6, edge, egui::StrokeKind::Inside);
    let font = if on { theme::bold(11.5) } else { theme::regular(11.5) };
    let ink = if on { c.text } else { c.dim };
    ui.painter().text(rect.center_bottom() - vec2(0.0, 2.0), Align2::CENTER_BOTTOM, skin.label(), font, ink);
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 7, Stroke::new(1.0, c.dim), egui::StrokeKind::Inside);
    }
    r.clicked()
}

fn swatch(ui: &mut Ui, name: &str, color: egui::Color32, on: bool) -> bool {
    let c = Colors::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let p = ui.painter();
    p.circle(rect.center(), 10.0, color, Stroke::new(1.0, c.dim));
    if color.a() == 0 {
        p.line_segment([rect.center() + vec2(-7.0, 7.0), rect.center() + vec2(7.0, -7.0)], Stroke::new(1.5, c.dim));
    }
    if on || r.hovered() || r.has_focus() {
        p.circle_stroke(rect.center(), 13.0, Stroke::new(if on { 2.0 } else { 1.0 }, c.text));
    }
    r.on_hover_text(name).clicked()
}

fn chip(ui: &mut Ui, label: &str, on: bool) -> bool {
    let c = Colors::of(ui.ctx());
    let (fill, ink) = if on { (c.text, c.panel) } else { (c.raised, c.text) };
    let b = egui::Button::new(RichText::new(label).size(12.0).color(ink))
        .fill(fill)
        .corner_radius(12)
        .min_size(vec2(0.0, 24.0));
    // Menus strip buttons down to bare text; a chip keeps its shape.
    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
    ui.add(b.frame_when_inactive(true).wrap_mode(egui::TextWrapMode::Extend)).clicked()
}

fn pick<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(&str, T)]) -> bool {
    let mut changed = false;
    for (label, v) in options {
        if chip(ui, label, value == v) && *value != *v {
            *value = *v;
            changed = true;
        }
    }
    changed
}

fn type_row(
    ui: &mut Ui,
    width: f32,
    color: egui::Color32,
    label: &str,
    bytes: u64,
    total: u64,
    on: bool,
) -> egui::Response {
    let c = Colors::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(width, 27.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    if on || r.hovered() || r.has_focus() {
        p.rect_filled(rect.expand2(vec2(8.0, 0.0)), 6, c.raised);
    }
    let y = rect.center().y;
    p.rect_filled(Rect::from_center_size(pos2(rect.left() + 5.0, y), vec2(10.0, 10.0)), 3, color);
    p.text(pos2(rect.left() + 19.0, y), Align2::LEFT_CENTER, label, theme::regular(13.0), c.text);
    p.text(pos2(rect.right(), y), Align2::RIGHT_CENTER, format::percent(bytes, total), theme::regular(12.0), c.dim);
    p.text(pos2(rect.right() - 46.0, y), Align2::RIGHT_CENTER, format::bytes(bytes), theme::regular(13.0), c.text);
    r
}

fn file_row(
    ui: &mut Ui,
    width: f32,
    t: &Tree,
    n: NodeId,
    metric: Metric,
    color: egui::Color32,
    selected: bool,
) -> egui::Response {
    let c = Colors::of(ui.ctx());
    let node = t.node(n);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return r;
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.name(n)));
    let p = ui.painter();
    if selected || r.hovered() || r.has_focus() {
        p.rect_filled(rect.expand2(vec2(8.0, 0.0)), 6, if selected { c.raised_hover } else { c.raised });
    }
    p.rect_filled(Rect::from_center_size(pos2(rect.left() + 5.0, rect.top() + 13.0), vec2(10.0, 10.0)), 3, color);
    let size: Arc<egui::Galley> = p.layout_no_wrap(format::bytes(node.bytes(metric)), theme::regular(13.0), c.text);
    let room = width - 19.0 - size.size().x - 10.0;
    p.galley(pos2(rect.right() - size.size().x, rect.top() + 4.0), size, c.text);
    let name = elided(p, t.name(n), theme::regular(13.0), c.text, room);
    p.galley(pos2(rect.left() + 19.0, rect.top() + 4.0), name, c.text);
    let folder = elided(p, &t.path(node.parent), theme::regular(11.0), c.dim, width - 19.0);
    p.galley(pos2(rect.left() + 19.0, rect.top() + 21.0), folder, c.dim);
    r
}
