//! "Preservar as configurações do jogador" (`repairreceiver.js`): opções do jogo, lista de servidores e
//! configs de mods só voltam do pack quando faltam ou estão estragadas, nunca porque o hash mudou.

use crate::download::Asset;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Caminhos exatos na raiz da pasta do jogo, como escritos na distribuição.
const PLAYER_SETTINGS: [&str; 4] = ["options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat"];
/// Arte e layout do menu e da tela de carregamento ficam como o pack manda.
const PACK_BRANDING: [&str; 2] = ["config/fancymenu/", "config/drippyloadingscreen/"];

/// `artifact.path` de um módulo `File` que é configuração do jogador.
pub fn is_player_setting(rel: &str) -> bool {
    let p = rel.replace('\\', "/");
    PLAYER_SETTINGS.contains(&p.as_str()) || (p.starts_with("config/") && !PACK_BRANDING.iter().any(|d| p.starts_with(d)))
}

/// Inteira: lê, não está vazia, sem byte zero (disco cheio deixa o arquivo zerado) e, se `.json`, é JSON
/// válido (com ou sem BOM). `.dat` é binário (NBT): basta ter conteúdo.
pub fn is_healthy_setting(file: &Path) -> bool {
    let Ok(data) = fs::read(file) else { return false };
    if data.is_empty() {
        return false;
    }
    let name = file.to_string_lossy();
    if name.ends_with(".dat") {
        return true;
    }
    if data.contains(&0) {
        return false;
    }
    if name.ends_with(".json") {
        let text = String::from_utf8_lossy(&data);
        return serde_json::from_str::<serde_json::Value>(text.strip_prefix('\u{feff}').unwrap_or(&text)).is_ok();
    }
    true
}

/// Tira dos inválidos as configurações do jogador que estão inteiras.
pub fn keep_player_settings(invalid: Vec<Asset>, settings: &HashSet<PathBuf>) -> Vec<Asset> {
    invalid.into_iter().filter(|a| !(settings.contains(&a.path) && is_healthy_setting(&a.path))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::Algo;

    #[test]
    fn player_settings_cover_configs_but_not_pack_art() {
        for yes in ["options.txt", "servers.dat", "config/bettercombat/client.json5", "config/sodium-options.json", "config\\iris.properties"] {
            assert!(is_player_setting(yes), "{yes}");
        }
        for no in ["config/fancymenu/assets/oblyvium/fundo_menu.png", "config/drippyloadingscreen/options.txt", "resourcepacks/options.txt"] {
            assert!(!is_player_setting(no), "{no}");
        }
    }

    #[test]
    fn empty_zeroed_or_broken_settings_are_not_healthy() {
        let dir = tempfile::tempdir().unwrap();
        let check = |name: &str, body: &[u8]| {
            let p = dir.path().join(name);
            fs::write(&p, body).unwrap();
            is_healthy_setting(&p)
        };
        assert!(check("ok.json", "\u{feff}{\"a\":1}".as_bytes()));
        assert!(check("ok.properties", b"a=1\n"));
        assert!(check("servers.dat", &[10, 0, 0, 9]));
        assert!(!check("vazio.json", b""));
        assert!(!check("zerado.json", &[0; 64]));
        assert!(!check("zerado.properties", &[0; 64]));
        assert!(!check("NCR-Common.json", b"{\"a\":"));
        assert!(!is_healthy_setting(&dir.path().join("nao-existe.json")));
    }

    #[test]
    fn repair_keeps_existing_player_settings_but_fetches_missing_ones_and_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let write = |rel: &str, body: &str| {
            let p = game.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
            p
        };
        let options = write("options.txt", "lang:pt_br\n");
        let sodium = write("config/sodium-options.json", "{}");
        let combat = write("config/bettercombat/client.json5", "{}");
        let menu = write("config/fancymenu/fundo.png", "velho");
        let pack = write("resourcepacks/pack.zip", "velho");
        let iris = game.join("config/iris.properties");
        let asset = |p: &PathBuf| Asset { url: String::new(), path: p.clone(), size: Some(1), hash: Some((Algo::Md5, "0".repeat(32))) };
        // Todos inválidos pelo MD5 (o pack mudou); só os quatro primeiros são configuração do jogador.
        let invalid: Vec<Asset> = [&options, &sodium, &iris, &combat, &menu, &pack].into_iter().map(asset).collect();
        let settings: HashSet<PathBuf> = [&options, &sodium, &iris, &combat].into_iter().cloned().collect();
        let left: Vec<PathBuf> = keep_player_settings(invalid, &settings).into_iter().map(|a| a.path).collect();
        assert_eq!(left, [iris, menu, pack]);
    }
}
