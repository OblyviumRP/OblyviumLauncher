//! Argumentos da JVM e do jogo (`_constructJVMArguments113`, `_constructJVMArguments112`, `_resolveForgeArgs`,
//! `constructModList`, `constructJSONModList`, `fixedJvmOptions`).

use super::classpath::classpath;
use super::maven::{self, js_string, mc_version_at_least};
use super::{separator, text, Ctx};
use crate::distro::files::local_path;
use crate::distro::Module;
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// `argDiscovery` da 5.x: `$`, chaves opcionais e tudo até a última `}`.
static DISCOVERY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{*(.*)\}").expect("regex"));

/// Flags do Java 25 em diante, fixas no launcher.
const JAVA_25: [&str; 3] = ["-XX:+UseCompactObjectHeaders", "-XX:+DisableAttachMechanism", "-XX:-EnableDynamicAgentLoading"];

fn io(p: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", p.display())
}

/// Regras de um argumento do JSON da versão. `Some(valor)` se todas contam; o valor muda para `--fullscreen true`
/// quando a regra é de resolução e o perfil está em tela cheia. `os.version` é conferido contra `os.release()`.
pub(super) fn apply_rules(rules: &[Value], mut value: Value, os: &str, release: &str, fullscreen: bool) -> Option<Value> {
    let mut checksum = 0;
    for rule in rules {
        let action = rule["action"].as_str();
        if let Some(o) = rule.get("os").filter(|o| !o.is_null()) {
            let version_ok = match o.get("version").filter(|v| !v.is_null()) {
                None => true,
                Some(v) => v.as_str().and_then(|p| Regex::new(p).ok()).is_some_and(|r| r.is_match(release)),
            };
            if o["name"].as_str() == Some(os) && version_ok {
                if action == Some("allow") {
                    checksum += 1;
                }
            } else if action == Some("disallow") {
                checksum += 1;
            }
        } else if let Some(f) = rule.get("features").filter(|f| !f.is_null()) {
            if f["has_custom_resolution"] == json!(true) {
                if fullscreen {
                    value = json!(["--fullscreen", "true"]);
                }
                checksum += 1;
            }
        }
    }
    (checksum == rules.len()).then_some(value)
}

/// `Number(id.split('-')[0].split('.')[1]) <= v`.
pub(super) fn lte_minor(id: &str, v: f64) -> bool {
    let minor = id.split('-').next().unwrap_or_default().split('.').nth(1);
    minor.map_or(f64::NAN, maven::number) <= v
}

/// `_requiresAbsolute`: Forge que pede `absolute:` no `repositoryRoot` da lista de mods.
pub(super) fn requires_absolute(id: &str) -> bool {
    if lte_minor(id, 9.0) {
        return false;
    }
    let Some(ver) = id.split('-').nth(2) else { return true };
    let min = [14.0, 23.0, 3.0, 2655.0];
    for (i, p) in ver.split('.').enumerate() {
        let parsed = maven::parse_int(p).unwrap_or(f64::NAN);
        let m = min.get(i).copied().unwrap_or(f64::NAN);
        if parsed < m {
            return false;
        }
        if parsed > m {
            return true;
        }
    }
    true
}

/// `fixedJvmOptions`: flags do Java 25, apaga o `sentinel` da pasta do jogo e põe o VAC na pasta dos nativos.
fn fixed(c: &Ctx) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = if c.i.server.java.suggested_major >= 25 { JAVA_25.map(String::from).to_vec() } else { Vec::new() };
    let sentinel = c.i.game_dir.join("sentinel");
    match fs::symlink_metadata(&sentinel) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&sentinel).map_err(io(&sentinel))?,
        Ok(_) => fs::remove_file(&sentinel).map_err(io(&sentinel))?,
        Err(_) => {}
    }
    if let Some((agent, m)) = (c.i.vac)(c.i.natives).map_err(|e| format!("VAC: {e}"))? {
        out.push(format!("-javaagent:{}", text(&agent)));
        out.push(format!("-Dfabric.addMods={}", text(&m)));
    }
    Ok(out)
}

fn memory_and_dock(c: &Ctx, out: &mut Vec<String>) {
    if c.i.os == "osx" {
        out.push("-Xdock:name=Oblyvium".into());
        out.push(format!("-Xdock:icon={}", text(c.i.dock_icon)));
    }
    out.push(format!("-Xmx{}", c.max_ram));
    out.push(format!("-Xms{}", c.max_ram));
}

/// `_processAutoConnectArg`.
fn auto_connect(c: &Ctx, out: &mut Vec<Value>) {
    if !c.auto_connect {
        return;
    }
    if mc_version_at_least("1.20", c.i.server.mc_version()) {
        out.push(json!("--quickPlayMultiplayer"));
        out.push(json!(format!("{}:{}", c.host, c.port)));
    } else {
        out.push(json!("--server"));
        out.push(json!(c.host));
        out.push(json!("--port"));
        out.push(json!(c.port));
    }
}

/// Valor de um `${...}` do 1.13+. `None` deixa o argumento como está.
fn modern_value(c: &Ctx, arg: &str, start: usize, end: usize, id: &str) -> Result<Option<Value>, String> {
    let replace = |with: &str| Some(json!(format!("{}{}{}", &arg[..start], with, &arg[end..])));
    let v = match id {
        "auth_player_name" => Some(json!(c.name)),
        "version_name" => Some(json!(c.i.server.id())),
        "game_directory" => Some(json!(text(c.i.game_dir))),
        "assets_root" => Some(json!(text(&c.i.common.join("assets")))),
        "assets_index_name" => Some(c.i.vanilla["assets"].clone()),
        "auth_uuid" => Some(json!(c.uuid)),
        "auth_access_token" => Some(c.token.clone()),
        "user_type" => Some(json!(if c.microsoft { "msa" } else { "mojang" })),
        "version_type" => Some(c.i.vanilla["type"].clone()),
        "resolution_width" => Some(c.width.clone()),
        "resolution_height" => Some(c.height.clone()),
        "natives_directory" => replace(&text(c.i.natives)),
        "launcher_name" => replace("Oblyvium-Launcher"),
        "launcher_version" => replace(c.i.launcher_version),
        "classpath" => Some(json!(classpath(c)?.join(separator(c.i.os)))),
        _ => None,
    };
    // `val != null`: valor ausente (`undefined`) deixa o argumento como está.
    Ok(v.filter(|v| !v.is_null()))
}

/// `_constructJVMArguments113`.
pub(super) fn modern(c: &Ctx) -> Result<Vec<String>, String> {
    let mut args: Vec<Value> = c.i.vanilla.pointer("/arguments/jvm").and_then(Value::as_array).cloned().ok_or("o JSON da versão não tem arguments.jvm")?;
    if let Some(jvm) = c.i.loader.pointer("/arguments/jvm").and_then(Value::as_array) {
        let lib = text(&c.i.common.join("libraries"));
        let id = c.i.loader["id"].as_str().unwrap_or("undefined");
        for a in jvm {
            let s = a.as_str().ok_or("argumento da JVM do carregador fora do formato")?;
            args.push(json!(s.replace("${library_directory}", &lib).replace("${classpath_separator}", separator(c.i.os)).replace("${version_name}", id)));
        }
    }
    let mut head = Vec::new();
    memory_and_dock(c, &mut head);
    head.extend(fixed(c)?);
    args.extend(head.into_iter().map(Value::String));
    args.push(c.i.loader.get("mainClass").cloned().unwrap_or(Value::Null));
    args.extend(c.i.vanilla.pointer("/arguments/game").and_then(Value::as_array).cloned().unwrap_or_default());

    let mut i = 0;
    while i < args.len() {
        let rules = match &args[i] {
            Value::Object(o) => o.get("rules").filter(|r| !r.is_null()).map(|r| r.as_array().cloned().unwrap_or_default()),
            _ => None,
        };
        if let Some(rules) = rules {
            let value = args[i]["value"].clone();
            match apply_rules(&rules, value, c.i.os, c.i.os_release, c.fullscreen) {
                Some(Value::String(s)) => args[i] = Value::String(s),
                Some(Value::Array(list)) => {
                    args.splice(i..=i, list);
                }
                // A 5.x entra em laço ou quebra com outro tipo; aqui o argumento some.
                Some(_) | None => {
                    args[i] = Value::Null;
                    i += 1;
                }
            }
            // Casou: o valor novo é conferido de novo na mesma posição (o `i--` da 5.x).
            continue;
        }
        if let Value::String(s) = &args[i] {
            if let Some(cap) = DISCOVERY.captures(s) {
                let m = cap.get(0).expect("match");
                let id = cap[1].to_string();
                let (s, start, end) = (s.clone(), m.start(), m.end());
                if let Some(v) = modern_value(c, &s, start, end, &id)? {
                    args[i] = v;
                }
            }
        }
        i += 1;
    }

    auto_connect(c, &mut args);
    match c.i.loader.pointer("/arguments/game") {
        Some(Value::Array(list)) => args.extend(list.iter().cloned()),
        Some(other) => args.push(other.clone()),
        None => {}
    }
    Ok(args.iter().filter(|a| !a.is_null()).map(js_string).collect())
}

/// `_resolveForgeArgs`.
fn forge_args(c: &Ctx) -> Result<Vec<String>, String> {
    let line = c.i.loader["minecraftArguments"].as_str().ok_or("o JSON do Forge não tem minecraftArguments")?;
    let mut out: Vec<Value> = Vec::new();
    for a in line.split(' ') {
        let v = DISCOVERY.captures(a).and_then(|cap| match &cap[1] {
            "auth_player_name" => Some(json!(c.name)),
            "version_name" => Some(json!(c.i.server.id())),
            "game_directory" => Some(json!(text(c.i.game_dir))),
            "assets_root" => Some(json!(text(&c.i.common.join("assets")))),
            "assets_index_name" => Some(c.i.vanilla["assets"].clone()),
            "auth_uuid" => Some(json!(if c.offline { "N/A".to_string() } else { c.uuid.clone() })),
            "auth_access_token" => Some(c.token.clone()),
            "user_type" => Some(json!(if c.microsoft { "msa" } else { "mojang" })),
            "user_properties" => Some(json!("{}")),
            "version_type" => Some(c.i.vanilla["type"].clone()),
            _ => None,
        });
        out.push(v.filter(|v| !v.is_null()).unwrap_or_else(|| json!(a)));
    }
    auto_connect(c, &mut out);
    if c.fullscreen {
        out.push(json!("--fullscreen"));
        out.push(json!(true));
    } else {
        out.push(json!("--width"));
        out.push(c.width.clone());
        out.push(json!("--height"));
        out.push(c.height.clone());
    }
    out.push(json!("--modListFile"));
    let id = c.i.loader["id"].as_str().unwrap_or_default();
    out.push(json!(if lte_minor(id, 9.0) { "forgeModList.json".to_string() } else { format!("absolute:{}", text(&c.i.game_dir.join("forgeModList.json"))) }));
    let mut out: Vec<String> = out.iter().map(js_string).collect();
    if c.liteloader.is_some() {
        out.push("--modRepo".into());
        out.push(text(&c.i.game_dir.join("liteloaderModList.json")));
        out.insert(0, "com.mumfrey.liteloader.launch.LiteLoaderTweaker".into());
        out.insert(0, "--tweakClass".into());
    }
    Ok(out)
}

/// `_constructJVMArguments112`.
pub(super) fn legacy(c: &Ctx) -> Result<Vec<String>, String> {
    let mut args = vec!["-cp".to_string(), classpath(c)?.join(separator(c.i.os))];
    memory_and_dock(c, &mut args);
    args.extend(fixed(c)?);
    args.push(format!("-Djava.library.path={}", text(c.i.natives)));
    args.push(c.i.loader["mainClass"].as_str().unwrap_or("undefined").to_string());
    args.extend(forge_args(c)?);
    Ok(args)
}

/// `constructJSONModList` (antes do 1.13): `forgeModList.json` ou `liteloaderModList.json` na pasta do jogo.
pub(super) fn json_mod_list(c: &Ctx, forge: bool, mods: &[&Module]) -> Result<(), String> {
    let id = c.i.loader["id"].as_str().unwrap_or_default();
    let prefix = if forge && requires_absolute(id) { "absolute:" } else { "" };
    let ids: Vec<String> = mods.iter().map(|m| if forge { maven::extensionless(&m.id) } else { maven::full(&m.id) }).collect();
    let list = json!({ "repositoryRoot": format!("{prefix}{}", text(&c.i.common.join("modstore"))), "modRef": ids });
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b"    "));
    serde::Serialize::serialize(&list, &mut ser).map_err(|e| e.to_string())?;
    let file = c.i.game_dir.join(if forge { "forgeModList.json" } else { "liteloaderModList.json" });
    fs::write(&file, buf).map_err(io(&file))
}

/// `constructModList` (1.13+): `forgeMods.list` com os caminhos (Fabric) ou os ids (Forge).
pub(super) fn mod_list(c: &Ctx, mods: &[&Module]) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for m in mods {
        lines.push(if c.fabric {
            text(&local_path(m, c.i.common, c.i.game_dir).ok_or_else(|| format!("caminho inválido do mod {}", m.id))?)
        } else {
            maven::extensionless(&m.id)
        });
    }
    let buf = lines.join("\n");
    if buf.is_empty() {
        return Ok(Vec::new());
    }
    let file = c.i.game_dir.join("forgeMods.list");
    fs::write(&file, buf).map_err(io(&file))?;
    Ok(if c.fabric {
        vec!["--fabric.addMods".into(), format!("@{}", text(&file))]
    } else {
        vec!["--fml.mavenRoots".into(), text(&Path::new("..").join("..").join("common").join("modstore")), "--fml.modLists".into(), text(&file)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rules_like_construct_jvm_arguments_113() {
        let r = |rules: Value, fullscreen: bool| apply_rules(rules.as_array().unwrap(), json!("v"), "windows", "10.0.26300", fullscreen);
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows" } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "osx" } }]), false), None);
        assert_eq!(r(json!([{ "action": "disallow", "os": { "name": "linux" } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "^10\\." } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "^6\\." } }]), false), None);
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "(" } }]), false), None, "regex inválida não casa");
        assert_eq!(r(json!([{ "action": "allow", "os": { "arch": "x86" } }]), false), None, "sem nome o allow não conta");
        assert_eq!(r(json!([{ "action": "allow", "features": { "is_demo_user": true } }]), false), None);
        assert_eq!(r(json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), true), Some(json!(["--fullscreen", "true"])));
        assert_eq!(r(json!([{ "action": "allow" }]), false), None, "regra sem os nem features não conta");
    }

    #[test]
    fn requires_absolute_like_forge() {
        assert!(!requires_absolute("1.7.10-Forge10.13.4.1614-1.7.10"), "1.9 ou antes");
        assert!(requires_absolute("1.12.2-forge-14.23.3.2655"));
        assert!(!requires_absolute("1.12.2-forge-14.23.3.2654"));
        assert!(requires_absolute("1.12.2-forge-14.23.5.2847"));
        assert!(requires_absolute("1.12.2-forge"), "sem versão: o catch da 5.x vale como verdade");
        assert!(lte_minor("1.7.10-x", 9.0));
        assert!(!lte_minor("1.12.2-x", 9.0));
        assert!(!lte_minor("semponto", 9.0), "NaN <= 9 é falso");
    }

    #[test]
    fn env_vars_with_jvm_options_are_blocked() {
        assert!(crate::launch::blocked_env("JAVA_TOOL_OPTIONS"));
        assert!(crate::launch::blocked_env("_java_options"));
        assert!(crate::launch::blocked_env("JDK_JAVA_OPTIONS"));
        assert!(!crate::launch::blocked_env("JAVA_HOME"));
        assert!(crate::launch::blocked_env("LD_AUDIT"));
    }

    #[test]
    fn ld_preload_keeps_only_accepted_libraries() {
        assert_eq!(
            crate::launch::filtered_preload("/usr/lib/libMangoHud.so:/home/a/cheat.so libgamemodeauto.so.0").as_deref(),
            Some("/usr/lib/libMangoHud.so:libgamemodeauto.so.0")
        );
        assert_eq!(crate::launch::filtered_preload("/home/a/cheat.so"), None);
    }

    #[test]
    fn os_release_has_three_parts_on_windows() {
        let r = crate::launch::os_release();
        if cfg!(windows) {
            assert_eq!(r.split('.').count(), 3, "{r}");
        }
    }
}
