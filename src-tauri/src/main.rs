#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod tray;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

// Fase 0: medidor de fps, só em build de debug e com OBLYVIUM_FPS=1 no ambiente.
const FPS_PROBE: &str = include_str!("fps-probe.js");

/// Pasta do config.json. Até a Fase 7 o launcher em Tauri não usa a pasta da 5.x ("Oblyvium Launcher").
fn launcher_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OBLYVIUM_CONFIG_DIR") {
        return dir.into();
    }
    dirs::config_dir().expect("pasta de configuração do sistema").join("Oblyvium Launcher Tauri")
}

fn main() {
    tauri::Builder::default()
        // Primeiro plugin: a segunda cópia só traz a janela da primeira para a frente.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| tray::show_launcher(app)))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Até a Fase 7 o launcher em Tauri não é o launcher do jogador e não pode levar a config da 5.x.
            let loaded = launcher_core::config::load(&launcher_dir(), &launcher_core::config::sys_root(), false)?;
            app.manage(commands::AppState { config: Mutex::new(loaded.config), first_launch: loaded.first_launch });

            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Oblyvium Launcher")
                .inner_size(1100.0, 700.0)
                .min_inner_size(1100.0, 700.0)
                .decorations(false)
                .background_color(tauri::window::Color(6, 5, 9, 255));
            if cfg!(debug_assertions) && std::env::var_os("OBLYVIUM_FPS").is_some() {
                window = window.initialization_script(FPS_PROBE);
            }
            window.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::boot_snapshot,
            commands::set_launcher_setting,
            commands::set_game_setting,
            commands::set_language,
            commands::set_maximized,
            commands::open_data_folder,
            tray::hide_to_tray,
            tray::show_launcher_window,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao abrir o launcher");
}
