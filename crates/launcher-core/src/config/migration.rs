//! Servidores que tinham a versão do Minecraft no id (`oblyvium-26.3`) passam para o id fixo (`oblyvium`)
//! (`servermigration.js`): pastas do jogo de cada perfil, perfis, Java, janela, mods opcionais e servidor
//! escolhido. Uma vez só: depois o id fixo tem `.versao-minecraft`.

use super::profiles::{config_key, DEFAULT_ID};
use super::Config;
use crate::instance::{game_dir, VERSION_FILE};
use regex::Regex;
use serde_json::Value;
use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static VERSIONED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+)-([0-9]+(?:\.[0-9]+)*)$").expect("regex"));

#[derive(Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default)]
pub struct Migration {
    /// Ids que mudaram (pastas e config). Quem chama grava a config quando não está vazio, mesmo com `error`.
    pub moved: Vec<Moved>,
    /// Um rename falhou (jogo aberto): esse id foi desfeito e os seguintes nem tentados; tenta de novo no
    /// próximo carregamento.
    pub error: Option<io::Error>,
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa: Vec<u64> = a.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    let pb: Vec<u64> = b.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    for i in 0..pa.len().max(pb.len()) {
        let d = pa.get(i).unwrap_or(&0).cmp(pb.get(i).unwrap_or(&0));
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

/// `base`, `base-2`, `base-3`… o primeiro que não existe.
fn next_free(base: &Path) -> PathBuf {
    let mut dir = base.to_path_buf();
    let mut i = 2;
    while dir.exists() {
        let mut s = OsString::from(base.as_os_str());
        s.push(format!("-{i}"));
        dir = PathBuf::from(s);
        i += 1;
    }
    dir
}

/// Renomeia uma chave de `javaConfig`/`gameConfig` sem criar a seção se ela não existe.
fn rename_key(root: &mut Value, section: &str, from: &str, to: &str) {
    if let Some(map) = root.get_mut(section).and_then(Value::as_object_mut) {
        if let Some(v) = map.shift_remove(from) {
            map.insert(to.to_string(), v);
        }
    }
}

impl Config {
    /// Para cada id fixo da distribuição, leva o `<id>-<versão>` mais novo que tem pasta no disco. `data`: a
    /// pasta de dados. Muda a config em memória e renomeia pastas em `<dados>/instances`.
    pub fn migrate_versioned_ids(&mut self, server_ids: &[&str], data: &Path, now: &str) -> Migration {
        let mut out = Migration::default();
        for &to in server_ids {
            let Some(target) = game_dir(data, DEFAULT_ID, to) else { continue };
            let own = self.value["profiles"][to]["list"].as_array().is_some_and(|l| l.iter().any(|p| p["id"] != DEFAULT_ID));
            if target.join(VERSION_FILE).exists() || own {
                continue;
            }
            let ids: Vec<String> = self.value["profiles"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            let mut candidates: Vec<(String, String)> = ids
                .into_iter()
                .filter_map(|id| {
                    let c = VERSIONED.captures(&id)?;
                    let (base, version) = (c[1].to_string(), c[2].to_string());
                    (base == to && !server_ids.contains(&id.as_str())).then_some((id, version))
                })
                .filter(|(id, _)| self.profiles(id).list.iter().any(|p| game_dir(data, &p.id, id).is_some_and(|d| d.exists())))
                .collect();
            candidates.sort_by(|a, b| compare_versions(&b.1, &a.1));
            let Some((from, version)) = candidates.into_iter().next() else { continue };
            self.ensure_profiles(&from, now);
            let profiles: Vec<String> = self.profiles(&from).list.into_iter().map(|p| p.id).collect();

            let aside = target.exists().then(|| {
                let mut s = OsString::from(target.as_os_str());
                s.push(".antes-da-migracao");
                next_free(Path::new(&s))
            });
            let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut attempt = || -> io::Result<()> {
                if let Some(a) = &aside {
                    fs::rename(&target, a)?;
                }
                for p in &profiles {
                    let (Some(src), Some(dst)) = (game_dir(data, p, &from), game_dir(data, p, to)) else { continue };
                    if src.exists() && !dst.exists() {
                        fs::rename(&src, &dst)?;
                        moved.push((src, dst));
                    }
                }
                Ok(())
            };
            if let Err(e) = attempt() {
                // Desfazer que falha fica no erro, para o log dizer onde as pastas do jogador ficaram.
                let mut stuck = Vec::new();
                for (src, dst) in moved.iter().rev() {
                    if fs::rename(dst, src).is_err() {
                        stuck.push(dst.display().to_string());
                    }
                }
                if let Some(a) = aside.as_ref().filter(|a| a.exists()) {
                    if fs::rename(a, &target).is_err() {
                        stuck.push(a.display().to_string());
                    }
                }
                out.error = Some(if stuck.is_empty() { e } else { io::Error::other(format!("{e}; não voltou: {}", stuck.join(", "))) });
                return out;
            }

            for p in &profiles {
                let (old, new) = (config_key(&from, p), config_key(to, p));
                rename_key(&mut self.value, "javaConfig", &old, &new);
                rename_key(&mut self.value, "gameConfig", &old, &new);
                let list = self.value["modConfigurations"].as_array().cloned().unwrap_or_default();
                let list: Vec<Value> = list
                    .into_iter()
                    .filter(|c| c["id"] != new.as_str())
                    .map(|mut c| {
                        if c["id"] == old.as_str() {
                            c["id"] = new.clone().into();
                        }
                        c
                    })
                    .collect();
                self.value["modConfigurations"] = Value::Array(list);
            }
            let entry = self.value["profiles"].as_object_mut().and_then(|m| m.shift_remove(&from));
            if let (Some(e), Some(m)) = (entry, self.value["profiles"].as_object_mut()) {
                m.insert(to.to_string(), e);
            }
            if self.selected_server() == Some(from.as_str()) {
                self.set_selected_server(to);
            }
            for (_, dst) in &moved {
                // Já existe ou não grava: os mods ficam como estão (a 5.x usa a flag `wx`).
                let _ = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(dst.join(VERSION_FILE))
                    .and_then(|mut f| f.write_all(version.as_bytes()));
            }
            out.moved.push(Moved { from, to: to.to_string() });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use serde_json::json;

    const PERFIL: &str = "a1b2c3d4";
    const NOW: &str = "2026-12-10T12:00:00.000Z";

    fn profiles(ids: &[&str]) -> Value {
        json!({ "selected": ids[ids.len() - 1],
                "list": ids.iter().map(|id| json!({ "id": id, "name": id, "icon": "espada", "created": "" })).collect::<Vec<_>>() })
    }

    /// Pasta de dados com os arquivos dados (relativos a `instances/`).
    fn setup(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for rel in files {
            let p = dir.path().join("instances").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        dir
    }

    fn inst(dir: &tempfile::TempDir, rel: &str) -> PathBuf {
        dir.path().join("instances").join(rel)
    }

    fn moved(pairs: &[(&str, &str)]) -> Vec<Moved> {
        pairs.iter().map(|(f, t)| Moved { from: f.to_string(), to: t.to_string() }).collect()
    }

    #[test]
    fn newest_version_moves_with_profiles_java_settings_and_selected_server() {
        let dir = setup(&["oblyvium-26.2/mods/velho.jar", "oblyvium-26.3/mods/meu.jar", "oblyvium-26.3/saves/mundo/level.dat", &format!(".perfis/{PERFIL}/oblyvium-26.3/options.txt")]);
        let mut c = test_config(json!({
            "selectedServer": "oblyvium-26.3",
            "profiles": { "oblyvium-26.2": profiles(&["padrao"]), "oblyvium-26.3": profiles(&["padrao", PERFIL]) },
            "javaConfig": { "oblyvium-26.3": { "maxRAM": "6G" }, format!("oblyvium-26.3@{PERFIL}"): { "maxRAM": "8G" } },
            "gameConfig": { "oblyvium-26.3": { "fullscreen": true } },
            "modConfigurations": [{ "id": "oblyvium-26.3", "mods": { "x": false } }, { "id": "oblyvium", "mods": {} }]
        }));
        let m = c.migrate_versioned_ids(&["oblyvium", "oblyviumleve"], dir.path(), NOW);
        assert!(m.error.is_none());
        assert_eq!(m.moved, moved(&[("oblyvium-26.3", "oblyvium")]));

        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "oblyvium/saves/mundo/level.dat").exists());
        assert!(inst(&dir, &format!(".perfis/{PERFIL}/oblyvium/options.txt")).exists());
        assert!(inst(&dir, "oblyvium-26.2/mods/velho.jar").exists());
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.3");

        let v = c.value();
        assert_eq!(v["selectedServer"], "oblyvium");
        let ids: Vec<&str> = v["profiles"]["oblyvium"]["list"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["padrao", PERFIL]);
        assert!(v["profiles"].get("oblyvium-26.3").is_none());
        assert_eq!(v["javaConfig"], json!({ "oblyvium": { "maxRAM": "6G" }, format!("oblyvium@{PERFIL}"): { "maxRAM": "8G" } }));
        assert_eq!(v["gameConfig"], json!({ "oblyvium": { "fullscreen": true } }));
        assert_eq!(v["modConfigurations"], json!([{ "id": "oblyvium", "mods": { "x": false } }]));

        // Segunda vez não faz nada.
        assert!(c.migrate_versioned_ids(&["oblyvium", "oblyviumleve"], dir.path(), NOW).moved.is_empty());
    }

    #[test]
    fn nothing_moves_when_the_fixed_id_has_a_folder_of_this_launcher_or_the_panel_still_uses_versions() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", &format!("oblyvium/{VERSION_FILE}")]);
        let mut c = test_config(json!({ "profiles": { "oblyvium-26.3": profiles(&["padrao"]) }, "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved.is_empty());
        assert!(c.migrate_versioned_ids(&["oblyvium-26.3"], dir.path(), NOW).moved.is_empty());
        assert!(inst(&dir, "oblyvium-26.3/mods/meu.jar").exists());
    }

    #[test]
    fn folder_made_by_an_old_launcher_is_kept_aside() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", "oblyvium/options.txt", "oblyvium.antes-da-migracao/x"]);
        let mut c = test_config(json!({ "selectedServer": "oblyvium",
            "profiles": { "oblyvium-26.3": profiles(&["padrao"]), "oblyvium": profiles(&["padrao"]) },
            "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert_eq!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved, moved(&[("oblyvium-26.3", "oblyvium")]));
        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "oblyvium.antes-da-migracao-2/options.txt").exists());
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.3");
        assert!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved.is_empty());
    }

    #[test]
    fn version_without_a_folder_is_skipped() {
        let dir = setup(&["oblyvium-26.2/mods/meu.jar"]);
        let mut c = test_config(json!({ "profiles": { "oblyvium-26.2": profiles(&["padrao"]), "oblyvium-26.3": profiles(&["padrao"]) },
            "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert_eq!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved, moved(&[("oblyvium-26.2", "oblyvium")]));
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.2");
    }

    /// No Windows uma pasta com arquivo aberto dentro não pode ser renomeada (é o "jogo ainda aberto").
    #[cfg(windows)]
    #[test]
    fn a_failed_id_is_undone_and_earlier_ids_are_kept() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", "outro-1.0/mods/a.jar", &format!(".perfis/{PERFIL}/outro-1.0/aberto.txt")]);
        let mut c = test_config(json!({
            "profiles": { "oblyvium-26.3": profiles(&["padrao"]), "outro-1.0": profiles(&["padrao", PERFIL]) },
            "javaConfig": { "outro-1.0": { "maxRAM": "4G" } }, "gameConfig": {}, "modConfigurations": []
        }));
        let _open = fs::File::open(inst(&dir, &format!(".perfis/{PERFIL}/outro-1.0/aberto.txt"))).unwrap();
        let m = c.migrate_versioned_ids(&["oblyvium", "outro"], dir.path(), NOW);
        assert!(m.error.is_some());
        assert_eq!(m.moved, moved(&[("oblyvium-26.3", "oblyvium")]));
        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "outro-1.0/mods/a.jar").exists(), "o padrão de outro-1.0 voltou");
        assert!(!inst(&dir, "outro").exists());
        assert!(c.value()["profiles"].get("outro-1.0").is_some());
        assert_eq!(c.value()["javaConfig"]["outro-1.0"]["maxRAM"], "4G");
    }
}
