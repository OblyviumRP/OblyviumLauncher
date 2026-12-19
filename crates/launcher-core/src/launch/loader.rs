//! JSON do carregador de mods (`DistributionIndexProcessor.loadModLoaderVersionJson` do helios): Fabric e Forge
//! novo leem o manifesto que a distribuição baixou; Forge antigo tira o `version.json` de dentro do jar e grava
//! uma cópia em `versions/<id>/<id>.json`.

use super::maven::{self, mc_version_at_least};
use crate::distro::files::local_path;
use crate::distro::Server;
use crate::download::safe_join;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;

pub(crate) const COMPLEX: &str = "Forge version is complex (changed).. launcher requires a patch.";

/// `isForgeGradle3`: 1.13+ sempre; antes, Forge depois de 14.23.5.2847.
pub fn is_forge_gradle3(mc: &str, forge_version: &str) -> Result<bool, String> {
    if mc_version_at_least("1.13", mc) {
        return Ok(true);
    }
    let Some(v) = forge_version.split('-').nth(1) else { return Err(COMPLEX.into()) };
    let parts: Vec<f64> = v.split('.').map(maven::number).collect();
    for (i, max) in [14.0, 23.0, 5.0, 2847.0].iter().enumerate() {
        // Parte que falta é `undefined` no JS: as duas comparações dão falso.
        let p = parts.get(i).copied().unwrap_or(f64::NAN);
        if p > *max {
            return Ok(true);
        }
        if p < *max {
            return Ok(false);
        }
    }
    Ok(false)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(server: &Server, common: &Path, game_dir: &Path) -> Result<Value, String> {
    let loader = server
        .modules
        .iter()
        .find(|m| matches!(m.kind.as_str(), "ForgeHosted" | "Forge" | "Fabric"))
        .ok_or("No mod loader found!")?;
    let version = maven::parts(&loader.id).and_then(|p| p.version).unwrap_or("");
    if loader.kind == "Fabric" || is_forge_gradle3(server.mc_version(), version)? {
        let manifest = loader
            .sub_modules
            .iter()
            .find(|m| m.kind == "VersionManifest")
            .ok_or("No mod loader version manifest module found!")?;
        let path = local_path(manifest, common, game_dir).ok_or("caminho inválido do manifesto do carregador")?;
        return read_json(&path);
    }
    let jar = local_path(loader, common, game_dir).ok_or("caminho inválido do Forge")?;
    let file = fs::File::open(&jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut text = String::new();
    zip.by_name("version.json")
        .map_err(|e| format!("{}: {e}", jar.display()))?
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", jar.display()))?;
    let data: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("version.json: {e}"))?;
    let id = data["id"].as_str().ok_or("version.json sem id")?;
    let out = safe_join(common, &format!("versions/{id}/{id}.json")).ok_or("id inválido no version.json do Forge")?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    // `writeJson` do fs-extra: JSON numa linha e uma quebra no fim.
    let body = serde_json::to_string(&data).map_err(|e| e.to_string())? + "\n";
    fs::write(&out, body).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;
    use std::io::Write;

    fn server(mc: &str, modules: Value) -> Server {
        Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": mc, "address": "a", "modules": modules }] })).unwrap().servers[0].clone()
    }

    const ART: &str = "https://x.invalid/a";

    #[test]
    fn forge_gradle3_like_helios() {
        assert_eq!(is_forge_gradle3("1.20.1", "x"), Ok(true));
        assert_eq!(is_forge_gradle3("1.7.10", "1.7.10-10.13.4.1614-1.7.10"), Ok(false));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5.2847"), Ok(false));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5.2848"), Ok(true));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5"), Ok(false), "parte que falta não decide");
        assert!(is_forge_gradle3("1.12.2", "sem-traco-depois").is_ok());
        assert_eq!(is_forge_gradle3("1.12.2", "semtraco"), Err(COMPLEX.to_string()));
    }

    #[test]
    fn fabric_reads_the_version_manifest_module() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let path = common.join("versions/fab/fab.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "\u{feff}{\"id\":\"fab\"}").unwrap();
        let s = server("26.3", json!([{ "id": "net.fabricmc:fabric-loader:0.20.1", "type": "Fabric", "artifact": { "url": ART },
            "subModules": [{ "id": "fab", "type": "VersionManifest", "artifact": { "url": ART } }] }]));
        assert_eq!(load(&s, &common, dir.path()).unwrap()["id"], "fab");
    }

    #[test]
    fn old_forge_reads_version_json_from_the_jar_and_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let jar = common.join("libraries/net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-universal.jar");
        std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(&jar).unwrap());
        w.start_file("version.json", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(br#"{ "id": "1.7.10-Forge", "mainClass": "x", "n": 13 }"#).unwrap();
        w.finish().unwrap();
        let s = server("1.7.10", json!([{ "id": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal", "type": "ForgeHosted", "artifact": { "url": ART } }]));
        let v = load(&s, &common, dir.path()).unwrap();
        assert_eq!(v["mainClass"], "x");
        let saved = std::fs::read_to_string(common.join("versions/1.7.10-Forge/1.7.10-Forge.json")).unwrap();
        assert_eq!(saved, "{\"id\":\"1.7.10-Forge\",\"mainClass\":\"x\",\"n\":13}\n");
    }

    #[test]
    fn errors_like_helios() {
        let dir = tempfile::tempdir().unwrap();
        let none = server("26.3", json!([{ "id": "g:a:1", "type": "Library", "artifact": { "url": ART } }]));
        assert_eq!(load(&none, dir.path(), dir.path()).unwrap_err(), "No mod loader found!");
        let no_manifest = server("26.3", json!([{ "id": "net.fabricmc:fabric-loader:0.20.1", "type": "Fabric", "artifact": { "url": ART } }]));
        assert_eq!(load(&no_manifest, dir.path(), dir.path()).unwrap_err(), "No mod loader version manifest module found!");
    }
}
