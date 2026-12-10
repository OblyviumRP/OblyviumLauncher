use launcher_core::config::settings::{GameSettings, LauncherSettings};
use launcher_core::config::{profiles, ram, Config};
use launcher_core::distro::view::{self, DistroView};
use launcher_core::distro::{fetch, sync, Distribution};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub config: Mutex<Config>,
    pub first_launch: bool,
    /// Pasta do config.json; a cópia local da distribuição fica nela também.
    pub launcher_dir: PathBuf,
    /// Última distribuição carregada; `None` até o boot.
    pub distro: Mutex<Option<Arc<Distribution>>>,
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

fn distro(state: &AppState) -> Option<Arc<Distribution>> {
    state.distro.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Muda a config com a distribuição aberta, grava e devolve o que a tela mostra.
fn change_view(
    state: &AppState,
    change: impl FnOnce(&mut Config, &Distribution) -> Result<(), String>,
) -> Result<DistroView, String> {
    let d = distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?;
    let c = update(state, |c| change(c, d.as_ref()))?;
    Ok(view::view(&c, &d, ram::total_memory()))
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
    let d = distro(&state);
    let total = ram::total_memory();
    let c = update(&state, |c| {
        c.set_game_setting(&key, &value).map_err(|e| e.to_string())?;
        // Como na 5.x: memória e janela globais valem para todos os perfis.
        if let Some(d) = &d {
            sync::apply_game_settings(c, d, total);
        }
        Ok(())
    })?;
    let rams = d.as_deref().map(sync::rams).unwrap_or_default();
    Ok(c.game_settings(&rams, total))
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

/// Boot e "atualizar lista". Sem servidor e sem cópia local, fica a distribuição já aberta; sem nenhuma, erro.
#[tauri::command]
pub async fn load_distribution(state: State<'_, AppState>) -> Result<DistroView, String> {
    let fresh = fetch::load(fetch::REMOTE_URL, &state.launcher_dir).await.map(Arc::new);
    let d = match fresh {
        Some(d) => {
            *state.distro.lock().unwrap_or_else(PoisonError::into_inner) = Some(d.clone());
            d
        }
        None => distro(&state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?,
    };
    let total = ram::total_memory();
    let c = update(&state, |c| {
        sync::sync(c, &d, total, &profiles::now_iso());
        Ok(())
    })?;
    Ok(view::view(&c, &d, total))
}

#[tauri::command(async)]
pub fn select_server(state: State<'_, AppState>, id: String) -> Result<DistroView, String> {
    change_view(&state, |c, d| {
        if d.server(&id).is_none() {
            return Err("Este servidor não está mais na distribuição.".into());
        }
        c.set_selected_server(&id);
        Ok(())
    })
}

#[tauri::command(async)]
pub fn select_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    change_view(&state, |c, _| c.select_profile(&server_id, &profile_id, &profiles::now_iso()))
}

#[tauri::command(async)]
pub fn update_profile(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    name: Option<String>,
    icon: Option<String>,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.update_profile(&server_id, &profile_id, name.as_deref(), icon.as_deref(), &profiles::now_iso())
    })
}

#[tauri::command(async)]
pub fn remove_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    change_view(&state, |c, _| c.remove_profile(&server_id, &profile_id, &profiles::now_iso()))
}

#[tauri::command(async)]
pub fn set_pack_mod_enabled(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    path: Vec<String>,
    enabled: bool,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.set_pack_mod_enabled(&profiles::config_key(&server_id, &profile_id), &path, enabled);
        Ok(())
    })
}
