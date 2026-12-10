//! A aba de conteúdo do perfil, as capturas e o log (`electron.ts:736-832`). Busca, instalação e `.oblyvium`
//! ficam mais abaixo (Task 8).

use crate::commands::{self, AppState, UserErr};
use crate::play;
use launcher_core::modrinth::{self, Target, Version};
use launcher_core::profile_content::{self as pc, describe, ContentError, Kind};
use launcher_core::{download, instance};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const NOT_FOUND: &str = "Servidor não encontrado";
const GONE: &str = "Este servidor não está mais na distribuição.";
const MAX_SCREENSHOTS: usize = 60;
const LOG_LINES: usize = 400;

/// O que a aba de conteúdo guarda entre chamadas.
#[derive(Default)]
pub struct ContentState {
    /// `pendingUpdates` da 5.x: a versão nova de cada arquivo, achada no último `listContent`.
    pending: Mutex<HashMap<String, Version>>,
    /// `installQueue`: uma instalação por vez (Task 8).
    pub(crate) install: tokio::sync::Mutex<()>,
    /// Projetos dos mods do modpack (Task 8).
    pub(crate) packs: describe::PackCache,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct UpdateRef {
    id: String,
    number: String,
}

/// `ContentFile` do contrato.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContentFileView {
    file_name: String,
    #[serde(rename = "type")]
    kind: Kind,
    enabled: bool,
    title: String,
    project_id: Option<String>,
    icon_url: Option<String>,
    version: Option<String>,
    update: Option<UpdateRef>,
}

#[derive(Serialize)]
pub struct Screenshot {
    name: String,
    /// A tela troca por URL com `convertFileSrc`.
    path: PathBuf,
}

pub(crate) fn err(title: &str, e: ContentError) -> UserErr {
    UserErr::new(title, e.user_message())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A pasta do jogo de um servidor e perfil (o `gameDir` da 5.x, só o ramo dos servidores).
pub(crate) fn game_dir_of(state: &AppState, server_id: &str, profile_id: &str) -> Result<PathBuf, UserErr> {
    let data = play::data_dir(state)?;
    instance::game_dir(&data, profile_id, server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))
}

/// Versão do Minecraft e loader do servidor (`getServerTarget`).
pub(crate) fn target_of(state: &AppState, server_id: &str) -> Result<Target, UserErr> {
    let d = commands::distro(state).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let s = d.server(server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    Ok(modrinth::server_target(s))
}

fn pending_key(dir: &Path, kind: Kind, file_name: &str) -> String {
    format!("{}|{}|{file_name}", dir.display(), kind.folder())
}

/// O `split(/\r?\n/).slice(-400).join('\n')` da 5.x.
fn log_tail(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    lines[lines.len().saturating_sub(LOG_LINES)..].join("\n")
}

/// Imagens da pasta, mais novas primeiro, até 60. Erro de leitura dá vazio, como na 5.x.
fn pick_screenshots(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(SystemTime, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let lower = name.to_lowercase();
            if !(lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name, e.path()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().take(MAX_SCREENSHOTS).map(|(_, n, p)| (n, p)).collect()
}

fn open_dir(app: &AppHandle, dir: &Path) {
    if let Err(e) = fs::create_dir_all(dir).map_err(|e| e.to_string()).and_then(|_| app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())) {
        eprintln!("[conteudo] não abriu {}: {e}", dir.display());
    }
}

#[tauri::command]
pub async fn list_content(
    state: State<'_, AppState>,
    content: State<'_, ContentState>,
    server_id: String,
    profile_id: String,
    kind: Kind,
) -> Result<Vec<ContentFileView>, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let target = target_of(&state, &server_id)?;
    let listed = describe::list_with_updates(&state.modrinth, &state.curseforge, &dir, kind, &target)
        .await
        .map_err(|e| err("Não foi possível carregar o conteúdo", e))?;
    let mut pending = lock(&content.pending);
    Ok(listed
        .into_iter()
        .map(|l| {
            let title = l.described.title();
            let d = l.described;
            let update = l.update.map(|v| {
                let r = UpdateRef { id: v.id.clone(), number: v.version_number.clone() };
                pending.insert(pending_key(&dir, kind, &d.file.file_name), v);
                r
            });
            ContentFileView {
                file_name: d.file.file_name,
                kind,
                enabled: d.file.enabled,
                title,
                project_id: d.project.as_ref().map(|p| p.id.clone()),
                icon_url: d.project.and_then(|p| p.icon_url),
                version: d.version.map(|v| v.number),
                update,
            }
        })
        .collect())
}

#[tauri::command(async)]
pub fn set_content_enabled(state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, file_name: String, enabled: bool) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    pc::set_enabled(&dir, kind, &file_name, enabled).map(|_| ()).map_err(|e| err("Não foi possível alterar o item", e))
}

#[tauri::command(async)]
pub fn remove_content(state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, file_name: String) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    pc::remove(&dir, kind, &file_name, &instance::move_to_trash).map_err(|e| err("Não foi possível remover o item", e))
}

/// O `versionId` da tela é ignorado, como na 5.x: vale a versão achada no último `listContent`.
#[tauri::command]
pub async fn update_content(
    state: State<'_, AppState>,
    content: State<'_, ContentState>,
    server_id: String,
    profile_id: String,
    kind: Kind,
    file_name: String,
) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let key = pending_key(&dir, kind, &file_name);
    let Some(version) = lock(&content.pending).get(&key).cloned() else { return Ok(()) };
    describe::update_file(&state.modrinth, &dir, kind, &file_name, &version).await.map_err(|e| err("Não foi possível atualizar", e))?;
    lock(&content.pending).remove(&key);
    Ok(())
}

#[tauri::command(async)]
pub fn open_content_folder(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    open_dir(&app, &pc::folder(&dir, kind));
    Ok(())
}

#[tauri::command(async)]
pub fn open_game_folder(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, sub: Option<String>) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let dir = match sub.filter(|s| !s.is_empty()) {
        Some(s) => download::safe_join(&dir, &s).ok_or_else(|| UserErr::new("Pasta inválida", s))?,
        None => dir,
    };
    open_dir(&app, &dir);
    Ok(())
}

#[tauri::command(async)]
pub fn screenshots(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Vec<Screenshot>, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?.join("screenshots");
    let found = pick_screenshots(&dir);
    if !found.is_empty() {
        if let Err(e) = app.asset_protocol_scope().allow_directory(&dir, false) {
            eprintln!("[conteudo] capturas sem acesso: {e}");
            return Ok(Vec::new());
        }
    }
    Ok(found.into_iter().map(|(name, path)| Screenshot { name, path }).collect())
}

#[tauri::command(async)]
pub fn latest_log(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Option<String>, UserErr> {
    let file = game_dir_of(&state, &server_id, &profile_id)?.join("logs").join("latest.log");
    Ok(fs::read(file).ok().map(|b| log_tail(&String::from_utf8_lossy(&b))))
}

/// Escolher arquivos e copiar para a pasta do tipo, por cima do que tiver o mesmo nome. `title` vem traduzido da tela.
#[tauri::command(async)]
pub fn upload_content(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, title: String) -> Result<usize, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let (filter, ext) = match kind {
        Kind::Mod => ("Mods", "jar"),
        Kind::Shader => ("Shaders", "zip"),
        Kind::ResourcePack => ("Resource packs", "zip"),
    };
    let window = app.get_webview_window("main");
    let mut dialog = app.dialog().file().set_title(title).add_filter(filter, &[ext]);
    if let Some(w) = &window {
        dialog = dialog.set_parent(w);
    }
    let Some(picked) = dialog.blocking_pick_files() else { return Ok(0) };
    let dest = pc::folder(&dir, kind);
    let fail = |e: std::io::Error, p: &Path| err("Não foi possível adicionar os arquivos", ContentError::io(&e, p));
    fs::create_dir_all(&dest).map_err(|e| fail(e, &dest))?;
    let mut count = 0;
    for f in picked {
        let src = f.into_path().map_err(|e| UserErr::new("Não foi possível adicionar os arquivos", e.to_string()))?;
        let Some(name) = src.file_name() else { continue };
        fs::copy(&src, dest.join(name)).map_err(|e| fail(e, &src))?;
        count += 1;
    }
    Ok(count)
}

#[tauri::command(async)]
pub fn show_file(app: AppHandle, path: String) {
    if let Err(e) = app.opener().reveal_item_in_dir(&path) {
        eprintln!("[conteudo] não mostrou {path}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn log_tail_keeps_the_last_400_lines() {
        let text: String = (1..=450).map(|i| format!("linha {i}\r\n")).collect();
        let tail = log_tail(&text);
        let lines: Vec<&str> = tail.split('\n').collect();
        assert_eq!(lines.len(), 400);
        assert_eq!(lines[0], "linha 52");
        assert_eq!(lines[398], "linha 450");
        assert_eq!(lines[399], "", "a quebra do fim conta como linha, como no split da 5.x");
        assert_eq!(log_tail("a\nb"), "a\nb");
    }

    #[test]
    fn screenshots_are_images_newest_first_at_most_60() {
        let dir = tempfile::tempdir().unwrap();
        let base = SystemTime::now() - Duration::from_secs(10_000);
        for i in 0..65u64 {
            let p = dir.path().join(format!("{i:02}.png"));
            fs::write(&p, "x").unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(base + Duration::from_secs(i)).unwrap();
        }
        fs::write(dir.path().join("foto.JPEG"), "x").unwrap();
        fs::write(dir.path().join("nota.txt"), "x").unwrap();
        fs::create_dir(dir.path().join("pasta.png")).unwrap();
        let got = pick_screenshots(dir.path());
        assert_eq!(got.len(), 60);
        assert_eq!(got[0].0, "foto.JPEG");
        assert_eq!(got[1].0, "64.png");
        assert!(got.iter().all(|(n, _)| n != "nota.txt" && n != "pasta.png"));
        assert!(pick_screenshots(&dir.path().join("nao-existe")).is_empty());
    }

    #[test]
    fn pending_key_separates_profile_kind_and_file() {
        let a = pending_key(Path::new("C:/x"), Kind::Mod, "a.jar");
        assert_ne!(a, pending_key(Path::new("C:/x"), Kind::ResourcePack, "a.jar"));
        assert_ne!(a, pending_key(Path::new("C:/y"), Kind::Mod, "a.jar"));
        assert_eq!(a, pending_key(Path::new("C:/x"), Kind::Mod, "a.jar"));
    }

    #[test]
    fn content_file_view_matches_the_contract() {
        let v = ContentFileView {
            file_name: "a.jar".into(),
            kind: Kind::ResourcePack,
            enabled: true,
            title: "A".into(),
            project_id: None,
            icon_url: None,
            version: Some("1.0".into()),
            update: Some(UpdateRef { id: "v2".into(), number: "2.0".into() }),
        };
        assert_eq!(
            serde_json::to_value(&v).unwrap(),
            serde_json::json!({ "fileName": "a.jar", "type": "resourcepack", "enabled": true, "title": "A", "projectId": null,
                "iconUrl": null, "version": "1.0", "update": { "id": "v2", "number": "2.0" } })
        );
    }
}
