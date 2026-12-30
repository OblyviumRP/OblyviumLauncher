//! Modpacks do CurseForge: zip com `manifest.json` (versão, loader, arquivos) e `overrides/`. Arquivo sem link de
//! download (o autor não libera para launchers) fica para o jogador baixar no navegador, como no Prism.

use super::{expected_hash, fingerprint, kind_of, mod_id_of, to_id, CfFile, CurseForge, RELEASE};
use crate::download::engine::{self, DlError, Options};
use crate::download::hash::{hex_of, Algo};
use crate::download::{Asset, Events};
use crate::instances::mrpack::{self, fetch_icon, io_err, join, MrpackError, MAX_FILES, MAX_INDEX};
use crate::instances::store::{self, Instance, NewInstance, IMPORTING};
use crate::instances::switch;
use crate::modrinth::{safe_file_name, Modrinth, SearchPage, PAGE_SIZE};
use crate::profile_content::{ContentError, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const MODPACK_CLASS: u64 = 4471;
const MANIFEST: &str = "manifest.json";
/// Lista do que falta baixar à mão, na pasta do modpack enquanto ele está marcado como importando.
pub(crate) const PENDING: &str = ".faltando.json";
/// Marca de troca de versão em andamento (a Tarefa de troca grava; restaurar apaga).
pub(crate) const SWITCHING: &str = ".trocando";
/// Arquivo na pasta Downloads maior que isso nem é conferido.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    /// `(projectID, fileID)` dos obrigatórios; os opcionais (`required: false`) ficam de fora.
    pub files: Vec<(u64, u64)>,
    pub overrides: String,
}

/// Um arquivo bloqueado para launchers, que o jogador baixa no navegador.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub project: String,
    pub file_name: String,
    pub page_url: String,
    /// `mods`, `resourcepacks` ou `shaderpacks`.
    pub folder: String,
    pub fingerprint: u64,
    /// Tamanho anunciado (0 se não veio): filtra a pasta Downloads antes de ler cada arquivo.
    #[serde(default)]
    pub size: u64,
    /// O hash anunciado (`algo:hex`): o fingerprint é só um filtro rápido de 32 bits, fácil de forjar.
    pub hash: String,
    /// `cf:<id>` do projeto do arquivo.
    #[serde(default)]
    pub project_id: String,
    /// Troca de versão: o projeto estava desligado, o arquivo chega como `.disabled`.
    #[serde(default)]
    pub disabled: bool,
}

pub struct Installed {
    pub instance: Instance,
    /// Vazio: o modpack já está pronto. Senão ele fica escondido até chegarem todos (`take_downloads`).
    pub missing: Vec<Missing>,
}

pub fn parse_manifest(v: &Value) -> Result<Manifest, MrpackError> {
    let mc_version = v["minecraft"]["version"].as_str().filter(|s| !s.is_empty()).ok_or(MrpackError::NotModpack)?;
    let loaders = v["minecraft"]["modLoaders"].as_array().cloned().unwrap_or_default();
    let primary = loaders.iter().find(|l| l["primary"] == true).or(loaders.first());
    let (loader, loader_version) = match primary.and_then(|l| l["id"].as_str()) {
        None => ("vanilla".to_string(), None),
        Some(id) => match id.split_once('-') {
            Some(("forge", ver)) => ("forge".to_string(), Some(ver.to_string())),
            Some(("fabric", ver)) => ("fabric".to_string(), Some(ver.to_string())),
            Some(("neoforge", ver)) => ("neoforge".to_string(), Some(ver.to_string())),
            Some(("quilt", _)) => return Err(MrpackError::UnsupportedLoader("Quilt".into())),
            _ => return Err(MrpackError::UnsupportedLoader(id.to_string())),
        },
    };
    let files = v["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["required"] != false)
        .map(|f| match (f["projectID"].as_u64(), f["fileID"].as_u64()) {
            (Some(p), Some(f)) => Ok((p, f)),
            _ => Err(MrpackError::NotModpack),
        })
        .collect::<Result<_, _>>()?;
    let overrides = v["overrides"].as_str().unwrap_or("overrides").to_string();
    if overrides.is_empty() || overrides.contains(['/', '\\']) || overrides == ".." {
        return Err(MrpackError::BadPath(overrides));
    }
    Ok(Manifest {
        name: v["name"].as_str().unwrap_or("Modpack").to_string(),
        version: v["version"].as_str().unwrap_or_default().to_string(),
        mc_version: mc_version.to_string(),
        loader,
        loader_version,
        files,
        overrides,
    })
}

fn folder_of(project: Option<&Value>) -> (Kind, &'static str) {
    match project.and_then(kind_of) {
        Some(Kind::ResourcePack) => (Kind::ResourcePack, "resourcepacks"),
        Some(Kind::Shader) => (Kind::Shader, "shaderpacks"),
        _ => (Kind::Mod, "mods"),
    }
}

impl CurseForge {
    /// Modpacks (classe 4471) de qualquer versão; a busca do CurseForge não passa de 10.000 resultados.
    pub async fn search_modpacks(&self, query: &str, sort: &str, offset: u64) -> Result<SearchPage, ContentError> {
        let mut q: Vec<(&str, String)> = vec![
            ("classId", MODPACK_CLASS.to_string()),
            ("sortField", super::sort_field(sort).to_string()),
            ("sortOrder", "desc".into()),
            ("index", offset.to_string()),
            ("pageSize", PAGE_SIZE.to_string()),
        ];
        if !query.is_empty() {
            q.push(("searchFilter", query.to_string()));
        }
        let res = self.get_raw("v1/mods/search", &q).await?;
        let hits = res["data"].as_array().cloned().unwrap_or_default();
        Ok(SearchPage { hits, total: res["pagination"]["totalCount"].as_u64().unwrap_or(0).min(super::MAX_RESULTS), offset })
    }

    /// Arquivos pelo id, de 1000 em 1000 (`POST v1/mods/files`).
    pub async fn files(&self, file_ids: &[u64]) -> Result<Vec<CfFile>, ContentError> {
        let mut out = Vec::new();
        for chunk in file_ids.chunks(1000) {
            let list = Self::array(self.post_data("v1/mods/files", &json!({ "fileIds": chunk })).await?, "v1/mods/files")?;
            out.extend(list.into_iter().filter_map(|f| serde_json::from_value(f).ok()));
        }
        Ok(out)
    }

    /// Arquivos disponíveis do modpack, do mais novo para o mais antigo.
    pub async fn modpack_files(&self, id: &str) -> Result<Vec<CfFile>, ContentError> {
        let id = mod_id_of(id)?;
        let list = Self::array(self.get_data(&format!("v1/mods/{id}/files"), &[("pageSize", "50".to_string())]).await?, "files")?;
        let mut files: Vec<CfFile> = list.into_iter().filter_map(|f| serde_json::from_value(f).ok()).filter(|f: &CfFile| f.is_available).collect();
        files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
        Ok(files)
    }

    /// A versão do modpack a instalar: disponível, release antes, depois a mais nova.
    pub async fn modpack_file(&self, id: &str) -> Result<Option<CfFile>, ContentError> {
        let files = self.modpack_files(id).await?;
        Ok(files.iter().find(|f| f.release_type == RELEASE).or(files.first()).cloned())
    }
}

/// Baixa o zip da versão escolhida, cria o modpack, baixa os arquivos liberados e copia os `overrides`.
/// Os bloqueados voltam em `missing` e o modpack fica escondido até o jogador trazer todos.
#[allow(clippy::too_many_arguments)]
pub async fn install(
    cf: &CurseForge,
    m: &Modrinth,
    client: &reqwest::Client,
    data: &Path,
    project_id: &str,
    file_id: Option<u64>,
    cancel: &AtomicBool,
    events: &Events<'_>,
) -> Result<Installed, MrpackError> {
    let project = cf.project(project_id).await.map_err(MrpackError::Content)?;
    if project["classId"].as_u64() != Some(MODPACK_CLASS) {
        return Err(MrpackError::NotModpack);
    }
    let file = match file_id {
        None => cf.modpack_file(project_id).await.map_err(MrpackError::Content)?,
        // Escolhida: tem de ser deste modpack e estar disponível.
        Some(id) => cf.files(&[id]).await.map_err(MrpackError::Content)?.into_iter().find(|f| f.id == id && f.is_available && Some(f.mod_id) == project["id"].as_u64()),
    }
    .ok_or(MrpackError::NotModpack)?;
    let url = cf.checked_url(&file, &project).map_err(MrpackError::Content)?;
    let (algo, hash) = expected_hash(&file).map_err(MrpackError::Content)?;
    let title = project["name"].as_str().unwrap_or("Modpack").to_string();
    let tmp = store::root(data).join(".baixando").join(format!("cf-{}.zip", file.id));
    (events.status)(&format!("Baixando {title}"));
    let result = async {
        m.download_checked(&url, &tmp, algo, &hash, &title).await.map_err(MrpackError::Content)?;
        let mut z = mrpack::open(&tmp)?;
        let manifest = parse_manifest(&read_manifest(&mut z)?)?;
        let icon = match project["logo"]["thumbnailUrl"].as_str().filter(|u| !u.is_empty()) {
            Some(u) => fetch_icon(client, u).await,
            None => None,
        };
        let source = json!({ "kind": "curseforge", "projectId": to_id(project["id"].as_u64().unwrap_or(0)), "fileId": file.id, "name": title, "version": file.display_name });
        let inst = store::create(
            data,
            NewInstance { name: &store::utf16_prefix(&title, 40), mc_version: &manifest.mc_version, loader: &manifest.loader, loader_version: manifest.loader_version.as_deref(), source: Some(source) },
        )?;
        let (dir, game_dir) = (store::dir(data, &inst.id)?, store::game_dir(data, &inst.id)?);
        if let Some((bytes, ext)) = &icon {
            let _ = store::set_icon_bytes(data, &inst.id, bytes, ext);
        }
        let filled = match fs::write(dir.join(IMPORTING), b"") {
            Ok(()) => fill(cf, client, &game_dir, &manifest, &mut z, cancel, events).await,
            Err(e) => Err(io_err(e)),
        };
        match filled {
            Ok(missing) if missing.is_empty() => {
                fs::remove_file(dir.join(IMPORTING)).map_err(io_err)?;
                Ok(Installed { instance: store::get(data, &inst.id).ok_or(MrpackError::NotFound)?, missing })
            }
            Ok(missing) => {
                fs::write(dir.join(PENDING), serde_json::to_vec(&missing).map_err(io_err)?).map_err(io_err)?;
                Ok(Installed { instance: store::get(data, &inst.id).ok_or(MrpackError::NotFound)?, missing })
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }
    .await;
    let _ = fs::remove_file(&tmp);
    result
}

pub(crate) fn read_manifest(z: &mut mrpack::Archive) -> Result<Value, MrpackError> {
    let entry = z.by_name(MANIFEST).map_err(|_| MrpackError::NotModpack)?;
    let mut raw = Vec::new();
    entry.take(MAX_INDEX + 1).read_to_end(&mut raw).map_err(io_err)?;
    if raw.len() as u64 > MAX_INDEX {
        return Err(MrpackError::TooBig(MANIFEST.into()));
    }
    let v: Value = serde_json::from_slice(&raw).map_err(|_| MrpackError::NotModpack)?;
    if v["files"].as_array().is_some_and(|f| f.len() > MAX_FILES) {
        return Err(MrpackError::PackTooBig);
    }
    Ok(v)
}

/// Os arquivos e os projetos do manifesto, pelo id.
async fn lookup(cf: &CurseForge, manifest: &Manifest) -> Result<(HashMap<u64, CfFile>, HashMap<u64, Value>), MrpackError> {
    let ids: Vec<u64> = manifest.files.iter().map(|(_, f)| *f).collect();
    let files = cf.files(&ids).await.map_err(MrpackError::Content)?.into_iter().map(|f| (f.id, f)).collect();
    let project_ids: Vec<u64> = manifest.files.iter().map(|(p, _)| *p).collect();
    let projects = cf.mods(&project_ids).await.map_err(MrpackError::Content)?.into_iter().filter_map(|p| Some((p["id"].as_u64()?, p))).collect();
    Ok((files, projects))
}

/// fileId → (pasta, nome) de cada arquivo do manifesto que o CurseForge ainda conhece.
pub(crate) async fn file_names(cf: &CurseForge, manifest: &Manifest) -> Result<HashMap<u64, (String, String)>, MrpackError> {
    let (files, projects) = lookup(cf, manifest).await?;
    Ok(manifest
        .files
        .iter()
        .filter_map(|(p, f)| {
            let (kind, folder) = folder_of(projects.get(p));
            let name = safe_file_name(files.get(f)?.file_name.as_deref(), kind).ok()?;
            Some((*f, (folder.to_string(), name.to_string())))
        })
        .collect())
}

/// Baixa os arquivos liberados e copia os overrides para `game_dir` (o modpack novo ou a pasta montada da troca).
pub(crate) async fn fill(cf: &CurseForge, client: &reqwest::Client, game_dir: &Path, manifest: &Manifest, z: &mut mrpack::Archive, cancel: &AtomicBool, events: &Events<'_>) -> Result<Vec<Missing>, MrpackError> {
    (events.status)("Baixando os arquivos do modpack");
    let (files, projects) = lookup(cf, manifest).await?;
    let (items, missing) = plan(cf, manifest, &files, &projects, game_dir)?;
    engine::download_all(client, &items, &Options::default(), cancel, events.progress).await.map_err(|e| match e {
        DlError::Cancelled => MrpackError::Cancelled,
        e => MrpackError::Download(e.to_string()),
    })?;
    (events.status)("Copiando as configurações do modpack");
    mrpack::copy_overrides(z, game_dir, &[&format!("{}/", manifest.overrides)])?;
    Ok(missing)
}

/// O que baixar (link liberado e conferido) e o que fica para o navegador (`downloadUrl` nulo).
fn plan(cf: &CurseForge, manifest: &Manifest, files: &HashMap<u64, CfFile>, projects: &HashMap<u64, Value>, game_dir: &Path) -> Result<(Vec<Asset>, Vec<Missing>), MrpackError> {
    let mut items = Vec::new();
    let mut missing = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Arquivo repetido no manifesto entra uma vez só.
    for (project_id, file_id) in manifest.files.iter().filter(|(_, f)| seen.insert(*f)) {
        let file = files.get(file_id).ok_or_else(|| MrpackError::Download(format!("O arquivo {file_id} sumiu do CurseForge.")))?;
        let project = projects.get(project_id);
        let (kind, folder) = folder_of(project);
        let name = safe_file_name(file.file_name.as_deref(), kind).map_err(MrpackError::Content)?;
        let path = join(game_dir, &format!("{folder}/{name}"))?;
        if file.download_url.is_none() {
            let (algo, hex) = expected_hash(file).map_err(MrpackError::Content)?;
            let slug = project.and_then(|p| p["slug"].as_str()).unwrap_or_default();
            let class = match folder {
                "resourcepacks" => "texture-packs",
                "shaderpacks" => "shaders",
                _ => "mc-mods",
            };
            missing.push(Missing {
                project: project.and_then(|p| p["name"].as_str()).unwrap_or(name).to_string(),
                file_name: name.to_string(),
                page_url: format!("https://www.curseforge.com/minecraft/{class}/{slug}/download/{file_id}"),
                folder: folder.to_string(),
                fingerprint: file.file_fingerprint,
                size: file.file_length,
                hash: format!("{}:{}", algo_name(algo), hex.to_ascii_lowercase()),
                project_id: to_id(*project_id),
                disabled: false,
            });
            continue;
        }
        let empty = Value::Null;
        let url = cf.checked_url(file, project.unwrap_or(&empty)).map_err(MrpackError::Content)?;
        let (algo, hash) = expected_hash(file).map_err(MrpackError::Content)?;
        items.push(Asset { url, path, size: None, hash: Some((algo, hash)) });
    }
    Ok((items, missing))
}

/// O que ainda falta de um modpack que esperava downloads manuais (vazio se não há nada pendente).
pub fn pending(data: &Path, id: &str) -> Vec<Missing> {
    let Ok(dir) = store::dir(data, id) else { return Vec::new() };
    fs::read(dir.join(PENDING)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Confere os `.jar`/`.zip` da pasta `downloads` pelo fingerprint do CurseForge e move os que faltam para a pasta
/// certa. Quando chega o último, o modpack aparece. Devolve o que ainda falta.
pub fn take_downloads(data: &Path, id: &str, downloads: &Path) -> Result<Vec<Missing>, MrpackError> {
    let dir = store::dir(data, id)?;
    let file = dir.join(PENDING);
    let mut left: Vec<Missing> = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io_err)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !dir.join(IMPORTING).exists() && !dir.join(SWITCHING).exists() => return Ok(Vec::new()),
        Err(e) => return Err(io_err(e)),
    };
    if left.is_empty() {
        return finish_pending(data, id, &dir);
    }
    let game_dir = store::game_dir(data, id)?;
    for entry in fs::read_dir(downloads).map_err(io_err)?.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        // `symlink_metadata`: atalho não conta como arquivo (não segue para fora da pasta Downloads).
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        let len = meta.len();
        let sized = left.iter().any(|m| m.size == 0 || m.size == len);
        if !meta.file_type().is_file() || len > MAX_DOWNLOAD || !sized || !matches!(ext.as_deref(), Some("jar" | "zip")) {
            continue;
        }
        // Arquivo ainda preso (antivírus, download acabando): tenta de novo na próxima conferência.
        let Ok(bytes) = fs::read(&path) else { continue };
        let print = u64::from(fingerprint(&bytes));
        let Some(i) = left.iter().position(|m| m.fingerprint == print && hash_matches(&m.hash, &bytes)) else { continue };
        let off = if left[i].disabled { ".disabled" } else { "" };
        let dest = join(&game_dir, &format!("{}/{}{off}", left[i].folder, left[i].file_name))?;
        if let Err(e) = move_file(&path, &dest) {
            eprintln!("[curseforge] não moveu {}: {e}", path.display());
            continue;
        }
        left.remove(i);
    }
    crate::download::write_atomic(&file, &serde_json::to_vec(&left).map_err(io_err)?).map_err(io_err)?;
    if left.is_empty() {
        return finish_pending(data, id, &dir);
    }
    Ok(left)
}

fn finish_pending(data: &Path, id: &str, dir: &Path) -> Result<Vec<Missing>, MrpackError> {
    for mark in [IMPORTING, SWITCHING, PENDING] {
        match fs::remove_file(dir.join(mark)) {
            Ok(()) if mark == SWITCHING => switch::drop_old_backup(data, id),
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(io_err(e)),
        }
    }
    Ok(Vec::new())
}

fn algo_name(a: Algo) -> &'static str {
    match a {
        Algo::Sha1 => "sha1",
        Algo::Md5 => "md5",
        _ => "?",
    }
}

pub(crate) fn hash_matches(expected: &str, bytes: &[u8]) -> bool {
    let algo = match expected.split_once(':') {
        Some(("sha1", _)) => Algo::Sha1,
        Some(("md5", _)) => Algo::Md5,
        _ => return false,
    };
    expected.split_once(':').is_some_and(|(_, hex)| hex_of(algo, bytes) == hex)
}

/// Renomeia; entre discos diferentes, copia e apaga.
pub(crate) fn move_file(from: &Path, to: &PathBuf) -> Result<(), MrpackError> {
    if let Some(d) = to.parent() {
        fs::create_dir_all(d).map_err(io_err)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map_err(io_err)?;
    fs::remove_file(from).map_err(io_err)
}

/// Instalações que ficaram esperando downloads (launcher fechado com a tela aberta): `(id, nome)`.
/// Trocas de versão pendentes (`.trocando`) não entram: aparecem pela página do modpack.
pub fn pending_installs(data: &Path) -> Vec<(String, String)> {
    let Ok(rd) = fs::read_dir(store::root(data)) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| store::is_id(id) && store::root(data).join(id).join(PENDING).exists() && store::root(data).join(id).join(IMPORTING).exists())
        .filter_map(|id| Some((id.clone(), store::get(data, &id)?.name)))
        .collect()
}

/// "Cancelar" na tela dos que faltam: na instalação o modpack não é criado; na troca ele volta ao backup.
pub fn cancel_pending(data: &Path, id: &str) -> Result<(), MrpackError> {
    cancel_with(data, id, &crate::instance::move_to_trash)
}

pub(crate) fn cancel_with(data: &Path, id: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), MrpackError> {
    let dir = store::dir(data, id)?;
    // Troca: só restaura se o backup dela ficou pronto; marca vazia é queda antes disso e nada foi mexido.
    match fs::read(dir.join(SWITCHING)) {
        // Sem backup (queda no fim de um restaurar): tira as marcas e o jogo fica como está.
        Ok(phase) if phase == switch::BACKED_UP && !switch::backup_dir(data, id)?.exists() => {
            let _ = fs::remove_file(dir.join(PENDING));
            return fs::remove_file(dir.join(SWITCHING)).map_err(io_err);
        }
        Ok(phase) if phase == switch::BACKED_UP => return switch::restore_backup_with(data, id, trash).map(|_| ()),
        Ok(_) => return fs::remove_file(dir.join(SWITCHING)).map_err(io_err),
        Err(_) => {}
    }
    if !dir.join(IMPORTING).exists() {
        return Err(MrpackError::NotFound);
    }
    trash(&dir).map_err(|e| io_err(format!("Arquivos preservados em {}: {e}", dir.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{serve_fn, Reply};
    use std::io::Write;
    use std::sync::Mutex;

    fn manifest(files: Value) -> Value {
        json!({ "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.2.0", "primary": true }] },
                "manifestType": "minecraftModpack", "name": "Pack", "version": "1.0", "files": files, "overrides": "overrides" })
    }

    #[test]
    fn manifest_reads_loader_and_skips_optional_files() {
        let m = parse_manifest(&manifest(json!([
            { "projectID": 1, "fileID": 10, "required": true },
            { "projectID": 2, "fileID": 20, "required": false },
            { "projectID": 3, "fileID": 30 }
        ])))
        .unwrap();
        assert_eq!((m.loader.as_str(), m.loader_version.as_deref(), m.mc_version.as_str()), ("forge", Some("47.2.0"), "1.20.1"));
        assert_eq!(m.files, [(1, 10), (3, 30)]);
        let mut neo = manifest(json!([]));
        neo["minecraft"]["modLoaders"] = json!([{ "id": "neoforge-21.1.1", "primary": true }]);
        let n = parse_manifest(&neo).unwrap();
        assert_eq!((n.loader.as_str(), n.loader_version.as_deref()), ("neoforge", Some("21.1.1")));
        let mut quilt = manifest(json!([]));
        quilt["minecraft"]["modLoaders"] = json!([{ "id": "quilt-0.26", "primary": true }]);
        assert_eq!(parse_manifest(&quilt), Err(MrpackError::UnsupportedLoader("Quilt".into())));
        let mut bad = manifest(json!([]));
        bad["overrides"] = json!("../x");
        assert!(matches!(parse_manifest(&bad), Err(MrpackError::BadPath(_))));
        assert_eq!(parse_manifest(&json!({})), Err(MrpackError::NotModpack));
    }

    const LIB: &[u8] = b"biblioteca liberada";
    const CLOSED: &[u8] = b"mod fechado para launchers";
    const OPTIONS: &[u8] = b"renderDistance:8";

    fn zip_bytes() -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("manifest.json", o).unwrap();
        w.write_all(manifest(json!([{ "projectID": 1, "fileID": 10 }, { "projectID": 2, "fileID": 20 }, { "projectID": 3, "fileID": 30, "required": false }])).to_string().as_bytes()).unwrap();
        w.start_file("overrides/options.txt", o).unwrap();
        w.write_all(OPTIONS).unwrap();
        w.finish().unwrap().into_inner()
    }

    fn cf_file(base: &str, id: u64, mod_id: u64, name: &str, body: &[u8], url: bool) -> Value {
        json!({ "id": id, "modId": mod_id, "fileName": name, "displayName": name, "isAvailable": true, "releaseType": 1,
                "fileDate": "2026-11-01T00:00:00Z", "hashes": [{ "value": hex_of(Algo::Sha1, body), "algo": 1 }],
                "fileFingerprint": fingerprint(body), "downloadUrl": if url { json!(format!("{base}/dl/{name}")) } else { Value::Null } })
    }

    /// O CurseForge falso: o modpack 900 (zip), a lib 1 (liberada) e o mod 2 (bloqueado).
    fn server(seen_files: std::sync::Arc<Mutex<Vec<String>>>) -> crate::testserver::Server {
        let zip = zip_bytes();
        let base_cell = std::sync::Arc::new(Mutex::new(String::new()));
        let cell = base_cell.clone();
        let srv = serve_fn(move |r| {
            let base = cell.lock().unwrap().clone();
            let j = |v: Value| Reply::json(200, &json!({ "data": v }));
            match (r.method.as_str(), r.path.as_str()) {
                ("GET", "/api/v1/mods/900") => j(json!({ "id": 900, "name": "Pack Teste", "slug": "pack-teste", "classId": MODPACK_CLASS, "logo": null })),
                ("GET", "/api/v1/mods/900/files") => j(json!([cf_file(&base, 9000, 900, "pack.zip", &zip, true)])),
                // Escolha explícita: 9001 é um arquivo antigo do modpack 900; 9100 é de outro mod (901).
                ("POST", "/api/v1/mods/files") if r.body == r#"{"fileIds":[9001]}"# => j(json!([cf_file(&base, 9001, 900, "pack.zip", &zip, true)])),
                ("POST", "/api/v1/mods/files") if r.body == r#"{"fileIds":[9100]}"# => j(json!([cf_file(&base, 9100, 901, "pack.zip", &zip, true)])),
                ("POST", "/api/v1/mods/files") => {
                    seen_files.lock().unwrap().push(r.body.clone());
                    j(json!([cf_file(&base, 10, 1, "lib.jar", LIB, true), cf_file(&base, 20, 2, "fechado.jar", CLOSED, false)]))
                }
                ("POST", "/api/v1/mods") => j(json!([{ "id": 1, "name": "Lib", "slug": "lib", "classId": 6 }, { "id": 2, "name": "Fechado", "slug": "fechado", "classId": 6 }])),
                ("GET", "/dl/pack.zip") => Reply::bytes(200, zip.clone()),
                ("GET", "/dl/lib.jar") => Reply::bytes(200, LIB.to_vec()),
                _ => Reply::json(404, &json!({})),
            }
        });
        *base_cell.lock().unwrap() = srv.base.clone();
        srv
    }

    #[tokio::test]
    async fn blocked_files_wait_for_the_browser_and_the_modpack_appears_when_they_arrive() {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let srv = server(seen.clone());
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let m = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (status, progress) = (|_: &str| {}, |_: engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let done = install(&cf, &m, &reqwest::Client::new(), data.path(), "cf:900", None, &AtomicBool::new(false), &ev).await.unwrap();

        assert_eq!(seen.lock().unwrap().as_slice(), [r#"{"fileIds":[10,20]}"#], "opcional fica de fora; lote num POST só");
        assert_eq!(done.missing.len(), 1);
        assert_eq!(done.missing[0].page_url, "https://www.curseforge.com/minecraft/mc-mods/fechado/download/20");
        let id = done.instance.id.clone();
        let game = store::game_dir(data.path(), &id).unwrap();
        assert_eq!(fs::read(game.join("mods/lib.jar")).unwrap(), LIB);
        assert_eq!(fs::read(game.join("options.txt")).unwrap(), OPTIONS);
        assert!(store::list(data.path()).is_empty(), "escondido enquanto falta arquivo");
        assert_eq!(pending_installs(data.path()), [(id.clone(), "Pack Teste".to_string())], "volta a aparecer na abertura");
        assert_eq!(done.instance.source.as_ref().unwrap()["projectId"], "cf:900");

        let downloads = tempfile::tempdir().unwrap();
        fs::write(downloads.path().join("outro.jar"), b"nada a ver").unwrap();
        assert!(!hash_matches(&done.missing[0].hash, b"outro conteudo"), "mesmo fingerprint não basta: o hash também confere");
        assert!(hash_matches(&done.missing[0].hash, CLOSED));
        assert_eq!(take_downloads(data.path(), &id, downloads.path()).unwrap().len(), 1, "arquivo errado não conta");
        fs::write(downloads.path().join("fechado (1).jar"), CLOSED).unwrap();
        assert!(take_downloads(data.path(), &id, downloads.path()).unwrap().is_empty());
        assert_eq!(fs::read(game.join("mods/fechado.jar")).unwrap(), CLOSED, "nome do CurseForge, não o do navegador");
        assert!(!downloads.path().join("fechado (1).jar").exists());
        assert!(pending_installs(data.path()).is_empty());
        assert_eq!(store::list(data.path()).len(), 1, "apareceu");
        assert!(pending(data.path(), &id).is_empty());
        let dir = store::dir(data.path(), &id).unwrap();
        fs::write(dir.join(PENDING), b"{").unwrap();
        assert!(take_downloads(data.path(), &id, downloads.path()).is_err());
        fs::write(dir.join(PENDING), b"[]").unwrap();
        fs::create_dir(dir.join(IMPORTING)).unwrap();
        assert!(take_downloads(data.path(), &id, downloads.path()).is_err());
        fs::remove_dir(dir.join(IMPORTING)).unwrap();
        fs::write(dir.join(IMPORTING), b"").unwrap();
        assert!(take_downloads(data.path(), &id, downloads.path()).unwrap().is_empty());
        assert_eq!(store::list(data.path()).len(), 1);
    }

    #[tokio::test]
    async fn cancel_removes_the_half_installed_modpack() {
        let srv = server(Default::default());
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let m = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (status, progress) = (|_: &str| {}, |_: engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let done = install(&cf, &m, &reqwest::Client::new(), data.path(), "cf:900", None, &AtomicBool::new(false), &ev).await.unwrap();
        let id = &done.instance.id;
        assert!(cancel_with(data.path(), id, &|_| Err("sem lixeira".into())).is_err());
        let dir = store::dir(data.path(), id).unwrap();
        assert!(dir.exists());
        cancel_with(data.path(), id, &|p| fs::rename(p, data.path().join("trash")).map_err(|e| e.to_string())).unwrap();
        assert!(!store::dir(data.path(), &done.instance.id).unwrap().exists());
    }

    #[tokio::test]
    async fn cf_install_takes_chosen_file() {
        let srv = server(Default::default());
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let m = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (status, progress) = (|_: &str| {}, |_: engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let done = install(&cf, &m, &reqwest::Client::new(), data.path(), "cf:900", Some(9001), &AtomicBool::new(false), &ev).await.unwrap();
        assert_eq!(done.instance.source.as_ref().unwrap()["fileId"], 9001);
    }

    #[tokio::test]
    async fn cf_install_refuses_file_of_other_mod() {
        let srv = server(Default::default());
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let m = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (status, progress) = (|_: &str| {}, |_: engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let e = install(&cf, &m, &reqwest::Client::new(), data.path(), "cf:900", Some(9100), &AtomicBool::new(false), &ev).await.err().unwrap();
        assert_eq!(e, MrpackError::NotModpack);
        assert!(store::list(data.path()).is_empty());
    }

    #[tokio::test]
    async fn modpack_files_sorted_newest_first_and_available_only() {
        let f = |id: u64, date: &str, avail: bool, rel: u64| json!({ "id": id, "modId": 9, "fileName": "a.zip", "displayName": "a", "isAvailable": avail, "releaseType": rel, "fileDate": date });
        let srv = serve_fn(move |r| match r.path.as_str() {
            "/api/v1/mods/9/files" => Reply::json(200, &json!({ "data": [f(1, "2026-10-01T00:00:00Z", true, 1), f(2, "2026-12-01T00:00:00Z", true, 2), f(3, "2026-11-01T00:00:00Z", false, 1), f(4, "2026-11-15T00:00:00Z", true, 1)] })),
            _ => Reply::json(404, &json!({})),
        });
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let ids: Vec<u64> = cf.modpack_files("cf:9").await.unwrap().into_iter().map(|f| f.id).collect();
        assert_eq!(ids, [2, 4, 1]);
        assert_eq!(cf.modpack_file("cf:9").await.unwrap().unwrap().id, 4, "release mais nova antes do beta");
    }
}
