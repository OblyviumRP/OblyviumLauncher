//! Versões de um modpack: listar as da fonte e decidir se há uma release nova para avisar.

use crate::curseforge::{self, CurseForge, RELEASE};
use crate::instances::mrpack::MrpackError;
use crate::modrinth::Modrinth;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackVersion {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    pub date: String,
    pub release: bool,
}

/// As versões do modpack, da mais nova para a mais antiga, pela fonte do id.
pub async fn versions(m: &Modrinth, cf: &CurseForge, project_id: &str) -> Result<Vec<PackVersion>, MrpackError> {
    if curseforge::is_id(project_id) {
        let files = cf.modpack_files(project_id).await.map_err(MrpackError::Content)?;
        return Ok(files
            .into_iter()
            .map(|f| PackVersion {
                id: f.id.to_string(),
                name: f.display_name,
                // `game_versions` mistura versões do MC ("1.20.1") com loaders ("Forge").
                mc_version: f.game_versions.iter().find(|g| g.starts_with(|c: char| c.is_ascii_digit())).cloned().unwrap_or_default(),
                loader: f.game_versions.iter().map(|g| g.to_lowercase()).find(|g| matches!(g.as_str(), "forge" | "neoforge" | "fabric" | "quilt")).unwrap_or_default(),
                date: f.file_date,
                release: f.release_type == RELEASE,
            })
            .collect());
    }
    let list = m.modpack_versions(project_id).await.map_err(MrpackError::Content)?;
    Ok(list
        .into_iter()
        .map(|v| PackVersion {
            id: v.id,
            name: v.version_number,
            mc_version: v.game_versions.first().cloned().unwrap_or_default(),
            loader: v.loaders.iter().find(|l| *l != "minecraft").cloned().unwrap_or_else(|| "vanilla".into()),
            date: v.date_published.unwrap_or_default(),
            release: v.version_type == "release",
        })
        .collect())
}

/// `(projectId, versionId ou fileId em texto)` da fonte guardada; `None` para mrpack ou sem fonte.
pub fn installed_version(source: &Value) -> Option<(String, String)> {
    let project = source["projectId"].as_str()?.to_string();
    let version = match source["kind"].as_str()? {
        "modrinth" => source["versionId"].as_str()?.to_string(),
        "curseforge" => source["fileId"].as_u64()?.to_string(),
        _ => return None,
    };
    Some((project, version))
}

/// A versão a oferecer: a primeira release (senão a primeira) se for diferente da instalada e mais nova que ela.
pub fn update_available<'a>(installed: &str, list: &'a [PackVersion]) -> Option<&'a PackVersion> {
    let candidate = list.iter().find(|v| v.release).or(list.first())?;
    if candidate.id == installed {
        return None;
    }
    match list.iter().find(|v| v.id == installed) {
        // shortcut: compara o texto ISO; vale enquanto a fonte mandar sempre o mesmo formato de data.
        Some(current) if candidate.date <= current.date => None,
        _ => Some(candidate),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{curseforge::CurseForge, modrinth::Modrinth};
    use serde_json::json;

    fn v(id: &str, release: bool, date: &str) -> PackVersion {
        PackVersion { id: id.into(), name: id.into(), mc_version: "1.20.1".into(), loader: "forge".into(), date: date.into(), release }
    }

    fn releases() -> Vec<PackVersion> {
        vec![v("v3", true, "2026-12-10"), v("v2", true, "2026-11-01"), v("v1", true, "2026-10-01")]
    }

    #[test]
    fn update_available_shows_newer_release() {
        assert_eq!(update_available("v2", &releases()).map(|p| p.id.as_str()), Some("v3"));
    }

    #[test]
    fn update_available_after_going_back() {
        assert_eq!(update_available("v1", &releases()).map(|p| p.id.as_str()), Some("v3"));
    }

    #[test]
    fn update_available_ignores_older_release_when_on_newer_beta() {
        let list = vec![v("b4", false, "2026-12-12"), v("v3", true, "2026-12-10")];
        assert_eq!(update_available("b4", &list), None);
    }

    #[test]
    fn update_available_when_installed_vanished() {
        assert_eq!(update_available("zz", &releases()).map(|p| p.id.as_str()), Some("v3"));
    }

    #[test]
    fn update_available_none_when_latest() {
        assert_eq!(update_available("v3", &releases()), None);
    }

    #[test]
    fn installed_version_reads_sources() {
        assert_eq!(installed_version(&json!({ "kind": "modrinth", "projectId": "AB", "versionId": "X1" })), Some(("AB".into(), "X1".into())));
        assert_eq!(installed_version(&json!({ "kind": "curseforge", "projectId": "cf:900", "fileId": 5 })), Some(("cf:900".into(), "5".into())));
        assert_eq!(installed_version(&json!({ "kind": "mrpack" })), None);
    }

    #[tokio::test]
    async fn versions_maps_both_sources() {
        use crate::testserver::{serve_fn, Reply};
        let cf_file = |id: u64, gv: Value, rel: u64| json!({ "id": id, "modId": 9, "fileName": "a.zip", "displayName": format!("Pack {id}"), "isAvailable": true, "releaseType": rel, "fileDate": format!("2026-12-0{id}T00:00:00Z"), "gameVersions": gv });
        let srv = serve_fn(move |r| match r.path.as_str() {
            "/api/v1/mods/9/files" => Reply::json(200, &json!({ "data": [cf_file(1, json!(["1.20.1", "Forge"]), 1), cf_file(2, json!(["1.20.1"]), 2)] })),
            "/project/P1/version" => Reply::json(200, &json!([
                { "id": "m1", "project_id": "P1", "version_number": "1.2", "version_type": "release", "loaders": ["fabric"], "game_versions": ["1.20.1"], "date_published": "2026-12-01", "files": [] }
            ])),
            _ => Reply::json(404, &json!({})),
        });
        let m = Modrinth::with_api("test", &srv.base).unwrap();
        let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
        let c = versions(&m, &cf, "cf:9").await.unwrap();
        assert_eq!(c.len(), 2);
        // mais nova primeiro: o arquivo 2 (beta, sem loader), depois o 1 (release, Forge)
        assert_eq!((c[0].id.as_str(), c[0].mc_version.as_str(), c[0].loader.as_str(), c[0].release), ("2", "1.20.1", "", false));
        assert_eq!((c[1].id.as_str(), c[1].name.as_str(), c[1].loader.as_str(), c[1].release), ("1", "Pack 1", "forge", true));
        let r = versions(&m, &cf, "P1").await.unwrap();
        assert_eq!(r, [PackVersion { id: "m1".into(), name: "1.2".into(), mc_version: "1.20.1".into(), loader: "fabric".into(), date: "2026-12-01".into(), release: true }]);
    }
}
