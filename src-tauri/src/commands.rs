use launcher_core::config::settings::{GameSettings, LauncherSettings};
use launcher_core::config::{ram, Config};
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub config: Mutex<Config>,
    pub first_launch: bool,
}

/// Tudo que a interface lê de forma síncrona, entregue de uma vez no início.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    app_version: String,
    first_launch: bool,
    launcher_settings: LauncherSettings,
    game_settings: GameSettings,
    language: Option<String>,
    maximized: bool,
}

fn save(config: &Config) -> Result<(), String> {
    config.save().map_err(|e| format!("não foi possível gravar a config: {e}"))
}

#[tauri::command]
pub fn boot_snapshot(app: AppHandle, state: State<AppState>) -> Snapshot {
    let c = state.config.lock().unwrap();
    Snapshot {
        app_version: app.package_info().version.to_string(),
        first_launch: state.first_launch,
        launcher_settings: c.launcher_settings(),
        game_settings: c.game_settings(ram::total_memory()),
        language: c.language(),
        maximized: c.maximized(),
    }
}

#[tauri::command]
pub fn set_launcher_setting(state: State<AppState>, key: String, value: Value) -> Result<LauncherSettings, String> {
    let mut c = state.config.lock().unwrap();
    c.set_launcher_setting(&key, &value).map_err(|e| e.to_string())?;
    save(&c)?;
    Ok(c.launcher_settings())
}

#[tauri::command]
pub fn set_game_setting(state: State<AppState>, key: String, value: Value) -> Result<GameSettings, String> {
    let mut c = state.config.lock().unwrap();
    c.set_game_setting(&key, &value).map_err(|e| e.to_string())?;
    save(&c)?;
    Ok(c.game_settings(ram::total_memory()))
}

#[tauri::command]
pub fn set_language(state: State<AppState>, lang: String) -> Result<(), String> {
    let mut c = state.config.lock().unwrap();
    c.set_language(&lang);
    save(&c)
}

#[tauri::command]
pub fn set_maximized(state: State<AppState>, maximized: bool) -> Result<(), String> {
    let mut c = state.config.lock().unwrap();
    c.set_maximized(maximized);
    save(&c)
}

#[tauri::command]
pub fn open_data_folder(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let dir = state.config.lock().unwrap().launcher_settings().data_directory;
    app.opener().open_path(dir, None::<&str>).map_err(|e| e.to_string())
}
