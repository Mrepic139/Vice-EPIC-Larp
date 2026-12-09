//! LarpCity V2's launcher (`LarpCity.exe`): one window to pick the game
//! folder, see the card and its recommended console, choose graphics,
//! frame rate and controls, run fixes, and start `bin\larp.exe` with all of
//! it, its output kept in `logs\` and zipped for a report when a run ends
//! badly.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Off Windows only the settings and launch logic build, for their tests.
#![cfg_attr(not(windows), allow(dead_code, unused_mut, unused_imports))]

mod config;
mod gpu;
mod run;
#[cfg(any(windows, feature = "preview"))]
mod ui;

#[cfg(any(windows, feature = "preview"))]
fn main() -> eframe::Result {
    use eframe::egui;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let paths = config::Layout::find(&exe_dir, std::path::Path::is_file);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LarpCity V2")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([920.0, 620.0])
            .with_icon(std::sync::Arc::new(ui::icon())),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "LarpCity V2",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, paths)))),
    )
}

#[cfg(not(any(windows, feature = "preview")))]
fn main() {
    eprintln!("The LarpCity launcher runs on Windows; on Linux, start larp through linux/run.sh.");
}
