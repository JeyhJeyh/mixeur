#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bruit;
mod bureau;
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
    if bureau::deja_ouvert() {
        return Ok(());
    }
    let reduit = std::env::args().any(|a| a == bureau::REDUIT);
    let mut fenetre = eframe::egui::ViewportBuilder::default()
        .with_inner_size([980.0, 800.0])
        .with_min_inner_size([980.0, 580.0]);
    if let Ok(icone) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icone.png")) {
        fenetre = fenetre.with_icon(icone);
    }
    let options = eframe::NativeOptions {
        viewport: fenetre,
        ..Default::default()
    };
    eframe::run_native(
        "Mixeur",
        options,
        Box::new(move |cc| Ok(Box::new(interface::Interface::new(&cc.egui_ctx, reduit)))),
    )
}
