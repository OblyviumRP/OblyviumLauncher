//! Notas da versão do launcher (changelog.js): o changelog.json do launcher-cdn. Notas são texto puro; linhas que
//! começam com "- " viram itens de lista. Contrato: oblyvium-website docs/superpowers/specs/2026-10-21-changelog-launcher-design.md

use super::text::{has_unsafe_chars, is_iso_utc, js_len, text};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const CHANGELOG_URL: &str = "https://launcher.oblyvium.com.br/changelog.json";
const MAX_RELEASES: usize = 100;
/// O site nunca serve um changelog perto disso; maior é tratado como quebrado ou hostil.
const MAX_BODY_BYTES: usize = 512 * 1024;
/// Uma leitura serve todas as telas por um tempo; as notas quase não mudam.
const CACHE_FOR: Duration = Duration::from_secs(5 * 60);

static SEMVER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5}(-[0-9A-Za-z.-]{1,32})?$").unwrap());
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[-*•]\s+(.*)$").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub title: String,
    pub notes: String,
    pub published_at: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changelog {
    pub releases: Vec<Release>,
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    P { text: String },
    Ul { items: Vec<String> },
}

pub fn parse_release(raw: &Value) -> Option<Release> {
    if !raw.is_object() {
        return None;
    }
    let version = raw["version"].as_str().filter(|v| SEMVER.is_match(v))?;
    let title = if raw["title"].is_null() { "" } else { text(&raw["title"], 0, 80)? };
    if has_unsafe_chars(title, false) {
        return None;
    }
    let notes = raw["notes"].as_str()?.replace("\r\n", "\n").replace('\r', "\n");
    let notes = notes.trim();
    if !(1..=4000).contains(&js_len(notes)) || has_unsafe_chars(notes, true) {
        return None;
    }
    // Só o formato, como a 5.x (sem conferir se a data existe).
    let published_at = raw["publishedAt"].as_str().filter(|p| is_iso_utc(p))?;
    Some(Release { version: version.into(), title: title.into(), notes: notes.into(), published_at: published_at.into() })
}

/// Versões inválidas e repetidas saem uma a uma; um arquivo quebrado inteiro dá erro.
pub fn parse_changelog(raw: &Value) -> Result<Changelog, String> {
    let (true, Some(list)) = (raw["version"].as_f64() == Some(1.0), raw["releases"].as_array()) else {
        return Err("Unknown changelog format".into());
    };
    let mut dropped = list.len().saturating_sub(MAX_RELEASES);
    let mut versions = HashSet::new();
    let mut releases = Vec::new();
    for entry in list.iter().take(MAX_RELEASES) {
        match parse_release(entry) {
            Some(r) if versions.insert(r.version.clone()) => releases.push(r),
            _ => dropped += 1,
        }
    }
    Ok(Changelog { releases, dropped })
}

/// A versão ("2.3.0" ou "v2.3.0"), ou nada.
pub fn find_release<'a>(log: &'a Changelog, wanted: &str) -> Option<&'a Release> {
    let v = wanted.strip_prefix('v').unwrap_or(wanted);
    log.releases.iter().find(|r| r.version == v)
}

/// Notas em blocos: linhas de lista seguidas viram uma lista, as outras viram parágrafos.
pub fn note_blocks(notes: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for line in notes.split('\n') {
        let text = line.trim();
        if let Some(c) = LIST_ITEM.captures(line) {
            let item = c[1].trim().to_string();
            match blocks.last_mut() {
                Some(Block::Ul { items }) => items.push(item),
                _ => blocks.push(Block::Ul { items: vec![item] }),
            }
        } else if !text.is_empty() {
            blocks.push(Block::P { text: text.into() });
        }
    }
    blocks
}

async fn read(client: &reqwest::Client, url: &str) -> Result<Changelog, String> {
    let res = client.get(url).send().await.map_err(|e| e.to_string())?;
    match res.status().as_u16() {
        // Nada publicado ainda: sem notas para versão nenhuma, o que não é erro.
        404 => return Ok(Changelog::default()),
        200 => {}
        status => return Err(format!("HTTP {status}")),
    }
    let body = res.bytes().await.map_err(|e| e.to_string())?;
    if body.len() > MAX_BODY_BYTES {
        return Err("Changelog is too large".into());
    }
    parse_changelog(&serde_json::from_slice(&body).map_err(|e| e.to_string())?)
}

/// Uma leitura serve todo mundo por 5 min; quem chega durante a leitura espera por ela. Falha não fica guardada.
pub struct Cache {
    slot: tokio::sync::Mutex<Option<(Instant, Changelog)>>,
}

impl Cache {
    pub fn new() -> Self {
        Cache { slot: tokio::sync::Mutex::new(None) }
    }

    pub async fn get(&self, client: &reqwest::Client, url: &str) -> Result<Changelog, String> {
        let mut slot = self.slot.lock().await;
        if let Some((at, log)) = slot.as_ref() {
            if at.elapsed() < CACHE_FOR {
                return Ok(log.clone());
            }
        }
        let log = read(client, url).await?;
        *slot = Some((Instant::now(), log.clone()));
        Ok(log)
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::serve;
    use serde_json::{json, Value};

    fn release() -> Value {
        json!({"version": "2.3.0", "title": "Notificações", "notes": "- Uma\n- Duas", "publishedAt": "2026-10-21T12:00:00.000Z"})
    }
    fn with(over: Value) -> Value {
        let mut v = release();
        for (k, x) in over.as_object().unwrap() {
            v[k.as_str()] = x.clone();
        }
        v
    }
    fn changelog_of(releases: Vec<Value>) -> Value {
        json!({"version": 1, "generatedAt": "2026-10-21T12:00:00.000Z", "releases": releases})
    }

    #[test]
    fn parse_release_accepts_and_normalizes_newlines() {
        assert_eq!(
            parse_release(&with(json!({"notes": "  Texto\r\n- item\r\n"}))),
            Some(Release { version: "2.3.0".into(), title: "Notificações".into(), notes: "Texto\n- item".into(), published_at: "2026-10-21T12:00:00.000Z".into() })
        );
        let mut untitled = release();
        untitled.as_object_mut().unwrap().shift_remove("title");
        assert_eq!(parse_release(&untitled).unwrap().title, "");
        assert!(parse_release(&with(json!({"version": "3.0.0-beta.1"}))).is_some());
    }

    #[test]
    fn parse_release_refuses_bad_fields() {
        let bad = [
            json!({"version": "v2.3.0"}),
            json!({"version": "2.3"}),
            json!({"version": 42}),
            json!({"title": "a".repeat(81)}),
            json!({"title": "a\nb"}),
            json!({"title": "a\u{202E}b"}),
            json!({"notes": ""}),
            json!({"notes": "   "}),
            json!({"notes": "a".repeat(4001)}),
            json!({"notes": "a\u{0}b"}),
            json!({"notes": null}),
            json!({"publishedAt": "2026-10-21"}),
            json!({"publishedAt": null}),
        ];
        for b in bad {
            assert_eq!(parse_release(&with(b.clone())), None, "{b}");
        }
        assert_eq!(parse_release(&Value::Null), None);
    }

    #[test]
    fn parse_changelog_drops_invalid_and_repeated() {
        let log = parse_changelog(&changelog_of(vec![
            release(),
            with(json!({"title": "repetida"})),
            with(json!({"version": "x"})),
            with(json!({"version": "2.2.1"})),
        ]))
        .unwrap();
        let got: Vec<(&str, &str)> = log.releases.iter().map(|r| (r.version.as_str(), r.title.as_str())).collect();
        assert_eq!(got, [("2.3.0", "Notificações"), ("2.2.1", "Notificações")]);
        assert_eq!(log.dropped, 2);
        assert!(parse_changelog(&json!({"version": 2, "releases": []})).is_err());
        assert!(parse_changelog(&json!({"version": 1})).is_err());
        assert!(parse_changelog(&Value::Null).is_err());
    }

    #[test]
    fn find_release_with_and_without_v() {
        let log = parse_changelog(&changelog_of(vec![release()])).unwrap();
        assert!(find_release(&log, "v2.3.0").is_some());
        assert!(find_release(&log, "2.3.0").is_some());
        assert!(find_release(&log, "9.9.9").is_none());
    }

    #[test]
    fn note_blocks_groups_lists() {
        assert_eq!(
            note_blocks("Novidades da versão\n\n- Uma\n* Duas\n• Três\nFim"),
            [
                Block::P { text: "Novidades da versão".into() },
                Block::Ul { items: vec!["Uma".into(), "Duas".into(), "Três".into()] },
                Block::P { text: "Fim".into() },
            ]
        );
        assert_eq!(note_blocks("<b>texto</b>"), [Block::P { text: "<b>texto</b>".into() }]);
        assert_eq!(serde_json::to_value(&note_blocks("- a")[0]).unwrap(), json!({"type": "ul", "items": ["a"]}));
    }

    #[tokio::test]
    async fn cache_reads_once_and_never_keeps_a_failure() {
        let c = crate::feeds::client("test").unwrap();
        let s = serve(&[("/erro.json", 500, "erro")]);
        let cache = Cache::new();
        assert_eq!(cache.get(&c, &format!("{}/erro.json", s.base)).await.err().unwrap(), "HTTP 500");
        // A falha não ficou guardada: a mesma URL lê de novo.
        assert!(cache.get(&c, &format!("{}/erro.json", s.base)).await.is_err());
        assert_eq!(s.requests().len(), 2);

        let missing = Cache::new();
        assert_eq!(missing.get(&c, &format!("{}/nada.json", s.base)).await.unwrap(), Changelog::default());

        let body = changelog_of(vec![release()]).to_string();
        let s = serve(&[("/changelog.json", 200, &body)]);
        let cache = Cache::new();
        let url = format!("{}/changelog.json", s.base);
        let first = cache.get(&c, &url).await.unwrap();
        let second = cache.get(&c, &url).await.unwrap();
        assert_eq!(first, second);
        assert_eq!(s.requests().len(), 1);
        assert_eq!(find_release(&first, "2.3.0").unwrap().title, "Notificações");
    }
}
