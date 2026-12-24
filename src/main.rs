#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod background;
mod finder;
mod home;
mod map;
mod pictures;
mod settings;
mod theme;
#[cfg(feature = "tour")]
mod tour;
mod widgets;

use eframe::egui;

/// What to do, from the command line.
enum Start {
    Home,
    Scan(String),
    /// Scan a drive and show what changed on it.
    Changes(String),
    Search(String),
}

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
    // Explorer passes `C:\` in quotes, which reads as `C:"`.
    let folder = |a: String| if a.ends_with('"') { a.replace('"', "\\") } else { a };
    let start = match args.next().as_deref() {
        None => Start::Home,
        Some("--background") => {
            background::run();
            return Ok(());
        }
        Some("--stop") => {
            background::stop();
            return Ok(());
        }
        // Used by the uninstaller.
        Some("--forget") => {
            background::stop();
            sauravscope::os::forget_integration();
            return Ok(());
        }
        Some("--search") => {
            // Pressing the shortcut again puts the open search away.
            #[cfg(target_os = "macos")]
            if sauravscope::os::end("search.lock") {
                return Ok(());
            }
            Start::Search(args.next().unwrap_or_default())
        }
        Some("--changes") => args.next().map_or(Start::Home, |a| Start::Changes(folder(a))),
        Some(path) => Start::Scan(folder(path.to_owned())),
    };
    #[cfg(target_os = "macos")]
    let icon = include_bytes!("../assets/icon-mac.png");
    #[cfg(not(target_os = "macos"))]
    let icon = include_bytes!("../assets/icon.png");
    let icon = eframe::icon_data::from_png_bytes(icon).unwrap_or_default();
    let window = egui::ViewportBuilder::default()
        .with_app_id("SauravScope")
        .with_icon(icon)
        // Glass looks need it; others paint every point.
        .with_transparent(true);
    let viewport = if let Start::Search(_) = start {
        window
            .with_title(finder::TITLE)
            .with_inner_size(finder::SIZE)
            .with_resizable(false)
            .with_decorations(false)
            .with_taskbar(false)
            .with_always_on_top()
    } else {
        window.with_title("SauravScope").with_inner_size([1240.0, 800.0]).with_min_inner_size([720.0, 480.0])
    };
    let options = eframe::NativeOptions { centered: matches!(start, Start::Search(_)), viewport, ..Default::default() };
    #[cfg(feature = "tour")]
    let options = tour::off_screen(options);
    eframe::run_native(
        "SauravScope",
        options,
        Box::new(|cc| {
            let app: Box<dyn eframe::App> = match start {
                Start::Search(q) => Box::new(finder::Finder::new(cc, q)),
                Start::Home => Box::new(app::App::new(cc, None, false)),
                Start::Scan(p) => Box::new(app::App::new(cc, Some(p), false)),
                Start::Changes(p) => Box::new(app::App::new(cc, Some(p), true)),
            };
            #[cfg(feature = "tour")]
            let app: Box<dyn eframe::App> = Box::new(tour::Tour::new(app));
            Ok(app)
        }),
    )
}
