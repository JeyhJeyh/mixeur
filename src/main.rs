#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bruit;
mod calibration;
mod config;
mod courbe;
mod debruit;
mod driver;
mod dsp;
mod eq;
mod interface;
mod moteur;
mod pont;
mod son;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([980.0, 800.0])
            .with_min_inner_size([980.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Mixeur",
        options,
        Box::new(|cc| Ok(Box::new(interface::Interface::new(&cc.egui_ctx)))),
    )
}
