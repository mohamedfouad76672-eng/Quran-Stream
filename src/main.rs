#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod ayah_map;
mod app;
mod audio;
mod cache;
mod data;
mod media_controls;
mod mushaf_data;
mod net;
mod quran_svg;
mod reciter_photos;
mod sync;
mod tajweed;
mod ui;
mod updater;

use std::sync::Arc;

use eframe::egui;

fn main() -> eframe::Result {
    let icon = egui::IconData {
        rgba: include_bytes!("../assets/icon_256.rgba").to_vec(),
        width: 256,
        height: 256,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([680.0, 520.0])
            .with_resizable(true)
            .with_decorations(false)
            .with_title(app::APP_NAME)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
