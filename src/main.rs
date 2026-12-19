// Release builds are GUI apps: no console window flashes up behind the window.
#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod file_operations;
mod filesystem;
mod navigation;
mod preview;
mod settings;
mod storage;
mod tabs;
mod ui;

use settings::Settings;

fn main() -> eframe::Result {
    let settings = Settings::load();
    let [width, height] = settings.window_size;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rust Explorer")
            .with_inner_size([width, height])
            .with_min_inner_size([760.0, 480.0]),
        // No depth/stencil/multisampling: a 2D UI doesn't need them, and it saves GPU memory.
        depth_buffer: 0,
        stencil_buffer: 0,
        multisampling: 0,
        ..Default::default()
    };

    eframe::run_native(
        "Rust Explorer",
        options,
        Box::new(move |cc| Ok(Box::new(app::RustExplorerApp::new(cc, settings)))),
    )
}
