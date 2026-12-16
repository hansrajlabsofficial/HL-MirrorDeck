#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod app;
mod config;
mod discord;
mod keymapper;
mod qr_pair;
mod runtime;
mod scrcpy;
mod tray;
mod uninstaller;

use app::MirrorDeckApp;
use egui::IconData;

fn load_window_icon() -> Option<IconData> {
    let bytes = include_bytes!("../assets/logo.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let start_uninstall = std::env::args().any(|a| a == "--uninstall");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("HL-MirrorDeck")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([920.0, 620.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "HL-MirrorDeck",
        options,
        Box::new(move |cc| Ok(Box::new(MirrorDeckApp::new(cc, start_uninstall)))),
    )
}
