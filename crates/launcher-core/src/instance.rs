//! A pasta do jogo de um servidor num perfil (`profiles.js`) e a troca de versão do Minecraft
//! (`ContentManager.disableModsOnVersionChange`).

use crate::config::profiles::DEFAULT_ID;
use crate::download::safe_join;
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
}
