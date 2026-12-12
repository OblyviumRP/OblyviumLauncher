//! A lista de arquivos da versão, na ordem do helios: assets, bibliotecas, cliente, log config.

use super::rules::library_artifact;
use crate::download::hash::Algo;
use crate::download::{safe_join, Asset};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// Arquivo no formato da Mojang (`url`, `sha1`, `size`). Sem url, sem sha1 ou caminho inseguro: fica de fora.
fn file(base: &Path, rel: &str, v: &Value) -> Option<Asset> {
    Some(Asset {
        url: v["url"].as_str()?.to_string(),
        path: safe_join(base, rel)?,
        size: v["size"].as_u64(),
        hash: Some((Algo::Sha1, v["sha1"].as_str()?.to_string())),
    })
}

/// `os` e `arch` como o helios (`super::os()`, `super::node_arch()`). Caminhos repetidos entram uma vez.
pub fn game_assets(common: &Path, version: &Value, index: &Value, os: &str, arch: &str, resources: &str) -> Vec<Asset> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |a: Option<Asset>| {
        if let Some(a) = a {
            if seen.insert(a.path.clone()) {
                out.push(a);
            }
        }
    };

    let objects = common.join("assets").join("objects");
    for o in index["objects"].as_object().into_iter().flat_map(|m| m.values()) {
        let hash = o["hash"].as_str().filter(|h| h.len() > 2 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        push(hash.and_then(|h| {
            Some(Asset {
                url: format!("{resources}/{}/{h}", &h[..2]),
                path: safe_join(&objects, &format!("{}/{h}", &h[..2]))?,
                size: o["size"].as_u64(),
                hash: Some((Algo::Sha1, h.to_string())),
            })
        }));
    }

    let libraries = common.join("libraries");
    for lib in version["libraries"].as_array().into_iter().flatten() {
        push(library_artifact(lib, os, arch).and_then(|art| file(&libraries, art["path"].as_str()?, art)));
    }

    if let Some(id) = version["id"].as_str() {
        push(file(&common.join("versions"), &format!("{id}/{id}.jar"), &version["downloads"]["client"]));
    }

    let log = &version["logging"]["client"]["file"];
    if let Some(id) = log["id"].as_str() {
        push(file(&common.join("assets").join("log_configs"), id, log));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn lists_assets_libraries_client_and_log_config() {
        let common = Path::new("C");
        let version = json!({
            "id": "26.3",
            "downloads": {"client": {"url": "https://x/client.jar", "sha1": "c1", "size": 3}},
            "logging": {"client": {"file": {"id": "client-1.21.2.xml", "url": "https://x/log.xml", "sha1": "l1", "size": 4}}},
            "libraries": [
                {"name": "a", "downloads": {"artifact": {"path": "org/a/a.jar", "url": "https://x/a.jar", "sha1": "a1", "size": 5}}},
                {"name": "w", "rules": [{"action": "allow", "os": {"name": "windows"}}],
                 "downloads": {"artifact": {"path": "org/w/w-natives-windows.jar", "url": "https://x/w.jar", "sha1": "w1"}}},
                {"name": "m", "rules": [{"action": "allow", "os": {"name": "osx"}}],
                 "downloads": {"artifact": {"path": "org/m/m.jar", "url": "https://x/m.jar", "sha1": "m1"}}},
                {"name": "bad", "downloads": {"artifact": {"path": "../../fora.jar", "url": "https://x/f.jar", "sha1": "f1"}}}
            ]
        });
        let index = json!({"objects": {
            "icons/a.png": {"hash": "ab12", "size": 7},
            "icons/b.png": {"hash": "ab12", "size": 7},
            "x": {"hash": "../..", "size": 1}
        }});
        let list = game_assets(common, &version, &index, "windows", "x64", "https://res");
        let got: Vec<(String, String, Option<u64>, String)> = list
            .iter()
            .map(|a| (a.url.clone(), a.path.to_string_lossy().replace('\\', "/"), a.size, a.hash.clone().unwrap().1))
            .collect();
        assert_eq!(
            got,
            vec![
                ("https://res/ab/ab12".into(), "C/assets/objects/ab/ab12".into(), Some(7), "ab12".into()),
                ("https://x/a.jar".into(), "C/libraries/org/a/a.jar".into(), Some(5), "a1".into()),
                ("https://x/w.jar".into(), "C/libraries/org/w/w-natives-windows.jar".into(), None, "w1".into()),
                ("https://x/client.jar".into(), "C/versions/26.3/26.3.jar".into(), Some(3), "c1".into()),
                ("https://x/log.xml".into(), "C/assets/log_configs/client-1.21.2.xml".into(), Some(4), "l1".into()),
            ]
        );
        assert!(list.iter().all(|a| a.hash.as_ref().unwrap().0 == Algo::Sha1));
    }
}
