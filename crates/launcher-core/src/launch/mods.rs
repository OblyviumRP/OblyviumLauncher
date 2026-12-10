//! Quais mods do servidor entram no jogo (`isModEnabled`, `resolveModConfiguration`, `setupLiteLoader`).

use crate::distro::files::local_path;
use crate::distro::{js_truthy, Module, Required, Server};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// `isModEnabled`: sem config vale o `def`; booleano vale ele; objeto vale o `value` (sem ele, ligado).
pub fn is_mod_enabled(cfg: Option<&Value>, required: &Required) -> bool {
    match cfg {
        None | Some(Value::Null) => required.def,
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").is_none_or(js_truthy),
        // `typeof [] === 'object'` e `[].value` é undefined: ligado.
        Some(Value::Array(_)) => true,
        Some(_) => false,
    }
}

/// Mods Forge/Fabric e LiteMods ligados, na ordem da 5.x.
#[derive(Default)]
pub struct Enabled<'a> {
    pub forge: Vec<&'a Module>,
    pub lite: Vec<&'a Module>,
}

const MOD_KINDS: [&str; 4] = ["ForgeMod", "LiteMod", "LiteLoader", "FabricMod"];

/// `resolveModConfiguration`: obrigatório ou ligado entra; os submódulos vêm antes do mod; o LiteLoader só passa
/// os submódulos dele.
pub fn resolve<'a>(cfg: &Map<String, Value>, modules: &'a [Module], out: &mut Enabled<'a>) {
    for m in modules.iter().filter(|m| MOD_KINDS.contains(&m.kind.as_str())) {
        let own = cfg.get(&m.versionless_id);
        if !(m.required.value || is_mod_enabled(own, &m.required)) {
            continue;
        }
        if !m.sub_modules.is_empty() {
            // A 5.x quebra se a config do mod não tem `mods`; aqui os submódulos ficam no padrão.
            let empty = Map::new();
            let sub = own.and_then(|v| v.get("mods")).and_then(Value::as_object).unwrap_or(&empty);
            resolve(sub, &m.sub_modules, out);
            if m.kind == "LiteLoader" {
                continue;
            }
        }
        if m.kind == "ForgeMod" || m.kind == "FabricMod" {
            out.forge.push(m);
        } else {
            out.lite.push(m);
        }
    }
}

/// `setupLiteLoader`: o último LiteLoader de cima que está ligado e existe no disco.
pub fn liteloader(server: &Server, cfg: &Map<String, Value>, common: &Path, game_dir: &Path) -> Option<PathBuf> {
    let mut found = None;
    for m in server.modules.iter().filter(|m| m.kind == "LiteLoader") {
        let on = m.required.value || is_mod_enabled(cfg.get(&m.versionless_id), &m.required);
        if let Some(p) = local_path(m, common, game_dir).filter(|p| on && p.exists()) {
            found = Some(p);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;

    fn server(modules: Value) -> crate::distro::Server {
        let d = Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": "1.7.10", "address": "a", "modules": modules }] })).unwrap();
        d.servers[0].clone()
    }

    fn m(kind: &str, id: &str, req: Value, subs: Value) -> Value {
        json!({ "id": id, "type": kind, "required": req, "subModules": subs, "artifact": { "url": "https://x.invalid/a" } })
    }

    #[test]
    fn enabled_like_is_mod_enabled() {
        let opt = Required { value: false, def: false };
        let on_by_default = Required { value: false, def: true };
        assert!(!is_mod_enabled(None, &opt));
        assert!(is_mod_enabled(None, &on_by_default));
        assert!(is_mod_enabled(Some(&json!(null)), &on_by_default));
        assert!(is_mod_enabled(Some(&json!(true)), &opt));
        assert!(!is_mod_enabled(Some(&json!(false)), &on_by_default));
        assert!(is_mod_enabled(Some(&json!({})), &opt), "objeto sem value vale ligado");
        assert!(!is_mod_enabled(Some(&json!({ "value": false })), &on_by_default));
        assert!(!is_mod_enabled(Some(&json!({ "value": null })), &on_by_default));
        assert!(!is_mod_enabled(Some(&json!("sim")), &on_by_default), "texto não é booleano nem objeto");
        assert!(is_mod_enabled(Some(&json!([])), &opt), "lista é objeto no JS");
    }

    #[test]
    fn submodules_come_before_their_mod_and_liteloader_only_passes_them() {
        let s = server(json!([
            m("LiteLoader", "com.mumfrey:liteloader:1.7.10", json!(null), json!([
                m("LiteMod", "c:mini:1.0@litemod", json!({ "value": false }), json!([])),
                m("LiteMod", "c:off:1.0@litemod", json!({ "value": false, "def": false }), json!([]))])),
            m("ForgeMod", "c:req:1.0", json!(null), json!([m("ForgeMod", "c:sub:2.0:client", json!(null), json!([]))])),
            m("ForgeMod", "c:opt:1.0", json!({ "value": false, "def": false }), json!([])),
            m("ForgeMod", "c:on:1.0", json!({ "value": false, "def": false }), json!([])),
            m("Library", "c:lib:1.0", json!(null), json!([])),
        ]));
        let cfg = json!({ "com.mumfrey:liteloader": { "mods": {} }, "c:req": { "mods": {} }, "c:on": true });
        let mut out = Enabled::default();
        resolve(cfg.as_object().unwrap(), &s.modules, &mut out);
        let ids = |v: &[&Module]| v.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&out.forge), ["c:sub:2.0:client", "c:req:1.0", "c:on:1.0"]);
        assert_eq!(ids(&out.lite), ["c:mini:1.0@litemod"]);
    }

    #[test]
    fn mod_with_submodules_and_no_config_uses_the_defaults() {
        let s = server(json!([m("ForgeMod", "c:req:1.0", json!(null), json!([m("ForgeMod", "c:sub:1.0", json!(null), json!([]))]))]));
        let mut out = Enabled::default();
        resolve(&Map::new(), &s.modules, &mut out);
        assert_eq!(out.forge.len(), 2);
    }

    #[test]
    fn liteloader_only_when_on_and_present() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let s = server(json!([m("LiteLoader", "com.mumfrey:liteloader:1.7.10", json!({ "value": false, "def": true }), json!([]))]));
        let empty = Map::new();
        assert_eq!(liteloader(&s, &empty, &common, dir.path()), None, "não existe no disco");
        let jar = common.join("libraries/com/mumfrey/liteloader/1.7.10/liteloader-1.7.10.jar");
        std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
        std::fs::write(&jar, "x").unwrap();
        assert!(liteloader(&s, &empty, &common, dir.path()).is_some());
        let off = json!({ "com.mumfrey:liteloader": false });
        assert_eq!(liteloader(&s, off.as_object().unwrap(), &common, dir.path()), None);
    }
}
