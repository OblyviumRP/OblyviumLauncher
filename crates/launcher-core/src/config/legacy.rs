//! Limpeza única do que sobrou do launcher NationNetwork (legacymigration.js).

use serde_json::Value;
use std::path::Path;

const LEGACY_DATA_DIR: &str = ".NationNetworkLauncher";

/// Caminho absoluto, sem barra no fim e em minúsculas, como o `normalize` da 5.x.
fn normalize(dir: &str) -> String {
    let abs = std::path::absolute(dir).unwrap_or_else(|_| dir.into());
    abs.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Troca a pasta padrão antiga pela nova e esquece o Java que morava dentro dela (é achado ou baixado de
/// novo). Pasta escolhida pelo jogador fica como está. Devolve se mudou algo.
pub fn migrate_legacy_data_directory(config: &mut Value, sys_root: &Path, data_path: &Path) -> bool {
    let Some(current) = config.pointer("/settings/launcher/dataDirectory").and_then(Value::as_str) else {
        return false;
    };
    let legacy = normalize(&sys_root.join(LEGACY_DATA_DIR).to_string_lossy());
    if normalize(current) != legacy {
        return false;
    }
    config["settings"]["launcher"]["dataDirectory"] = Value::from(data_path.to_string_lossy());
    let prefix = format!("{legacy}{}", std::path::MAIN_SEPARATOR);
    if let Some(java) = config.get_mut("javaConfig").and_then(Value::as_object_mut) {
        for entry in java.values_mut() {
            let inside = entry.get("executable").and_then(Value::as_str).is_some_and(|exe| normalize(exe).starts_with(&prefix));
            if inside {
                entry["executable"] = Value::Null;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn sys() -> PathBuf {
        std::env::temp_dir().join("obly-sys")
    }

    fn data() -> PathBuf {
        sys().join(".OblyviumLauncher")
    }

    fn old(sub: &str) -> String {
        sys().join(".NationNetworkLauncher").join(sub).to_string_lossy().into_owned()
    }

    #[test]
    fn swaps_the_old_default_for_oblyvium() {
        let mut c = json!({"settings":{"launcher":{"dataDirectory": old("")}}});
        assert!(migrate_legacy_data_directory(&mut c, &sys(), &data()));
        assert_eq!(c["settings"]["launcher"]["dataDirectory"], data().to_str().unwrap());
    }

    #[test]
    fn compares_ignoring_case_and_trailing_slash() {
        let dir = format!("{}/", sys().join(".NationNetworkLauncher").to_string_lossy().to_uppercase());
        let mut c = json!({"settings":{"launcher":{"dataDirectory": dir}}});
        assert!(migrate_legacy_data_directory(&mut c, &sys(), &data()));
    }

    #[test]
    fn clears_java_inside_old_folder_and_keeps_others() {
        let mut c = json!({
            "settings":{"launcher":{"dataDirectory": old("")}},
            "javaConfig":{
                "a":{"executable": old("runtime/x64/bin/javaw.exe")},
                "b":{"executable": "C:/Java/bin/javaw.exe"},
                "c":{"executable": null}
            }
        });
        assert!(migrate_legacy_data_directory(&mut c, &sys(), &data()));
        assert_eq!(c["javaConfig"]["a"]["executable"], Value::Null);
        assert_eq!(c["javaConfig"]["b"]["executable"], "C:/Java/bin/javaw.exe");
    }

    #[test]
    fn leaves_a_folder_the_player_chose() {
        let mut c = json!({"settings":{"launcher":{"dataDirectory": "D:/Jogos/Oblyvium"}}});
        assert!(!migrate_legacy_data_directory(&mut c, &sys(), &data()));
        assert_eq!(c["settings"]["launcher"]["dataDirectory"], "D:/Jogos/Oblyvium");
    }

    #[test]
    fn accepts_incomplete_config() {
        assert!(!migrate_legacy_data_directory(&mut json!({}), &sys(), &data()));
        assert!(!migrate_legacy_data_directory(&mut json!({"settings":null}), &sys(), &data()));
    }

    #[test]
    fn nation_network_launcher2_folder_is_not_the_old_one() {
        let dir = sys().join(".NationNetworkLauncher2");
        let mut c = json!({
            "settings":{"launcher":{"dataDirectory": dir.to_string_lossy()}},
            "javaConfig":{"a":{"executable": dir.join("runtime/bin/javaw.exe").to_string_lossy()}}
        });
        let java = c["javaConfig"]["a"]["executable"].clone();
        assert!(!migrate_legacy_data_directory(&mut c, &sys(), &data()));
        assert_eq!(c["settings"]["launcher"]["dataDirectory"], dir.to_string_lossy().as_ref());
        assert_eq!(c["javaConfig"]["a"]["executable"], java);
    }
}
