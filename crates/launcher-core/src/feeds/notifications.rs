//! Notificações do site (notifications.js): lê o notifications.json do launcher-cdn, valida item a item e decide o
//! que mostrar. Contrato: oblyvium-website docs/superpowers/specs/2026-10-18-notificacoes-launcher-design.md

use super::text::{has_unsafe_chars, http_date_ms, iso_ms, text};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Instant;
use url::Url;

pub const FEED_URL: &str = "https://launcher.oblyvium.com.br/notifications.json";
const TYPES: [&str; 6] = ["event", "announcement", "maintenance", "launcher-update", "modpack-update", "other"];
/// Ficam na tela até o jogador fechar ou agir.
const STICKY_TYPES: [&str; 3] = ["maintenance", "launcher-update", "modpack-update"];
const MAX_ITEMS: usize = 50;
/// O site nunca serve um feed perto disso; maior é tratado como quebrado ou hostil.
const MAX_BODY_BYTES: usize = 256 * 1024;

/// Nome da imagem de destaque depois de tirar a pasta do CDN.
static IMAGE_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+\.(png|jpe?g|webp)$").unwrap());

/// Imagens de destaque só da pasta `notifications/` ao lado do feed (IMAGE_PREFIX).
pub fn image_prefix(feed_url: &str) -> String {
    Url::parse(feed_url).and_then(|u| u.join("notifications/")).map(|u| u.to_string()).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub url: String,
    pub label: String,
}

/// Serializa no formato `FeedItem` da interface: alvo e fim ficam de fora.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub body: String,
    pub link: Option<Link>,
    #[serde(skip)]
    pub target: String,
    pub highlight: bool,
    pub image: Option<String>,
    pub sticky: bool,
    pub starts_at_ms: i64,
    #[serde(skip)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct Feed {
    pub generated_at_ms: i64,
    pub items: Vec<Item>,
    /// Inválidos, ids repetidos (o primeiro fica) e os que passam de MAX_ITEMS.
    pub dropped: usize,
}

/// Valida um item; qualquer coisa inesperada descarta o item.
pub fn parse_item(raw: &Value, image_prefix: &str) -> Option<Item> {
    if !raw.is_object() {
        return None;
    }
    let id = text(&raw["id"], 1, 64)?;
    let kind = raw["type"].as_str().filter(|t| TYPES.contains(t))?;
    let title = text(&raw["title"], 1, 80).filter(|t| !has_unsafe_chars(t, false))?;
    let target = text(&raw["target"], 1, 64)?;
    let body = if raw["body"].is_null() { "" } else { text(&raw["body"], 0, 400)? };
    if has_unsafe_chars(body, true) {
        return None;
    }
    let starts_at_ms = raw["startsAt"].as_str().and_then(iso_ms)?;
    let expires_at_ms = raw["expiresAt"].as_str().and_then(iso_ms)?;
    if expires_at_ms <= starts_at_ms {
        return None;
    }

    let link = if raw["link"].is_null() {
        None
    } else {
        let url = text(&raw["link"]["url"], 1, 2048).and_then(|u| Url::parse(u).ok())?;
        if url.scheme() != "https" || !url.username().is_empty() || !url.password().unwrap_or("").is_empty() {
            return None;
        }
        let label = text(&raw["link"]["label"], 1, 24).filter(|l| !has_unsafe_chars(l, false))?;
        Some(Link { url: url.to_string(), label: label.to_string() })
    };

    let highlight = raw["highlight"].as_bool() == Some(true);
    let image = if raw["image"].is_null() {
        None
    } else {
        // Compara o endereço normalizado: "notifications/../x" não escapa da pasta.
        let href = raw["image"].as_str().and_then(|s| Url::parse(s).ok()).filter(|_| highlight)?.to_string();
        if !IMAGE_NAME.is_match(href.strip_prefix(image_prefix)?) {
            return None;
        }
        Some(href)
    };

    Some(Item {
        id: id.to_string(),
        kind: kind.to_string(),
        title: title.to_string(),
        body: body.to_string(),
        link,
        target: target.to_string(),
        highlight,
        image,
        sticky: STICKY_TYPES.contains(&kind),
        starts_at_ms,
        expires_at_ms,
    })
}

/// Erro quando o arquivo não é um feed versão 1.
pub fn parse_feed(data: &Value, image_prefix: &str) -> Result<Feed, String> {
    let generated = data["generatedAt"].as_str().and_then(iso_ms);
    let version_ok = data["version"].as_f64() == Some(1.0);
    let (Some(generated_at_ms), Some(list), true) = (generated, data["notifications"].as_array(), version_ok) else {
        return Err("Invalid notifications feed".into());
    };
    let mut dropped = 0;
    let mut ids = HashSet::new();
    let mut items = Vec::new();
    for raw in list {
        match parse_item(raw, image_prefix) {
            Some(item) if ids.insert(item.id.clone()) => items.push(item),
            _ => dropped += 1,
        }
    }
    dropped += items.len().saturating_sub(MAX_ITEMS);
    items.truncate(MAX_ITEMS);
    Ok(Feed { generated_at_ms, items, dropped })
}

/// O "agora" do relógio do site: o `Date` da resposta mais o tempo passado num relógio monotônico, para um relógio
/// errado no PC não esconder nem ressuscitar notificação. O generatedAt pode ter dias e nunca vale como agora.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub server_now_ms: i64,
    pub fetched_at: Instant,
}

pub fn feed_clock(clock: &Clock, now: Instant) -> i64 {
    clock.server_now_ms + now.saturating_duration_since(clock.fetched_at).as_millis() as i64
}

/// O que mostrar agora, do início mais antigo para o mais novo.
pub fn pending_items(feed: &Feed, server_id: Option<&str>, seen: &HashSet<String>, feed_now_ms: i64) -> Vec<Item> {
    let mut items: Vec<Item> = feed
        .items
        .iter()
        .filter(|i| i.target == "all" || Some(i.target.as_str()) == server_id)
        .filter(|i| i.starts_at_ms <= feed_now_ms && feed_now_ms < i.expires_at_ms)
        .filter(|i| !seen.contains(&i.id))
        .cloned()
        .collect();
    items.sort_by_key(|i| i.starts_at_ms);
    items
}

/// Só os vistos que ainda estão no feed, para a lista não crescer para sempre.
pub fn prune_seen(seen: &[String], feed: &Feed) -> Vec<String> {
    let ids: HashSet<&str> = feed.items.iter().map(|i| i.id.as_str()).collect();
    seen.iter().filter(|id| ids.contains(id.as_str())).cloned().collect()
}

#[derive(Debug)]
pub enum Fetched {
    /// 304: o feed guardado continua valendo; o relógio vem se a resposta tiver `Date`.
    Unchanged { clock: Option<Clock> },
    Changed { feed: Feed, etag: Option<String>, clock: Clock },
}

pub async fn fetch_feed(client: &reqwest::Client, url: &str, etag: Option<&str>) -> Result<Fetched, String> {
    let mut req = client.get(url);
    if let Some(etag) = etag.filter(|e| !e.is_empty()) {
        req = req.header("if-none-match", etag);
    }
    let res = req.send().await.map_err(|e| e.to_string())?;
    let fetched_at = Instant::now();
    let header = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let date_ms = header("date").as_deref().and_then(http_date_ms);
    let etag = header("etag");
    match res.status().as_u16() {
        304 => return Ok(Fetched::Unchanged { clock: date_ms.map(|server_now_ms| Clock { server_now_ms, fetched_at }) }),
        200 => {}
        status => return Err(format!("HTTP {status}")),
    }
    // shortcut: lê o corpo inteiro antes de medir; o servidor é o nosso CDN. Ler em partes se isso mudar.
    let body = res.bytes().await.map_err(|e| e.to_string())?;
    if body.len() > MAX_BODY_BYTES {
        return Err("Notifications feed is too large".into());
    }
    let data: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let feed = parse_feed(&data, &image_prefix(url))?;
    let server_now_ms = date_ms.unwrap_or(feed.generated_at_ms);
    Ok(Fetched::Changed { feed, etag, clock: Clock { server_now_ms, fetched_at } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::text::iso_from_ms;
    use crate::testserver::{serve_routes, Route};
    use serde_json::{json, Value};

    const BASE: &str = "https://launcher.oblyvium.com.br/";
    const GEN: &str = "2026-10-20T12:00:00.000Z";
    const GEN_MS: i64 = 1_792_497_600_000;
    const HOUR: i64 = 3_600_000;

    fn prefix() -> String {
        format!("{BASE}notifications/")
    }
    fn at(h: i64) -> String {
        iso_from_ms(GEN_MS + h * HOUR)
    }
    fn item() -> Value {
        json!({"id": "n1", "type": "event", "title": "Torneio", "body": "Hoje às 20h.", "link": null, "target": "all",
               "highlight": false, "image": null, "startsAt": at(-1), "expiresAt": at(5)})
    }
    fn with(over: Value) -> Value {
        let mut v = item();
        for (k, x) in over.as_object().unwrap() {
            v[k.as_str()] = x.clone();
        }
        v
    }
    fn feed_of(items: Vec<Value>) -> Value {
        json!({"version": 1, "generatedAt": GEN, "notifications": items})
    }
    fn parse(v: Value) -> Option<Item> {
        parse_item(&v, &prefix())
    }
    fn ids(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.id.as_str()).collect()
    }
    fn link(url: &str, label: &str) -> Value {
        json!({"url": url, "label": label})
    }

    #[test]
    fn parse_item_accepts_valid_and_normalizes() {
        let i = parse(with(json!({"link": link("https://oblyvium.com.br/evento", "Ver")}))).unwrap();
        assert_eq!(i.link, Some(Link { url: "https://oblyvium.com.br/evento".into(), label: "Ver".into() }));
        assert!(!i.sticky);
        assert_eq!((i.starts_at_ms, i.expires_at_ms), (GEN_MS - HOUR, GEN_MS + 5 * HOUR));
        assert!(parse(with(json!({"type": "modpack-update"}))).unwrap().sticky);
    }

    #[test]
    fn accepts_exact_limits() {
        let over = json!({"title": "a".repeat(80), "body": "b".repeat(400), "link": link("https://oblyvium.com.br/x", &"c".repeat(24))});
        assert!(parse(with(over)).is_some());
    }

    #[test]
    fn newline_only_in_body() {
        assert_eq!(parse(with(json!({"body": "Linha 1\nLinha 2"}))).unwrap().body, "Linha 1\nLinha 2");
        assert!(parse(with(json!({"title": "a\nb"}))).is_none());
        assert!(parse(with(json!({"link": link("https://oblyvium.com.br/x", "a\nb")}))).is_none());
    }

    #[test]
    fn drops_bad_type_text_link_image_and_dates() {
        let img = format!("{BASE}notifications/abc.png");
        let bad = [
            json!({"type": "spam"}),
            json!({"title": ""}),
            json!({"title": "a".repeat(81)}),
            json!({"body": "b".repeat(401)}),
            json!({"link": link("http://x.com/a", "Ver")}),
            json!({"link": link("javascript:alert(1)", "Ver")}),
            json!({"link": "https://x.com/a"}),
            json!({"highlight": true, "image": "https://evil.example/x.png"}),
            json!({"highlight": true, "image": format!("{BASE}notifications/../distribution.json")}),
            json!({"image": img}),
            json!({"highlight": "true", "image": img}),
            json!({"expiresAt": at(-2)}),
            json!({"expiresAt": at(-1)}),
            json!({"startsAt": "ontem"}),
        ];
        for b in bad {
            assert!(parse(with(b.clone())).is_none(), "{b}");
        }
        assert!(parse(Value::Null).is_none());
    }

    #[test]
    fn drops_control_and_bidi_chars() {
        for t in ["a\tb", "a\u{200B}b", "a\u{200E}b", "a\u{202E}b"] {
            assert!(parse(with(json!({"title": t}))).is_none(), "{t:?}");
        }
        assert!(parse(with(json!({"body": "a\u{7}b"}))).is_none());
        assert!(parse(with(json!({"link": link("https://oblyvium.com.br/x", "a\u{200B}b")}))).is_none());
    }

    #[test]
    fn accepts_zwj_and_zwnj() {
        assert!(parse(with(json!({"title": "\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}"}))).is_some());
        assert!(parse(with(json!({"body": "\u{1F468}\u{200D}\u{1F4BB}"}))).is_some());
        assert!(parse(with(json!({"link": link("https://oblyvium.com.br/x", "\u{2764}\u{FE0F}\u{200D}\u{1F525}")}))).is_some());
        assert!(parse(with(json!({"title": "a\u{200C}b"}))).is_some());
    }

    #[test]
    fn drops_link_with_user_or_password() {
        assert!(parse(with(json!({"link": link("https://user@oblyvium.com.br/x", "Ver")}))).is_none());
        assert!(parse(with(json!({"link": link("https://user:pass@oblyvium.com.br/x", "Ver")}))).is_none());
    }

    #[test]
    fn cdn_image_only_with_highlight() {
        let img = format!("{BASE}notifications/abc.png");
        assert_eq!(parse(with(json!({"highlight": true, "image": img}))).unwrap().image, Some(img));
    }

    #[test]
    fn drops_highlight_image_outside_the_name_format() {
        for name in ["abc.gif", "abc.png?x=1", "sub/abc.png"] {
            assert!(parse(with(json!({"highlight": true, "image": format!("{BASE}notifications/{name}")}))).is_none(), "{name}");
        }
    }

    #[test]
    fn parse_feed_rejects_bad_files_and_counts_dropped() {
        assert!(parse_feed(&json!({"version": 2, "generatedAt": GEN, "notifications": []}), &prefix()).is_err());
        assert!(parse_feed(&json!({"version": 1, "notifications": []}), &prefix()).is_err());
        assert!(parse_feed(&Value::Null, &prefix()).is_err());
        let f = parse_feed(&feed_of(vec![item(), with(json!({"id": "n2", "type": "spam"}))]), &prefix()).unwrap();
        assert_eq!(f.generated_at_ms, GEN_MS);
        assert_eq!(ids(&f.items), ["n1"]);
        assert_eq!(f.dropped, 1);
    }

    #[test]
    fn drops_duplicate_ids() {
        let f = parse_feed(&feed_of(vec![with(json!({"id": "dup", "title": "Primeiro"})), with(json!({"id": "dup", "title": "Segundo"}))]), &prefix()).unwrap();
        assert_eq!(f.items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Primeiro"]);
        assert_eq!(f.dropped, 1);
    }

    #[test]
    fn validates_everything_before_cutting_at_max_items() {
        let mut list: Vec<Value> = (0..60).map(|i| with(json!({"id": format!("i{i}")}))).collect();
        list.push(json!({"bad": true}));
        let f = parse_feed(&feed_of(list), &prefix()).unwrap();
        assert_eq!((f.items.len(), f.dropped), (50, 11));
    }

    #[test]
    fn feed_clock_walks_from_the_server_clock() {
        let fetched_at = Instant::now();
        let clock = Clock { server_now_ms: GEN_MS, fetched_at };
        assert_eq!(feed_clock(&clock, fetched_at + std::time::Duration::from_secs(60)), GEN_MS + 60_000);
    }

    fn pending_fixture() -> Feed {
        let list = vec![
            with(json!({"id": "b"})),
            with(json!({"id": "a", "startsAt": at(-2)})),
            with(json!({"id": "outro-servidor", "target": "rpg"})),
            with(json!({"id": "meu-servidor", "target": "valley"})),
            with(json!({"id": "agendada", "startsAt": at(1), "expiresAt": at(3)})),
            with(json!({"id": "vista"})),
        ];
        parse_feed(&feed_of(list), &prefix()).unwrap()
    }

    #[test]
    fn pending_items_filters_server_window_and_seen() {
        let f = pending_fixture();
        let seen = HashSet::from(["vista".to_string()]);
        assert_eq!(ids(&pending_items(&f, Some("valley"), &seen, GEN_MS)), ["a", "b", "meu-servidor"]);
        assert_eq!(ids(&pending_items(&f, Some("valley"), &HashSet::new(), GEN_MS + 2 * HOUR)), ["a", "b", "meu-servidor", "vista", "agendada"]);
    }

    #[test]
    fn pending_items_without_server_only_all() {
        let f = parse_feed(&feed_of(vec![with(json!({"id": "geral"})), with(json!({"id": "servidor", "target": "valley"}))]), &prefix()).unwrap();
        assert_eq!(ids(&pending_items(&f, None, &HashSet::new(), GEN_MS)), ["geral"]);
    }

    #[test]
    fn pending_items_excludes_at_expires() {
        let f = parse_feed(&feed_of(vec![item()]), &prefix()).unwrap();
        assert!(pending_items(&f, None, &HashSet::new(), GEN_MS + 5 * HOUR).is_empty());
    }

    #[test]
    fn prune_seen_keeps_only_ids_in_the_feed() {
        let f = parse_feed(&feed_of(vec![with(json!({"id": "fica"}))]), &prefix()).unwrap();
        assert_eq!(prune_seen(&["fica".into(), "saiu".into()], &f), ["fica"]);
    }

    fn client() -> reqwest::Client {
        crate::feeds::client("test").unwrap()
    }

    #[tokio::test]
    async fn fetch_feed_reads_returns_etag_and_clock_and_uses_304() {
        let body = feed_of(vec![item()]).to_string();
        let s = serve_routes(vec![
            Route::new("/notifications.json", 200, &body).header("ETag", "\"v1\""),
            Route::new("/same.json", 304, "").header("ETag", "\"v1\""),
        ]);
        let Fetched::Changed { feed, etag, clock } = fetch_feed(&client(), &format!("{}/notifications.json", s.base), None).await.unwrap() else {
            panic!("esperava Changed")
        };
        assert_eq!(ids(&feed.items), ["n1"]);
        assert_eq!(etag.as_deref(), Some("\"v1\""));
        // Sem cabeçalho Date, o relógio parte do generatedAt.
        assert_eq!(clock.server_now_ms, GEN_MS);
        let again = fetch_feed(&client(), &format!("{}/same.json", s.base), etag.as_deref()).await.unwrap();
        assert!(matches!(again, Fetched::Unchanged { .. }));
        assert_eq!(s.requests()[1].headers["if-none-match"], "\"v1\"");
        assert!(!s.requests()[0].headers.contains_key("if-none-match"));
    }

    #[tokio::test]
    async fn uses_the_server_date_not_generated_at() {
        let date_ms = GEN_MS + 240 * HOUR;
        let late = with(json!({"id": "agendada-tardia", "startsAt": iso_from_ms(date_ms - HOUR), "expiresAt": iso_from_ms(date_ms + HOUR)}));
        let s = serve_routes(vec![Route::new("/n.json", 200, &feed_of(vec![late]).to_string()).header("Date", "Fri, 30 Oct 2026 12:00:00 GMT")]);
        let Fetched::Changed { feed, clock, .. } = fetch_feed(&client(), &format!("{}/n.json", s.base), None).await.unwrap() else {
            panic!("esperava Changed")
        };
        assert_eq!(clock.server_now_ms, date_ms);
        assert_eq!(ids(&pending_items(&feed, None, &HashSet::new(), feed_clock(&clock, clock.fetched_at))), ["agendada-tardia"]);
    }

    #[tokio::test]
    async fn not_modified_brings_a_fresh_clock_or_none() {
        let s = serve_routes(vec![
            Route::new("/com-data.json", 304, "").header("Date", "Fri, 30 Oct 2026 12:00:00 GMT"),
            Route::new("/sem-data.json", 304, ""),
        ]);
        let r = fetch_feed(&client(), &format!("{}/com-data.json", s.base), Some("\"v1\"")).await.unwrap();
        assert!(matches!(r, Fetched::Unchanged { clock: Some(c) } if c.server_now_ms == GEN_MS + 240 * HOUR));
        let r = fetch_feed(&client(), &format!("{}/sem-data.json", s.base), Some("\"v1\"")).await.unwrap();
        assert!(matches!(r, Fetched::Unchanged { clock: None }));
    }

    #[tokio::test]
    async fn refuses_body_over_256_kib_before_parsing() {
        let big = format!("[{}\"x\"]", "\"x\",".repeat(130_000));
        let s = serve_routes(vec![Route::new("/n.json", 200, &big)]);
        let e = fetch_feed(&client(), &format!("{}/n.json", s.base), None).await.err().unwrap();
        assert!(e.to_lowercase().contains("too large"), "{e}");
    }

    #[tokio::test]
    async fn fails_on_http_error_or_broken_json() {
        let s = serve_routes(vec![Route::new("/erro.json", 500, "erro"), Route::new("/quebrado.json", 200, "{ quebrado")]);
        assert_eq!(fetch_feed(&client(), &format!("{}/erro.json", s.base), None).await.err().unwrap(), "HTTP 500");
        assert!(fetch_feed(&client(), &format!("{}/quebrado.json", s.base), None).await.is_err());
    }
}
