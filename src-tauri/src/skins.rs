//! Comandos das skins (`electron.ts` da 5.x, 389–415 e 1353–1432).

use std::fs;
use std::path::Path;

use launcher_core::content::sig;
use launcher_core::download;
use launcher_core::skins::{self, Api, Profile, SkinError};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::{self, AppState, UserErr};
use crate::play;

#[derive(Serialize)]
pub struct LibrarySkin {
    id: String,
    name: String,
    variant: String,
    #[serde(rename = "dataUrl")]
    data_url: String,
}

/// `dataUrlToBuffer`: só `data:image/png;base64,…`.
fn png_from_data_url(data_url: &str) -> Result<Vec<u8>, UserErr> {
    let invalid = || UserErr::new("Skin inválida", "Escolha um arquivo .png.");
    // O `.` da regex da 5.x não casa com quebra de linha.
    let body = data_url
        .strip_prefix("data:image/png;base64,")
        .filter(|b| !b.is_empty() && !b.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
        .ok_or_else(invalid)?;
    sig::decode(body).ok_or_else(invalid)
}

/// Primeira parte do `mcToken`: só conta Microsoft troca skin.
fn microsoft_only(account: Option<&Value>) -> Result<(), UserErr> {
    match account {
        Some(a) if a["type"].as_str() == Some("microsoft") => Ok(()),
        _ => Err(UserErr::new("Skins indisponíveis", "Skins só podem ser trocadas em contas Microsoft.")),
    }
}

async fn mc_token(state: &AppState) -> Result<String, UserErr> {
    let account = commands::lock(state).selected_account().cloned();
    microsoft_only(account.as_ref())?;
    if !commands::validate_selected(state).await {
        return Err(UserErr::new("Sessão expirada", "Entre de novo na conta Microsoft para trocar a skin."));
    }
    // O token é lido depois de validar: a validação pode tê-lo renovado.
    let token = commands::lock(state).selected_account().and_then(|a| a["accessToken"].as_str().map(str::to_string));
    Ok(token.unwrap_or_default())
}

/// Os textos do `SKIN_MESSAGES` da 5.x (por código), sem o tamanho nem o status que o core acrescenta.
fn skin_err(title: &str, e: SkinError) -> UserErr {
    let message = match &e {
        SkinError::BadSize(..) => "A skin precisa ter 64×64 pixels.".to_string(),
        SkinError::NetworkTexture => SkinError::Network.to_string(),
        SkinError::Http(_) | SkinError::HttpTexture(_) => "Os servidores do Minecraft recusaram o pedido.".to_string(),
        _ => e.to_string(),
    };
    UserErr::new(title, message)
}

fn library_skin(data: &Path, id: &str) -> Result<LibrarySkin, SkinError> {
    let (e, png) = skins::read_library_skin(data, id)?;
    Ok(LibrarySkin { id: e.id, name: e.name, variant: e.variant, data_url: skins::to_data_url(&png) })
}

#[tauri::command]
pub async fn skin_profile(app: AppHandle, state: State<'_, AppState>) -> Result<Profile, UserErr> {
    const T: &str = "Skins indisponíveis";
    let token = mc_token(&state).await?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    Api::live().profile(&client, &token).await.map_err(|e| skin_err(T, e))
}

#[tauri::command]
pub async fn upload_skin(app: AppHandle, state: State<'_, AppState>, data_url: String, variant: String) -> Result<Profile, UserErr> {
    const T: &str = "Não foi possível aplicar a skin";
    let token = mc_token(&state).await?;
    let png = png_from_data_url(&data_url)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    Api::live().upload(&client, &token, &png, &variant).await.map_err(|e| skin_err(T, e))
}

#[tauri::command]
pub async fn reset_skin(app: AppHandle, state: State<'_, AppState>) -> Result<Profile, UserErr> {
    const T: &str = "Não foi possível voltar à skin padrão";
    let token = mc_token(&state).await?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    Api::live().reset(&client, &token).await.map_err(|e| skin_err(T, e))
}

#[tauri::command]
pub async fn set_cape(app: AppHandle, state: State<'_, AppState>, cape_id: Option<String>) -> Result<Profile, UserErr> {
    const T: &str = "Não foi possível trocar a capa";
    let token = mc_token(&state).await?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    Api::live().set_cape(&client, &token, cape_id.as_deref()).await.map_err(|e| skin_err(T, e))
}

#[tauri::command(async)]
pub fn skin_library(state: State<'_, AppState>) -> Result<Vec<LibrarySkin>, UserErr> {
    let data = play::data_dir(&state)?;
    // Arquivo que não lê: some da lista.
    Ok(skins::library(&data).iter().filter_map(|e| library_skin(&data, &e.id).ok()).collect())
}

#[tauri::command(async)]
pub fn add_skin_from_file(app: AppHandle, state: State<'_, AppState>, title: String) -> Result<Option<LibrarySkin>, UserErr> {
    const T: &str = "Não foi possível adicionar a skin";
    let mut dialog = app.dialog().file().set_title(title).add_filter("Skin", &["png"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let Some(file) = dialog.blocking_pick_file() else { return Ok(None) };
    let file = file.into_path().map_err(|e| UserErr::new(T, e.to_string()))?;
    let data = play::data_dir(&state)?;
    let png = fs::read(&file).map_err(|e| UserErr::new(T, e.to_string()))?;
    let base = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = base.strip_suffix(".png").unwrap_or(&base);
    let e = skins::add_to_library(&data, &png, name, skins::detect_variant(&png)).map_err(|e| skin_err(T, e))?;
    library_skin(&data, &e.id).map(Some).map_err(|e| skin_err(T, e))
}

#[tauri::command]
pub async fn add_skin_from_current(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<Option<LibrarySkin>, UserErr> {
    const T: &str = "Não foi possível salvar a skin";
    let token = mc_token(&state).await?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    let profile = Api::live().profile(&client, &token).await.map_err(|e| skin_err(T, e))?;
    let Some(skin) = profile.skin else { return Ok(None) };
    let png = skins::download_texture(&client, &skin.url).await.map_err(|e| skin_err(T, e))?;
    let data = play::data_dir(&state)?;
    let e = skins::add_to_library(&data, &png, &name, &skin.variant).map_err(|e| skin_err(T, e))?;
    library_skin(&data, &e.id).map(Some).map_err(|e| skin_err(T, e))
}

// A 5.x não tinha `try` aqui: o erro sai como veio, sem título.
#[tauri::command(async)]
pub fn rename_library_skin(state: State<'_, AppState>, id: String, name: String) -> Result<(), String> {
    let data = play::data_dir(&state).map_err(|e| e.message().to_string())?;
    skins::update_library_entry(&data, &id, Some(&name), None).map(drop).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn remove_library_skin(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let data = play::data_dir(&state).map_err(|e| e.message().to_string())?;
    skins::remove_from_library(&data, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_library_skin(app: AppHandle, state: State<'_, AppState>, id: String, variant: String) -> Result<Profile, UserErr> {
    const T: &str = "Não foi possível aplicar a skin";
    let data = play::data_dir(&state)?;
    let (_, png) = skins::read_library_skin(&data, &id).map_err(|e| skin_err(T, e))?;
    skins::update_library_entry(&data, &id, None, Some(&variant)).map_err(|e| skin_err(T, e))?;
    let token = mc_token(&state).await?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(T, e))?;
    Api::live().upload(&client, &token, &png, &variant).await.map_err(|e| skin_err(T, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(e: &UserErr) -> String {
        serde_json::to_string(e).unwrap()
    }

    #[test]
    fn data_url_and_account_rules() {
        assert_eq!(png_from_data_url("data:image/png;base64,AAEC").unwrap(), vec![0, 1, 2]);
        for bad in ["data:image/jpeg;base64,AA==", "qualquer coisa", "data:image/png;base64,"] {
            let e = png_from_data_url(bad).unwrap_err();
            assert_eq!(text(&e), r#"{"title":"Skin inválida","message":"Escolha um arquivo .png."}"#, "{bad}");
        }
        let unavailable = r#"{"title":"Skins indisponíveis","message":"Skins só podem ser trocadas em contas Microsoft."}"#;
        assert_eq!(text(&microsoft_only(Some(&serde_json::json!({"type": "offline"}))).unwrap_err()), unavailable);
        assert_eq!(text(&microsoft_only(None).unwrap_err()), unavailable);
        assert!(microsoft_only(Some(&serde_json::json!({"type": "microsoft"}))).is_ok());
    }

    #[test]
    fn skin_errors_use_the_5x_player_texts() {
        let msg = |e| serde_json::to_value(skin_err("T", e)).unwrap()["message"].as_str().unwrap().to_string();
        assert_eq!(msg(SkinError::BadSize(1, 2)), "A skin precisa ter 64×64 pixels.");
        assert_eq!(msg(SkinError::Http(500)), "Os servidores do Minecraft recusaram o pedido.");
        assert_eq!(msg(SkinError::HttpTexture(503)), "Os servidores do Minecraft recusaram o pedido.");
        assert_eq!(msg(SkinError::NetworkTexture), "Sem conexão com os servidores do Minecraft.");
        assert_eq!(msg(SkinError::LibraryFull), "A biblioteca aceita até 60 skins.");
    }
}
