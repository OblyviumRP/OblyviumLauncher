//! A aba de conteúdo do perfil, as capturas e o log (`electron.ts:736-832`). Busca, instalação e `.oblyvium`
//! ficam mais abaixo (Task 8).

use crate::commands::{self, AppState, UserErr};
use crate::play::{self, lock};
use launcher_core::modrinth::{self, Target, Version};
use launcher_core::profile_content::{self as pc, describe, ContentError, Kind};
use launcher_core::instances::store;
use launcher_core::{download, instance};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use launcher_core::additions::{self, Counts, Include, ServerTag};
use launcher_core::curseforge::{self, CfFile};
use launcher_core::distro::{Distribution, Server};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::ipc::Channel;

const NOT_FOUND: &str = "Servidor não encontrado";
const MODPACK_NOT_FOUND: &str = "Modpack não encontrado";
const MODPACK_GONE: &str = "Este modpack foi apagado.";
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
    let (text, var) = e.user_template();
    UserErr::new(title, text).with_title_var(var)
}

/// O modpack dos jogadores, ou "Modpack não encontrado" (o `inst` da 5.x).
pub(crate) fn modpack(data: &Path, id: &str) -> Result<store::Instance, UserErr> {
    store::get(data, id).ok_or_else(|| UserErr::new(MODPACK_NOT_FOUND, MODPACK_GONE))
}

/// `instTarget`: vanilla não tem loader.
pub(crate) fn modpack_target(i: &store::Instance) -> Target {
    Target { game_version: i.mc_version.clone(), loader: (i.loader != "vanilla").then(|| i.loader.clone()) }
}

/// A pasta do jogo de um servidor e perfil, ou de um modpack (o `gameDir` da 5.x).
pub(crate) fn game_dir_of(state: &AppState, server_id: &str, profile_id: &str) -> Result<PathBuf, UserErr> {
    let data = play::data_dir(state)?;
    if store::is_id(server_id) {
        return store::game_dir(&data, server_id).map_err(|_| UserErr::new(MODPACK_NOT_FOUND, MODPACK_GONE));
    }
    instance::game_dir(&data, profile_id, server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))
}

/// Versão do Minecraft e loader do servidor (`getServerTarget`) ou do modpack (`instTarget`).
pub(crate) fn target_of(state: &AppState, server_id: &str) -> Result<Target, UserErr> {
    if store::is_id(server_id) {
        return Ok(modpack_target(&modpack(&play::data_dir(state)?, server_id)?));
    }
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
    let _turn = content.install.lock().await;
    let _hold = play::hold(&state, "Feche o jogo e tente de novo.")?;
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
    crate::instances::allow_images(&app, found.iter().map(|(_, p)| p.as_path()));
    Ok(found.into_iter().map(|(name, path)| Screenshot { name, path }).collect())
}

#[tauri::command(async)]
pub fn latest_log(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Option<String>, UserErr> {
    let file = game_dir_of(&state, &server_id, &profile_id)?.join("logs").join("latest.log");
    Ok(fs::read(file).ok().map(|b| log_tail(&String::from_utf8_lossy(&b))))
}

/// Log ao mclo.gs sem os tokens das contas e com a pasta do usuário trocada por `~`.
#[tauri::command]
pub async fn share_log(app: AppHandle, state: State<'_, AppState>, text: String) -> Result<String, UserErr> {
    let clean = launcher_core::mclogs::clean(&text, &crate::crash::redactor(&commands::lock(&state)));
    let client = launcher_core::download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(SHARE_FAILED, e))?;
    launcher_core::mclogs::upload(&client, launcher_core::mclogs::API, &clean).await.map_err(|e| UserErr::new(SHARE_FAILED, e))
}

const SHARE_FAILED: &str = "Não foi possível compartilhar o log";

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
    let paths = picked.into_iter().map(|f| f.into_path()).collect::<Result<Vec<_>, _>>().map_err(|e| UserErr::new("Não foi possível adicionar os arquivos", e.to_string()))?;
    copy_into(&dir, kind, &paths)
}

/// Arquivos arrastados para a área "Seus mods" (ou shaders, resource packs) da tela do modpack.
#[tauri::command(async)]
pub fn add_content_files(state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, files: Vec<PathBuf>) -> Result<usize, UserErr> {
    copy_into(&game_dir_of(&state, &server_id, &profile_id)?, kind, &files)
}

/// Copia para a pasta do tipo, por cima do que tiver o mesmo nome. Só arquivos com a extensão do tipo: os caminhos vêm da tela.
fn copy_into(game_dir: &Path, kind: Kind, files: &[PathBuf]) -> Result<usize, UserErr> {
    let ext = if kind == Kind::Mod { "jar" } else { "zip" };
    let dest = pc::folder(game_dir, kind);
    let fail = |e: std::io::Error, p: &Path| err("Não foi possível adicionar os arquivos", ContentError::io(&e, p));
    fs::create_dir_all(&dest).map_err(|e| fail(e, &dest))?;
    let mut count = 0;
    for src in files {
        let ok = src.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) && src.is_file();
        let Some(name) = src.file_name().filter(|_| ok) else { continue };
        fs::copy(src, dest.join(name)).map_err(|e| fail(e, src))?;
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

const LOADERS: [&str; 4] = ["fabric", "forge", "neoforge", "quilt"];

/// `SearchHit` do contrato.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HitView {
    id: String,
    slug: String,
    title: String,
    author: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
    follows: u64,
    updated: Option<String>,
    categories: Vec<String>,
    installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    hits: Vec<HitView>,
    total: u64,
    page_size: u64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct GalleryItem {
    url: String,
    title: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct CompatibleRef {
    id: String,
    number: String,
    date: Option<String>,
}

/// `ProjectDetails` do contrato, com o corpo cru: a tela monta o `bodyHtml` (`richtext.ts`).
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    id: String,
    slug: String,
    title: String,
    description: String,
    body: String,
    icon_url: Option<String>,
    downloads: u64,
    follows: u64,
    updated: Option<String>,
    categories: Vec<String>,
    gallery: Vec<GalleryItem>,
    license: Option<String>,
    source_url: Option<String>,
    source: &'static str,
    page_url: String,
    #[serde(rename = "type")]
    kind: String,
    installed: bool,
    compatible_version: Option<CompatibleRef>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchArgs {
    query: String,
    #[serde(rename = "type")]
    kind: String,
    source: String,
    categories: Vec<String>,
    sort: String,
    offset: u64,
}

#[derive(Serialize)]
pub struct ExportView {
    file: String,
    counts: Counts,
}

/// `AdditionsInfo` do contrato.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdditionsInfoView {
    server_id: String,
    server_name: String,
    available: bool,
    minecraft: Option<String>,
    mc_mismatch: bool,
    counts: Counts,
}

/// O `x || null` da 5.x: texto vazio também vira `null`.
fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn without_loaders(c: Vec<String>) -> Vec<String> {
    c.into_iter().filter(|c| !LOADERS.contains(&c.as_str())).collect()
}

fn https_gallery(list: &Value) -> Vec<GalleryItem> {
    list.as_array()
        .map(|a| a.iter().filter(|g| g["url"].as_str().is_some_and(|u| u.starts_with("https:"))).map(|g| GalleryItem { url: s(&g["url"]), title: g["title"].as_str().map(str::to_string) }).collect())
        .unwrap_or_default()
}

fn modrinth_hit(h: &Value, installed: &HashSet<String>, modpack: bool) -> HitView {
    let id = s(&h["project_id"]);
    let categories = strings(&h["categories"]);
    HitView {
        installed: installed.contains(&id),
        id,
        slug: s(&h["slug"]),
        title: s(&h["title"]),
        author: s(&h["author"]),
        description: s(&h["description"]),
        icon_url: text(&h["icon_url"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        follows: h["follows"].as_u64().unwrap_or(0),
        updated: h["date_modified"].as_str().map(str::to_string),
        categories: if modpack { without_loaders(categories) } else { categories },
    }
}

fn cf_installed(m: &Value, installed: &HashSet<String>) -> bool {
    let id = curseforge::to_id(m["id"].as_u64().unwrap_or(0));
    installed.contains(&id) || installed.contains(&format!("slug:{}", s(&m["slug"]).to_lowercase()))
}

fn curseforge_hit(m: &Value, installed: &HashSet<String>) -> HitView {
    HitView {
        id: curseforge::to_id(m["id"].as_u64().unwrap_or(0)),
        slug: s(&m["slug"]),
        title: s(&m["name"]),
        author: s(&m["authors"][0]["name"]),
        description: s(&m["summary"]),
        icon_url: text(&m["logo"]["thumbnailUrl"]),
        downloads: m["downloadCount"].as_u64().unwrap_or(0),
        follows: m["thumbsUpCount"].as_u64().unwrap_or(0),
        updated: m["dateModified"].as_str().map(str::to_string),
        categories: m["categories"].as_array().map(|a| a.iter().map(|c| s(&c["name"])).collect()).unwrap_or_default(),
        installed: cf_installed(m, installed),
    }
}

/// A página de um projeto da Modrinth. `kind` é o tipo do contrato (`mod`, `resourcepack`, `shader` ou `modpack`).
fn modrinth_page(p: &modrinth::Project, kind: &str, installed: bool, version: Option<&Version>) -> ProjectView {
    let r = &p.rest;
    let get = |k: &str| r.get(k).unwrap_or(&Value::Null);
    let modpack = kind == "modpack";
    let categories = strings(get("categories"));
    let license = get("license");
    ProjectView {
        id: p.id.clone(),
        slug: p.slug.clone(),
        title: p.title.clone(),
        description: s(get("description")),
        body: s(get("body")),
        icon_url: text(get("icon_url")),
        downloads: get("downloads").as_u64().unwrap_or(0),
        follows: get("followers").as_u64().unwrap_or(0),
        updated: get("updated").as_str().map(str::to_string),
        categories: if modpack { without_loaders(categories) } else { categories },
        gallery: https_gallery(get("gallery")),
        license: license["name"].as_str().or(license["id"].as_str()).map(str::to_string),
        source_url: get("source_url").as_str().map(str::to_string),
        source: "modrinth",
        page_url: format!("https://modrinth.com/{}/{}", if modpack { "modpack" } else { "project" }, p.slug),
        kind: kind.to_string(),
        installed,
        compatible_version: version.map(|v| CompatibleRef {
            id: v.id.clone(),
            number: if modpack {
                format!("{} · {} · {}", v.version_number, v.game_versions.first().map_or("", String::as_str), v.loaders.join(", "))
            } else {
                v.version_number.clone()
            },
            date: v.date_published.clone(),
        }),
    }
}

fn curseforge_page(m: &Value, kind: Kind, body: String, installed: bool, file: Option<&CfFile>) -> ProjectView {
    let slug = s(&m["slug"]);
    ProjectView {
        id: curseforge::to_id(m["id"].as_u64().unwrap_or(0)),
        title: s(&m["name"]),
        description: s(&m["summary"]),
        body,
        icon_url: text(&m["logo"]["thumbnailUrl"]),
        downloads: m["downloadCount"].as_u64().unwrap_or(0),
        follows: m["thumbsUpCount"].as_u64().unwrap_or(0),
        updated: m["dateModified"].as_str().map(str::to_string),
        categories: m["categories"].as_array().map(|a| a.iter().map(|c| s(&c["name"])).collect()).unwrap_or_default(),
        gallery: https_gallery(&m["screenshots"]),
        license: None,
        source_url: text(&m["links"]["sourceUrl"]),
        source: "curseforge",
        page_url: text(&m["links"]["websiteUrl"]).unwrap_or_else(|| format!("https://www.curseforge.com/minecraft/mc-mods/{slug}")),
        kind: modrinth::kind_name(kind).to_string(),
        installed,
        compatible_version: file.map(|f| CompatibleRef { id: f.id.to_string(), number: f.display_name.clone(), date: Some(f.file_date.clone()).filter(|d| !d.is_empty()) }),
        slug,
    }
}

fn export_name(server_name: &str) -> String {
    let clean: String = server_name.chars().filter(|c| !"<>:\"/\\|?*".contains(*c)).collect();
    format!("{clean}-adicoes{}", additions::EXTENSION)
}

/// O tipo do contrato a partir do `project_type` da Modrinth (a 5.x cai em `mod` no que não conhece).
fn contract_kind(project_type: &str) -> Kind {
    match project_type {
        "shader" => Kind::Shader,
        "resourcepack" => Kind::ResourcePack,
        _ => Kind::Mod,
    }
}

fn parse_kind(kind: &str) -> Option<Kind> {
    serde_json::from_value(Value::String(kind.to_string())).ok()
}

/// O `selectedTarget` da 5.x: o modpack escolhido, ou o servidor e o perfil selecionados.
struct Selected {
    /// `None` num modpack: sem lista de bloqueio e sem os mods do modpack do servidor.
    server: Option<(Arc<Distribution>, String)>,
    data: PathBuf,
    dir: PathBuf,
    target: Target,
    blocklist: HashSet<String>,
}

impl Selected {
    fn server(&self) -> Option<&Server> {
        self.server.as_ref().map(|(d, id)| d.server(id).expect("conferido em selected"))
    }

    /// Os projetos do modpack do servidor (`getPackProjects`); vazio num modpack dos jogadores.
    async fn pack(&self, m: &modrinth::Modrinth, cf: &curseforge::CurseForge, strict: bool, packs: &describe::PackCache) -> Result<HashSet<String>, ContentError> {
        match self.server() {
            Some(s) => describe::modpack_projects(m, cf, s, &self.data.join("common"), &self.dir, strict, packs).await,
            None => Ok(HashSet::new()),
        }
    }
}

fn selected(state: &AppState) -> Result<Selected, UserErr> {
    let gone = || UserErr::new(NOT_FOUND, GONE);
    let data = play::data_dir(state)?;
    let chosen = commands::lock(state).selected_instance().map(str::to_string);
    if let Some(id) = chosen {
        let i = modpack(&data, &id)?;
        let dir = store::game_dir(&data, &id).map_err(|_| UserErr::new(MODPACK_NOT_FOUND, MODPACK_GONE))?;
        return Ok(Selected { server: None, data, dir, target: modpack_target(&i), blocklist: HashSet::new() });
    }
    let distro = commands::distro(state).ok_or_else(gone)?;
    let server_id = commands::lock(state).selected_server().map(str::to_string).ok_or_else(gone)?;
    let server = distro.server(&server_id).ok_or_else(gone)?;
    let (target, blocklist) = (modrinth::server_target(server), modrinth::blocklist(server));
    let profile = commands::lock(state).profiles(&server_id).selected;
    let dir = instance::game_dir(&data, &profile, &server_id).ok_or_else(gone)?;
    Ok(Selected { server: Some((distro, server_id)), data, dir, target, blocklist })
}

/// Projetos da Modrinth que já viraram modpack aqui (`instCache.some(i => i.source?.projectId === id)`).
fn installed_modpacks(state: &AppState) -> HashSet<String> {
    let Ok(data) = play::data_dir(state) else { return HashSet::new() };
    store::list(&data).into_iter().filter_map(|i| i.source?.get("projectId")?.as_str().map(str::to_string)).collect()
}

#[tauri::command]
pub async fn content_categories(state: State<'_, AppState>, kind: String, source: String) -> Result<Vec<String>, String> {
    let got = if source == "curseforge" {
        match parse_kind(&kind) {
            Some(k) => state.curseforge.categories(k).await,
            None => return Ok(Vec::new()),
        }
    } else {
        state.modrinth.categories(&kind).await
    };
    Ok(got.unwrap_or_default())
}

#[tauri::command]
pub async fn content_search(state: State<'_, AppState>, content: State<'_, ContentState>, o: SearchArgs) -> Result<SearchView, UserErr> {
    const TITLE: &str = "Busca indisponível";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    if o.kind == "modpack" && o.source == "curseforge" {
        let res = cf.search_modpacks(&o.query, &o.sort, o.offset).await.map_err(|e| err(TITLE, e))?;
        let installed = installed_modpacks(&state);
        let hits = res.hits.iter().map(|h| curseforge_hit(h, &installed)).collect();
        return Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE });
    }
    if o.kind == "modpack" {
        let res = m.search_modpacks(&o.query, &o.categories, &o.sort, o.offset).await.map_err(|e| err(TITLE, e))?;
        let installed = installed_modpacks(&state);
        let hits = res.hits.iter().map(|h| modrinth_hit(h, &installed, true)).collect();
        return Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE });
    }
    let kind = parse_kind(&o.kind).ok_or_else(|| UserErr::new(TITLE, format!("tipo desconhecido: {}", o.kind)))?;
    let sel = selected(&state)?;
    let (target, blocklist) = (&sel.target, &sel.blocklist);
    let (pack, installed) = tokio::join!(sel.pack(m, cf, false, &content.packs), describe::installed_projects(m, cf, &sel.dir));
    // Leniente como o getPackProjects(s, false) da 5.x: sem a lista, a busca segue sem marcar os do modpack.
    let pack = pack.unwrap_or_default();
    let installed = installed.unwrap_or_default();
    let search = modrinth::Search { query: &o.query, kind, categories: &o.categories, sort: &o.sort, offset: o.offset };
    if o.source == "curseforge" {
        let res = cf.search(&search, target, blocklist, &pack).await.map_err(|e| err(TITLE, e))?;
        let hits = res.hits.iter().map(|h| curseforge_hit(h, &installed)).collect();
        return Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE });
    }
    let res = m.search(&search, target, blocklist, &pack).await.map_err(|e| err(TITLE, e))?;
    let hits = res.hits.iter().map(|h| modrinth_hit(h, &installed, false)).collect();
    Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE })
}

#[tauri::command]
pub async fn content_project(state: State<'_, AppState>, id_or_slug: String) -> Result<ProjectView, UserErr> {
    const TITLE: &str = "Projeto indisponível";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    let sel = selected(&state)?;
    let target = &sel.target;
    if curseforge::is_id(&id_or_slug) {
        let project = cf.project(&id_or_slug).await.map_err(|e| err(TITLE, e))?;
        if project["classId"].as_u64() == Some(curseforge::modpack::MODPACK_CLASS) {
            let (body, file) = tokio::join!(cf.description(&id_or_slug), cf.modpack_file(&id_or_slug));
            let installed = installed_modpacks(&state).contains(&id_or_slug);
            let mut page = curseforge_page(&project, Kind::Mod, body.unwrap_or_default(), installed, file.ok().flatten().as_ref());
            page.kind = "modpack".into();
            return Ok(page);
        }
        let kind = curseforge::kind_of(&project).unwrap_or(Kind::Mod);
        let (installed, body, file) = tokio::join!(
            describe::installed_projects(m, cf, &sel.dir),
            cf.description(&id_or_slug),
            cf.compatible_file(&id_or_slug, kind, target)
        );
        let installed = cf_installed(&project, &installed.unwrap_or_default());
        return Ok(curseforge_page(&project, kind, body.unwrap_or_default(), installed, file.ok().flatten().as_ref()));
    }
    let p = m.project(&id_or_slug).await.map_err(|e| err(TITLE, e))?;
    if p.project_type == "modpack" {
        let ver = m.modpack_version(&p.id).await.ok().flatten();
        let installed = installed_modpacks(&state).contains(&p.id);
        return Ok(modrinth_page(&p, "modpack", installed, ver.as_ref()));
    }
    let kind = contract_kind(&p.project_type);
    let (installed, ver) = tokio::join!(describe::installed_projects(m, cf, &sel.dir), m.compatible_version(&p.id, modrinth::kind_name(kind), target));
    let installed = installed.unwrap_or_default().contains(&p.id);
    Ok(modrinth_page(&p, modrinth::kind_name(kind), installed, ver.ok().flatten().as_ref()))
}

#[tauri::command]
pub async fn content_install(state: State<'_, AppState>, content: State<'_, ContentState>, project_id: String) -> Result<(), UserErr> {
    const TITLE: &str = "Não foi possível instalar";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    let sel = selected(&state)?;
    let (target, blocklist) = (&sel.target, &sel.blocklist);
    let _turn = content.install.lock().await;
    let _hold = play::hold(&state, "Feche o jogo e tente de novo.")?;
    let pack = sel.pack(m, cf, true, &content.packs).await.map_err(|e| err(TITLE, e))?;
    let installed = describe::installed_projects(m, cf, &sel.dir).await.map_err(|e| err(TITLE, e))?;
    let done = if curseforge::is_id(&project_id) {
        cf.install(m, &project_id, target, &sel.dir, &installed, blocklist, &pack).await
    } else {
        m.install(&project_id, target, &sel.dir, &installed, blocklist, &pack).await
    };
    done.map(|_| ()).map_err(|e| err(TITLE, e))
}

fn additions_err(title: &str, e: additions::AdditionsError) -> UserErr {
    UserErr::new(title, e.user_message())
}

#[tauri::command]
pub async fn export_additions(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    include: Include,
    title: String,
) -> Result<Option<ExportView>, UserErr> {
    let d = commands::distro(&state).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let server = d.server(&server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let name = server.raw["name"].as_str().unwrap_or(&server_id).to_string();
    let tag = ServerTag { id: server_id.clone(), name: Some(name.clone()), minecraft: Some(server.mc_version().to_string()) };
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let mut dialog = app.dialog().file().set_title(title).set_file_name(export_name(&name)).add_filter("Oblyvium", &["oblyvium"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let Some(dest) = dialog.blocking_save_file() else { return Ok(None) };
    let dest = dest.into_path().map_err(|e| UserErr::new("Não foi possível exportar as adições", e.to_string()))?;
    let counts = additions::export_file(&state.modrinth, &dir, &tag, &dest, &include).await.map_err(|e| additions_err("Não foi possível exportar as adições", e))?;
    Ok(Some(ExportView { file: dest.to_string_lossy().into_owned(), counts }))
}

#[tauri::command(async)]
pub fn pick_additions(app: AppHandle, title: String) -> Option<String> {
    let mut dialog = app.dialog().file().set_title(title).add_filter("Oblyvium", &["oblyvium"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    dialog.blocking_pick_file().and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn describe_additions(state: State<'_, AppState>, file: String) -> Result<AdditionsInfoView, UserErr> {
    let d = additions::describe(Path::new(&file)).map_err(|e| additions_err("Pacote inválido", e))?;
    let distro = commands::distro(&state);
    let target = distro.as_ref().and_then(|x| x.server(&d.server.id));
    Ok(AdditionsInfoView {
        server_name: target.and_then(|t| t.raw["name"].as_str().map(str::to_string)).or(d.server.name.clone()).unwrap_or_else(|| d.server.id.clone()),
        available: target.is_some_and(|t| t.raw["mobile"].is_null()),
        mc_mismatch: match (target, &d.server.minecraft) {
            (Some(t), Some(mc)) => t.mc_version() != mc,
            _ => false,
        },
        minecraft: d.server.minecraft,
        counts: d.counts,
        server_id: d.server.id,
    })
}

#[tauri::command]
pub async fn import_additions(app: AppHandle, state: State<'_, AppState>, file: String, events: Channel<u32>) -> Result<String, UserErr> {
    const TITLE: &str = "Não foi possível importar as adições";
    let path = PathBuf::from(&file);
    let d = additions::describe(&path).map_err(|e| additions_err(TITLE, e))?;
    let server_id = d.server.id;
    commands::distro(&state).and_then(|x| x.server(&server_id).map(|_| ())).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let _hold = play::hold(&state, "Feche o jogo antes de importar as adições.")?;
    let profile = commands::lock(&state).profiles(&server_id).selected;
    let dir = game_dir_of(&state, &server_id, &profile)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(TITLE, e))?;
    let progress = |p: download::engine::Progress| {
        let pct = p.done.saturating_mul(100).checked_div(p.total).unwrap_or(0).min(100) as u32;
        let _ = events.send(pct);
    };
    additions::import_file(&client, &dir, &path, &AtomicBool::new(false), &progress).await.map_err(|e| additions_err(TITLE, e))?;
    Ok(server_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn dropped_files_land_in_the_type_folder_and_others_are_skipped() {
        let src = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        let (jar, txt) = (src.path().join("Sodium.JAR"), src.path().join("leia.txt"));
        fs::write(&jar, b"mod").unwrap();
        fs::write(&txt, b"x").unwrap();
        let n = copy_into(game.path(), Kind::Mod, &[jar, txt, src.path().join("sumiu.jar")]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(fs::read(pc::folder(game.path(), Kind::Mod).join("Sodium.JAR")).unwrap(), b"mod");
    }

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
    fn errors_with_a_title_go_as_template_and_vars_like_5x() {
        let e = err("Erro", ContentError::new(launcher_core::profile_content::error::Code::AlreadyInstalled { title: "Iris".into() }, ""));
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["message"], "{title} já está instalado neste perfil.");
        assert_eq!(v["vars"]["title"], "Iris");
        let plain = serde_json::to_value(err("Erro", ContentError::new(launcher_core::profile_content::error::Code::RateLimited, ""))).unwrap();
        assert!(plain.get("vars").is_none());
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

    use serde_json::json;
    use std::collections::HashSet;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn modrinth_hit_matches_electron() {
        let h = json!({ "project_id": "AAA", "slug": "sodium", "title": "Sodium", "author": "jelly", "description": "rápido",
            "icon_url": "", "downloads": 10, "follows": 2, "date_modified": "2026-01-01T00:00:00Z", "categories": ["fabric", "optimization"] });
        let v = serde_json::to_value(modrinth_hit(&h, &set(&["AAA"]), false)).unwrap();
        assert_eq!(v, json!({ "id": "AAA", "slug": "sodium", "title": "Sodium", "author": "jelly", "description": "rápido", "iconUrl": null,
            "downloads": 10, "follows": 2, "updated": "2026-01-01T00:00:00Z", "categories": ["fabric", "optimization"], "installed": true }));
        let pack = modrinth_hit(&h, &set(&[]), true);
        assert_eq!(pack.categories, ["optimization"], "modpack esconde os loaders");
        assert!(!pack.installed);
    }

    #[test]
    fn curseforge_hit_matches_electron() {
        let m = json!({ "id": 101, "slug": "JEI", "name": "JEI", "authors": [{ "name": "mezz" }], "summary": "itens",
            "logo": { "thumbnailUrl": "https://media.forgecdn.net/x.png" }, "downloadCount": 5, "thumbsUpCount": 1,
            "dateModified": "2026-02-02T00:00:00Z", "categories": [{ "name": "Utilidade" }] });
        let v = serde_json::to_value(curseforge_hit(&m, &set(&["slug:jei"]))).unwrap();
        assert_eq!(v, json!({ "id": "cf:101", "slug": "JEI", "title": "JEI", "author": "mezz", "description": "itens",
            "iconUrl": "https://media.forgecdn.net/x.png", "downloads": 5, "follows": 1, "updated": "2026-02-02T00:00:00Z",
            "categories": ["Utilidade"], "installed": true }));
        let bare = curseforge_hit(&json!({ "id": 7, "slug": "x", "name": "X" }), &set(&[]));
        assert_eq!((bare.author.as_str(), bare.description.as_str(), bare.downloads, bare.icon_url.clone()), ("", "", 0, None));
    }

    #[test]
    fn modrinth_project_page() {
        let p: modrinth::Project = serde_json::from_value(json!({ "id": "AAA", "slug": "iris", "title": "Iris", "project_type": "shader",
            "description": "d", "body": "# Iris", "icon_url": null, "downloads": 3, "followers": 4, "updated": "2026-03-03",
            "categories": ["fabric"], "license": { "id": "LGPL-3.0", "name": "" }, "source_url": "https://github.com/x",
            "gallery": [{ "url": "https://cdn.modrinth.com/a.png", "title": "A" }, { "url": "http://inseguro/b.png" }] })).unwrap();
        let ver: Version = serde_json::from_value(json!({ "id": "v1", "project_id": "AAA", "version_number": "1.7", "files": [], "date_published": "2026-03-01" })).unwrap();
        let page = modrinth_page(&p, "shader", false, Some(&ver));
        let v = serde_json::to_value(&page).unwrap();
        assert_eq!(v["type"], "shader");
        assert_eq!(v["body"], "# Iris");
        assert_eq!(v["follows"], 4);
        assert_eq!(v["license"], "", "nome vazio fica vazio: o ?? da 5.x só pula null");
        assert_eq!(v["gallery"], json!([{ "url": "https://cdn.modrinth.com/a.png", "title": "A" }]));
        assert_eq!(v["pageUrl"], "https://modrinth.com/project/iris");
        assert_eq!(v["source"], "modrinth");
        assert_eq!(v["compatibleVersion"], json!({ "id": "v1", "number": "1.7", "date": "2026-03-01" }));
    }

    #[test]
    fn modpack_page_number_lists_game_and_loaders() {
        let p: modrinth::Project = serde_json::from_value(json!({ "id": "P", "slug": "pack", "title": "Pack", "project_type": "modpack",
            "categories": ["forge", "adventure"] })).unwrap();
        let ver: Version = serde_json::from_value(json!({ "id": "v", "project_id": "P", "version_number": "2.0", "files": [],
            "game_versions": ["1.20.1"], "loaders": ["forge", "fabric"] })).unwrap();
        let v = serde_json::to_value(modrinth_page(&p, "modpack", false, Some(&ver))).unwrap();
        assert_eq!(v["compatibleVersion"]["number"], "2.0 · 1.20.1 · forge, fabric");
        assert_eq!(v["categories"], json!(["adventure"]));
        assert_eq!(v["pageUrl"], "https://modrinth.com/modpack/pack");
        assert_eq!(v["license"], Value::Null);
    }

    #[test]
    fn curseforge_project_page() {
        let m = json!({ "id": 101, "slug": "jei", "name": "JEI", "summary": "s", "classId": 6,
            "links": { "websiteUrl": "", "sourceUrl": "https://github.com/jei" },
            "screenshots": [{ "url": "https://media.forgecdn.net/s.png", "title": "S" }, { "url": "ftp://x" }] });
        let file: launcher_core::curseforge::CfFile = serde_json::from_value(json!({ "id": 1000, "modId": 101, "displayName": "JEI 1.0",
            "fileName": "jei.jar", "isAvailable": true, "releaseType": 1, "fileDate": "2026-04-04T00:00:00Z" })).unwrap();
        let v = serde_json::to_value(curseforge_page(&m, Kind::Mod, "<p>oi</p>".into(), true, Some(&file))).unwrap();
        assert_eq!(v["id"], "cf:101");
        assert_eq!(v["license"], Value::Null);
        assert_eq!(v["pageUrl"], "https://www.curseforge.com/minecraft/mc-mods/jei");
        assert_eq!(v["sourceUrl"], "https://github.com/jei");
        assert_eq!(v["gallery"], json!([{ "url": "https://media.forgecdn.net/s.png", "title": "S" }]));
        assert_eq!(v["compatibleVersion"], json!({ "id": "1000", "number": "JEI 1.0", "date": "2026-04-04T00:00:00Z" }));
        assert_eq!((v["body"].as_str(), v["type"].as_str(), v["installed"].as_bool()), (Some("<p>oi</p>"), Some("mod"), Some(true)));
    }

    #[test]
    fn export_name_strips_forbidden_characters() {
        assert_eq!(export_name("Oblyvium: RP <2>?"), "Oblyvium RP 2-adicoes.oblyvium");
    }
}
