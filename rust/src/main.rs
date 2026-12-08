
mod about;
mod audio;
mod config;
mod dump;
mod engine;
mod icon;
mod images;
mod plan;
mod previews;
mod settings;
mod tables;
mod tool;
mod ui;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use eframe::egui;

pub const APP_VERSION: &str = env!("APP_VERSION");

fn main() {
    engine::cloexec_inherited();
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--full-dump") {
        std::process::exit(dump::full_dump_main(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--write-icon") {
        let Some(target) = args.get(i + 1) else {
            eprintln!("--write-icon needs a file name");
            std::process::exit(2);
        };
        let accent = ui::theme::icon_accent(&settings::Settings::load().accent);
        match icon::write_png(std::path::Path::new(target), 256, accent) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--version") {
        println!("{} {APP_VERSION}", config::APP_NAME);
        return;
    }
    let saved = settings::Settings::load();
    let accent = ui::theme::icon_accent(&saved.accent);
    let size = saved.window_size.unwrap_or([1500.0, 900.0]);
    let viewport = egui::ViewportBuilder::default()
        .with_title(config::APP_NAME)
        .with_app_id(config::APP_ID)
        .with_inner_size([size[0].max(800.0), size[1].max(560.0)])
        .with_min_inner_size([800.0, 520.0])
        .with_icon(Arc::new(egui::IconData { rgba: icon::draw(128, accent), width: 128, height: 128 }));
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let _ = eframe::run_native(config::APP_NAME, options, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))));
}
