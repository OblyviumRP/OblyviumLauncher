//! Versões do Minecraft, Fabric, Forge e NeoForge pela meta da Modrinth: `core/metamodrinth.js` da 5.x.

use super::js_name;
use crate::distro::js_truthy;
use crate::download::{safe_join, write_atomic};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub const META: &str = "https://launcher-meta.modrinth.com";
const PLACEHOLDER: &str = "${modrinth.gameVersion}";
const TTL: Duration = Duration::from_secs(10 * 60);
/// Os status que o `got` tenta de novo.
const RETRY_STATUS: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];

#[derive(Debug, PartialEq)]
pub enum MetaError {
    NoVersion(String),
    NoLoader { loader: String, version: Option<String>, mc: String },
    Unavailable(String),
}

impl fmt::Display for MetaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetaError::NoVersion(mc) => write!(f, "Versão {mc} não existe"),
            MetaError::NoLoader { loader, version, mc } => {
                write!(f, "{loader} {} não existe para {mc}", version.as_deref().unwrap_or("null"))
            }
            MetaError::Unavailable(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for MetaError {}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub release_time: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoaderVersion {
    pub id: String,
    pub stable: bool,
    pub url: String,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub struct Meta {
    client: reqwest::Client,
    base: String,
    cache: Mutex<HashMap<String, (Instant, Value)>>,
}

impl Meta {
    pub fn new() -> Result<Self, String> {
        Self::with_base(META)
    }

    /// `base` muda só nos testes: os endereços `https://launcher-meta.modrinth.com/...` vão para lá.
    pub fn with_base(base: &str) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent("OblyviumRP/OblyviumLauncher")
            .timeout(Duration::from_secs(20))
            .redirect(crate::download::redirects())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Meta { client, base: base.trim_end_matches('/').to_string(), cache: Mutex::new(HashMap::new()) })
    }

    /// Só endereço da meta da Modrinth em https (a 5.x baixava o que o JSON mandasse).
    fn local(&self, remote: &str) -> Result<String, MetaError> {
        remote
            .strip_prefix(META)
            .filter(|rest| rest.starts_with('/'))
            .map(|rest| format!("{}{rest}", self.base))
            .ok_or_else(|| MetaError::Unavailable(format!("Endereço fora da meta da Modrinth: {remote}")))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, (Instant, Value)>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn get_json(&self, remote: &str) -> Result<Value, MetaError> {
        let url = self.local(remote)?;
        if let Some((until, v)) = self.lock().get(&url) {
            if *until > Instant::now() {
                return Ok(v.clone());
            }
        }
        let v = self.fetch(&url).await?;
        self.lock().insert(url, (Instant::now() + TTL, v.clone()));
        Ok(v)
    }

    /// 3 tentativas, como o `retry: 2` do `got`.
    async fn fetch(&self, url: &str) -> Result<Value, MetaError> {
        let mut tries: u32 = 3;
        loop {
            tries -= 1;
            match self.client.get(url).send().await {
                Ok(r) if r.status().is_success() => return r.json().await.map_err(|e| MetaError::Unavailable(e.to_string())),
                Ok(r) if !(tries > 0 && RETRY_STATUS.contains(&r.status().as_u16())) => {
                    return Err(MetaError::Unavailable(format!("HTTP {} em {url}", r.status().as_u16())))
                }
                // O `got` repetia qualquer erro de rede (ECONNRESET, EPIPE, EAI_AGAIN...), não só conexão e tempo.
                Err(e) if !(tries > 0 && !e.is_builder()) => return Err(MetaError::Unavailable(e.to_string())),
                _ => tokio::time::sleep(Duration::from_secs(1 << (2 - tries))).await,
            }
        }
    }

    pub async fn minecraft_manifest(&self) -> Result<Value, MetaError> {
        self.get_json(&format!("{META}/minecraft/v0/manifest.json")).await
    }

    pub async fn loader_manifest(&self, loader: &str) -> Result<Value, MetaError> {
        // Na meta da Modrinth o NeoForge mora em /neo.
        let path = if loader == "neoforge" { "neo" } else { loader };
        self.get_json(&format!("{META}/{path}/v0/manifest.json")).await
    }

    pub async fn game_versions(&self) -> Result<Vec<GameVersion>, MetaError> {
        let m = self.minecraft_manifest().await?;
        Ok(list(&m, "versions")?
            .iter()
            .map(|v| GameVersion { id: s(&v["id"]), kind: s(&v["type"]), release_time: s(&v["releaseTime"]) })
            .collect())
    }

    /// `None` no Minecraft puro (todas valem).
    pub async fn supported_game_versions(&self, loader: &str) -> Result<Option<HashSet<String>>, MetaError> {
        if loader == "vanilla" {
            return Ok(None);
        }
        let m = self.loader_manifest(loader).await?;
        Ok(Some(
            list(&m, "gameVersions")?
                .iter()
                .filter(|g| g["id"] != PLACEHOLDER && (loader == "fabric" || g["loaders"].as_array().is_some_and(|l| !l.is_empty())))
                .map(|g| s(&g["id"]))
                .collect(),
        ))
    }

    pub async fn loader_versions(&self, loader: &str, mc: &str) -> Result<Vec<LoaderVersion>, MetaError> {
        if loader == "vanilla" {
            return Ok(Vec::new());
        }
        let m = self.loader_manifest(loader).await?;
        let want = if loader == "fabric" { PLACEHOLDER } else { mc };
        let gv = list(&m, "gameVersions")?.iter().find(|g| g["id"] == want);
        Ok(gv
            .and_then(|g| g["loaders"].as_array())
            .into_iter()
            .flatten()
            .map(|l| LoaderVersion { id: s(&l["id"]), stable: js_truthy(&l["stable"]), url: s(&l["url"]) })
            .collect())
    }

    pub async fn default_loader_version(&self, loader: &str, mc: &str) -> Result<Option<String>, MetaError> {
        let list = self.loader_versions(loader, mc).await?;
        Ok(list.iter().find(|l| l.stable).or(list.first()).map(|l| l.id.clone()))
    }

    /// JSON da versão pronto para instalar (o carregador por cima). Sem rede, usa a cópia em
    /// `<common>/instancias-meta`; versão ou carregador que não existe nunca cai na cópia.
    pub async fn resolve(&self, common: &Path, mc: &str, loader: &str, loader_version: Option<&str>) -> Result<Value, MetaError> {
        let name = format!("{mc}-{loader}-{}.json", loader_version.unwrap_or("base"));
        // Nome com separador cairia fora da pasta: sem cópia.
        let copy = if name.contains(['/', '\\']) { None } else { safe_join(&common.join("instancias-meta"), &name) };
        match self.resolve_remote(mc, loader, loader_version).await {
            Ok(v) => {
                if let (Some(f), Ok(body)) = (&copy, serde_json::to_vec(&v)) {
                    let _ = write_atomic(f, &body);
                }
                Ok(v)
            }
            Err(e @ (MetaError::NoVersion(_) | MetaError::NoLoader { .. })) => Err(e),
            Err(e) => match copy.and_then(|f| fs::read(f).ok()) {
                Some(b) => serde_json::from_slice(&b).map_err(|x| MetaError::Unavailable(x.to_string())),
                None => Err(e),
            },
        }
    }

    async fn resolve_remote(&self, mc: &str, loader: &str, loader_version: Option<&str>) -> Result<Value, MetaError> {
        let m = self.minecraft_manifest().await?;
        let entry = list(&m, "versions")?.iter().find(|v| v["id"] == mc).ok_or_else(|| MetaError::NoVersion(mc.into()))?;
        let base = self.get_json(entry["url"].as_str().unwrap_or_default()).await?;
        if loader == "vanilla" {
            return Ok(base);
        }
        let lv = match loader_version {
            Some(v) => Some(v.to_string()),
            None => self.default_loader_version(loader, mc).await?,
        };
        let list = self.loader_versions(loader, mc).await?;
        let found = lv
            .as_deref()
            .and_then(|lv| list.iter().find(|l| l.id == lv))
            .ok_or_else(|| MetaError::NoLoader { loader: loader.into(), version: lv.clone(), mc: mc.into() })?;
        let lj = self.get_json(&found.url).await?;
        let raw = serde_json::to_string(&lj).map_err(|e| MetaError::Unavailable(e.to_string()))?.replace(PLACEHOLDER, mc);
        let lj: Value = serde_json::from_str(&raw).map_err(|e| MetaError::Unavailable(e.to_string()))?;
        Ok(merge(&base, &lj))
    }
}

/// `libKey`: `grupo:artefato[:classificador]`.
/// A lista do manifesto. Sem ela o JS da 5.x quebrava com TypeError, que no `resolve` cai na cópia.
fn list<'a>(m: &'a Value, key: &str) -> Result<&'a Vec<Value>, MetaError> {
    m[key].as_array().ok_or_else(|| MetaError::Unavailable(format!("A meta da Modrinth veio sem {key}")))
}

fn lib_key(name: &str) -> String {
    let main = name.split('@').next().unwrap_or("");
    let p: Vec<&str> = main.split(':').collect();
    let a = p.get(1).copied().unwrap_or("undefined");
    match p.get(3).filter(|c| !c.is_empty()) {
        Some(c) => format!("{}:{a}:{c}", p[0]),
        None => format!("{}:{a}", p[0]),
    }
}

fn merge_libraries(first: Vec<Value>, second: Vec<Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    first
        .into_iter()
        .chain(second)
        .filter(|lib| {
            let name = js_name(&lib["name"]);
            let key = if lib.get("include_in_classpath") == Some(&Value::Bool(false)) {
                format!("full:{name}")
            } else {
                format!("{}|{}", lib_key(&name), lib.get("rules").cloned().unwrap_or(Value::Null))
            };
            seen.insert(key)
        })
        .collect()
}

/// `a ?? b` do JS: `None` é o `undefined` (a chave some do JSON).
fn coalesce(a: Option<&Value>, b: Option<&Value>) -> Option<Value> {
    match a {
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => b.cloned(),
    }
}

fn put(out: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            out.insert(key.into(), v);
        }
        None => {
            out.remove(key);
        }
    }
}

fn list_of(v: &Value, key: &str) -> Vec<Value> {
    v.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// `merge` da 5.x: o JSON do carregador por cima do da versão.
pub fn merge(base: &Value, lj: &Value) -> Value {
    let mut out = base.as_object().cloned().unwrap_or_default();
    let (b, l) = (base.get("arguments").filter(|v| js_truthy(v)), lj.get("arguments").filter(|v| js_truthy(v)));
    let args = (b.is_some() || l.is_some()).then(|| {
        let cat = |k: &str| Value::Array(b.into_iter().chain(l).flat_map(|a| list_of(a, k)).collect());
        json!({ "game": cat("game"), "jvm": cat("jvm") })
    });
    put(&mut out, "id", coalesce(lj.get("id"), base.get("id")));
    put(&mut out, "inheritsFrom", base.get("id").cloned());
    put(&mut out, "mainClass", coalesce(lj.get("mainClass"), base.get("mainClass")));
    put(&mut out, "libraries", Some(Value::Array(merge_libraries(list_of(lj, "libraries"), list_of(base, "libraries")))));
    put(&mut out, "arguments", args);
    put(&mut out, "minecraftArguments", coalesce(lj.get("minecraftArguments"), base.get("minecraftArguments")));
    put(&mut out, "data", lj.get("data").cloned());
    put(&mut out, "processors", lj.get("processors").cloned());
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve_fn, Reply, Server};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const PH: &str = "${modrinth.gameVersion}";

    fn url(path: &str) -> String {
        format!("{META}{path}")
    }

    /// Meta falsa: caminho → JSON. Os endereços dentro dos JSON são os da Modrinth; o `Meta` troca pela base.
    fn meta_server(files: Vec<(&str, Value)>) -> Server {
        let map: HashMap<String, Value> = files.into_iter().map(|(p, v)| (p.to_string(), v)).collect();
        serve_fn(move |r| map.get(&r.path).map_or_else(|| Reply::json(404, &json!({})), |v| Reply::json(200, v)))
    }

    fn standard() -> Vec<(&'static str, Value)> {
        vec![
            ("/minecraft/v0/manifest.json", json!({ "versions": [
                { "id": "1.21", "type": "release", "releaseTime": "2024-06-13T08:24:03Z", "url": url("/minecraft/v0/versions/1.21.json") },
                { "id": "24w01a", "type": "snapshot", "releaseTime": "2024-01-03T00:00:00Z", "url": url("/minecraft/v0/versions/24w01a.json") }
            ] })),
            ("/minecraft/v0/versions/1.21.json", json!({
                "id": "1.21", "mainClass": "net.minecraft.client.main.Main", "type": "release",
                "arguments": { "game": ["--username"], "jvm": ["-cp"] },
                "libraries": [
                    { "name": "org.ow2.asm:asm:9.6" },
                    { "name": "com.mojang:a:1", "rules": [{ "action": "allow", "os": { "name": "osx" } }] },
                    { "name": "com.mojang:a:1" }
                ]
            })),
            ("/minecraft/v0/versions/24w01a.json", json!({ "id": "24w01a", "mainClass": "net.minecraft.client.main.Main" })),
            ("/fabric/v0/manifest.json", json!({ "gameVersions": [
                { "id": PH, "stable": true, "loaders": [
                    { "id": "0.16.1", "stable": false, "url": url("/fabric/v0/versions/0.16.1.json") },
                    { "id": "0.16.0", "stable": true, "url": url("/fabric/v0/versions/0.16.0.json") }
                ] },
                { "id": "1.21", "stable": true, "loaders": [] }
            ] })),
            ("/fabric/v0/versions/0.16.0.json", json!({
                "id": format!("fabric-loader-0.16.0-{PH}"), "inheritsFrom": PH, "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
                "arguments": { "game": [], "jvm": [format!("-DFabricMcEmu={PH}")] },
                "libraries": [
                    { "name": "org.ow2.asm:asm:9.7", "url": "https://maven.fabricmc.net/" },
                    { "name": "net.fabricmc:intermediary:1.21", "url": "https://maven.fabricmc.net/" },
                    { "name": "com.mojang:a:2", "rules": [{ "action": "allow", "os": { "name": "osx" } }] },
                    { "name": "x:tool:1", "include_in_classpath": false },
                    { "name": "x:tool:1", "include_in_classpath": false },
                    { "name": "x:tool:2", "include_in_classpath": false }
                ]
            })),
            ("/forge/v0/manifest.json", json!({ "gameVersions": [
                { "id": "1.21", "loaders": [
                    { "id": "51.0.1", "stable": false, "url": url("/forge/v0/versions/51.0.1.json") },
                    { "id": "51.0.0", "stable": false, "url": url("/forge/v0/versions/51.0.0.json") }
                ] },
                { "id": "24w01a", "loaders": [] }
            ] })),
            ("/neo/v0/manifest.json", json!({ "gameVersions": [
                { "id": "1.21.1", "loaders": [{ "id": "21.1.77", "stable": false, "url": url("/neo/v0/versions/21.1.77.json") }] }
            ] })),
            ("/forge/v0/versions/51.0.1.json", json!({
                "id": "1.21-forge-51.0.1", "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
                "libraries": [], "data": { "SIDE": { "client": "client" } }, "processors": [{ "jar": "a:b:1" }]
            })),
        ]
    }

    #[tokio::test]
    async fn versions_and_loaders_like_the_5x() {
        let srv = meta_server(standard());
        let m = Meta::with_base(&srv.base).unwrap();
        let v = m.game_versions().await.unwrap();
        assert_eq!(v[0], GameVersion { id: "1.21".into(), kind: "release".into(), release_time: "2024-06-13T08:24:03Z".into() });
        assert_eq!(v.len(), 2);
        assert_eq!(m.supported_game_versions("vanilla").await.unwrap(), None);
        assert_eq!(m.supported_game_versions("fabric").await.unwrap().unwrap(), HashSet::from(["1.21".to_string()]), "sem o placeholder");
        assert_eq!(m.supported_game_versions("forge").await.unwrap().unwrap(), HashSet::from(["1.21".to_string()]), "forge sem carregador fica de fora");
        assert_eq!(m.loader_versions("vanilla", "1.21").await.unwrap(), vec![]);
        let fabric = m.loader_versions("fabric", "qualquer").await.unwrap();
        assert_eq!(fabric.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), vec!["0.16.1", "0.16.0"], "fabric usa a entrada do placeholder");
        assert_eq!(m.default_loader_version("fabric", "1.21").await.unwrap(), Some("0.16.0".into()), "o primeiro estável");
        assert_eq!(m.default_loader_version("forge", "1.21").await.unwrap(), Some("51.0.1".into()), "sem estável: o primeiro");
        assert_eq!(m.default_loader_version("forge", "1.0").await.unwrap(), None);
        assert_eq!(m.supported_game_versions("neoforge").await.unwrap().unwrap(), HashSet::from(["1.21.1".to_string()]), "neoforge mora em /neo");
        assert_eq!(m.default_loader_version("neoforge", "1.21.1").await.unwrap(), Some("21.1.77".into()));
        let before = srv.requests().len();
        m.loader_versions("fabric", "1.21").await.unwrap();
        assert_eq!(srv.requests().len(), before, "cache de 10 minutos");
        assert_eq!(srv.requests()[0].headers.get("user-agent").map(String::as_str), Some("OblyviumRP/OblyviumLauncher"));
    }

    #[tokio::test]
    async fn resolve_vanilla_saves_a_copy_used_offline() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = meta_server(standard());
        let m = Meta::with_base(&srv.base).unwrap();
        let v = m.resolve(tmp.path(), "1.21", "vanilla", None).await.unwrap();
        assert_eq!(v["id"], "1.21");
        let copy = tmp.path().join("instancias-meta").join("1.21-vanilla-base.json");
        assert!(copy.exists());
        let offline = Meta::with_base(&dead_base()).unwrap();
        assert_eq!(offline.resolve(tmp.path(), "1.21", "vanilla", None).await.unwrap(), v);
        assert!(matches!(offline.resolve(tmp.path(), "1.20", "vanilla", None).await, Err(MetaError::Unavailable(_))));
    }

    #[tokio::test]
    async fn manifest_without_a_list_uses_the_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("instancias-meta");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("1.21-vanilla-base.json"), r#"{"id":"copia"}"#).unwrap();
        let srv = meta_server(vec![("/minecraft/v0/manifest.json", json!({}))]);
        let m = Meta::with_base(&srv.base).unwrap();
        assert_eq!(m.resolve(tmp.path(), "1.21", "vanilla", None).await.unwrap(), json!({ "id": "copia" }));
        assert!(matches!(m.game_versions().await, Err(MetaError::Unavailable(_))), "o JS quebrava em m.versions.map");
    }

    #[tokio::test]
    async fn missing_version_or_loader_never_uses_the_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("instancias-meta");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("1.0-vanilla-base.json"), "{}").unwrap();
        fs::write(dir.join("1.21-forge-9.9.json"), "{}").unwrap();
        let srv = meta_server(standard());
        let m = Meta::with_base(&srv.base).unwrap();
        let e = m.resolve(tmp.path(), "1.0", "vanilla", None).await.unwrap_err();
        assert_eq!(e, MetaError::NoVersion("1.0".into()));
        assert_eq!(e.to_string(), "Versão 1.0 não existe");
        let e = m.resolve(tmp.path(), "1.21", "forge", Some("9.9")).await.unwrap_err();
        assert_eq!(e.to_string(), "forge 9.9 não existe para 1.21");
        let e = m.resolve(tmp.path(), "24w01a", "forge", None).await.unwrap_err();
        assert_eq!(e.to_string(), "forge null não existe para 24w01a", "sem carregador o JS escreve null");
    }

    #[tokio::test]
    async fn resolve_fabric_merges_like_the_5x() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = meta_server(standard());
        let m = Meta::with_base(&srv.base).unwrap();
        let v = m.resolve(tmp.path(), "1.21", "fabric", None).await.unwrap();
        assert_eq!(v["id"], "fabric-loader-0.16.0-1.21", "placeholder trocado");
        assert_eq!(v["inheritsFrom"], "1.21");
        assert_eq!(v["mainClass"], "net.fabricmc.loader.impl.launch.knot.KnotClient");
        assert_eq!(v["type"], "release", "o resto vem da versão");
        assert_eq!(v["arguments"], json!({ "game": ["--username"], "jvm": ["-cp", "-DFabricMcEmu=1.21"] }));
        let names: Vec<&str> = v["libraries"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["org.ow2.asm:asm:9.7", "net.fabricmc:intermediary:1.21", "com.mojang:a:2", "x:tool:1", "x:tool:2", "com.mojang:a:1"]);
        assert!(v.get("data").is_none() && v.get("processors").is_none(), "fabric não tem");
        assert!(tmp.path().join("instancias-meta").join("1.21-fabric-base.json").exists(), "sem versão escolhida o nome usa base");
    }

    #[tokio::test]
    async fn resolve_forge_keeps_loader_data() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = meta_server(standard());
        let m = Meta::with_base(&srv.base).unwrap();
        let v = m.resolve(tmp.path(), "1.21", "forge", Some("51.0.1")).await.unwrap();
        assert_eq!(v["data"], json!({ "SIDE": { "client": "client" } }));
        assert_eq!(v["processors"], json!([{ "jar": "a:b:1" }]));
        assert_eq!(v["arguments"], json!({ "game": ["--username"], "jvm": ["-cp"] }));
        assert!(tmp.path().join("instancias-meta").join("1.21-forge-51.0.1.json").exists());
    }

    #[tokio::test]
    async fn only_https_modrinth_meta_addresses() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = meta_server(vec![("/minecraft/v0/manifest.json", json!({ "versions": [
            { "id": "a", "url": "http://launcher-meta.modrinth.com/minecraft/v0/versions/a.json" },
            { "id": "b", "url": "https://launcher-meta.modrinth.com.evil.example/b.json" },
            { "id": "c", "url": "https://evil.example/c.json" }
        ] }))]);
        let m = Meta::with_base(&srv.base).unwrap();
        for id in ["a", "b", "c"] {
            let e = m.resolve(tmp.path(), id, "vanilla", None).await.unwrap_err();
            assert!(e.to_string().starts_with("Endereço fora da meta da Modrinth"), "{id}: {e}");
        }
        assert_eq!(srv.requests().len(), 1, "só o manifesto foi pedido");
    }

    #[tokio::test]
    async fn copy_name_with_a_separator_is_not_written() {
        let tmp = tempfile::tempdir().unwrap();
        let srv = meta_server(vec![
            ("/minecraft/v0/manifest.json", json!({ "versions": [{ "id": "a/b", "url": url("/minecraft/v0/versions/ab.json") }] })),
            ("/minecraft/v0/versions/ab.json", json!({ "id": "a/b" })),
        ]);
        let m = Meta::with_base(&srv.base).unwrap();
        assert_eq!(m.resolve(tmp.path(), "a/b", "vanilla", None).await.unwrap()["id"], "a/b");
        assert!(!tmp.path().join("instancias-meta").exists());
    }

    #[tokio::test]
    async fn retries_a_busy_meta() {
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        let srv = serve_fn(move |_| {
            if h.fetch_add(1, Ordering::SeqCst) == 0 {
                Reply::json(503, &json!({}))
            } else {
                Reply::json(200, &json!({ "versions": [] }))
            }
        });
        let m = Meta::with_base(&srv.base).unwrap();
        assert_eq!(m.game_versions().await.unwrap(), vec![]);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn merge_key_rules() {
        assert_eq!(lib_key("g:a:1"), "g:a");
        assert_eq!(lib_key("g:a:1:natives-windows@jar"), "g:a:natives-windows");
        assert_eq!(lib_key("g"), "g:undefined");
        let out = merge(&json!({ "id": "1", "minecraftArguments": "--x", "arguments": null }), &json!({ "id": null, "data": null }));
        assert_eq!(out["id"], "1", "?? pula null");
        assert_eq!(out["minecraftArguments"], "--x");
        assert!(out.get("arguments").is_none(), "nenhum dos dois tem argumentos");
        assert_eq!(out.get("data"), Some(&Value::Null), "data null fica null");
        assert!(out.get("processors").is_none());
        assert_eq!(out["libraries"], json!([]));
    }
}
