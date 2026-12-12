//! A Modrinth falsa dos testes da 5.x (`test/helpers/fakeModrinth.js`), com os mesmos projetos e arquivos.

use crate::download::hash::{hex_of, Algo};
use crate::testserver::{serve_fn, Reply, Request, Server};
use serde_json::{json, Value};

pub struct Fake {
    pub server: Server,
}

impl Fake {
    pub fn api(&self) -> String {
        format!("{}/v2", self.server.base)
    }

    pub fn base(&self) -> &str {
        &self.server.base
    }

    pub fn requests(&self) -> Vec<Request> {
        self.server.requests()
    }

    /// Pedidos de download (`/files/...`) feitos até agora.
    pub fn file_requests(&self) -> usize {
        self.requests().iter().filter(|r| r.path.starts_with("/files/")).count()
    }
}

/// (nome anunciado, conteúdo)
pub const FILES: [(&str, &str); 10] = [
    ("sodium-1.0.jar", "sodium 1.0"),
    ("iris-1.0.jar", "iris 1.0"),
    ("iris-2.0.jar", "iris 2.0"),
    ("mapa-1.0.jar", "mapa 1.0"),
    ("pacote-1.0.zip", "pacote 1.0"),
    ("sombra-1.0.zip", "sombra 1.0"),
    ("corrompido-1.0.jar", "conteudo real"),
    ("../evil.jar", "conteudo hostil"),
    ("..", "conteudo invalido"),
    ("quebrado-1.0.jar", "quebrado 1.0"),
];

pub fn content(name: &str) -> Option<&'static str> {
    FILES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

fn project(id: &str, slug: &str, title: &str, kind: &str, extra: Value) -> Value {
    let mut p = json!({
        "id": id, "slug": slug, "title": title, "project_type": kind,
        "description": format!("{title} de teste"),
        "body": format!("# {title}\n\nDescrição de **{title}**."),
        "icon_url": null, "gallery": [], "categories": []
    });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn projects() -> Vec<Value> {
    vec![
        project("AAAAAAAA", "sodium", "Sodium", "mod", json!({})),
        project("BBBBBBBB", "iris", "Iris", "mod", json!({
            "body": "Texto <script>window.__xss = 1</script><img src=\"x\" onerror=\"window.__xss = 2\"> [site](https://example.com) [local](file:///C:/x)",
            "gallery": [{ "url": "https://cdn.example.com/a.png", "title": "Tela", "ordering": 0 }]
        })),
        project("CCCCCCCC", "mapa", "Mapa", "mod", json!({ "categories": ["utility"] })),
        project("DDDDDDDD", "pacote", "Pacote", "resourcepack", json!({})),
        project("EEEEEEEE", "sombra", "Sombra", "shader", json!({})),
        project("FFFFFFFF", "corrompido", "Corrompido", "mod", json!({})),
        project("GGGGGGGG", "hostil", "Hostil", "mod", json!({})),
        project("HHHHHHHH", "extra", "Extra", "plugin", json!({})),
        project("IIIIIIII", "invalido", "Invalido", "mod", json!({})),
        project("JJJJJJJJ", "quebrado", "Quebrado", "mod", json!({})),
    ]
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn file_ref(base: &str, name: &str) -> Value {
    // O corrompido anuncia o hash de outro conteúdo.
    let body = if name == "corrompido-1.0.jar" { "outro conteudo" } else { content(name).unwrap() };
    json!({
        "url": format!("{base}/files/{}", urlencode(name)),
        "filename": name,
        "primary": true,
        "size": body.len(),
        "hashes": { "sha1": hex_of(Algo::Sha1, body.as_bytes()), "sha512": hex_of(Algo::Sha512, body.as_bytes()) }
    })
}

fn version(base: &str, id: &str, project: &str, number: &str, loaders: &[&str], file: &str, deps: &[&str]) -> Value {
    json!({
        "id": id, "project_id": project, "version_number": number, "version_type": "release",
        "loaders": loaders, "game_versions": ["1.20.1"],
        "dependencies": deps.iter().map(|d| json!({ "project_id": d, "dependency_type": "required" })).collect::<Vec<_>>(),
        "files": [file_ref(base, file)],
        "date_published": "2026-01-01T00:00:00Z"
    })
}

/// Versões por projeto, a mais nova primeiro.
pub fn versions(base: &str) -> Vec<(&'static str, Vec<Value>)> {
    vec![
        ("AAAAAAAA", vec![version(base, "va1", "AAAAAAAA", "1.0", &["forge"], "sodium-1.0.jar", &[])]),
        ("BBBBBBBB", vec![
            version(base, "vb2", "BBBBBBBB", "2.0", &["forge"], "iris-2.0.jar", &["AAAAAAAA"]),
            version(base, "vb1", "BBBBBBBB", "1.0", &["forge"], "iris-1.0.jar", &["AAAAAAAA"]),
        ]),
        ("CCCCCCCC", vec![version(base, "vc1", "CCCCCCCC", "1.0", &["forge"], "mapa-1.0.jar", &[])]),
        ("DDDDDDDD", vec![version(base, "vd1", "DDDDDDDD", "1.0", &["minecraft"], "pacote-1.0.zip", &[])]),
        ("EEEEEEEE", vec![version(base, "ve1", "EEEEEEEE", "1.0", &["iris"], "sombra-1.0.zip", &[])]),
        ("FFFFFFFF", vec![version(base, "vf1", "FFFFFFFF", "1.0", &["forge"], "corrompido-1.0.jar", &[])]),
        ("GGGGGGGG", vec![version(base, "vg1", "GGGGGGGG", "1.0", &["forge"], "../evil.jar", &[])]),
        ("IIIIIIII", vec![version(base, "vi1", "IIIIIIII", "1.0", &["forge"], "..", &["AAAAAAAA"])]),
        ("JJJJJJJJ", vec![version(base, "vj1", "JJJJJJJJ", "1.0", &["forge"], "quebrado-1.0.jar", &["AAAAAAAA"])]),
    ]
}

fn find_project(id_or_slug: &str) -> Option<Value> {
    projects().into_iter().find(|p| p["id"] == id_or_slug || p["slug"] == id_or_slug)
}

/// `decodeURIComponent` de um trecho do caminho.
fn decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

pub fn start() -> Fake {
    let server = serve_fn(move |req: &Request| {
        // A porta só existe depois do bind: os links de download saem do Host do pedido.
        let base = format!("http://{}", req.headers.get("host").cloned().unwrap_or_default());
        let p = req.path.as_str();
        if let Some(name) = p.strip_prefix("/files/") {
            let name = decode(name);
            if name == "sumiu.jar" || name == "quebrado-1.0.jar" {
                return Reply::json(404, &json!({}));
            }
            if name == "corte.jar" {
                return Reply::bytes(200, b"parte de um arquivo e mais um pouco que nunca chega".to_vec()).cut(19);
            }
            return match content(&name) {
                Some(c) => Reply::bytes(200, c.as_bytes().to_vec()),
                None => Reply::json(404, &json!({})),
            };
        }
        match p {
            "/v2/search" => {
                if req.param("query").as_deref() == Some("limite") {
                    return Reply::json(429, &json!({ "error": "ratelimited" })).header("retry-after", "0");
                }
                let facets: Value = serde_json::from_str(&req.param("facets").unwrap_or_default()).unwrap_or(Value::Null);
                let kind = facets[0][0].as_str().unwrap_or("").split(':').nth(1).unwrap_or("").to_string();
                let hits: Vec<Value> = projects()
                    .into_iter()
                    .filter(|pr| pr["project_type"] == kind.as_str())
                    .map(|pr| json!({
                        "project_id": pr["id"], "slug": pr["slug"], "title": pr["title"], "description": pr["description"],
                        "author": "autor", "downloads": 1000, "icon_url": pr["icon_url"], "categories": pr["categories"]
                    }))
                    .collect();
                let offset: u64 = req.param("offset").and_then(|o| o.parse().ok()).unwrap_or(0);
                Reply::json(200, &json!({ "hits": hits, "offset": offset, "limit": 20, "total_hits": hits.len() }))
            }
            "/v2/tag/category" => Reply::json(200, &json!([
                { "name": "utility", "project_type": "mod", "header": "categories", "icon": "" },
                { "name": "optimization", "project_type": "mod", "header": "categories", "icon": "" },
                { "name": "decoration", "project_type": "resourcepack", "header": "categories", "icon": "" },
                { "name": "64x", "project_type": "resourcepack", "header": "resolutions", "icon": "" }
            ])),
            "/v2/projects" => {
                let ids: Vec<String> = serde_json::from_str(&req.param("ids").unwrap_or_default()).unwrap_or_default();
                Reply::json(200, &Value::Array(ids.iter().filter_map(|i| find_project(i)).collect()))
            }
            "/v2/version_files" | "/v2/version_files/update" => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let hashes: Vec<&str> = body["hashes"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                let mut out = serde_json::Map::new();
                for (_, list) in versions(&base) {
                    for v in &list {
                        for f in v["files"].as_array().unwrap() {
                            let sha1 = f["hashes"]["sha1"].as_str().unwrap();
                            if hashes.contains(&sha1) {
                                out.insert(sha1.into(), if p.ends_with("/update") { list[0].clone() } else { v.clone() });
                            }
                        }
                    }
                }
                Reply::json(200, &Value::Object(out))
            }
            _ => {
                if let Some(rest) = p.strip_prefix("/v2/project/") {
                    if let Some(id) = rest.strip_suffix("/version") {
                        let list = find_project(&decode(id))
                            .and_then(|pr| versions(&base).into_iter().find(|(k, _)| pr["id"] == *k).map(|(_, l)| l))
                            .unwrap_or_default();
                        return Reply::json(200, &Value::Array(list));
                    }
                    if !rest.contains('/') {
                        return match find_project(&decode(rest)) {
                            Some(pr) => Reply::json(200, &pr),
                            None => Reply::json(404, &json!({})),
                        };
                    }
                }
                Reply::json(404, &json!({}))
            }
        }
    });
    Fake { server }
}
