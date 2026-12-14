#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod db;
mod logging;
mod model;
mod storage;
mod ui;

fn main() -> Result<(), cpui::Error> {
    // 依赖树里同时启用了 ring 与 aws-lc-rs，先固定默认加密后端，
    // 否则 MySQL / SQL Server 的 TLS 在运行时无法自动选择 provider。
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    // 设置里打开调试日志后，后台线程 panic 也会写进日志。
    logging::install_panic_hook();
    let mut options = cpui::Options::new("RustDB Studio")
        .size(1280, 800)
        .min_size(900, 560)
        // 自绘标题栏：窗口按钮与菜单栏合并，省掉系统标题栏。
        .decorations(false)
        .locale(cpui::Locale::zh_cn());
    if let Ok(icon) = cpui::Bitmap::from_png(include_bytes!("../assets/icons/128x128.png")) {
        options = options.icon(icon);
    }
    cpui::run(options, app::Studio::new())
}
