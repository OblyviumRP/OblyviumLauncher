//! Comando do jogo para um servidor da distribuição: `ProcessBuilder.build()` da 5.x até antes do `spawn`.

pub mod args;
pub mod classpath;
pub mod game;
pub mod loader;
pub mod maven;
pub mod memory;
pub mod mods;
pub mod ticket;
pub mod vulkan;

use crate::config::Config;
use crate::distro::{js_truthy, Server};
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};

/// Agente e mod do VAC gravados na pasta dos nativos.
pub type VacJars = (PathBuf, PathBuf);

/// O que o `build` precisa. `vac` grava o agente e o mod do VAC em `natives` e devolve os dois caminhos
/// (`vac::unpack_built_in` no app; falso nos testes).
pub struct Inputs<'a> {
    pub server: &'a Server,
    /// JSON da versão do Minecraft (`common/versions/<mc>/<mc>.json`).
    pub vanilla: &'a Value,
    /// JSON do carregador (`loader::load`).
    pub loader: &'a Value,
    /// Conta da config (`displayName`, `uuid`, `accessToken`, `type`).
    pub account: &'a Value,
    pub config: &'a Config,
    /// Chave do perfil (`config_key`).
    pub config_key: &'a str,
    pub common: &'a Path,
    pub game_dir: &'a Path,
    /// Pasta dos nativos desta abertura (`<temp>/WCNatives/<32 hex>`).
    pub natives: &'a Path,
    pub launcher_version: &'a str,
    /// `minecraft.icns` do app, só no macOS.
    pub dock_icon: &'a Path,
    /// Nome da Mojang (`windows`, `osx`, `linux`), arquitetura do Node (`x64`, `arm64`) e `os.release()`.
    pub os: &'a str,
    pub arch: &'a str,
    pub os_release: &'a str,
    pub vac: &'a dyn Fn(&Path) -> io::Result<Option<VacJars>>,
}

/// O que a 4b passa ao processo.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

/// O que as partes leem da config e da conta, já resolvido.
struct Ctx<'a> {
    i: &'a Inputs<'a>,
    fabric: bool,
    liteloader: Option<PathBuf>,
    max_ram: String,
    width: Value,
    height: Value,
    fullscreen: bool,
    auto_connect: bool,
    name: String,
    uuid: String,
    token: Value,
    offline: bool,
    microsoft: bool,
    host: String,
    port: String,
}

/// `HeliosServer.parseAddress`: `host:porta` (porta inteira) ou só `host` com 25565.
fn address(server: &Server) -> Result<(String, String), String> {
    let a = server.raw["address"].as_str().unwrap_or_default();
    if !a.contains(':') {
        return Ok((a.to_string(), "25565".into()));
    }
    let pieces: Vec<&str> = a.split(':').collect();
    let port = maven::number(pieces[1]);
    if !port.is_finite() || port.fract() != 0.0 {
        return Err(format!("Malformed server address for {}. Port must be an integer!", server.id()));
    }
    Ok((pieces[0].to_string(), format!("{}", port as i64)))
}

/// Texto de um caminho como o Node escreve (no Windows os caminhos daqui já saem com `\`).
fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn separator(os: &str) -> &'static str {
    if os == "windows" { ";" } else { ":" }
}

impl<'a> Ctx<'a> {
    fn new(i: &'a Inputs<'a>, fabric: bool, liteloader: Option<PathBuf>) -> Result<Ctx<'a>, String> {
        let key = i.config_key;
        let v = i.config.value();
        let max_ram = v["javaConfig"][key]["maxRAM"]
            .as_str()
            .ok_or_else(|| format!("Sem memória configurada para {key}."))?
            .to_string();
        // `gameConfigFor`: sem a entrada da chave vale `settings.game` (a 5.x grava o padrão; aqui só lê).
        let game = v["gameConfig"].get(key).filter(|g| !g.is_null()).unwrap_or(&v["settings"]["game"]);
        let (host, port) = address(i.server)?;
        let kind = i.account["type"].as_str().unwrap_or_default();
        Ok(Ctx {
            i,
            fabric,
            liteloader,
            max_ram,
            width: game["resWidth"].clone(),
            height: game["resHeight"].clone(),
            fullscreen: js_truthy(&game["fullscreen"]),
            auto_connect: js_truthy(&v["settings"]["game"]["autoConnectServer"]),
            name: i.account["displayName"].as_str().unwrap_or_default().trim().to_string(),
            uuid: i.account["uuid"].as_str().unwrap_or_default().trim().to_string(),
            token: i.account["accessToken"].clone(),
            offline: kind == "offline",
            microsoft: kind == "microsoft",
            host,
            port,
        })
    }
}

/// A chave do conteúdo cifrado, que o OblyviumImprovements lê do ambiente do jogo.
pub const CONTENT_KEY_ENV: &str = "OBLYVIUM_CONTEUDO_CHAVE";

/// Variáveis de onde a JVM lê opções extras, o `LD_AUDIT` e uma chave do conteúdo que não veio do ticket: saem do ambiente do jogo (`launchEnv` da 5.x).
pub fn blocked_env(key: &str) -> bool {
    ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS", "LD_AUDIT", CONTENT_KEY_ENV].iter().any(|k| k.eq_ignore_ascii_case(key))
}

/// Prefixos de biblioteca que ficam no `LD_PRELOAD` do jogo: a lista padrão do `preload-nomes` do Vac.
pub const PRELOAD_ACEITOS: [&str; 6] =
    ["libMangoHud", "libgamemodeauto", "libgamemode", "gameoverlayrenderer", "libobs_glcapture", "libobs_vkcapture"];

/// O `LD_PRELOAD` do jogo só com as entradas aceitas; `None` quando nenhuma sobra e a variável sai.
pub fn filtered_preload(value: &str) -> Option<String> {
    let kept: Vec<&str> = value
        .split(|c: char| c == ':' || c.is_whitespace())
        .filter(|e| !e.is_empty())
        .filter(|e| {
            let name = e.rsplit('/').next().unwrap_or(e);
            PRELOAD_ACEITOS.iter().any(|p| name.starts_with(p))
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// `os.release()` do Node: no Windows `maior.menor.build` (RtlGetVersion, como a libuv); fora dele o `uname -r`.
#[cfg(windows)]
pub fn os_release() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut v = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
    // SAFETY: v tem o tamanho declarado em `size`; RtlGetVersion só preenche a estrutura.
    if unsafe { RtlGetVersion(&mut v) } != 0 {
        return String::new();
    }
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

#[cfg(not(windows))]
pub fn os_release() -> String {
    sysinfo::System::kernel_version().unwrap_or_default()
}

/// `ProcessBuilder.build()` até antes do `spawn`: grava as listas de mods, extrai os nativos, põe o VAC, apaga o
/// `sentinel` e devolve o comando. O Java tem que estar dentro de `runtime` da pasta de dados.
/// `<temp>/WCNatives/<32 hex>`: a pasta dos nativos de uma abertura (`getTempNativeFolder` e `pseudoRandomBytes(16)`
/// da 5.x). Só o caminho: o `build` cria e o `game::spawn` apaga quando o jogo fecha.
pub fn natives_dir(temp: &Path) -> io::Result<PathBuf> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| io::Error::other("sem fonte de aleatório"))?;
    Ok(temp.join("WCNatives").join(b.iter().map(|x| format!("{x:02x}")).collect::<String>()))
}

pub fn build(i: &Inputs) -> Result<Command, String> {
    std::fs::create_dir_all(i.game_dir).map_err(|e| format!("{}: {e}", i.game_dir.display()))?;
    let key = i.config_key;
    let cfg = i.config.mod_configuration(key).ok_or_else(|| format!("Sem configuração de mods para {key}."))?;
    let liteloader = mods::liteloader(i.server, cfg, i.common, i.game_dir);
    let fabric = i.server.modules.iter().any(|m| m.kind == "Fabric");
    let mut enabled = mods::Enabled::default();
    mods::resolve(cfg, &i.server.modules, &mut enabled);
    let c = Ctx::new(i, fabric, liteloader)?;

    let modern = maven::mc_version_at_least("1.13", i.server.mc_version());
    if !modern {
        args::json_mod_list(&c, true, &enabled.forge)?;
        if c.liteloader.is_some() {
            args::json_mod_list(&c, false, &enabled.lite)?;
        }
    }
    let mut list = if modern { args::modern(&c)? } else { args::legacy(&c)? };
    if modern {
        list.extend(args::mod_list(&c, &enabled.forge)?);
    }
    let java = i.config.java_executable(key).filter(|j| i.config.is_managed_java(j)).ok_or("Java fora do runtime do launcher.")?;
    Ok(Command { program: java.to_string(), args: list, cwd: i.game_dir.to_path_buf() })
}

#[cfg(test)]
mod golden;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;

    fn server(address: &str) -> Server {
        Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": "26.3", "address": address, "modules": [] }] })).unwrap().servers[0].clone()
    }

    #[test]
    fn address_like_helios() {
        assert_eq!(address(&server("a.b")).unwrap(), ("a.b".into(), "25565".into()));
        assert_eq!(address(&server("a.b:25570")).unwrap(), ("a.b".into(), "25570".into()));
        assert_eq!(address(&server("a.b:025570")).unwrap(), ("a.b".into(), "25570".into()), "Number() tira o zero");
        assert!(address(&server("a.b:x")).is_err());
        assert!(address(&server("a.b:1.5")).is_err());
    }

    #[test]
    fn natives_dir_is_wcnatives_with_32_random_hex() {
        let a = natives_dir(Path::new("/tmp")).unwrap();
        let b = natives_dir(Path::new("/tmp")).unwrap();
        assert_eq!(a.parent().unwrap(), Path::new("/tmp").join("WCNatives"));
        let name = a.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 32);
        assert!(name.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_ne!(a, b);
        assert!(!a.exists(), "só o caminho: o build cria");
    }
}
