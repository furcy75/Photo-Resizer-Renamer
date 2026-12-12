#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use photo_resizer_renamer::config::StoragePaths;
use photo_resizer_renamer::ui::PhotoResizerApp;

const APP_ICON_PNG: &[u8] = include_bytes!("../packaging/linux/photo-resizer-renamer.png");

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let storage = StoragePaths::detect();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Photo Resizer & Renamer")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([860.0, 560.0])
        .with_drag_and_drop(true);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Photo Resizer & Renamer",
        native_options,
        Box::new(move |cc| Ok(Box::new(PhotoResizerApp::new(cc, storage)))),
    )
}
