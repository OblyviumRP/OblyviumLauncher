//! A parte com rede da aba de conteúdo (`contentmanager.js:205-325`): reconhecer os arquivos na Modrinth e no
//! CurseForge, achar atualizações, e saber o que o perfil e o modpack já têm.

use super::{active_shader, enabled_resource_packs, folder, list_files, one_name, set_active_shader, set_enabled, set_enabled_resource_packs, Code, ContentError, Kind, LocalFile};
use crate::curseforge::{self, CurseForge};
use crate::distro::files::local_path;
use crate::distro::{Module, Server};
use crate::download::hash::Algo;
use crate::modrinth::{Modrinth, Project, Target, Version};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRef {
    /// Id da Modrinth ou `cf:<id>`.
    pub id: String,
    pub slug: String,
    pub title: String,
    pub icon_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionRef {
    pub id: String,
    pub number: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Described {
    pub file: LocalFile,
    pub project: Option<ProjectRef>,
    pub version: Option<VersionRef>,
}

impl Described {
    /// O título da 5.x: o do projeto, senão o nome sem `.disabled` e sem `.jar`/`.zip`.
    pub fn title(&self) -> String {
        if let Some(p) = &self.project {
            return p.title.clone();
        }
        let n = self.file.file_name.strip_suffix(super::DISABLED).unwrap_or(&self.file.file_name);
        n.strip_suffix(".jar").or_else(|| n.strip_suffix(".zip")).unwrap_or(n).to_string()
    }
}

fn io_err(e: io::Error, what: &Path) -> ContentError {
    ContentError::io(&e, what)
}

/// Todos os arquivos dos três tipos, ligados ou não.
pub fn list_all(game_dir: &Path) -> Result<Vec<LocalFile>, ContentError> {
    let mut all = Vec::new();
    for kind in Kind::ALL {
        all.extend(list_files(game_dir, kind).map_err(|e| io_err(e, &folder(game_dir, kind)))?);
    }
    Ok(all)
}

/// Versões reconhecidas pela Modrinth e os projetos delas, por id.
pub(crate) async fn modrinth_projects(m: &Modrinth, paths: &[PathBuf]) -> Result<(HashMap<PathBuf, Version>, HashMap<String, Project>), ContentError> {
    let versions = m.identify_files(paths).await?;
    let mut ids: Vec<String> = Vec::new();
    for v in versions.values() {
        if !ids.contains(&v.project_id) {
            ids.push(v.project_id.clone());
        }
    }
    let by_id = m.projects(&ids).await?.into_iter().map(|p| (p.id.clone(), p)).collect();
    Ok((versions, by_id))
}

/// `list_files` com os dados da Modrinth e, para o que ela não conhece, do CurseForge. Funciona sem rede: cada fonte
/// que falha só deixa os arquivos sem projeto.
pub async fn describe(m: &Modrinth, cf: &CurseForge, game_dir: &Path, kind: Kind) -> Result<Vec<Described>, ContentError> {
    let files = list_files(game_dir, kind).map_err(|e| io_err(e, &folder(game_dir, kind)))?;
    let mut out: Vec<Described> = files.into_iter().map(|file| Described { file, project: None, version: None }).collect();
    if out.is_empty() {
        return Ok(out);
    }
    let paths: Vec<PathBuf> = out.iter().map(|d| d.file.path.clone()).collect();
    match modrinth_projects(m, &paths).await {
        Ok((versions, by_id)) => {
            for d in &mut out {
                let Some(v) = versions.get(&d.file.path) else { continue };
                let Some(p) = by_id.get(&v.project_id) else { continue };
                d.project = Some(ProjectRef {
                    id: p.id.clone(),
                    slug: p.slug.clone(),
                    title: p.title.clone(),
                    icon_url: p.rest.get("icon_url").and_then(|i| i.as_str()).map(str::to_string),
                });
                d.version = Some(VersionRef { id: v.id.clone(), number: v.version_number.clone() });
            }
        }
        Err(e) => eprintln!("[conteudo] a Modrinth não descreveu o conteúdo: {e}"),
    }
    let rest: Vec<PathBuf> = out.iter().filter(|d| d.project.is_none()).map(|d| d.file.path.clone()).collect();
    if !rest.is_empty() {
        match cf.identify_files(&rest).await {
            Ok(found) => {
                for d in out.iter_mut().filter(|d| d.project.is_none()) {
                    let Some(x) = found.get(&d.file.path) else { continue };
                    d.project = Some(ProjectRef {
                        id: curseforge::to_id(x.project["id"].as_u64().unwrap_or_default()),
                        slug: x.project["slug"].as_str().unwrap_or_default().to_string(),
                        title: x.project["name"].as_str().unwrap_or_default().to_string(),
                        icon_url: x.project["logo"]["thumbnailUrl"].as_str().map(str::to_string),
                    });
                    d.version = Some(VersionRef { id: x.file.id.to_string(), number: x.file.display_name.clone() });
                }
            }
            Err(e) => eprintln!("[conteudo] o CurseForge não descreveu o conteúdo: {e}"),
        }
    }
    Ok(out)
}

/// Um item da aba de conteúdo, com a versão nova da Modrinth quando há.
#[derive(Clone, Debug)]
pub struct Listed {
    pub described: Described,
    pub update: Option<Version>,
}

/// O `listContent` da 5.x: `describe` e as atualizações dos arquivos que a Modrinth reconheceu (mod no vanilla não
/// procura). Sem Modrinth, a lista vem sem atualizações.
pub async fn list_with_updates(m: &Modrinth, cf: &CurseForge, game_dir: &Path, kind: Kind, target: &Target) -> Result<Vec<Listed>, ContentError> {
    let files = describe(m, cf, game_dir, kind).await?;
    let recognised: Vec<(PathBuf, Kind)> =
        files.iter().filter(|d| d.project.as_ref().is_some_and(|p| !curseforge::is_id(&p.id))).map(|d| (d.file.path.clone(), kind)).collect();
    let mut updates = HashMap::new();
    if !recognised.is_empty() && !(kind == Kind::Mod && target.loader.is_none()) {
        updates = m.check_updates(&recognised, target).await.unwrap_or_default();
    }
    Ok(files.into_iter().map(|d| Listed { update: updates.remove(&d.file.path), described: d }).collect())
}

/// Ids de projeto de tudo que está no perfil, ligado ou não: ids da Modrinth, `slug:<slug>` de cada um e `cf:<id>`
/// do que só o CurseForge conhece. Como na 5.x, a Modrinth fora do ar faz falhar; o resto é engolido.
pub async fn installed_projects(m: &Modrinth, cf: &CurseForge, game_dir: &Path) -> Result<HashSet<String>, ContentError> {
    let files: Vec<PathBuf> = list_all(game_dir)?.into_iter().map(|f| f.path).collect();
    let versions = m.identify_files(&files).await?;
    let mut ids: HashSet<String> = versions.values().map(|v| v.project_id.clone()).collect();
    let list: Vec<String> = ids.iter().cloned().collect();
    match m.projects(&list).await {
        Ok(projects) => {
            ids.extend(projects.iter().map(|p| format!("slug:{}", p.slug.to_lowercase())));
            let rest: Vec<PathBuf> = files.iter().filter(|f| !versions.contains_key(*f)).cloned().collect();
            match cf.project_ids(&rest).await {
                Ok(more) => ids.extend(more),
                Err(e) => eprintln!("[conteudo] o CurseForge não identificou o conteúdo: {e}"),
            }
        }
        Err(e) => eprintln!("[conteudo] o CurseForge não identificou o conteúdo: {e}"),
    }
    Ok(ids)
}

/// Atualiza um arquivo pela Modrinth e mantém o pack ligado e o shader ativo com o nome novo. Devolve o nome novo.
pub async fn update_file(m: &Modrinth, game_dir: &Path, kind: Kind, file_name: &str, version: &Version) -> Result<String, ContentError> {
    let file_name = one_name(file_name)?;
    let packs = if kind == Kind::ResourcePack { enabled_resource_packs(game_dir).map_err(|e| io_err(e, game_dir))? } else { Vec::new() };
    let was_active = kind == Kind::Shader && active_shader(game_dir).map_err(|e| io_err(e, game_dir))?.as_deref() == Some(file_name);
    let next = m.update(&folder(game_dir, kind).join(file_name), version, kind).await?;
    if packs.iter().any(|n| n == file_name) {
        let renamed: Vec<String> = packs.iter().map(|n| if n == file_name { next.clone() } else { n.clone() }).collect();
        set_enabled_resource_packs(game_dir, &renamed).map_err(|e| io_err(e, game_dir))?;
    }
    if was_active {
        set_active_shader(game_dir, Some(&next)).map_err(|e| io_err(e, game_dir))?;
    }
    Ok(next)
}

/// Os projetos dos mods do modpack, por `servidor@versão da distribuição`. Uma por processo, na casca.
#[derive(Default)]
pub struct PackCache(Mutex<HashMap<String, HashSet<String>>>);

fn pack_mods<'a>(modules: &'a [Module], out: &mut Vec<&'a Module>) {
    for m in modules {
        if m.kind == "ForgeMod" || m.kind == "FabricMod" {
            out.push(m);
        }
        pack_mods(&m.sub_modules, out);
    }
}

/// O `getModpackProjects` da 5.x: ids da Modrinth, `slug:` e `cf:` dos mods que o modpack já traz (instalar de novo
/// carregaria o mesmo mod duas vezes). Com `download`, os mods do pack que faltam no disco são baixados antes
/// (conferidos pelo MD5 da distribuição). Só fica no cache quando nenhum faltava.
pub async fn modpack_projects(
    m: &Modrinth,
    cf: &CurseForge,
    server: &Server,
    common: &Path,
    game_dir: &Path,
    download: bool,
    cache: &PackCache,
) -> Result<HashSet<String>, ContentError> {
    let key = format!("{}@{}", server.id(), server.raw["version"].as_str().unwrap_or_default());
    if let Some(hit) = cache.0.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return Ok(hit.clone());
    }
    let mut mods = Vec::new();
    pack_mods(&server.modules, &mut mods);
    let (mut files, mut missing) = (Vec::new(), Vec::new());
    for md in mods {
        let Some(p) = local_path(md, common, game_dir) else { continue };
        if p.exists() {
            files.push(p);
        } else {
            missing.push((md, p));
        }
    }
    if download {
        for (md, p) in missing.drain(..) {
            let Some(a) = &md.artifact else {
                return Err(ContentError::new(Code::Unavailable, format!("{}: no artifact url", md.id)));
            };
            let label = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            m.download_checked(&a.url, &p, Algo::Md5, a.md5.as_deref().unwrap_or(""), &label).await?;
            files.push(p);
        }
    }
    let (versions, by_id) = modrinth_projects(m, &files).await?;
    let mut set: HashSet<String> = versions.values().map(|v| v.project_id.clone()).collect();
    set.extend(by_id.values().map(|p| format!("slug:{}", p.slug.to_lowercase())));
    let unknown: Vec<PathBuf> = files.iter().filter(|f| !versions.contains_key(*f)).cloned().collect();
    match cf.project_ids(&unknown).await {
        Ok(more) => set.extend(more),
        Err(e) => eprintln!("[conteudo] o modpack não foi identificado fora da Modrinth: {e}"),
    }
    if missing.is_empty() {
        cache.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key, set.clone());
    }
    Ok(set)
}

/// Um arquivo ligado cujo projeto a staff proibiu.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BlockedItem {
    pub file_name: String,
    pub kind: Kind,
    pub title: String,
}

/// Arquivos ligados de projetos proibidos. O que nenhuma das fontes reconhece não tem como ser conferido e fica.
/// A Modrinth fora do ar faz falhar (quem chama decide); o CurseForge fora do ar só deixa os dele sem conferir.
pub async fn find_blocked(m: &Modrinth, cf: &CurseForge, game_dir: &Path, blocklist: &HashSet<String>) -> Result<Vec<BlockedItem>, ContentError> {
    if blocklist.is_empty() {
        return Ok(Vec::new());
    }
    let files: Vec<LocalFile> = list_all(game_dir)?.into_iter().filter(|f| f.enabled).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let paths: Vec<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
    let (versions, by_id) = modrinth_projects(m, &paths).await?;
    let mut found = Vec::new();
    for f in &files {
        let Some(p) = versions.get(&f.path).and_then(|v| by_id.get(&v.project_id)) else { continue };
        if crate::modrinth::is_blocked(blocklist, Some(p.id.as_str()), Some(p.slug.as_str())) {
            found.push(BlockedItem { file_name: f.file_name.clone(), kind: f.kind, title: p.title.clone() });
        }
    }
    let rest: Vec<&LocalFile> = files.iter().filter(|f| !versions.contains_key(&f.path)).collect();
    if !rest.is_empty() {
        let paths: Vec<PathBuf> = rest.iter().map(|f| f.path.clone()).collect();
        match cf.identify_files(&paths).await {
            Ok(cf_found) => {
                for f in rest {
                    let Some(x) = cf_found.get(&f.path) else { continue };
                    if curseforge::is_blocked(blocklist, &x.project) {
                        found.push(BlockedItem { file_name: f.file_name.clone(), kind: f.kind, title: x.project["name"].as_str().unwrap_or_default().to_string() });
                    }
                }
            }
            Err(e) => eprintln!("[conteudo] o CurseForge não conferiu o conteúdo: {e}"),
        }
    }
    Ok(found)
}

/// O `disableBlockedContent` da 5.x: desliga o que `find_blocked` achar e devolve o que conseguiu desligar.
/// Sem Modrinth, a conferência é pulada inteira (fail-open, como a 5.x).
pub async fn disable_blocked(m: &Modrinth, cf: &CurseForge, game_dir: &Path, blocklist: &HashSet<String>) -> Vec<BlockedItem> {
    disable_blocked_with(m, cf, game_dir, blocklist, &crate::instance::move_to_trash).await
}

/// Diferença da 5.x: um `<mod>.disabled` que já existe não segura o mod proibido ligado (a 5.x desistia e o jogo
/// abria com ele). O que estava no caminho vai para a lixeira e o mod é desligado.
pub async fn disable_blocked_with(
    m: &Modrinth,
    cf: &CurseForge,
    game_dir: &Path,
    blocklist: &HashSet<String>,
    trash: &(dyn Fn(&Path) -> Result<(), String> + Sync),
) -> Vec<BlockedItem> {
    let found = match find_blocked(m, cf, game_dir, blocklist).await {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[conteudo] não deu para conferir o conteúdo contra a lista de bloqueio: {e}");
            return Vec::new();
        }
    };
    let mut disabled = Vec::new();
    for item in found {
        let mut done = set_enabled(game_dir, item.kind, &item.file_name, false).map(|_| ()).map_err(|e| e.to_string());
        if done.is_err() && item.kind == Kind::Mod {
            let stale = folder(game_dir, Kind::Mod).join(format!("{}{}", item.file_name, super::DISABLED));
            if stale.exists() {
                eprintln!("[conteudo] {} estava no caminho do mod proibido; indo para a lixeira", stale.display());
                done = trash(&stale).and_then(|_| set_enabled(game_dir, item.kind, &item.file_name, false).map(|_| ()).map_err(|e| e.to_string()));
            }
        }
        match done {
            Ok(()) => disabled.push(item),
            Err(e) => eprintln!("[conteudo] não desligou {} proibido: {e}", item.file_name),
        }
    }
    disabled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curseforge::fake as cf_fake;
    use crate::distro::Distribution;
    use crate::download::hash::hex_of;
    use crate::modrinth::fake as mr_fake;
    use crate::profile_content::tests::game;
    use serde_json::json;
    use std::fs;

    fn mr(fake: &mr_fake::Fake) -> Modrinth {
        Modrinth::with_api("test", &fake.api()).unwrap()
    }

    /// CurseForge fora do ar: o que depende dele é engolido.
    fn cf_down() -> CurseForge {
        CurseForge::with_api("test", &crate::testserver::dead_base(), None).unwrap()
    }

    fn forge() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    /// A versão da Modrinth falsa que serve `name` com o sha512 certo.
    fn serving(fake: &mr_fake::Fake, name: &str) -> Version {
        serde_json::from_value(json!({
            "id": "v", "project_id": "P", "version_number": "1.0",
            "files": [{ "url": format!("{}/files/{name}", fake.base()), "filename": name, "primary": true,
                        "hashes": { "sha512": hex_of(Algo::Sha512, mr_fake::content(name).unwrap().as_bytes()) } }]
        }))
        .unwrap()
    }

    fn sorted(set: HashSet<String>) -> Vec<String> {
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    }

    #[tokio::test]
    async fn describe_joins_modrinth_data_and_keeps_unknown_files() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0"), ("mods/caseiro.jar.disabled", "feito em casa")]);
        let files = describe(&mr(&fake), &cf_down(), dir.path(), Kind::Mod).await.unwrap();
        let iris = files.iter().find(|f| f.file.file_name == "iris-1.0.jar").unwrap();
        assert_eq!(iris.project.as_ref().unwrap().title, "Iris");
        assert_eq!(iris.version.as_ref().unwrap().number, "1.0");
        let home = files.iter().find(|f| f.file.file_name == "caseiro.jar.disabled").unwrap();
        assert_eq!((home.project.as_ref(), home.title()), (None, "caseiro".to_string()));
    }

    #[tokio::test]
    async fn describe_asks_curseforge_for_what_modrinth_does_not_know() {
        let (mf, cf) = (mr_fake::start(), cf_fake::start());
        let dir = game(&[("mods/lib.jar", "lib cf 1.0")]);
        let curse = CurseForge::with_api("test", &cf.api(), None).unwrap();
        let files = describe(&mr(&mf), &curse, dir.path(), Kind::Mod).await.unwrap();
        let p = files[0].project.clone().unwrap();
        assert_eq!((p.id.as_str(), p.title.as_str(), p.icon_url.as_deref()), ("cf:101", "Lib CF", Some("https://media.forgecdn.net/cf-lib.png")));
        assert_eq!(files[0].version, Some(VersionRef { id: "1010".into(), number: "lib-cf-1.0.jar".into() }));
    }

    #[tokio::test]
    async fn describe_without_any_network_still_lists() {
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let files = describe(&down, &cf_down(), dir.path(), Kind::Mod).await.unwrap();
        assert_eq!((files.len(), files[0].project.as_ref()), (1, None));
    }

    #[tokio::test]
    async fn list_with_updates_attaches_newer_modrinth_versions_only_with_a_loader() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0")]);
        let listed = list_with_updates(&mr(&fake), &cf_down(), dir.path(), Kind::Mod, &forge()).await.unwrap();
        assert_eq!(listed[0].update.as_ref().unwrap().version_number, "2.0");
        let vanilla = Target { game_version: "1.20.1".into(), loader: None };
        let listed = list_with_updates(&mr(&fake), &cf_down(), dir.path(), Kind::Mod, &vanilla).await.unwrap();
        assert!(listed[0].update.is_none());
    }

    #[tokio::test]
    async fn update_file_keeps_the_pack_enabled_and_the_shader_active_with_the_new_name() {
        let fake = mr_fake::start();
        let m = mr(&fake);
        let dir = game(&[("resourcepacks/pacote-0.9.zip", "antigo"), ("shaderpacks/sombra-0.9.zip", "antigo")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-0.9.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "sombra-0.9.zip", true).unwrap();
        assert_eq!(update_file(&m, dir.path(), Kind::ResourcePack, "pacote-0.9.zip", &serving(&fake, "pacote-1.0.zip")).await.unwrap(), "pacote-1.0.zip");
        assert_eq!(enabled_resource_packs(dir.path()).unwrap(), ["pacote-1.0.zip"]);
        assert_eq!(update_file(&m, dir.path(), Kind::Shader, "sombra-0.9.zip", &serving(&fake, "sombra-1.0.zip")).await.unwrap(), "sombra-1.0.zip");
        assert_eq!(active_shader(dir.path()).unwrap().as_deref(), Some("sombra-1.0.zip"));
    }

    #[tokio::test]
    async fn update_file_destination_exists_keeps_the_enabled_state() {
        let fake = mr_fake::start();
        let dir = game(&[("resourcepacks/pacote-0.9.zip", "antigo"), ("resourcepacks/pacote-1.0.zip", "ja existe")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-0.9.zip", true).unwrap();
        let err = update_file(&mr(&fake), dir.path(), Kind::ResourcePack, "pacote-0.9.zip", &serving(&fake, "pacote-1.0.zip")).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(enabled_resource_packs(dir.path()).unwrap(), ["pacote-0.9.zip"]);
        assert_eq!(fs::read_to_string(dir.path().join("resourcepacks/pacote-1.0.zip")).unwrap(), "ja existe");
    }

    #[tokio::test]
    async fn installed_projects_look_at_every_type_enabled_or_not() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/mapa-1.0.jar.disabled", "mapa 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0")]);
        let got = installed_projects(&mr(&fake), &cf_down(), dir.path()).await.unwrap();
        assert_eq!(sorted(got), ["AAAAAAAA", "CCCCCCCC", "DDDDDDDD", "slug:mapa", "slug:pacote", "slug:sodium"]);
    }

    #[tokio::test]
    async fn installed_projects_fail_without_modrinth_like_5x() {
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        assert!(installed_projects(&down, &cf_down(), dir.path()).await.is_err());
    }

    fn pack_server(fake: &mr_fake::Fake, id: &str, md5: &str) -> Distribution {
        Distribution::parse(json!({ "servers": [{
            "id": id, "version": "1", "minecraftVersion": "1.20.1",
            "modules": [
                { "id": "x:sodium:1", "type": "FabricMod", "artifact": { "url": format!("{}/files/sodium-1.0.jar", fake.base()), "MD5": md5, "path": "sodium.jar" } },
                { "id": "x:caixa:1", "type": "Fabric", "artifact": { "url": "x", "path": "caixa.jar" }, "subModules": [
                    { "id": "x:iris:1", "type": "FabricMod", "artifact": { "url": format!("{}/files/iris-1.0.jar", fake.base()), "MD5": md5, "path": "iris.jar" } }
                ] }
            ]
        }] }))
        .unwrap()
    }

    #[tokio::test]
    async fn modpack_projects_are_not_cached_while_a_pack_mod_is_missing() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let d = pack_server(&fake, "teste-cache", "");
        let fabric = common.path().join("mods/fabric");
        fs::create_dir_all(&fabric).unwrap();
        fs::write(fabric.join("sodium.jar"), "sodium 1.0").unwrap();
        let cache = PackCache::default();
        let s = d.server("teste-cache").unwrap();
        let first = modpack_projects(&mr(&fake), &cf_down(), s, common.path(), game_dir.path(), false, &cache).await.unwrap();
        assert_eq!(sorted(first), ["AAAAAAAA", "slug:sodium"]);
        fs::write(fabric.join("iris.jar"), "iris 1.0").unwrap();
        let second = modpack_projects(&mr(&fake), &cf_down(), s, common.path(), game_dir.path(), false, &cache).await.unwrap();
        assert_eq!(sorted(second), ["AAAAAAAA", "BBBBBBBB", "slug:iris", "slug:sodium"]);
    }

    #[tokio::test]
    async fn modpack_projects_with_download_fetch_missing_pack_mods_checked_by_md5() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let fabric = common.path().join("mods/fabric");
        fs::create_dir_all(&fabric).unwrap();
        fs::write(fabric.join("iris.jar"), "iris 1.0").unwrap();
        let md5 = hex_of(Algo::Md5, b"sodium 1.0");
        let d = pack_server(&fake, "teste-download", &md5);
        let got = modpack_projects(&mr(&fake), &cf_down(), d.server("teste-download").unwrap(), common.path(), game_dir.path(), true, &PackCache::default()).await.unwrap();
        assert_eq!(sorted(got), ["AAAAAAAA", "BBBBBBBB", "slug:iris", "slug:sodium"]);
        assert_eq!(fs::read_to_string(fabric.join("sodium.jar")).unwrap(), "sodium 1.0");
    }

    #[tokio::test]
    async fn modpack_projects_refuse_a_pack_mod_with_the_wrong_md5() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let d = pack_server(&fake, "teste-md5", &"0".repeat(32));
        let err = modpack_projects(&mr(&fake), &cf_down(), d.server("teste-md5").unwrap(), common.path(), game_dir.path(), true, &PackCache::default()).await.unwrap_err();
        assert_eq!(err.code, Code::HashMismatch);
        assert!(!common.path().join("mods/fabric/sodium.jar").exists());
    }

    fn kinds(items: &[BlockedItem]) -> Vec<(Kind, String, String)> {
        let mut v: Vec<(Kind, String, String)> = items.iter().map(|b| (b.kind, b.file_name.clone(), b.title.clone())).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        v
    }

    #[tokio::test]
    async fn find_blocked_looks_at_every_type_but_only_enabled_files() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/mapa-1.0.jar.disabled", "mapa 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-1.0.zip", true).unwrap();
        let list: HashSet<String> = ["sodium", "mapa", "pacote"].iter().map(|s| s.to_string()).collect();
        let found = find_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await.unwrap();
        assert_eq!(kinds(&found), [
            (Kind::ResourcePack, "pacote-1.0.zip".to_string(), "Pacote".to_string()),
            (Kind::Mod, "sodium-1.0.jar".to_string(), "Sodium".to_string()),
        ]);
    }

    #[tokio::test]
    async fn two_identical_blocked_files_are_both_reported() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/sodium-copia.jar", "sodium 1.0")]);
        let list: HashSet<String> = ["sodium".to_string()].into();
        let found = find_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await.unwrap();
        let mut names: Vec<String> = found.into_iter().map(|b| b.file_name).collect();
        names.sort();
        assert_eq!(names, ["sodium-1.0.jar", "sodium-copia.jar"]);
    }

    #[tokio::test]
    async fn empty_list_asks_nobody() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        assert!(find_blocked(&mr(&fake), &cf_down(), dir.path(), &HashSet::new()).await.unwrap().is_empty());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn curseforge_files_are_checked_by_id_or_slug() {
        let (mf, cf) = (mr_fake::start(), cf_fake::start());
        let dir = game(&[("mods/lib.jar", "lib cf 1.0")]);
        let curse = CurseForge::with_api("test", &cf.api(), None).unwrap();
        for entry in ["cf:101", "cf-lib"] {
            let list: HashSet<String> = [entry.to_string()].into();
            let found = find_blocked(&mr(&mf), &curse, dir.path(), &list).await.unwrap();
            assert_eq!(kinds(&found), [(Kind::Mod, "lib.jar".to_string(), "Lib CF".to_string())], "{entry}");
        }
    }

    #[tokio::test]
    async fn disable_blocked_turns_them_off_and_reports_them() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0"), ("mods/iris-1.0.jar", "iris 1.0")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-1.0.zip", true).unwrap();
        let list: HashSet<String> = ["sodium".to_string(), "pacote".to_string()].into();
        let off = disable_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await;
        assert_eq!(off.len(), 2);
        assert!(dir.path().join("mods/sodium-1.0.jar.disabled").exists());
        assert!(dir.path().join("mods/iris-1.0.jar").exists());
        assert!(enabled_resource_packs(dir.path()).unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_decoy_disabled_file_does_not_keep_a_blocked_mod_on() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/sodium-1.0.jar.disabled", "")]);
        let list: HashSet<String> = ["sodium".to_string()].into();
        let trashed = Mutex::new(Vec::new());
        let trash = |p: &Path| {
            trashed.lock().unwrap().push(p.file_name().unwrap().to_string_lossy().into_owned());
            std::fs::remove_file(p).map_err(|e| e.to_string())
        };
        let off = disable_blocked_with(&mr(&fake), &cf_down(), dir.path(), &list, &trash).await;
        assert_eq!(off.len(), 1);
        assert_eq!(*trashed.lock().unwrap(), ["sodium-1.0.jar.disabled"]);
        assert!(!dir.path().join("mods/sodium-1.0.jar").exists());
        assert_eq!(std::fs::read_to_string(dir.path().join("mods/sodium-1.0.jar.disabled")).unwrap(), "sodium 1.0");
    }

    #[tokio::test]
    async fn disable_blocked_skips_everything_when_modrinth_is_down_like_5x() {
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let list: HashSet<String> = ["sodium".to_string()].into();
        assert!(disable_blocked(&down, &cf_down(), dir.path(), &list).await.is_empty());
        assert!(dir.path().join("mods/sodium-1.0.jar").exists());
    }
}
