#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod home;
mod map;
mod settings;
mod theme;
#[cfg(feature = "tour")]
mod tour;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    // `sauravscope <folder>` starts scanning straight away.
    let start = std::env::args_os().nth(1).map(|a| a.to_string_lossy().into_owned());
    #[cfg(target_os = "macos")]
    let icon = include_bytes!("../assets/icon-mac.png");
    #[cfg(not(target_os = "macos"))]
    let icon = include_bytes!("../assets/icon.png");
    let icon = eframe::icon_data::from_png_bytes(icon).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SauravScope")
            .with_app_id("SauravScope")
            .with_icon(icon)
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    #[cfg(feature = "tour")]
    let options = tour::off_screen(options);
    eframe::run_native(
        "SauravScope",
        options,
        Box::new(|cc| {
            let app = app::App::new(cc, start);
            #[cfg(feature = "tour")]
            let app = tour::Tour::new(app);
            Ok(Box::new(app))
        }),
    )
}
