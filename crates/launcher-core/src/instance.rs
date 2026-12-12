//! A pasta do jogo de um servidor num perfil (`profiles.js`) e a troca de versão do Minecraft
//! (`ContentManager.disableModsOnVersionChange`).

use crate::config::profiles::DEFAULT_ID;
use crate::config::Config;
use crate::download::safe_join;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Versão do Minecraft da última vez que o servidor foi preparado.
pub const VERSION_FILE: &str = ".versao-minecraft";
const DISABLED: &str = ".disabled";

/// `<dados>/instances/<servidor>` no perfil padrão; `<dados>/instances/.perfis/<perfil>/<servidor>` nos outros.
/// `None` se o perfil ou o servidor (o id vem da distribuição) não forem um nome de pasta seguro.
pub fn game_dir(data: &Path, profile: &str, server: &str) -> Option<PathBuf> {
    let one = |s: &str| !s.is_empty() && !s.contains(['/', '\\']);
    if !one(profile) || !one(server) {
        return None;
    }
    let instances = data.join("instances");
    let root = if profile == DEFAULT_ID { instances } else { safe_join(&instances.join(".perfis"), profile)? };
    safe_join(&root, server)
}

/// Se o Minecraft mudou desde a última vez, desliga os mods que o jogador pôs no perfil (`mods/*.jar` vira
/// `*.jar.disabled`) e anota a versão nova. Na primeira vez (sem anotação) só anota. Devolve os desligados.
/// Um mod que não deu para renomear fica como está, como na 5.x.
pub fn disable_mods_on_version_change(game_dir: &Path, mc: &str) -> io::Result<Vec<String>> {
    let file = game_dir.join(VERSION_FILE);
    let previous = match fs::read_to_string(&file) {
        Ok(s) => Some(s.trim().to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut disabled = Vec::new();
    if previous.as_deref().is_some_and(|p| p != mc) {
        let dir = game_dir.join("mods");
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| fs::metadata(e.path()).is_ok_and(|m| m.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        // Ordem sem diferenciar maiúsculas, perto do `localeCompare` da 5.x.
        names.sort_by_key(|n| n.to_lowercase());
        for name in names {
            // `.jar.disabled` termina em `.disabled`, então só os ligados passam aqui.
            if !name.to_ascii_lowercase().ends_with(".jar") {
                continue;
            }
            let target = dir.join(format!("{name}{DISABLED}"));
            // O rename do Windows sobrescreve calado; a 5.x recusa para não perder arquivo.
            if target.exists() {
                eprintln!("[mods] {name} não foi desligado: já existe {name}{DISABLED}");
                continue;
            }
            match fs::rename(dir.join(&name), &target) {
                Ok(()) => disabled.push(name),
                Err(e) => eprintln!("[mods] {name} não foi desligado depois da troca de versão: {e}"),
            }
        }
    }
    fs::create_dir_all(game_dir)?;
    fs::write(&file, mc)?;
    Ok(disabled)
}

/// `<dados>/instances/.perfis/<perfil>` (profiles.js: instanceRoot) de um perfil que não é o padrão.
/// `None` se o id não é um nome de pasta seguro.
pub fn profile_root(data: &Path, profile: &str) -> Option<PathBuf> {
    if profile == DEFAULT_ID || profile.is_empty() || profile.contains(['/', '\\']) {
        return None;
    }
    let perfis = data.join("instances").join(".perfis");
    safe_join(&perfis, profile).filter(|p| p.parent() == Some(perfis.as_path()) && p.file_name() == Some(OsStr::new(profile)))
}

/// Manda para a lixeira do sistema (`shell.trashItem` da 5.x).
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| format!("Não foi possível mandar {} para a lixeira: {e}", path.display()))
}

/// Apaga um perfil (profilemanager.js: remove): a pasta `.perfis/<id>` vai para a lixeira **antes** de mexer na
/// config, então uma falha deixa o perfil e as configurações dele como estavam. Quem chama grava a config.
/// `trash`: `move_to_trash` (nos testes, um falso).
pub fn remove_profile(config: &mut Config, data: &Path, server: &str, profile: &str, now: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if profile == DEFAULT_ID {
        return Err("The default profile cannot be removed".into());
    }
    if !config.profiles(server).list.iter().any(|p| p.id == profile) {
        return Err(format!("Unknown profile {profile} for {server}"));
    }
    let root = profile_root(data, profile).ok_or_else(|| format!("Refusing to trash {profile}: not a profile folder"))?;
    if root.exists() {
        trash(&root)?;
    }
    config.remove_profile(server, profile, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in files {
            let p = dir.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn mods(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir.join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn game_dir_of_default_and_other_profiles() {
        let data = Path::new("D");
        assert_eq!(game_dir(data, "padrao", "rp"), Some(data.join("instances").join("rp")));
        assert_eq!(game_dir(data, "0a1b2c3d", "rp"), Some(data.join("instances").join(".perfis").join("0a1b2c3d").join("rp")));
        for (profile, server) in [("padrao", ""), ("padrao", ".."), ("padrao", "a/b"), ("padrao", "a\\b"), ("..", "rp"), ("", "rp")] {
            assert_eq!(game_dir(data, profile, server), None, "{profile} {server}");
        }
    }

    #[test]
    fn version_change_disables_profile_mods_once() {
        let dir = game(&[("mods/a.jar", "a"), ("mods/b.jar.disabled", "b"), (VERSION_FILE, "26.2")]);
        assert_eq!(disable_mods_on_version_change(dir.path(), "26.3").unwrap(), ["a.jar"]);
        assert_eq!(mods(dir.path()), ["a.jar.disabled", "b.jar.disabled"]);
        fs::rename(dir.path().join("mods/a.jar.disabled"), dir.path().join("mods/a.jar")).unwrap();
        assert!(disable_mods_on_version_change(dir.path(), "26.3").unwrap().is_empty());
        assert!(dir.path().join("mods/a.jar").exists());
    }

    #[test]
    fn first_time_only_writes_the_version() {
        let dir = game(&[("mods/a.jar", "a")]);
        assert!(disable_mods_on_version_change(dir.path(), "26.3").unwrap().is_empty());
        assert_eq!(fs::read_to_string(dir.path().join(VERSION_FILE)).unwrap(), "26.3");
        assert_eq!(mods(dir.path()), ["a.jar"]);
    }

    #[test]
    fn mod_whose_disabled_name_exists_is_left_alone() {
        let dir = game(&[("mods/a.jar", "novo"), ("mods/a.jar.disabled", "velho"), ("mods/B.JAR", "b"), ("mods/leia.txt", "x"), (VERSION_FILE, "26.2\n")]);
        assert_eq!(disable_mods_on_version_change(dir.path(), "26.3").unwrap(), ["B.JAR"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/a.jar.disabled")).unwrap(), "velho");
        assert_eq!(mods(dir.path()), ["B.JAR.disabled", "a.jar", "a.jar.disabled", "leia.txt"]);
    }

    use crate::config::test_config;
    use serde_json::json;
    use std::sync::Mutex;

    const P: &str = "0a1b2c3d";
    const NOW: &str = "2026-12-10T12:00:00.000Z";

    fn with_profile(extra_id: &str) -> crate::config::Config {
        test_config(json!({
            "profiles": { "rp": { "selected": extra_id, "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": "" },
                { "id": extra_id, "name": "Outro", "icon": "arco", "created": "" } ] } },
            "javaConfig": { format!("rp@{extra_id}"): { "maxRAM": "4G" } }
        }))
    }

    fn ids(c: &crate::config::Config) -> Vec<String> {
        c.profiles("rp").list.into_iter().map(|p| p.id).collect()
    }

    #[test]
    fn profile_root_only_for_safe_non_default_ids() {
        let data = Path::new("D");
        assert_eq!(profile_root(data, P), Some(data.join("instances").join(".perfis").join(P)));
        for bad in ["padrao", "", "..", ".", "a/b", "a\\b"] {
            assert_eq!(profile_root(data, bad), None, "{bad}");
        }
    }

    #[test]
    fn profile_folder_goes_to_the_trash_before_the_config_changes() {
        let rel = format!("instances/.perfis/{P}/rp/options.txt");
        let data = game(&[(rel.as_str(), "x")]);
        let mut c = with_profile(P);
        let calls = Mutex::new(Vec::new());
        let trash = |p: &Path| {
            calls.lock().unwrap().push(p.to_path_buf());
            Ok(())
        };
        remove_profile(&mut c, data.path(), "rp", P, NOW, &trash).unwrap();
        assert_eq!(*calls.lock().unwrap(), [data.path().join("instances").join(".perfis").join(P)]);
        assert_eq!(ids(&c), ["padrao"]);
        assert!(c.value()["javaConfig"].get(format!("rp@{P}")).is_none());
    }

    #[test]
    fn failed_trash_leaves_the_profile_and_its_settings() {
        let rel = format!("instances/.perfis/{P}/rp/options.txt");
        let data = game(&[(rel.as_str(), "x")]);
        let mut c = with_profile(P);
        let err = remove_profile(&mut c, data.path(), "rp", P, NOW, &|_| Err("em uso".into())).unwrap_err();
        assert_eq!(err, "em uso");
        assert_eq!(ids(&c), ["padrao", P]);
        assert_eq!(c.value()["javaConfig"][format!("rp@{P}")]["maxRAM"], "4G");
    }

    #[test]
    fn missing_folder_only_changes_the_config() {
        let data = tempfile::tempdir().unwrap();
        let mut c = with_profile(P);
        let called = Mutex::new(false);
        remove_profile(&mut c, data.path(), "rp", P, NOW, &|_| {
            *called.lock().unwrap() = true;
            Ok(())
        })
        .unwrap();
        assert!(!*called.lock().unwrap());
        assert_eq!(ids(&c), ["padrao"]);
    }

    #[test]
    fn default_unknown_and_unsafe_profiles_are_refused_without_trashing() {
        let data = tempfile::tempdir().unwrap();
        let never = |_: &Path| -> Result<(), String> { panic!("não devia mandar nada para a lixeira") };
        let mut c = with_profile(P);
        assert!(remove_profile(&mut c, data.path(), "rp", "padrao", NOW, &never).is_err());
        assert!(remove_profile(&mut c, data.path(), "rp", "ffffffff", NOW, &never).is_err());
        let mut c = with_profile("..");
        assert!(remove_profile(&mut c, data.path(), "rp", "..", NOW, &never).is_err());
    }

    /// Usa a lixeira de verdade e tira de lá o que pôs. `cargo test -p launcher-core --lib -- --ignored real_trash`
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    #[ignore]
    fn real_trash_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("perfil-teste-oblyvium");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        move_to_trash(&folder).unwrap();
        assert!(!folder.exists());
        let mine = || -> Vec<trash::TrashItem> {
            trash::os_limited::list()
                .unwrap()
                .into_iter()
                .filter(|i| i.name == "perfil-teste-oblyvium" && Path::new(&i.original_parent) == dir.path())
                .collect()
        };
        assert_eq!(mine().len(), 1);
        trash::os_limited::purge_all(mine()).unwrap();
        assert!(mine().is_empty());
    }
}
