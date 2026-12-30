//! Versões de um modpack: listar as da fonte e decidir se há uma release nova para avisar.

use crate::curseforge::modpack::{self as cfpack, parse_manifest, read_manifest, Manifest, Missing, PENDING, SWITCHING};
use crate::download::hash::Algo;
use crate::download::{write_atomic, Events};
use crate::instances::store::{self, Instance, IMPORTING};
use crate::curseforge::{self, CurseForge, RELEASE};
use crate::instances::mrpack::{self, io_err, MrpackError};
use crate::modrinth::Modrinth;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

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

/// O backup da troca anterior (`<id>.old`), guardado até a troca atual terminar de verdade.
pub(crate) fn old_backup_dir(data: &Path, id: &str) -> Result<PathBuf, MrpackError> {
    let mut old = backup_dir(data, id)?.into_os_string();
    old.push(".old");
    Ok(PathBuf::from(old))
}

/// A troca terminou de verdade: o backup anterior não volta mais.
pub(crate) fn drop_old_backup(data: &Path, id: &str) {
    if let Ok(old) = old_backup_dir(data, id) {
        let _ = fs::remove_dir_all(old);
    }
}

/// Erro da troca quando a versão instalada sumiu da fonte (não dá para saber o que é do pack).
pub const GONE: &str = "A versão instalada não existe mais na fonte. Reinstale o modpack para trocar de versão.";

/// Guarda `instancia.json`, o ícone e `jogo/` (sem logs, crash-reports e screenshots) antes de trocar de versão.
/// Copia para `<id>.tmp` e só no fim troca pelo backup anterior: backup pela metade nunca substitui um bom.
/// O anterior fica em `<id>.old` até a troca terminar (`drop_old_backup`) ou voltar (`restore_backup`).
pub fn make_backup(data: &Path, id: &str) -> Result<(), MrpackError> {
    let inst = store::get(data, id).ok_or_else(|| MrpackError::Store(store::StoreError::NotFound(id.into())))?;
    let (dir, dest) = (store::dir(data, id)?, backup_dir(data, id)?);
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let old = old_backup_dir(data, id)?;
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
    restore_backup_with(data, id, &|p| fs::remove_dir_all(p).map_err(|e| e.to_string()))
}

/// `discard` recebe o `jogo` que saiu: o Voltar do jogador manda para a lixeira (tem mundos), o desfazer de uma troca apaga.
pub fn restore_backup_with(data: &Path, id: &str, discard: &dyn Fn(&Path) -> Result<(), String>) -> Result<Instance, MrpackError> {
    let (dir, back) = (store::dir(data, id)?, backup_dir(data, id)?);
    let meta = fs::read(back.join(store::META)).map_err(|_| MrpackError::NotFound)?;
    let raw: Value = serde_json::from_slice(meta.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&meta)).map_err(io_err)?;
    let restored = store::normalize(&raw, id).ok_or_else(|| io_err("backup inválido"))?;
    let (game, old, new) = (dir.join("jogo"), dir.join("jogo.antigo"), back.join("jogo"));
    // Queda no meio de uma restauração anterior: o jogo de antes ficou como `jogo.antigo`.
    if old.is_dir() && !game.exists() {
        fs::rename(&old, &game).map_err(io_err)?;
    }
    // Queda depois de pôr o jogo e o registro do backup: só falta a arrumação; `jogo.antigo` fica guardado.
    if old.exists() && game.is_dir() && !new.is_dir() && store::get(data, id).is_some_and(|i| i.source == restored.source) {
        let _ = fs::rename(&old, dir.join(format!("jogo.antigo-{}", now_ms())));
        return finish_restore(data, id);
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
    // `jogo.antigo` só sai se tudo do jogador foi para o `jogo` novo; senão fica guardado.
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
    if !moved_all || discard(&old).is_err() {
        // Nome único: o que sobrou fica guardado sem travar os próximos restaurares.
        let _ = fs::rename(&old, dir.join(format!("jogo.antigo-{}", now_ms())));
    }
    finish_restore(data, id)
}

fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Fim do restaurar: tira as marcas (antes do backup: marca "backup" sem backup não trava o "Cancelar") e o backup.
/// Voltar de uma troca devolve o backup anterior (`.old`) ao lugar: "Voltar" continua indo à versão de antes.
fn finish_restore(data: &Path, id: &str) -> Result<Instance, MrpackError> {
    let (dir, back, old) = (store::dir(data, id)?, backup_dir(data, id)?, old_backup_dir(data, id)?);
    let switching = dir.join(SWITCHING).exists();
    for mark in [SWITCHING, PENDING] {
        let _ = fs::remove_file(dir.join(mark));
    }
    let _ = fs::remove_dir_all(&back);
    // Queda (ou rename que falhou) aqui: o `make_backup` seguinte põe o `.old` no lugar do backup que falta.
    if !switching {
        let _ = fs::remove_dir_all(&old);
    } else if old.is_dir() {
        let _ = fs::rename(&old, &back);
    }
    store::get(data, id).ok_or_else(|| io_err("modpack não encontrado depois de restaurar"))
}

/// Há uma troca de versão começada e não terminada (marca `.trocando`).
pub fn is_switching(data: &Path, id: &str) -> bool {
    store::dir(data, id).is_ok_and(|d| d.join(SWITCHING).exists())
}

/// O que a página do modpack mostra sobre versões.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InstanceVersions {
    pub versions: Vec<PackVersion>,
    pub installed: String,
    pub update: Option<PackVersion>,
    pub backup: Option<String>,
    pub switching: bool,
}

/// Monta o resumo: sem fonte de projeto fica vazio; falha ao listar não é erro (só some a lista e a atualização).
pub fn instance_versions_of<E>(source: Option<&Value>, list: Result<Vec<PackVersion>, E>, backup: Option<String>, switching: bool) -> InstanceVersions {
    let installed = source.and_then(installed_version).map(|(_, v)| v);
    let Some(installed) = installed else {
        return InstanceVersions { versions: Vec::new(), installed: String::new(), update: None, backup, switching };
    };
    let versions = list.unwrap_or_default();
    let update = update_available(&installed, &versions).cloned();
    InstanceVersions { versions, installed, update, backup, switching }
}

pub struct Switched {
    pub instance: Instance,
    /// CurseForge: arquivos bloqueados que o jogador baixa no navegador (o modpack fica com `.trocando`).
    pub missing: Vec<Missing>,
}

/// Conteúdo de `.trocando` depois que o backup desta troca ficou pronto; vazia, nada foi mexido ainda.
pub(crate) const BACKED_UP: &[u8] = b"backup";

/// Pastas de conteúdo onde arquivos do pack podem estar com outro nome (atualizados ou `.disabled`).
const CONTENT: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];

/// Caminho relativo (com `/`, nome real em disco) → projeto, dos arquivos em `mods/`, `resourcepacks/` e
/// `shaderpacks/` de `root`. O conteúdo é identificado como está, `.disabled` inclusive.
async fn owners(m: &Modrinth, cf: &CurseForge, curse: bool, root: &Path) -> Result<HashMap<String, String>, MrpackError> {
    let rels: Vec<String> = CONTENT
        .iter()
        .flat_map(|d| fs::read_dir(root.join(d)).into_iter().flatten().flatten().filter(|e| e.path().is_file()).filter_map(move |e| Some(format!("{d}/{}", e.file_name().into_string().ok()?))))
        .collect();
    let paths: Vec<PathBuf> = rels.iter().map(|r| root.join(r)).collect();
    let project: Vec<Option<String>> = if curse {
        let found = cf.identify_files(&paths).await.map_err(MrpackError::Content)?;
        paths.iter().map(|p| found.get(p).and_then(|x| x.project["id"].as_u64()).map(curseforge::to_id)).collect()
    } else {
        let found = m.identify_files(&paths).await.map_err(MrpackError::Content)?;
        paths.iter().map(|p| found.get(p).map(|v| v.project_id.clone())).collect()
    };
    Ok(rels.into_iter().zip(project).filter_map(|(r, p)| Some((r, p?))).collect())
}

/// O que muda no `instancia.json` ao fim da troca.
struct Outcome {
    patch: Value,
    missing: Vec<Missing>,
}

/// Passos 3 a 7: baixa as duas versões, monta a nova em `stage`, tira o pack antigo e põe o novo.
#[allow(clippy::too_many_arguments)]
async fn run(
    m: &Modrinth,
    cf: &CurseForge,
    client: &reqwest::Client,
    inst: &Instance,
    (project, current, chosen): (&str, &str, &str),
    game_dir: &Path,
    work: &Path,
    stage: &Path,
    downloaded: &mut Vec<PathBuf>,
    url_ok: &(dyn Fn(&str) -> bool + Sync),
    cancel: &AtomicBool,
    events: &Events<'_>,
) -> Result<Outcome, MrpackError> {
    let curse = curseforge::is_id(project);
    // A versão instalada sumiu da fonte (404 ou fora da resposta): sem ela não dá para saber o que é do pack.
    // shortcut: reconhece o 404 pelo texto do erro (`HTTP 404 ...`); trocar se o ContentError ganhar o status.
    let gone = |e: crate::profile_content::ContentError| if e.detail.starts_with("HTTP 404 ") { MrpackError::Download(GONE.into()) } else { MrpackError::Content(e) };
    let name = inst.source.as_ref().map_or(Value::Null, |s| s["name"].clone());
    (events.status)(&format!("Baixando {}", name.as_str().unwrap_or(&inst.name)));
    let _ = fs::remove_dir_all(stage);
    fs::create_dir_all(stage).map_err(io_err)?;
    let (old, mut missing, patch) = if curse {
        let mod_id = curseforge::mod_id_of(project).map_err(MrpackError::Content)?;
        let parse = |v: &str| v.parse::<u64>().map_err(|_| MrpackError::NotModpack);
        let (old_id, new_id) = (parse(current)?, parse(chosen)?);
        let mut zips = Vec::new();
        for fid in [old_id, new_id] {
            let installed = fid == old_id;
            let err = |e| if installed { gone(e) } else { MrpackError::Content(e) };
            let absent = if installed { MrpackError::Download(GONE.into()) } else { MrpackError::NotModpack };
            let file = cf.files(&[fid]).await.map_err(err)?.into_iter().find(|f| f.id == fid && f.mod_id == mod_id).ok_or(absent)?;
            let url = cf.checked_url(&file, &json!({ "name": name })).map_err(MrpackError::Content)?;
            let (algo, hash) = curseforge::expected_hash(&file).map_err(MrpackError::Content)?;
            let tmp = work.join(format!("troca-{}-cf-{fid}.zip", inst.id));
            downloaded.push(tmp.clone());
            m.download_checked(&url, &tmp, algo, &hash, &file.display_name).await.map_err(err)?;
            zips.push((tmp, file));
        }
        let mut z = mrpack::open(&zips[0].0)?;
        let manifest = parse_manifest(&read_manifest(&mut z)?)?;
        let old = cf_files(&manifest, &cfpack::file_names(cf, &manifest).await?, &mut z)?;
        let mut z = mrpack::open(&zips[1].0)?;
        let manifest = parse_manifest(&read_manifest(&mut z)?)?;
        let missing = cfpack::fill(cf, client, stage, &manifest, &mut z, cancel, events).await?;
        let file = &zips[1].1;
        let patch = json!({ "mcVersion": manifest.mc_version, "loader": manifest.loader, "loaderVersion": manifest.loader_version,
            "source": { "kind": "curseforge", "projectId": project, "fileId": file.id, "name": name, "version": file.display_name } });
        (old, missing, patch)
    } else {
        let mut packs = Vec::new();
        for id in [current, chosen] {
            let err = |e| if id == current { gone(e) } else { MrpackError::Content(e) };
            let v = m.version(id).await.map_err(err)?;
            // A versão tem de ser deste projeto; o id vira nome de arquivo: só letras e números.
            if v.project_id != project || v.id.is_empty() || !v.id.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(MrpackError::NotModpack);
            }
            let file = v.primary_file().ok_or(MrpackError::NotModpack)?;
            if !url_ok(&file.url) {
                return Err(MrpackError::BadUrl(file.url.clone()));
            }
            let tmp = work.join(format!("troca-{}-{}.mrpack", inst.id, v.id));
            downloaded.push(tmp.clone());
            let sha512 = file.hashes.get("sha512").map(String::as_str).unwrap_or_default();
            m.download_checked(&file.url, &tmp, Algo::Sha512, sha512, file.filename.as_deref().unwrap_or_default()).await.map_err(err)?;
            packs.push((tmp, v));
        }
        let mut z = mrpack::open(&packs[0].0)?;
        let index = mrpack::read_index(&mut z)?;
        let mut old = mrpack_files(&index, &mut z)?;
        let sha1: Vec<String> = index["files"].as_array().into_iter().flatten().filter_map(|f| f["hashes"]["sha1"].as_str().map(String::from)).collect();
        old.projects = m.projects_by_sha1(&sha1).await.map_err(MrpackError::Content)?.into_values().collect();
        let mut z = mrpack::open(&packs[1].0)?;
        let index = mrpack::read_index(&mut z)?;
        let info = mrpack::describe_index(&index)?;
        let o = mrpack::ImportOptions { name: None, source: None, icon: None, url_ok, cancel, events };
        mrpack::fill(client, stage, &index, &mut z, &o).await?;
        let v = &packs[1].1;
        let patch = json!({ "mcVersion": info.mc_version, "loader": info.loader, "loaderVersion": info.loader_version,
            "source": { "kind": "modrinth", "projectId": project, "versionId": v.id, "name": name, "version": v.version_number } });
        (old, Vec::new(), patch)
    };
    (events.status)("Trocando os arquivos do modpack");
    // Bloqueado que o jogador já tem (mesmo hash) vai para a versão nova em vez de ser pedido de novo.
    let mut kept = Vec::new();
    for f in missing {
        let rel = format!("{}/{}", f.folder, f.file_name);
        let from = mrpack::join(game_dir, &rel)?;
        if from.is_file() && fs::read(&from).is_ok_and(|b| cfpack::hash_matches(&f.hash, &b)) {
            cfpack::move_file(&from, &mrpack::join(stage, &rel)?)?;
        } else {
            kept.push(f);
        }
    }
    missing = kept;
    let disabled = remove_pack(game_dir, &old, &owners(m, cf, curse, game_dir).await?)?;
    for f in &mut missing {
        f.disabled = disabled.contains(&f.project_id);
    }
    let new_owners = if disabled.is_empty() { HashMap::new() } else { owners(m, cf, curse, stage).await? };
    // Mundos, opções, servidores e capturas do jogador ficam: o do pack só entra se o jogador não tem aquele
    // mundo/captura (`saves/<mundo>`) ou arquivo de topo (`options.txt`). Calculado antes: o 1º arquivo de um
    // mundo novo cria a pasta, e os outros não podem ser pulados por isso.
    let files = mrpack::list_files(stage, "");
    let unit = |rel: &str| rel.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
    let existing: HashSet<String> = files.iter().filter(|r| is_kept(r)).map(|r| unit(r)).filter(|u| game_dir.join(u).exists()).collect();
    for rel in files {
        let dest = mrpack::join(game_dir, &rel)?;
        if is_kept(&rel) && existing.contains(&unit(&rel)) {
            continue;
        }
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
        }
        fs::rename(stage.join(&rel), &dest).map_err(io_err)?;
    }
    disable_projects(game_dir, &new_owners, &disabled)?;
    Ok(Outcome { patch, missing })
}

/// Troca o modpack para a versão `version_id` da mesma fonte: backup, tira o pack antigo (fica o do jogador),
/// põe o novo. Qualquer erro volta ao backup. CurseForge com arquivo bloqueado: fica com `.trocando` e
/// `.faltando.json` até o jogador trazer os arquivos (`take_downloads`) ou cancelar (`cancel_pending`).
#[allow(clippy::too_many_arguments)]
pub async fn switch(
    m: &Modrinth,
    cf: &CurseForge,
    client: &reqwest::Client,
    data: &Path,
    id: &str,
    version_id: &str,
    url_ok: &(dyn Fn(&str) -> bool + Sync),
    cancel: &AtomicBool,
    events: &Events<'_>,
) -> Result<Switched, MrpackError> {
    let inst = store::get(data, id).ok_or(MrpackError::NotFound)?;
    let (project, current) = inst.source.as_ref().and_then(installed_version).ok_or(MrpackError::NotModpack)?;
    if current == version_id {
        return Ok(Switched { instance: inst, missing: Vec::new() });
    }
    let (dir, game_dir) = (store::dir(data, id)?, store::game_dir(data, id)?);
    // `.trocando` desde antes do backup: queda no meio deixa a troca visível ("Cancelar"/"Voltar"), e
    // `create_new` faz a segunda troca simultânea falhar sem mexer em nada.
    let busy = || io_err("O modpack ainda está sendo instalado ou trocado de versão.");
    if dir.join(IMPORTING).exists() {
        return Err(busy());
    }
    let mark = dir.join(SWITCHING);
    fs::OpenOptions::new().write(true).create_new(true).open(&mark).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { busy() } else { io_err(e) })?;
    (events.status)("Fazendo backup do modpack");
    // Só com a fase gravada o "Cancelar" restaura: queda no meio do backup deixa a marca vazia (nada mexido).
    if let Err(e) = make_backup(data, id).and_then(|()| fs::write(&mark, BACKED_UP).map_err(io_err)) {
        let _ = fs::remove_file(&mark);
        return Err(e);
    }
    let work = store::root(data).join(".baixando");
    let stage = work.join(format!("troca-{id}"));
    let mut downloaded = Vec::new();
    let result = async {
        let t = run(m, cf, client, &inst, (&project, &current, version_id), &game_dir, &work, &stage, &mut downloaded, url_ok, cancel, events).await?;
        store::update(data, id, &t.patch)?;
        // Com arquivo faltando a marca fica com a lista; sem nada faltando a troca acabou.
        if t.missing.is_empty() {
            fs::remove_file(&mark).map_err(io_err)?;
            drop_old_backup(data, id);
        } else {
            fs::write(dir.join(PENDING), serde_json::to_vec(&t.missing).map_err(io_err)?).map_err(io_err)?;
        }
        Ok(t.missing)
    }
    .await;
    for f in &downloaded {
        let _ = fs::remove_file(f);
    }
    let _ = fs::remove_dir_all(&stage);
    match result {
        Ok(missing) => Ok(Switched { instance: store::get(data, id).ok_or(MrpackError::NotFound)?, missing }),
        Err(e) => {
            if let Err(back) = restore_backup(data, id) {
                eprintln!("[modpack] troca de {id} falhou ({e}) e o backup não voltou: {back}");
            }
            Err(e)
        }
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
    fn instance_versions_without_project_source_is_empty() {
        let r = instance_versions_of(Some(&json!({ "kind": "mrpack" })), Ok::<_, ()>(releases()), None, false);
        assert!(r.versions.is_empty() && r.installed.is_empty() && r.update.is_none() && r.backup.is_none());
        let r = instance_versions_of(None, Ok::<_, ()>(releases()), Some("v1".into()), true);
        assert!(r.versions.is_empty() && r.update.is_none() && r.backup.as_deref() == Some("v1") && r.switching);
    }

    #[test]
    fn instance_versions_network_failure_keeps_backup() {
        let src = json!({ "kind": "modrinth", "projectId": "AB", "versionId": "v2" });
        let r = instance_versions_of(Some(&src), Err("sem rede"), Some("v1".into()), false);
        assert!(r.versions.is_empty() && r.update.is_none());
        assert_eq!((r.installed.as_str(), r.backup.as_deref()), ("v2", Some("v1")));
    }

    #[test]
    fn instance_versions_lists_and_offers_update() {
        let src = json!({ "kind": "modrinth", "projectId": "AB", "versionId": "v2" });
        let r = instance_versions_of(Some(&src), Ok::<_, ()>(releases()), None, false);
        assert_eq!((r.versions.len(), r.installed.as_str()), (3, "v2"));
        assert_eq!(r.update.map(|p| p.id), Some("v3".into()));
    }

    #[test]
    fn is_switching_follows_the_mark() {
        let tmp = tempfile::tempdir().unwrap();
        let i = pack(tmp.path());
        assert!(!is_switching(tmp.path(), &i.id));
        std::fs::write(store::dir(tmp.path(), &i.id).unwrap().join(SWITCHING), b"").unwrap();
        assert!(is_switching(tmp.path(), &i.id));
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
    fn going_back_hands_the_played_folder_to_the_trash_and_keeps_it_when_that_fails() {
        for trash_works in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let d = tmp.path();
            let i = pack(d);
            make_backup(d, &i.id).unwrap();
            touch(&store::game_dir(d, &i.id).unwrap(), "saves/Novo/level.dat");
            let trash = tmp.path().join("lixeira");
            restore_backup_with(d, &i.id, &|p| if trash_works { std::fs::rename(p, &trash).map_err(|e| e.to_string()) } else { Err("sem lixeira".into()) }).unwrap();
            let kept = if trash_works {
                trash
            } else {
                std::fs::read_dir(store::dir(d, &i.id).unwrap()).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("jogo.antigo-")).unwrap()
            };
            assert!(kept.join("saves/Novo/level.dat").exists());
        }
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
        // `.old` agora é o backup anterior (a troca só o apaga quando termina), não a sobra da queda.
        let old = old_backup_dir(d, &i.id).unwrap();
        assert!(!old.join("lixo.txt").exists() && old.join("instancia.json").exists());
        drop_old_backup(d, &i.id);
        let names: Vec<String> = std::fs::read_dir(b.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, std::slice::from_ref(&i.id));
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

    // --- troca ---
    use crate::curseforge::modpack::{self as cfpack, MODPACK_CLASS};
    use crate::download::hash::{hex_of, Algo};
    use crate::download::Events;
    use crate::testserver::{serve_fn, Reply, Server};
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    /// `caminho` ou `caminho+corpo` → (status, corpo); o teste muda à vontade.
    type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

    struct Rig {
        srv: Server,
        routes: Routes,
        m: Modrinth,
        cf: CurseForge,
        client: reqwest::Client,
        data: tempfile::TempDir,
    }

    impl Rig {
        fn new() -> Rig {
            let routes: Routes = Default::default();
            let r = routes.clone();
            let srv = serve_fn(move |req| {
                let map = r.lock().unwrap();
                match map.get(&format!("{}{}", req.path, req.body)).or_else(|| map.get(&req.path)) {
                    Some((status, body)) => Reply::bytes(*status, body.clone()),
                    None => Reply::json(404, &json!({})),
                }
            });
            let m = Modrinth::with_api("test", &format!("{}/v2", srv.base)).unwrap();
            let cf = CurseForge::with_api("test", &format!("{}/api", srv.base), Some(&srv.base)).unwrap();
            let rig = Rig { srv, routes, m, cf, client: crate::download::client("6.0.0").unwrap(), data: tempfile::tempdir().unwrap() };
            rig.put("/v2/project/P1", 200, json!({ "id": "P1", "slug": "pack", "title": "Pack", "project_type": "modpack" }).to_string().into_bytes());
            rig.put("/v2/version_files", 200, b"{}".to_vec());
            rig.put("/api/v1/fingerprints/432", 200, json!({ "data": { "exactMatches": [] } }).to_string().into_bytes());
            rig
        }

        fn put(&self, key: &str, status: u16, body: Vec<u8>) {
            self.routes.lock().unwrap().insert(key.to_string(), (status, body));
        }

        fn d(&self) -> &std::path::Path {
            self.data.path()
        }

        /// Versão `id` do modpack P1 da Modrinth: `mods/<jar>` de cada jar (conteúdo `jar_body`), `config/a.toml` =
        /// `toml` e as entradas extras.
        fn mr_version(&self, id: &str, jars: &[&str], toml: &[u8], extra: &[(&str, &[u8])]) {
            let base = &self.srv.base;
            let mut files = Vec::new();
            for jar in jars {
                let body = jar_body(jar);
                files.push(json!({ "path": format!("mods/{jar}"), "hashes": { "sha1": hex_of(Algo::Sha1, &body) }, "downloads": [format!("{base}/dl/{jar}")] }));
                self.put(&format!("/dl/{jar}"), 200, body);
            }
            let index = json!({ "formatVersion": 1, "game": "minecraft", "versionId": id, "name": "Pack", "files": files,
                "dependencies": { "minecraft": "1.20.1", "fabric-loader": "0.16.0" } });
            let mut entries: Vec<(&str, &[u8])> = vec![("overrides/config/a.toml", toml)];
            entries.extend_from_slice(extra);
            let index_text = index.to_string();
            entries.push(("modrinth.index.json", index_text.as_bytes()));
            let pack = zip_bytes(&entries);
            let sha512 = hex_of(Algo::Sha512, &pack);
            self.put(&format!("/files/{id}.mrpack"), 200, pack);
            let version = json!({ "id": id, "project_id": "P1", "version_number": format!("{id}.0"), "version_type": "release", "loaders": ["fabric"],
                "files": [{ "url": format!("{base}/files/{id}.mrpack"), "filename": "p.mrpack", "primary": true, "hashes": { "sha512": sha512 } }] });
            self.put(&format!("/v2/version/{id}"), 200, version.to_string().into_bytes());
        }

        fn ok(&self) -> impl Fn(&str) -> bool + Sync + '_ {
            move |u: &str| u.starts_with(&self.srv.base)
        }

        async fn install_mr(&self, version: &str) -> String {
            let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
            let ev = Events { status: &status, progress: &progress };
            mrpack::install_from_modrinth(&self.m, &self.client, self.d(), "P1", Some(version), &self.ok(), &AtomicBool::new(false), &ev).await.unwrap().id
        }

        /// O resultado e os status; o status ganha ` [marcado]` quando `.trocando` existia naquela hora.
        async fn switch_to(&self, id: &str, version: &str) -> (Result<Switched, MrpackError>, Vec<String>) {
            let seen = Mutex::new(Vec::new());
            let mark = store::dir(self.d(), id).unwrap().join(SWITCHING);
            let status = |s: &str| seen.lock().unwrap().push(if mark.exists() { format!("{s} [marcado]") } else { s.to_string() });
            let progress = |_: crate::download::engine::Progress| {};
            let ev = Events { status: &status, progress: &progress };
            let r = switch(&self.m, &self.cf, &self.client, self.d(), id, version, &self.ok(), &AtomicBool::new(false), &ev).await;
            (r, seen.into_inner().unwrap())
        }
    }

    fn jar_body(jar: &str) -> Vec<u8> {
        format!("conteudo {jar}").into_bytes()
    }

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Todos os arquivos do modpack (jogo e registro) com o conteúdo.
    fn snapshot(d: &std::path::Path, id: &str) -> BTreeSet<(String, Vec<u8>)> {
        let dir = store::dir(d, id).unwrap();
        mrpack::list_files(&dir, "").into_iter().map(|r| (r.clone(), std::fs::read(dir.join(&r)).unwrap())).collect()
    }

    fn source(d: &std::path::Path, id: &str) -> Value {
        store::get(d, id).unwrap().source.unwrap()
    }

    #[tokio::test]
    async fn switch_modrinth_replaces_pack_files_and_keeps_player_files() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        touch(&g, "mods/meu.jar");
        touch(&g, "saves/W/level.dat");
        let (r, status) = rig.switch_to(&id, "v2").await;
        let done = r.unwrap();
        assert!(done.missing.is_empty());
        assert!(g.join("mods/a-2.jar").exists() && g.join("mods/meu.jar").exists() && g.join("saves/W/level.dat").exists());
        assert!(!g.join("mods/a-1.jar").exists());
        assert_eq!(std::fs::read(g.join("config/a.toml")).unwrap(), b"v2");
        assert_eq!(source(rig.d(), &id)["versionId"], "v2");
        assert_eq!(source(rig.d(), &id)["version"], "v2.0");
        assert_eq!(done.instance, store::get(rig.d(), &id).unwrap());
        assert!(backup_dir(rig.d(), &id).unwrap().join(store::META).exists());
        // `.trocando` existe desde antes do backup até o fim: queda no meio deixa a troca visível para "Voltar".
        assert!(status.contains(&"Fazendo backup do modpack [marcado]".to_string()) && status.contains(&"Trocando os arquivos do modpack [marcado]".to_string()), "{status:?}");
        assert!(!store::dir(rig.d(), &id).unwrap().join(SWITCHING).exists(), "sem nada faltando a marca sai");
        let left = std::fs::read_dir(store::root(rig.d()).join(".baixando")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0, "nada sobra em .baixando");
    }

    #[tokio::test]
    async fn switch_keeps_player_options_over_pack_override() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[("overrides/options.txt", b"do pack")]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        std::fs::write(g.join("options.txt"), b"do jogador").unwrap();
        rig.switch_to(&id, "v2").await.0.unwrap();
        assert_eq!(std::fs::read(g.join("options.txt")).unwrap(), b"do jogador");
    }

    #[tokio::test]
    async fn switch_restores_everything_when_download_fails() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        touch(&g, "mods/meu.jar");
        touch(&g, "saves/W/level.dat");
        rig.put("/dl/a-2.jar", 500, Vec::new());
        let before = snapshot(rig.d(), &id);
        assert!(rig.switch_to(&id, "v2").await.0.is_err());
        assert_eq!(snapshot(rig.d(), &id), before);
        let left = std::fs::read_dir(store::root(rig.d()).join(".baixando")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0, "sem troca-* nem arquivos baixados");
    }

    #[tokio::test]
    async fn switch_restores_files_already_removed_when_move_fails() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[("overrides/config/b.toml", b"pack")]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        // Pasta do jogador onde o pack novo quer pôr um arquivo: o mover falha depois que `a-1.jar` já saiu.
        touch(&g, "config/b.toml/meu.txt");
        let before = snapshot(rig.d(), &id);
        assert!(rig.switch_to(&id, "v2").await.0.is_err());
        assert_eq!(snapshot(rig.d(), &id), before);
        assert!(g.join("mods/a-1.jar").exists());
    }

    #[test]
    fn cancel_pending_restores_interrupted_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        // Queda no meio da troca: `.trocando` sem `.faltando.json`, jogo pela metade.
        let g = store::game_dir(d, &i.id).unwrap();
        std::fs::remove_file(g.join("mods/a.jar")).unwrap();
        store::update(d, &i.id, &json!({ "source": { "kind": "modrinth", "projectId": "P1", "versionId": "v2", "version": "2.0" } })).unwrap();
        std::fs::write(store::dir(d, &i.id).unwrap().join(SWITCHING), b"backup").unwrap();
        touch(&g, "mods/manual.jar");
        cfpack::cancel_with(d, &i.id, &|p| std::fs::rename(p, d.join("trash")).map_err(|e| e.to_string())).unwrap();
        assert!(d.join("trash/mods/manual.jar").exists());
        assert!(g.join("mods/a.jar").exists());
        assert_eq!(source(d, &i.id)["versionId"], "v1");
        assert!(!store::dir(d, &i.id).unwrap().join(SWITCHING).exists());
    }

    #[test]
    fn cancel_pending_with_empty_mark_keeps_game_and_ignores_old_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        // Queda durante o backup novo: a marca ficou vazia e o backup que existe é o de antes.
        let g = store::game_dir(d, &i.id).unwrap();
        touch(&g, "saves/W/progresso.dat");
        let mark = store::dir(d, &i.id).unwrap().join(SWITCHING);
        std::fs::write(&mark, b"").unwrap();
        cfpack::cancel_pending(d, &i.id).unwrap();
        assert!(g.join("saves/W/progresso.dat").exists(), "o jogo de agora fica");
        assert!(!mark.exists());
    }

    #[test]
    fn cancel_pending_with_empty_mark_and_no_backup_just_clears_it() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        let mark = store::dir(d, &i.id).unwrap().join(SWITCHING);
        std::fs::write(&mark, b"").unwrap();
        cfpack::cancel_pending(d, &i.id).unwrap();
        assert!(!mark.exists());
        assert!(store::game_dir(d, &i.id).unwrap().join("mods/a.jar").exists());
    }

    #[tokio::test]
    async fn switch_does_not_add_pack_files_to_existing_world() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[("overrides/saves/W/region/r.0.0.mca", b"do pack"), ("overrides/saves/Novo/level.dat", b"do pack")]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        touch(&g, "saves/W/level.dat");
        rig.switch_to(&id, "v2").await.0.unwrap();
        assert!(!g.join("saves/W/region/r.0.0.mca").exists(), "mundo do jogador não recebe arquivo do pack");
        assert!(g.join("saves/Novo/level.dat").exists(), "mundo que o jogador não tem entra");
    }

    #[tokio::test]
    async fn switch_adds_every_file_of_new_world() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[("overrides/saves/Novo/level.dat", b"do pack"), ("overrides/saves/Novo/region/r.0.0.mca", b"do pack")]);
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        rig.switch_to(&id, "v2").await.0.unwrap();
        assert!(g.join("saves/Novo/level.dat").exists() && g.join("saves/Novo/region/r.0.0.mca").exists(), "mundo novo entra inteiro");
    }

    #[tokio::test]
    async fn failed_second_switch_keeps_backup_of_first_version() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[]);
        rig.mr_version("v3", &["a-3.jar"], b"v3", &[]);
        let id = rig.install_mr("v1").await;
        rig.switch_to(&id, "v2").await.0.unwrap();
        assert_eq!(backup_version(rig.d(), &id).as_deref(), Some("v1.0"));
        assert!(!old_backup_dir(rig.d(), &id).unwrap().exists(), "troca que terminou não guarda o backup anterior");
        rig.put("/dl/a-3.jar", 500, Vec::new());
        assert!(rig.switch_to(&id, "v3").await.0.is_err());
        assert_eq!(source(rig.d(), &id)["versionId"], "v2");
        assert_eq!(backup_version(rig.d(), &id).as_deref(), Some("v1.0"), "ainda dá para voltar à v1");
    }

    #[test]
    fn cancel_of_second_switch_keeps_first_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        drop_old_backup(d, &i.id);
        store::update(d, &i.id, &json!({ "source": { "kind": "modrinth", "projectId": "P1", "versionId": "v2", "version": "2.0" } })).unwrap();
        // Segunda troca, cancelada depois do backup.
        make_backup(d, &i.id).unwrap();
        std::fs::write(store::dir(d, &i.id).unwrap().join(SWITCHING), BACKED_UP).unwrap();
        cfpack::cancel_pending(d, &i.id).unwrap();
        assert_eq!(source(d, &i.id)["version"], "2.0");
        assert_eq!(backup_version(d, &i.id).as_deref(), Some("1.0"));
        // O voltar normal (sem troca pendente) segue apagando o backup.
        restore_backup(d, &i.id).unwrap();
        assert_eq!(source(d, &i.id)["version"], "1.0");
        assert_eq!(backup_version(d, &i.id), None);
        assert!(!old_backup_dir(d, &i.id).unwrap().exists());
    }

    #[test]
    fn cancel_pending_with_backup_phase_but_no_backup_clears_marks() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        let dir = store::dir(d, &i.id).unwrap();
        std::fs::write(dir.join(SWITCHING), BACKED_UP).unwrap();
        std::fs::write(dir.join(PENDING), b"[]").unwrap();
        cfpack::cancel_pending(d, &i.id).unwrap();
        assert!(!dir.join(SWITCHING).exists() && !dir.join(PENDING).exists());
        assert!(store::game_dir(d, &i.id).unwrap().join("mods/a.jar").exists());
    }

    #[test]
    fn restore_finishes_when_crash_left_old_game_after_swap() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let dir = store::dir(d, &i.id).unwrap();
        let back = backup_dir(d, &i.id).unwrap();
        store::update(d, &i.id, &json!({ "source": { "kind": "modrinth", "projectId": "P1", "versionId": "v2", "version": "2.0" } })).unwrap();
        // Restaurar anterior caiu depois de trocar o jogo e o registro, antes de arrumar `jogo.antigo`.
        std::fs::rename(dir.join("jogo"), dir.join("jogo.antigo")).unwrap();
        std::fs::rename(back.join("jogo"), dir.join("jogo")).unwrap();
        std::fs::copy(back.join(store::META), dir.join(store::META)).unwrap();
        std::fs::write(dir.join(SWITCHING), BACKED_UP).unwrap();
        restore_backup(d, &i.id).unwrap();
        assert_eq!(source(d, &i.id)["version"], "1.0");
        assert!(!dir.join("jogo.antigo").exists() && !back.exists() && !dir.join(SWITCHING).exists());
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("jogo.antigo-")), "o jogo de antes fica guardado");
    }

    #[test]
    fn restore_refuses_old_game_left_before_swap() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let i = pack(d);
        make_backup(d, &i.id).unwrap();
        let dir = store::dir(d, &i.id).unwrap();
        store::update(d, &i.id, &json!({ "source": { "kind": "modrinth", "projectId": "P1", "versionId": "v2", "version": "2.0" } })).unwrap();
        touch(&dir, "jogo.antigo/x");
        assert!(restore_backup(d, &i.id).is_err());
        assert!(dir.join("jogo/mods/a.jar").exists() && backup_dir(d, &i.id).unwrap().join("jogo").exists());
    }

    #[tokio::test]
    async fn switch_fails_clearly_when_installed_version_is_gone() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[]);
        let id = rig.install_mr("v1").await;
        rig.put("/v2/version/v1", 404, b"{}".to_vec());
        let e = rig.switch_to(&id, "v2").await.0.err().unwrap();
        assert_eq!(e.to_string(), GONE);
        assert_eq!(source(rig.d(), &id)["versionId"], "v1");
    }

    #[tokio::test]
    async fn switch_cf_fails_clearly_when_installed_file_is_gone() {
        let rig = cf_rig();
        let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let id = cfpack::install(&rig.cf, &rig.m, &rig.client, rig.d(), "cf:900", Some(9001), &AtomicBool::new(false), &ev).await.unwrap().instance.id;
        rig.put(r#"/api/v1/mods/files{"fileIds":[9001]}"#, 200, json!({ "data": [] }).to_string().into_bytes());
        let e = rig.switch_to(&id, "9002").await.0.err().unwrap();
        assert_eq!(e.to_string(), GONE);
    }

    #[tokio::test]
    async fn switch_takes_updated_pack_mod_and_keeps_disabled_project_off() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar", "b-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar", "b-2.jar"], b"v2", &[]);
        let owner = |project: &str| json!({ "id": format!("ver-{project}"), "project_id": project, "version_number": "1", "files": [] });
        let sha1 = |jar: &str| hex_of(Algo::Sha1, &jar_body(jar));
        let found = json!({ sha1("a-1.jar"): owner("PA"), sha1("a-1.1.jar"): owner("PA"), sha1("a-2.jar"): owner("PA"),
            sha1("b-1.jar"): owner("PB"), sha1("b-2.jar"): owner("PB") });
        rig.put("/v2/version_files", 200, found.to_string().into_bytes());
        let id = rig.install_mr("v1").await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        // O jogador atualizou o `a` (outro nome, mesmo projeto) e desligou o `b`.
        std::fs::remove_file(g.join("mods/a-1.jar")).unwrap();
        std::fs::write(g.join("mods/a-1.1.jar"), jar_body("a-1.1.jar")).unwrap();
        std::fs::rename(g.join("mods/b-1.jar"), g.join("mods/b-1.jar.disabled")).unwrap();
        rig.switch_to(&id, "v2").await.0.unwrap();
        assert!(!g.join("mods/a-1.1.jar").exists() && g.join("mods/a-2.jar").exists());
        assert!(!g.join("mods/b-1.jar.disabled").exists());
        assert!(g.join("mods/b-2.jar.disabled").exists() && !g.join("mods/b-2.jar").exists(), "projeto desligado entra desligado");
    }

    #[tokio::test]
    async fn switch_to_older_version_works() {
        let rig = Rig::new();
        rig.mr_version("v1", &["a-1.jar"], b"v1", &[]);
        rig.mr_version("v2", &["a-2.jar"], b"v2", &[]);
        let id = rig.install_mr("v2").await;
        rig.switch_to(&id, "v1").await.0.unwrap();
        assert_eq!(source(rig.d(), &id)["versionId"], "v1");
        let g = store::game_dir(rig.d(), &id).unwrap();
        assert!(g.join("mods/a-1.jar").exists() && !g.join("mods/a-2.jar").exists());
    }

    const LIB: &[u8] = b"biblioteca liberada";
    const CLOSED: &[u8] = b"mod fechado para launchers";

    fn cf_file(base: &str, id: u64, mod_id: u64, name: &str, body: &[u8], url: bool) -> Value {
        json!({ "id": id, "modId": mod_id, "fileName": name, "displayName": name, "isAvailable": true, "releaseType": 1,
                "fileDate": "2026-11-01T00:00:00Z", "hashes": [{ "value": hex_of(Algo::Sha1, body), "algo": 1 }],
                "fileFingerprint": crate::curseforge::fingerprint(body), "downloadUrl": if url { json!(format!("{base}/dl/{name}")) } else { Value::Null } })
    }

    /// CurseForge com o modpack 900: arquivo 9001 (só a lib 10) e 9002 (lib 10 e o mod bloqueado 20).
    fn cf_rig() -> Rig {
        let rig = Rig::new();
        let base = rig.srv.base.clone();
        let data = |v: Value| json!({ "data": v }).to_string().into_bytes();
        let manifest = |files: Value| json!({ "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.2.0", "primary": true }] },
            "manifestType": "minecraftModpack", "name": "Pack", "version": "1.0", "files": files, "overrides": "overrides" }).to_string();
        let v1 = zip_bytes(&[("manifest.json", manifest(json!([{ "projectID": 1, "fileID": 10 }])).as_bytes())]);
        let v2 = zip_bytes(&[("manifest.json", manifest(json!([{ "projectID": 1, "fileID": 10 }, { "projectID": 2, "fileID": 20 }])).as_bytes())]);
        rig.put("/api/v1/mods/900", 200, data(json!({ "id": 900, "name": "Pack Teste", "slug": "pack-teste", "classId": MODPACK_CLASS, "logo": null })));
        rig.put(r#"/api/v1/mods/files{"fileIds":[9001]}"#, 200, data(json!([cf_file(&base, 9001, 900, "pack1.zip", &v1, true)])));
        rig.put(r#"/api/v1/mods/files{"fileIds":[9002]}"#, 200, data(json!([cf_file(&base, 9002, 900, "pack2.zip", &v2, true)])));
        rig.put("/api/v1/mods/files", 200, data(json!([cf_file(&base, 10, 1, "lib.jar", LIB, true), cf_file(&base, 20, 2, "fechado.jar", CLOSED, false)])));
        rig.put("/api/v1/mods", 200, data(json!([{ "id": 1, "name": "Lib", "slug": "lib", "classId": 6 }, { "id": 2, "name": "Fechado", "slug": "fechado", "classId": 6 }])));
        rig.put("/dl/pack1.zip", 200, v1);
        // 9003: mesmos arquivos do 9002 (troca entre duas versões que têm o mod bloqueado).
        rig.put(r#"/api/v1/mods/files{"fileIds":[9003]}"#, 200, data(json!([cf_file(&base, 9003, 900, "pack3.zip", &v2, true)])));
        rig.put("/dl/pack3.zip", 200, v2.clone());
        rig.put("/dl/pack2.zip", 200, v2);
        rig.put("/dl/lib.jar", 200, LIB.to_vec());
        rig
    }

    /// Instala o 9001 e troca para o 9002, que fica esperando o mod bloqueado.
    async fn cf_switched() -> (Rig, String, Switched) {
        let rig = cf_rig();
        let (status, progress) = (|_: &str| {}, |_: crate::download::engine::Progress| {});
        let ev = Events { status: &status, progress: &progress };
        let id = cfpack::install(&rig.cf, &rig.m, &rig.client, rig.d(), "cf:900", Some(9001), &AtomicBool::new(false), &ev).await.unwrap().instance.id;
        let done = rig.switch_to(&id, "9002").await.0.unwrap();
        (rig, id, done)
    }

    #[tokio::test]
    async fn switch_curseforge_with_blocked_file_waits_and_stays_listed() {
        let (rig, id, done) = cf_switched().await;
        assert_eq!(done.missing.len(), 1);
        assert!(store::list(rig.d()).iter().any(|i| i.id == id), "continua na lista");
        assert_eq!(cfpack::pending(rig.d(), &id).len(), 1);
        assert!(store::dir(rig.d(), &id).unwrap().join(SWITCHING).exists());
        assert!(cfpack::pending_installs(rig.d()).is_empty(), "troca não aparece como instalação pendente");
        assert_eq!(source(rig.d(), &id)["fileId"], 9002);
        // Troca em andamento: outra é recusada sem mexer em nada, nem no backup.
        let back = backup_dir(rig.d(), &id).unwrap();
        let (before, back_before) = (snapshot(rig.d(), &id), mrpack::list_files(&back, "").into_iter().map(|r| (r.clone(), std::fs::read(back.join(&r)).unwrap())).collect::<Vec<_>>());
        assert!(rig.switch_to(&id, "9001").await.0.is_err());
        assert_eq!(snapshot(rig.d(), &id), before);
        let back_after: Vec<_> = mrpack::list_files(&back, "").into_iter().map(|r| (r.clone(), std::fs::read(back.join(&r)).unwrap())).collect();
        assert_eq!(back_after, back_before);
    }

    #[tokio::test]
    async fn cancel_pending_of_switch_restores_backup() {
        let (rig, id, _) = cf_switched().await;
        cfpack::cancel_pending(rig.d(), &id).unwrap();
        let dir = store::dir(rig.d(), &id).unwrap();
        assert!(dir.exists());
        assert_eq!(source(rig.d(), &id)["fileId"], 9001);
        assert!(!dir.join(SWITCHING).exists() && !dir.join(PENDING).exists());
    }

    #[tokio::test]
    async fn take_downloads_finishes_switch() {
        let (rig, id, _) = cf_switched().await;
        let downloads = tempfile::tempdir().unwrap();
        std::fs::write(downloads.path().join("fechado.jar"), CLOSED).unwrap();
        assert!(cfpack::take_downloads(rig.d(), &id, downloads.path()).unwrap().is_empty());
        let dir = store::dir(rig.d(), &id).unwrap();
        assert!(!dir.join(SWITCHING).exists() && !dir.join(PENDING).exists());
        assert_eq!(std::fs::read(store::game_dir(rig.d(), &id).unwrap().join("mods/fechado.jar")).unwrap(), CLOSED);
        assert!(store::list(rig.d()).iter().any(|i| i.id == id));
    }

    /// 9001 → 9002 com o mod bloqueado já entregue pela pasta Downloads.
    async fn cf_on_9002() -> (Rig, String) {
        let (rig, id, _) = cf_switched().await;
        let downloads = tempfile::tempdir().unwrap();
        std::fs::write(downloads.path().join("fechado.jar"), CLOSED).unwrap();
        assert!(cfpack::take_downloads(rig.d(), &id, downloads.path()).unwrap().is_empty());
        (rig, id)
    }

    #[tokio::test]
    async fn switch_cf_reuses_blocked_file_the_player_has() {
        let (rig, id) = cf_on_9002().await;
        let done = rig.switch_to(&id, "9003").await.0.unwrap();
        assert!(done.missing.is_empty(), "o arquivo certo já está no jogo: não pede de novo");
        assert_eq!(std::fs::read(store::game_dir(rig.d(), &id).unwrap().join("mods/fechado.jar")).unwrap(), CLOSED);
        assert!(!store::dir(rig.d(), &id).unwrap().join(SWITCHING).exists());
    }

    #[tokio::test]
    async fn blocked_file_of_disabled_project_arrives_disabled() {
        let (rig, id) = cf_on_9002().await;
        let g = store::game_dir(rig.d(), &id).unwrap();
        std::fs::rename(g.join("mods/fechado.jar"), g.join("mods/fechado.jar.disabled")).unwrap();
        let file = cf_file(&rig.srv.base, 20, 2, "fechado.jar", CLOSED, false);
        rig.put("/api/v1/fingerprints/432", 200, json!({ "data": { "exactMatches": [{ "id": 2, "file": file }] } }).to_string().into_bytes());
        let done = rig.switch_to(&id, "9003").await.0.unwrap();
        assert_eq!(done.missing.len(), 1);
        assert!(done.missing[0].disabled && done.missing[0].project_id == "cf:2");
        assert!(old_backup_dir(rig.d(), &id).unwrap().exists(), "troca pendente guarda o backup anterior");
        let downloads = tempfile::tempdir().unwrap();
        std::fs::write(downloads.path().join("fechado.jar"), CLOSED).unwrap();
        assert!(cfpack::take_downloads(rig.d(), &id, downloads.path()).unwrap().is_empty());
        assert!(g.join("mods/fechado.jar.disabled").exists() && !g.join("mods/fechado.jar").exists(), "projeto desligado chega desligado");
        assert!(!old_backup_dir(rig.d(), &id).unwrap().exists(), "troca completa apaga o backup anterior");
    }
}
