//! Mods opcionais do modpack (core/distrosync.js: as funções puras).

use super::Module;
use serde::Serialize;
use serde_json::{json, Map, Value};

const OPTIONAL_TYPES: [&str; 4] = ["ForgeMod", "LiteMod", "LiteLoader", "FabricMod"];

/// Mesmo formato de `PackMod` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PackMod {
    pub id: String,
    pub path: Vec<String>,
    pub name: String,
    pub version: String,
    pub required: bool,
    pub enabled: bool,
    pub available: bool,
    pub children: Vec<PackMod>,
}

pub fn is_pack_mod(m: &Module) -> bool {
    OPTIONAL_TYPES.contains(&m.kind.as_str())
}

/// scanOptionalSubModules: `{ mods, value? }` se houver opcionais abaixo, senão o `def` de `origin`.
pub fn scan(mdls: &[Module], origin: &Module) -> Value {
    let mut mods = Map::new();
    for m in mdls.iter().filter(|m| is_pack_mod(m)) {
        if !m.required.value {
            mods.insert(m.versionless_id.clone(), scan(&m.sub_modules, m));
        } else if !m.sub_modules.is_empty() {
            let v = scan(&m.sub_modules, m);
            if v.is_object() {
                mods.insert(m.versionless_id.clone(), v);
            }
        }
    }
    if mods.is_empty() {
        return Value::Bool(origin.required.def);
    }
    let mut ret = Map::new();
    ret.insert("mods".into(), Value::Object(mods));
    if !origin.required.value {
        ret.insert("value".into(), Value::Bool(origin.required.def));
    }
    Value::Object(ret)
}

/// mergeModConfiguration: leva a escolha antiga `o` para a configuração nova `n`.
pub fn merge(o: &Value, n: Value, n_req: bool) -> Value {
    match (o, n) {
        (Value::Bool(o), Value::Bool(_)) => Value::Bool(*o),
        (Value::Bool(o), Value::Object(mut n)) => {
            if !n_req {
                n.insert("value".into(), Value::Bool(*o));
            }
            Value::Object(n)
        }
        (Value::Object(o), Value::Bool(_)) => o.get("value").cloned().unwrap_or(Value::Bool(true)),
        (Value::Object(o), Value::Object(mut n)) => {
            if !n_req {
                n.insert("value".into(), o.get("value").cloned().unwrap_or(Value::Bool(true)));
            }
            if let Some(Value::Object(n_mods)) = n.get_mut("mods") {
                for (k, v) in n_mods.iter_mut() {
                    if let Some(old) = o.get("mods").and_then(|m| m.get(k)).filter(|x| !x.is_null()) {
                        *v = merge(old, v.take(), false);
                    }
                }
            }
            Value::Object(n)
        }
        (_, n) => n,
    }
}

/// resolveModConfiguration: a configuração dos mods de um servidor, mantendo as escolhas de `old`.
pub fn resolve(mdls: &[Module], old: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut mods = Map::new();
    for m in mdls.iter().filter(|m| is_pack_mod(m)) {
        let id = &m.versionless_id;
        let prev = old.and_then(|o| o.get(id)).filter(|v| !v.is_null());
        if !m.required.value {
            let v = scan(&m.sub_modules, m);
            mods.insert(id.clone(), match prev {
                Some(p) => merge(p, v, false),
                None => v,
            });
        } else if !m.sub_modules.is_empty() {
            let v = scan(&m.sub_modules, m);
            if v.is_object() {
                mods.insert(id.clone(), match prev {
                    Some(p) => merge(p, v, true),
                    None => v,
                });
            }
        }
    }
    mods
}

/// `Boolean(x)` do JS para o que pode estar em `value`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// packModValue: a mesma regra do lançamento (ProcessBuilder.isModEnabled).
pub fn value_of(conf: &Map<String, Value>, id: &str, def: bool) -> bool {
    match conf.get(id) {
        None | Some(Value::Null) => def,
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").is_none_or(truthy),
        Some(_) => def,
    }
}

/// packModTree: só os mods do modpack, com o estado que o lançamento vai usar.
pub fn tree(mdls: &[Module], conf: &Map<String, Value>, ids: &[String], parent_active: bool) -> Vec<PackMod> {
    let empty = Map::new();
    mdls.iter()
        .filter(|m| is_pack_mod(m))
        .map(|m| {
            let id = m.versionless_id.clone();
            let enabled = m.required.value || value_of(conf, &id, m.required.def);
            let mut path = ids.to_vec();
            path.push(id.clone());
            let child_conf = conf.get(&id).and_then(|c| c.get("mods")).and_then(Value::as_object).unwrap_or(&empty);
            PackMod {
                children: tree(&m.sub_modules, child_conf, &path, parent_active && enabled),
                name: m.name.clone().unwrap_or_else(|| id.clone()),
                version: m.version.clone().unwrap_or_default(),
                required: m.required.value,
                enabled,
                available: parent_active,
                path,
                id,
            }
        })
        .collect()
}

pub fn count(tree: &[PackMod]) -> usize {
    tree.iter().map(|m| 1 + count(&m.children)).sum()
}

/// setPackModValue: muda um mod dentro de `mods`, criando os níveis que faltam.
pub fn set_value(mods: &mut Map<String, Value>, ids: &[String], enabled: bool) {
    let Some((last, parents)) = ids.split_last() else { return };
    let mut level = mods;
    for id in parents {
        let entry = level.entry(id.clone()).or_insert(Value::Null);
        if !entry.is_object() {
            let value = if entry.is_null() { Value::Bool(true) } else { entry.take() };
            *entry = json!({ "value": value, "mods": {} });
        }
        let obj = entry.as_object_mut().expect("nível é objeto");
        if !obj.get("mods").is_some_and(Value::is_object) {
            obj.insert("mods".into(), json!({}));
        }
        level = obj.get_mut("mods").and_then(Value::as_object_mut).expect("mods é objeto");
    }
    match level.get_mut(last) {
        Some(Value::Object(o)) => {
            o.insert("value".into(), Value::Bool(enabled));
        }
        _ => {
            level.insert(last.clone(), Value::Bool(enabled));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Required;
    use serde_json::json;

    fn m(id: &str, required: bool, def: bool, kind: &str, subs: Vec<Module>) -> Module {
        Module {
            id: format!("{id}:1.0.0"),
            name: Some(id.to_string()),
            kind: kind.to_string(),
            required: Required { value: required, def },
            versionless_id: id.to_string(),
            version: Some("1.0.0".into()),
            sub_modules: subs,
            artifact: None,
            classpath: true,
        }
    }

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn resolve_lists_only_optional_mods() {
        let mdls = [
            m("a:core", true, true, "ForgeMod", vec![]),
            m("a:map", false, false, "ForgeMod", vec![]),
            m("a:lib", false, false, "Library", vec![]),
        ];
        assert_eq!(Value::Object(resolve(&mdls, None)), json!({ "a:map": false }));
    }

    #[test]
    fn resolve_keeps_the_previous_choice() {
        let mdls = [m("a:map", false, false, "ForgeMod", vec![])];
        let old = map(json!({ "a:map": true }));
        assert_eq!(Value::Object(resolve(&mdls, Some(&old))), json!({ "a:map": true }));
    }

    #[test]
    fn resolve_includes_optional_children_of_a_required_mod() {
        let mdls = [m("a:core", true, true, "ForgeMod", vec![m("a:extra", false, true, "ForgeMod", vec![])])];
        assert_eq!(Value::Object(resolve(&mdls, None)), json!({ "a:core": { "mods": { "a:extra": true } } }));
    }

    #[test]
    fn tree_shows_state_and_availability() {
        let mdls = [m("a:opt", false, true, "ForgeMod", vec![m("a:child", false, true, "ForgeMod", vec![])])];
        let conf = map(json!({ "a:opt": { "value": false, "mods": { "a:child": true } } }));
        let t = tree(&mdls, &conf, &[], true);
        assert!(!t[0].enabled);
        assert!(!t[0].required);
        assert!(!t[0].children[0].available);
        assert_eq!(t[0].children[0].path, ["a:opt", "a:child"]);
        assert_eq!(count(&t), 2);
    }

    #[test]
    fn value_of_follows_the_launch_rule() {
        assert!(value_of(&map(json!({})), "x", true));
        assert!(!value_of(&map(json!({ "x": false })), "x", true));
        assert!(value_of(&map(json!({ "x": { "mods": {} } })), "x", false));
        assert!(!value_of(&map(json!({ "x": { "value": false } })), "x", true));
    }

    #[test]
    fn set_value_creates_missing_levels() {
        let mut mods = map(json!({ "a:opt": true }));
        set_value(&mut mods, &["a:opt".into(), "a:child".into()], false);
        assert_eq!(Value::Object(mods.clone()), json!({ "a:opt": { "value": true, "mods": { "a:child": false } } }));
        set_value(&mut mods, &["a:opt".into()], false);
        assert_eq!(mods["a:opt"]["value"], false);
    }

    #[test]
    fn merge_table() {
        assert_eq!(merge(&json!(false), json!(true), false), json!(false));
        assert_eq!(merge(&json!(false), json!({ "mods": {} }), false), json!({ "mods": {}, "value": false }));
        assert_eq!(merge(&json!(false), json!({ "mods": {} }), true), json!({ "mods": {} }));
        assert_eq!(merge(&json!({ "mods": {} }), json!(false), false), json!(true));
        assert_eq!(
            merge(&json!({ "value": false, "mods": { "a": false } }), json!({ "mods": { "a": true, "b": true } }), false),
            json!({ "mods": { "a": false, "b": true }, "value": false })
        );
    }
}
