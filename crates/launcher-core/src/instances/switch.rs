//! Versões de um modpack: listar as da fonte e decidir se há uma release nova para avisar.

use crate::curseforge::modpack::{Manifest, PENDING, SWITCHING};
use crate::download::write_atomic;
use crate::instances::store::{self, Instance};
use crate::curseforge::{self, CurseForge, RELEASE};
use crate::instances::mrpack::{self, io_err, MrpackError};
use crate::modrinth::Modrinth;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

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

/// O que a troca de versão nunca apaga: mundos, opções, servidores e capturas do jogador.
pub const KEEP: [&str; 4] = ["saves", "options.txt", "servers.dat", "screenshots"];

pub fn is_kept(rel: &str) -> bool {
    // Mesmo que `mrpack::join` entende: `\` vale `/`, `.` e vazio são ignorados; Windows não diferencia maiúsculas.
    let rel = rel.replace('\\', "/");
    rel.split('/').find(|s| !s.is_empty() && *s != ".").is_some_and(|first| KEEP.iter().any(|k| k.eq_ignore_ascii_case(first)))
}

/// O que um pack instala: caminhos relativos (com `/`) e os projetos dos arquivos.
#[derive(Debug, Default, PartialEq)]
pub struct PackFiles {
    pub paths: BTreeSet<String>,
    pub projects: HashSet<String>,
}

/// Caminhos do zip em `prefix`, sem o prefixo (diretórios ficam de fora).
fn override_paths(z: &mut mrpack::Archive, prefixes: &[String], out: &mut BTreeSet<String>) -> Result<(), MrpackError> {
    for i in 0..z.len() {
        let entry = z.by_index(i).map_err(io_err)?;
        let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
        if entry.is_dir() {
            continue;
        }
        if let Some(rest) = prefixes.iter().find_map(|p| name.strip_prefix(p.as_str())) {
            out.insert(rest.to_string());
        }
    }
    Ok(())
}

pub fn mrpack_files(index: &Value, z: &mut mrpack::Archive) -> Result<PackFiles, MrpackError> {
    let mut out = PackFiles::default();
    for f in index["files"].as_array().into_iter().flatten() {
        if f["env"]["client"] == "unsupported" {
            continue;
        }
        if let Some(p) = f["path"].as_str() {
            out.paths.insert(p.to_string());
        }
    }
    override_paths(z, &["overrides/".to_string(), "client-overrides/".to_string()], &mut out.paths)?;
    Ok(out)
}

pub fn cf_files(manifest: &Manifest, names: &HashMap<u64, (String, String)>, z: &mut mrpack::Archive) -> Result<PackFiles, MrpackError> {
    let mut out = PackFiles::default();
    for (project, file) in &manifest.files {
        out.projects.insert(format!("cf:{project}"));
        if let Some((folder, name)) = names.get(file) {
            out.paths.insert(format!("{folder}/{name}"));
        }
    }
    override_paths(z, &[format!("{}/", manifest.overrides)], &mut out.paths)?;
    Ok(out)
}

/// Apaga `rel` (e a cópia `.disabled`, se `with_disabled`) e devolve se algum apagado era `.disabled`.
fn delete_one(game_dir: &Path, rel: &str, with_disabled: bool) -> Result<bool, MrpackError> {
    let mut was_disabled = rel.ends_with(".disabled");
    let mut targets = vec![mrpack::join(game_dir, rel)?];
    if with_disabled {
        targets.push(mrpack::join(game_dir, &format!("{rel}.disabled"))?);
    }
    for (i, t) in targets.iter().enumerate() {
        if t.is_file() {
            fs::remove_file(t).map_err(io_err)?;
            was_disabled |= i == 1;
        }
    }
    Ok(was_disabled)
}

/// Remove do `game_dir` o que é do pack antigo. `owners`: caminho relativo → projeto, dos arquivos que estão lá agora.
/// Devolve os projetos que estavam desligados (`.disabled`).
pub fn remove_pack(game_dir: &Path, old: &PackFiles, owners: &HashMap<String, String>) -> Result<HashSet<String>, MrpackError> {
    // Valida tudo antes de apagar: um BadPath não deixa remoção pela metade.
    let owned = owners.iter().filter(|(_, proj)| old.projects.contains(*proj)).map(|(rel, _)| rel);
    for rel in old.paths.iter().chain(owned).filter(|p| !is_kept(p)) {
        mrpack::join(game_dir, rel)?;
        mrpack::join(game_dir, &format!("{rel}.disabled"))?;
    }
    let mut disabled = HashSet::new();
    let mut touched: Vec<&str> = Vec::new();
    for p in old.paths.iter().filter(|p| !is_kept(p)) {
        let was_disabled = delete_one(game_dir, p, true)?;
        touched.push(p);
        // O dono do `.disabled` pode estar em `owners` sob o nome com ou sem a extensão.
        if was_disabled {
            let owner = owners.get(&format!("{p}.disabled")).or_else(|| owners.get(p.as_str()));
            disabled.extend(owner.cloned());
        }
    }
    for (rel, proj) in owners {
        if old.projects.contains(proj) && !is_kept(rel) {
            if delete_one(game_dir, rel, false)? {
                disabled.insert(proj.clone());
            }
            touched.push(rel);
        }
    }
    // Sobe a partir das pastas dos apagados; `remove_dir` só apaga pasta vazia e nunca passa de `game_dir`.
    for rel in touched {
        let mut dir = mrpack::join(game_dir, rel)?;
        while dir.pop() && dir != game_dir && dir.starts_with(game_dir) {
            if fs::remove_dir(&dir).is_err() {
                break;
            }
        }
    }
    Ok(disabled)
}

/// Desliga (`.disabled`) os arquivos novos cujo projeto estava desligado antes da troca.
pub fn disable_projects(game_dir: &Path, new_owners: &HashMap<String, String>, disabled: &HashSet<String>) -> Result<(), MrpackError> {
    for (rel, proj) in new_owners {
        if disabled.contains(proj) && !rel.ends_with(".disabled") {
            let from = mrpack::join(game_dir, rel)?;
            if from.is_file() {
                fs::rename(&from, mrpack::join(game_dir, &format!("{rel}.disabled"))?).map_err(io_err)?;
            }
        }
    }
    Ok(())
}

/// Pasta do backup do modpack: `<dados>/instancias/.backup/<id>` (começa com ponto: `store::list` ignora).
pub fn backup_dir(data: &Path, id: &str) -> Result<PathBuf, MrpackError> {
    store::dir(data, id)?;
    Ok(store::root(data).join(".backup").join(id))
}

/// Guarda `instancia.json`, o ícone e `jogo/` (sem logs, crash-reports e screenshots) antes de trocar de versão.
/// Copia para `<id>.tmp` e só no fim troca pelo backup anterior: backup pela metade nunca substitui um bom.
pub fn make_backup(data: &Path, id: &str) -> Result<(), MrpackError> {
    let inst = store::get(data, id).ok_or_else(|| MrpackError::Store(store::StoreError::NotFound(id.into())))?;
    let (dir, dest) = (store::dir(data, id)?, backup_dir(data, id)?);
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut old = dest.as_os_str().to_owned();
    old.push(".old");
    let old = PathBuf::from(old);
    // Sobras de uma queda: `.tmp` é cópia pela metade; `.old` é o backup bom, se o novo nem chegou ao lugar.
    if !dest.exists() && old.is_dir() {
        let _ = fs::rename(&old, &dest);
    }
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&old);
    let copy = || -> std::io::Result<()> {
        fs::create_dir_all(&tmp)?;
        fs::copy(dir.join(store::META), tmp.join(store::META))?;
        if let Some(icon) = inst.icon.as_ref().filter(|i| dir.join(i).is_file()) {
            fs::copy(dir.join(icon), tmp.join(icon))?;
        }
        store::copy_tree(&dir.join("jogo"), &tmp.join("jogo"), &PLAYER_LOGS)
    };
    if let Err(e) = copy() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(io_err(e));
    }
    // Troca por renomear: o backup anterior só sai do lugar quando o novo está completo.
    let had_old = dest.exists();
    if had_old {
        fs::rename(&dest, &old).map_err(io_err)?;
    }
    if let Err(e) = fs::rename(&tmp, &dest) {
        if had_old {
            let _ = fs::rename(&old, &dest);
        }
        return Err(io_err(e));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

/// `source.version` do `instancia.json` do backup; `None` sem backup.
pub fn backup_version(data: &Path, id: &str) -> Option<String> {
    let bytes = fs::read(backup_dir(data, id).ok()?.join(store::META)).ok()?;
    let raw: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()?;
    store::normalize(&raw, id)?.source?["version"].as_str().map(String::from)
}

/// Pastas do jogo que não vão para o backup e que o restaurar preserva como estão agora.
const PLAYER_LOGS: [&str; 3] = ["logs", "crash-reports", "screenshots"];

/// Volta ao backup: `jogo/` e `instancia.json` do backup, mantendo logs, crash-reports e screenshots de agora.
/// A troca renomeia o `jogo/` atual para `jogo.antigo` antes de pôr o do backup, e desfaz se algo falhar:
/// nunca fica sem `jogo/`.
pub fn restore_backup(data: &Path, id: &str) -> Result<Instance, MrpackError> {
    let (dir, back) = (store::dir(data, id)?, backup_dir(data, id)?);
    let meta = fs::read(back.join(store::META)).map_err(|_| MrpackError::NotFound)?;
    let raw: Value = serde_json::from_slice(meta.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&meta)).map_err(io_err)?;
    let restored = store::normalize(&raw, id).ok_or_else(|| io_err("backup inválido"))?;
    let (game, old, new) = (dir.join("jogo"), dir.join("jogo.antigo"), back.join("jogo"));
    // Queda no meio de uma restauração anterior: o jogo de antes ficou como `jogo.antigo`.
    if old.is_dir() && !game.exists() {
        fs::rename(&old, &game).map_err(io_err)?;
    }
    if !new.is_dir() || old.exists() {
        return Err(io_err("backup incompleto ou troca anterior pendente"));
    }
    fs::rename(&game, &old).map_err(io_err)?;
    if let Err(e) = fs::rename(&new, &game) {
        let _ = fs::rename(&old, &game);
        return Err(io_err(e));
    }
    let undo = |e: MrpackError| {
        let _ = fs::rename(&game, &new);
        let _ = fs::rename(&old, &game);
        e
    };
    let old_icon = store::get(data, id).and_then(|i| i.icon);
    let write = || -> Result<(), MrpackError> {
        if let Some(icon) = restored.icon.as_ref().filter(|i| back.join(i).is_file()) {
            fs::copy(back.join(icon), dir.join(icon)).map_err(io_err)?;
        }
        write_atomic(&dir.join(store::META), &meta).map_err(MrpackError::Io)
    };
    if let Err(e) = write() {
        return Err(undo(e));
    }
    // Daqui a troca já valeu: o resto é arrumação, e logs/capturas são do jogador.
    // `jogo.antigo` só some se tudo do jogador foi para o `jogo` novo; senão fica como está.
    let mut moved_all = true;
    for keep in PLAYER_LOGS {
        let from = old.join(keep);
        if from.exists() && fs::rename(&from, game.join(keep)).is_err() && store::copy_tree(&from, &game.join(keep), &[]).is_err() {
            moved_all = false;
        }
    }
    if let Some(i) = old_icon.filter(|i| Some(i) != restored.icon.as_ref()) {
        let _ = fs::remove_file(dir.join(i));
    }
    if moved_all {
        let _ = fs::remove_dir_all(&old);
    } else {
        // Nome único: o que sobrou fica guardado sem travar os próximos restaurares.
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = fs::rename(&old, dir.join(format!("jogo.antigo-{ms}")));
    }
    let _ = fs::remove_dir_all(&back);
    for mark in [SWITCHING, PENDING] {
        let _ = fs::remove_file(dir.join(mark));
    }
    store::get(data, id).ok_or_else(|| io_err("modpack não encontrado depois de restaurar"))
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

    fn touch(root: &std::path::Path, rel: &str) {
        let f = root.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn zip_of(dir: &std::path::Path, entries: &[&str]) -> mrpack::Archive {
        use std::io::Write;
        let file = dir.join("p.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        for e in entries {
            if e.ends_with('/') {
                w.add_directory(*e, zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                w.start_file(*e, zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(b"x").unwrap();
            }
        }
        w.finish().unwrap();
        mrpack::open(&file).unwrap()
    }

    #[test]
    fn remove_pack_keeps_player_mods_and_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        for f in ["mods/a.jar", "mods/meu.jar", "config/a.toml", "saves/W/level.dat"] {
            touch(g, f);
        }
        let old = PackFiles { paths: set(&["mods/a.jar", "config/a.toml", "saves/W/level.dat"]), projects: HashSet::new() };
        remove_pack(g, &old, &HashMap::new()).unwrap();
        assert!(g.join("mods/meu.jar").exists() && g.join("saves/W/level.dat").exists());
        assert!(!g.join("mods/a.jar").exists() && !g.join("config").exists(), "pasta vazia some");
        assert!(g.exists());
    }

    #[test]
    fn remove_pack_takes_disabled_and_updated_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        for f in ["mods/a.jar.disabled", "mods/sodium-0.6.jar", "mods/meu.jar"] {
            touch(g, f);
        }
        let old = PackFiles { paths: set(&["mods/a.jar"]), projects: ["P_SODIUM".to_string()].into() };
        let owners = HashMap::from([
            ("mods/a.jar.disabled".to_string(), "P_A".to_string()),
            ("mods/sodium-0.6.jar".to_string(), "P_SODIUM".to_string()),
        ]);
        let disabled = remove_pack(g, &old, &owners).unwrap();
        assert!(!g.join("mods/a.jar.disabled").exists() && !g.join("mods/sodium-0.6.jar").exists());
        assert!(g.join("mods/meu.jar").exists());
        assert!(g.exists());
        assert_eq!(disabled, HashSet::from(["P_A".to_string()]));
    }

    #[test]
    fn remove_pack_never_touches_options_or_servers() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        touch(g, "options.txt");
        touch(g, "servers.dat");
        let old = PackFiles { paths: set(&["options.txt", "servers.dat"]), projects: HashSet::new() };
        remove_pack(g, &old, &HashMap::new()).unwrap();
        assert!(g.join("options.txt").exists() && g.join("servers.dat").exists());
    }

    #[test]
    fn remove_pack_rejects_escaping_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let old = PackFiles { paths: set(&["../fora.txt"]), projects: HashSet::new() };
        assert!(matches!(remove_pack(tmp.path(), &old, &HashMap::new()), Err(MrpackError::BadPath(_))));
    }

    #[test]
    fn disable_projects_renames_new_file() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        touch(g, "mods/a-2.jar");
        touch(g, "mods/b.jar");
        let owners = HashMap::from([("mods/a-2.jar".to_string(), "P_A".to_string()), ("mods/b.jar".to_string(), "P_B".to_string())]);
        disable_projects(g, &owners, &HashSet::from(["P_A".to_string()])).unwrap();
        assert!(g.join("mods/a-2.jar.disabled").exists() && !g.join("mods/a-2.jar").exists());
        assert!(g.join("mods/b.jar").exists());
    }

    #[test]
    fn mrpack_files_lists_files_and_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let mut z = zip_of(tmp.path(), &["overrides/config/a.txt", "client-overrides/options.txt", "overrides/pasta/", "outro/x"]);
        let index = json!({ "files": [
            { "path": "mods/a.jar" },
            { "path": "mods/b.jar", "env": { "client": "unsupported" } }
        ] });
        let f = mrpack_files(&index, &mut z).unwrap();
        assert_eq!(f.paths, set(&["mods/a.jar", "config/a.txt", "options.txt"]));
        assert!(f.projects.is_empty());
    }

    #[test]
    fn cf_files_lists_files_overrides_and_projects() {
        let tmp = tempfile::tempdir().unwrap();
        let mut z = zip_of(tmp.path(), &["ov/config/a.txt", "x/y"]);
        let m = Manifest { name: "P".into(), version: "1".into(), mc_version: "1.20.1".into(), loader: "forge".into(), loader_version: None, files: vec![(10, 100), (11, 110)], overrides: "ov".into() };
        let names = HashMap::from([(100, ("mods".to_string(), "a.jar".to_string())), (110, ("resourcepacks".to_string(), "r.zip".to_string()))]);
        let f = cf_files(&m, &names, &mut z).unwrap();
        assert_eq!(f.paths, set(&["mods/a.jar", "resourcepacks/r.zip", "config/a.txt"]));
        assert_eq!(f.projects, HashSet::from(["cf:10".to_string(), "cf:11".to_string()]));
    }

    #[test]
    fn is_kept_normalizes_spelling() {
        for p in ["./saves/W/level.dat", "saves\\W\\level.dat", "Saves/W/level.dat", "./options.txt"] {
            assert!(is_kept(p), "{p}");
        }
        assert!(!is_kept("mods/a.jar") && !is_kept("config/saves/x"));
    }

    #[test]
    fn remove_pack_keeps_player_data_under_other_spellings() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        touch(g, "saves/W/level.dat");
        touch(g, "options.txt");
        let old = PackFiles { paths: set(&["./saves/W/level.dat", "Saves/W/level.dat", "saves\\W\\level.dat", "./options.txt"]), projects: HashSet::new() };
        remove_pack(g, &old, &HashMap::new()).unwrap();
        assert!(g.join("saves/W/level.dat").exists() && g.join("options.txt").exists());
    }

    #[test]
    fn remove_pack_bad_path_removes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path();
        touch(g, "mods/a.jar");
        let old = PackFiles { paths: set(&["mods/a.jar", "z/../x"]), projects: HashSet::new() };
        assert!(matches!(remove_pack(g, &old, &HashMap::new()), Err(MrpackError::BadPath(_))));
        assert!(g.join("mods/a.jar").exists());
    }

    fn pack(data: &std::path::Path) -> store::Instance {
        let i = store::create(data, store::NewInstance { name: "P", mc_version: "1.20.1", loader: "forge", loader_version: Some("47.2.0"), source: Some(json!({ "kind": "modrinth", "projectId": "P1", "versionId": "v1", "version": "1.0" })) }).unwrap();
        let g = store::game_dir(data, &i.id).unwrap();
        for f in ["mods/a.jar", "saves/W/level.dat", "options.txt", "logs/latest.log", "crash-reports/c.txt", "screenshots/old.png"] {
            touch(&g, f);
        }
        i
    }

    #[test]
    fn backup_then_restore_brings_back_files_and_record() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        let g = store::game_dir(d, &i.id).unwrap();
        make_backup(d, &i.id).unwrap();
        std::fs::write(g.join("mods/a.jar"), b"novo").unwrap();
        touch(&g, "mods/b.jar");
        store::update(d, &i.id, &json!({ "mcVersion": "1.21", "source": { "kind": "modrinth", "projectId": "P1", "versionId": "v2", "version": "2.0" } })).unwrap();
        std::fs::write(store::dir(d, &i.id).unwrap().join(SWITCHING), b"").unwrap();
        std::fs::write(store::dir(d, &i.id).unwrap().join(PENDING), b"[]").unwrap();
        let back = restore_backup(d, &i.id).unwrap();
        assert_eq!((back.mc_version.as_str(), back.source.as_ref().unwrap()["version"].as_str()), ("1.20.1", Some("1.0")));
        assert_eq!(std::fs::read(g.join("mods/a.jar")).unwrap(), b"x");
        assert!(!g.join("mods/b.jar").exists());
        assert!(g.join("saves/W/level.dat").exists());
        assert!(!backup_dir(d, &i.id).unwrap().exists());
        assert!(!store::dir(d, &i.id).unwrap().join(SWITCHING).exists() && !store::dir(d, &i.id).unwrap().join(PENDING).exists());
        assert!(!store::dir(d, &i.id).unwrap().join("jogo.antigo").exists());
        assert_eq!(store::get(d, &i.id).unwrap(), back);
    }

    #[test]
    fn backup_skips_logs_and_screenshots_but_keeps_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let b = backup_dir(d, &i.id).unwrap();
        assert!(b.join("jogo/saves/W/level.dat").exists() && b.join("jogo/options.txt").exists() && b.join("instancia.json").exists());
        for gone in ["logs", "crash-reports", "screenshots"] {
            assert!(!b.join("jogo").join(gone).exists(), "{gone}");
        }
        assert!(!b.with_extension("tmp").exists());
    }

    #[test]
    fn make_backup_replaces_previous_one() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        touch(&store::game_dir(d, &i.id).unwrap(), "mods/novo.jar");
        make_backup(d, &i.id).unwrap();
        assert!(backup_dir(d, &i.id).unwrap().join("jogo/mods/novo.jar").exists());
    }

    #[test]
    fn restore_keeps_new_screenshots() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let g = store::game_dir(d, &i.id).unwrap();
        touch(&g, "screenshots/nova.png");
        touch(&g, "logs/novo.log");
        touch(&g, "crash-reports/novo.txt");
        restore_backup(d, &i.id).unwrap();
        assert!(g.join("screenshots/nova.png").exists() && g.join("logs/novo.log").exists() && g.join("crash-reports/novo.txt").exists());
    }

    #[test]
    fn restore_without_backup_fails_and_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        assert!(restore_backup(d, &i.id).is_err());
        assert!(store::game_dir(d, &i.id).unwrap().join("mods/a.jar").exists());
    }

    #[test]
    fn backup_version_reads_source_version() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        assert_eq!(backup_version(d, &i.id), None);
        make_backup(d, &i.id).unwrap();
        assert_eq!(backup_version(d, &i.id).as_deref(), Some("1.0"));
    }

    #[test]
    fn backup_dir_not_listed_as_instance() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let ids: Vec<String> = store::list(d).into_iter().map(|x| x.id).collect();
        assert_eq!(ids, [i.id]);
    }

    #[test]
    fn restore_keeps_screenshots_when_they_cannot_be_moved() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let g = store::game_dir(d, &i.id).unwrap();
        let dir = store::dir(d, &i.id).unwrap();
        touch(&g, "screenshots/nova.png");
        // `nova.png` é uma pasta cheia no jogo restaurado: nem rename nem cópia de `screenshots` funcionam
        touch(&backup_dir(d, &i.id).unwrap().join("jogo"), "screenshots/nova.png/x");
        let saved = || std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("jogo.antigo-") && e.path().join("screenshots/nova.png").is_file());
        restore_backup(d, &i.id).unwrap();
        assert!(saved(), "captura perdida");
        // o que sobrou não trava o próximo backup/restaurar, e a captura segue guardada
        make_backup(d, &i.id).unwrap();
        restore_backup(d, &i.id).unwrap();
        assert!(saved(), "captura sumiu");
    }

    #[test]
    fn make_backup_leaves_no_old_or_tmp_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let b = backup_dir(d, &i.id).unwrap();
        // sobras de uma queda anterior
        touch(&b.parent().unwrap().join(format!("{}.old", i.id)), "lixo.txt");
        touch(&b.parent().unwrap().join(format!("{}.tmp", i.id)), "lixo.txt");
        touch(&store::game_dir(d, &i.id).unwrap(), "mods/novo.jar");
        make_backup(d, &i.id).unwrap();
        assert!(b.join("jogo/mods/novo.jar").exists() && b.join("instancia.json").exists());
        let names: Vec<String> = std::fs::read_dir(b.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, [i.id.clone()]);
    }

    #[test]
    fn restore_recovers_game_dir_left_as_old() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let dir = store::dir(d, &i.id).unwrap();
        std::fs::rename(dir.join("jogo"), dir.join("jogo.antigo")).unwrap();
        restore_backup(d, &i.id).unwrap();
        assert!(dir.join("jogo/mods/a.jar").exists() && !dir.join("jogo.antigo").exists());
    }

    #[test]
    fn make_backup_ignores_missing_icon_file() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        let png = d.join("i.png");
        std::fs::write(&png, b"png").unwrap();
        let i = store::set_icon(d, &i.id, &png).unwrap();
        std::fs::remove_file(store::icon_path(d, &i).unwrap()).unwrap();
        make_backup(d, &i.id).unwrap();
        assert!(backup_dir(d, &i.id).unwrap().join("instancia.json").exists());
        restore_backup(d, &i.id).unwrap();
    }

    #[test]
    fn make_backup_recovers_old_backup_left_by_crash() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let b = backup_dir(d, &i.id).unwrap();
        std::fs::rename(&b, b.with_file_name(format!("{}.old", i.id))).unwrap();
        // sem `jogo` a cópia falha: o backup velho tem que continuar no lugar
        std::fs::remove_dir_all(store::game_dir(d, &i.id).unwrap()).unwrap();
        assert!(make_backup(d, &i.id).is_err());
        assert!(b.join("instancia.json").exists());
    }
}
