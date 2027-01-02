//! `config.json` no mesmo formato da 5.x (configmanager.js).

pub mod accounts;
pub mod java;
pub mod legacy;
pub mod migration;
pub mod preset;
pub mod profiles;
pub mod ram;
pub mod settings;
pub(crate) mod vault;

#[cfg(test)]
mod import_tests;

use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Pasta de dados padrão dentro de `sys_root`.
pub const DATA_DIR: &str = ".OblyviumLauncher";
/// Objetos que a validação não completa com padrões (configmanager.js: validationBlacklist).
const VALIDATION_BLACKLIST: [&str; 2] = ["authenticationDatabase", "javaConfig"];

#[derive(Clone)]
pub struct Config {
    path: PathBuf,
    value: Value,
}

pub struct Loaded {
    pub config: Config,
    /// Nem a config nova nem a antiga existiam (configmanager.js: firstLaunch).
    pub first_launch: bool,
}

/// Onde fica a pasta de dados: `APPDATA` se existir, senão `~/Library/Application Support` no macOS e `HOME`
/// no resto, como o `sysRoot` da 5.x.
pub fn sys_root() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return appdata.into();
    }
    let home = PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty()).unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home
    }
}

pub fn default_config(data_path: &Path) -> Value {
    json!({
        "settings": {
            "game": {
                "resWidth": 1280,
                "resHeight": 720,
                "fullscreen": false,
                "autoConnectServer": true,
                "hideLauncherWhilePlaying": true,
                "launcherOnPlay": null,
                "maxRAM": null
            },
            "launcher": {
                "allowPrerelease": false,
                "discordPresence": true,
                "dataDirectory": data_path.to_string_lossy(),
                "language": null,
                "maximized": false
            }
        },
        "newsCache": { "date": null, "content": null, "dismissed": false },
        "clientToken": null,
        "selectedServer": null,
        "selectedAccount": null,
        "authenticationDatabase": {},
        "modConfigurations": [],
        "javaConfig": {},
        "gameConfig": {},
        "profiles": {},
        "notificationsSeen": []
    })
}

/// Completa `dest` com as chaves de `src` que faltam, descendo nos objetos (configmanager.js: validateKeySet).
/// Diferença: um objeto padrão que está `null` no arquivo volta ao padrão (na 5.x isso dava erro ao abrir).
fn validate_key_set(src: &Value, dest: &mut Value) {
    let (Some(src), Some(dest)) = (src.as_object(), dest.as_object_mut()) else {
        return;
    };
    for (key, default) in src {
        match dest.get_mut(key) {
            None => {
                dest.insert(key.clone(), default.clone());
            }
            Some(current) if default.is_object() && !VALIDATION_BLACKLIST.contains(&key.as_str()) => {
                if current.is_null() {
                    *current = default.clone();
                } else {
                    validate_key_set(default, current);
                }
            }
            Some(_) => {}
        }
    }
}

fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // rename falha entre discos; a 5.x usava fs.moveSync, que copia nesse caso.
    fs::copy(from, to)?;
    fs::remove_file(from)
}

/// `move_legacy`: adota a config antiga (`<sys_root>/.OblyviumLauncher/config.json`) quando não há
/// `config.json` na pasta do launcher. Com `false` a antiga fica onde está e não conta para `first_launch`.
pub fn load(launcher_dir: &Path, sys_root: &Path, move_legacy: bool) -> io::Result<Loaded> {
    let data_path = sys_root.join(DATA_DIR);
    let path = launcher_dir.join("config.json");
    let legacy_path = data_path.join("config.json");
    let legacy_exists = move_legacy && legacy_path.exists();
    let first_launch = !path.exists() && !legacy_exists;
    let defaults = default_config(&data_path);

    if !path.exists() {
        fs::create_dir_all(launcher_dir)?;
        if legacy_exists {
            move_file(&legacy_path, &path)?;
        } else {
            let config = Config { path, value: defaults };
            config.save()?;
            return Ok(Loaded { config, first_launch });
        }
    }

    // Erro de leitura (antivírus, EPERM) não é arquivo corrompido: sobe o erro em vez de apagar uma config boa.
    let bytes = fs::read(&path)?;
    let value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(mut value) if value.is_object() => {
            validate_key_set(&defaults, &mut value);
            vault::open(&mut value);
            legacy::migrate_legacy_data_directory(&mut value, sys_root, &data_path);
            value
        }
        _ => {
            fs::copy(&path, path.with_extension("json.corrupt"))?;
            defaults
        }
    };
    let config = Config { path, value };
    config.save()?;
    Ok(Loaded { config, first_launch })
}

impl Config {
    pub fn selected_server(&self) -> Option<&str> {
        self.value["selectedServer"].as_str()
    }

    pub fn set_selected_server(&mut self, id: &str) {
        self.value["selectedServer"] = id.into();
    }

    /// O modpack escolhido (o `localStorage oblyvium.instancia` da 5.x). Fora dos padrões: só existe quando há um.
    pub fn selected_instance(&self) -> Option<&str> {
        self.value["selectedInstance"].as_str()
    }

    pub fn set_selected_instance(&mut self, id: Option<&str>) {
        match id {
            Some(id) => self.value["selectedInstance"] = id.into(),
            None => {
                if let Some(o) = self.value.as_object_mut() {
                    o.shift_remove("selectedInstance");
                }
            }
        }
    }

    /// Tempo jogado nos servidores oficiais, em ms, por id do servidor. Fora dos padrões: só existe depois de jogar.
    pub fn play_times(&self) -> std::collections::BTreeMap<String, f64> {
        self.value["playTime"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()
    }

    pub fn add_play_time(&mut self, server: &str, ms: f64) {
        let cur = self.value["playTime"][server].as_f64().unwrap_or(0.0);
        if !self.value["playTime"].is_object() {
            self.value["playTime"] = json!({});
        }
        self.value["playTime"][server] = json!(cur + ms);
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Grava num `.tmp` e troca, para uma queda no meio nunca deixar meio arquivo. Os tokens vão cifrados.
    pub fn save(&self) -> io::Result<()> {
        let mut value = self.value.clone();
        vault::seal(&mut value);
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
        serde::Serialize::serialize(&value, &mut ser).map_err(io::Error::other)?;
        let tmp = self.path.with_extension("json.tmp");
        // sync_all antes do rename: uma queda de energia não pode deixar o config.json vazio.
        let mut f = fs::File::create(&tmp)?;
        // O arquivo tem os tokens: no macOS e no Linux, só o dono lê. Pasta sem chmod (pendrive FAT) ainda grava.
        #[cfg(unix)]
        if let Err(e) = f.set_permissions(<fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600)) {
            eprintln!("[config] sem permissão 0600 em {}: {e}", tmp.display());
        }
        io::Write::write_all(&mut f, &out)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &self.path)
    }

    /// Objeto `settings.<section>` para alterar. A validação garante que existe; se o arquivo trouxe outra
    /// coisa no lugar, a alteração é ignorada em vez de apagar o que está lá.
    fn section_mut(&mut self, section: &str) -> Option<&mut serde_json::Map<String, Value>> {
        self.value.pointer_mut(&format!("/settings/{section}")).and_then(Value::as_object_mut)
    }
}

/// Config em memória com os padrões, para testes.
#[cfg(test)]
pub(crate) fn test_config(mut value: Value) -> Config {
    validate_key_set(&default_config(Path::new("/dados/.OblyviumLauncher")), &mut value);
    Config { path: "config.json".into(), value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_time_adds_per_server() {
        let mut c = test_config(serde_json::json!({}));
        assert!(c.play_times().is_empty());
        c.add_play_time("oblyvium", 1000.0);
        c.add_play_time("oblyvium", 500.0);
        c.add_play_time("vulkan", 10.0);
        assert_eq!(c.play_times(), [("oblyvium".to_string(), 1500.0), ("vulkan".to_string(), 10.0)].into());
    }

    #[test]
    fn selected_instance_round_trips() {
        let mut c = test_config(serde_json::json!({}));
        assert_eq!(c.selected_instance(), None);
        c.set_selected_instance(Some("a"));
        assert_eq!(c.selected_instance(), Some("a"));
        c.set_selected_instance(None);
        assert!(c.value().get("selectedInstance").is_none());
        let c = test_config(serde_json::json!({ "selectedInstance": 5 }));
        assert_eq!(c.selected_instance(), None);
    }
    use std::fs;

    fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let launcher = tmp.path().join("Oblyvium Launcher");
        let sys = tmp.path().join("sys");
        fs::create_dir_all(&sys).unwrap();
        (tmp, launcher, sys)
    }

    #[test]
    fn null_settings_loads_with_defaults() {
        let (_t, launcher, sys) = dirs();
        fs::create_dir_all(&launcher).unwrap();
        fs::write(launcher.join("config.json"), r#"{"settings":null}"#).unwrap();
        let l = load(&launcher, &sys, true).unwrap();
        assert_eq!(l.config.value["settings"]["game"]["resWidth"], 1280);
    }

    #[test]
    fn first_launch_writes_defaults() {
        let (_t, launcher, sys) = dirs();
        let l = load(&launcher, &sys, true).unwrap();
        assert!(l.first_launch);
        let saved: Value = serde_json::from_slice(&fs::read(launcher.join("config.json")).unwrap()).unwrap();
        assert_eq!(saved["settings"]["game"]["resWidth"], 1280);
        assert_eq!(saved["settings"]["launcher"]["dataDirectory"], sys.join(".OblyviumLauncher").to_str().unwrap());
        assert_eq!(saved["notificationsSeen"], serde_json::json!([]));
    }

    #[test]
    fn save_replaces_the_whole_file_and_leaves_no_tmp() {
        let (_t, launcher, sys) = dirs();
        let l = load(&launcher, &sys, true).unwrap();
        l.config.save().unwrap();
        assert!(!launcher.join("config.json.tmp").exists());
        let text = fs::read_to_string(launcher.join("config.json")).unwrap();
        assert!(text.starts_with("{\n    \"settings\""), "4 espaços, como o JSON.stringify da 5.x");
    }

    #[test]
    fn tokens_of_an_older_version_are_sealed_in_the_file_and_open_again() {
        let (_t, launcher, sys) = dirs();
        fs::create_dir_all(&launcher).unwrap();
        let acc = json!({"type": "microsoft", "accessToken": "MC-aberto", "expiresAt": 5, "microsoft": {"access_token": "MS-aberto", "refresh_token": "RT-aberto", "expires_at": 6}});
        fs::write(launcher.join("config.json"), json!({"authenticationDatabase": {"a": acc}}).to_string()).unwrap();
        // A segunda volta lê o arquivo já cifrado pela primeira.
        for _ in 0..2 {
            let l = load(&launcher, &sys, true).unwrap();
            assert_eq!(l.config.value()["authenticationDatabase"]["a"], acc);
            let text = fs::read_to_string(launcher.join("config.json")).unwrap();
            assert!(!text.contains("-aberto"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(launcher.join("config.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn corrupt_config_is_kept_as_corrupt_before_new_one() {
        let (_t, launcher, sys) = dirs();
        fs::create_dir_all(&launcher).unwrap();
        fs::write(launcher.join("config.json"), "{ quebrado").unwrap();
        let l = load(&launcher, &sys, true).unwrap();
        assert!(!l.first_launch);
        assert_eq!(fs::read_to_string(launcher.join("config.json.corrupt")).unwrap(), "{ quebrado");
        assert_eq!(l.config.value()["settings"]["game"]["resHeight"], 720);
    }

    #[test]
    fn json_that_is_not_an_object_counts_as_corrupt() {
        let (_t, launcher, sys) = dirs();
        fs::create_dir_all(&launcher).unwrap();
        fs::write(launcher.join("config.json"), "null").unwrap();
        load(&launcher, &sys, true).unwrap();
        assert!(launcher.join("config.json.corrupt").exists());
    }

    #[test]
    fn read_error_does_not_reset_a_good_config() {
        let (_t, launcher, sys) = dirs();
        // Uma pasta no lugar do arquivo: a leitura falha sem ser JSON inválido.
        fs::create_dir_all(launcher.join("config.json")).unwrap();
        assert!(load(&launcher, &sys, true).is_err());
        assert!(!launcher.join("config.json.corrupt").exists());
    }

    #[test]
    fn missing_keys_get_defaults_and_existing_values_stay() {
        let (_t, launcher, sys) = dirs();
        fs::create_dir_all(&launcher).unwrap();
        fs::write(
            launcher.join("config.json"),
            r#"{"settings":{"game":{"resWidth":1920}},"authenticationDatabase":{"a":{"x":1}},"extra":true}"#,
        )
        .unwrap();
        let l = load(&launcher, &sys, true).unwrap();
        let v = l.config.value();
        assert_eq!(v["settings"]["game"]["resWidth"], 1920);
        assert_eq!(v["settings"]["game"]["resHeight"], 720);
        assert_eq!(v["settings"]["launcher"]["discordPresence"], true);
        assert_eq!(v["authenticationDatabase"], serde_json::json!({"a":{"x":1}}));
        assert_eq!(v["extra"], true);
    }

    #[test]
    fn legacy_config_in_data_dir_is_moved() {
        let (_t, launcher, sys) = dirs();
        let legacy = sys.join(".OblyviumLauncher");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("config.json"), r#"{"selectedServer":"rp"}"#).unwrap();
        let l = load(&launcher, &sys, true).unwrap();
        assert!(!l.first_launch);
        assert!(!legacy.join("config.json").exists());
        assert_eq!(l.config.value()["selectedServer"], "rp");
    }

    #[test]
    fn legacy_config_stays_when_not_moving() {
        let (_t, launcher, sys) = dirs();
        let legacy = sys.join(".OblyviumLauncher");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("config.json"), r#"{"selectedServer":"rp"}"#).unwrap();
        let l = load(&launcher, &sys, false).unwrap();
        assert!(l.first_launch);
        assert_eq!(fs::read_to_string(legacy.join("config.json")).unwrap(), r#"{"selectedServer":"rp"}"#);
        assert!(l.config.value()["selectedServer"].is_null());
        assert!(launcher.join("config.json").exists());
    }
}
