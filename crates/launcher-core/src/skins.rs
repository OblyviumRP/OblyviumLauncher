//! Skins e capas de uma conta Microsoft pela API de serviços do Minecraft, mais a biblioteca local
//! de skins na pasta de dados (como `core/skins.js` da 5.x).

use std::fmt;
use std::path::{Path, PathBuf};

use reqwest::{multipart, Client, Method, RequestBuilder};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::download::hash::{hex_of, Algo};
use crate::download::write_atomic;

const API: &str = "https://api.minecraftservices.com";
const MAX_SKIN_BYTES: usize = 256 * 1024;
const MAX_LIBRARY: usize = 60;

#[derive(Debug, Clone, PartialEq)]
pub enum SkinError {
    TooLarge,
    NotPng,
    BadSize(u32, u32),
    Network,
    NetworkTexture,
    Unauthorized,
    RateLimited,
    Http(u16),
    HttpTexture(u16),
    BadUrl,
    NotFound,
    LibraryFull,
    Io(String),
}

impl SkinError {
    pub fn code(&self) -> &'static str {
        match self {
            SkinError::TooLarge => "TOO_LARGE",
            SkinError::NotPng => "NOT_PNG",
            SkinError::BadSize(..) => "BAD_SIZE",
            SkinError::Network | SkinError::NetworkTexture => "NETWORK",
            SkinError::Unauthorized => "UNAUTHORIZED",
            SkinError::RateLimited => "RATE_LIMITED",
            SkinError::Http(_) | SkinError::HttpTexture(_) => "HTTP",
            SkinError::BadUrl => "BAD_URL",
            SkinError::NotFound => "NOT_FOUND",
            SkinError::LibraryFull => "LIBRARY_FULL",
            SkinError::Io(_) => "IO",
        }
    }
}

impl fmt::Display for SkinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkinError::TooLarge => write!(f, "O arquivo é grande demais para uma skin."),
            SkinError::NotPng => write!(f, "Escolha um arquivo .png."),
            SkinError::BadSize(w, h) => write!(f, "A skin precisa ter 64×64 pixels (este arquivo tem {w}×{h})."),
            SkinError::Network => write!(f, "Sem conexão com os servidores do Minecraft."),
            SkinError::NetworkTexture => write!(f, "Sem conexão para baixar a skin."),
            SkinError::Unauthorized => write!(f, "A sessão expirou. Entre de novo na conta."),
            SkinError::RateLimited => write!(f, "Muitas trocas seguidas. Tente de novo em alguns minutos."),
            SkinError::Http(n) => write!(f, "Os servidores do Minecraft recusaram o pedido ({n})."),
            SkinError::HttpTexture(n) => write!(f, "Não foi possível baixar a skin ({n})."),
            SkinError::BadUrl => write!(f, "Endereço de textura inválido."),
            SkinError::NotFound => write!(f, "Skin não encontrada na biblioteca."),
            SkinError::LibraryFull => write!(f, "A biblioteca aceita até {MAX_LIBRARY} skins."),
            SkinError::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for SkinError {}

fn io_err(e: impl fmt::Display) -> SkinError {
    SkinError::Io(e.to_string())
}

/// Largura e altura de um PNG, ou `None` quando os bytes não são um PNG.
fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    const SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if b.len() < 24 || b[..8] != SIG || &b[12..16] != b"IHDR" {
        return None;
    }
    Some((u32::from_be_bytes(b[16..20].try_into().ok()?), u32::from_be_bytes(b[20..24].try_into().ok()?)))
}

/// Uma skin é um PNG 64×64 (ou 64×32 antigo) de até 256 KiB.
pub fn validate(png: &[u8]) -> Result<(), SkinError> {
    if png.len() > MAX_SKIN_BYTES {
        return Err(SkinError::TooLarge);
    }
    match png_size(png) {
        None => Err(SkinError::NotPng),
        Some((64, 64 | 32)) => Ok(()),
        Some((w, h)) => Err(SkinError::BadSize(w, h)),
    }
}

/// `data:image/png;base64,…`, como o `bufToDataUrl` da 5.x.
pub fn to_data_url(png: &[u8]) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

pub fn variant_of(v: &str) -> &'static str {
    if v.eq_ignore_ascii_case("slim") {
        "slim"
    } else {
        "classic"
    }
}

/// O braço Slim tem 3 pixels, então as colunas 54 e 55 (as últimas do braço direito) ficam transparentes.
/// Na dúvida (64×32, PNG que não abre), é clássico; a pessoa ainda pode trocar na tela.
pub fn detect_variant(png: &[u8]) -> &'static str {
    // shortcut: skin Slim com essa sobra pintada sai como clássica, comparar cores se aparecer na prática.
    match slim_arm(png) {
        Some(true) => "slim",
        _ => "classic",
    }
}

fn slim_arm(png: &[u8]) -> Option<bool> {
    validate(png).ok()?;
    if png_size(png) != Some((64, 64)) {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let step = info.color_type.samples();
    // O alfa é o último byte de cada pixel.
    Some((20..32).all(|y| (54..56).all(|x| buf[y * info.line_size + x * step + step - 1] == 0)))
}

/* Serviços do Minecraft */

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActiveSkin {
    pub url: String,
    pub variant: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cape {
    pub id: String,
    pub alias: String,
    pub url: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    pub skin: Option<ActiveSkin>,
    pub capes: Vec<Cape>,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// A Mojang manda `http://textures.minecraft.net/...`; a CSP da tela só aceita imagens https.
fn texture_text(v: &Value) -> String {
    let u = text(v, "url");
    match u.strip_prefix("http://textures.minecraft.net/") {
        Some(rest) => format!("https://textures.minecraft.net/{rest}"),
        None => u,
    }
}

fn summarize(p: &Value) -> Profile {
    let active = |v: &&Value| v.get("state").and_then(Value::as_str) == Some("ACTIVE");
    let list = |key: &str| p.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    Profile {
        skin: list("skins").iter().find(active).map(|s| ActiveSkin { url: texture_text(s), variant: variant_of(&text(s, "variant")).into() }),
        capes: list("capes")
            .iter()
            .map(|c| Cape { id: text(c, "id"), alias: text(c, "alias"), url: texture_text(c), active: active(&c) })
            .collect(),
    }
}

pub struct Api {
    base: String,
}

impl Api {
    pub fn live() -> Self {
        Api::at(API)
    }

    pub fn at(base: &str) -> Self {
        Api { base: base.trim_end_matches('/').to_string() }
    }

    async fn call(&self, req: RequestBuilder, token: &str) -> Result<Profile, SkinError> {
        let res = req.bearer_auth(token).send().await.map_err(|_| SkinError::Network)?;
        match res.status().as_u16() {
            401 => return Err(SkinError::Unauthorized),
            429 => return Err(SkinError::RateLimited),
            n if !res.status().is_success() => return Err(SkinError::Http(n)),
            _ => {}
        }
        let status = res.status().as_u16();
        let body = res.text().await.map_err(|_| SkinError::Network)?;
        if body.is_empty() {
            return Ok(summarize(&Value::Null));
        }
        serde_json::from_str(&body).map(|v| summarize(&v)).map_err(|_| SkinError::Http(status))
    }

    fn url(&self, tail: &str) -> String {
        format!("{}/minecraft/profile{tail}", self.base)
    }

    pub async fn profile(&self, c: &Client, token: &str) -> Result<Profile, SkinError> {
        self.call(c.get(self.url("")), token).await
    }

    pub async fn upload(&self, c: &Client, token: &str, png: &[u8], variant: &str) -> Result<Profile, SkinError> {
        validate(png)?;
        let file = multipart::Part::bytes(png.to_vec()).file_name("skin.png").mime_str("image/png").map_err(io_err)?;
        let form = multipart::Form::new().text("variant", variant_of(variant)).part("file", file);
        self.call(c.post(self.url("/skins")).multipart(form), token).await
    }

    pub async fn reset(&self, c: &Client, token: &str) -> Result<Profile, SkinError> {
        self.call(c.delete(self.url("/skins/active")), token).await
    }

    pub async fn set_cape(&self, c: &Client, token: &str, cape: Option<&str>) -> Result<Profile, SkinError> {
        let req = match cape {
            None => c.delete(self.url("/capes/active")),
            Some(id) => c.request(Method::PUT, self.url("/capes/active")).json(&serde_json::json!({ "capeId": id })),
        };
        self.call(req, token).await
    }
}

fn texture_url(url: &str, host_ok: &dyn Fn(&str) -> bool) -> Result<url::Url, SkinError> {
    let u = url::Url::parse(url).map_err(|_| SkinError::BadUrl)?;
    if !matches!(u.scheme(), "http" | "https") || !u.host_str().is_some_and(host_ok) {
        return Err(SkinError::BadUrl);
    }
    Ok(u)
}

async fn fetch_texture(c: &Client, u: url::Url) -> Result<Vec<u8>, SkinError> {
    let res = c.get(u).send().await.map_err(|_| SkinError::NetworkTexture)?;
    if !res.status().is_success() {
        return Err(SkinError::HttpTexture(res.status().as_u16()));
    }
    let bytes = res.bytes().await.map_err(|_| SkinError::NetworkTexture)?.to_vec();
    validate(&bytes)?;
    Ok(bytes)
}

/// Só `textures.minecraft.net`, e sempre por https (a 5.x trocava `http:` por `https:`).
pub async fn download_texture(c: &Client, url: &str) -> Result<Vec<u8>, SkinError> {
    let mut u = texture_url(url, &|h| h == "textures.minecraft.net")?;
    u.set_scheme("https").map_err(|_| SkinError::BadUrl)?;
    fetch_texture(c, u).await
}

/// Como `download_texture`, com o host aceito escolhido e sem trocar o esquema (para os testes).
pub async fn download_texture_with(c: &Client, url: &str, host_ok: &dyn Fn(&str) -> bool) -> Result<Vec<u8>, SkinError> {
    fetch_texture(c, texture_url(url, host_ok)?).await
}

/* Biblioteca local: <dados>/skins/library.json e um PNG por entrada. */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub variant: String,
    pub file: String,
    #[serde(default)]
    pub hash: String,
    #[serde(rename = "addedAt", default)]
    pub added_at: String,
}

fn dir(data: &Path) -> PathBuf {
    data.join("skins")
}

fn entry_file(data: &Path, e: &LibraryEntry) -> PathBuf {
    // Só o nome do arquivo (o `path.basename` da 5.x): `file` nunca sai da pasta.
    dir(data).join(Path::new(&e.file).file_name().unwrap_or_default())
}

/// Lista vazia quando o arquivo falta, está quebrado ou não é uma lista; entradas sem `id`/`file` de texto somem.
pub fn library(data: &Path) -> Vec<LibraryEntry> {
    let Ok(raw) = std::fs::read_to_string(dir(data).join("library.json")) else { return Vec::new() };
    let Ok(Value::Array(list)) = serde_json::from_str(&raw) else { return Vec::new() };
    list.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
}

fn write_library(data: &Path, list: &[LibraryEntry]) -> Result<(), SkinError> {
    let mut json = serde_json::to_string_pretty(list).map_err(io_err)?;
    json.push('\n');
    write_atomic(&dir(data).join("library.json"), json.as_bytes()).map_err(SkinError::Io)
}

fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).collect();
    let n: String = n.trim().chars().take(32).collect();
    if n.is_empty() {
        "Skin".into()
    } else {
        n
    }
}

pub fn read_library_skin(data: &Path, id: &str) -> Result<(LibraryEntry, Vec<u8>), SkinError> {
    let entry = library(data).into_iter().find(|e| e.id == id).ok_or(SkinError::NotFound)?;
    let bytes = std::fs::read(entry_file(data, &entry)).map_err(io_err)?;
    Ok((entry, bytes))
}

pub fn add_to_library(data: &Path, png: &[u8], name: &str, variant: &str) -> Result<LibraryEntry, SkinError> {
    validate(png)?;
    let mut list = library(data);
    let hash = hex_of(Algo::Sha1, png);
    if let Some(e) = list.iter().find(|e| e.hash == hash) {
        return Ok(e.clone());
    }
    if list.len() >= MAX_LIBRARY {
        return Err(SkinError::LibraryFull);
    }
    let mut raw = [0u8; 6];
    SystemRandom::new().fill(&mut raw).map_err(|_| io_err("sem aleatoriedade"))?;
    let id: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let entry = LibraryEntry {
        file: format!("{id}.png"),
        id,
        name: clean_name(name),
        variant: variant_of(variant).into(),
        hash,
        added_at: crate::config::profiles::now_iso(),
    };
    write_atomic(&entry_file(data, &entry), png).map_err(SkinError::Io)?;
    list.push(entry.clone());
    write_library(data, &list)?;
    Ok(entry)
}

pub fn update_library_entry(data: &Path, id: &str, name: Option<&str>, variant: Option<&str>) -> Result<LibraryEntry, SkinError> {
    let mut list = library(data);
    let e = list.iter_mut().find(|e| e.id == id).ok_or(SkinError::NotFound)?;
    if let Some(n) = name {
        e.name = clean_name(n);
    }
    if let Some(v) = variant {
        e.variant = variant_of(v).into();
    }
    let e = e.clone();
    write_library(data, &list)?;
    Ok(e)
}

pub fn remove_from_library(data: &Path, id: &str) -> Result<(), SkinError> {
    let mut list = library(data);
    let Some(i) = list.iter().position(|e| e.id == id) else { return Ok(()) };
    let e = list.remove(i);
    write_library(data, &list)?;
    let _ = std::fs::remove_file(entry_file(data, &e));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve_fn, serve_routes, Reply, Route};
    use serde_json::json;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b
    }

    fn client() -> Client {
        Client::new()
    }

    #[test]
    fn validate_follows_the_5x() {
        assert_eq!(validate(&png(64, 64)), Ok(()));
        assert_eq!(validate(&png(64, 32)), Ok(()));
        let e = validate(&png(64, 63)).unwrap_err();
        assert_eq!(e, SkinError::BadSize(64, 63));
        assert_eq!(e.to_string(), "A skin precisa ter 64×64 pixels (este arquivo tem 64×63).");
        assert_eq!(e.code(), "BAD_SIZE");
        assert_eq!(validate(b"GIF89a0123456789012345678901234"), Err(SkinError::NotPng));
        let mut big = png(64, 64);
        big.resize(256 * 1024 + 1, 0);
        assert_eq!(validate(&big), Err(SkinError::TooLarge));
        assert_eq!(variant_of("SLIM"), "slim");
        assert_eq!(variant_of("x"), "classic");
    }

    /// Skin 64×64 opaca, com as colunas 54–55 do braço no alfa pedido.
    fn skin(color: png::ColorType, arm_alpha: u8) -> Vec<u8> {
        let arm = |i: usize| (54..56).contains(&(i % 64)) && (20..32).contains(&(i / 64));
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, 64, 64);
        e.set_color(color);
        let data: Vec<u8> = match color {
            png::ColorType::Rgba => (0..64 * 64).flat_map(|i| [9, 9, 9, if arm(i) { arm_alpha } else { 255 }]).collect(),
            png::ColorType::Indexed => {
                e.set_palette(vec![9, 9, 9, 0, 0, 0]);
                e.set_trns(vec![255, arm_alpha]);
                (0..64 * 64).map(|i| arm(i) as u8).collect()
            }
            _ => vec![0; 64 * 64 * 3],
        };
        e.write_header().unwrap().write_image_data(&data).unwrap();
        out
    }

    #[test]
    fn detects_the_arm_model_from_the_file() {
        use png::ColorType::{Indexed, Rgb, Rgba};
        for color in [Rgba, Indexed] {
            assert_eq!(detect_variant(&skin(color, 0)), "slim", "{color:?}");
            assert_eq!(detect_variant(&skin(color, 255)), "classic", "{color:?}");
        }
        assert_eq!(detect_variant(&skin(Rgb, 0)), "classic");
        // Só o cabeçalho, cortado no meio, 64×32 e outro formato: clássico, sem quebrar.
        assert_eq!(detect_variant(&png(64, 64)), "classic");
        assert_eq!(detect_variant(&skin(Rgba, 0)[..80]), "classic");
        assert_eq!(detect_variant(&png(64, 32)), "classic");
        assert_eq!(detect_variant(b"nope"), "classic");
    }

    #[test]
    fn profile_textures_are_shown_over_https() {
        let p = summarize(&json!({
            "skins":[{"state":"ACTIVE","url":"http://textures.minecraft.net/texture/ab","variant":"CLASSIC"}],
            "capes":[{"id":"c","alias":"A","url":"http://textures.minecraft.net/texture/cd","state":"ACTIVE"}]
        }));
        assert_eq!(p.skin.unwrap().url, "https://textures.minecraft.net/texture/ab");
        assert_eq!(p.capes[0].url, "https://textures.minecraft.net/texture/cd");
    }

    #[tokio::test]
    async fn profile_calls_follow_the_5x() {
        let body = json!({"skins":[{"state":"INACTIVE","url":"x","variant":"CLASSIC"},{"state":"ACTIVE","url":"u","variant":"SLIM"}],"capes":[{"id":"c","alias":"A","url":"cu","state":"ACTIVE"}]});
        let srv = serve_fn(move |req| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/minecraft/profile") if req.headers.get("authorization").map(String::as_str) == Some("Bearer T") => Reply::json(200, &body),
            ("GET", "/minecraft/profile") => Reply::json(401, &json!({})),
            ("GET", "/e429/minecraft/profile") => Reply::json(429, &json!({})),
            ("GET", "/e500/minecraft/profile") => Reply::json(500, &json!({})),
            _ => Reply::bytes(200, Vec::new()),
        });
        let c = client();
        let p = Api::at(&srv.base).profile(&c, "T").await.unwrap();
        assert_eq!(p.skin, Some(ActiveSkin { url: "u".into(), variant: "slim".into() }));
        assert_eq!(p.capes, vec![Cape { id: "c".into(), alias: "A".into(), url: "cu".into(), active: true }]);
        assert_eq!(Api::at(&srv.base).profile(&c, "outro").await, Err(SkinError::Unauthorized));
        assert_eq!(Api::at(&format!("{}/e429", srv.base)).profile(&c, "T").await, Err(SkinError::RateLimited));
        assert_eq!(Api::at(&format!("{}/e500", srv.base)).profile(&c, "T").await, Err(SkinError::Http(500)));
        assert_eq!(Api::at(&dead_base()).profile(&c, "T").await, Err(SkinError::Network));

        let api = Api::at(&srv.base);
        let empty = api.set_cape(&c, "T", None).await.unwrap();
        assert_eq!(empty, Profile { skin: None, capes: vec![] });
        api.set_cape(&c, "T", Some("c")).await.unwrap();
        api.reset(&c, "T").await.unwrap();
        api.upload(&c, "T", &png(64, 64), "SLIM").await.unwrap();
        assert_eq!(api.upload(&c, "T", b"nope", "slim").await, Err(SkinError::NotPng));

        let reqs: Vec<_> = srv.requests().into_iter().skip(4).collect();
        assert_eq!((reqs[0].method.as_str(), reqs[0].path.as_str()), ("DELETE", "/minecraft/profile/capes/active"));
        assert_eq!((reqs[1].method.as_str(), reqs[1].path.as_str()), ("PUT", "/minecraft/profile/capes/active"));
        assert_eq!(reqs[1].body, r#"{"capeId":"c"}"#);
        assert_eq!(reqs[1].headers["content-type"], "application/json");
        assert_eq!((reqs[2].method.as_str(), reqs[2].path.as_str()), ("DELETE", "/minecraft/profile/skins/active"));
        assert_eq!((reqs[3].method.as_str(), reqs[3].path.as_str()), ("POST", "/minecraft/profile/skins"));
        assert_eq!(reqs[3].headers["authorization"], "Bearer T");
        assert!(reqs[3].headers["content-type"].starts_with("multipart/form-data"));
        let b = &reqs[3].body;
        assert!(b.contains("name=\"variant\"\r\n\r\nslim"));
        assert!(b.contains("name=\"file\"; filename=\"skin.png\""));
        assert!(b.contains("Content-Type: image/png"));
        assert_eq!(reqs.len(), 4);
    }

    #[tokio::test]
    async fn texture_only_from_minecraft_net() {
        let c = client();
        assert_eq!(download_texture(&c, "ftp://textures.minecraft.net/a").await, Err(SkinError::BadUrl));
        assert_eq!(download_texture(&c, "https://outro.net/a").await, Err(SkinError::BadUrl));
        let srv = serve_routes(vec![Route::bytes("/ok", 200, png(64, 64)), Route::new("/txt", 200, "texto"), Route::new("/e", 503, "")]);
        let any = |_: &str| true;
        assert_eq!(download_texture_with(&c, &format!("{}/ok", srv.base), &any).await, Ok(png(64, 64)));
        assert_eq!(download_texture_with(&c, &format!("{}/txt", srv.base), &any).await, Err(SkinError::NotPng));
        let e = download_texture_with(&c, &format!("{}/e", srv.base), &any).await.unwrap_err();
        assert_eq!(e.to_string(), "Não foi possível baixar a skin (503).");
        assert_eq!(download_texture_with(&c, &dead_base(), &any).await.unwrap_err().to_string(), "Sem conexão para baixar a skin.");
        assert_eq!(download_texture_with(&c, &format!("{}/ok", srv.base), &|_| false).await, Err(SkinError::BadUrl));
        assert_eq!(srv.requests().len(), 3);
    }

    #[test]
    fn library_dedupes_limits_and_stays_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let a = add_to_library(&data, &png(64, 64), "\u{1}  ", "SLIM").unwrap();
        assert_eq!((a.name.as_str(), a.variant.as_str(), a.id.len()), ("Skin", "slim", 12));
        assert_eq!(a.hash, hex_of(Algo::Sha1, &png(64, 64)));
        assert_eq!(add_to_library(&data, &png(64, 64), "outra", "classic").unwrap(), a);
        assert_eq!(library(&data).len(), 1);
        let (e, bytes) = read_library_skin(&data, &a.id).unwrap();
        assert_eq!((e, bytes), (a.clone(), png(64, 64)));
        assert_eq!(read_library_skin(&data, "zzz").unwrap_err(), SkinError::NotFound);

        let mut p = png(64, 32);
        p.push(1);
        let long = add_to_library(&data, &p, &"x".repeat(40), "x").unwrap();
        assert_eq!((long.name.len(), long.variant.as_str()), (32, "classic"));
        let up = update_library_entry(&data, &long.id, Some("Novo"), Some("Slim")).unwrap();
        assert_eq!((up.name.as_str(), up.variant.as_str()), ("Novo", "slim"));
        assert_eq!(library(&data)[1], up);
        remove_from_library(&data, &long.id).unwrap();
        assert!(!data.join("skins").join(&long.file).exists());
        assert_eq!(library(&data).len(), 1);

        for i in 0..59u8 {
            let mut p = png(64, 64);
            p.extend_from_slice(&[i, 9]);
            add_to_library(&data, &p, "s", "classic").unwrap();
        }
        assert_eq!(library(&data).len(), 60);
        let mut p = png(64, 64);
        p.push(77);
        let e = add_to_library(&data, &p, "s", "classic").unwrap_err();
        assert_eq!(e.to_string(), "A biblioteca aceita até 60 skins.");

        // `file` com caminho para fora vira só o nome do arquivo, dentro de skins/.
        let data = tmp.path().join("d2");
        std::fs::create_dir_all(data.join("skins")).unwrap();
        std::fs::write(tmp.path().join("fora.png"), png(64, 64)).unwrap();
        std::fs::write(
            data.join("skins/library.json"),
            r#"[{"id":"a","name":"n","variant":"classic","file":"../../fora.png","hash":"h","addedAt":"t"},{"id":3,"file":"x"},{"name":"sem id","file":"y"},{"id":"b"},null]"#,
        )
        .unwrap();
        assert_eq!(library(&data).len(), 1);
        assert!(matches!(read_library_skin(&data, "a"), Err(SkinError::Io(_))));
        remove_from_library(&data, "a").unwrap();
        assert!(tmp.path().join("fora.png").exists());
        assert!(library(&data).is_empty());

        std::fs::write(data.join("skins/library.json"), "{quebrado").unwrap();
        assert!(library(&data).is_empty());
        std::fs::write(data.join("skins/library.json"), r#"{"id":"a","file":"b"}"#).unwrap();
        assert!(library(&data).is_empty());
    }
}
