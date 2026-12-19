//! Instalar e atualizar pela Modrinth (`modrinth.js:441-618`).

use super::{is_blocked, kind_name, safe_file_name, Modrinth, Project, Target, Version, VersionFile};
use crate::download::hash::Algo;
use crate::profile_content::{folder, Code, ContentError, Kind, DISABLED};
use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// Um passo do plano: o projeto, a versão, o arquivo e a pasta (pelo tipo).
#[derive(Clone, Debug)]
pub struct Step {
    pub project: Project,
    pub version: Version,
    pub file: VersionFile,
    pub kind: Kind,
}

/// O `project_type` da Modrinth que o launcher instala.
pub fn kind_of_type(project_type: &str) -> Option<Kind> {
    match project_type {
        "mod" => Some(Kind::Mod),
        "resourcepack" => Some(Kind::ResourcePack),
        "shader" => Some(Kind::Shader),
        _ => None,
    }
}

struct Walk<'a> {
    target: &'a Target,
    installed: &'a HashSet<String>,
    blocked: &'a HashSet<String>,
    pack: &'a HashSet<String>,
    seen: HashSet<String>,
    plan: Vec<Step>,
}

type Boxed<'a> = Pin<Box<dyn Future<Output = Result<(), ContentError>> + Send + 'a>>;

fn sha512_of(file: &VersionFile) -> &str {
    // Sem sha512 anunciado, a conferência falha depois do download, como na 5.x.
    file.hashes.get("sha512").map(String::as_str).unwrap_or("")
}

impl Modrinth {
    /// O que instalar um projeto baixa, sem baixar nada: dependências primeiro, o pedido por último.
    /// `installed` e `pack` comparam só o id do projeto (a 5.x não olha o `slug:` aqui).
    pub async fn resolve_install(
        &self,
        project_id: &str,
        target: &Target,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<Step>, ContentError> {
        let mut w = Walk { target, installed, blocked, pack, seen: HashSet::new(), plan: Vec::new() };
        self.walk(project_id.to_string(), false, &mut w).await?;
        Ok(w.plan)
    }

    fn walk<'a, 'b: 'a>(&'a self, id: String, dependency: bool, w: &'a mut Walk<'b>) -> Boxed<'a> {
        Box::pin(async move {
            let project = self.project(&id).await?;
            if !w.seen.insert(project.id.clone()) {
                return Ok(());
            }
            let title = project.title.clone();
            if is_blocked(w.blocked, Some(project.id.as_str()), Some(project.slug.as_str())) {
                return Err(ContentError::new(Code::Blocked { title: title.clone(), dependency }, format!("{title} is blocked")));
            }
            if w.pack.contains(&project.id) || w.installed.contains(&project.id) {
                if dependency {
                    return Ok(());
                }
                return Err(ContentError::new(Code::AlreadyInstalled { title: title.clone() }, format!("{title} is already installed")));
            }
            let Some(kind) = kind_of_type(&project.project_type) else {
                return Err(ContentError::new(Code::UnsupportedType, format!("{title} has an unsupported content type")));
            };
            let Some(version) = self.compatible_version(&project.id, kind_name(kind), w.target).await? else {
                return Err(ContentError::new(Code::NoCompatibleVersion { title: title.clone() }, format!("{title} has no compatible version")));
            };
            let deps: Vec<String> = version.dependencies.iter().filter(|d| d.dependency_type == "required").filter_map(|d| d.project_id.clone()).collect();
            for dep in deps {
                self.walk(dep, true, w).await?;
            }
            let file = version.primary_file().cloned().ok_or_else(|| ContentError::new(Code::BadFilename, format!("{title} has no file")))?;
            w.plan.push(Step { project, version, file, kind });
            Ok(())
        })
    }

    /// Instala o projeto e as dependências obrigatórias. Tudo é resolvido e todo nome e destino é conferido antes de
    /// baixar; se um download falha no meio, os arquivos que esta instalação já escreveu são apagados.
    /// Devolve os nomes escritos, dependências primeiro.
    pub async fn install(
        &self,
        project_id: &str,
        target: &Target,
        game_dir: &Path,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<String>, ContentError> {
        let plan = self.resolve_install(project_id, target, installed, blocked, pack).await?;
        let mut steps = Vec::new();
        for s in &plan {
            let name = safe_file_name(s.file.filename.as_deref(), s.kind)?.to_string();
            steps.push((s, folder(game_dir, s.kind).join(&name), name));
        }
        if let Some((_, _, name)) = steps.iter().find(|(_, dest, _)| dest.exists()) {
            return Err(ContentError::new(Code::DestinationExists, format!("Destination already exists: {name}")));
        }
        let mut written = Vec::new();
        for (s, dest, name) in &steps {
            if let Err(e) = self.download_checked(&s.file.url, dest, Algo::Sha512, sha512_of(&s.file), name).await {
                for w in &written {
                    let _ = std::fs::remove_file(w);
                }
                return Err(e);
            }
            written.push(dest.clone());
            eprintln!("[modrinth] instalado {} {} ({name})", s.project.slug, s.version.version_number);
        }
        Ok(steps.into_iter().map(|(_, _, name)| name).collect())
    }

    /// Troca o arquivo pela versão nova, mantendo o `.disabled`. Nunca sobrescreve outro arquivo que já esteja no
    /// destino. Devolve o nome novo.
    pub async fn update(&self, file_path: &Path, version: &Version, kind: Kind) -> Result<String, ContentError> {
        let file = version.primary_file().ok_or_else(|| ContentError::new(Code::BadFilename, "version without files"))?;
        let old = file_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let suffix = if old.ends_with(DISABLED) { DISABLED } else { "" };
        let name = safe_file_name(file.filename.as_deref(), kind)?;
        let dest = file_path.with_file_name(format!("{name}{suffix}"));
        if dest != file_path && dest.exists() {
            return Err(ContentError::new(Code::DestinationExists, format!("Destination already exists: {name}{suffix}")));
        }
        self.download_checked(&file.url, &dest, Algo::Sha512, sha512_of(file), name).await?;
        if dest != file_path {
            match std::fs::remove_file(file_path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    // O jogo segura o jar velho: tirar o novo para não ficarem as duas versões (o jogo cai com mod repetido).
                    let _ = std::fs::remove_file(&dest);
                    return Err(ContentError::io(&e, file_path));
                }
            }
        }
        eprintln!("[modrinth] atualizado {old} para {name}{suffix}");
        Ok(format!("{name}{suffix}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modrinth::fake;
    use serde_json::json;
    use std::fs;

    fn target() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn mr(fake: &fake::Fake) -> Modrinth {
        Modrinth::with_api("test", &fake.api()).unwrap()
    }

    fn ls(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    /// Uma versão com um arquivo só, como os `fakeVersion` dos testes da 5.x.
    fn one_file(fake: &fake::Fake, filename: &str, served: &str) -> Version {
        serde_json::from_value(json!({
            "id": "x", "project_id": "X", "version_number": "9",
            "files": [{ "url": format!("{}/files/{served}", fake.base()), "filename": filename, "primary": true, "hashes": { "sha512": "x" } }]
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn install_puts_dependencies_first_in_the_type_folder() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let written = m.install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(written, ["sodium-1.0.jar", "iris-2.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/iris-2.0.jar")).unwrap(), "iris 2.0");
        m.install("pacote", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        m.install("sombra", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert!(dir.path().join("resourcepacks/pacote-1.0.zip").is_file());
        assert!(dir.path().join("shaderpacks/sombra-1.0.zip").is_file());
    }

    #[tokio::test]
    async fn resolve_install_describes_the_plan() {
        let fake = fake::start();
        let plan = mr(&fake).resolve_install("iris", &target(), &none(), &none(), &none()).await.unwrap();
        let got: Vec<(&str, &str, Kind)> = plan.iter().map(|s| (s.project.slug.as_str(), s.version.version_number.as_str(), s.kind)).collect();
        assert_eq!(got, [("sodium", "1.0", Kind::Mod), ("iris", "2.0", Kind::Mod)]);
    }

    #[tokio::test]
    async fn blocked_dependency_blocks_everything_and_writes_nothing() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = mr(&fake).install("iris", &target(), dir.path(), &none(), &set(&["sodium"]), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::Blocked { title: "Sodium".into(), dependency: true });
        assert!(!dir.path().join("mods").exists());
    }

    #[tokio::test]
    async fn installed_root_fails_and_pack_dependency_is_skipped() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let err = m.install("mapa", &target(), dir.path(), &set(&["CCCCCCCC"]), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::AlreadyInstalled { title: "Mapa".into() });
        let written = m.install("iris", &target(), dir.path(), &none(), &none(), &set(&["AAAAAAAA"])).await.unwrap();
        assert_eq!(written, ["iris-2.0.jar"]);
    }

    #[tokio::test]
    async fn unsupported_type_is_refused() {
        let fake = fake::start();
        let err = mr(&fake).resolve_install("extra", &target(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::UnsupportedType);
    }

    #[tokio::test]
    async fn hash_mismatch_leaves_no_file() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = mr(&fake).install("corrompido", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::HashMismatch);
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[tokio::test]
    async fn bad_names_anywhere_in_the_plan_stop_before_any_download() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        for project in ["hostil", "invalido"] {
            let err = m.install(project, &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
            assert_eq!(err.code, Code::BadFilename, "{project}");
        }
        assert!(!dir.path().join("mods").exists());
        assert_eq!(fake.file_requests(), 0);
    }

    #[tokio::test]
    async fn failure_midway_removes_what_this_install_wrote() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        assert!(mr(&fake).install("quebrado", &target(), dir.path(), &none(), &none(), &none()).await.is_err());
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[tokio::test]
    async fn existing_destination_is_refused_before_any_download() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/iris-2.0.jar"), "ja existe").unwrap();
        let err = mr(&fake).install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(fake.file_requests(), 0);
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/iris-2.0.jar")).unwrap(), "ja existe");
    }

    #[tokio::test]
    async fn a_disabled_copy_does_not_block_installing_like_5x() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/iris-2.0.jar.disabled"), "velho").unwrap();
        mr(&fake).install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar", "iris-2.0.jar.disabled", "sodium-1.0.jar"]);
    }

    #[tokio::test]
    async fn update_keeps_the_disabled_suffix_and_removes_the_old_file() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("mods/iris-1.0.jar.disabled");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "iris 1.0").unwrap();
        let ups = m.check_updates(&[(old.clone(), Kind::Mod)], &target()).await.unwrap();
        assert_eq!(m.update(&old, &ups[&old], Kind::Mod).await.unwrap(), "iris-2.0.jar.disabled");
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar.disabled"]);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn update_with_the_old_jar_held_by_the_game_leaves_only_the_old_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("mods/iris-1.0.jar");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "iris 1.0").unwrap();
        let ups = m.check_updates(&[(old.clone(), Kind::Mod)], &target()).await.unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
        let err = m.update(&old, &ups[&old], Kind::Mod).await.unwrap_err();
        drop(held);
        assert_eq!(err.code, Code::Io(std::io::ErrorKind::ResourceBusy));
        assert_eq!(ls(&dir.path().join("mods")), ["iris-1.0.jar"]);
    }

    #[tokio::test]
    async fn update_refuses_bad_names_and_the_wrong_extension() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("mods/alvo.jar");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, "original").unwrap();
        for bad in ["..", "", "a/../b.jar", "x.jar:ads", "novo.zip"] {
            let err = m.update(&original, &one_file(&fake, bad, "sumiu.jar"), Kind::Mod).await.unwrap_err();
            assert_eq!(err.code, Code::BadFilename, "{bad}");
        }
        assert_eq!(ls(&dir.path().join("mods")), ["alvo.jar"]);
    }

    #[tokio::test]
    async fn failed_update_keeps_the_original_and_no_part_file() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("mods/alvo.jar");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, "original").unwrap();
        for served in ["sumiu.jar", "corte.jar"] {
            assert!(m.update(&original, &one_file(&fake, "alvo.jar", served), Kind::Mod).await.is_err(), "{served}");
            assert_eq!(ls(&dir.path().join("mods")), ["alvo.jar"], "{served}");
            assert_eq!(fs::read_to_string(&original).unwrap(), "original");
        }
    }

    #[tokio::test]
    async fn update_refuses_an_existing_destination() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("mods/antigo.jar");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "conteudo antigo").unwrap();
        fs::write(dir.path().join("mods/novo.jar"), "ja existe").unwrap();
        let err = mr(&fake).update(&old, &one_file(&fake, "novo.jar", "sumiu.jar"), Kind::Mod).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(fs::read_to_string(&old).unwrap(), "conteudo antigo");
        assert_eq!(fs::read_to_string(dir.path().join("mods/novo.jar")).unwrap(), "ja existe");
    }
}
