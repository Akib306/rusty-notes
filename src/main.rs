#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod code;
mod editor;
mod images;
#[cfg(target_os = "macos")]
mod macos;
mod markdown;
mod math;
mod preview;
mod session;
mod theme;
mod ui;
mod vault;
mod workspace;

use eframe::{NativeOptions, egui};

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(Into::into);
    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("rusty-notes")
            .with_title("Rusty Notes")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-128.png"))
                    .expect("bundled app icon"),
            )
            .with_inner_size([1120.0, 770.0])
            .with_min_inner_size([700.0, 490.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Rusty Notes",
        options,
        Box::new(move |cc| {
            ui::configure(&cc.egui_ctx);
            cc.egui_ctx.set_theme(session::appearance());
            Ok(Box::new(app::App::new(session::start(path))))
        }),
    )
}
