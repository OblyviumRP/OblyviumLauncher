//! Os modpacks dos jogadores na casca: criar, importar, exportar, editar, mundos e arquivos (`electron.ts:1077-1256`).

use crate::commands::{self, AppState, UserErr};
use crate::content::{self, modpack};
use crate::play;
use launcher_core::distro::view::DistroView;
use launcher_core::download::{self, Events};
use launcher_core::curseforge::modpack as cfpack;
use launcher_core::instance;
use launcher_core::instances::mrpack::{self, ImportOptions, MrpackError};
use launcher_core::instances::switch;
use launcher_core::instances::store::{self, NewInstance, StoreError};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const ICON_MAX: u64 = 5 * 1024 * 1024;
const VERSIONS: &str = "Versões indisponíveis";

/// Andamento de importar e instalar (`onStatus` e `onProgress` da 5.x).
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TaskEvent {
    Status { text: String },
    Progress { percent: u32 },
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct World {
    folder: String,
    last_played: f64,
    /// A tela troca por URL com `convertFileSrc` e põe o `?v=`.
    icon: Option<PathBuf>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct FileEntry {
    name: String,
    dir: bool,
    size: u64,
    modified: f64,
}

/// `instanceError` + `MRPACK_MESSAGES` do electron.ts.
fn instance_err(title: &str, e: MrpackError) -> UserErr {
    let text = match &e {
        MrpackError::UnsupportedLoader(l) => {
            return UserErr::new(title, "Modpacks de {loader} ainda não são suportados. Use Fabric, Forge, NeoForge ou vanilla.").with_var("loader", l);
        }
        MrpackError::Content(c) => return content::err(title, c.clone()),
        MrpackError::NotMrpack => "O arquivo não é um modpack do Modrinth (.mrpack).",
        MrpackError::BadPath(_) => "O modpack tem um caminho de arquivo inválido e foi recusado.",
        MrpackError::BadUrl(_) => "O modpack pede arquivos de sites não permitidos e foi recusado.",
        MrpackError::TooBig(_) => "Um arquivo do modpack é grande demais e ele foi recusado.",
        MrpackError::PackTooBig => "O modpack tem arquivos demais ou é grande demais e foi recusado.",
        MrpackError::NoHash(_) => "O modpack tem um arquivo que não dá para conferir e foi recusado.",
        MrpackError::NotModpack => "Esse projeto não é um modpack.",
        MrpackError::Store(StoreError::IconFormat) => "Use uma imagem PNG, JPG, WEBP ou GIF.",
        MrpackError::Store(StoreError::IconSize) => "A imagem precisa ter até 5 MB.",
        _ => return UserErr::new(title, e.to_string()),
    };
    UserErr::new(title, text)
}

fn store_err(title: &str, e: StoreError) -> UserErr {
    instance_err(title, MrpackError::Store(e))
}

/// Libera só estas imagens no protocolo de arquivos: a tela não lê o resto da pasta do modpack.
pub(crate) fn allow_images<'a>(app: &AppHandle, files: impl IntoIterator<Item = &'a Path>) {
    for f in files {
        if let Err(e) = app.asset_protocol_scope().allow_file(f) {
            eprintln!("[modpacks] sem acesso a {}: {e}", f.display());
        }
    }
}

/// Os ícones dos modpacks.
pub(crate) fn allow_instances(app: &AppHandle, state: &AppState) {
    let Ok(data) = play::data_dir(state) else { return };
    let icons: Vec<PathBuf> = store::list(&data).iter().filter_map(|i| store::icon_path(&data, i)).collect();
    allow_images(app, icons.iter().map(PathBuf::as_path));
}

fn view(app: &AppHandle, state: &AppState) -> Result<DistroView, UserErr> {
    allow_instances(app, state);
    commands::current_view(state).map_err(|e| UserErr::new("Não foi possível carregar os modpacks", e))
}

fn is_selected(state: &AppState, id: &str) -> bool {
    commands::lock(state).selected_instance() == Some(id)
}

/// O patch mexe na versão (`patch.mcVersion !== undefined || ...`: `null` conta).
fn changes_version(patch: &Value) -> bool {
    ["mcVersion", "loader", "loaderVersion"].iter().any(|k| patch.get(k).is_some())
}

fn mtime_ms(m: &fs::Metadata) -> f64 {
    m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// `path.resolve(root, ...rel.split('/'))` que não pode sair da pasta.
fn inside(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut parts: Vec<&str> = Vec::new();
    for p in rel.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p if p.contains(':') => return None,
            p => parts.push(p),
        }
    }
    Some(parts.iter().fold(root.to_path_buf(), |acc, p| acc.join(p)))
}

/// Pastas primeiro, depois o nome; erro de leitura dá vazio.
fn list_dir(root: &Path, rel: &str) -> Vec<FileEntry> {
    let Some(dir) = inside(root, rel) else { return Vec::new() };
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<FileEntry> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let m = fs::metadata(e.path()).ok()?;
            Some(FileEntry { name, dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, modified: mtime_ms(&m) })
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Os mundos de `saves/`, os mais recentes primeiro; o ícone só quando existe.
fn worlds_in(saves: &Path) -> Vec<World> {
    let Ok(entries) = fs::read_dir(saves) else { return Vec::new() };
    let mut out: Vec<World> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let folder = e.file_name().into_string().ok()?;
            let m = fs::metadata(e.path()).ok()?;
            if !m.is_dir() {
                return None;
            }
            let icon = e.path().join("icon.png");
            Some(World { folder, last_played: mtime_ms(&m), icon: icon.exists().then_some(icon) })
        })
        .collect();
    out.sort_by(|a, b| b.last_played.total_cmp(&a.last_played));
    out
}

/// Só um nome comum de pasta, como o `path.basename(folder) !== folder` da 5.x; o resto é ignorado. Além da 5.x,
/// `.`, `..` e nomes com `:` (no Windows, `C:` sairia de `saves`) também.
fn remove_world_in(saves: &Path, folder: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), UserErr> {
    if folder.contains(['/', '\\', ':']) {
        return Ok(());
    }
    let Some(world) = download::safe_join(saves, folder) else { return Ok(()) };
    trash(&world).map_err(|_| UserErr::new("Não foi possível excluir o mundo", "Feche o jogo e tente de novo."))
}

#[tauri::command]
pub async fn reload_instances(app: AppHandle, state: State<'_, AppState>) -> Result<DistroView, UserErr> {
    view(&app, &state)
}

#[tauri::command]
pub async fn game_versions(state: State<'_, AppState>) -> Result<Vec<Value>, UserErr> {
    let list = state.meta.game_versions().await.map_err(|e| UserErr::new(VERSIONS, e.to_string()))?;
    Ok(list.into_iter().map(|v| json!({ "id": v.id, "type": v.kind })).collect())
}

#[tauri::command]
pub async fn supported_versions(state: State<'_, AppState>, loader: String) -> Result<Option<Vec<String>>, UserErr> {
    let set = state.meta.supported_game_versions(&loader).await.map_err(|e| UserErr::new(VERSIONS, e.to_string()))?;
    Ok(set.map(|s| s.into_iter().collect()))
}

#[tauri::command]
pub async fn loader_versions(state: State<'_, AppState>, loader: String, mc_version: String) -> Result<Vec<Value>, UserErr> {
    let list = state.meta.loader_versions(&loader, &mc_version).await.map_err(|e| UserErr::new(VERSIONS, e.to_string()))?;
    Ok(list.into_iter().map(|l| json!({ "id": l.id, "stable": l.stable })).collect())
}

#[tauri::command]
pub async fn create_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    mc_version: String,
    loader: String,
    loader_version: Option<String>,
    icon_path: Option<String>,
) -> Result<(String, DistroView), UserErr> {
    const TITLE: &str = "Não foi possível criar o modpack";
    let data = play::data_dir(&state)?;
    let loader_version = match (loader.as_str(), loader_version) {
        ("vanilla", _) => None,
        (_, Some(v)) => Some(v),
        (_, None) => state.meta.default_loader_version(&loader, &mc_version).await.map_err(|e| UserErr::new(TITLE, e.to_string()))?,
    };
    let i = store::create(&data, NewInstance { name: &name, mc_version: &mc_version, loader: &loader, loader_version: loader_version.as_deref(), source: None })
        .map_err(|e| store_err(TITLE, e))?;
    if let Some(p) = icon_path {
        let _ = store::set_icon(&data, &i.id, Path::new(&p));
    }
    Ok((i.id, view(&app, &state)?))
}

#[tauri::command(async)]
pub fn pick_image(app: AppHandle, title: String) -> Result<Option<Value>, UserErr> {
    let mut dialog = app.dialog().file().set_title(title).add_filter("Imagem", &["png", "jpg", "jpeg", "webp", "gif"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let Some(file) = dialog.blocking_pick_file().and_then(|f| f.into_path().ok()) else { return Ok(None) };
    let size = fs::metadata(&file).map(|m| m.len()).map_err(|e| UserErr::new("Imagem grande demais", e.to_string()))?;
    if size > ICON_MAX {
        return Err(UserErr::new("Imagem grande demais", "A imagem precisa ter até 5 MB."));
    }
    allow_images(&app, [file.as_path()]);
    Ok(Some(json!({ "path": file })))
}

fn task_events(events: &Channel<TaskEvent>) -> (impl Fn(&str) + Sync + '_, impl Fn(download::engine::Progress) + Sync + '_) {
    let status = move |s: &str| {
        let _ = events.send(TaskEvent::Status { text: s.to_string() });
    };
    let progress = move |p: download::engine::Progress| {
        let percent = p.done.saturating_mul(100).checked_div(p.total).unwrap_or(0).min(100) as u32;
        let _ = events.send(TaskEvent::Progress { percent });
    };
    (status, progress)
}

#[tauri::command]
pub async fn import_mrpack(
    app: AppHandle,
    state: State<'_, AppState>,
    file: Option<String>,
    title: String,
    events: Channel<TaskEvent>,
) -> Result<Option<(String, DistroView)>, UserErr> {
    const TITLE: &str = "Não foi possível importar o modpack";
    let file = match file {
        Some(f) => PathBuf::from(f),
        None => {
            let mut dialog = app.dialog().file().set_title(title).add_filter("Modrinth", &["mrpack"]);
            if let Some(w) = app.get_webview_window("main") {
                dialog = dialog.set_parent(&w);
            }
            let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file()).await.ok().flatten();
            let Some(f) = picked.and_then(|f| f.into_path().ok()) else { return Ok(None) };
            f
        }
    };
    let data = play::data_dir(&state)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(TITLE, e))?;
    let (status, progress) = task_events(&events);
    let ev = Events { status: &status, progress: &progress };
    let cancel = AtomicBool::new(false);
    let o = ImportOptions { name: None, source: None, icon: None, url_ok: &mrpack::allowed_url, cancel: &cancel, events: &ev };
    let i = mrpack::import_file(&client, &data, &file, &o).await.map_err(|e| instance_err(TITLE, e))?;
    Ok(Some((i.id, view(&app, &state)?)))
}

#[tauri::command]
pub async fn install_modpack(app: AppHandle, state: State<'_, AppState>, project_id: String, version_id: Option<String>, events: Channel<TaskEvent>) -> Result<(String, DistroView), UserErr> {
    const TITLE: &str = "Não foi possível instalar o modpack";
    let data = play::data_dir(&state)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(TITLE, e))?;
    let (status, progress) = task_events(&events);
    let ev = Events { status: &status, progress: &progress };
    let cancel = AtomicBool::new(false);
    let id = if launcher_core::curseforge::is_id(&project_id) {
        // Com arquivo bloqueado o modpack fica escondido; a tela pergunta o que falta (`modpack_missing`).
        let file_id = version_id.map(|v| v.parse::<u64>()).transpose().map_err(|_| UserErr::new(TITLE, "Versão inválida."))?;
        cfpack::install(&state.curseforge, &state.modrinth, &client, &data, &project_id, file_id, &cancel, &ev).await.map_err(|e| instance_err(TITLE, e))?.instance.id
    } else {
        mrpack::install_from_modrinth(&state.modrinth, &client, &data, &project_id, version_id.as_deref(), &mrpack::allowed_url, &cancel, &ev).await.map_err(|e| instance_err(TITLE, e))?.id
    };
    Ok((id, view(&app, &state)?))
}

/// As versões de um projeto, para a tela do Descobrir.
#[tauri::command]
pub async fn modpack_versions(state: State<'_, AppState>, project_id: String) -> Result<Vec<switch::PackVersion>, UserErr> {
    switch::versions(&state.modrinth, &state.curseforge, &project_id).await.map_err(|e| instance_err("Não foi possível listar as versões", e))
}

/// Versões, atualização e backup do modpack instalado; sem rede ou sem fonte de projeto não dá erro.
#[tauri::command]
pub async fn instance_versions(state: State<'_, AppState>, id: String) -> Result<switch::InstanceVersions, UserErr> {
    let data = play::data_dir(&state)?;
    let inst = modpack(&data, &id)?;
    let project = inst.source.as_ref().and_then(switch::installed_version).map(|(p, _)| p);
    let list = match &project {
        Some(p) => switch::versions(&state.modrinth, &state.curseforge, p).await,
        None => Ok(Vec::new()),
    };
    Ok(switch::instance_versions_of(inst.source.as_ref(), list, switch::backup_version(&data, &id), switch::is_switching(&data, &id)))
}

/// Troca para outra versão da mesma fonte; devolve os arquivos que o jogador ainda precisa baixar.
#[tauri::command]
pub async fn switch_modpack(app: AppHandle, state: State<'_, AppState>, id: String, version_id: String, events: Channel<TaskEvent>) -> Result<(Vec<cfpack::Missing>, DistroView), UserErr> {
    const TITLE: &str = "Não foi possível trocar a versão";
    let _hold = play::hold(&state, "Feche o jogo antes de trocar a versão do modpack.")?;
    let data = play::data_dir(&state)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(TITLE, e))?;
    let (status, progress) = task_events(&events);
    let ev = Events { status: &status, progress: &progress };
    let cancel = AtomicBool::new(false);
    let done = switch::switch(&state.modrinth, &state.curseforge, &client, &data, &id, &version_id, &mrpack::allowed_url, &cancel, &ev).await.map_err(|e| instance_err(TITLE, e))?;
    Ok((done.missing, view(&app, &state)?))
}

/// Volta para a versão do backup da última troca.
#[tauri::command]
pub async fn revert_modpack(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<DistroView, UserErr> {
    const TITLE: &str = "Não foi possível voltar a versão";
    let _hold = play::hold(&state, "Feche o jogo antes de voltar a versão do modpack.")?;
    let data = play::data_dir(&state)?;
    if switch::backup_version(&data, &id).is_none() {
        return Err(UserErr::new("Não há versão anterior", "Este modpack não tem uma versão anterior para voltar."));
    }
    switch::restore_backup_with(&data, &id, &instance::move_to_trash).map_err(|e| instance_err(TITLE, e))?;
    view(&app, &state)
}

/// Os arquivos do CurseForge que o jogador ainda precisa baixar no navegador (vazio: nada pendente).
#[tauri::command(async)]
pub fn modpack_missing(state: State<'_, AppState>, id: String) -> Result<Vec<cfpack::Missing>, UserErr> {
    Ok(cfpack::pending(&play::data_dir(&state)?, &id))
}

/// Procura na pasta Downloads os que faltam e move para o modpack; devolve o que ainda falta.
#[tauri::command(async)]
pub fn take_downloads(state: State<'_, AppState>, id: String) -> Result<Vec<cfpack::Missing>, UserErr> {
    const TITLE: &str = "Não foi possível conferir os downloads";
    let downloads = dirs::download_dir().ok_or_else(|| UserErr::new(TITLE, "Pasta Downloads não encontrada."))?;
    cfpack::take_downloads(&play::data_dir(&state)?, &id, &downloads).map_err(|e| instance_err(TITLE, e))
}

#[tauri::command(async)]
pub fn pending_modpacks(state: State<'_, AppState>) -> Result<Vec<(String, String)>, UserErr> {
    Ok(cfpack::pending_installs(&play::data_dir(&state)?))
}

#[tauri::command(async)]
pub fn cancel_modpack(state: State<'_, AppState>, id: String) -> Result<(), UserErr> {
    let data = play::data_dir(&state)?;
    // Cancelar uma troca restaura o backup: nunca junto com a troca (que segura o mesmo "ocupado") nem com o jogo aberto.
    let _hold = if switch::is_switching(&data, &id) { Some(play::hold(&state, "Feche o jogo ou espere a troca de versão terminar antes de cancelar.")?) } else { None };
    cfpack::cancel_pending(&data, &id).map_err(|e| instance_err("Não foi possível cancelar", e))
}

/// O nome sugerido: `<nome sem <>:"/\|?*>-<versão>.mrpack`.
fn export_name(name: &str, version_id: &str) -> String {
    let clean: String = name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c)).collect();
    format!("{clean}-{version_id}.mrpack")
}

#[tauri::command]
pub async fn export_mrpack(app: AppHandle, state: State<'_, AppState>, id: String, version_id: String, title: String) -> Result<Option<String>, UserErr> {
    const TITLE: &str = "Não foi possível exportar o modpack";
    let data = play::data_dir(&state)?;
    let i = modpack(&data, &id)?;
    let mut dialog = app.dialog().file().set_title(title).set_file_name(export_name(&i.name, &version_id)).add_filter("Modrinth", &["mrpack"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file()).await.ok().flatten();
    let Some(dest) = picked.and_then(|f| f.into_path().ok()) else { return Ok(None) };
    mrpack::export_file(&state.modrinth, &data, &id, &dest, &version_id).await.map_err(|e| instance_err(TITLE, e))?;
    Ok(Some(dest.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn update_instance(app: AppHandle, state: State<'_, AppState>, id: String, patch: Value) -> Result<DistroView, UserErr> {
    // A predefinição grava no `options.txt`, que o jogo reescreve ao fechar.
    let busy = changes_version(&patch) || patch.get("preset").is_some();
    let _hold = if busy && is_selected(&state, &id) { Some(play::hold(&state, "Feche o jogo antes de trocar a versão ou a predefinição.")?) } else { None };
    let data = play::data_dir(&state)?;
    let current = store::get(&data, &id).ok_or_else(|| UserErr::new("Não foi possível salvar", "Este modpack foi apagado."))?;
    let patch = store::with_preset(&patch, &current, launcher_core::config::ram::total_memory());
    if let Some(spec) = patch.get("preset").and_then(Value::as_str).and_then(launcher_core::config::preset::spec) {
        apply_preset_options(&data, &id, &spec).map_err(|e| UserErr::new("Não foi possível aplicar a predefinição", e))?;
    }
    store::update(&data, &id, &patch).map_err(|e| store_err("Não foi possível salvar", e))?;
    view(&app, &state)
}

/// Distância de renderização e gráficos do preset, só com Sodium ou Embeddium (sem eles o preset mexe só na memória).
fn apply_preset_options(data: &Path, id: &str, spec: &launcher_core::config::preset::Spec) -> Result<(), String> {
    let game = store::game_dir(data, id).map_err(|e| e.to_string())?;
    let mods: Vec<String> = fs::read_dir(game.join("mods")).map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    if !launcher_core::config::preset::has_render_mod(&mods) {
        return Ok(());
    }
    let file = game.join("options.txt");
    write_options(&file, spec)
}

fn write_options(file: &Path, spec: &launcher_core::config::preset::Spec) -> Result<(), String> {
    let old = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("options.txt: {e}")),
    };
    launcher_core::download::write_atomic(file, launcher_core::config::preset::apply_options(&old, spec).as_bytes())
}

#[tauri::command]
pub async fn set_instance_icon(app: AppHandle, state: State<'_, AppState>, id: String, file: String) -> Result<DistroView, UserErr> {
    let data = play::data_dir(&state)?;
    store::set_icon(&data, &id, Path::new(&file)).map_err(|e| store_err("Não foi possível trocar a imagem", e))?;
    view(&app, &state)
}

#[tauri::command]
pub async fn clear_instance_icon(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<DistroView, UserErr> {
    let data = play::data_dir(&state)?;
    store::clear_icon(&data, &id).map_err(|e| store_err("Não foi possível trocar a imagem", e))?;
    view(&app, &state)
}

#[tauri::command]
pub async fn duplicate_instance(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(String, DistroView), UserErr> {
    let data = play::data_dir(&state)?;
    let copy = store::duplicate(&data, &id).map_err(|e| store_err("Não foi possível duplicar", e))?;
    Ok((copy.id, view(&app, &state)?))
}

#[tauri::command]
pub async fn remove_instance(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<DistroView, UserErr> {
    let chosen = is_selected(&state, &id);
    let _hold = if chosen { Some(play::hold(&state, "Feche o jogo antes de excluir o modpack.")?) } else { None };
    let data = play::data_dir(&state)?;
    let dir = store::dir(&data, &id).map_err(|e| store_err("Não foi possível excluir o modpack", e))?;
    // Sem apagar de vez: a confirmação promete a lixeira.
    if dir.exists() {
        instance::move_to_trash(&dir).map_err(|_| UserErr::new("Não foi possível excluir o modpack", "Feche o jogo e outros programas que usam a pasta e tente de novo."))?;
    }
    if chosen {
        commands::update(&state, |c| {
            c.set_selected_instance(None);
            Ok(())
        })
        .map(drop)
        .map_err(|e| UserErr::new("Não foi possível excluir o modpack", e))?;
    }
    view(&app, &state)
}

fn game_dir(state: &AppState, id: &str) -> Result<PathBuf, UserErr> {
    let data = play::data_dir(state)?;
    store::game_dir(&data, id).map_err(|_| UserErr::new("Modpack não encontrado", "Este modpack foi apagado."))
}

#[tauri::command(async)]
pub fn worlds(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Vec<World>, UserErr> {
    let saves = game_dir(&state, &id)?.join("saves");
    let worlds = worlds_in(&saves);
    allow_images(&app, worlds.iter().filter_map(|w| w.icon.as_deref()));
    Ok(worlds)
}

#[tauri::command(async)]
pub fn remove_world(state: State<'_, AppState>, id: String, folder: String) -> Result<(), UserErr> {
    remove_world_in(&game_dir(&state, &id)?.join("saves"), &folder, &instance::move_to_trash)
}

#[tauri::command(async)]
pub fn list_files(state: State<'_, AppState>, id: String, rel: String) -> Result<Vec<FileEntry>, UserErr> {
    Ok(list_dir(&game_dir(&state, &id)?, &rel))
}

#[tauri::command(async)]
pub fn open_instance_path(app: AppHandle, state: State<'_, AppState>, id: String, rel: String) -> Result<(), UserErr> {
    let root = game_dir(&state, &id)?;
    let Some(p) = inside(&root, &rel) else { return Ok(()) };
    let opened = fs::create_dir_all(&root).map_err(|e| e.to_string()).and_then(|_| app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| e.to_string()));
    if let Err(e) = opened {
        eprintln!("[modpacks] não abriu {}: {e}", p.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn preset_preserves_unreadable_options() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("options.txt");
        let spec = launcher_core::config::preset::spec("balanced").unwrap();
        write_options(&file, &spec).unwrap();
        assert!(file.is_file());
        fs::write(&file, [255, 0, 1]).unwrap();
        assert!(write_options(&file, &spec).is_err());
        assert_eq!(fs::read(file).unwrap(), [255, 0, 1]);
    }

    use super::*;
    use std::time::Duration;

    fn touch(p: &Path, at: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        if !p.exists() {
            fs::write(p, "x").unwrap();
        }
        let f = fs::File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at)).unwrap();
    }

    #[test]
    fn list_files_stays_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("jogo");
        fs::create_dir_all(root.join("saves/b")).unwrap();
        fs::write(root.join("saves/a.txt"), "12345").unwrap();
        fs::create_dir_all(root.join("saves/c")).unwrap();
        fs::write(tmp.path().join("fora.txt"), "!").unwrap();
        assert!(list_dir(&root, "../..").is_empty());
        assert!(list_dir(&root, "..").is_empty());
        assert!(list_dir(&root, "C:/").is_empty());
        let names: Vec<(String, bool, u64)> = list_dir(&root, "saves").into_iter().map(|e| (e.name, e.dir, e.size)).collect();
        assert_eq!(names, [("b".into(), true, 0), ("c".into(), true, 0), ("a.txt".into(), false, 5)]);
        assert_eq!(list_dir(&root, "saves/b/../").len(), 3, "volta dentro da pasta vale");
        assert_eq!(list_dir(&root, "").len(), 1);
    }

    #[test]
    fn worlds_newest_first_and_icon_only_when_present() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        fs::create_dir_all(saves.join("velho")).unwrap();
        fs::create_dir_all(saves.join("novo")).unwrap();
        fs::write(saves.join("solto.dat"), "x").unwrap();
        touch(&saves.join("novo/icon.png"), 10);
        let set = |dir: &str, at: u64| {
            let mut o = fs::File::options();
            // No Windows uma pasta só abre com FILE_FLAG_BACKUP_SEMANTICS e escrita; no Unix só para leitura.
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::custom_flags(o.write(true), 0x0200_0000);
            #[cfg(not(windows))]
            o.read(true);
            o.open(saves.join(dir)).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        };
        set("velho", 1_000);
        set("novo", 2_000);
        let w = worlds_in(&saves);
        assert_eq!(w.iter().map(|w| w.folder.as_str()).collect::<Vec<_>>(), ["novo", "velho"]);
        assert_eq!(w[0].icon.as_deref(), Some(saves.join("novo/icon.png").as_path()));
        assert_eq!(w[1].icon, None);
        assert_eq!(w[0].last_played, 2_000_000.0);
        assert!(worlds_in(&tmp.path().join("nada")).is_empty());
    }

    #[test]
    fn remove_world_ignores_separators() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        fs::create_dir_all(saves.join("a/b")).unwrap();
        let removed = std::sync::Mutex::new(Vec::new());
        let trash = |p: &Path| {
            removed.lock().unwrap().push(p.to_path_buf());
            Ok(())
        };
        for bad in ["a/b", "a\\b", "..", ".", "", "C:", "C:a", "a:b"] {
            remove_world_in(&saves, bad, &trash).unwrap();
        }
        assert!(removed.lock().unwrap().is_empty());
        remove_world_in(&saves, "a", &trash).unwrap();
        assert_eq!(*removed.lock().unwrap(), [saves.join("a")]);
        let failing = |_: &Path| Err("preso".to_string());
        let e = remove_world_in(&saves, "a", &failing).unwrap_err();
        assert_eq!(serde_json::to_value(&e).unwrap()["title"], "Não foi possível excluir o mundo");
    }

    #[test]
    fn version_change_needs_the_game_closed() {
        assert!(changes_version(&json!({ "mcVersion": "1.20.1" })));
        assert!(changes_version(&json!({ "loader": "fabric" })));
        assert!(changes_version(&json!({ "loaderVersion": null })));
        assert!(!changes_version(&json!({ "name": "x" })));
        assert!(!changes_version(&json!({})));
    }

    #[test]
    fn export_name_drops_forbidden_characters() {
        assert_eq!(export_name("Meu: pack/<1>?", "1.0"), "Meu pack1-1.0.mrpack");
    }
}
