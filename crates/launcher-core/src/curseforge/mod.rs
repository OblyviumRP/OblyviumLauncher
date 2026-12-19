//! CurseForge (`curseforge.js`) pelo site da Oblyvium, que guarda a chave. Ids do launcher: `cf:<número>`.

#[cfg(test)]
pub(crate) mod fake;
pub mod install;
pub mod modpack;

use crate::download::hash::Algo;
use crate::modrinth::{request_json, Search, SearchPage, Target, PAGE_SIZE};
use crate::profile_content::{Code, ContentError, Kind, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub const API: &str = "https://api.oblyvium.com.br/api/launcher/curseforge";
const MAX_RESULTS: u64 = 10_000;
const PREFIX: &str = "cf:";
const MATCH_TTL: Duration = Duration::from_secs(10 * 60);
const REQUIRED_DEPENDENCY: u64 = 3;
pub(crate) const RELEASE: u64 = 1;

fn class_of(kind: Kind) -> u64 {
    match kind {
        Kind::Mod => 6,
        Kind::ResourcePack => 12,
        Kind::Shader => 6552,
    }
}

pub fn kind_of(project: &Value) -> Option<Kind> {
    Kind::ALL.into_iter().find(|k| project["classId"].as_u64() == Some(class_of(*k)))
}

fn loader_type(loader: &str) -> Option<u64> {
    match loader {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

fn loader_name(loader: &str) -> Option<&'static str> {
    match loader {
        "forge" => Some("Forge"),
        "fabric" => Some("Fabric"),
        "quilt" => Some("Quilt"),
        "neoforge" => Some("NeoForge"),
        _ => None,
    }
}

fn sort_field(sort: &str) -> u64 {
    match sort {
        "downloads" => 6,
        "updated" => 3,
        "newest" => 11,
        _ => 2,
    }
}

fn err(code: Code, detail: impl Into<String>) -> ContentError {
    ContentError::curseforge(code, detail)
}

pub fn is_id(id: &str) -> bool {
    id.starts_with(PREFIX)
}

pub fn to_id(mod_id: u64) -> String {
    format!("{PREFIX}{mod_id}")
}

/// `cf:` e de 1 a 10 dígitos; o resto é `NotFound` (nada de `..` chega na URL).
pub fn mod_id_of(id: &str) -> Result<u64, ContentError> {
    id.strip_prefix(PREFIX)
        .filter(|d| (1..=10).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|d| d.parse().ok())
        .ok_or_else(|| err(Code::NotFound, format!("Invalid CurseForge id: {id}")))
}

fn slug_of(project: &Value) -> String {
    project["slug"].as_str().unwrap_or_default().to_lowercase()
}

fn cf_id_of(project: &Value) -> String {
    to_id(project["id"].as_u64().unwrap_or_default())
}

/// Proibido pela staff: `cf:<id>` ou o slug na lista.
pub fn is_blocked(list: &HashSet<String>, project: &Value) -> bool {
    list.contains(&cf_id_of(project)) || list.contains(&slug_of(project))
}

/// Já no pack ou no perfil: `cf:<id>` ou `slug:<slug>`.
pub fn is_known(set: &HashSet<String>, project: &Value) -> bool {
    set.contains(&cf_id_of(project)) || set.contains(&format!("slug:{}", slug_of(project)))
}

/// MurmurHash2 com semente 1 sobre os bytes que não são espaço, tab, CR ou LF: a impressão do CurseForge.
pub fn fingerprint(buf: &[u8]) -> u32 {
    const M: u32 = 0x5bd1e995;
    let kept = || buf.iter().copied().filter(|b| !matches!(b, 9 | 10 | 13 | 32));
    let mut h: u32 = 1 ^ kept().count() as u32;
    let (mut k, mut shift) = (0u32, 0);
    for x in kept() {
        k |= u32::from(x) << shift;
        shift += 8;
        if shift == 32 {
            k = k.wrapping_mul(M);
            k ^= k >> 24;
            k = k.wrapping_mul(M);
            h = h.wrapping_mul(M) ^ k;
            k = 0;
            shift = 0;
        }
    }
    if shift > 0 {
        h ^= k;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CfHash {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub algo: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CfDependency {
    pub mod_id: u64,
    #[serde(default)]
    pub relation_type: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CfFile {
    pub id: u64,
    pub mod_id: u64,
    /// `None` quando não vem texto (vira `BadFilename` no `safe_file_name`).
    #[serde(deserialize_with = "string_or_none")]
    pub file_name: Option<String>,
    pub display_name: String,
    pub is_available: bool,
    pub release_type: u64,
    pub file_date: String,
    pub game_versions: Vec<String>,
    pub hashes: Vec<CfHash>,
    pub file_fingerprint: u64,
    pub file_length: u64,
    pub dependencies: Vec<CfDependency>,
    #[serde(deserialize_with = "string_or_none")]
    pub download_url: Option<String>,
}

fn string_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?.as_str().map(str::to_string))
}

impl CfFile {
    fn fits(&self, kind: Kind, target: &Target) -> bool {
        if !self.is_available || !self.game_versions.contains(&target.game_version) {
            return false;
        }
        kind != Kind::Mod || target.loader.as_deref().and_then(loader_name).is_some_and(|n| self.game_versions.iter().any(|v| v == n))
    }

    fn time(&self) -> Option<i64> {
        chrono::DateTime::parse_from_rfc3339(&self.file_date).ok().map(|d| d.timestamp_millis())
    }
}

/// O hash anunciado: sha1, senão md5. Sem nenhum, `HashMismatch` (a 5.x não baixa sem conferir).
pub fn expected_hash(file: &CfFile) -> Result<(Algo, String), ContentError> {
    let find = |algo| file.hashes.iter().find(|h| h.algo == algo).map(|h| h.value.clone()).filter(|v| !v.is_empty());
    if let Some(v) = find(1) {
        return Ok((Algo::Sha1, v));
    }
    if let Some(v) = find(2) {
        return Ok((Algo::Md5, v));
    }
    Err(err(Code::HashMismatch, format!("No hash announced for {}", file.file_name.as_deref().unwrap_or("?"))))
}

/// Um arquivo reconhecido pela impressão.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub project: Value,
    pub file: CfFile,
}

#[derive(Default)]
struct Caches {
    prints: HashMap<(PathBuf, u64, Option<SystemTime>), u32>,
    matches: HashMap<u32, (Instant, Option<Match>)>,
    categories: HashMap<u64, Vec<Value>>,
}

pub struct CurseForge {
    api: String,
    http: reqwest::Client,
    /// Só nos testes: a origem do servidor falso, aceita como link de download (`OBLYVIUM_CURSEFORGE_DOWNLOAD_ORIGIN`).
    test_origin: Option<String>,
    cache: Mutex<Caches>,
}

impl CurseForge {
    pub fn new(version: &str) -> Result<Self, String> {
        Self::with_api(version, API, None)
    }

    pub fn with_api(version: &str, api: &str, test_origin: Option<&str>) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
            .timeout(Duration::from_secs(15))
            .redirect(crate::download::redirects())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(CurseForge { api: api.trim_end_matches('/').to_string(), http, test_origin: test_origin.map(str::to_string), cache: Mutex::new(Caches::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn get_raw(&self, path: &str, query: &[(&str, String)]) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        request_json(|| self.http.get(&url).query(query), true, Source::CurseForge).await
    }

    /// O `data` da resposta.
    async fn get_data(&self, path: &str, query: &[(&str, String)]) -> Result<Value, ContentError> {
        let mut v = self.get_raw(path, query).await?;
        Ok(v["data"].take())
    }

    async fn post_data(&self, path: &str, body: &Value) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        let mut v = request_json(|| self.http.post(&url).json(body), false, Source::CurseForge).await?;
        Ok(v["data"].take())
    }

    fn array(v: Value, what: &str) -> Result<Vec<Value>, ContentError> {
        match v {
            Value::Array(a) => Ok(a),
            _ => Err(err(Code::Unavailable, format!("{what}: expected a list"))),
        }
    }

    /// Os mods pedidos, de 500 em 500 (sem repetidos).
    pub async fn mods(&self, mod_ids: &[u64]) -> Result<Vec<Value>, ContentError> {
        let mut seen = HashSet::new();
        let ids: Vec<u64> = mod_ids.iter().copied().filter(|i| seen.insert(*i)).collect();
        let mut out = Vec::new();
        for chunk in ids.chunks(500) {
            out.extend(Self::array(self.post_data("v1/mods", &json!({ "modIds": chunk })).await?, "v1/mods")?);
        }
        Ok(out)
    }

    // shortcut: lê o arquivo inteiro dentro do async (arquivos de mod são pequenos); mover para spawn_blocking se pesar.
    fn print_of(&self, file: &Path) -> Result<u32, ContentError> {
        let meta = std::fs::metadata(file).map_err(|e| ContentError::io(&e, file).with_source(Source::CurseForge))?;
        let key = (file.to_path_buf(), meta.len(), meta.modified().ok());
        if let Some(p) = self.lock().prints.get(&key) {
            return Ok(*p);
        }
        let p = fingerprint(&std::fs::read(file).map_err(|e| ContentError::io(&e, file).with_source(Source::CurseForge))?);
        self.lock().prints.insert(key, p);
        Ok(p)
    }

    /// Caminho → mod e arquivo do CurseForge, só dos reconhecidos; cópias iguais entram todas.
    pub async fn identify_files(&self, files: &[PathBuf]) -> Result<HashMap<PathBuf, Match>, ContentError> {
        let mut groups: Vec<(u32, Vec<PathBuf>)> = Vec::new();
        for f in files {
            let p = self.print_of(f)?;
            match groups.iter_mut().find(|(k, _)| *k == p) {
                Some((_, v)) => v.push(f.clone()),
                None => groups.push((p, vec![f.clone()])),
            }
        }
        let now = Instant::now();
        let missing: Vec<u32> = {
            let c = self.lock();
            groups.iter().map(|(p, _)| *p).filter(|p| c.matches.get(p).is_none_or(|(until, _)| *until <= now)).collect()
        };
        if !missing.is_empty() {
            let mut exact = Vec::new();
            for chunk in missing.chunks(1000) {
                let mut res = self.post_data("v1/fingerprints/432", &json!({ "fingerprints": chunk })).await?;
                exact.extend(Self::array(res["exactMatches"].take(), "exactMatches").unwrap_or_default());
            }
            let ids: Vec<u64> = exact.iter().filter_map(|m| m["id"].as_u64()).collect();
            let projects: HashMap<u64, Value> = self.mods(&ids).await?.into_iter().filter_map(|m| Some((m["id"].as_u64()?, m))).collect();
            let mut c = self.lock();
            for p in &missing {
                c.matches.insert(*p, (now + MATCH_TTL, None));
            }
            for m in exact {
                let (Some(project), Ok(file)) = (m["id"].as_u64().and_then(|i| projects.get(&i)), serde_json::from_value::<CfFile>(m["file"].clone())) else {
                    continue;
                };
                let print = u32::try_from(file.file_fingerprint).unwrap_or_default();
                c.matches.insert(print, (now + MATCH_TTL, Some(Match { project: project.clone(), file })));
            }
        }
        let c = self.lock();
        let mut out = HashMap::new();
        for (p, paths) in groups {
            if let Some((_, Some(m))) = c.matches.get(&p) {
                for path in paths {
                    out.insert(path, m.clone());
                }
            }
        }
        Ok(out)
    }

    /// `cf:<id>` de cada arquivo reconhecido, na ordem dos arquivos.
    pub async fn project_ids(&self, files: &[PathBuf]) -> Result<Vec<String>, ContentError> {
        let found = self.identify_files(files).await?;
        Ok(files.iter().filter_map(|f| found.get(f)).map(|m| cf_id_of(&m.project)).collect())
    }

    /// Categorias de primeiro nível do tipo. Uma chamada por tipo; falha não fica guardada.
    async fn categories_of(&self, kind: Kind) -> Result<Vec<Value>, ContentError> {
        let class = class_of(kind);
        if let Some(c) = self.lock().categories.get(&class) {
            return Ok(c.clone());
        }
        let all = Self::array(self.get_data("v1/categories", &[("classId", class.to_string())]).await?, "v1/categories")?;
        let top: Vec<Value> = all.into_iter().filter(|c| c["parentCategoryId"].as_u64() == Some(class)).collect();
        self.lock().categories.insert(class, top.clone());
        Ok(top)
    }

    /// Nomes em ordem.
    // shortcut: ordena sem diferenciar maiúsculas, perto do `localeCompare`; acentos podem ordenar diferente.
    pub async fn categories(&self, kind: Kind) -> Result<Vec<String>, ContentError> {
        let mut names: Vec<String> = self.categories_of(kind).await?.iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect();
        names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
        Ok(names)
    }

    /// Como a busca da Modrinth: mod sem loader não busca; o CurseForge não passa de 10.000 resultados.
    pub async fn search(&self, o: &Search<'_>, target: &Target, blocked: &HashSet<String>, pack: &HashSet<String>) -> Result<SearchPage, ContentError> {
        let empty = SearchPage { hits: Vec::new(), total: 0, offset: o.offset };
        if (o.kind == Kind::Mod && target.loader.is_none()) || o.offset + PAGE_SIZE > MAX_RESULTS {
            return Ok(empty);
        }
        let mut q: Vec<(&str, String)> = vec![
            ("classId", class_of(o.kind).to_string()),
            ("gameVersion", target.game_version.clone()),
            ("sortField", sort_field(o.sort).to_string()),
            ("sortOrder", "desc".into()),
            ("index", o.offset.to_string()),
            ("pageSize", PAGE_SIZE.to_string()),
        ];
        if !o.query.is_empty() {
            q.push(("searchFilter", o.query.to_string()));
        }
        if let Some(t) = target.loader.as_deref().and_then(loader_type).filter(|_| o.kind == Kind::Mod) {
            q.push(("modLoaderType", t.to_string()));
        }
        if !o.categories.is_empty() {
            let all = self.categories_of(o.kind).await?;
            let ids: Vec<u64> = o
                .categories
                .iter()
                .filter_map(|name| all.iter().find(|c| c["name"] == name.as_str()).and_then(|c| c["id"].as_u64()))
                .take(10)
                .collect();
            if !ids.is_empty() {
                q.push(("categoryIds", serde_json::to_string(&ids).expect("ids")));
            }
        }
        let res = self.get_raw("v1/mods/search", &q).await?;
        let hits = res["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| !is_blocked(blocked, m) && !is_known(pack, m))
            .collect();
        Ok(SearchPage { hits, total: res["pagination"]["totalCount"].as_u64().unwrap_or(0).min(MAX_RESULTS), offset: o.offset })
    }

    pub async fn project(&self, id: &str) -> Result<Value, ContentError> {
        let id = mod_id_of(id)?;
        self.get_data(&format!("v1/mods/{id}"), &[]).await
    }

    /// O HTML da descrição.
    pub async fn description(&self, id: &str) -> Result<String, ContentError> {
        let id = mod_id_of(id)?;
        Ok(self.get_data(&format!("v1/mods/{id}/description"), &[]).await?.as_str().unwrap_or_default().to_string())
    }

    /// O arquivo para o servidor: disponível, da versão do jogo e (mod) do loader; release antes, depois o mais novo.
    pub async fn compatible_file(&self, id: &str, kind: Kind, target: &Target) -> Result<Option<CfFile>, ContentError> {
        if kind == Kind::Mod && target.loader.is_none() {
            return Ok(None);
        }
        let id = mod_id_of(id)?;
        let mut q = vec![("gameVersion", target.game_version.clone()), ("pageSize", "50".to_string())];
        if let Some(t) = target.loader.as_deref().and_then(loader_type).filter(|_| kind == Kind::Mod) {
            q.push(("modLoaderType", t.to_string()));
        }
        let list = Self::array(self.get_data(&format!("v1/mods/{id}/files"), &q).await?, "files")?;
        let mut files: Vec<CfFile> = list.into_iter().filter_map(|f| serde_json::from_value(f).ok()).filter(|f: &CfFile| f.fits(kind, target)).collect();
        // Data que não se lê empata, como o NaN do `Date.parse` na 5.x.
        files.sort_by(|a, b| {
            (a.release_type != RELEASE).cmp(&(b.release_type != RELEASE)).then_with(|| match (a.time(), b.time()) {
                (Some(x), Some(y)) => y.cmp(&x),
                _ => std::cmp::Ordering::Equal,
            })
        });
        Ok(files.into_iter().next())
    }

    /// O link de download, só se for `https` em `*.forgecdn.net` (ou a origem do servidor falso nos testes).
    /// Sem link, o autor não libera para launchers: `NoDownload` com a página do projeto.
    pub fn checked_url(&self, file: &CfFile, project: &Value) -> Result<String, ContentError> {
        let no_download = |detail: String| {
            err(
                Code::NoDownload {
                    title: project["name"].as_str().unwrap_or_default().to_string(),
                    url: project["links"]["websiteUrl"].as_str().map(str::to_string),
                },
                detail,
            )
        };
        let name = project["name"].as_str().unwrap_or_default();
        let url = file
            .download_url
            .as_deref()
            .and_then(|u| url::Url::parse(u).ok())
            .ok_or_else(|| no_download(format!("{name} only downloads from CurseForge")))?;
        let test = self.test_origin.as_deref().is_some_and(|o| url.origin().ascii_serialization() == o);
        let host = url.host_str().unwrap_or_default();
        let forgecdn = host == "forgecdn.net" || host.ends_with(".forgecdn.net");
        if !test && (url.scheme() != "https" || !forgecdn) {
            return Err(no_download(format!("Unexpected download host for {name}")));
        }
        Ok(url.to_string())
    }
}

/// Dependências obrigatórias de um arquivo.
pub fn required_dependencies(file: &CfFile) -> impl Iterator<Item = u64> + '_ {
    file.dependencies.iter().filter(|d| d.relation_type == REQUIRED_DEPENDENCY).map(|d| d.mod_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modrinth::Search;
    use std::fs;

    pub(crate) fn target() -> Target {
        Target { game_version: "26.3".into(), loader: Some("fabric".into()) }
    }

    pub(crate) fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    pub(crate) fn client(fake: &fake::Fake) -> CurseForge {
        CurseForge::with_api("test", &fake.api(), Some(fake.base())).unwrap()
    }

    #[test]
    fn fingerprint_skips_whitespace_like_curseforge() {
        assert_eq!(fingerprint(b"a b\r\n\tc"), fingerprint(b"abc"));
        assert_ne!(fingerprint(b"abc"), fingerprint(b"abd"));
        // Vetores da função da 5.x (Node).
        assert_eq!(fingerprint(b""), 1540447798);
        assert_eq!(fingerprint(b"lib cf 1.0"), 3595935923);
        assert_eq!(fingerprint(&[0xff, 0xfe, 0x80, 0x81, 0x41, 0x20, 0xc3]), 2656545934);
    }

    #[test]
    fn ids_and_blocklist() {
        assert!(is_id("cf:12") && !is_id("AAAAAAAA"));
        assert_eq!(to_id(12), "cf:12");
        assert_eq!(mod_id_of("cf:4294967296").unwrap(), 4294967296);
        for bad in ["cf:../x", "cf:", "cf:12345678901", "12", "cf:1a"] {
            let err = mod_id_of(bad).unwrap_err();
            assert_eq!((err.code, err.source), (Code::NotFound, Source::CurseForge), "{bad}");
        }
        let m = json!({ "id": 102, "slug": "CF-Fechado", "classId": 6 });
        assert!(is_blocked(&set(&["cf:102"]), &m));
        assert!(is_blocked(&set(&["cf-fechado"]), &m));
        assert!(is_known(&set(&["slug:cf-fechado"]), &m));
        assert!(!is_known(&set(&["cf-fechado"]), &m));
        assert_eq!(kind_of(&m), Some(Kind::Mod));
        assert_eq!(kind_of(&json!({ "classId": 12 })), Some(Kind::ResourcePack));
        assert_eq!(kind_of(&json!({ "classId": 6552 })), Some(Kind::Shader));
        assert_eq!(kind_of(&json!({ "classId": 17 })), None);
    }

    #[tokio::test]
    async fn search_sends_class_version_and_loader_and_drops_blocked_and_pack() {
        let fake = fake::start();
        let cf = client(&fake);
        let res = cf
            .search(&Search { query: "mapa", kind: Kind::Mod, categories: &[], sort: "downloads", offset: 0 }, &target(), &set(&["cf:102"]), &set(&["slug:sodium"]))
            .await
            .unwrap();
        assert_eq!(res.hits.iter().map(|h| h["slug"].as_str().unwrap()).collect::<Vec<_>>(), ["cf-mapa", "cf-lib", "cf-velho"]);
        assert_eq!(res.total, 5);
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("classId").as_deref(), Some("6"));
        assert_eq!(q.param("gameVersion").as_deref(), Some("26.3"));
        assert_eq!(q.param("modLoaderType").as_deref(), Some("4"));
        assert_eq!(q.param("sortField").as_deref(), Some("6"));
        assert_eq!(q.param("sortOrder").as_deref(), Some("desc"));
        assert_eq!(q.param("searchFilter").as_deref(), Some("mapa"));
    }

    #[tokio::test]
    async fn categories_are_top_level_and_become_category_ids() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.categories(Kind::Mod).await.unwrap(), ["Map and Information", "Performance"]);
        let cats = vec!["Performance".to_string(), "Inexistente".to_string()];
        cf.search(&Search { query: "", kind: Kind::Mod, categories: &cats, sort: "relevance", offset: 0 }, &target(), &set(&[]), &set(&[])).await.unwrap();
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("categoryIds").as_deref(), Some("[6814]"));
        assert_eq!(q.param("searchFilter"), None);
        assert_eq!(fake.requests().iter().filter(|r| r.path == "/api/v1/categories").count(), 1);
    }

    #[tokio::test]
    async fn no_request_without_loader_or_past_ten_thousand() {
        let fake = fake::start();
        let cf = client(&fake);
        let vanilla = Target { game_version: "26.3".into(), loader: None };
        let s = |offset| Search { query: "", kind: Kind::Mod, categories: &[], sort: "relevance", offset };
        assert!(cf.search(&s(0), &vanilla, &set(&[]), &set(&[])).await.unwrap().hits.is_empty());
        assert!(cf.search(&s(9990), &target(), &set(&[]), &set(&[])).await.unwrap().hits.is_empty());
        assert!(cf.compatible_file("cf:100", Kind::Mod, &vanilla).await.unwrap().is_none());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn project_description_and_invalid_id() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.project("cf:100").await.unwrap()["slug"], "cf-mapa");
        assert_eq!(cf.description("cf:100").await.unwrap(), "<p>Descrição</p>");
        assert_eq!(cf.project("cf:../x").await.unwrap_err().code, Code::NotFound);
        let err = cf.project("cf:999").await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::Unavailable, Source::CurseForge));
        assert!(fake.requests().iter().all(|r| !r.path.contains("..")));
    }

    #[tokio::test]
    async fn compatible_file_prefers_release_then_newest_and_checks_versions() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.compatible_file("cf:101", Kind::Mod, &target()).await.unwrap().unwrap().id, 1010);
        let q = fake.requests().last().unwrap().clone();
        assert_eq!((q.param("gameVersion").as_deref(), q.param("pageSize").as_deref(), q.param("modLoaderType").as_deref()), (Some("26.3"), Some("50"), Some("4")));
        assert!(cf.compatible_file("cf:105", Kind::Mod, &target()).await.unwrap().is_none());
        assert_eq!(cf.compatible_file("cf:104", Kind::ResourcePack, &target()).await.unwrap().unwrap().id, 1040);
        assert_eq!(fake.requests().last().unwrap().param("modLoaderType"), None);
    }

    #[tokio::test]
    async fn identify_files_by_fingerprint() {
        let fake = fake::start();
        let cf = client(&fake);
        let dir = tempfile::tempdir().unwrap();
        let (known, unknown) = (dir.path().join("qualquer-nome.jar"), dir.path().join("desconhecido.jar"));
        fs::write(&known, "lib cf 1.0").unwrap();
        fs::write(&unknown, "nada").unwrap();
        let found = cf.identify_files(&[known.clone(), unknown.clone()]).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[&known].project["slug"], "cf-lib");
        assert_eq!(found[&known].file.id, 1010);
        assert_eq!(cf.project_ids(std::slice::from_ref(&known)).await.unwrap(), ["cf:101"]);
        assert_eq!(fake.requests().iter().filter(|r| r.path == "/api/v1/fingerprints/432").count(), 1, "impressões ficam 10 minutos no cache");
    }

    #[test]
    fn download_link_must_be_https_forgecdn_unless_it_is_the_test_origin() {
        let m = json!({ "name": "Mapa", "links": { "websiteUrl": "https://www.curseforge.com/minecraft/mc-mods/cf-mapa" } });
        let file = |url: Value| serde_json::from_value::<CfFile>(json!({ "id": 1, "fileName": "a.jar", "downloadUrl": url })).unwrap();
        let cf = CurseForge::with_api("test", "http://127.0.0.1:1/api", None).unwrap();
        assert_eq!(cf.checked_url(&file(json!("https://edge.forgecdn.net/files/1/a.jar")), &m).unwrap(), "https://edge.forgecdn.net/files/1/a.jar");
        assert!(cf.checked_url(&file(json!("https://forgecdn.net/a.jar")), &m).is_ok());
        for bad in [json!(null), json!("nada"), json!("http://edge.forgecdn.net/a.jar"), json!("https://forgecdn.net.evil.com/a.jar"), json!("http://127.0.0.1:1/files/a.jar")] {
            let err = cf.checked_url(&file(bad.clone()), &m).unwrap_err();
            assert_eq!(err.code, Code::NoDownload { title: "Mapa".into(), url: Some("https://www.curseforge.com/minecraft/mc-mods/cf-mapa".into()) }, "{bad}");
            assert_eq!(err.source, Source::CurseForge);
        }
        let test = CurseForge::with_api("test", "http://127.0.0.1:1/api", Some("http://127.0.0.1:1")).unwrap();
        assert!(test.checked_url(&file(json!("http://127.0.0.1:1/files/a.jar")), &m).is_ok());
    }

    #[test]
    fn expected_hash_prefers_sha1_then_md5() {
        let file = |hashes: Value| serde_json::from_value::<CfFile>(json!({ "id": 1, "fileName": "a.jar", "hashes": hashes })).unwrap();
        assert_eq!(expected_hash(&file(json!([{ "value": "m", "algo": 2 }, { "value": "s", "algo": 1 }]))).unwrap(), (Algo::Sha1, "s".to_string()));
        assert_eq!(expected_hash(&file(json!([{ "value": "", "algo": 1 }, { "value": "m", "algo": 2 }]))).unwrap(), (Algo::Md5, "m".to_string()));
        let err = expected_hash(&file(json!([]))).unwrap_err();
        assert_eq!((err.code, err.source), (Code::HashMismatch, Source::CurseForge));
    }
}
