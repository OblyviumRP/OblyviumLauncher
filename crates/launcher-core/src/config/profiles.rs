//! Perfis de cada servidor em `config.profiles` (profiles.js e a parte de profilemanager.js que só mexe na
//! config). Formato: `{ "<servidor>": { "selected": id, "list": [{ id, name, icon, created }] } }`.

use super::Config;
use serde::Serialize;
use serde_json::{json, Value};

pub const DEFAULT_ID: &str = "padrao";
pub const DEFAULT_NAME: &str = "Padrão";
pub const ICONS: [&str; 8] = ["espada", "escudo", "machado", "arco", "picareta", "livro", "pocao", "coroa"];

/// Mesmo formato de `ProfileInfo` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub created: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ServerProfiles {
    pub selected: String,
    pub list: Vec<ProfileInfo>,
}

pub fn config_key(server: &str, profile: &str) -> String {
    if profile == DEFAULT_ID {
        server.to_string()
    } else {
        format!("{server}@{profile}")
    }
}

/// `padrao` ou 8 dígitos hexadecimais minúsculos: o id vira nome de pasta.
fn valid_id(id: &str) -> bool {
    id == DEFAULT_ID || (id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// Nome sem espaços nas pontas, de 1 a 32 unidades UTF-16, como o `length` do JS.
pub fn validate_name(name: &str) -> Option<String> {
    let n = name.trim();
    (1..=32).contains(&n.encode_utf16().count()).then(|| n.to_string())
}

/// Conserta a entrada do servidor (profiles.js: ensureServer). `now` em ISO, para um perfil padrão novo.
pub fn ensure_server(store: &mut Value, server: &str, now: &str) {
    if !store.is_object() {
        *store = json!({});
    }
    let entry = store.as_object_mut().expect("objeto").entry(server.to_string()).or_insert(Value::Null);
    if !entry.is_object() {
        *entry = json!({ "selected": DEFAULT_ID, "list": [] });
    }
    let mut list: Vec<Value> = entry["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["id"].as_str().is_some_and(valid_id))
        .cloned()
        .collect();
    if !list.iter().any(|p| p["id"] == DEFAULT_ID) {
        list.insert(0, json!({ "id": DEFAULT_ID, "name": DEFAULT_NAME, "icon": ICONS[0], "created": now }));
    }
    let selected_ok = entry["selected"].as_str().is_some_and(|s| list.iter().any(|p| p["id"] == s));
    entry["list"] = Value::Array(list);
    if !selected_ok {
        entry["selected"] = DEFAULT_ID.into();
    }
}

fn unknown(server: &str, profile: &str) -> String {
    format!("Unknown profile {profile} for {server}")
}

/// Data em ISO e UTC, como o `toISOString` do JS.
pub fn iso_utc(ms: u64) -> String {
    let (secs, milli) = (ms / 1000, ms % 1000);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // civil_from_days (H. Hinnant).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn now_iso() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    iso_utc(ms)
}

impl Config {
    pub fn ensure_profiles(&mut self, server: &str, now: &str) {
        ensure_server(&mut self.value["profiles"], server, now);
    }

    /// Perfis de um servidor, sem mudar a config (uma entrada que falta aparece só com o padrão).
    pub fn profiles(&self, server: &str) -> ServerProfiles {
        let mut store = json!({});
        store[server] = self.value["profiles"][server].clone();
        ensure_server(&mut store, server, "");
        let entry = &store[server];
        ServerProfiles {
            selected: entry["selected"].as_str().unwrap_or(DEFAULT_ID).to_string(),
            list: entry["list"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    let id = p["id"].as_str().unwrap_or_default().to_string();
                    ProfileInfo {
                        name: p["name"].as_str().unwrap_or_default().to_string(),
                        icon: p["icon"].as_str().unwrap_or(ICONS[0]).to_string(),
                        created: p["created"].as_str().filter(|c| !c.is_empty()).map(str::to_string),
                        is_default: id == DEFAULT_ID,
                        id,
                    }
                })
                .collect(),
        }
    }

    /// Chaves de configuração do servidor, na ordem da lista; o padrão primeiro (profilemanager.js: configKeys).
    pub fn config_keys(&self, server: &str) -> Vec<String> {
        self.profiles(server).list.iter().map(|p| config_key(server, &p.id)).collect()
    }

    fn profile_mut(&mut self, server: &str, profile: &str) -> Option<&mut Value> {
        self.value["profiles"][server]["list"].as_array_mut()?.iter_mut().find(|p| p["id"] == profile)
    }

    pub fn select_profile(&mut self, server: &str, profile: &str, now: &str) -> Result<(), String> {
        self.ensure_profiles(server, now);
        self.profile_mut(server, profile).ok_or_else(|| unknown(server, profile))?;
        self.value["profiles"][server]["selected"] = profile.into();
        Ok(())
    }

    /// Ícone desconhecido é ignorado, como na 5.x.
    pub fn update_profile(&mut self, server: &str, profile: &str, name: Option<&str>, icon: Option<&str>, now: &str) -> Result<(), String> {
        self.ensure_profiles(server, now);
        let p = self.profile_mut(server, profile).ok_or_else(|| unknown(server, profile))?;
        if let Some(name) = name {
            p["name"] = validate_name(name).ok_or("Invalid profile name")?.into();
        }
        if let Some(icon) = icon.filter(|i| ICONS.contains(i)) {
            p["icon"] = icon.into();
        }
        Ok(())
    }

    // shortcut: só tira o perfil da config; mandar a pasta `.perfis/<id>` para a lixeira (profilemanager.js:
    // remove) é escrita na pasta de dados e entra na Fase 3.
    pub fn remove_profile(&mut self, server: &str, profile: &str, now: &str) -> Result<(), String> {
        if profile == DEFAULT_ID {
            return Err("The default profile cannot be removed".into());
        }
        self.ensure_profiles(server, now);
        let entry = &mut self.value["profiles"][server];
        let list = entry["list"].as_array_mut().expect("lista");
        let i = list.iter().position(|p| p["id"] == profile).ok_or_else(|| unknown(server, profile))?;
        list.remove(i);
        if entry["selected"] == profile {
            entry["selected"] = DEFAULT_ID.into();
        }
        self.remove_profile_config(&config_key(server, profile));
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use serde_json::json;

    const NOW: &str = "2026-10-14T19:00:00.000Z";

    fn ids(store: &Value, server: &str) -> Vec<String> {
        store[server]["list"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect()
    }

    fn with_profile() -> Config {
        test_config(json!({
            "profiles": { "rp": { "selected": "padrao", "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
                { "id": "a1b2c3d4", "name": "Leve", "icon": "livro", "created": NOW }
            ]}},
            "javaConfig": { "rp@a1b2c3d4": { "maxRAM": "8G" } },
            "gameConfig": { "rp@a1b2c3d4": { "fullscreen": true } },
            "modConfigurations": [{ "id": "rp@a1b2c3d4", "mods": {} }, { "id": "rp", "mods": {} }]
        }))
    }

    #[test]
    fn empty_store_gets_the_default_profile() {
        let mut s = json!({});
        ensure_server(&mut s, "rp", NOW);
        assert_eq!(
            s["rp"],
            json!({ "selected": "padrao", "list": [{ "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW }] })
        );
    }

    #[test]
    fn broken_entries_are_rebuilt() {
        for entry in [json!({}), json!({ "list": null }), json!("corrompido"), json!([]), json!({ "selected": "sumiu", "list": [] })] {
            let mut s = json!({ "rp": entry.clone() });
            ensure_server(&mut s, "rp", NOW);
            assert_eq!(ids(&s, "rp"), ["padrao"], "{entry}");
            assert_eq!(s["rp"]["selected"], "padrao");
        }
    }

    #[test]
    fn invalid_ids_are_dropped() {
        let mut s = json!({ "rp": { "selected": "..", "list": [
            null, "x", { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
            { "id": "" }, { "id": ".." }, { "id": "../.." }, { "id": "ABC" }, { "id": "a1b2c3d4" }
        ]}});
        ensure_server(&mut s, "rp", NOW);
        assert_eq!(ids(&s, "rp"), ["padrao", "a1b2c3d4"]);
        assert_eq!(s["rp"]["selected"], "padrao");
    }

    #[test]
    fn ensure_is_idempotent_and_keeps_created() {
        let mut s = json!({});
        ensure_server(&mut s, "rp", NOW);
        ensure_server(&mut s, "rp", "2027-01-01T00:00:00.000Z");
        assert_eq!(ids(&s, "rp").len(), 1);
        assert_eq!(s["rp"]["list"][0]["created"], NOW);
    }

    #[test]
    fn config_key_uses_the_server_id_for_the_default_profile() {
        assert_eq!(config_key("oblyvium", "padrao"), "oblyvium");
        assert_eq!(config_key("oblyvium", "a1b2c3d4"), "oblyvium@a1b2c3d4");
    }

    #[test]
    fn validate_name_trims_and_counts_utf16() {
        assert_eq!(validate_name("  Leve  ").as_deref(), Some("Leve"));
        assert_eq!(validate_name("   "), None);
        assert_eq!(validate_name(&"x".repeat(33)), None);
        assert!(validate_name(&"x".repeat(32)).is_some());
        assert!(validate_name(&"😀".repeat(16)).is_some());
        assert_eq!(validate_name(&"😀".repeat(17)), None);
    }

    #[test]
    fn profiles_view_marks_the_default_and_lists_config_keys() {
        let c = with_profile();
        let p = c.profiles("rp");
        assert_eq!(p.selected, "padrao");
        assert!(p.list[0].is_default && !p.list[1].is_default);
        assert_eq!(p.list[1].created.as_deref(), Some(NOW));
        assert_eq!(c.config_keys("rp"), ["rp", "rp@a1b2c3d4"]);
        assert_eq!(c.config_keys("sem-entrada"), ["sem-entrada"]);
    }

    #[test]
    fn select_and_update_profile() {
        let mut c = with_profile();
        c.select_profile("rp", "a1b2c3d4", NOW).unwrap();
        assert_eq!(c.profiles("rp").selected, "a1b2c3d4");
        c.update_profile("rp", "a1b2c3d4", Some("Completo"), Some("coroa"), NOW).unwrap();
        assert_eq!((c.profiles("rp").list[1].name.as_str(), c.profiles("rp").list[1].icon.as_str()), ("Completo", "coroa"));
        assert!(c.select_profile("rp", "nao-existe", NOW).unwrap_err().contains("Unknown profile"));
    }

    #[test]
    fn update_refuses_blank_name_and_ignores_unknown_icon() {
        let mut c = with_profile();
        assert!(c.update_profile("rp", "a1b2c3d4", Some("   "), None, NOW).unwrap_err().contains("Invalid profile name"));
        c.update_profile("rp", "a1b2c3d4", None, Some("nao-existe"), NOW).unwrap();
        assert_eq!(c.profiles("rp").list[1].icon, "livro");
    }

    #[test]
    fn remove_resets_selection_and_forgets_the_profile_config() {
        let mut c = with_profile();
        c.select_profile("rp", "a1b2c3d4", NOW).unwrap();
        c.remove_profile("rp", "a1b2c3d4", NOW).unwrap();
        let v = c.value();
        assert_eq!(c.profiles("rp").selected, "padrao");
        assert_eq!(c.profiles("rp").list.len(), 1);
        assert!(v["javaConfig"].get("rp@a1b2c3d4").is_none());
        assert_eq!(v["modConfigurations"], json!([{ "id": "rp", "mods": {} }]));
        assert!(c.clone().remove_profile("rp", "padrao", NOW).unwrap_err().contains("cannot be removed"));
        assert!(c.clone().remove_profile("rp", "nao-existe", NOW).unwrap_err().contains("Unknown profile"));
    }

    #[test]
    fn iso_utc_matches_js_to_iso_string() {
        assert_eq!(iso_utc(1_792_004_400_000), NOW);
        assert_eq!(iso_utc(1_709_251_199_999), "2024-02-29T23:59:59.999Z");
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00.000Z");
    }
}
