//! Distribuição (distribution.json) no formato do helios-core da 5.x.

pub mod fetch;
pub mod files;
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

/// `artifact` de um módulo: de onde baixar e como conferir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub url: String,
    /// MD5 em hex. `None` (ausente ou vazio): basta o arquivo existir, como o `servers.dat`.
    pub md5: Option<String>,
    pub size: Option<u64>,
    /// Caminho relativo; sem ele, o caminho sai do id Maven.
    pub path: Option<String>,
}

impl Artifact {
    fn parse(v: &Value) -> Option<Artifact> {
        Some(Artifact {
            url: v["url"].as_str()?.to_string(),
            md5: v["MD5"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            size: v["size"].as_u64(),
            path: v["path"].as_str().map(str::to_string),
        })
    }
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
    /// `None` sem `artifact.url`: o módulo não tem o que baixar.
    pub artifact: Option<Artifact>,
    /// `classpath` da distribuição (`?? true` e verdade do JS): biblioteca que entra no classpath.
    pub classpath: bool,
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
            artifact: Artifact::parse(&v["artifact"]),
            classpath: v.get("classpath").filter(|c| !c.is_null()).is_none_or(js_truthy),
            id,
        }
    }
}


/// Verdade do JS: `false`, `0`, `NaN`, texto vazio e `null` são falsos.
pub(crate) fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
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
    fn artifact_is_parsed_and_empty_md5_means_no_hash() {
        let m = Module::parse(&json!({ "id": "a:b:1", "type": "Library",
            "artifact": { "url": "https://x/b.jar", "MD5": "AB", "size": 3, "path": "x/b.jar" } }));
        assert_eq!(m.artifact, Some(Artifact { url: "https://x/b.jar".into(), md5: Some("AB".into()), size: Some(3), path: Some("x/b.jar".into()) }));
        let m = Module::parse(&json!({ "id": "s", "type": "File", "artifact": { "url": "u", "MD5": "" } }));
        assert_eq!(m.artifact.unwrap().md5, None);
        assert_eq!(Module::parse(&json!({ "id": "s", "type": "File", "artifact": { "MD5": "aa" } })).artifact, None);
        assert_eq!(Module::parse(&json!({ "id": "s", "type": "File" })).artifact, None);
    }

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

    #[test]
    fn classpath_flag_follows_js_truthiness() {
        let m = |v: serde_json::Value| Module::parse(&serde_json::json!({ "id": "g:a:1", "type": "Library", "classpath": v })).classpath;
        assert!(m(serde_json::Value::Null));
        assert!(Module::parse(&serde_json::json!({ "id": "g:a:1", "type": "Library" })).classpath);
        assert!(!m(serde_json::json!(false)));
        assert!(!m(serde_json::json!(0)));
        assert!(!m(serde_json::json!("")));
        assert!(m(serde_json::json!("não")));
    }
}
