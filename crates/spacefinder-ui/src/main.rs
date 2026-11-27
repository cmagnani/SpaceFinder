mod app;
mod config;
mod theme;

use app::SpaceFinderApp;
use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let initial_path = std::env::args().nth(1).map(PathBuf::from);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SpaceFinder — Disk Space Analyzer")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };

    eframe::run_native(
        "SpaceFinder",
        native_options,
        Box::new(move |cc| Ok(Box::new(SpaceFinderApp::new(cc, initial_path)))),
    )
}
