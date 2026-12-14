//! Modrinth (`modrinth.js`): busca, página do projeto, identificação e atualização dos arquivos do perfil.
//!
//! A staff bloqueia projetos por servidor na distribuição: `"modrinth": { "blocked": ["xaeros-minimap", "AANobbMI"] }`
//! (slug ou id do projeto).

#[cfg(test)]
pub(crate) mod fake;
pub mod install;

use crate::distro::Server;
use crate::download::hash::{same, Algo, Hasher};
use crate::profile_content::{Code, ContentError, Kind, Source};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub const API: &str = "https://api.modrinth.com/v2";
pub const PAGE_SIZE: u64 = 20;
const LOOKUP_TTL: Duration = Duration::from_secs(10 * 60);
/// Os status que o got 11 tenta de novo.
const RETRY_STATUS: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];

/// Versão do Minecraft e loader de um servidor (`None` no vanilla).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub game_version: String,
    pub loader: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub project_type: String,
    /// O resto do JSON (corpo, galeria, contadores...), lido pela casca.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Dependency {
    pub project_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct VersionFile {
    pub url: String,
    /// `None` quando a Modrinth manda outra coisa que não texto (vira `BadFilename`).
    #[serde(default, deserialize_with = "string_or_none")]
    pub filename: Option<String>,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
    /// Tamanho em bytes (vai no `.oblyvium` dos arquivos linkados).
    #[serde(default)]
    pub size: Option<u64>,
}

fn string_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?.as_str().map(str::to_string))
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub version_number: String,
    #[serde(default)]
    pub version_type: String,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    pub files: Vec<VersionFile>,
    #[serde(default)]
    pub date_published: Option<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
}

impl Version {
    /// O arquivo principal, ou o primeiro.
    pub fn primary_file(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

pub struct Search<'a> {
    pub query: &'a str,
    pub kind: Kind,
    pub categories: &'a [String],
    pub sort: &'a str,
    pub offset: u64,
}

#[derive(Debug)]
pub struct SearchPage {
    /// Os acertos como a Modrinth mandou (a casca monta o `SearchHit`).
    pub hits: Vec<Value>,
    pub total: u64,
    pub offset: u64,
}

/// `"mod"`, `"resourcepack"` ou `"shader"`.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Mod => "mod",
        Kind::ResourcePack => "resourcepack",
        Kind::Shader => "shader",
    }
}

pub fn server_target(server: &Server) -> Target {
    let loader = server.modules.iter().find_map(|m| match m.kind.as_str() {
        "ForgeHosted" | "Forge" => Some("forge"),
        "Fabric" => Some("fabric"),
        _ => None,
    });
    Target { game_version: server.mc_version().to_string(), loader: loader.map(str::to_string) }
}

/// Slugs e ids proibidos pela staff, em minúsculas, num conjunto só (Modrinth e CurseForge, como a 5.x).
/// No CurseForge, um id só de dígitos vira `cf:<id>`.
pub fn blocklist(server: &Server) -> HashSet<String> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut set = HashSet::new();
    for b in server.raw["modrinth"]["blocked"].as_array().into_iter().flatten() {
        set.insert(text(b).to_lowercase());
    }
    for b in server.raw["curseforge"]["blocked"].as_array().into_iter().flatten() {
        let s = text(b);
        set.insert(if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) { format!("cf:{s}") } else { s.to_lowercase() });
    }
    set
}

pub fn is_blocked(list: &HashSet<String>, id: Option<&str>, slug: Option<&str>) -> bool {
    [id, slug].into_iter().flatten().any(|v| list.contains(&v.to_lowercase()))
}

/// Loaders que um tipo de conteúdo aceita no servidor.
pub fn loaders_for(kind: &str, target: &Target) -> Vec<String> {
    match kind {
        "mod" => vec![target.loader.clone().unwrap_or_default()],
        "shader" => vec!["iris".into(), "optifine".into()],
        _ => vec!["minecraft".into()],
    }
}

/// O nome que a Modrinth (ou o CurseForge) anuncia, conferido antes de virar caminho: sem separador, sem `.`/`..`,
/// sem caractere proibido no Windows nem nome de dispositivo, e com a extensão do tipo.
pub fn safe_file_name(name: Option<&str>, kind: Kind) -> Result<&str, ContentError> {
    let bad = |n: &str| ContentError::new(Code::BadFilename, format!("Invalid file name: {n:?}"));
    let Some(name) = name else { return Err(bad("null")) };
    if name.is_empty() || name == "." || name == ".." || name.chars().any(|c| "<>:\"/\\|?*".contains(c) || (c as u32) < 0x20) {
        return Err(bad(name));
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or("");
    let device = ["con", "prn", "aux", "nul"].contains(&stem)
        || ((stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    // `path.extname`: do último ponto em diante, e nada se o único ponto é o primeiro caractere.
    let ext = match lower.rfind('.') {
        Some(i) if i > 0 => &lower[i..],
        _ => "",
    };
    if device || ext != kind.extension() {
        return Err(bad(name));
    }
    Ok(name)
}

/// `encodeURIComponent`.
pub(crate) fn encode_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Default)]
struct Caches {
    /// caminho + tamanho + data → sha1 (a 5.x não expira).
    sha1: HashMap<(PathBuf, u64, Option<SystemTime>), String>,
    versions: HashMap<String, (Instant, Option<Version>)>,
    projects: HashMap<String, (Instant, Project)>,
    categories: Option<Vec<Value>>,
}

pub struct Modrinth {
    api: String,
    http: reqwest::Client,
    files: reqwest::Client,
    cache: Mutex<Caches>,
}

fn unavailable(detail: impl Into<String>) -> ContentError {
    ContentError::new(Code::Unavailable, detail)
}

/// GET/POST com o comportamento do got 11 da 5.x: uma nova tentativa só no GET (o got não repete POST), esperando o
/// `Retry-After` (ou 1 s); `429` no fim vira `RateLimited`; o resto vira `Unavailable`. Usado também pelo CurseForge.
pub(crate) async fn request_json(build: impl Fn() -> reqwest::RequestBuilder, retry: bool, source: Source) -> Result<Value, ContentError> {
    let fail = |code: Code, detail: String| ContentError::new(code, detail).with_source(source);
    let mut tries = if retry { 2 } else { 1 };
    loop {
        tries -= 1;
        match build().send().await {
            Ok(r) if r.status().is_success() => return r.json::<Value>().await.map_err(|e| fail(Code::Unavailable, e.to_string())),
            Ok(r) => {
                let status = r.status().as_u16();
                if tries > 0 && RETRY_STATUS.contains(&status) {
                    let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok()).unwrap_or(1);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    continue;
                }
                if status == 429 {
                    return Err(fail(Code::RateLimited, "rate limit reached".into()));
                }
                return Err(fail(Code::Unavailable, format!("HTTP {status} from {}", r.url())));
            }
            Err(e) if tries > 0 && (e.is_timeout() || e.is_connect() || e.is_request()) => tokio::time::sleep(Duration::from_secs(1)).await,
            Err(e) => return Err(fail(Code::Unavailable, e.to_string())),
        }
    }
}

impl Modrinth {
    pub fn new(version: &str) -> Result<Self, String> {
        Self::with_api(version, API)
    }

    /// `api` muda só nos testes (a 5.x usa `OBLYVIUM_MODRINTH_API`).
    pub fn with_api(version: &str, api: &str) -> Result<Self, String> {
        let ua = format!("OblyviumRP/OblyviumLauncher/{version}");
        let http = reqwest::Client::builder().user_agent(&ua).timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
        // Sem prazo total, como o `got.stream` da 5.x: prazo para conectar e para o socket parado.
        let files = reqwest::Client::builder()
            .user_agent(&ua)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Modrinth { api: api.trim_end_matches('/').to_string(), http, files, cache: Mutex::new(Caches::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn call(&self, build: impl Fn() -> reqwest::RequestBuilder, retry: bool) -> Result<Value, ContentError> {
        request_json(build, retry, Source::Modrinth).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T, ContentError> {
        let url = format!("{}/{path}", self.api);
        let v = self.call(|| self.http.get(&url).query(query), true).await?;
        serde_json::from_value(v).map_err(|e| unavailable(format!("{path}: {e}")))
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        self.call(|| self.http.post(&url).json(body), false).await
    }

    /// sha1 do arquivo, guardado por caminho + tamanho + data.
    // shortcut: lê o arquivo dentro do async (arquivos de mod são pequenos); mover para spawn_blocking se pesar.
    pub(crate) fn sha1(&self, file: &Path) -> Result<String, ContentError> {
        let meta = std::fs::metadata(file).map_err(|e| ContentError::io(&e, file))?;
        let key = (file.to_path_buf(), meta.len(), meta.modified().ok());
        if let Some(h) = self.lock().sha1.get(&key) {
            return Ok(h.clone());
        }
        let h = crate::download::hash::hash_file(file, Algo::Sha1).map_err(|e| ContentError::io(&e, file))?;
        self.lock().sha1.insert(key, h.clone());
        Ok(h)
    }

    /// Hash → caminhos, na ordem em que apareceram.
    fn group_by_hash<'a>(&self, files: impl Iterator<Item = &'a Path>) -> Result<Vec<(String, Vec<PathBuf>)>, ContentError> {
        let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
        for f in files {
            let h = self.sha1(f)?;
            match groups.iter_mut().find(|(k, _)| *k == h) {
                Some((_, v)) => v.push(f.to_path_buf()),
                None => groups.push((h, vec![f.to_path_buf()])),
            }
        }
        Ok(groups)
    }

    /// Pergunta à Modrinth só os hashes sem resposta válida no cache (acerto ou "não reconhecido").
    async fn lookup_hashes(&self, hashes: &[String]) -> Result<(), ContentError> {
        let now = Instant::now();
        let missing: Vec<String> = {
            let c = self.lock();
            let mut seen = HashSet::new();
            hashes.iter().filter(|h| seen.insert(h.as_str())).filter(|h| c.versions.get(*h).is_none_or(|(until, _)| *until <= now)).cloned().collect()
        };
        if !missing.is_empty() {
            let found = self.post("version_files", &json!({ "hashes": missing, "algorithm": "sha1" })).await?;
            let mut c = self.lock();
            for h in &missing {
                let v = found.get(h).and_then(|v| serde_json::from_value(v.clone()).ok());
                c.versions.insert(h.clone(), (now + LOOKUP_TTL, v));
            }
        }
        Ok(())
    }

    /// Caminho → versão da Modrinth, só dos reconhecidos; cópias com o mesmo conteúdo entram todas.
    pub async fn identify_files(&self, files: &[PathBuf]) -> Result<HashMap<PathBuf, Version>, ContentError> {
        let groups = self.group_by_hash(files.iter().map(PathBuf::as_path))?;
        self.lookup_hashes(&groups.iter().map(|(h, _)| h.clone()).collect::<Vec<_>>()).await?;
        let c = self.lock();
        let mut out = HashMap::new();
        for (h, paths) in groups {
            if let Some((_, Some(v))) = c.versions.get(&h) {
                for p in paths {
                    out.insert(p, v.clone());
                }
            }
        }
        Ok(out)
    }

    /// sha1 → id do projeto, só dos reconhecidos, com o mesmo cache de `identify_files`.
    pub async fn projects_by_sha1(&self, sha1: &[String]) -> Result<HashMap<String, String>, ContentError> {
        self.lookup_hashes(sha1).await?;
        let c = self.lock();
        Ok(sha1.iter().filter_map(|h| match c.versions.get(h) {
            Some((_, Some(v))) => Some((h.clone(), v.project_id.clone())),
            _ => None,
        }).collect())
    }

    /// Os projetos pedidos, na ordem pedida (repetidos voltam repetidos), 10 minutos no cache.
    pub async fn projects(&self, ids: &[String]) -> Result<Vec<Project>, ContentError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let now = Instant::now();
        let missing: Vec<String> = {
            let c = self.lock();
            let mut seen = HashSet::new();
            ids.iter().filter(|i| seen.insert(i.as_str())).filter(|i| c.projects.get(*i).is_none_or(|(until, _)| *until <= now)).cloned().collect()
        };
        if !missing.is_empty() {
            let list: Vec<Project> = self.get("projects", &[("ids", serde_json::to_string(&missing).expect("lista"))]).await?;
            let mut c = self.lock();
            for p in list {
                c.projects.insert(p.id.clone(), (now + LOOKUP_TTL, p));
            }
        }
        let c = self.lock();
        Ok(ids.iter().filter_map(|i| c.projects.get(i).map(|(_, p)| p.clone())).collect())
    }

    pub async fn project(&self, id_or_slug: &str) -> Result<Project, ContentError> {
        self.get(&format!("project/{}", encode_component(id_or_slug)), &[]).await
    }

    /// Nomes das categorias do tipo (cabeçalho `categories`), em ordem. Uma chamada por sessão; falha não fica guardada.
    pub async fn categories(&self, kind: &str) -> Result<Vec<String>, ContentError> {
        let cached = self.lock().categories.clone();
        let all = match cached {
            Some(a) => a,
            None => {
                let a: Vec<Value> = self.get("tag/category", &[]).await?;
                self.lock().categories = Some(a.clone());
                a
            }
        };
        let mut names: Vec<String> = all
            .iter()
            .filter(|c| c["project_type"] == kind && c["header"] == "categories")
            .filter_map(|c| c["name"].as_str().map(str::to_string))
            .collect();
        names.sort();
        Ok(names)
    }

    /// Busca conteúdo compatível com o servidor. Mods nunca são buscados no vanilla. Proibidos e os do modpack saem
    /// depois da página (a página pode vir menor), e `total` é o da Modrinth, como na 5.x.
    pub async fn search(&self, o: &Search<'_>, target: &Target, blocked: &HashSet<String>, pack: &HashSet<String>) -> Result<SearchPage, ContentError> {
        if o.kind == Kind::Mod && target.loader.is_none() {
            return Ok(SearchPage { hits: Vec::new(), total: 0, offset: o.offset });
        }
        let kind = kind_name(o.kind);
        let mut facets = vec![vec![format!("project_type:{kind}")], vec![format!("versions:{}", target.game_version)]];
        if o.kind != Kind::ResourcePack {
            facets.push(loaders_for(kind, target).into_iter().map(|l| format!("categories:{l}")).collect());
        }
        if o.kind == Kind::Mod {
            facets.push(vec!["client_side:required".into(), "client_side:optional".into()]);
        }
        for c in o.categories {
            facets.push(vec![format!("categories:{c}")]);
        }
        let index = if o.sort == "relevance" && o.query.is_empty() { "downloads" } else { o.sort };
        let res: Value = self
            .get(
                "search",
                &[
                    ("query", o.query.to_string()),
                    ("facets", serde_json::to_string(&facets).expect("facets")),
                    ("index", index.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                    ("offset", o.offset.to_string()),
                ],
            )
            .await?;
        let hits = res["hits"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|h| {
                let id = h["project_id"].as_str().or(h["id"].as_str());
                !is_blocked(blocked, id, h["slug"].as_str()) && !id.is_some_and(|i| pack.contains(i))
            })
            .collect();
        Ok(SearchPage { hits, total: res["total_hits"].as_u64().unwrap_or(0), offset: res["offset"].as_u64().unwrap_or(o.offset) })
    }

    /// `searchModpacks`: modpacks de Fabric ou Forge, sem filtro de servidor.
    pub async fn search_modpacks(&self, query: &str, categories: &[String], sort: &str, offset: u64) -> Result<SearchPage, ContentError> {
        let mut facets = vec![vec!["project_type:modpack".to_string()], vec!["categories:fabric".to_string(), "categories:forge".to_string()]];
        facets.extend(categories.iter().map(|c| vec![format!("categories:{c}")]));
        let index = if sort == "relevance" && query.is_empty() { "downloads" } else { sort };
        let res: Value = self
            .get(
                "search",
                &[
                    ("query", query.to_string()),
                    ("facets", serde_json::to_string(&facets).expect("facets")),
                    ("index", index.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                    ("offset", offset.to_string()),
                ],
            )
            .await?;
        Ok(SearchPage {
            hits: res["hits"].as_array().cloned().unwrap_or_default(),
            total: res["total_hits"].as_u64().unwrap_or(0),
            offset: res["offset"].as_u64().unwrap_or(offset),
        })
    }

    /// Versões do modpack de Fabric, Forge, NeoForge ou vanilla, na ordem da API (a mais nova primeiro).
    pub async fn modpack_versions(&self, project_id: &str) -> Result<Vec<Version>, ContentError> {
        let versions: Vec<Version> = self.get(&format!("project/{}/version", encode_component(project_id)), &[]).await?;
        Ok(versions.into_iter().filter(|v| v.loaders.iter().any(|l| l == "fabric" || l == "forge" || l == "neoforge" || l == "minecraft")).collect())
    }

    /// `modpackVersion` do mrpack.js: a primeira release de `modpack_versions`, senão a primeira.
    pub async fn modpack_version(&self, project_id: &str) -> Result<Option<Version>, ContentError> {
        let ok = self.modpack_versions(project_id).await?;
        Ok(ok.iter().find(|v| v.version_type == "release").or(ok.first()).cloned())
    }

    /// Uma versão pelo id.
    pub async fn version(&self, id: &str) -> Result<Version, ContentError> {
        self.get(&format!("version/{}", encode_component(id)), &[]).await
    }

    /// A primeira `release` compatível, senão a primeira da lista. Mod no vanilla não tem.
    pub async fn compatible_version(&self, project_id: &str, kind: &str, target: &Target) -> Result<Option<Version>, ContentError> {
        if kind == "mod" && target.loader.is_none() {
            return Ok(None);
        }
        let versions: Vec<Version> = self
            .get(
                &format!("project/{}/version", encode_component(project_id)),
                &[
                    ("loaders", serde_json::to_string(&loaders_for(kind, target)).expect("loaders")),
                    ("game_versions", serde_json::to_string(&[&target.game_version]).expect("versões")),
                ],
            )
            .await?;
        Ok(versions.iter().find(|v| v.version_type == "release").or(versions.first()).cloned())
    }

    /// Caminho → versão mais nova, só dos que têm uma. Um POST por tipo; mods ficam de fora no vanilla.
    pub async fn check_updates(&self, files: &[(PathBuf, Kind)], target: &Target) -> Result<HashMap<PathBuf, Version>, ContentError> {
        let mut out = HashMap::new();
        for kind in Kind::ALL {
            if kind == Kind::Mod && target.loader.is_none() {
                continue;
            }
            let groups = self.group_by_hash(files.iter().filter(|(_, k)| *k == kind).map(|(p, _)| p.as_path()))?;
            if groups.is_empty() {
                continue;
            }
            let latest = self
                .post(
                    "version_files/update",
                    &json!({
                        "hashes": groups.iter().map(|(h, _)| h).collect::<Vec<_>>(),
                        "algorithm": "sha1",
                        "loaders": loaders_for(kind_name(kind), target),
                        "game_versions": [target.game_version]
                    }),
                )
                .await?;
            for (h, v) in latest.as_object().into_iter().flatten() {
                let Ok(v) = serde_json::from_value::<Version>(v.clone()) else { continue };
                if v.files.iter().any(|f| f.hashes.get("sha1") == Some(h)) {
                    continue;
                }
                for (_, paths) in groups.iter().filter(|(k, _)| k == h) {
                    for p in paths {
                        out.insert(p.clone(), v.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Baixa para `<dest>.part` conferindo o hash enquanto chega e só então troca pelo final (sobrescrevendo).
    /// Qualquer falha apaga o `.part`; hash diferente vira `HashMismatch`.
    pub async fn download_checked(&self, url: &str, dest: &Path, algo: Algo, expected: &str, label: &str) -> Result<(), ContentError> {
        let tmp = crate::download::engine::part_path(dest);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(|e| ContentError::io(&e, dir))?;
        }
        let hex = match self.stream_to(url, &tmp, algo).await {
            Ok(h) => h,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        if !same(&hex, expected) {
            let _ = std::fs::remove_file(&tmp);
            return Err(ContentError::new(Code::HashMismatch, format!("Hash mismatch for {label}")));
        }
        std::fs::rename(&tmp, dest).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            ContentError::io(&e, dest)
        })
    }

    async fn stream_to(&self, url: &str, tmp: &Path, algo: Algo) -> Result<String, ContentError> {
        let mut res = self.files.get(url).send().await.map_err(|e| unavailable(e.to_string()))?;
        if !res.status().is_success() {
            return Err(unavailable(format!("HTTP {} for {url}", res.status().as_u16())));
        }
        let mut file = std::fs::File::create(tmp).map_err(|e| ContentError::io(&e, tmp))?;
        let mut h = Hasher::new(algo);
        while let Some(chunk) = res.chunk().await.map_err(|e| unavailable(e.to_string()))? {
            h.update(&chunk);
            file.write_all(&chunk).map_err(|e| ContentError::io(&e, tmp))?;
        }
        file.flush().map_err(|e| ContentError::io(&e, tmp))?;
        Ok(h.hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use crate::download::hash::hex_of;
    use crate::profile_content::Kind;
    use serde_json::json;
    use std::fs;

    pub(crate) fn target() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    pub(crate) fn vanilla() -> Target {
        Target { game_version: "1.20.1".into(), loader: None }
    }

    pub(crate) fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn search<'a>(query: &'a str, kind: Kind, categories: &'a [String], sort: &'a str) -> Search<'a> {
        Search { query, kind, categories, sort, offset: 0 }
    }

    fn facets(fake: &fake::Fake) -> Value {
        serde_json::from_str(&fake.requests().last().unwrap().param("facets").unwrap()).unwrap()
    }

    #[tokio::test]
    async fn mod_search_sends_version_loader_and_client_side_and_filters_blocked_and_pack() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let cats = vec!["utility".to_string()];
        let res = m.search(&search("", Kind::Mod, &cats, "relevance"), &target(), &set(&["sodium"]), &set(&["CCCCCCCC"])).await.unwrap();
        let titles: Vec<&str> = res.hits.iter().map(|h| h["title"].as_str().unwrap()).collect();
        assert!(!titles.contains(&"Sodium") && !titles.contains(&"Mapa") && titles.contains(&"Iris"));
        assert_eq!(facets(&fake), json!([["project_type:mod"], ["versions:1.20.1"], ["categories:forge"], ["client_side:required", "client_side:optional"], ["categories:utility"]]));
        let last = fake.requests().last().unwrap().clone();
        assert_eq!(last.param("index").as_deref(), Some("downloads"));
        assert_eq!(last.headers["user-agent"], "OblyviumRP/OblyviumLauncher/test");
    }

    #[tokio::test]
    async fn shader_and_resource_pack_searches_use_their_loaders() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        m.search(&search("", Kind::Shader, &[], "newest"), &target(), &set(&[]), &set(&[])).await.unwrap();
        assert_eq!(facets(&fake), json!([["project_type:shader"], ["versions:1.20.1"], ["categories:iris", "categories:optifine"]]));
        assert_eq!(fake.requests().last().unwrap().param("index").as_deref(), Some("newest"));
        m.search(&search("", Kind::ResourcePack, &[], "relevance"), &target(), &set(&[]), &set(&[])).await.unwrap();
        assert_eq!(facets(&fake), json!([["project_type:resourcepack"], ["versions:1.20.1"]]));
    }

    #[tokio::test]
    async fn vanilla_never_asks_for_mods() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let res = m.search(&search("", Kind::Mod, &[], "relevance"), &vanilla(), &set(&[]), &set(&[])).await.unwrap();
        assert!(res.hits.is_empty());
        assert_eq!((res.total, res.offset), (0, 0));
        assert!(m.compatible_version("AAAAAAAA", "mod", &vanilla()).await.unwrap().is_none());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn categories_only_take_the_categories_header_of_the_type() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        assert_eq!(m.categories("mod").await.unwrap(), ["optimization", "utility"]);
        assert_eq!(m.categories("resourcepack").await.unwrap(), ["decoration"]);
        assert_eq!(fake.requests().len(), 1, "categorias numa chamada só por sessão");
    }

    #[tokio::test]
    async fn rate_limit_becomes_rate_limited_after_one_retry() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let err = m.search(&search("limite", Kind::Mod, &[], "relevance"), &target(), &set(&[]), &set(&[])).await.unwrap_err();
        assert_eq!(err.code, Code::RateLimited);
        assert_eq!(fake.requests().len(), 2);
    }

    #[test]
    fn server_target_and_blocklist() {
        let d = Distribution::parse(json!({ "servers": [{
            "id": "rp", "minecraftVersion": "1.20.1",
            "modrinth": { "blocked": ["Sodium", "AANobbMI"] },
            "curseforge": { "blocked": [123, "Cf-Slug"] },
            "modules": [{ "id": "net.minecraftforge:forge:1", "type": "ForgeHosted" }]
        }, { "id": "vanilla", "minecraftVersion": "26.3", "modules": [] }] }))
        .unwrap();
        let rp = d.server("rp").unwrap();
        assert_eq!(server_target(rp), target());
        assert_eq!(server_target(d.server("vanilla").unwrap()).loader, None);
        let list = blocklist(rp);
        assert_eq!(list, set(&["sodium", "aanobbmi", "cf:123", "cf-slug"]));
        assert!(is_blocked(&list, Some("AAAAAAAA"), Some("sodium")));
        assert!(is_blocked(&list, Some("AANOBBMI"), None));
        assert!(!is_blocked(&list, Some("BBBBBBBB"), Some("iris")));
    }

    #[test]
    fn safe_file_name_vectors() {
        for ok in ["sodium-1.0.jar", "controller.jar", "nullable.jar", "A.JAR"] {
            assert_eq!(safe_file_name(Some(ok), Kind::Mod).unwrap(), ok);
        }
        assert_eq!(safe_file_name(Some("pacote-1.0.zip"), Kind::ResourcePack).unwrap(), "pacote-1.0.zip");
        for bad in ["..", ".", "", "a/../b.jar", "x.jar:ads", "a\\b.jar", "a/b.jar", "sodium-1.0.zip", ".jar", "a\u{1}.jar",
            "con.jar", "CON.zip", "prn.jar", "aux.zip", "nul.jar", "com1.jar", "COM9.zip", "lpt1.jar", "lpt9.zip", "nul"]
        {
            assert_eq!(safe_file_name(Some(bad), Kind::Mod).unwrap_err().code, Code::BadFilename, "{bad}");
        }
        assert_eq!(safe_file_name(None, Kind::Mod).unwrap_err().code, Code::BadFilename);
    }

    #[tokio::test]
    async fn identify_files_maps_every_copy_with_the_same_hash() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (dir.path().join("a.jar"), dir.path().join("b.jar"), dir.path().join("c.jar"));
        fs::write(&a, "sodium 1.0").unwrap();
        fs::write(&b, "sodium 1.0").unwrap();
        fs::write(&c, "feito em casa").unwrap();
        let ids = m.identify_files(&[a.clone(), b.clone(), c.clone()]).await.unwrap();
        assert_eq!(ids[&a].project_id, "AAAAAAAA");
        assert_eq!(ids[&b].project_id, "AAAAAAAA");
        assert!(!ids.contains_key(&c));
        let body: Value = serde_json::from_str(&fake.requests()[0].body).unwrap();
        assert_eq!(body["algorithm"], "sha1");
        assert_eq!(body["hashes"].as_array().unwrap().len(), 2);
        m.identify_files(&[a]).await.unwrap();
        assert_eq!(fake.requests().len(), 1, "o hash conhecido fica 10 minutos no cache");
    }

    #[tokio::test]
    async fn check_updates_covers_every_duplicate_and_skips_mods_on_vanilla() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.jar.disabled"), dir.path().join("b.jar.disabled"));
        fs::write(&a, "iris 1.0").unwrap();
        fs::write(&b, "iris 1.0").unwrap();
        let files = [(a.clone(), Kind::Mod), (b.clone(), Kind::Mod)];
        let up = m.check_updates(&files, &target()).await.unwrap();
        assert_eq!(up[&a].version_number, "2.0");
        assert_eq!(up[&b].version_number, "2.0");
        let body: Value = serde_json::from_str(&fake.requests()[0].body).unwrap();
        assert_eq!(body["loaders"], json!(["forge"]));
        assert_eq!(body["game_versions"], json!(["1.20.1"]));
        assert!(m.check_updates(&files, &vanilla()).await.unwrap().is_empty());
        assert_eq!(fake.requests().len(), 1);
    }

    #[tokio::test]
    async fn checked_download_writes_only_a_matching_file() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("mods").join("alvo.jar");
        let good = hex_of(Algo::Sha512, b"sodium 1.0");
        m.download_checked(&format!("{}/files/sodium-1.0.jar", fake.base()), &dest, Algo::Sha512, &good.to_uppercase(), "alvo.jar").await.unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "sodium 1.0");
        for (name, code) in [("sodium-1.0.jar", Code::HashMismatch), ("sumiu.jar", Code::Unavailable), ("corte.jar", Code::Unavailable)] {
            fs::write(&dest, "original").unwrap();
            let err = m.download_checked(&format!("{}/files/{name}", fake.base()), &dest, Algo::Sha512, "x", "alvo.jar").await.unwrap_err();
            assert_eq!(err.code, code, "{name}");
            assert_eq!(fs::read_to_string(&dest).unwrap(), "original", "{name}");
            assert!(!crate::download::engine::part_path(&dest).exists(), "{name}");
        }
    }

    #[tokio::test]
    async fn project_projects_and_compatible_version() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let iris = m.project("iris").await.unwrap();
        assert_eq!((iris.id.as_str(), iris.project_type.as_str()), ("BBBBBBBB", "mod"));
        assert_eq!(iris.rest["gallery"][0]["title"], "Tela");
        let v = m.compatible_version("BBBBBBBB", "mod", &target()).await.unwrap().unwrap();
        assert_eq!(v.version_number, "2.0");
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("loaders").as_deref(), Some("[\"forge\"]"));
        assert_eq!(q.param("game_versions").as_deref(), Some("[\"1.20.1\"]"));
        assert_eq!(m.project("nao-existe").await.unwrap_err().code, Code::Unavailable);
        let got = m.projects(&["CCCCCCCC".into(), "AAAAAAAA".into(), "CCCCCCCC".into()]).await.unwrap();
        assert_eq!(got.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(), ["mapa", "sodium", "mapa"]);
    }

    #[tokio::test]
    async fn modpacks_search_without_target_and_pick_a_supported_version() {
        use crate::testserver::{serve_fn, Reply};
        let s = serve_fn(|r| match r.path.as_str() {
            "/search" => Reply::json(200, &json!({ "hits": [{ "project_id": "P1" }], "total_hits": 1, "offset": 20 })),
            "/project/P1/version" => Reply::json(200, &json!([
                { "id": "q", "project_id": "P1", "version_number": "3", "version_type": "release", "loaders": ["quilt"], "game_versions": ["1.20.1"], "files": [] },
                { "id": "b", "project_id": "P1", "version_number": "2", "version_type": "beta", "loaders": ["fabric"], "game_versions": ["1.20.1"], "files": [] },
                { "id": "r", "project_id": "P1", "version_number": "1", "version_type": "release", "loaders": ["forge"], "game_versions": ["1.19.2"], "files": [] }
            ])),
            "/project/P2/version" => Reply::json(200, &json!([
                { "id": "x", "project_id": "P2", "version_number": "1", "version_type": "beta", "loaders": ["minecraft"], "files": [] }
            ])),
            _ => Reply::json(200, &json!([])),
        });
        let m = Modrinth::with_api("test", &s.base).unwrap();
        let page = m.search_modpacks("", &["adventure".to_string()], "relevance", 20).await.unwrap();
        assert_eq!((page.hits.len(), page.total, page.offset), (1, 1, 20));
        let req = s.requests().into_iter().find(|r| r.path == "/search").unwrap();
        assert_eq!(req.param("index").as_deref(), Some("downloads"));
        assert_eq!(req.param("limit").as_deref(), Some("20"));
        let facets: Value = serde_json::from_str(&req.param("facets").unwrap()).unwrap();
        assert_eq!(facets, json!([["project_type:modpack"], ["categories:fabric", "categories:forge"], ["categories:adventure"]]));

        let v = m.modpack_version("P1").await.unwrap().unwrap();
        assert_eq!((v.id.as_str(), v.loaders.as_slice(), v.game_versions.as_slice()), ("r", ["forge".to_string()].as_slice(), ["1.19.2".to_string()].as_slice()));
        assert_eq!(m.modpack_version("P2").await.unwrap().unwrap().id, "x", "sem release, a primeira aceita");
        assert!(m.modpack_version("P3").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn modpack_versions_keeps_api_order_and_drops_quilt() {
        use crate::testserver::{serve_fn, Reply};
        let s = serve_fn(|r| match r.path.as_str() {
            "/project/P1/version" => Reply::json(200, &json!([
                { "id": "b", "project_id": "P1", "version_number": "3", "version_type": "beta", "loaders": ["fabric"], "files": [] },
                { "id": "q", "project_id": "P1", "version_number": "2", "version_type": "release", "loaders": ["quilt"], "files": [] },
                { "id": "r", "project_id": "P1", "version_number": "1", "version_type": "release", "loaders": ["forge"], "files": [] }
            ])),
            "/version/b" => Reply::json(200, &json!({ "id": "b", "project_id": "P1", "version_number": "3", "files": [] })),
            _ => Reply::json(404, &json!({})),
        });
        let m = Modrinth::with_api("test", &s.base).unwrap();
        let ids: Vec<String> = m.modpack_versions("P1").await.unwrap().into_iter().map(|v| v.id).collect();
        assert_eq!(ids, ["b", "r"]);
        assert_eq!(m.modpack_version("P1").await.unwrap().unwrap().id, "r");
        assert_eq!(m.version("b").await.unwrap().version_number, "3");
    }
}
