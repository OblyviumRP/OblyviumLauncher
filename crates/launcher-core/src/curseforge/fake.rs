//! O CurseForge falso dos testes da 5.x (`test/helpers/fakeCurseForge.js`): os mesmos mods, arquivos e respostas.

use super::fingerprint;
use crate::download::hash::{hex_of, Algo};
use crate::testserver::{serve_fn, Reply, Request, Server};
use serde_json::{json, Value};

pub struct Fake {
    pub server: Server,
}

impl Fake {
    pub fn api(&self) -> String {
        format!("{}/api", self.server.base)
    }

    pub fn base(&self) -> &str {
        &self.server.base
    }

    pub fn requests(&self) -> Vec<Request> {
        self.server.requests()
    }
}

struct File {
    id: u64,
    mod_id: u64,
    name: &'static str,
    content: &'static str,
    extra: Value,
    no_download: bool,
}

fn files() -> Vec<File> {
    let f = |id, mod_id, name, content, extra: Value| File { id, mod_id, name, content, extra, no_download: false };
    vec![
        f(1000, 100, "mapa-cf-1.0.jar", "mapa cf 1.0", json!({ "dependencies": [{ "modId": 101, "relationType": 3 }, { "modId": 104, "relationType": 2 }] })),
        f(1010, 101, "lib-cf-1.0.jar", "lib cf 1.0", json!({})),
        f(1011, 101, "lib-cf-0.9.jar", "lib cf 0.9", json!({ "fileDate": "2026-12-01T00:00:00Z", "releaseType": 2 })),
        File { no_download: true, ..f(1020, 102, "fechado-1.0.jar", "fechado 1.0", json!({})) },
        f(1030, 103, "sodium-cf-1.0.jar", "sodium cf 1.0", json!({})),
        f(1040, 104, "pacote-cf-1.0.zip", "pacote cf 1.0", json!({ "gameVersions": ["26.3"] })),
        f(1050, 105, "velho-1.0.jar", "velho 1.0", json!({ "gameVersions": ["1.20.1", "Fabric"] })),
    ]
}

fn public_file(base: &str, f: &File) -> Value {
    let mut v = json!({
        "id": f.id, "modId": f.mod_id, "fileName": f.name, "displayName": f.name,
        "isAvailable": true, "releaseType": 1, "fileDate": "2026-11-01T00:00:00Z",
        "gameVersions": ["26.3", "Fabric", "Client"],
        "hashes": [{ "value": hex_of(Algo::Sha1, f.content.as_bytes()), "algo": 1 }],
        "fileFingerprint": fingerprint(f.content.as_bytes()),
        "dependencies": [],
        "downloadUrl": if f.no_download { Value::Null } else { json!(format!("{base}/files/{}", f.name)) }
    });
    for (k, x) in f.extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn mod_json(id: u64, slug: &str, name: &str, class_id: u64) -> Value {
    json!({
        "id": id, "slug": slug, "name": name, "classId": class_id,
        "summary": format!("{name} de teste"),
        "authors": [{ "name": "autor" }],
        "logo": { "thumbnailUrl": format!("https://media.forgecdn.net/{slug}.png") },
        "downloadCount": 10, "categories": [], "screenshots": [],
        "links": { "websiteUrl": format!("https://www.curseforge.com/minecraft/mc-mods/{slug}") }
    })
}

pub fn mods() -> Vec<Value> {
    vec![
        mod_json(100, "cf-mapa", "Mapa CF", 6),
        mod_json(101, "cf-lib", "Lib CF", 6),
        mod_json(102, "cf-fechado", "Fechado CF", 6),
        mod_json(103, "sodium", "Sodium CF", 6),
        mod_json(104, "cf-pacote", "Pacote CF", 12),
        mod_json(105, "cf-velho", "Velho CF", 6),
    ]
}

pub fn start() -> Fake {
    let server = serve_fn(|req: &Request| {
        let base = format!("http://{}", req.headers.get("host").cloned().unwrap_or_default());
        let p = req.path.as_str();
        let data = |v: Value| Reply::json(200, &json!({ "data": v }));
        if let Some(name) = p.strip_prefix("/files/") {
            return match files().into_iter().find(|f| f.name == name) {
                Some(f) => Reply::bytes(200, f.content.as_bytes().to_vec()),
                None => Reply::json(404, &json!({})),
            };
        }
        match (req.method.as_str(), p) {
            (_, "/api/v1/categories") => data(json!([
                { "id": 423, "name": "Map and Information", "classId": 6, "parentCategoryId": 6 },
                { "id": 407, "name": "Biomes", "classId": 6, "parentCategoryId": 406 },
                { "id": 6814, "name": "Performance", "classId": 6, "parentCategoryId": 6 }
            ])),
            (_, "/api/v1/mods/search") => {
                let class: u64 = req.param("classId").and_then(|c| c.parse().ok()).unwrap_or(0);
                let list: Vec<Value> = mods().into_iter().filter(|m| m["classId"] == class).collect();
                let n = list.len();
                Reply::json(200, &json!({ "data": list, "pagination": { "index": 0, "pageSize": 20, "resultCount": n, "totalCount": n } }))
            }
            ("POST", "/api/v1/mods") => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let ids: Vec<u64> = body["modIds"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                data(Value::Array(mods().into_iter().filter(|m| ids.contains(&m["id"].as_u64().unwrap())).collect()))
            }
            ("POST", "/api/v1/fingerprints/432") => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let prints: Vec<u64> = body["fingerprints"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                let exact: Vec<Value> = files()
                    .iter()
                    .filter(|f| prints.contains(&u64::from(fingerprint(f.content.as_bytes()))))
                    .map(|f| json!({ "id": f.mod_id, "file": public_file(&base, f) }))
                    .collect();
                data(json!({ "exactMatches": exact }))
            }
            _ => {
                let Some(rest) = p.strip_prefix("/api/v1/mods/") else { return Reply::json(404, &json!({})) };
                let (id, tail) = rest.split_once('/').unwrap_or((rest, ""));
                let Ok(id) = id.parse::<u64>() else { return Reply::json(404, &json!({})) };
                match tail {
                    "files" => data(Value::Array(files().iter().filter(|f| f.mod_id == id).map(|f| public_file(&base, f)).collect())),
                    "description" => data(json!("<p>Descrição</p>")),
                    "" => match mods().into_iter().find(|m| m["id"] == id) {
                        Some(m) => data(m),
                        None => Reply::json(404, &json!({})),
                    },
                    _ => Reply::json(404, &json!({})),
                }
            }
        }
    });
    Fake { server }
}
