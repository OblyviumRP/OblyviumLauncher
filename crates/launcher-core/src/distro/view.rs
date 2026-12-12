//! O que a interface lê da distribuição (electron.ts: mapServer, profiles, packMods, profileSettings, gameSettings).

use super::packmods::{self, PackMod};
use super::{sync, Distribution, Server};
use crate::config::java::ProfileSettings;
use crate::config::profiles::{config_key, ServerProfiles};
use crate::config::settings::GameSettings;
use crate::config::Config;
use serde::Serialize;
use serde_json::Map;
use std::collections::BTreeMap;

/// Mesmo formato de `ServerInfo` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mc_version: String,
    pub version: String,
    pub loader: String,
    pub icon: Option<String>,
    pub background: Option<String>,
    pub address: Option<String>,
    pub main: bool,
    pub scene: &'static str,
    pub pack_mod_count: usize,
    pub kind: &'static str,
    pub group: &'static str,
}

/// Tudo que a interface lê da distribuição; os comandos que mudam servidor, perfil ou mod devolvem um novo.
/// As chaves de `pack_mods` e `profile_settings` são as chaves de configuração (`servidor` ou `servidor@perfil`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistroView {
    pub servers: Vec<ServerInfo>,
    pub selected_server_id: Option<String>,
    pub profiles: BTreeMap<String, ServerProfiles>,
    pub pack_mods: BTreeMap<String, Vec<PackMod>>,
    pub profile_settings: BTreeMap<String, ProfileSettings>,
    pub game_settings: GameSettings,
    /// Os modpacks dos jogadores por id (a tela lê as configurações deles daqui); vazio até `instances::view::add`.
    pub instances: BTreeMap<String, crate::instances::store::Instance>,
    /// Tempo jogado nos servidores oficiais (ms por id); o dos modpacks fica em `instances`.
    pub play_time: BTreeMap<String, f64>,
}

const SCENES: [&str; 6] = ["arcane", "ember", "tide", "grove", "dusk", "frost"];

/// Cena do card: a principal é `arcane`; as outras saem de um hash do id (electron.ts: sceneFor).
pub fn scene_for(id: &str, main: bool) -> &'static str {
    if main {
        return SCENES[0];
    }
    // `for (const c of id)` + `charCodeAt(0)`: só a primeira metade UTF-16 de cada caractere entra.
    let h = id
        .chars()
        .map(|c| c.encode_utf16(&mut [0u16; 2])[0])
        .fold(7u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)));
    SCENES[1 + (h % 5) as usize]
}

/// Tira o que casa com `<[^>]+>` e as pontas em branco (electron.ts: stripTags).
pub fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].find('>') {
            Some(j) if j > 0 => rest = &rest[i + j + 2..],
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

pub fn map_server(s: &Server) -> ServerInfo {
    let raw = &s.raw;
    let text = |k: &str| raw[k].as_str().unwrap_or_default().to_string();
    let id = s.id().to_string();
    let description = text("description");
    // Primeiro módulo de loader, como o getServerTarget do modrinth.js.
    let loader = s
        .modules
        .iter()
        .find_map(|m| match m.kind.as_str() {
            "Forge" | "ForgeHosted" => Some("Forge"),
            "Fabric" => Some("Fabric"),
            _ => None,
        })
        .unwrap_or("Vanilla");
    let url = |k: &str, schemes: &[&str]| raw[k].as_str().filter(|u| schemes.iter().any(|p| u.starts_with(p))).map(str::to_string);
    ServerInfo {
        name: raw["name"].as_str().unwrap_or(&id).to_string(),
        // shortcut: procura "running minecraft" sem o limite de palavra (\b) do regex da 5.x; só muda algo
        // se a frase vier colada em outra palavra.
        description: if description.to_lowercase().contains("running minecraft") { String::new() } else { strip_tags(&description) },
        mc_version: text("minecraftVersion"),
        version: text("version"),
        loader: loader.to_string(),
        icon: url("icon", &["http:", "https:", "file:"]),
        background: url("background", &["http:", "https:"]),
        address: raw["address"].as_str().map(str::to_string),
        main: s.main,
        scene: scene_for(&id, s.main),
        pack_mod_count: packmods::count(&packmods::tree(&s.modules, &Map::new(), &[], true)),
        kind: "official",
        // Mesmo critério do launcher antigo: o id diz se o servidor é Vulkan.
        group: if id.to_lowercase().contains("vulkan") { "Vulkan" } else { "OpenGL" },
        id,
    }
}

pub fn view(config: &Config, distro: &Distribution, total: u64) -> DistroView {
    let empty = Map::new();
    let mut v = DistroView {
        servers: distro.servers.iter().filter(|s| s.listed()).map(map_server).collect(),
        selected_server_id: config.selected_server().map(str::to_string),
        profiles: BTreeMap::new(),
        pack_mods: BTreeMap::new(),
        profile_settings: BTreeMap::new(),
        game_settings: config.game_settings(&sync::rams(distro), total),
        instances: BTreeMap::new(),
        play_time: config.play_times(),
    };
    for s in distro.servers.iter().filter(|s| s.listed()) {
        let profiles = config.profiles(s.id());
        for p in &profiles.list {
            let key = config_key(s.id(), &p.id);
            let conf = config.mod_configuration(&key).unwrap_or(&empty);
            v.pack_mods.insert(key.clone(), packmods::tree(&s.modules, conf, &[], true));
            v.profile_settings.insert(key.clone(), config.profile_settings(&key, &s.java.supported));
        }
        v.profiles.insert(s.id().to_string(), profiles);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ram::GB;
    use crate::config::test_config;
    use crate::distro::sync::{sync, tests::distro};
    use serde_json::json;

    fn keys(v: serde_json::Value) -> Vec<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn scene_matches_the_old_hash() {
        assert_eq!(scene_for("qualquer", true), "arcane");
        assert_eq!(scene_for("oblyviumvulkan-26.3", false), "dusk");
        assert_eq!(scene_for("oblyvium-opengl", false), "grove");
        assert_eq!(scene_for("servidor-ção", false), "dusk");
        assert_eq!(scene_for("rp-🎃", false), "frost");
    }

    #[test]
    fn strip_tags_like_the_regex() {
        assert_eq!(strip_tags("<b>Olá</b> <i>mundo</i>"), "Olá mundo");
        assert_eq!(strip_tags("a <> b"), "a <> b");
        assert_eq!(strip_tags(" 1 < 2 "), "1 < 2");
    }

    #[test]
    fn map_server_reads_the_raw_server() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "principal" },
            { "id": "oblyviumvulkan-26.3", "description": "<p>RP</p>", "icon": "ftp://x/i.png",
              "background": "https://cdn/bg.png", "minecraftVersion": "26.3",
              "modules": [
                { "id": "net.fabricmc:fabric-loader:0.16", "type": "Fabric" },
                { "id": "a:opt:1.0", "type": "FabricMod", "required": { "value": false },
                  "subModules": [{ "id": "a:sub:1.0", "type": "FabricMod" }] }
              ] }
        ]}))
        .unwrap();
        let s = map_server(&d.servers[1]);
        assert_eq!(s.name, "oblyviumvulkan-26.3");
        assert_eq!(s.description, "RP");
        assert_eq!(s.loader, "Fabric");
        assert_eq!(s.icon, None);
        assert_eq!(s.background.as_deref(), Some("https://cdn/bg.png"));
        assert_eq!((s.main, s.scene, s.group), (false, "dusk", "Vulkan"));
        assert_eq!(s.pack_mod_count, 2);
        assert_eq!(s.address, None);
        assert_eq!(map_server(&d.servers[0]).loader, "Vanilla");
    }

    #[test]
    fn running_minecraft_description_is_hidden() {
        let d = Distribution::parse(json!({ "servers": [{ "id": "rp", "description": "Running Minecraft 1.20.1" }] })).unwrap();
        assert_eq!(map_server(&d.servers[0]).description, "");
    }

    #[test]
    fn view_lists_visible_servers_with_profiles_mods_and_java() {
        let mut c = test_config(json!({}));
        let d = distro();
        sync(&mut c, &d, 16 * GB, "2026-10-14T19:00:00.000Z");
        let v = view(&c, &d, 16 * GB);
        assert_eq!(v.servers.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["rp", "leve"]);
        assert_eq!(v.selected_server_id.as_deref(), Some("rp"));
        assert_eq!(v.profiles["rp"].list[0].id, "padrao");
        assert_eq!(v.pack_mods["rp"].len(), 2);
        assert_eq!(v.profile_settings["rp"].java_supported, ">=17.x");
        assert_eq!(v.game_settings.ram_min_gb, 6.0);
        assert!(!v.profiles.contains_key("SELECT"));
    }

    #[test]
    fn dto_keys_match_the_typescript_contract() {
        let mut c = test_config(json!({}));
        let d = distro();
        sync(&mut c, &d, 16 * GB, "2026-10-14T19:00:00.000Z");
        let v = serde_json::to_value(view(&c, &d, 16 * GB)).unwrap();
        assert_eq!(keys(v.clone()), ["servers", "selectedServerId", "profiles", "packMods", "profileSettings", "gameSettings", "instances", "playTime"]);
        assert_eq!(
            keys(v["servers"][0].clone()),
            ["id", "name", "description", "mcVersion", "version", "loader", "icon", "background", "address", "main", "scene", "packModCount", "kind", "group"]
        );
        assert_eq!(keys(v["profiles"]["rp"]["list"][0].clone()), ["id", "name", "icon", "created", "isDefault"]);
        assert_eq!(keys(v["packMods"]["rp"][0].clone()), ["id", "path", "name", "version", "required", "enabled", "available", "children"]);
        assert_eq!(keys(v["profileSettings"]["rp"].clone()), ["javaPath", "javaSupported"]);
    }
}
