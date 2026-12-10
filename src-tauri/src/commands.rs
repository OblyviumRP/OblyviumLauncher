use launcher_core::config::settings::{GameSettings, LauncherSettings};
use launcher_core::config::{ram, Config};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Mutex, MutexGuard, PoisonError};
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

fn lock(state: &AppState) -> MutexGuard<'_, Config> {
    state.config.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Muda uma cópia e só troca o estado depois de gravar: uma falha na gravação não deixa memória e disco diferentes.
fn update(
    state: &AppState,
    change: impl FnOnce(&mut Config) -> Result<(), String>,
) -> Result<MutexGuard<'_, Config>, String> {
    let mut c = lock(state);
    let mut next = c.clone();
    change(&mut next)?;
    next.save().map_err(|e| format!("não foi possível gravar a config: {e}"))?;
    *c = next;
    Ok(c)
}

// async: gravar (fsync) e abrir a pasta não podem travar a thread principal.
#[tauri::command(async)]
pub fn boot_snapshot(app: AppHandle, state: State<'_, AppState>) -> Snapshot {
    let c = lock(&state);
    Snapshot {
        app_version: app.package_info().version.to_string(),
        first_launch: state.first_launch,
        launcher_settings: c.launcher_settings(),
        game_settings: c.game_settings(&[], ram::total_memory()),
        language: c.language(),
        maximized: c.maximized(),
    }
}

#[tauri::command(async)]
pub fn set_launcher_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<LauncherSettings, String> {
    let c = update(&state, |c| c.set_launcher_setting(&key, &value).map_err(|e| e.to_string()))?;
    Ok(c.launcher_settings())
}

#[tauri::command(async)]
pub fn set_game_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<GameSettings, String> {
    let c = update(&state, |c| c.set_game_setting(&key, &value).map_err(|e| e.to_string()))?;
    Ok(c.game_settings(&[], ram::total_memory()))
}

#[tauri::command(async)]
pub fn set_language(state: State<'_, AppState>, lang: String) -> Result<(), String> {
    update(&state, |c| {
        c.set_language(&lang);
        Ok(())
    })
    .map(drop)
}

#[tauri::command(async)]
pub fn set_maximized(state: State<'_, AppState>, maximized: bool) -> Result<(), String> {
    update(&state, |c| {
        c.set_maximized(maximized);
        Ok(())
    })
    .map(drop)
}

#[tauri::command(async)]
pub fn open_data_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let dir = lock(&state).launcher_settings().data_directory;
    app.opener().open_path(dir, None::<&str>).map_err(|e| e.to_string())
}
