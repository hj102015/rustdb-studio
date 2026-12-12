#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod db;
mod model;
mod storage;
mod ui;

fn main() -> Result<(), cpui::Error> {
    let mut options = cpui::Options::new("RustDB Studio")
        .size(1280, 800)
        .min_size(900, 560)
        .locale(cpui::Locale::zh_cn());
    if let Ok(icon) = cpui::Bitmap::from_png(include_bytes!("../assets/icons/128x128.png")) {
        options = options.icon(icon);
    }
    cpui::run(options, app::Studio::new())
}
