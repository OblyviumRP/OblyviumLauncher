//! Arquivos e Forge de um modpack: `core/instalador.js` da 5.x até antes do `buildArgs` (que está em `args.rs`).

use super::{js_name, js_number, text};
use crate::config::profiles::now_iso;
use crate::distro::js_truthy;
use crate::download::cache::VerifyCache;
use crate::download::engine::{self, DlError, Options};
use crate::download::hash::Algo;
use crate::download::verify::{self, Mode};
use crate::download::{safe_join, write_atomic, Asset, Events};
use crate::launch::maven::js_string;
use crate::prepare::blocking;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

pub const LIBRARIES_URL: &str = "https://libraries.minecraft.net/";
pub const RESOURCES_URL: &str = "https://resources.download.minecraft.net";

/// O sistema como a 5.x enxerga: nome da Mojang (`windows`, `osx`, `linux`), arquitetura do Node (`x64`, `arm64`,
/// `ia32`) e `os.release()`.
#[derive(Clone, Debug, PartialEq)]
pub struct Platform {
    pub os: String,
    pub arch: String,
    pub release: String,
}

impl Platform {
    pub fn current() -> Self {
        Platform { os: crate::mojang::os().into(), arch: crate::mojang::node_arch().into(), release: crate::launch::os_release() }
    }

    /// `osName()`: com `-arm64`/`-arm32` no ARM.
    pub fn os_name(&self) -> String {
        let suffix = match self.arch.as_str() {
            "arm64" => "-arm64",
            "arm" => "-arm32",
            _ => "",
        };
        format!("{}{suffix}", self.os)
    }

    /// Separador do classpath (`SEP` da 5.x).
    pub fn separator(&self) -> &'static str {
        if self.os == "windows" {
            ";"
        } else {
            ":"
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum InstallError {
    Cancelled,
    BadPath(String),
    Download(String),
    Io(String),
    Processor(String),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstallError::Cancelled => write!(f, "Download cancelado."),
            InstallError::BadPath(p) => write!(f, "Caminho inválido no JSON da versão: {p}"),
            InstallError::Download(m) | InstallError::Io(m) | InstallError::Processor(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for InstallError {}

pub fn io_err(e: impl ToString) -> InstallError {
    InstallError::Io(e.to_string())
}

/// `ruleMatches`: `features` lista as ligadas; as outras são falsas.
pub fn rule_matches(rule: &Value, features: &[(&str, bool)], p: &Platform) -> bool {
    let os = &rule["os"];
    if js_truthy(os) {
        let name = &os["name"];
        if js_truthy(name) && name.as_str() != Some(p.os_name().as_str()) {
            return false;
        }
        let arch = &os["arch"];
        let arch_ok = if arch == "x86" { p.arch == "ia32" } else { arch.as_str() == Some(p.arch.as_str()) };
        if js_truthy(arch) && !arch_ok {
            return false;
        }
        let version = &os["version"];
        if js_truthy(version) && !Regex::new(&js_string(version)).is_ok_and(|re| re.is_match(&p.release)) {
            return false;
        }
    }
    if let Some(f) = rule["features"].as_object() {
        for (k, v) in f {
            let on = features.iter().any(|(n, on)| n == k && *on);
            if !v.is_null() && on != js_truthy(v) {
                return false;
            }
        }
    }
    true
}

/// `allowed`: sem regras vale; senão a última regra que casa decide.
pub fn allowed(rules: &Value, features: &[(&str, bool)], p: &Platform) -> bool {
    let Some(list) = rules.as_array().filter(|l| !l.is_empty()) else { return true };
    let mut ok = false;
    for r in list {
        if rule_matches(r, features, p) {
            ok = r["action"] == "allow";
        }
    }
    ok
}

/// `mavenPath` da 5.x (`grupo:artefato:versão[:classificador][@extensão]`). Não é o `launch::maven` do helios.
pub fn maven_path(coord: &str) -> String {
    let mut at = coord.split('@');
    let main = at.next().unwrap_or("");
    let ext = at.next().unwrap_or("jar");
    let p: Vec<&str> = main.split(':').collect();
    // Parte ausente: o `join` do JS escreve "", o template escreve "undefined".
    let (a, v) = (p.get(1).copied(), p.get(2).copied());
    let c = p.get(3).filter(|c| !c.is_empty()).map(|c| format!("-{c}")).unwrap_or_default();
    let mut parts: Vec<String> = p[0].split('.').map(String::from).collect();
    let file = format!("{}-{}{c}.{ext}", a.unwrap_or("undefined"), v.unwrap_or("undefined"));
    parts.extend([a.unwrap_or("").to_string(), v.unwrap_or("").to_string(), file]);
    parts.join("/")
}

/// Um arquivo de biblioteca: caminho relativo a `libraries`, endereço, sha1 e tamanho.
pub struct LibFile {
    pub rel: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

pub struct Native {
    pub file: LibFile,
    /// Prefixos que não saem do jar (`extract.exclude`, ou `META-INF/`).
    pub exclude: Vec<String>,
}

pub fn library_artifact(lib: &Value) -> LibFile {
    let art = &lib["downloads"]["artifact"];
    let mp = maven_path(&js_name(&lib["name"]));
    LibFile {
        url: art["url"].as_str().map_or_else(|| format!("{}{mp}", lib["url"].as_str().unwrap_or(LIBRARIES_URL)), String::from),
        rel: art["path"].as_str().map_or(mp, String::from),
        sha1: art["sha1"].as_str().map(String::from),
        size: art["size"].as_u64(),
    }
}

pub fn native_artifact(lib: &Value, p: &Platform) -> Option<Native> {
    let natives = &lib["natives"];
    if !js_truthy(natives) {
        return None;
    }
    let key = [&natives[p.os_name().as_str()], &natives[p.os.as_str()]].into_iter().find(|k| !k.is_null())?;
    let classifier = js_string(key).replacen("${arch}", if p.arch == "ia32" { "32" } else { "64" }, 1);
    let art = &lib["downloads"]["classifiers"][classifier.as_str()];
    let name = js_name(&lib["name"]);
    let mut gav = name.split(':');
    let mut next = || gav.next().unwrap_or("undefined").to_string();
    let (g, a, v) = (next(), next(), next());
    let coord = format!("{g}:{a}:{v}:{classifier}");
    let rel = art["path"].as_str().map_or_else(|| maven_path(&coord), String::from);
    let url = art["url"].as_str().map_or_else(|| format!("{}{rel}", lib["url"].as_str().unwrap_or(LIBRARIES_URL)), String::from);
    let exclude = lib["extract"]["exclude"].as_array().map_or_else(|| vec!["META-INF/".to_string()], |l| l.iter().map(js_string).collect());
    Some(Native { file: LibFile { rel, url, sha1: art["sha1"].as_str().map(String::from), size: art["size"].as_u64() }, exclude })
}

/// Nativo no formato novo (artefato `...natives...` ou classificador `natives-...`), sem o mapa `natives`.
pub fn is_new_style_native(lib: &Value) -> bool {
    let name = js_name(&lib["name"]);
    let p: Vec<&str> = name.split(':').collect();
    p.get(1).is_some_and(|a| a.contains("natives")) || p.get(3).is_some_and(|c| c.starts_with("natives-"))
}

pub fn lib_dir(common: &Path) -> PathBuf {
    common.join("libraries")
}

/// Junta um caminho que veio do JSON remoto; `..`, absoluto e nome reservado dão erro (a 5.x juntava direto).
pub fn join(base: &Path, rel: &str) -> Result<PathBuf, InstallError> {
    safe_join(base, rel).ok_or_else(|| InstallError::BadPath(rel.into()))
}

pub fn client_jar(common: &Path, version: &Value) -> Result<PathBuf, InstallError> {
    let id = js_name(&version["id"]);
    join(&common.join("versions"), &format!("{id}/{id}.jar"))
}

/// Onde vão os assets das versões antigas: `resources` do jogo ou `assets/virtual/<índice>`.
pub fn legacy_assets_dir(common: &Path, version: &Value, game_dir: &Path, index: &Value) -> Result<Option<PathBuf>, InstallError> {
    if js_truthy(&index["map_to_resources"]) {
        return Ok(Some(game_dir.join("resources")));
    }
    if js_truthy(&index["virtual"]) {
        return join(&common.join("assets").join("virtual"), &js_name(&version["assetIndex"]["id"])).map(Some);
    }
    Ok(None)
}

pub fn sha1(v: &Value) -> Option<(Algo, String)> {
    v.as_str().map(|h| (Algo::Sha1, h.to_string()))
}

/// Endereço vazio quando falta: o `downloadAll` da 5.x pulava o item sem `url`.
fn url_of(v: &Value) -> String {
    if js_truthy(v) {
        js_string(v)
    } else {
        String::new()
    }
}

fn lib_asset(libs: &Path, f: LibFile) -> Result<Asset, InstallError> {
    Ok(Asset { path: join(libs, &f.rel)?, url: f.url, size: f.size, hash: f.sha1.map(|h| (Algo::Sha1, h)) })
}

/// `collect` + `assetItems`: por biblioteca o nativo e depois o artefato, o cliente, o log config e os objetos.
pub fn files(common: &Path, version: &Value, index: &Value, p: &Platform) -> Result<Vec<Asset>, InstallError> {
    let libs = lib_dir(common);
    let mut out = Vec::new();
    for lib in version["libraries"].as_array().into_iter().flatten() {
        if !allowed(&lib["rules"], &[], p) || lib["downloadable"] == Value::Bool(false) {
            continue;
        }
        if let Some(n) = native_artifact(lib, p) {
            out.push(lib_asset(&libs, n.file)?);
        }
        if js_truthy(&lib["natives"]) && !js_truthy(&lib["downloads"]["artifact"]) {
            continue;
        }
        out.push(lib_asset(&libs, library_artifact(lib))?);
    }
    let client = &version["downloads"]["client"];
    if js_truthy(client) {
        out.push(Asset { url: url_of(&client["url"]), path: client_jar(common, version)?, size: client["size"].as_u64(), hash: sha1(&client["sha1"]) });
    }
    let log = &version["logging"]["client"]["file"];
    if js_truthy(log) {
        let path = join(&common.join("assets").join("log_configs"), &js_name(&log["id"]))?;
        out.push(Asset { url: url_of(&log["url"]), path, size: log["size"].as_u64(), hash: sha1(&log["sha1"]) });
    }
    let objects = common.join("assets").join("objects");
    for o in index["objects"].as_object().into_iter().flatten().map(|(_, o)| o) {
        let h = js_string(&o["hash"]);
        let pre = h.get(..2).unwrap_or(&h);
        out.push(Asset {
            url: format!("{RESOURCES_URL}/{pre}/{h}"),
            path: join(&objects, &format!("{pre}/{h}"))?,
            size: o["size"].as_u64(),
            hash: Some((Algo::Sha1, h.clone())),
        });
    }
    Ok(out)
}

/// `copyLegacyAssets`: copia cada objeto para o nome antigo; o que já existe fica.
pub fn copy_legacy_assets(common: &Path, version: &Value, game_dir: &Path, index: &Value) -> Result<(), InstallError> {
    let Some(dest) = legacy_assets_dir(common, version, game_dir, index)? else { return Ok(()) };
    let objects = common.join("assets").join("objects");
    for (name, o) in index["objects"].as_object().into_iter().flatten() {
        let target = join(&dest, name)?;
        if target.exists() {
            continue;
        }
        let h = js_string(&o["hash"]);
        let from = join(&objects, &format!("{}/{h}", h.get(..2).unwrap_or(&h)))?;
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
        }
        fs::copy(&from, &target).map_err(io_err)?;
    }
    Ok(())
}

/// `javaMajor`: 8 quando a versão não diz.
pub fn java_major(version: &Value) -> u32 {
    let n = js_number(&version["javaVersion"]["majorVersion"]);
    if n.is_nan() || n <= 0.0 {
        8
    } else {
        n as u32
    }
}

/// Uma chamada de processador do Forge (o que a 5.x passava ao `spawn`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessorCall {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

/// Roda um processador e espera. Com `cancel` marcado, mata o processo. O app usa `spawn_processor`.
pub type Runner<'a> = &'a (dyn Fn(&ProcessorCall, &AtomicBool) -> Result<(), String> + Sync);

/// `{CHAVE}` dos argumentos (o `\w` do JS é só ASCII).
static DATA_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([A-Za-z0-9_]+)\}").expect("regex"));
static MAIN_CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Main-Class:\s*(.+)$").expect("regex"));

/// `/^\[.+\]$/`: o que está entre os colchetes.
fn bracketed(s: &str) -> Option<&str> {
    (s.len() > 2 && s.starts_with('[') && s.ends_with(']')).then(|| &s[1..s.len() - 1])
}

/// `/^'.*'$/`: o que está entre as aspas.
fn quoted(s: &str) -> Option<&str> {
    (s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'')).then(|| &s[1..s.len() - 1])
}

fn main_class_of(jar: &Path) -> Result<String, InstallError> {
    let name = jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut zip = zip::ZipArchive::new(fs::File::open(jar).map_err(io_err)?).map_err(|e| io_err(format!("{name}: {e}")))?;
    let mut text = String::new();
    if let Ok(mut e) = zip.by_name("META-INF/MANIFEST.MF") {
        let mut b = Vec::new();
        e.read_to_end(&mut b).map_err(io_err)?;
        text = String::from_utf8_lossy(&b).into_owned();
    }
    MAIN_CLASS
        .captures(&text)
        .map(|c| c[1].trim().to_string())
        .ok_or_else(|| InstallError::Processor(format!("Sem Main-Class em {name}")))
}

/// `runProcessors`: os processadores do lado do cliente, uma vez por versão (marcador `.processado`).
pub fn run_processors(
    common: &Path,
    version: &Value,
    java: &Path,
    p: &Platform,
    cancel: &AtomicBool,
    status: &(dyn Fn(&str) + Sync),
    run: Runner,
) -> Result<(), InstallError> {
    let Some(all) = version["processors"].as_array().filter(|l| !l.is_empty()) else { return Ok(()) };
    let marker = join(&common.join("versions"), &format!("{}/.processado", js_name(&version["id"])))?;
    if marker.exists() {
        return Ok(());
    }
    let libs = lib_dir(common);
    let lib = |coord: &str| join(&libs, &maven_path(coord)).map(|p| text(&p));
    let value = |v: &Value| -> Result<String, InstallError> {
        let s = js_string(v);
        match bracketed(&s) {
            Some(c) => lib(c),
            None => Ok(quoted(&s).unwrap_or(&s).to_string()),
        }
    };
    let inherits = &version["inheritsFrom"];
    let mut data: HashMap<String, String> = HashMap::from([
        ("SIDE".to_string(), "client".to_string()),
        ("MINECRAFT_JAR".to_string(), text(&client_jar(common, version)?)),
        ("MINECRAFT_VERSION".to_string(), js_name(if inherits.is_null() { &version["id"] } else { inherits })),
        ("ROOT".to_string(), text(common)),
        ("LIBRARY_DIR".to_string(), text(&libs)),
    ]);
    for (k, v) in version["data"].as_object().into_iter().flatten() {
        let side = if v["client"].is_null() { v } else { &v["client"] };
        data.insert(k.clone(), value(side)?);
    }
    let steps: Vec<&Value> = all.iter().filter(|s| s["sides"].as_array().is_none_or(|sides| sides.iter().any(|x| x == "client"))).collect();
    for (n, step) in steps.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(InstallError::Cancelled);
        }
        status(&format!("Instalando o Forge ({}/{})", n + 1, steps.len()));
        let jar = join(&libs, &maven_path(&js_name(&step["jar"])))?;
        let mut cp = vec![text(&jar)];
        for c in step["classpath"].as_array().into_iter().flatten() {
            cp.push(lib(&js_string(c))?);
        }
        let mut args = vec!["-cp".to_string(), cp.join(p.separator()), main_class_of(&jar)?];
        for a in step["args"].as_array().into_iter().flatten() {
            let replaced = DATA_KEY
                .replace_all(&js_string(a), |c: &regex::Captures| data.get(&c[1]).cloned().unwrap_or_else(|| c[0].to_string()))
                .into_owned();
            args.push(match bracketed(&replaced) {
                Some(c) => lib(c)?,
                None => replaced,
            });
        }
        let result = run(&ProcessorCall { program: java.to_path_buf(), args, cwd: common.to_path_buf() }, cancel);
        if cancel.load(Ordering::Relaxed) {
            return Err(InstallError::Cancelled);
        }
        result.map_err(InstallError::Processor)?;
    }
    write_atomic(&marker, now_iso().as_bytes()).map_err(InstallError::Io)
}

/// `(out + d).slice(-4000)`.
fn keep_tail(mut tail: String, chunk: &str) -> String {
    tail.push_str(chunk);
    let n = tail.chars().count();
    if n > 4000 {
        tail = tail.chars().skip(n - 4000).collect();
    }
    tail
}

/// O processador de verdade: `java -cp ... Main args` em `common`, sem janela, guardando o fim da saída.
pub fn spawn_processor(call: &ProcessorCall, cancel: &AtomicBool) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(&call.program);
    cmd.args(&call.args).current_dir(&call.cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: sem console piscando a cada processador.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let tail = Arc::new(Mutex::new(String::new()));
    let pipes: Vec<Box<dyn Read + Send>> = [
        child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>),
        child.stderr.take().map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    let readers: Vec<_> = pipes
        .into_iter()
        .map(|mut r| {
            let tail = tail.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                while let Ok(n) = r.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    let mut t = tail.lock().unwrap_or_else(PoisonError::into_inner);
                    *t = keep_tail(std::mem::take(&mut *t), &String::from_utf8_lossy(&b[..n]));
                }
            })
        })
        .collect();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Download cancelado.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    for r in readers {
        let _ = r.join();
    }
    if status.success() {
        return Ok(());
    }
    let out = tail.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let lines: Vec<&str> = out.trim().split('\n').collect();
    let code = status.code().map_or_else(|| "null".to_string(), |c| c.to_string());
    Err(format!("Processador do Forge falhou ({code}): {}", lines[lines.len().saturating_sub(5)..].join(" | ")))
}

/// O que o `install` precisa.
pub struct Job<'a> {
    pub client: &'a reqwest::Client,
    pub common: &'a Path,
    pub game_dir: &'a Path,
    pub version: &'a Value,
    pub java: &'a Path,
    pub platform: &'a Platform,
    /// Cache de verificação (o mesmo do Jogar dos servidores).
    pub cache: &'a Mutex<VerifyCache>,
    pub cancel: &'a AtomicBool,
    pub events: &'a Events<'a>,
    pub run: Runner<'a>,
}

/// Confere (hash, com cache) e baixa o que falta ou não bate.
async fn fetch(j: &Job<'_>, list: &[Asset]) -> Result<(), InstallError> {
    // Como o `downloadAll` da 5.x: sem endereço não entra, e o primeiro de cada caminho vale.
    let mut seen = std::collections::HashSet::new();
    let list: Vec<Asset> = list.iter().filter(|a| !a.url.is_empty() && seen.insert(a.path.clone())).cloned().collect();
    // Progresso da conferência a cada 50 arquivos, como a fase `verify` da 5.x.
    let tick = |done: usize, total: usize| {
        if done.is_multiple_of(50) {
            (j.events.progress)(engine::Progress { done: done as u64, total: total as u64, speed: 0, file: String::new(), files: 0 });
        }
    };
    let bad = blocking(|| verify::invalid_until(&list, Mode::Quick, j.cache, &tick, j.cancel));
    if j.cancel.load(Ordering::Relaxed) {
        return Err(InstallError::Cancelled);
    }
    engine::download_all(j.client, &bad, &Options::default(), j.cancel, j.events.progress).await.map_err(|e| match e {
        DlError::Cancelled => InstallError::Cancelled,
        e => InstallError::Download(e.to_string()),
    })?;
    verify::remember(j.cache, &bad);
    Ok(())
}

async fn load_asset_index(j: &Job<'_>) -> Result<Value, InstallError> {
    let ai = &j.version["assetIndex"];
    if !js_truthy(ai) {
        return Err(io_err("A versão não tem índice de assets."));
    }
    let path = join(&j.common.join("assets").join("indexes"), &format!("{}.json", js_name(&ai["id"])))?;
    fetch(j, &[Asset { url: js_string(&ai["url"]), path: path.clone(), size: ai["size"].as_u64(), hash: sha1(&ai["sha1"]) }]).await?;
    let bytes = fs::read(&path).map_err(io_err)?;
    serde_json::from_slice(&bytes).map_err(io_err)
}

/// `install` da 5.x: índice de assets, arquivos que faltam, assets antigos e processadores do Forge. Devolve o índice
/// (os argumentos precisam dele).
pub async fn install(j: &Job<'_>) -> Result<Value, InstallError> {
    (j.events.status)("Conferindo os arquivos do jogo");
    let index = load_asset_index(j).await?;
    let all = files(j.common, j.version, &index, j.platform)?;
    fetch(j, &all).await?;
    if j.cancel.load(Ordering::Relaxed) {
        return Err(InstallError::Cancelled);
    }
    blocking(|| copy_legacy_assets(j.common, j.version, j.game_dir, &index))?;
    blocking(|| run_processors(j.common, j.version, j.java, j.platform, j.cancel, j.events.status, j.run))?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use crate::download::cache::VerifyCache;
    use crate::download::engine::Progress;
    use crate::download::hash::hex_of;
    use crate::download::Events;
    use crate::testserver::{serve_routes, Route};
    use std::io::Write;
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    /// Jar com só o manifesto.
    fn jar_with_main(main: &str) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("META-INF/MANIFEST.MF", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(format!("Manifest-Version: 1.0\r\nMain-Class: {main}\r\n").as_bytes()).unwrap();
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn processors_like_the_5x() {
        let tmp = tempfile::tempdir().unwrap();
        let common = tmp.path().join("common");
        let libs = lib_dir(&common);
        let tool = libs.join("net").join("x").join("tool").join("1").join("tool-1.jar");
        fs::create_dir_all(tool.parent().unwrap()).unwrap();
        fs::write(&tool, jar_with_main("net.x.Tool")).unwrap();
        let version = json!({
            "id": "1.20.1-forge-47", "inheritsFrom": "1.20.1",
            "data": {
                "MAPPINGS": { "client": "[de.oceanlabs.mcp:mcp_config:1.20.1@txt]", "server": "[x:y:1]" },
                "MCP_VERSION": { "client": "'20230612'" },
                "PLAIN": "texto"
            },
            "processors": [
                { "jar": "net.x:tool:1", "classpath": ["a:b:1", "c:d:2"], "args": ["--a", "{MAPPINGS}", "--v", "{MCP_VERSION}", "{MINECRAFT_VERSION}", "{SIDE}", "{PLAIN}", "{INSTALLER}", "[e:f:3]", "{ROOT}/x"] },
                { "jar": "net.x:tool:1", "sides": ["server"] },
                { "jar": "net.x:tool:1", "sides": ["client", "server"], "args": [] }
            ]
        });
        let calls = Mutex::new(Vec::new());
        let statuses = Mutex::new(Vec::new());
        let record = |c: &ProcessorCall, _: &AtomicBool| -> Result<(), String> {
            calls.lock().unwrap().push(c.clone());
            Ok(())
        };
        let java = Path::new("C:/java/bin/javaw.exe");
        run_processors(&common, &version, java, &win(), &AtomicBool::new(false), &|s: &str| statuses.lock().unwrap().push(s.to_string()), &record).unwrap();
        let calls = calls.into_inner().unwrap();
        assert_eq!(statuses.into_inner().unwrap(), vec!["Instalando o Forge (1/2)", "Instalando o Forge (2/2)"], "o de servidor fica de fora");
        assert_eq!(calls.len(), 2);
        let lib = |r: &str| text(&join(&libs, r).unwrap());
        assert_eq!(calls[0].program, java);
        assert_eq!(calls[0].cwd, common);
        assert_eq!(
            calls[0].args,
            vec![
                "-cp".to_string(),
                format!("{};{};{}", text(&tool), lib("a/b/1/b-1.jar"), lib("c/d/2/d-2.jar")),
                "net.x.Tool".into(),
                "--a".into(),
                lib("de/oceanlabs/mcp/mcp_config/1.20.1/mcp_config-1.20.1.txt"),
                "--v".into(),
                "20230612".into(),
                "1.20.1".into(),
                "client".into(),
                "texto".into(),
                "{INSTALLER}".into(),
                lib("e/f/3/f-3.jar"),
                format!("{}/x", text(&common)),
            ]
        );
        assert!(common.join("versions").join("1.20.1-forge-47").join(".processado").exists());

        let again = Mutex::new(0);
        let count = |_: &ProcessorCall, _: &AtomicBool| -> Result<(), String> {
            *again.lock().unwrap() += 1;
            Ok(())
        };
        run_processors(&common, &version, java, &win(), &AtomicBool::new(false), &|_: &str| {}, &count).unwrap();
        assert_eq!(*again.lock().unwrap(), 0, "com o marcador não roda de novo");
    }

    #[test]
    fn processor_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let common = tmp.path().join("common");
        let tool = lib_dir(&common).join("a").join("t").join("1").join("t-1.jar");
        fs::create_dir_all(tool.parent().unwrap()).unwrap();
        fs::write(&tool, jar_with_main("a.T")).unwrap();
        let version = json!({ "id": "v", "processors": [{ "jar": "a:t:1" }] });
        let java = Path::new("java");
        let fail = |_: &ProcessorCall, _: &AtomicBool| -> Result<(), String> { Err("Processador do Forge falhou (1): x".into()) };
        assert_eq!(
            run_processors(&common, &version, java, &win(), &AtomicBool::new(false), &|_: &str| {}, &fail),
            Err(InstallError::Processor("Processador do Forge falhou (1): x".into()))
        );
        assert!(!common.join("versions").join("v").join(".processado").exists());
        let ok = |_: &ProcessorCall, _: &AtomicBool| -> Result<(), String> { Ok(()) };
        assert_eq!(run_processors(&common, &version, java, &win(), &AtomicBool::new(true), &|_: &str| {}, &ok), Err(InstallError::Cancelled));
        let no_main = json!({ "id": "w", "processors": [{ "jar": "a:sem:1" }] });
        let jar = lib_dir(&common).join("a").join("sem").join("1").join("sem-1.jar");
        fs::create_dir_all(jar.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
        w.start_file("x.txt", zip::write::SimpleFileOptions::default()).unwrap();
        w.finish().unwrap();
        assert_eq!(
            run_processors(&common, &no_main, java, &win(), &AtomicBool::new(false), &|_: &str| {}, &ok),
            Err(InstallError::Processor("Sem Main-Class em sem-1.jar".into()))
        );
    }

    #[cfg(windows)]
    #[test]
    fn real_processor_reports_the_tail_and_can_be_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let call = |args: &[&str]| ProcessorCall { program: "cmd".into(), args: args.iter().map(|s| s.to_string()).collect(), cwd: tmp.path().to_path_buf() };
        assert_eq!(spawn_processor(&call(&["/c", "exit 0"]), &AtomicBool::new(false)), Ok(()));
        let err = spawn_processor(&call(&["/c", "echo l1& echo l2& echo l3& echo l4& echo l5& echo l6& exit 3"]), &AtomicBool::new(false)).unwrap_err();
        assert!(err.starts_with("Processador do Forge falhou (3): "), "{err}");
        assert!(err.contains("l6") && !err.contains("l1"), "só as 5 últimas linhas: {err}");
        let stop = AtomicBool::new(false);
        let started = std::time::Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(300));
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            });
            assert!(spawn_processor(&call(&["/c", "ping -n 6 127.0.0.1 > nul"]), &stop).is_err());
        });
        assert!(started.elapsed() < std::time::Duration::from_secs(4), "o Parar mata o processo");
        assert_eq!(keep_tail("a".repeat(3990), &"b".repeat(20)).chars().count(), 4000);
    }

    #[tokio::test]
    async fn install_downloads_what_is_missing_and_runs_processors_once() {
        let tmp = tempfile::tempdir().unwrap();
        let common = tmp.path().join("common");
        let game = tmp.path().join("jogo");
        let jar = jar_with_main("x.Main");
        let h = hex_of(Algo::Sha1, b"obj");
        let index = json!({ "virtual": true, "objects": { "a/b.txt": { "hash": h, "size": 3 } } });
        let index_bytes = serde_json::to_vec(&index).unwrap();
        let srv = serve_routes(vec![
            Route::bytes("/index.json", 200, index_bytes.clone()),
            Route::bytes("/lib.jar", 200, jar.clone()),
            Route::bytes("/client.jar", 200, b"client".to_vec()),
        ]);
        // O objeto já está no disco: nada vai para a Mojang.
        let obj = common.join("assets").join("objects").join(&h[..2]).join(&h);
        fs::create_dir_all(obj.parent().unwrap()).unwrap();
        fs::write(&obj, b"obj").unwrap();
        let version = json!({
            "id": "teste",
            "assetIndex": { "id": "t", "url": format!("{}/index.json", srv.base), "sha1": hex_of(Algo::Sha1, &index_bytes), "size": index_bytes.len() },
            "downloads": { "client": { "url": format!("{}/client.jar", srv.base), "sha1": hex_of(Algo::Sha1, b"client"), "size": 6 } },
            "libraries": [{ "name": "g:proc:1", "downloads": { "artifact": { "path": "g/proc/1/proc-1.jar", "url": format!("{}/lib.jar", srv.base), "sha1": hex_of(Algo::Sha1, &jar), "size": jar.len() } } }],
            "processors": [{ "jar": "g:proc:1", "args": ["{SIDE}"] }]
        });
        let cache = Mutex::new(VerifyCache::load(&tmp.path().join("verificados.json")));
        let statuses = Mutex::new(Vec::new());
        let calls = Mutex::new(Vec::new());
        let status = |s: &str| statuses.lock().unwrap().push(s.to_string());
        let progress = |_: Progress| {};
        let events = Events { status: &status, progress: &progress };
        let record = |c: &ProcessorCall, _: &AtomicBool| -> Result<(), String> {
            calls.lock().unwrap().push(c.args.clone());
            Ok(())
        };
        let cancel = AtomicBool::new(false);
        let p = win();
        let java = Path::new("java");
        let client = crate::download::client("6.0.0").unwrap();
        let job = Job { client: &client, common: &common, game_dir: &game, version: &version, java, platform: &p, cache: &cache, cancel: &cancel, events: &events, run: &record };
        assert_eq!(install(&job).await.unwrap(), index);
        assert_eq!(fs::read(common.join("versions").join("teste").join("teste.jar")).unwrap(), b"client");
        assert_eq!(fs::read(lib_dir(&common).join("g").join("proc").join("1").join("proc-1.jar")).unwrap(), jar);
        assert_eq!(fs::read(common.join("assets").join("virtual").join("t").join("a").join("b.txt")).unwrap(), b"obj");
        assert_eq!(statuses.lock().unwrap().clone(), vec!["Conferindo os arquivos do jogo", "Instalando o Forge (1/1)"]);
        assert_eq!(calls.lock().unwrap().len(), 1);
        let asked = srv.requests().len();
        assert_eq!(asked, 3);

        install(&job).await.unwrap();
        assert_eq!(srv.requests().len(), asked, "tudo confere: nada baixado de novo");
        assert_eq!(calls.lock().unwrap().len(), 1, "processadores só uma vez");

        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(install(&job).await, Err(InstallError::Cancelled));
    }

    fn win() -> Platform {
        Platform { os: "windows".into(), arch: "x64".into(), release: "10.0.26300".into() }
    }

    fn rel(common: &Path, a: &Asset) -> String {
        a.path.strip_prefix(common).unwrap().to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn maven_paths_like_the_5x() {
        assert_eq!(maven_path("a.b:c:1"), "a/b/c/1/c-1.jar");
        assert_eq!(maven_path("a:c:1:natives-windows"), "a/c/1/c-1-natives-windows.jar");
        assert_eq!(maven_path("a:c:1@zip"), "a/c/1/c-1.zip");
        assert_eq!(maven_path("a:c:1:extra@txt"), "a/c/1/c-1-extra.txt");
        assert_eq!(maven_path("a:c"), "a/c//c-undefined.jar", "o join do JS escreve a parte ausente vazia");
    }

    #[test]
    fn platform_names() {
        assert_eq!(win().os_name(), "windows");
        assert_eq!(Platform { arch: "arm64".into(), ..win() }.os_name(), "windows-arm64");
        assert_eq!(Platform { os: "linux".into(), arch: "arm".into(), ..win() }.os_name(), "linux-arm32");
        assert_eq!(win().separator(), ";");
        assert_eq!(Platform { os: "osx".into(), ..win() }.separator(), ":");
    }

    #[test]
    fn rules_like_the_5x() {
        let p = win();
        assert!(allowed(&json!(null), &[], &p));
        assert!(allowed(&json!([]), &[], &p));
        assert!(allowed(&json!([{ "action": "allow" }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "os": { "name": "osx" } }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow" }, { "action": "disallow", "os": { "name": "windows" } }]), &[], &p), "a última que casa decide");
        assert!(allowed(&json!([{ "action": "disallow", "os": { "name": "windows" } }, { "action": "allow" }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "os": { "name": "windows-arm64" } }]), &[], &p));
        assert!(allowed(&json!([{ "action": "allow", "os": { "arch": "x64" } }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "os": { "arch": "x86" } }]), &[], &p));
        assert!(allowed(&json!([{ "action": "allow", "os": { "arch": "x86" } }]), &[], &Platform { arch: "ia32".into(), ..win() }), "x86 é ia32");
        assert!(allowed(&json!([{ "action": "allow", "os": { "version": "^10\\." } }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "os": { "version": "^6\\." } }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "os": { "version": "(" } }]), &[], &p), "regex quebrada não casa");
        let custom = [("has_custom_resolution", true)];
        assert!(allowed(&json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), &custom, &p));
        assert!(!allowed(&json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), &[], &p));
        assert!(!allowed(&json!([{ "action": "allow", "features": { "is_demo_user": true } }]), &custom, &p), "feature desconhecida é falsa");
        assert!(allowed(&json!([{ "action": "allow", "features": { "is_demo_user": null } }]), &[], &p), "null não confere");
    }

    #[test]
    fn files_in_the_5x_order() {
        let common = Path::new("C:/c");
        let version = json!({
            "id": "1.20.1",
            "libraries": [
                { "name": "org.lwjgl:lwjgl:3.3.1", "downloads": {
                    "artifact": { "path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar", "url": "https://l/lwjgl.jar", "sha1": "a1", "size": 10 },
                    "classifiers": { "natives-windows": { "path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar", "url": "https://l/nat.jar", "sha1": "n1", "size": 5 } } },
                  "natives": { "windows": "natives-windows" } },
                { "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.1", "natives": { "windows": "natives-windows-${arch}" } },
                { "name": "net.fabricmc:intermediary:1.20.1", "url": "https://maven.fabricmc.net/" },
                { "name": "x:no-download:1", "downloadable": false },
                { "name": "x:mac-only:1", "rules": [{ "action": "allow", "os": { "name": "osx" } }] }
            ],
            "downloads": { "client": { "url": "https://l/client.jar", "sha1": "c1", "size": 99 } },
            "logging": { "client": { "argument": "-Dlog4j.configurationFile=${path}", "file": { "id": "client-1.12.xml", "url": "https://l/log.xml", "sha1": "l1", "size": 7 } } }
        });
        let index = json!({ "objects": { "a/b.ogg": { "hash": "ab12000000000000000000000000000000000000", "size": 3 } } });
        let list = files(common, &version, &index, &win()).unwrap();
        let got: Vec<(String, String, Option<String>, Option<u64>)> =
            list.iter().map(|a| (rel(common, a), a.url.clone(), a.hash.as_ref().map(|h| h.1.clone()), a.size)).collect();
        assert_eq!(
            got,
            vec![
                ("libraries/org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar".into(), "https://l/nat.jar".into(), Some("n1".into()), Some(5)),
                ("libraries/org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar".into(), "https://l/lwjgl.jar".into(), Some("a1".into()), Some(10)),
                (
                    "libraries/org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1-natives-windows-64.jar".into(),
                    "https://libraries.minecraft.net/org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1-natives-windows-64.jar".into(),
                    None,
                    None
                ),
                (
                    "libraries/net/fabricmc/intermediary/1.20.1/intermediary-1.20.1.jar".into(),
                    "https://maven.fabricmc.net/net/fabricmc/intermediary/1.20.1/intermediary-1.20.1.jar".into(),
                    None,
                    None
                ),
                ("versions/1.20.1/1.20.1.jar".into(), "https://l/client.jar".into(), Some("c1".into()), Some(99)),
                ("assets/log_configs/client-1.12.xml".into(), "https://l/log.xml".into(), Some("l1".into()), Some(7)),
                (
                    "assets/objects/ab/ab12000000000000000000000000000000000000".into(),
                    "https://resources.download.minecraft.net/ab/ab12000000000000000000000000000000000000".into(),
                    Some("ab12000000000000000000000000000000000000".into()),
                    Some(3)
                ),
            ]
        );
    }

    #[test]
    fn unsafe_paths_from_the_json_are_refused() {
        let common = Path::new("C:/c");
        let bad = json!({ "id": "1", "libraries": [{ "name": "a:b:1", "downloads": { "artifact": { "path": "../../fora.jar", "url": "https://l/x" } } }] });
        assert_eq!(files(common, &bad, &json!({}), &win()), Err(InstallError::BadPath("../../fora.jar".into())));
        let bad_id = json!({ "id": "..", "downloads": { "client": { "url": "https://l/c" } } });
        assert!(matches!(files(common, &bad_id, &json!({}), &win()), Err(InstallError::BadPath(_))));
        let bad_object = json!({ "objects": { "x": { "hash": "../../../x" } } });
        assert!(matches!(files(common, &json!({ "id": "1" }), &bad_object, &win()), Err(InstallError::BadPath(_))));
    }

    #[test]
    fn legacy_assets() {
        let tmp = tempfile::tempdir().unwrap();
        let common = tmp.path().join("common");
        let game = tmp.path().join("jogo");
        let version = json!({ "assetIndex": { "id": "legacy" } });
        let h = "ab12000000000000000000000000000000000000";
        let obj = common.join("assets").join("objects").join("ab").join(h);
        fs::create_dir_all(obj.parent().unwrap()).unwrap();
        fs::write(&obj, b"som").unwrap();
        let objects = json!({ "sound/a.ogg": { "hash": h } });

        assert_eq!(legacy_assets_dir(&common, &version, &game, &json!({ "objects": objects })).unwrap(), None);
        copy_legacy_assets(&common, &version, &game, &json!({ "objects": objects })).unwrap();
        assert!(!game.exists());

        let virt = json!({ "virtual": true, "objects": objects });
        assert_eq!(legacy_assets_dir(&common, &version, &game, &virt).unwrap(), Some(common.join("assets").join("virtual").join("legacy")));
        copy_legacy_assets(&common, &version, &game, &virt).unwrap();
        assert_eq!(fs::read(common.join("assets").join("virtual").join("legacy").join("sound").join("a.ogg")).unwrap(), b"som");

        let res = json!({ "map_to_resources": true, "virtual": true, "objects": objects });
        let target = game.join("resources").join("sound").join("a.ogg");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"meu").unwrap();
        copy_legacy_assets(&common, &version, &game, &res).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"meu", "o que já existe fica");

        let escape = json!({ "virtual": true, "objects": { "../../fora.txt": { "hash": h } } });
        assert!(matches!(copy_legacy_assets(&common, &version, &game, &escape), Err(InstallError::BadPath(_))));
    }

    #[test]
    fn missing_urls_are_empty() {
        assert_eq!(url_of(&Value::Null), "");
        assert_eq!(url_of(&json!("")), "");
        assert_eq!(url_of(&json!("https://x/a.jar")), "https://x/a.jar");
    }

    #[test]
    fn java_major_defaults_to_8() {
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": 21 } })), 21);
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": "17" } })), 17);
        assert_eq!(java_major(&json!({})), 8);
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": "x" } })), 8);
    }
}
