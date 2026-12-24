//! “Check for updates”: looks, tells what is new, and installs it.

use super::*;
use sauravscope::update::{self, Kind, Release};
use std::process::Command;

#[derive(Default)]
pub(super) enum Update {
    #[default]
    Idle,
    Looking,
    Newest,
    Found(Release),
    Loading(Release),
    Failed(String),
}

pub(super) enum Step {
    Looked(Result<Release, String>),
    Installed(Result<Command, String>),
}

/// This version. A test run may pretend to be another one.
fn version() -> String {
    let pretend = if cfg!(feature = "tour") { std::env::var("TOUR_VERSION").ok() } else { None };
    pretend.unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
}

impl App {
    pub(super) fn look_for_update(&mut self, ctx: &Context) {
        self.modal = Some(Modal::Update);
        if matches!(self.update, Update::Looking | Update::Loading(_)) {
            return;
        }
        self.update = Update::Looking;
        self.update_step(ctx, || Step::Looked(update::latest(Kind::current())));
    }

    fn update_step(&self, ctx: &Context, work: impl FnOnce() -> Step + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Update(work()));
            ctx.request_repaint();
        });
    }

    pub(super) fn update_answer(&mut self, ctx: &Context, step: Step) {
        self.update = match step {
            Step::Looked(Ok(r)) if update::is_newer(&r.version, &version()) => Update::Found(r),
            Step::Looked(Ok(_)) => Update::Newest,
            Step::Looked(Err(e)) | Step::Installed(Err(e)) => Update::Failed(e),
            Step::Installed(Ok(mut start)) => {
                self.settings.save();
                if cfg!(feature = "tour") || start.spawn().is_ok() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    Update::Newest
                } else {
                    Update::Failed("The new version could not be started.".into())
                }
            }
        };
    }

    /// Contents of the dialog. True once it should close.
    pub(super) fn update_dialog(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        let c = Colors::of(&ctx);
        ui.set_width(460.0);
        let title = |ui: &mut Ui, text: String| {
            ui.label(RichText::new(text).font(theme::bold(18.0)));
            ui.add_space(6.0);
        };
        let mut close = false;
        let mut start = None;
        match &self.update {
            Update::Idle | Update::Looking => {
                title(ui, "Looking for a new version".into());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Asking GitHub").color(c.dim));
                });
            }
            Update::Newest => {
                title(ui, "You have the newest version".into());
                ui.label(RichText::new(format!("SauravScope {}", version())).color(c.dim));
            }
            Update::Failed(e) => {
                title(ui, "The update did not work".into());
                ui.label(e);
                ui.label(RichText::new("You can also download it yourself from the project's page.").color(c.dim));
            }
            Update::Found(r) => {
                title(ui, format!("SauravScope {} is available", r.version));
                ui.label(RichText::new(format!("You have {}.", version())).color(c.dim));
                ui.add_space(6.0);
                notes(ui, &r.notes);
                ui.add_space(6.0);
                let text = match &r.asset {
                    Some(a) => format!("{} to download. The app starts again by itself.", format::bytes(a.size)),
                    None => "The download for this system is not ready yet. Try again later.".into(),
                };
                ui.label(RichText::new(text).size(12.0).color(c.dim));
            }
            Update::Loading(r) => {
                title(ui, format!("Updating to {}", r.version));
                let a = r.asset.as_ref();
                let size = a.map_or(1, |a| a.size);
                let got =
                    a.and_then(update::download_path).and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len());
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                let share = (got as f32 / size as f32).min(1.0);
                widgets::stacked_bar(ui.painter(), rect, &[(share, c.category(Category::Video))], c.raised_hover);
                let text = if got >= size {
                    "Installing".into()
                } else {
                    format!("{} of {}", format::bytes(got), format::bytes(size))
                };
                ui.label(RichText::new(text).color(c.dim));
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &self.update {
            Update::Found(r) if r.asset.is_some() => {
                if widgets::primary_button(ui, "Update now").clicked() {
                    start = Some(r.clone());
                }
                close = widgets::plain_button(ui, "Not now").clicked();
            }
            Update::Failed(_) => {
                close = widgets::plain_button(ui, "Close").clicked();
                if widgets::plain_button(ui, "Open the page").clicked() {
                    os::open_page(update::PAGE);
                }
            }
            Update::Loading(_) => {}
            _ => close = widgets::plain_button(ui, "Close").clicked(),
        });
        if let Some(r) = start {
            let asset = r.asset.clone();
            self.update = Update::Loading(r);
            self.update_step(&ctx, move || {
                let kind = Kind::current();
                let done = asset.ok_or_else(String::new).and_then(|a| update::download(&a)).and_then(|file| {
                    // The copy beside the clock would hold on to the old file.
                    if !cfg!(feature = "tour") {
                        background::stop();
                    }
                    update::install(kind, &file)
                });
                Step::Installed(done)
            });
        }
        close
    }
}

/// Release notes: headings, bullets and bold are shown, other marks stay as text.
fn notes(ui: &mut Ui, text: &str) {
    let c = Colors::of(ui.ctx());
    Frame::new().fill(c.raised).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let head = line.trim_start_matches('#');
                if head.len() < line.len() {
                    ui.label(RichText::new(head.trim()).font(theme::bold(13.5)));
                    continue;
                }
                let bullet = line.trim_start().strip_prefix("- ").or(line.trim_start().strip_prefix("* "));
                let mut job = egui::text::LayoutJob::default();
                for (i, part) in bullet.unwrap_or(line).split("**").enumerate() {
                    let font = if i % 2 == 1 { theme::bold(13.0) } else { theme::regular(13.0) };
                    job.append(part, 0.0, egui::TextFormat::simple(font, c.text));
                }
                ui.horizontal_top(|ui| {
                    if bullet.is_some() {
                        ui.label(RichText::new("\u{2022}").color(c.dim));
                    }
                    ui.add(egui::Label::new(job).wrap());
                });
            }
        });
    });
}
