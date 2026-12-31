pub mod api;
pub mod app;
pub mod audio;
pub mod ayah_map;
pub mod cache;
pub mod data;
pub mod media_controls;
pub mod mushaf_data;
pub mod net;
pub mod quran_svg;
pub mod reciter_photos;
pub mod sync;
pub mod tajweed;
pub mod ui;
pub mod updater;

use eframe::egui;
use std::sync::Arc;

/// Desktop launcher called by `src/main.rs` (unchanged Windows look & behavior).
#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> eframe::Result {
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

/// Android entry point — launches the EXACT same egui UI as Windows.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: eframe::winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("QuranStream"),
    );

    if let Some(data_path) = android_app.internal_data_path() {
        cache::set_android_data_dir(data_path.join("QuranStream"));
    }

    let options = eframe::NativeOptions {
        android_app: Some(android_app),
        ..Default::default()
    };

    let _ = eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    );
}
