//! Distribuição (distribution.json) no formato do helios-core da 5.x.

pub mod fetch;
pub mod java;
pub mod packmods;
pub mod settings;
pub mod sync;
pub mod view;

use serde_json::Value;

pub use java::JavaOptions;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Required {
    pub value: bool,
    pub def: bool,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub id: String,
    pub name: Option<String>,
    /// `type` da distribuição: ForgeMod, Library, Fabric...
    pub kind: String,
    pub required: Required,
    /// `group:artifact` (e `:classifier`): a chave do mod em `modConfigurations`.
    pub versionless_id: String,
    pub version: Option<String>,
    pub sub_modules: Vec<Module>,
}

#[derive(Debug, Clone)]
pub struct Server {
    pub raw: Value,
    pub modules: Vec<Module>,
    pub java: JavaOptions,
    pub main: bool,
}

#[derive(Debug, Clone)]
pub struct Distribution {
    pub raw: Value,
    pub servers: Vec<Server>,
}

/// `group:artifact[:version[:classifier]][@ext]` (MavenUtil do helios). Fora desse formato, o id inteiro.
fn maven(id: &str) -> (String, Option<String>) {
    let base = id.split('@').next().unwrap_or(id);
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return (id.to_string(), None);
    }
    let mut versionless = format!("{}:{}", parts[0], parts[1]);
    if let Some(classifier) = parts.get(3) {
        versionless.push(':');
        versionless.push_str(classifier);
    }
    (versionless, parts.get(2).map(|v| v.to_string()))
}

impl Module {
    pub fn parse(v: &Value) -> Module {
        let id = v["id"].as_str().unwrap_or_default().to_string();
        let (versionless_id, version) = maven(&id);
        let req = &v["required"];
        Module {
            name: v["name"].as_str().map(str::to_string),
            kind: v["type"].as_str().unwrap_or_default().to_string(),
            // Sem `required`, o módulo é obrigatório e vem ligado (helios: resolveRequired).
            required: Required { value: req["value"].as_bool().unwrap_or(true), def: req["def"].as_bool().unwrap_or(true) },
            versionless_id,
            version,
            sub_modules: v["subModules"].as_array().map(|a| a.iter().map(Module::parse).collect()).unwrap_or_default(),
            id,
        }
    }
}

impl Server {
    pub fn id(&self) -> &str {
        self.raw["id"].as_str().unwrap_or_default()
    }

    pub fn mc_version(&self) -> &str {
        self.raw["minecraftVersion"].as_str().unwrap_or_default()
    }

    /// `javaOptions.ram` (`minimum` e `recommended` em MB), se houver.
    pub fn ram(&self) -> Option<&Value> {
        self.raw.pointer("/javaOptions/ram").filter(|v| !v.is_null())
    }

    /// Servidor que aparece na lista: a 5.x esconde o "SELECT" e os de celular.
    pub fn listed(&self) -> bool {
        self.id() != "SELECT" && self.raw["mobile"].is_null()
    }
}

impl Distribution {
    pub fn parse(raw: Value) -> Result<Distribution, String> {
        let list = raw["servers"].as_array().ok_or("a distribuição não tem lista de servidores")?;
        if list.iter().any(|s| s["id"].as_str().is_none()) {
            return Err("servidor sem id na distribuição".into());
        }
        // O primeiro com mainServer ganha; sem nenhum, o primeiro da lista (helios: resolveMainServerIndex).
        let main = list.iter().position(|s| s["mainServer"].as_bool() == Some(true)).unwrap_or(0);
        let (platform, arch) = (java::node_platform(), java::node_arch());
        let servers = list
            .iter()
            .enumerate()
            .map(|(i, s)| Server {
                modules: s["modules"].as_array().map(|a| a.iter().map(Module::parse).collect()).unwrap_or_default(),
                java: java::with_defaults_for_new_versions(s, java::effective(s, platform, arch)),
                main: i == main,
                raw: s.clone(),
            })
            .collect();
        Ok(Distribution { raw, servers })
    }

    pub fn server(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.id() == id)
    }

    pub fn main_server(&self) -> Option<&Server> {
        self.servers.iter().find(|s| s.main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maven_id_gives_versionless_id_and_version() {
        let m = Module::parse(&json!({ "id": "net.x:jei:15.2.0@jar", "type": "ForgeMod" }));
        assert_eq!((m.versionless_id.as_str(), m.version.as_deref()), ("net.x:jei", Some("15.2.0")));
        assert_eq!(m.required, Required { value: true, def: true });
        let c = Module::parse(&json!({ "id": "g:a:1.0:client", "type": "Library", "required": { "value": false } }));
        assert_eq!(c.versionless_id, "g:a:client");
        assert_eq!(c.required, Required { value: false, def: true });
    }

    #[test]
    fn sub_modules_are_parsed_recursively() {
        let m = Module::parse(&json!({
            "id": "a:pai:1", "type": "ForgeMod",
            "subModules": [{ "id": "a:filho:2", "type": "ForgeMod", "name": "Filho" }]
        }));
        assert_eq!(m.sub_modules.len(), 1);
        assert_eq!(m.sub_modules[0].name.as_deref(), Some("Filho"));
    }

    #[test]
    fn first_main_server_wins_and_index_zero_is_the_fallback() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "a" }, { "id": "b", "mainServer": true }, { "id": "c", "mainServer": true }
        ]}))
        .unwrap();
        assert_eq!(d.main_server().unwrap().id(), "b");
        assert!(!d.server("c").unwrap().main);
        let d = Distribution::parse(json!({ "servers": [{ "id": "a" }, { "id": "b" }] })).unwrap();
        assert_eq!(d.main_server().unwrap().id(), "a");
    }

    #[test]
    fn select_and_mobile_servers_are_not_listed() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "SELECT" }, { "id": "celular", "mobile": true }, { "id": "rp" }
        ]}))
        .unwrap();
        let listed: Vec<&str> = d.servers.iter().filter(|s| s.listed()).map(Server::id).collect();
        assert_eq!(listed, ["rp"]);
    }

    #[test]
    fn server_ram_and_java_come_from_the_raw_server() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "rp", "minecraftVersion": "1.20.1", "javaOptions": { "ram": { "minimum": 4096 } } }
        ]}))
        .unwrap();
        let s = &d.servers[0];
        assert_eq!(s.ram(), Some(&json!({ "minimum": 4096 })));
        assert_eq!(s.java.suggested_major, 17);
        assert_eq!(s.mc_version(), "1.20.1");
    }

    #[test]
    fn distribution_without_servers_or_ids_is_refused() {
        assert!(Distribution::parse(json!({})).is_err());
        assert!(Distribution::parse(json!({ "servers": [{ "name": "sem id" }] })).is_err());
    }
}
