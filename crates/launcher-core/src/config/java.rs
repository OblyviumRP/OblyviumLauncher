//! Java, memória, janela e mods de cada perfil (configmanager.js e core/gamesettings.js).
//! A chave de um perfil é o id do servidor, ou `servidor@perfil` fora do perfil padrão.

use super::{ram, Config};
use crate::distro::packmods;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::Path;

/// Mesmo formato de `ProfileSettings` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSettings {
    pub java_path: Option<String>,
    pub java_supported: String,
}

/// `4` vira "4G" e `4.5` vira "4608M" (gamesettings.js: ramString).
pub fn ram_string(gb: f64) -> String {
    if gb.fract() == 0.0 {
        format!("{gb}G")
    } else {
        format!("{}M", (gb * 1024.0).round())
    }
}

/// "6G" vira 6 e "4608M" vira 4.5, arredondado a meio GB (gamesettings.js: parseRam).
pub fn parse_ram(v: &str) -> Option<f64> {
    let unit = v.chars().last()?;
    let num = &v[..v.len() - unit.len_utf8()];
    let well_formed = !num.starts_with('.')
        && !num.ends_with('.')
        && num.matches('.').count() <= 1
        && num.chars().all(|c| c.is_ascii_digit() || c == '.');
    if num.is_empty() || !well_formed {
        return None;
    }
    let n: f64 = num.parse().ok()?;
    match unit {
        'G' | 'g' => Some(n),
        'M' | 'm' => Some((n / 512.0).round() / 2.0),
        _ => None,
    }
}

/// Memória de um perfil novo (configmanager.js: resolveSelectedRAM).
pub fn resolve_selected_ram(server_ram: Option<&Value>, total: u64) -> String {
    match server_ram.map(|r| &r["recommended"]) {
        Some(Value::Number(mb)) => format!("{}M", mb.as_f64().unwrap_or_default()),
        Some(Value::String(mb)) => format!("{mb}M"),
        _ if total >= 8 * ram::GB => "4G".into(),
        _ if total >= 6 * ram::GB => "3G".into(),
        _ => "2G".into(),
    }
}

/// `path.resolve` da 5.x; no Windows sem diferença de maiúsculas.
fn norm(p: &Path) -> String {
    let s = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// `exec` fica dentro de `<dados>/runtime` (configmanager.js: isManagedJava).
pub fn is_under_runtime(data: &Path, exec: &str) -> bool {
    norm(Path::new(exec)).starts_with(&format!("{}{}", norm(&data.join("runtime")), std::path::MAIN_SEPARATOR))
}

impl Config {
    /// Cria `javaConfig[key]` se ainda não existe (configmanager.js: ensureJavaConfig).
    pub fn ensure_java_config(&mut self, key: &str, server_ram: Option<&Value>, total: u64) {
        let java = &mut self.value["javaConfig"];
        if !java.is_object() {
            *java = json!({});
        }
        if java.get(key).is_none() {
            let r = resolve_selected_ram(server_ram, total);
            java[key] = json!({ "minRAM": r, "maxRAM": r, "executable": null });
        }
    }

    /// Leva a memória global (no mínimo a do servidor) e a janela global para uma chave (gamesettings.js: apply).
    pub fn apply_game_settings(&mut self, key: &str, server_ram: Option<&Value>, total: u64) {
        self.ensure_java_config(key, server_ram, total);
        if let Some(gb) = self.global_max_ram() {
            let v = ram_string(gb.max(ram::absolute_min_ram(server_ram, total)));
            if let Some(java) = self.value["javaConfig"][key].as_object_mut() {
                java.insert("minRAM".into(), v.clone().into());
                java.insert("maxRAM".into(), v.into());
            }
        }
        let game = self.value["settings"]["game"].clone();
        if !self.value["gameConfig"].is_object() {
            self.value["gameConfig"] = json!({});
        }
        let entry = &mut self.value["gameConfig"][key];
        if !entry.is_object() {
            *entry = json!({});
        }
        for k in ["resWidth", "resHeight", "fullscreen"] {
            entry[k] = game[k].clone();
        }
    }

    /// Java baixado pelo launcher, dentro de `<dados>/runtime` (configmanager.js: isManagedJava). Só lê.
    pub fn is_managed_java(&self, exec: &str) -> bool {
        is_under_runtime(Path::new(&self.launcher_settings().data_directory), exec)
    }

    pub fn java_executable(&self, key: &str) -> Option<&str> {
        self.value["javaConfig"][key]["executable"].as_str()
    }

    /// configmanager.js: setJavaExecutable. Quem chama grava.
    pub fn set_java_executable(&mut self, key: &str, exec: &str) {
        let java = &mut self.value["javaConfig"];
        if !java.is_object() {
            *java = json!({});
        }
        let entry = &mut java[key];
        if !entry.is_object() {
            *entry = json!({});
        }
        entry["executable"] = exec.into();
    }

    pub fn profile_settings(&self, key: &str, java_supported: &str) -> ProfileSettings {
        let exec = self.value["javaConfig"][key]["executable"].as_str();
        ProfileSettings {
            java_path: exec.filter(|e| self.is_managed_java(e)).map(str::to_string),
            java_supported: java_supported.to_string(),
        }
    }

    /// `mods` da configuração de uma chave (configmanager.js: getModConfiguration).
    pub fn mod_configuration(&self, key: &str) -> Option<&Map<String, Value>> {
        self.value["modConfigurations"].as_array()?.iter().find(|c| c["id"] == key)?.get("mods")?.as_object()
    }

    /// Troca a lista inteira: chaves que não estão em `list` somem (distrosync.js: syncModConfigurations).
    pub fn set_mod_configurations(&mut self, list: Vec<Value>) {
        self.value["modConfigurations"] = Value::Array(list);
    }

    pub fn set_pack_mod_enabled(&mut self, key: &str, path: &[String], enabled: bool) {
        let list = &mut self.value["modConfigurations"];
        if !list.is_array() {
            *list = json!([]);
        }
        let arr = list.as_array_mut().expect("lista");
        let i = match arr.iter().position(|c| c["id"] == key) {
            Some(i) => i,
            None => {
                arr.push(json!({ "id": key, "mods": {} }));
                arr.len() - 1
            }
        };
        let mods = &mut arr[i]["mods"];
        if !mods.is_object() {
            *mods = json!({});
        }
        packmods::set_value(mods.as_object_mut().expect("mods"), path, enabled);
    }

    /// Esquece o Java, a janela e os mods de uma chave (configmanager.js: removeProfileConfig).
    pub fn remove_profile_config(&mut self, key: &str) {
        for section in ["javaConfig", "gameConfig"] {
            if let Some(o) = self.value[section].as_object_mut() {
                o.remove(key);
            }
        }
        if let Some(a) = self.value["modConfigurations"].as_array_mut() {
            a.retain(|c| c["id"] != key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ram::GB;
    use crate::config::test_config;
    use serde_json::json;

    #[test]
    fn ram_string_and_parse_ram() {
        assert_eq!(ram_string(4.0), "4G");
        assert_eq!(ram_string(4.5), "4608M");
        assert_eq!(parse_ram("6G"), Some(6.0));
        assert_eq!(parse_ram("4g"), Some(4.0));
        assert_eq!(parse_ram("4608M"), Some(4.5));
        for bad in ["lixo", "", ".5G", "5.G", "5", "G", "1.2.3G"] {
            assert_eq!(parse_ram(bad), None, "{bad}");
        }
    }

    #[test]
    fn new_java_config_uses_the_recommended_ram_or_the_system_rule() {
        let mut c = test_config(json!({}));
        c.ensure_java_config("rp", Some(&json!({ "recommended": 4096 })), 16 * GB);
        assert_eq!(c.value()["javaConfig"]["rp"], json!({ "minRAM": "4096M", "maxRAM": "4096M", "executable": null }));
        c.ensure_java_config("rp", Some(&json!({ "recommended": 8192 })), 16 * GB);
        assert_eq!(c.value()["javaConfig"]["rp"]["maxRAM"], "4096M", "uma chave que já existe não muda");
        for (key, total, want) in [("a", 16 * GB, "4G"), ("b", 6 * GB, "3G"), ("c", 4 * GB, "2G")] {
            c.ensure_java_config(key, None, total);
            assert_eq!(c.value()["javaConfig"][key]["maxRAM"], want);
        }
    }

    #[test]
    fn global_memory_is_raised_to_the_server_minimum_and_window_is_copied() {
        let mut c = test_config(json!({ "settings": { "game": { "maxRAM": 4, "resWidth": 1600, "resHeight": 900, "fullscreen": true } } }));
        c.apply_game_settings("a", Some(&json!({ "minimum": 2048, "recommended": 4096 })), 16 * GB);
        c.apply_game_settings("b", Some(&json!({ "minimum": 6144, "recommended": 8192 })), 16 * GB);
        let v = c.value();
        assert_eq!((v["javaConfig"]["a"]["minRAM"].as_str(), v["javaConfig"]["a"]["maxRAM"].as_str()), (Some("4G"), Some("4G")));
        assert_eq!(v["javaConfig"]["b"]["maxRAM"], "6G");
        assert_eq!(v["gameConfig"]["b"], json!({ "resWidth": 1600, "resHeight": 900, "fullscreen": true }));
    }

    #[test]
    fn without_global_memory_the_profile_keeps_its_own() {
        let mut c = test_config(json!({
            "settings": { "game": { "resWidth": 1600 } },
            "javaConfig": { "a": { "minRAM": "3G", "maxRAM": "3G", "executable": null } }
        }));
        c.apply_game_settings("a", None, 16 * GB);
        assert_eq!(c.value()["javaConfig"]["a"]["maxRAM"], "3G");
        assert_eq!(c.value()["gameConfig"]["a"]["resWidth"], 1600);
    }

    #[test]
    fn only_java_inside_the_runtime_folder_is_shown() {
        let c = test_config(json!({ "javaConfig": {
            "rp": { "executable": "/dados/.OblyviumLauncher/runtime/java-21/bin/java" },
            "outro": { "executable": "/dados/.OblyviumLauncher/runtime-velho/bin/java" }
        }}));
        assert_eq!(c.profile_settings("rp", ">=21.x").java_path.as_deref(), Some("/dados/.OblyviumLauncher/runtime/java-21/bin/java"));
        assert_eq!(c.profile_settings("outro", ">=21.x").java_path, None);
        assert_eq!(c.profile_settings("sem-chave", ">=17.x").java_supported, ">=17.x");
        if cfg!(windows) {
            assert!(c.is_managed_java("/DADOS/.OBLYVIUMLAUNCHER/RUNTIME/X/BIN/JAVA"));
        }
    }

    #[test]
    fn pack_mod_choice_is_saved_per_key_and_forgotten_with_the_profile() {
        let mut c = test_config(json!({ "javaConfig": { "rp@a1b2c3d4": {} }, "gameConfig": { "rp@a1b2c3d4": {} } }));
        c.set_pack_mod_enabled("rp", &["a:opt".into(), "a:child".into()], false);
        c.set_pack_mod_enabled("rp@a1b2c3d4", &["a:opt".into()], false);
        assert_eq!(
            c.value()["modConfigurations"],
            json!([
                { "id": "rp", "mods": { "a:opt": { "value": true, "mods": { "a:child": false } } } },
                { "id": "rp@a1b2c3d4", "mods": { "a:opt": false } }
            ])
        );
        assert!(c.mod_configuration("rp").is_some());
        c.remove_profile_config("rp@a1b2c3d4");
        assert_eq!(c.value()["modConfigurations"].as_array().unwrap().len(), 1);
        assert!(c.value()["javaConfig"].get("rp@a1b2c3d4").is_none());
        assert!(c.value()["gameConfig"].get("rp@a1b2c3d4").is_none());
    }

    #[test]
    fn java_executable_is_read_and_written() {
        let mut c = test_config(json!({ "javaConfig": { "rp": { "minRAM": "3G", "maxRAM": "3G", "executable": null } } }));
        assert_eq!(c.java_executable("rp"), None);
        c.set_java_executable("rp", "/d/runtime/x64/jdk-25/bin/java");
        assert_eq!(c.java_executable("rp"), Some("/d/runtime/x64/jdk-25/bin/java"));
        assert_eq!(c.value()["javaConfig"]["rp"]["maxRAM"], "3G");
        c.set_java_executable("novo", "/x");
        assert_eq!(c.java_executable("novo"), Some("/x"));
    }

    #[test]
    fn under_runtime_means_inside_the_data_folder_runtime() {
        let data = Path::new("/d/dados");
        assert!(is_under_runtime(data, &data.join("runtime").join("x64").join("jdk").to_string_lossy()));
        assert!(!is_under_runtime(data, &data.join("runtime-velho").join("java").to_string_lossy()));
        assert!(!is_under_runtime(data, "/usr/bin/java"));
    }
}
