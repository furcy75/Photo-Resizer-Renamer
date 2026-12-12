#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use photo_resizer_renamer::config::StoragePaths;
use photo_resizer_renamer::ui::PhotoResizerApp;

fn main() -> eframe::Result<()> {
    let storage = StoragePaths::detect();
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Photo Resizer & Renamer")
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([840.0, 540.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Photo Resizer & Renamer",
        native_options,
        Box::new(move |cc| Ok(Box::new(PhotoResizerApp::new(cc, storage)))),
    )
}
