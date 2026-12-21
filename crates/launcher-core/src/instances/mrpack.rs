//! Modpacks do Modrinth (`.mrpack`): ler, importar, exportar e instalar da Modrinth (`mrpack.js` da 5.x).


use super::store::{self, Instance, NewInstance, StoreError};
use super::text_or_empty;
use crate::distro::js_truthy;
use crate::download::engine::{self, DlError, Options};
use crate::download::hash::Algo;
use crate::download::{safe_join, Asset, Events};
use crate::launch::maven::js_string;
use crate::modrinth::Modrinth;
use serde_json::{json, Value};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const INDEX: &str = "modrinth.index.json";
const ALLOWED_HOSTS: [&str; 4] = ["cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com"];
const LOADER_DEPS: [(&str, &str); 3] = [("fabric-loader", "fabric"), ("forge", "forge"), ("neoforge", "neoforge")];
const UNSUPPORTED_DEPS: [(&str, &str); 1] = [("quilt-loader", "Quilt")];
const EXPORT_DIRS: [&str; 7] = ["mods", "resourcepacks", "shaderpacks", "config", "defaultconfigs", "kubejs", "scripts"];
const CONTENT_DIRS: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
/// Desvio aprovado: a 5.x lia o índice e as entradas sem limite.
pub(crate) const MAX_INDEX: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_ENTRY: u64 = 512 * 1024 * 1024;
/// Bem acima dos maiores modpacks conhecidos: só barram um pacote feito para encher o disco.
pub(crate) const MAX_FILES: usize = 10_000;
pub(crate) const MAX_ENTRIES: usize = 100_000;
pub(crate) const MAX_OVERRIDES: u64 = 10 * 1024 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum MrpackError {
    NotMrpack,
    BadPath(String),
    BadUrl(String),
    TooBig(String),
    /// Arquivos demais, ou grande demais na soma.
    PackTooBig,
    /// Arquivo do índice sem hash.
    NoHash(String),
    UnsupportedLoader(String),
    NotModpack,
    NotFound,
    Cancelled,
    Store(StoreError),
    Download(String),
    Io(String),
    /// Erro da Modrinth (a casca mostra com o texto da aba de conteúdo).
    Content(crate::profile_content::ContentError),
}

impl MrpackError {
    /// O `code` do `MrpackError` da 5.x (a tela escolhe o texto por ele).
    pub fn code(&self) -> &'static str {
        match self {
            MrpackError::NotMrpack => "NOT_MRPACK",
            MrpackError::BadPath(_) => "BAD_PATH",
            MrpackError::BadUrl(_) => "BAD_URL",
            MrpackError::TooBig(_) => "TOO_BIG",
            MrpackError::PackTooBig => "PACK_TOO_BIG",
            MrpackError::NoHash(_) => "NO_HASH",
            MrpackError::UnsupportedLoader(_) => "UNSUPPORTED_LOADER",
            MrpackError::NotModpack => "NOT_MODPACK",
            MrpackError::NotFound => "NOT_FOUND",
            MrpackError::Cancelled => "CANCELLED",
            MrpackError::Store(StoreError::IconFormat) => "ICON_FORMAT",
            MrpackError::Store(StoreError::IconSize) => "ICON_SIZE",
            MrpackError::Store(_) => "STORE",
            MrpackError::Download(_) => "DOWNLOAD",
            MrpackError::Io(_) => "IO",
            MrpackError::Content(_) => "CONTENT",
        }
    }
}

impl fmt::Display for MrpackError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            MrpackError::NotMrpack => write!(f, "O arquivo não é um modpack do Modrinth (.mrpack)."),
            MrpackError::BadPath(p) => write!(f, "Caminho inválido no modpack: {p}"),
            MrpackError::BadUrl(p) => write!(f, "Download fora dos sites permitidos: {p}"),
            MrpackError::TooBig(p) => write!(f, "Arquivo grande demais no modpack: {p}"),
            MrpackError::PackTooBig => write!(f, "O modpack tem arquivos demais ou é grande demais."),
            MrpackError::NoHash(p) => write!(f, "Arquivo sem hash no modpack: {p}"),
            MrpackError::UnsupportedLoader(l) => write!(f, "Modpack de {l}"),
            MrpackError::NotModpack => write!(f, "Esse projeto não é um modpack."),
            MrpackError::NotFound => write!(f, "Modpack não encontrado."),
            MrpackError::Cancelled => write!(f, "Cancelado"),
            MrpackError::Store(e) => write!(f, "{e}"),
            MrpackError::Download(e) | MrpackError::Io(e) => write!(f, "{e}"),
            MrpackError::Content(e) => write!(f, "{e}"),
        }
    }
}

impl From<StoreError> for MrpackError {
    fn from(e: StoreError) -> Self {
        MrpackError::Store(e)
    }
}

pub(crate) fn io_err(e: impl ToString) -> MrpackError {
    MrpackError::Io(e.to_string())
}

/// O que o `describe` da 5.x devolve.
#[derive(Debug, PartialEq)]
pub struct Info {
    pub name: String,
    pub version_id: Option<String>,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub files: usize,
}

/// `safeJoin` do mrpack.js (barra invertida vira `/`; vazio, absoluto, `X:`, `..` ou parte vazia recusados), e
/// depois o `safe_join` do download, que também recusa nome que o Windows não aceita.
pub(crate) fn join(root: &Path, rel: &str) -> Result<PathBuf, MrpackError> {
    let clean = rel.replace('\\', "/");
    let drive = clean.as_bytes().get(1) == Some(&b':') && clean.as_bytes()[0].is_ascii_alphabetic();
    let bad = clean.is_empty() || clean.starts_with('/') || drive || clean.split('/').any(|p| p == ".." || p.is_empty());
    if bad {
        return Err(MrpackError::BadPath(rel.to_string()));
    }
    safe_join(root, &clean).ok_or_else(|| MrpackError::BadPath(rel.to_string()))
}

/// O site é um dos permitidos e o endereço é `https` (a 5.x aceitava `http`: desvio aprovado).
pub fn allowed_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h)) && u.username().is_empty())
}

pub(crate) type Archive = zip::ZipArchive<fs::File>;

pub(crate) fn open(file: &Path) -> Result<Archive, MrpackError> {
    let f = fs::File::open(file).map_err(io_err)?;
    let z = zip::ZipArchive::new(f).map_err(io_err)?;
    if z.len() > MAX_ENTRIES {
        return Err(MrpackError::PackTooBig);
    }
    Ok(z)
}

/// `readIndex`.
pub(crate) fn read_index(z: &mut Archive) -> Result<Value, MrpackError> {
    let entry = z.by_name(INDEX).map_err(|_| MrpackError::NotMrpack)?;
    let mut raw = Vec::new();
    entry.take(MAX_INDEX + 1).read_to_end(&mut raw).map_err(io_err)?;
    if raw.len() as u64 > MAX_INDEX {
        return Err(MrpackError::NotMrpack);
    }
    let index: Value = serde_json::from_slice(&raw).map_err(io_err)?;
    if index["game"] != "minecraft" || !js_truthy(&index["dependencies"]["minecraft"]) {
        return Err(MrpackError::NotMrpack);
    }
    if index["files"].as_array().is_some_and(|f| f.len() > MAX_FILES) {
        return Err(MrpackError::PackTooBig);
    }
    Ok(index)
}

/// `describeIndex`.
pub(crate) fn describe_index(index: &Value) -> Result<Info, MrpackError> {
    let deps = &index["dependencies"];
    if let Some((_, label)) = UNSUPPORTED_DEPS.iter().find(|(k, _)| js_truthy(&deps[*k])) {
        return Err(MrpackError::UnsupportedLoader(label.to_string()));
    }
    let key = LOADER_DEPS.iter().find(|(k, _)| js_truthy(&deps[*k]));
    Ok(Info {
        name: if index["name"].is_null() { "Modpack".into() } else { js_string(&index["name"]) },
        version_id: (!index["versionId"].is_null()).then(|| js_string(&index["versionId"])),
        mc_version: js_string(&deps["minecraft"]),
        loader: key.map_or("vanilla", |(_, l)| l).to_string(),
        loader_version: key.map(|(k, _)| js_string(&deps[*k])),
        files: index["files"].as_array().map_or(0, Vec::len),
    })
}

pub fn describe(file: &Path) -> Result<Info, MrpackError> {
    describe_index(&read_index(&mut open(file)?)?)
}

pub struct ImportOptions<'a> {
    /// Nome no lugar do do índice (instalação pela Modrinth).
    pub name: Option<&'a str>,
    pub source: Option<Value>,
    /// Bytes e extensão do ícone.
    pub icon: Option<(&'a [u8], &'a str)>,
    /// A casca passa `allowed_url`; os testes, um que aceita o servidor de teste.
    pub url_ok: &'a (dyn Fn(&str) -> bool + Sync),
    pub cancel: &'a AtomicBool,
    pub events: &'a Events<'a>,
}

/// Copia até `max` bytes e devolve quantos; passou disso, `TooBig` (sem confiar no tamanho que o zip declara).
pub(crate) fn copy_limited(src: &mut dyn Read, dest: &Path, max: u64, name: &str) -> Result<u64, MrpackError> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(io_err)?;
    }
    let mut out = fs::File::create(dest).map_err(io_err)?;
    let n = io::copy(&mut src.take(max), &mut out).map_err(io_err)?;
    if n == max && src.read(&mut [0u8; 1]).map_err(io_err)? > 0 {
        return Err(MrpackError::TooBig(name.to_string()));
    }
    out.flush().map_err(io_err)?;
    Ok(n)
}

/// Copia as pastas `prefixes` do zip para `game_dir`, com limite por arquivo e na soma.
pub(crate) fn copy_overrides(z: &mut Archive, game_dir: &Path, prefixes: &[&str]) -> Result<(), MrpackError> {
    copy_overrides_up_to(z, game_dir, prefixes, MAX_OVERRIDES)
}

fn copy_overrides_up_to(z: &mut Archive, game_dir: &Path, prefixes: &[&str], mut left: u64) -> Result<(), MrpackError> {
    for prefix in prefixes {
        for i in 0..z.len() {
            let mut entry = z.by_index(i).map_err(io_err)?;
            // Nome que o zip não consegue ler: pula, como no classpath da 4a.
            let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
            if entry.is_dir() || !name.starts_with(prefix) {
                continue;
            }
            let dest = join(game_dir, &name[prefix.len()..])?;
            left -= copy_limited(&mut entry, &dest, MAX_ENTRY.min(left), &name).map_err(|e| match e {
                MrpackError::TooBig(_) if left < MAX_ENTRY => MrpackError::PackTooBig,
                e => e,
            })?;
        }
    }
    Ok(())
}

/// `importFile`: cria o modpack, baixa os arquivos, copia `overrides/` e `client-overrides/`. Qualquer erro apaga
/// o modpack criado.
pub async fn import_file(client: &reqwest::Client, data: &Path, file: &Path, o: &ImportOptions<'_>) -> Result<Instance, MrpackError> {
    let mut z = open(file)?;
    let index = read_index(&mut z)?;
    let info = describe_index(&index)?;
    let source = o.source.clone().unwrap_or_else(|| json!({ "kind": "mrpack", "name": info.name, "versionId": info.version_id }));
    let inst = store::create(
        data,
        NewInstance {
            name: &store::utf16_prefix(o.name.unwrap_or(&info.name), 40),
            mc_version: &info.mc_version,
            loader: &info.loader,
            loader_version: info.loader_version.as_deref(),
            source: Some(source),
        },
    )?;
    // shortcut: launcher fechado no meio deixa a pasta escondida para sempre; limpar marcas velhas ao abrir se isso aparecer.
    let marker = store::dir(data, &inst.id)?.join(store::IMPORTING);
    if let Some((bytes, ext)) = o.icon {
        let _ = store::set_icon_bytes(data, &inst.id, bytes, ext);
    }
    let game_dir = store::game_dir(data, &inst.id)?;
    let mut result = match fs::write(&marker, b"") {
        Ok(()) => fill(client, &game_dir, &index, &mut z, o).await.and_then(|()| store::get(data, &inst.id).ok_or(MrpackError::NotFound)),
        Err(e) => Err(io_err(e)),
    };
    if result.is_ok() {
        if let Err(e) = fs::remove_file(&marker) {
            result = Err(io_err(e));
        }
    }
    if result.is_err() {
        if let Ok(dir) = store::dir(data, &inst.id) {
            let _ = fs::remove_dir_all(dir);
        }
    }
    result
}

/// Baixa os arquivos do índice e copia os overrides para `game_dir` (o modpack novo ou a pasta montada da troca).
pub(crate) async fn fill(client: &reqwest::Client, game_dir: &Path, index: &Value, z: &mut Archive, o: &ImportOptions<'_>) -> Result<(), MrpackError> {
    (o.events.status)("Baixando os arquivos do modpack");
    let mut items = Vec::new();
    for f in index["files"].as_array().into_iter().flatten() {
        if f["env"]["client"] == "unsupported" {
            continue;
        }
        let path = text_or_empty(&f["path"]);
        let url = f["downloads"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|u| (o.url_ok)(u));
        let Some(url) = url else { return Err(MrpackError::BadUrl(path)) };
        // O formato exige os dois; o sha512 vale quando só ele vem.
        let hash = |key: &str, algo| f["hashes"][key].as_str().filter(|h| !h.is_empty()).map(|h| (algo, h.to_string()));
        let hash = hash("sha1", Algo::Sha1).or_else(|| hash("sha512", Algo::Sha512));
        items.push(Asset {
            url: url.to_string(),
            path: join(game_dir, &path)?,
            size: f["fileSize"].as_u64(),
            hash: Some(hash.ok_or(MrpackError::NoHash(path))?),
        });
    }
    engine::download_all(client, &items, &Options::default(), o.cancel, o.events.progress).await.map_err(|e| match e {
        DlError::Cancelled => MrpackError::Cancelled,
        e => MrpackError::Download(e.to_string()),
    })?;
    (o.events.status)("Copiando as configurações do modpack");
    copy_overrides(z, game_dir, &["overrides/", "client-overrides/"])
}

/// `listFiles`: caminhos relativos com `/`. Em ordem de nome (a 5.x seguia a do disco).
pub(crate) fn list_files(root: &Path, rel: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(rel)) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort();
    let mut out = Vec::new();
    for n in names {
        let r = if rel.is_empty() { n } else { format!("{rel}/{n}") };
        if root.join(&r).is_dir() {
            out.extend(list_files(root, &r));
        } else {
            out.push(r);
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub struct Exported {
    pub files: usize,
    pub overrides: usize,
}

/// `exportFile`: o que a Modrinth reconhece vira link; o resto vai em `overrides/`.
pub async fn export_file(m: &Modrinth, data: &Path, id: &str, dest: &Path, version_id: &str) -> Result<Exported, MrpackError> {
    let inst = store::get(data, id).ok_or(MrpackError::NotFound)?;
    let game_dir = store::game_dir(data, id)?;
    let all: Vec<String> = EXPORT_DIRS.iter().flat_map(|d| list_files(&game_dir, d)).filter(|r| !r.ends_with(".disabled") && !r.ends_with(".part")).collect();
    let content: Vec<PathBuf> = all
        .iter()
        .filter(|r| {
            let parts: Vec<&str> = r.split('/').collect();
            parts.len() == 2 && CONTENT_DIRS.contains(&parts[0])
        })
        .map(|r| game_dir.join(r))
        .collect();
    let known = m.identify_files(&content).await.unwrap_or_default();
    let mut files = Vec::new();
    let mut embed = Vec::new();
    for r in &all {
        let abs = game_dir.join(r);
        let base = r.rsplit('/').next().unwrap_or(r);
        let file = known.get(&abs).and_then(|v| v.files.iter().find(|f| f.filename.as_deref() == Some(base)));
        match file {
            Some(f) => files.push(json!({
                "path": r,
                "hashes": { "sha1": f.hashes.get("sha1"), "sha512": f.hashes.get("sha512") },
                "env": { "client": "required", "server": if r.starts_with("mods/") { "required" } else { "unsupported" } },
                "downloads": [f.url],
                "fileSize": f.size
            })),
            None => embed.push(r),
        }
    }
    let mut deps = json!({ "minecraft": inst.mc_version });
    match inst.loader.as_str() {
        "fabric" => deps["fabric-loader"] = json!(inst.loader_version),
        "forge" => deps["forge"] = json!(inst.loader_version),
        "neoforge" => deps["neoforge"] = json!(inst.loader_version),
        _ => {}
    }
    let count = files.len();
    let index = json!({ "formatVersion": 1, "game": "minecraft", "versionId": version_id, "name": inst.name, "summary": "", "files": files, "dependencies": deps });
    write_zip(&game_dir, dest, &index, &embed)?;
    Ok(Exported { files: count, overrides: all.len() - count })
}

fn write_zip(game_dir: &Path, dest: &Path, index: &Value, embed: &[&String]) -> Result<(), MrpackError> {
    let tmp = engine::part_path(dest);
    let result = (|| -> Result<(), MrpackError> {
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
        }
        let mut w = zip::ZipWriter::new(fs::File::create(&tmp).map_err(io_err)?);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for r in embed {
            let mut f = fs::File::open(game_dir.join(r)).map_err(io_err)?;
            w.start_file(format!("overrides/{r}"), o).map_err(io_err)?;
            io::copy(&mut f, &mut w).map_err(io_err)?;
        }
        w.start_file(INDEX, o).map_err(io_err)?;
        w.write_all(serde_json::to_string_pretty(index).expect("json").as_bytes()).map_err(io_err)?;
        w.finish().map_err(io_err)?;
        fs::rename(&tmp, dest).map_err(io_err)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `installFromModrinth`: baixa o `.mrpack` da versão escolhida (conferindo o sha512) e importa com o nome, a origem
/// e o ícone do projeto. O arquivo baixado é apagado no fim.
#[allow(clippy::too_many_arguments)]
pub async fn install_from_modrinth(
    m: &Modrinth,
    client: &reqwest::Client,
    data: &Path,
    project_id: &str,
    version_id: Option<&str>,
    url_ok: &(dyn Fn(&str) -> bool + Sync),
    cancel: &AtomicBool,
    events: &Events<'_>,
) -> Result<Instance, MrpackError> {
    let project = m.project(project_id).await.map_err(MrpackError::Content)?;
    if project.project_type != "modpack" {
        return Err(MrpackError::NotModpack);
    }
    let ver = match version_id {
        None => m.modpack_version(&project.id).await.map_err(MrpackError::Content)?,
        Some(id) => {
            let v = m.version(id).await.map_err(MrpackError::Content)?;
            // A versão tem de ser deste projeto.
            if v.project_id != project.id {
                return Err(MrpackError::NotModpack);
            }
            Some(v)
        }
    };
    let Some(ver) = ver else { return Err(MrpackError::UnsupportedLoader("Quilt".into())) };
    let file = ver.files.iter().find(|f| f.primary).or(ver.files.first()).ok_or(MrpackError::NotModpack)?;
    // O id vira nome de arquivo: só letras e números.
    if ver.id.is_empty() || !ver.id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(MrpackError::BadPath(ver.id.clone()));
    }
    let tmp = store::root(data).join(".baixando").join(format!("{}.mrpack", ver.id));
    (events.status)(&format!("Baixando {}", project.title));
    let sha512 = file.hashes.get("sha512").map(String::as_str).unwrap_or_default();
    let label = file.filename.as_deref().unwrap_or_default();
    let result = async {
        m.download_checked(&file.url, &tmp, Algo::Sha512, sha512, label).await.map_err(MrpackError::Content)?;
        let icon = match project.rest.get("icon_url").and_then(Value::as_str).filter(|u| !u.is_empty()) {
            Some(u) => fetch_icon(client, u).await,
            None => None,
        };
        let source = json!({ "kind": "modrinth", "projectId": project.id, "versionId": ver.id, "name": project.title, "version": ver.version_number });
        let o = ImportOptions {
            name: Some(&project.title),
            source: Some(source),
            icon: icon.as_ref().map(|(b, e)| (b.as_slice(), e.as_str())),
            url_ok,
            cancel,
            events,
        };
        import_file(client, data, &tmp, &o).await
    }
    .await;
    let _ = fs::remove_file(&tmp);
    result
}

/// Ícone do projeto com 15 s de prazo; a extensão vem da URL (fora da lista vira `.png`). Erro: sem ícone.
pub(crate) async fn fetch_icon(client: &reqwest::Client, url: &str) -> Option<(Vec<u8>, String)> {
    let res = client.get(url).timeout(std::time::Duration::from_secs(15)).send().await.ok()?.error_for_status().ok()?;
    let bytes = res.bytes().await.ok()?.to_vec();
    let path = url::Url::parse(url).ok()?.path().to_lowercase();
    let ext = Path::new(&path).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let ext = if store::ICON_EXT.contains(&ext.as_str()) { ext } else { ".png".into() };
    Some((bytes, ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::{hex_of, Algo};
    use crate::instances::store::{self, NewInstance};
    use crate::modrinth::{fake, Modrinth};
    use crate::testserver::{serve_routes, Route};
    use serde_json::json;
    use std::io::Write;
    use std::sync::Mutex;

    /// Monta um `.mrpack` com o índice e as entradas dadas.
    fn pack(dir: &Path, index: Option<Value>, entries: &[(&str, &[u8])]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let file = dir.join(format!("p{}.mrpack", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut w = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        if let Some(i) = index {
            w.start_file("modrinth.index.json", o).unwrap();
            w.write_all(i.to_string().as_bytes()).unwrap();
        }
        for (name, body) in entries {
            w.start_file(*name, o).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
        file
    }

    fn index(files: Value) -> Value {
        json!({ "formatVersion": 1, "game": "minecraft", "versionId": "1.0", "name": "Pack",
                "files": files, "dependencies": { "minecraft": "1.20.1", "fabric-loader": "0.16.0" } })
    }

    struct Seen {
        status: Mutex<Vec<String>>,
    }

    fn run_import(data: &Path, file: &Path, url_ok: &(dyn Fn(&str) -> bool + Sync)) -> (Result<Instance, MrpackError>, Vec<String>) {
        let seen = Seen { status: Mutex::new(Vec::new()) };
        let status = |s: &str| seen.status.lock().unwrap().push(s.to_string());
        let progress = |_: crate::download::engine::Progress| {};
        let events = Events { status: &status, progress: &progress };
        let cancel = AtomicBool::new(false);
        let client = crate::download::client("6.0.0").unwrap();
        let o = ImportOptions { name: None, source: None, icon: None, url_ok, cancel: &cancel, events: &events };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let r = rt.block_on(import_file(&client, data, file, &o));
        (r, seen.status.into_inner().unwrap())
    }

    #[test]
    fn describe_reads_loader_and_refuses_quilt() {
        let tmp = tempfile::tempdir().unwrap();
        let i = describe(&pack(tmp.path(), Some(index(json!([]))), &[])).unwrap();
        assert_eq!((i.name.as_str(), i.mc_version.as_str(), i.loader.as_str(), i.loader_version.as_deref(), i.files), ("Pack", "1.20.1", "fabric", Some("0.16.0"), 0));
        let mut neo = index(json!([]));
        neo["dependencies"] = json!({ "minecraft": "1.21.1", "neoforge": "21.1.77" });
        let n = describe(&pack(tmp.path(), Some(neo), &[])).unwrap();
        assert_eq!((n.loader.as_str(), n.loader_version.as_deref()), ("neoforge", Some("21.1.77")));
        let mut quilt = index(json!([]));
        quilt["dependencies"]["quilt-loader"] = json!("0.26");
        assert_eq!(describe(&pack(tmp.path(), Some(quilt), &[])).unwrap_err(), MrpackError::UnsupportedLoader("Quilt".into()));
        assert_eq!(describe(&pack(tmp.path(), None, &[("a", b"")])).unwrap_err(), MrpackError::NotMrpack);
        let mut other = index(json!([]));
        other["game"] = json!("x");
        assert_eq!(describe(&pack(tmp.path(), Some(other), &[])).unwrap_err(), MrpackError::NotMrpack);
        let vanilla = json!({ "game": "minecraft", "dependencies": { "minecraft": "1.5.2" } });
        let v = describe(&pack(tmp.path(), Some(vanilla), &[])).unwrap();
        assert_eq!((v.name.as_str(), v.loader.as_str(), v.loader_version), ("Modpack", "vanilla", None));
    }

    #[test]
    fn import_refuses_a_file_without_hash_and_too_many_files() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let file = |h: Value| json!({ "path": "mods/a.jar", "hashes": h, "downloads": ["https://cdn.modrinth.com/a.jar"] });
        for h in [json!({}), json!({ "sha1": "" }), Value::Null] {
            let (r, _) = run_import(&data, &pack(tmp.path(), Some(index(json!([file(h)]))), &[]), &allowed_url);
            assert_eq!(r.unwrap_err(), MrpackError::NoHash("mods/a.jar".into()));
        }
        let many = vec![json!({}); MAX_FILES + 1];
        assert_eq!(describe(&pack(tmp.path(), Some(index(json!(many))), &[])).unwrap_err(), MrpackError::PackTooBig);
        assert!(store::list(&data).is_empty());
    }

    #[test]
    fn overrides_have_a_limit_for_the_sum() {
        let tmp = tempfile::tempdir().unwrap();
        let file = pack(tmp.path(), Some(index(json!([]))), &[("overrides/a", b"12345"), ("overrides/b", b"12345")]);
        let copy = |limit| copy_overrides_up_to(&mut open(&file).unwrap(), &tmp.path().join("jogo"), &["overrides/"], limit);
        assert_eq!(copy(10), Ok(()));
        assert_eq!(copy(9), Err(MrpackError::PackTooBig));
    }

    #[test]
    fn import_downloads_files_and_copies_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let srv = serve_routes(vec![Route::bytes("/a.jar", 200, b"conteudo a".to_vec()), Route::bytes("/b.jar", 200, b"b".to_vec())]);
        let files = json!([
            { "path": "mods/a.jar", "hashes": { "sha1": hex_of(Algo::Sha1, b"conteudo a") }, "downloads": [format!("{}/a.jar", srv.base)], "fileSize": 10 },
            { "path": "mods/b.jar", "env": { "client": "unsupported" }, "downloads": [format!("{}/b.jar", srv.base)] }
        ]);
        let file = pack(tmp.path(), Some(index(files)), &[("overrides/config/a.txt", b"um"), ("client-overrides/config/a.txt", b"dois"), ("overrides/pasta/", b"")]);
        let base = srv.base.clone();
        let (r, status) = run_import(&data, &file, &move |u: &str| u.starts_with(&base));
        let inst = r.unwrap();
        let g = store::game_dir(&data, &inst.id).unwrap();
        assert_eq!(fs::read(g.join("mods/a.jar")).unwrap(), b"conteudo a");
        assert!(!g.join("mods/b.jar").exists(), "env.client unsupported não baixa");
        assert_eq!(fs::read_to_string(g.join("config/a.txt")).unwrap(), "dois", "client-overrides por cima");
        assert_eq!(inst.source.as_ref().unwrap()["kind"], "mrpack");
        assert_eq!((inst.loader.as_str(), inst.loader_version.as_deref()), ("fabric", Some("0.16.0")));
        assert_eq!(status, ["Baixando os arquivos do modpack", "Copiando as configurações do modpack"]);
    }

    #[test]
    fn import_refuses_bad_paths_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        for bad in ["../x", "/x", "C:x", "a//b", "a\\..\\b", ""] {
            let files = json!([{ "path": bad, "downloads": ["https://cdn.modrinth.com/a"] }]);
            let (r, _) = run_import(&data, &pack(tmp.path(), Some(index(files)), &[]), &allowed_url);
            assert!(matches!(r, Err(MrpackError::BadPath(_))), "{bad}: {r:?}");
            assert!(store::list(&data).is_empty(), "{bad}: pasta apagada");
        }
        let (r, _) = run_import(&data, &pack(tmp.path(), Some(index(json!([]))), &[("overrides/../x", b"!")]), &allowed_url);
        assert!(matches!(r, Err(MrpackError::BadPath(_))), "{r:?}");
        assert!(store::list(&data).is_empty());
        assert!(!data.join("instancias").join("x").exists() && !tmp.path().join("x").exists());
    }

    #[test]
    fn importing_modpack_is_hidden_until_it_is_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let file = pack(tmp.path(), Some(index(json!([]))), &[("overrides/options.txt", b"x")]);
        let listed = Mutex::new(Vec::new());
        let status = |_: &str| listed.lock().unwrap().push(store::list(&data).len());
        let progress = |_: crate::download::engine::Progress| {};
        let events = Events { status: &status, progress: &progress };
        let cancel = AtomicBool::new(false);
        let client = crate::download::client("6.0.0").unwrap();
        let o = ImportOptions { name: None, source: None, icon: None, url_ok: &allowed_url, cancel: &cancel, events: &events };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let inst = rt.block_on(import_file(&client, &data, &file, &o)).unwrap();
        assert_eq!(listed.into_inner().unwrap(), vec![0, 0], "no meio da importação o card não aparece");
        assert_eq!(store::list(&data).iter().map(|i| i.id.clone()).collect::<Vec<_>>(), vec![inst.id]);
    }

    #[test]
    fn import_refuses_other_hosts_before_downloading() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let srv = serve_routes(vec![Route::bytes("/a", 200, b"a".to_vec())]);
        let files = json!([
            { "path": "mods/a.jar", "hashes": { "sha1": "aa" }, "downloads": [format!("{}/a", srv.base)] },
            { "path": "mods/b.jar", "downloads": ["http://cdn.modrinth.com/b"] }
        ]);
        let base = srv.base.clone();
        // Só o primeiro está no servidor de teste: o segundo, recusado, impede os dois.
        let ok = move |u: &str| u.starts_with(&base) || allowed_url(u);
        let (r, _) = run_import(&data, &pack(tmp.path(), Some(index(files)), &[]), &ok);
        assert_eq!(r.unwrap_err(), MrpackError::BadUrl("mods/b.jar".into()));
        assert!(srv.requests().is_empty(), "nada baixado");
        assert!(store::list(&data).is_empty());
        assert!(allowed_url("https://cdn.modrinth.com/x"));
        assert!(allowed_url("https://raw.githubusercontent.com/a/b"));
        for bad in ["http://cdn.modrinth.com/x", "https://cdn.modrinth.com.evil/x", "https://evil.com/x", "nada", "https://user@evil.com/x"] {
            assert!(!allowed_url(bad), "{bad}");
        }
    }

    #[test]
    fn oversized_entries_stop_at_the_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("a").join("b.txt");
        assert_eq!(copy_limited(&mut &b"0123456789"[..], &dest, 10, "b.txt").unwrap(), 10);
        assert_eq!(fs::read(&dest).unwrap().len(), 10);
        let e = copy_limited(&mut &b"0123456789X"[..], &dest, 10, "b.txt").unwrap_err();
        assert_eq!(e, MrpackError::TooBig("b.txt".into()));
        assert!(fs::metadata(&dest).unwrap().len() <= 10, "não escreve além do limite");
    }

    #[test]
    fn too_big_index_is_not_a_modpack() {
        let tmp = tempfile::tempdir().unwrap();
        let big = format!("{{\"game\":\"minecraft\",\"dependencies\":{{\"minecraft\":\"1\"}},\"x\":\"{}\"}}", "a".repeat(MAX_INDEX as usize));
        let file = tmp.path().join("big.mrpack");
        let mut w = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        w.start_file("modrinth.index.json", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(big.as_bytes()).unwrap();
        w.finish().unwrap();
        assert_eq!(describe(&file).unwrap_err(), MrpackError::NotMrpack);
    }

    #[tokio::test]
    async fn export_links_known_files_and_packs_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let f = fake::start();
        let m = Modrinth::with_api("6.0.0", &f.api()).unwrap();
        let inst = store::create(data, NewInstance { name: "Meu", mc_version: "1.20.1", loader: "fabric", loader_version: Some("0.16.0"), source: None }).unwrap();
        let g = store::game_dir(data, &inst.id).unwrap();
        for (rel, body) in [("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/b.jar.disabled", "x"), ("config/c.txt", "c"), ("mods/x.part", "p")] {
            fs::create_dir_all(g.join(rel).parent().unwrap()).unwrap();
            fs::write(g.join(rel), body).unwrap();
        }
        let dest = tmp.path().join("saida").join("meu.mrpack");
        assert_eq!(export_file(&m, data, &inst.id, &dest, "2.0").await.unwrap(), Exported { files: 1, overrides: 1 });
        let mut z = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().into_owned()).collect();
        assert!(names.contains(&"overrides/config/c.txt".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n.ends_with(".disabled") || n.ends_with(".part")), "{names:?}");
        let mut text = String::new();
        std::io::Read::read_to_string(&mut z.by_name("modrinth.index.json").unwrap(), &mut text).unwrap();
        let idx: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(idx["dependencies"], json!({ "minecraft": "1.20.1", "fabric-loader": "0.16.0" }));
        assert_eq!((idx["versionId"].as_str(), idx["name"].as_str(), idx["formatVersion"].as_u64()), (Some("2.0"), Some("Meu"), Some(1)));
        assert_eq!(idx["files"][0]["path"], "mods/sodium-1.0.jar");
        assert_eq!(idx["files"][0]["env"], json!({ "client": "required", "server": "required" }));
        assert!(text.contains("\n  \""), "JSON com 2 espaços");
        let back = describe(&dest).unwrap();
        assert_eq!((back.mc_version.as_str(), back.loader.as_str()), ("1.20.1", "fabric"));
        assert_eq!(export_file(&m, data, "naoexiste", &dest, "1").await.unwrap_err(), MrpackError::NotFound);
    }

    /// Modrinth de teste com um modpack (P) cujo arquivo é um `.mrpack` montado aqui, e um mod (M).
    fn modpack_server(mrpack: Vec<u8>) -> crate::testserver::Server {
        let sha512 = hex_of(Algo::Sha512, &mrpack);
        crate::testserver::serve_fn(move |req| {
            let base = format!("http://{}", req.headers.get("host").cloned().unwrap_or_default());
            let version = |id: &str, project: &str, number: &str| json!({
                "id": id, "project_id": project, "version_number": number, "version_type": "release", "loaders": ["fabric"],
                "files": [{ "url": format!("{base}/files/pack.mrpack"), "filename": "pack.mrpack", "primary": true, "hashes": { "sha512": sha512 } }]
            });
            match req.path.as_str() {
                "/v2/version/old" => crate::testserver::Reply::json(200, &version("old", "P", "1.0")),
                "/v2/version/other" => crate::testserver::Reply::json(200, &version("other", "Q", "9.9")),
                "/v2/project/P" => crate::testserver::Reply::json(200, &json!({ "id": "P", "slug": "pack", "title": "Pack Legal", "project_type": "modpack", "icon_url": format!("{base}/icon.webp") })),
                "/v2/project/M" => crate::testserver::Reply::json(200, &json!({ "id": "M", "slug": "mod", "title": "Mod", "project_type": "mod" })),
                "/v2/project/P/version" => crate::testserver::Reply::json(200, &json!([{
                    "id": "ver1", "project_id": "P", "version_number": "1.2", "version_type": "release", "loaders": ["fabric"],
                    "files": [{ "url": format!("{base}/files/pack.mrpack"), "filename": "pack.mrpack", "primary": true, "hashes": { "sha512": sha512 } }]
                }])),
                "/files/pack.mrpack" => crate::testserver::Reply::bytes(200, mrpack.clone()),
                "/icon.webp" => crate::testserver::Reply::bytes(200, b"RIFFwebp".to_vec()),
                _ => crate::testserver::Reply::json(404, &json!({})),
            }
        })
    }

    #[tokio::test]
    async fn installs_a_modrinth_modpack() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let file = pack(tmp.path(), Some(index(json!([]))), &[("overrides/options.txt", b"x")]);
        let srv = modpack_server(fs::read(file).unwrap());
        let m = Modrinth::with_api("6.0.0", &format!("{}/v2", srv.base)).unwrap();
        let client = crate::download::client("6.0.0").unwrap();
        let seen = Mutex::new(Vec::new());
        let status = |s: &str| seen.lock().unwrap().push(s.to_string());
        let progress = |_: crate::download::engine::Progress| {};
        let ev = Events { status: &status, progress: &progress };
        let inst = install_from_modrinth(&m, &client, &data, "P", None, &allowed_url, &AtomicBool::new(false), &ev).await.unwrap();
        assert_eq!(inst.name, "Pack Legal");
        let src = inst.source.clone().unwrap();
        assert_eq!((src["kind"].as_str(), src["projectId"].as_str(), src["versionId"].as_str(), src["version"].as_str()), (Some("modrinth"), Some("P"), Some("ver1"), Some("1.2")));
        assert!(store::icon_path(&data, &inst).is_some_and(|p| p.extension().unwrap() == "webp"), "ícone com a extensão da URL");
        assert!(store::game_dir(&data, &inst.id).unwrap().join("options.txt").exists());
        assert_eq!(seen.lock().unwrap()[0], "Baixando Pack Legal");
        let leftovers = fs::read_dir(store::root(&data).join(".baixando")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(leftovers, 0, "o .mrpack baixado some");
    }

    #[tokio::test]
    async fn refuses_a_mod_project() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = modpack_server(Vec::new());
        let m = Modrinth::with_api("6.0.0", &format!("{}/v2", srv.base)).unwrap();
        let client = crate::download::client("6.0.0").unwrap();
        let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let e = install_from_modrinth(&m, &client, tmp.path(), "M", None, &allowed_url, &AtomicBool::new(false), &ev).await.unwrap_err();
        assert_eq!(e, MrpackError::NotModpack);
    }

    #[tokio::test]
    async fn install_from_modrinth_takes_chosen_version() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("dados");
        let file = pack(tmp.path(), Some(index(json!([]))), &[]);
        let srv = modpack_server(fs::read(file).unwrap());
        let m = Modrinth::with_api("6.0.0", &format!("{}/v2", srv.base)).unwrap();
        let client = crate::download::client("6.0.0").unwrap();
        let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let inst = install_from_modrinth(&m, &client, &data, "P", Some("old"), &allowed_url, &AtomicBool::new(false), &ev).await.unwrap();
        let src = inst.source.unwrap();
        assert_eq!((src["versionId"].as_str(), src["version"].as_str()), (Some("old"), Some("1.0")), "a antiga, não a mais nova");
    }

    #[tokio::test]
    async fn install_from_modrinth_refuses_version_of_other_project() {
        let tmp = tempfile::tempdir().unwrap();
        let file = pack(tmp.path(), Some(index(json!([]))), &[]);
        let srv = modpack_server(fs::read(file).unwrap());
        let m = Modrinth::with_api("6.0.0", &format!("{}/v2", srv.base)).unwrap();
        let client = crate::download::client("6.0.0").unwrap();
        let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let e = install_from_modrinth(&m, &client, &tmp.path().join("dados"), "P", Some("other"), &allowed_url, &AtomicBool::new(false), &ev).await.unwrap_err();
        assert_eq!(e, MrpackError::NotModpack);
        assert!(store::list(&tmp.path().join("dados")).is_empty());
    }

}
