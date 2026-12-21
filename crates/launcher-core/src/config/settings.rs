//! Configurações que a tela de Configurações lê e muda (electron.ts: launcherSettings, gameSettings e afins).

use super::ram;
use super::Config;
use serde::Serialize;
use serde_json::Value;

const LAUNCHER_ON_PLAY: [&str; 3] = ["tray", "minimize", "keep"];

/// Mesmo formato de `LauncherSettings` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    pub discord_presence: bool,
    pub allow_prerelease: bool,
    pub auto_connect: bool,
    pub launcher_on_play: String,
    pub data_directory: String,
    /// Baixar a atualização dos servidores oficiais com o launcher parado (ligado por padrão).
    pub background_updates: bool,
    /// O jogador marcou "não perguntar de novo" no aviso do mclo.gs.
    pub share_log_warned: bool,
    /// Jogos de modpacks diferentes abertos juntos (um oficial por vez); desligado por padrão.
    pub allow_multiple_games: bool,
}

/// Mesmo formato de `GameSettings` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameSettings {
    #[serde(rename = "maxRamGB")]
    pub max_ram_gb: f64,
    #[serde(rename = "ramMinGB")]
    pub ram_min_gb: f64,
    #[serde(rename = "ramMaxGB")]
    pub ram_max_gb: f64,
    #[serde(rename = "ramRecommendedGB")]
    pub ram_recommended_gb: f64,
    #[serde(rename = "systemRamGB")]
    pub system_ram_gb: f64,
    pub width: u64,
    pub height: u64,
    pub fullscreen: bool,
    /// `light`, `balanced`, `high` ou `custom`; quem já usava o launcher fica em `custom`.
    pub performance_preset: String,
    pub suggested_preset: String,
}

#[derive(Debug, PartialEq)]
pub struct InvalidSetting(pub String);

impl std::fmt::Display for InvalidSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "configuração inválida: {}", self.0)
    }
}

impl std::error::Error for InvalidSetting {}

fn invalid(what: &str) -> InvalidSetting {
    InvalidSetting(what.to_string())
}

impl Config {
    fn read(&self, section: &str, key: &str) -> &Value {
        &self.value["settings"][section][key]
    }

    fn write(&mut self, section: &str, key: &str, value: Value) {
        if let Some(obj) = self.section_mut(section) {
            obj.insert(key.to_string(), value);
        }
    }

    pub fn launcher_settings(&self) -> LauncherSettings {
        let on_play = self.read("game", "launcherOnPlay").as_str().filter(|v| LAUNCHER_ON_PLAY.contains(v));
        let hide = self.read("game", "hideLauncherWhilePlaying").as_bool().unwrap_or(true);
        LauncherSettings {
            discord_presence: self.read("launcher", "discordPresence").as_bool().unwrap_or(true),
            allow_prerelease: self.read("launcher", "allowPrerelease").as_bool().unwrap_or(false),
            auto_connect: self.read("game", "autoConnectServer").as_bool().unwrap_or(true),
            launcher_on_play: on_play.unwrap_or(if hide { "tray" } else { "keep" }).to_string(),
            data_directory: self.read("launcher", "dataDirectory").as_str().unwrap_or_default().to_string(),
            background_updates: self.read("launcher", "backgroundUpdates").as_bool().unwrap_or(true),
            share_log_warned: self.read("launcher", "shareLogWarned").as_bool().unwrap_or(false),
            allow_multiple_games: self.read("launcher", "allowMultipleGames").as_bool().unwrap_or(false),
        }
    }

    /// `dataDirectory` não muda por aqui: a 5.x só mostra a pasta.
    pub fn set_launcher_setting(&mut self, key: &str, value: &Value) -> Result<(), InvalidSetting> {
        match key {
            "discordPresence" | "allowPrerelease" | "autoConnect" | "backgroundUpdates" | "shareLogWarned" | "allowMultipleGames" => {
                let on = value.as_bool().ok_or_else(|| invalid(key))?;
                match key {
                    "autoConnect" => self.write("game", "autoConnectServer", on.into()),
                    _ => self.write("launcher", key, on.into()),
                }
            }
            "launcherOnPlay" => {
                let choice = value.as_str().filter(|v| LAUNCHER_ON_PLAY.contains(v)).ok_or_else(|| invalid(key))?;
                self.write("game", "launcherOnPlay", choice.into());
                // Opção antiga em sincronia para quem volta a uma versão anterior.
                self.write("game", "hideLauncherWhilePlaying", (choice == "tray").into());
            }
            _ => return Err(invalid(key)),
        }
        Ok(())
    }

    pub fn global_max_ram(&self) -> Option<f64> {
        self.read("game", "maxRAM").as_f64().filter(|gb| *gb > 0.0)
    }

    /// `rams`: o `javaOptions.ram` de cada servidor da lista (vazio antes de a distribuição carregar).
    pub fn game_settings(&self, rams: &[Option<Value>], total_mem: u64) -> GameSettings {
        let b = ram::bounds(rams, total_mem);
        // Sem memória global, a do servidor selecionado (gameSettings do electron.ts).
        let fallback = self
            .selected_server()
            .and_then(|s| self.value["javaConfig"][s]["maxRAM"].as_str())
            .and_then(super::java::parse_ram)
            .unwrap_or(b.recommended);
        GameSettings {
            max_ram_gb: self.global_max_ram().unwrap_or(fallback).clamp(b.min, b.max),
            ram_min_gb: b.min,
            ram_max_gb: b.max,
            ram_recommended_gb: b.recommended,
            system_ram_gb: b.system,
            width: self.read("game", "resWidth").as_u64().unwrap_or(1280),
            height: self.read("game", "resHeight").as_u64().unwrap_or(720),
            fullscreen: self.read("game", "fullscreen").as_bool().unwrap_or(false),
            performance_preset: self.performance_preset(),
            suggested_preset: super::preset::suggested(total_mem).into(),
        }
    }

    pub fn performance_preset(&self) -> String {
        self.read("game", "performancePreset").as_str().filter(|p| super::preset::is_valid(p)).unwrap_or(super::preset::CUSTOM).into()
    }

    /// Escolher um preset grava a memória dele (até o que o PC aguenta); `custom` só marca, sem mexer em nada.
    pub fn set_performance_preset(&mut self, id: &str, total_mem: u64) -> Result<(), InvalidSetting> {
        if !super::preset::is_valid(id) {
            return Err(invalid("performancePreset"));
        }
        if let Some(gb) = super::preset::ram_gb(id, total_mem) {
            self.write("game", "maxRAM", gb.into());
        }
        self.write("game", "performancePreset", id.into());
        Ok(())
    }

    pub fn set_game_setting(&mut self, key: &str, value: &Value) -> Result<(), InvalidSetting> {
        match key {
            "maxRamGB" => {
                let gb = value.as_f64().filter(|gb| *gb > 0.0).ok_or_else(|| invalid(key))?;
                self.write("game", "maxRAM", gb.into());
                // Memória à mão: deixa de ser um preset.
                self.write("game", "performancePreset", super::preset::CUSTOM.into());
            }
            "width" | "height" => {
                // as_u64 recusa negativo e fração (e 0 não abre janela), como o validateGameWidth/Height da 5.x.
                let px = value.as_u64().filter(|p| *p > 0).ok_or_else(|| invalid(key))?;
                self.write("game", if key == "width" { "resWidth" } else { "resHeight" }, px.into());
            }
            "fullscreen" => {
                let on = value.as_bool().ok_or_else(|| invalid(key))?;
                self.write("game", "fullscreen", on.into());
            }
            _ => return Err(invalid(key)),
        }
        Ok(())
    }

    pub fn language(&self) -> Option<String> {
        self.read("launcher", "language").as_str().map(str::to_string)
    }

    pub fn set_language(&mut self, lang: &str) {
        self.write("launcher", "language", lang.into());
    }

    pub fn maximized(&self) -> bool {
        self.read("launcher", "maximized").as_bool().unwrap_or(false)
    }

    pub fn set_maximized(&mut self, maximized: bool) {
        self.write("launcher", "maximized", maximized.into());
    }

    /// Ids de notificações já vistas (configmanager.js: getNotificationsSeen); fora do formato, lista vazia.
    pub fn notifications_seen(&self) -> Vec<String> {
        self.value["notificationsSeen"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    pub fn set_notifications_seen(&mut self, ids: &[String]) {
        self.value["notificationsSeen"] = ids.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(value: Value) -> Config {
        let mut value = value;
        let defaults = super::super::default_config(std::path::Path::new("/dados/.OblyviumLauncher"));
        super::super::validate_key_set(&defaults, &mut value);
        Config { path: "config.json".into(), value }
    }

    #[test]
    fn dto_keys_match_the_typescript_contract() {
        let c = config(json!({}));
        let keys = |v: Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            keys(serde_json::to_value(c.launcher_settings()).unwrap()),
            ["discordPresence", "allowPrerelease", "autoConnect", "launcherOnPlay", "dataDirectory", "backgroundUpdates", "shareLogWarned", "allowMultipleGames"]
        );
        assert_eq!(
            keys(serde_json::to_value(c.game_settings(&[], 16 * ram::GB)).unwrap()),
            ["maxRamGB", "ramMinGB", "ramMaxGB", "ramRecommendedGB", "systemRamGB", "width", "height", "fullscreen", "performancePreset", "suggestedPreset"]
        );
    }

    #[test]
    fn multiple_games_default_off_and_on_is_saved() {
        let mut c = config(json!({}));
        assert!(!c.launcher_settings().allow_multiple_games);
        c.set_launcher_setting("allowMultipleGames", &json!(true)).unwrap();
        assert!(c.launcher_settings().allow_multiple_games);
        assert_eq!(c.value()["settings"]["launcher"]["allowMultipleGames"], true);
        assert!(c.set_launcher_setting("allowMultipleGames", &json!("sim")).is_err());
    }

    #[test]
    fn background_updates_default_on_and_off_is_saved() {
        let mut c = config(json!({}));
        assert!(c.launcher_settings().background_updates);
        c.set_launcher_setting("backgroundUpdates", &json!(false)).unwrap();
        assert!(!c.launcher_settings().background_updates);
        assert_eq!(c.value()["settings"]["launcher"]["backgroundUpdates"], false);
    }

    #[test]
    fn discord_presence_defaults_on_even_in_old_config_and_off_is_saved() {
        let mut c = config(json!({"settings":{"launcher":{}}}));
        assert!(c.launcher_settings().discord_presence);
        c.set_launcher_setting("discordPresence", &json!(false)).unwrap();
        assert_eq!(c.value()["settings"]["launcher"]["discordPresence"], false);
    }

    #[test]
    fn launcher_on_play_follows_the_old_option_until_chosen() {
        let mut c = config(json!({"settings":{"game":{"hideLauncherWhilePlaying": false}}}));
        assert_eq!(c.launcher_settings().launcher_on_play, "keep");
        c.set_launcher_setting("launcherOnPlay", &json!("tray")).unwrap();
        assert_eq!(c.value()["settings"]["game"]["hideLauncherWhilePlaying"], true);
        assert!(c.set_launcher_setting("launcherOnPlay", &json!("sumir")).is_err());
        assert_eq!(c.launcher_settings().launcher_on_play, "tray");
    }

    #[test]
    fn auto_connect_defaults_on_but_a_saved_off_stays_off() {
        let mut c = config(json!({}));
        assert!(c.launcher_settings().auto_connect);
        c.set_launcher_setting("autoConnect", &json!(false)).unwrap();
        assert_eq!(c.value()["settings"]["game"]["autoConnectServer"], false);
        assert!(!config(json!({"settings":{"game":{"autoConnectServer": false}}})).launcher_settings().auto_connect);
    }

    #[test]
    fn game_window_rejects_negative_and_fractional_sizes() {
        let mut c = config(json!({}));
        c.set_game_setting("width", &json!(1920)).unwrap();
        assert!(c.set_game_setting("height", &json!(-1)).is_err());
        assert!(c.set_game_setting("height", &json!(10.5)).is_err());
        assert!(c.set_game_setting("height", &json!(0)).is_err());
        let g = c.game_settings(&[], 16 * ram::GB);
        assert_eq!((g.width, g.height), (1920, 720));
    }

    #[test]
    fn max_ram_is_clamped_to_bounds_and_falls_back_to_recommended() {
        let mut c = config(json!({}));
        let g = c.game_settings(&[], 16 * ram::GB);
        assert_eq!(g.max_ram_gb, g.ram_recommended_gb);
        c.set_game_setting("maxRamGB", &json!(64)).unwrap();
        assert_eq!(c.game_settings(&[], 16 * ram::GB).max_ram_gb, 12.0);
    }

    #[test]
    fn preset_writes_its_memory_and_a_manual_change_makes_it_custom() {
        let mut c = config(json!({ "settings": { "game": { "maxRAM": 5 } } }));
        assert_eq!(c.game_settings(&[], 16 * ram::GB).performance_preset, "custom", "quem já usava fica em Personalizado");
        assert_eq!(c.game_settings(&[], 16 * ram::GB).suggested_preset, "balanced");
        c.set_performance_preset("high", 16 * ram::GB).unwrap();
        let g = c.game_settings(&[], 16 * ram::GB);
        assert_eq!((g.performance_preset.as_str(), g.max_ram_gb), ("high", 6.0));
        c.set_game_setting("maxRamGB", &json!(7)).unwrap();
        assert_eq!(c.game_settings(&[], 16 * ram::GB).performance_preset, "custom");
        c.set_performance_preset("custom", 16 * ram::GB).unwrap();
        assert_eq!(c.game_settings(&[], 16 * ram::GB).max_ram_gb, 7.0, "Personalizado não mexe na memória");
        assert!(c.set_performance_preset("turbo", 16 * ram::GB).is_err());
    }

    #[test]
    fn without_global_memory_the_selected_server_memory_is_shown() {
        let c = config(json!({ "selectedServer": "rp", "javaConfig": { "rp": { "maxRAM": "6G" } } }));
        let g = c.game_settings(&[Some(json!({ "minimum": 2048, "recommended": 4096 }))], 16 * ram::GB);
        assert_eq!(g.max_ram_gb, 6.0);
        assert_eq!(g.ram_recommended_gb, 4.0);
    }

    #[test]
    fn language_and_maximized_round_trip() {
        let mut c = config(json!({}));
        assert_eq!(c.language(), None);
        c.set_language("en");
        assert_eq!(c.language().as_deref(), Some("en"));
        c.set_maximized(true);
        assert!(c.maximized());
    }

    #[test]
    fn notifications_seen_round_trip() {
        let mut c = config(json!({}));
        assert!(c.notifications_seen().is_empty());
        c.set_notifications_seen(&["a".into(), "b".into()]);
        assert_eq!(c.notifications_seen(), ["a", "b"]);
        c.value["notificationsSeen"] = json!("quebrado");
        assert!(c.notifications_seen().is_empty());
    }

    #[test]
    fn unknown_key_is_refused() {
        let mut c = config(json!({}));
        assert!(c.set_launcher_setting("dataDirectory", &json!("C:/x")).is_err());
        assert!(c.set_game_setting("fps", &json!(60)).is_err());
    }
}
