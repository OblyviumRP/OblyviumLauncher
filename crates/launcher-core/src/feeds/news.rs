//! Notícias do feed RSS da distribuição (core/news.js). Só texto sai daqui: nada do feed vira HTML.

use super::text::{js_len, js_slice, web_url};
use chrono::{DateTime, SecondsFormat, Utc};
use regex::{Captures, Regex};
use serde::Serialize;
use std::sync::LazyLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(4);
/// Em unidades UTF-16, como o `body.length` da 5.x.
const MAX_LEN: usize = 1024 * 1024;
const MAX_ARTICLES: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Article {
    pub title: String,
    pub link: Option<String>,
    pub date: Option<String>,
    pub author: String,
    pub summary: String,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)&(#x[0-9a-f]+|#[0-9]+|[a-z]+);"));
static CDATA: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)<!\[CDATA\[(.*?)\]\]>"));
// A 5.x usa um regex com referência (\1); o crate regex não tem, então são duas alternativas.
static SCRIPT: LazyLock<Regex> = LazyLock::new(|| re(r"(?is)<script.*?</script>|<style.*?</style>"));
static BREAK: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)<br\s*/?>|</p>"));
static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"<[^>]+>"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"[ \t\x0C\x0B\r]+"));
static NEWLINES: LazyLock<Regex> = LazyLock::new(|| re(r"\s*\n\s*"));
static ITEM: LazyLock<Regex> = LazyLock::new(|| re(r"(?is)<item(?:\s[^>]*)?>.*?</item>"));

fn decode_entities(text: &str) -> String {
    ENTITY
        .replace_all(text, |c: &Captures| {
            let code = &c[1];
            if let Some(num) = code.strip_prefix('#') {
                let n = match num.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => num.parse::<u32>().ok(),
                };
                return n.filter(|n| *n > 0).and_then(char::from_u32).map(String::from).unwrap_or_default();
            }
            match code.to_ascii_lowercase().as_str() {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" => "'",
                "nbsp" => " ",
                _ => return c[0].to_string(),
            }
            .to_string()
        })
        .into_owned()
}

/// Texto puro de um campo do RSS que pode ter HTML.
pub fn to_text(raw: Option<&str>) -> String {
    let Some(raw) = raw else { return String::new() };
    let html = decode_entities(&CDATA.replace_all(raw, "$1"));
    let html = SCRIPT.replace_all(&html, " ");
    let html = BREAK.replace_all(&html, "\n");
    let html = TAG.replace_all(&html, " ");
    let text = decode_entities(&html);
    let text = SPACES.replace_all(&text, " ");
    NEWLINES.replace_all(&text, "\n").trim().to_string()
}

fn field<'a>(item: &'a str, name: &str) -> Option<&'a str> {
    let re = Regex::new(&format!(r"(?is)<{0}(?:\s[^>]*)?>(.*?)</{0}>", regex::escape(name))).ok()?;
    re.captures(item).and_then(|c| c.get(1)).map(|m| m.as_str())
}

/// shortcut: só RFC 2822 (o padrão do RSS) e ISO; o `Date.parse` da 5.x aceita mais formatos. Ampliar se algum feed usar outro.
fn parse_date(s: &str) -> Option<String> {
    // O chrono não aceita a zona "UTC" (alguns geradores de RSS usam); "GMT" é o mesmo instante.
    let gmt = s.strip_suffix(" UTC").map(|p| format!("{p} GMT"));
    let s = gmt.as_deref().unwrap_or(s);
    // O chrono rejeita dia da semana errado; o Date.parse da 5.x ignora. Sem o prefixo "Sex," a data é lida igual.
    let no_weekday = s.split_once(',').map_or(s, |(_, rest)| rest.trim_start());
    let d = DateTime::parse_from_rfc2822(s)
        .or_else(|_| DateTime::parse_from_rfc2822(no_weekday))
        .or_else(|_| DateTime::parse_from_rfc3339(s))
        .ok()?;
    Some(d.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub fn parse_feed(xml: &str) -> Vec<Article> {
    ITEM.find_iter(xml)
        .take(MAX_ARTICLES)
        .filter_map(|m| {
            let item = m.as_str();
            let title = to_text(field(item, "title"));
            if title.is_empty() {
                return None;
            }
            let body = to_text(field(item, "description").or_else(|| field(item, "content:encoded")));
            let summary = if js_len(&body) > 280 { format!("{}…", js_slice(&body, 279).trim_end()) } else { body };
            Some(Article {
                title: js_slice(&title, 200).to_string(),
                link: web_url(&to_text(field(item, "link"))),
                date: parse_date(&to_text(field(item, "pubDate"))),
                author: js_slice(&to_text(field(item, "dc:creator")), 80).to_string(),
                summary,
            })
        })
        .collect()
}

/// `None` quando não há feed válido ou ele não carregou (a interface mostra "não foi possível carregar").
pub async fn fetch_news(client: &reqwest::Client, url: Option<&str>) -> Option<Vec<Article>> {
    let url = web_url(url?)?;
    let res = client.get(url).timeout(TIMEOUT).send().await.ok()?.error_for_status().ok()?;
    let body = res.text().await.ok()?;
    if js_len(&body) > MAX_LEN {
        return None;
    }
    Some(parse_feed(&body))
}

/// Uma leitura serve por 10 min (voltar à Home não baixa o feed de novo). Falha não fica guardada.
#[derive(Default)]
pub struct Cache {
    slot: tokio::sync::Mutex<Option<(std::time::Instant, String, Vec<Article>)>>,
}

impl Cache {
    pub async fn get(&self, client: &reqwest::Client, url: Option<&str>) -> Option<Vec<Article>> {
        let url = url?;
        let mut slot = self.slot.lock().await;
        if let Some((at, from, articles)) = slot.as_ref() {
            if from == url && at.elapsed() < Duration::from_secs(600) {
                return Some(articles.clone());
            }
        }
        let articles = fetch_news(client, Some(url)).await?;
        *slot = Some((std::time::Instant::now(), url.to_string(), articles.clone()));
        Some(articles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve};

    const FEED: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel>
<item>
  <title><![CDATA[Evento de <b>Halloween</b>]]></title>
  <link>https://oblyvium.com.br/n/1</link>
  <pubDate>Fri, 24 Oct 2026 18:00:00 GMT</pubDate>
  <dc:creator>Staff</dc:creator>
  <description><![CDATA[<p>Abóboras &amp; fantasmas.</p><script>alert(1)</script><img src="x" onerror="y">]]></description>
</item>
<item><title>Sem link</title><link>javascript:alert(1)</link></item>
<item><title></title><link>https://oblyvium.com.br/n/3</link></item>
</channel></rss>"#;

    #[test]
    fn parse_date_accepts_utc_zone_and_wrong_weekday() {
        let want = Some("2026-10-24T18:00:00.000Z".to_string());
        assert_eq!(parse_date("Sat, 24 Oct 2026 18:00:00 UTC"), want);
        assert_eq!(parse_date("Fri, 24 Oct 2026 18:00:00 UTC"), want);
        assert_eq!(parse_date("2026-10-24T18:00:00Z"), want);
    }

    #[test]
    fn parse_feed_returns_only_text_and_skips_untitled() {
        let a = parse_feed(FEED);
        assert_eq!(a.len(), 2);
        assert_eq!(
            a[0],
            Article {
                title: "Evento de Halloween".into(),
                link: Some("https://oblyvium.com.br/n/1".into()),
                date: Some("2026-10-24T18:00:00.000Z".into()),
                author: "Staff".into(),
                summary: "Abóboras & fantasmas.".into(),
            }
        );
    }

    #[test]
    fn parse_feed_drops_non_http_links() {
        assert_eq!(parse_feed(FEED)[1].link, None);
    }

    #[test]
    fn to_text_decodes_entities_and_cuts_tags() {
        assert_eq!(to_text(Some("a &lt;b&gt; &#233; &#xE9; &nbsp;c &bogus;")), "a é é c &bogus;");
        // Como a 5.x: decodifica antes de tirar as tags, então "&lt;b&gt;" também some.
        assert_eq!(to_text(Some("<p>um</p><p>dois</p><br/>três")), "um\ndois\ntrês");
        assert_eq!(to_text(Some("<STYLE>x{}</style>ok")), "ok");
        assert_eq!(to_text(None), "");
    }

    #[test]
    fn long_text_is_cut_like_5x() {
        let body = "a".repeat(300);
        let xml = format!("<item><title>{}</title><description>{body}</description><dc:creator>{}</dc:creator></item>", "t".repeat(250), "s".repeat(90));
        let a = &parse_feed(&xml)[0];
        assert_eq!(js_len(&a.title), 200);
        assert_eq!(a.summary, format!("{}…", "a".repeat(279)));
        assert_eq!(js_len(&a.author), 80);
    }

    #[test]
    fn at_most_ten_items() {
        let xml = "<item><title>x</title></item>".repeat(12);
        assert_eq!(parse_feed(&xml).len(), 10);
    }

    #[tokio::test]
    async fn fetch_news_is_none_without_feed_bad_url_or_failure() {
        let c = crate::feeds::client("test").unwrap();
        assert_eq!(fetch_news(&c, None).await, None);
        assert_eq!(fetch_news(&c, Some("")).await, None);
        assert_eq!(fetch_news(&c, Some("<LINK TO RSS FEED>")).await, None);
        assert_eq!(fetch_news(&c, Some("file:///etc/passwd")).await, None);
        assert_eq!(fetch_news(&c, Some(&format!("{}/feed.xml", dead_base()))).await, None);
        let s = serve(&[("/feed.xml", 500, "erro")]);
        assert_eq!(fetch_news(&c, Some(&format!("{}/feed.xml", s.base))).await, None);
    }

    #[tokio::test]
    async fn fetch_news_reads_the_feed() {
        let s = serve(&[("/feed.xml", 200, FEED)]);
        let c = crate::feeds::client("test").unwrap();
        assert_eq!(fetch_news(&c, Some(&format!("{}/feed.xml", s.base))).await.map(|a| a.len()), Some(2));
    }

    #[tokio::test]
    async fn cache_reads_the_feed_once() {
        let s = serve(&[("/feed.xml", 200, FEED)]);
        let c = crate::feeds::client("test").unwrap();
        let url = format!("{}/feed.xml", s.base);
        let cache = Cache::default();
        assert_eq!(cache.get(&c, Some(&url)).await.map(|a| a.len()), Some(2));
        assert_eq!(cache.get(&c, Some(&url)).await.map(|a| a.len()), Some(2));
        assert_eq!(s.requests().len(), 1);
    }
}
