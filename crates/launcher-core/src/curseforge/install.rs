//! Instalar pelo CurseForge (`curseforge.js:322-388`). O download usa o `download_checked` da Modrinth, como na 5.x.

use super::{cf_id_of, err, expected_hash, is_blocked, is_known, kind_of, mod_id_of, required_dependencies, to_id, CfFile, CurseForge};
use crate::modrinth::{safe_file_name, Modrinth, Target};
use crate::profile_content::{folder, Code, ContentError, Kind, Source};
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

#[derive(Clone, Debug)]
pub struct CfStep {
    pub project: Value,
    pub file: CfFile,
    pub url: String,
    pub kind: Kind,
}

struct Walk<'a> {
    target: &'a Target,
    installed: &'a HashSet<String>,
    blocked: &'a HashSet<String>,
    pack: &'a HashSet<String>,
    seen: HashSet<u64>,
    plan: Vec<CfStep>,
}

type Boxed<'a> = Pin<Box<dyn Future<Output = Result<(), ContentError>> + Send + 'a>>;

impl CurseForge {
    /// Como a Modrinth, com duas diferenças da 5.x: o repetido sai pelo id antes de buscar, e `installed`/`pack`
    /// também comparam o `slug:` (vale entre as duas fontes). O link é conferido antes das dependências.
    pub async fn resolve_install(
        &self,
        project_id: &str,
        target: &Target,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<CfStep>, ContentError> {
        let root = mod_id_of(project_id)?;
        let mut w = Walk { target, installed, blocked, pack, seen: HashSet::new(), plan: Vec::new() };
        self.walk(root, false, &mut w).await?;
        Ok(w.plan)
    }

    fn walk<'a, 'b: 'a>(&'a self, mod_id: u64, dependency: bool, w: &'a mut Walk<'b>) -> Boxed<'a> {
        Box::pin(async move {
            if !w.seen.insert(mod_id) {
                return Ok(());
            }
            let project = self.project(&to_id(mod_id)).await?;
            let title = project["name"].as_str().unwrap_or_default().to_string();
            if is_blocked(w.blocked, &project) {
                return Err(err(Code::Blocked { title: title.clone(), dependency }, format!("{title} is blocked")));
            }
            if is_known(w.pack, &project) || is_known(w.installed, &project) {
                if dependency {
                    return Ok(());
                }
                return Err(err(Code::AlreadyInstalled { title: title.clone() }, format!("{title} is already installed")));
            }
            let Some(kind) = kind_of(&project) else {
                return Err(err(Code::UnsupportedType, format!("{title} has an unsupported content type")));
            };
            let Some(file) = self.compatible_file(&cf_id_of(&project), kind, w.target).await? else {
                return Err(err(Code::NoCompatibleVersion { title: title.clone() }, format!("{title} has no compatible version")));
            };
            let url = self.checked_url(&file, &project)?;
            let deps: Vec<u64> = required_dependencies(&file).collect();
            for dep in deps {
                self.walk(dep, true, w).await?;
            }
            w.plan.push(CfStep { project, file, url, kind });
            Ok(())
        })
    }

    /// Igual à Modrinth: nomes, hashes e destinos conferidos antes de baixar; falha no meio apaga o que foi escrito.
    #[allow(clippy::too_many_arguments)]
    pub async fn install(
        &self,
        downloader: &Modrinth,
        project_id: &str,
        target: &Target,
        game_dir: &Path,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<String>, ContentError> {
        let cf = |e: ContentError| e.with_source(Source::CurseForge);
        let plan = self.resolve_install(project_id, target, installed, blocked, pack).await?;
        let mut steps = Vec::new();
        for s in &plan {
            let name = safe_file_name(s.file.file_name.as_deref(), s.kind).map_err(cf)?.to_string();
            let (algo, hash) = expected_hash(&s.file)?;
            steps.push((s, folder(game_dir, s.kind).join(&name), name, algo, hash));
        }
        if let Some((_, _, name, _, _)) = steps.iter().find(|(_, dest, ..)| dest.exists()) {
            return Err(err(Code::DestinationExists, format!("Destination already exists: {name}")));
        }
        let mut written = Vec::new();
        for (s, dest, name, algo, hash) in &steps {
            if let Err(e) = downloader.download_checked(&s.url, dest, *algo, hash, name).await {
                for w in &written {
                    let _ = std::fs::remove_file(w);
                }
                return Err(cf(e));
            }
            written.push(dest.clone());
            eprintln!("[curseforge] instalado {} {} ({name})", s.project["slug"].as_str().unwrap_or_default(), s.file.display_name);
        }
        Ok(steps.into_iter().map(|(_, _, name, _, _)| name).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curseforge::fake;
    use std::fs;

    fn target() -> Target {
        Target { game_version: "26.3".into(), loader: Some("fabric".into()) }
    }

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn cf(fake: &fake::Fake) -> CurseForge {
        CurseForge::with_api("test", &fake.api(), Some(fake.base())).unwrap()
    }

    /// O download vai direto ao link do arquivo: a API da Modrinth não é chamada.
    fn downloader() -> Modrinth {
        Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap()
    }

    #[tokio::test]
    async fn install_downloads_the_required_dependency_then_the_mod() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let written = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(written, ["lib-cf-1.0.jar", "mapa-cf-1.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/mapa-cf-1.0.jar")).unwrap(), "mapa cf 1.0");
        assert!(!dir.path().join("resourcepacks").exists(), "dependência opcional não entra");
    }

    #[tokio::test]
    async fn a_dependency_the_pack_has_by_slug_is_not_downloaded() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let written = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &set(&["slug:cf-lib"])).await.unwrap();
        assert_eq!(written, ["mapa-cf-1.0.jar"]);
    }

    #[tokio::test]
    async fn blocked_dependency_blocks_everything() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &set(&["cf-lib"]), &none()).await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::Blocked { title: "Lib CF".into(), dependency: true }, Source::CurseForge));
        assert!(!dir.path().join("mods").exists());
    }

    #[tokio::test]
    async fn author_only_download_gives_the_project_page() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:102", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::NoDownload { title: "Fechado CF".into(), url: Some("https://www.curseforge.com/minecraft/mc-mods/cf-fechado".into()) });
    }

    #[tokio::test]
    async fn no_file_for_the_server_version() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:105", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::NoCompatibleVersion { title: "Velho CF".into() });
    }

    #[tokio::test]
    async fn resource_pack_goes_to_its_folder() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        cf(&fake).install(&downloader(), "cf:104", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert!(dir.path().join("resourcepacks/pacote-cf-1.0.zip").is_file());
    }

    #[tokio::test]
    async fn existing_destination_is_refused_before_any_download() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/mapa-cf-1.0.jar"), "ja existe").unwrap();
        let err = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::DestinationExists, Source::CurseForge));
        assert!(fake.requests().iter().all(|r| !r.path.starts_with("/files/")));
    }
}
