#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod abr;
mod animatic;
mod audio;
mod demo;
mod demo_animatic;
mod pdf;
mod demo_sm;
mod demo_sm_fotos;
mod media;
mod look;
mod brush;
mod capture;
mod model;
mod paper;
mod presets;
mod raster;
mod vector;
mod render;
mod stopmotion;
mod tcdraw;
mod space3d;
mod tracks;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    app::install_panic_hook();
    let mut screenshot: Option<PathBuf> = None;
    let mut open: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            screenshot = args.next().map(PathBuf::from);
        } else if !a.starts_with("--") {
            open = Some(PathBuf::from(a));
        }
    }

    // Para capturas: LEONTOON_VENTANA=ancho,alto fija el tamaño de la ventana (por ejemplo, el mínimo).
    let asked = std::env::var("LEONTOON_VENTANA").ok().and_then(|v| v.split_once(',').and_then(|(w, h)| Some([w.trim().parse().ok()?, h.trim().parse().ok()?])));
    let size: [f32; 2] = asked.filter(|_| screenshot.is_some()).unwrap_or([1440.0, 900.0]);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("LeonToon — Estudio de animación 2D")
            .with_inner_size(size)
            .with_min_inner_size([960.0, 620.0])
            // Icono de la ventana y de la barra de tareas (kit de UI del prototipo, opción A).
            .with_icon(eframe::egui::IconData { rgba: include_bytes!("../assets/icon_256.rgba").to_vec(), width: 256, height: 256 }),
        ..Default::default()
    };
    eframe::run_native(
        "LeonToon",
        options,
        Box::new(move |cc| Ok(Box::new(app::LeonApp::new(cc, screenshot, open)))),
    )
}
