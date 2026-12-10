#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{WebviewUrl, WebviewWindowBuilder};

// Fase 0: medidor de fps, só em build de debug e com OBLYVIUM_FPS=1 no ambiente.
const FPS_PROBE: &str = include_str!("fps-probe.js");

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Oblyvium Launcher")
                .inner_size(1100.0, 700.0)
                .min_inner_size(1100.0, 700.0);
            if cfg!(debug_assertions) && std::env::var_os("OBLYVIUM_FPS").is_some() {
                window = window.initialization_script(FPS_PROBE);
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erro ao abrir o launcher");
}
