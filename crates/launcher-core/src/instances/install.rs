//! Arquivos e Forge de um modpack: `core/instalador.js` da 5.x até antes do `buildArgs` (que está em `args.rs`).

use super::{js_name, js_number};
use crate::distro::js_truthy;
use crate::download::hash::Algo;
use crate::download::{safe_join, Asset};
use crate::launch::maven::js_string;
use regex::Regex;
use serde_json::Value;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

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
    let (a, v) = (p.get(1).copied().unwrap_or("undefined"), p.get(2).copied().unwrap_or("undefined"));
    let c = p.get(3).filter(|c| !c.is_empty()).map(|c| format!("-{c}")).unwrap_or_default();
    let mut parts: Vec<String> = p[0].split('.').map(String::from).collect();
    parts.extend([a.to_string(), v.to_string(), format!("{a}-{v}{c}.{ext}")]);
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
        out.push(Asset { url: js_string(&client["url"]), path: client_jar(common, version)?, size: client["size"].as_u64(), hash: sha1(&client["sha1"]) });
    }
    let log = &version["logging"]["client"]["file"];
    if js_truthy(log) {
        let path = join(&common.join("assets").join("log_configs"), &js_name(&log["id"]))?;
        out.push(Asset { url: js_string(&log["url"]), path, size: log["size"].as_u64(), hash: sha1(&log["sha1"]) });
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert_eq!(maven_path("a:c"), "a/c/undefined/c-undefined.jar");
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
    fn java_major_defaults_to_8() {
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": 21 } })), 21);
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": "17" } })), 17);
        assert_eq!(java_major(&json!({})), 8);
        assert_eq!(java_major(&json!({ "javaVersion": { "majorVersion": "x" } })), 8);
    }
}
