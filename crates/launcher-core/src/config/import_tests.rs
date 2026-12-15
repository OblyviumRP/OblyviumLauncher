//! Aqui dentro, e não em tests/: só assim o teste usa a chave de teste em vez do cofre de quem roda.

use crate::config::{self, ram};
use serde_json::Value;
use std::fs;

const FIXTURE: &str = include_str!("../../tests/fixtures/config-5x.json");

#[test]
fn imports_a_5x_config_without_losing_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let launcher = tmp.path().join("launcher");
    fs::create_dir_all(&launcher).unwrap();
    fs::write(launcher.join("config.json"), FIXTURE).unwrap();

    let loaded = config::load(&launcher, &tmp.path().join("sys"), true).unwrap();
    assert!(!loaded.first_launch);
    let c = loaded.config;

    let s = c.launcher_settings();
    assert!(!s.discord_presence && s.allow_prerelease && s.auto_connect);
    assert_eq!(s.launcher_on_play, "keep");
    assert_eq!(s.data_directory, "D:\\Jogos\\Oblyvium");
    let g = c.game_settings(&[], 16 * ram::GB);
    assert_eq!((g.width, g.height, g.fullscreen), (1600, 900, true));
    assert_eq!(c.language().as_deref(), Some("es"));
    assert!(c.maximized());

    // Gravado de volta: tudo que estava no arquivo continua igual; só entram as chaves novas com o padrão.
    let original: Value = serde_json::from_str(FIXTURE).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(launcher.join("config.json")).unwrap()).unwrap();
    for key in original.as_object().unwrap().keys().filter(|k| !["settings", "authenticationDatabase"].contains(&k.as_str())) {
        assert_eq!(saved[key], original[key], "{key}");
    }
    // No arquivo os tokens vão cifrados; lidos de volta, as contas são as mesmas.
    let again = config::load(&launcher, &tmp.path().join("sys"), true).unwrap().config;
    assert_eq!(again.value()["authenticationDatabase"], original["authenticationDatabase"]);
    for (section, values) in original["settings"].as_object().unwrap() {
        for (k, v) in values.as_object().unwrap() {
            assert_eq!(&saved["settings"][section][k], v, "settings.{section}.{k}");
        }
    }
    assert_eq!(saved["settings"]["game"]["launcherOnPlay"], Value::Null);
    assert_eq!(saved["settings"]["game"]["maxRAM"], Value::Null);
}
