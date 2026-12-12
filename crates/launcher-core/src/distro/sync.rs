//! O que a 5.x faz na config depois de carregar a distribuição: servidor padrão (preloader.js),
//! distrosync.syncDistribution e gamesettings.apply. A migração de pastas de servidor com versão no id
//! (servermigration.js) renomeia pastas na pasta de dados e entra na Fase 3.

use super::{packmods, Distribution};
use crate::config::Config;
use serde_json::{json, Value};

/// Memória e janela globais em todas as chaves de todos os servidores (gamesettings.js: apply).
pub fn apply_game_settings(config: &mut Config, distro: &Distribution, total: u64) {
    for s in &distro.servers {
        for key in config.config_keys(s.id()) {
            config.apply_game_settings(&key, s.ram(), total);
        }
    }
}

/// `now`: data ISO para os perfis padrão criados agora. Quem chama grava a config.
pub fn sync(config: &mut Config, distro: &Distribution, total: u64, now: &str) {
    for s in &distro.servers {
        config.ensure_profiles(s.id(), now);
    }
    let mut synced = Vec::new();
    for s in &distro.servers {
        for key in config.config_keys(s.id()) {
            let mods = packmods::resolve(&s.modules, config.mod_configuration(&key));
            synced.push(json!({ "id": key, "mods": mods }));
        }
    }
    config.set_mod_configurations(synced);
    apply_game_settings(config, distro, total);
    if !config.selected_server().is_some_and(|id| distro.server(id).is_some()) {
        if let Some(main) = distro.main_server() {
            config.set_selected_server(main.id());
        }
    }
}

/// `javaOptions.ram` dos servidores da lista, para os limites de memória (gamesettings.js: ramBounds).
pub fn rams(distro: &Distribution) -> Vec<Option<Value>> {
    distro.servers.iter().filter(|s| s.listed()).map(|s| s.ram().cloned()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::config::ram::GB;
    use crate::config::test_config;
    use serde_json::json;

    const NOW: &str = "2026-10-14T19:00:00.000Z";

    pub(crate) fn distro() -> Distribution {
        Distribution::parse(json!({ "servers": [
            { "id": "rp", "mainServer": true, "minecraftVersion": "1.20.1",
              "javaOptions": { "ram": { "minimum": 6144, "recommended": 8192 } },
              "modules": [
                { "id": "a:opt:1.0", "type": "ForgeMod", "required": { "value": false, "def": true } },
                { "id": "a:core:1.0", "type": "ForgeMod" }
              ] },
            { "id": "leve", "minecraftVersion": "1.20.1", "modules": [] },
            { "id": "SELECT" }
        ]}))
        .unwrap()
    }

    #[test]
    fn sync_builds_profiles_mod_configs_java_and_window_for_every_key() {
        let mut c = test_config(json!({
            "selectedServer": "sumiu",
            "settings": { "game": { "maxRAM": 4, "resWidth": 1600 } },
            "profiles": { "rp": { "selected": "padrao", "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
                { "id": "a1b2c3d4", "name": "Leve", "icon": "livro", "created": NOW }
            ]}},
            "modConfigurations": [{ "id": "rp", "mods": { "a:opt": false } }, { "id": "antigo", "mods": {} }]
        }));
        sync(&mut c, &distro(), 16 * GB, NOW);
        let v = c.value();
        assert_eq!(v["selectedServer"], "rp");
        assert_eq!(v["profiles"]["leve"]["list"][0]["id"], "padrao");
        assert_eq!(
            v["modConfigurations"],
            json!([
                { "id": "rp", "mods": { "a:opt": false } },
                { "id": "rp@a1b2c3d4", "mods": { "a:opt": true } },
                { "id": "leve", "mods": {} },
                { "id": "SELECT", "mods": {} }
            ])
        );
        assert_eq!(v["javaConfig"]["rp@a1b2c3d4"]["maxRAM"], "6G", "4 GB globais sobem para o mínimo do servidor");
        assert_eq!(v["javaConfig"]["leve"]["maxRAM"], "4G");
        assert_eq!(v["gameConfig"]["leve"], json!({ "resWidth": 1600, "resHeight": 720, "fullscreen": false }));
    }

    #[test]
    fn sync_keeps_a_selected_server_that_still_exists() {
        let mut c = test_config(json!({ "selectedServer": "leve" }));
        sync(&mut c, &distro(), 16 * GB, NOW);
        assert_eq!(c.selected_server(), Some("leve"));
    }

    #[test]
    fn rams_come_only_from_listed_servers() {
        assert_eq!(rams(&distro()), [Some(json!({ "minimum": 6144, "recommended": 8192 })), None]);
    }
}
