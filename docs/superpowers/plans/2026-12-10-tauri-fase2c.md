# Fase 2c (status, notícias, notificações e changelog) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Trocar no launcher em Tauri a simulação de `serverStatus`, `news`, `pollFeed`, `markFeedSeen`, `changelog` e `openExternal` pelo núcleo em Rust, com as mesmas regras da 5.x.

**Architecture:** As regras ficam em `launcher-core` (sem Tauri): `feeds::{text, news, notifications, changelog}` e `status`. O `src-tauri` só guarda o estado entre leituras (feed, ETag, relógio, cache do changelog) e expõe os comandos; `ui/src/backend/tauri.ts` chama os comandos. As URLs dos feeds aceitam a mesma variável de ambiente da 5.x (`OBLYVIUM_NOTIFICATIONS_URL`, `OBLYVIUM_CHANGELOG_URL`) e viram parâmetro nas funções, para os testes usarem um servidor local.

**Tech Stack:** Rust (reqwest 0.13, serde_json com `preserve_order`, regex, url, chrono, tokio, hickory-resolver), Tauri 2, TypeScript.

---

## Regras para quem implementa

- Worktree: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`, branch `feat/tauri-fase0`. Commits locais, **sem push**, sem `git stash`.
- `cargo` no bash: `/c/Users/Erick/.cargo/bin/cargo.exe`. Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`.
- Nunca tocar `%APPDATA%\.OblyviumLauncher` nem `%APPDATA%\Oblyvium Launcher`. Não rodar `tauri dev` fora da Task 8.
- Identificadores em inglês; comentários e textos ao jogador em pt-BR.
- Fonte da verdade do comportamento: `app/assets/js/core/news.js`, `app/assets/js/notifications.js`, `app/assets/js/changelog.js`, `node_modules/helios-core/dist/mojang/net/ServerStatusAPI.js`, e os métodos de mesmo nome em `ui/src/backend/electron.ts`. Os casos de teste vêm de `docs/superpowers/notes/2026-12-10-fase2-brief-contas-feeds.md` (seção 3).
- Tamanhos de texto contam como o `.length` do JavaScript (unidades UTF-16): use `js_len`.
- Nos regex do Rust, `\d` pega dígitos Unicode; use `[0-9]` onde a 5.x usa `\d`.
- Se o código do plano não compilar contra a API real, adapte o mínimo e diga cada desvio no relatório.

## Mapa de arquivos

| Arquivo | Task | Papel |
|---|---|---|
| `crates/launcher-core/Cargo.toml` | 1 | dependências novas |
| `crates/launcher-core/src/lib.rs` | 1, 5 | `pub mod feeds; pub mod status;` |
| `crates/launcher-core/src/testserver.rs` | 1 | rotas com cabeçalhos e 304 sem corpo |
| `crates/launcher-core/src/feeds/mod.rs` | 1 | `client()` com o UA da 5.x, testes ao vivo (ignorados) |
| `crates/launcher-core/src/feeds/text.rs` | 1 | `js_len`, `js_slice`, `text`, `has_unsafe_chars`, `is_iso_utc`, `iso_ms`, `iso_from_ms`, `http_date_ms`, `web_url` |
| `crates/launcher-core/src/feeds/news.rs` | 2 | RSS → `Article` |
| `crates/launcher-core/src/feeds/notifications.rs` | 3 | feed de notificações |
| `crates/launcher-core/src/feeds/changelog.rs` | 4 | notas da versão + cache de 5 min |
| `crates/launcher-core/src/status.rs` | 5 | SRV + ping do protocolo 47 |
| `crates/launcher-core/src/config/settings.rs` | 6 | `notifications_seen` / `set_notifications_seen` |
| `src-tauri/src/commands.rs`, `src-tauri/src/main.rs` | 6 | estado e comandos |
| `ui/src/backend/tauri.ts` | 7 | chamadas |
| `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` | 8 | resultado |

---

### Task 1: Base dos feeds (dependências, texto, servidor de teste)

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`, `crates/launcher-core/src/lib.rs`, `crates/launcher-core/src/testserver.rs`
- Create: `crates/launcher-core/src/feeds/mod.rs`, `crates/launcher-core/src/feeds/text.rs`

- [ ] **Step 1: Dependências**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
C=/c/Users/Erick/.cargo/bin/cargo.exe
$C add -p launcher-core chrono --no-default-features --features std
$C add -p launcher-core regex url
$C add -p launcher-core tokio@1 --features net,time,io-util,sync
$C add -p launcher-core hickory-resolver@0.26
```

O `tokio` continua também em `[dev-dependencies]` (com `macros` e `rt`); as duas entradas convivem.

- [ ] **Step 2: Testes de `text.rs` (falham)**

Criar `crates/launcher-core/src/feeds/text.rs` só com o módulo de testes no fim (as funções vêm no Step 4):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn js_len_counts_utf16_units() {
        assert_eq!(js_len("abc"), 3);
        assert_eq!(js_len("ç"), 1);
        assert_eq!(js_len("\u{1F468}\u{200D}\u{1F4BB}"), 5);
    }

    #[test]
    fn js_slice_never_splits_a_char() {
        assert_eq!(js_slice("abcdef", 3), "abc");
        assert_eq!(js_slice("a\u{1F308}b", 2), "a");
        assert_eq!(js_slice("a\u{1F308}b", 3), "a\u{1F308}");
        assert_eq!(js_slice("ab", 10), "ab");
    }

    #[test]
    fn text_checks_type_and_bounds() {
        assert_eq!(text(&json!("abc"), 1, 3), Some("abc"));
        assert_eq!(text(&json!("abcd"), 1, 3), None);
        assert_eq!(text(&json!(""), 1, 3), None);
        assert_eq!(text(&json!(""), 0, 3), Some(""));
        assert_eq!(text(&json!(3), 0, 3), None);
        assert_eq!(text(&json!(null), 0, 3), None);
    }

    #[test]
    fn unsafe_chars_follow_the_5x_list() {
        for bad in ["a\tb", "a\u{7}b", "a\u{7F}b", "a\u{200B}b", "a\u{200E}b", "a\u{200F}b", "a\u{202A}b", "a\u{202E}b", "a\u{2066}b", "a\u{2069}b"] {
            assert!(has_unsafe_chars(bad, false), "{bad:?}");
        }
        assert!(has_unsafe_chars("a\nb", false));
        assert!(!has_unsafe_chars("a\nb", true));
        assert!(has_unsafe_chars("a\u{7}b", true));
        // ZWJ e ZWNJ ficam de fora: emojis compostos e ligaduras.
        assert!(!has_unsafe_chars("\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}", false));
        assert!(!has_unsafe_chars("a\u{200C}b", false));
    }

    #[test]
    fn iso_utc_is_the_to_iso_string_shape() {
        assert!(is_iso_utc("2026-10-20T12:00:00.000Z"));
        assert!(is_iso_utc("2026-10-20T12:00:00Z"));
        assert!(is_iso_utc("2026-10-20T12:00:00.5Z"));
        assert!(!is_iso_utc("2026-10-20"));
        assert!(!is_iso_utc("2026-10-20T12:00:00+00:00"));
        assert!(!is_iso_utc("2026-10-20T12:00:00.0000Z"));
        assert!(!is_iso_utc("٢٠٢٦-10-20T12:00:00Z"));
        assert_eq!(iso_ms("2026-10-20T12:00:00.000Z"), Some(1_792_497_600_000));
        assert_eq!(iso_ms("2026-02-30T12:00:00.000Z"), None);
        assert_eq!(iso_ms("ontem"), None);
        assert_eq!(iso_from_ms(1_792_497_600_000), "2026-10-20T12:00:00.000Z");
    }

    #[test]
    fn http_date_reads_the_date_header() {
        assert_eq!(http_date_ms("Fri, 30 Oct 2026 12:00:00 GMT"), Some(1_792_497_600_000 + 240 * 3_600_000));
        assert_eq!(http_date_ms("não é data"), None);
    }

    #[test]
    fn web_url_only_http_and_https() {
        assert_eq!(web_url("https://oblyvium.com.br/n/1").as_deref(), Some("https://oblyvium.com.br/n/1"));
        assert_eq!(web_url("http://oblyvium.com.br").as_deref(), Some("http://oblyvium.com.br/"));
        assert_eq!(web_url("javascript:alert(1)"), None);
        assert_eq!(web_url("file:///etc/passwd"), None);
        assert_eq!(web_url("não é url"), None);
    }
}
```

Criar `crates/launcher-core/src/feeds/mod.rs`:

```rust
//! Arquivos que o site publica para o launcher (notificações, changelog) e o RSS de notícias.

pub mod text;

use std::time::Duration;

/// Cliente das leituras do site, como o `got.extend` de notifications.js e changelog.js: o UA identifica o launcher.
pub fn client(version: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}
```

Em `crates/launcher-core/src/lib.rs`, depois de `pub mod distro;`: `pub mod feeds;`.

- [ ] **Step 3: Rodar e ver falhar**

Run: `$C test -p launcher-core feeds::text`
Expected: erro de compilação (funções não existem).

- [ ] **Step 4: Implementar `text.rs`** (acima do módulo de testes)

```rust
//! Regras de texto compartilhadas pelos feeds (notifications.js: isText, isIsoUtc, hasUnsafeChars).

use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// Tamanho como o `.length` do JavaScript (unidades UTF-16): os limites do site contam assim.
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Começo de `s` com no máximo `max` unidades UTF-16, sem partir um caractere (o `slice` da 5.x partiria).
pub fn js_slice(s: &str, max: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &s[..i];
        }
    }
    s
}

/// O texto, se `v` for string com tamanho entre `min` e `max` (isText).
pub fn text(v: &Value, min: usize, max: usize) -> Option<&str> {
    v.as_str().filter(|s| (min..=max).contains(&js_len(s)))
}

/// Controles C0, DEL, espaço de largura zero, LRM/RLM e marcas de direção. ZWNJ e ZWJ ficam de fora (emojis compostos).
const UNSAFE_RANGES: [(u32, u32); 6] =
    [(0x00, 0x1f), (0x7f, 0x7f), (0x200b, 0x200b), (0x200e, 0x200f), (0x202a, 0x202e), (0x2066, 0x2069)];

pub fn has_unsafe_chars(s: &str, allow_newline: bool) -> bool {
    s.chars().any(|c| {
        let cp = c as u32;
        !(allow_newline && c == '\n') && UNSAFE_RANGES.iter().any(|&(from, to)| (from..=to).contains(&cp))
    })
}

static ISO_UTC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,3})?Z$").unwrap());

/// ISO-8601 UTC no formato do `toISOString` (só o formato, sem conferir se a data existe).
pub fn is_iso_utc(s: &str) -> bool {
    ISO_UTC.is_match(s)
}

/// Milissegundos de uma data `is_iso_utc` que existe de verdade (o `Date.parse` da 5.x dá NaN em 30/02).
pub fn iso_ms(s: &str) -> Option<i64> {
    if !is_iso_utc(s) {
        return None;
    }
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

/// Como `new Date(ms).toISOString()`.
pub fn iso_from_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms).unwrap_or_default().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// O cabeçalho `Date` (formato HTTP, compatível com a RFC 2822) em ms.
pub fn http_date_ms(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc2822(s).ok().map(|d| d.timestamp_millis())
}

/// O endereço normalizado (o `href` do `new URL`), só para http e https.
pub fn web_url(s: &str) -> Option<String> {
    let url = url::Url::parse(s).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}
```

- [ ] **Step 5: Servidor de teste com cabeçalhos**

Em `crates/launcher-core/src/testserver.rs`, trocar a função `serve` inteira (do comentário `/// \`routes\`: caminho sem query...` até o fim da função) por:

```rust
/// Uma rota do servidor de teste, com cabeçalhos extras.
pub struct Route {
    path: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Route {
    pub fn new(path: &str, status: u16, body: &str) -> Self {
        Route { path: path.into(), status, headers: Vec::new(), body: body.into() }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// `routes`: caminho sem query → (status, corpo JSON). Caminho sem rota responde 404 com corpo vazio.
pub fn serve(routes: &[(&str, u16, &str)]) -> Server {
    serve_routes(routes.iter().map(|(p, s, b)| Route::new(p, *s, b)).collect())
}

/// Como `serve`, com cabeçalhos por rota. Nenhuma resposta leva `Date`; 304 vai sem corpo.
pub fn serve_routes(routes: Vec<Route>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: HashMap<String, Route> = routes.into_iter().map(|r| (r.path.clone(), r)).collect();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut reader = BufReader::new(&s);
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let target = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) <= 2 {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let len = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut body = vec![0; len];
            let _ = reader.read_exact(&mut body);
            drop(reader);
            let path = target.split('?').next().unwrap_or("").to_string();
            log.lock().unwrap().push(Request { path: path.clone(), headers, body: String::from_utf8_lossy(&body).into() });
            let (status, extra, resp) = match routes.get(&path) {
                Some(r) => (r.status, r.headers.clone(), r.body.clone()),
                None => (404, Vec::new(), String::new()),
            };
            let mut head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n");
            for (k, v) in extra {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            let _ = if status == 304 {
                write!(s, "{head}\r\n")
            } else {
                write!(s, "{head}Content-Length: {}\r\n\r\n{resp}", resp.len())
            };
        }
    });
    Server { base, requests }
}
```

- [ ] **Step 6: Rodar os testes**

Run: `$C test -p launcher-core`
Expected: tudo passa (os testes antigos de auth continuam usando `serve`).

- [ ] **Step 7: Commit**

```bash
git add crates/launcher-core Cargo.lock
git commit -m "feat(core): base dos feeds do site (texto, cliente, servidor de teste)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Notícias (RSS)

**Files:**
- Create: `crates/launcher-core/src/feeds/news.rs`
- Modify: `crates/launcher-core/src/feeds/mod.rs` (`pub mod news;`)

- [ ] **Step 1: Testes (falham)**

Em `feeds/mod.rs`, `pub mod news;`. Criar `feeds/news.rs` com os testes no fim:

```rust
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
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `$C test -p launcher-core feeds::news`
Expected: erro de compilação.

- [ ] **Step 3: Implementar** (acima dos testes)

```rust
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
    let d = DateTime::parse_from_rfc2822(s).or_else(|_| DateTime::parse_from_rfc3339(s)).ok()?;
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
```

Nota: o `item` do teste `long_text_is_cut_like_5x` não tem `<link>`; `field` devolve `None`, `to_text(None)` dá `""` e `web_url("")` dá `None`.

- [ ] **Step 4: Rodar os testes**

Run: `$C test -p launcher-core feeds::news`
Expected: 7 passam.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/feeds
git commit -m "feat(core): notícias do RSS da distribuição" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Notificações do site

**Files:**
- Create: `crates/launcher-core/src/feeds/notifications.rs`
- Modify: `crates/launcher-core/src/feeds/mod.rs` (`pub mod notifications;`)

- [ ] **Step 1: Testes (falham)**

Em `feeds/mod.rs`, `pub mod notifications;`. Criar `feeds/notifications.rs` com os testes no fim:

```rust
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
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `$C test -p launcher-core feeds::notifications`
Expected: erro de compilação.

- [ ] **Step 3: Implementar** (acima dos testes)

```rust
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
    if let Some(etag) = etag {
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
```

- [ ] **Step 4: Rodar os testes**

Run: `$C test -p launcher-core feeds::notifications`
Expected: 22 passam.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/feeds
git commit -m "feat(core): notificações do site" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Changelog

**Files:**
- Create: `crates/launcher-core/src/feeds/changelog.rs`
- Modify: `crates/launcher-core/src/feeds/mod.rs` (`pub mod changelog;`)

- [ ] **Step 1: Testes (falham)**

```rust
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
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `$C test -p launcher-core feeds::changelog`
Expected: erro de compilação.

- [ ] **Step 3: Implementar** (acima dos testes)

```rust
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
```

Diferença da 5.x: a 5.x guarda a promessa, então quem espera uma leitura que falhou recebe a mesma falha; aqui quem espera tenta de novo. Fica registrado no relatório da Task 8.

- [ ] **Step 4: Rodar os testes**

Run: `$C test -p launcher-core feeds::changelog`
Expected: 6 passam.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/feeds
git commit -m "feat(core): notas da versão (changelog)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Status do servidor (SRV + ping)

**Files:**
- Create: `crates/launcher-core/src/status.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod status;`)

- [ ] **Step 1: Testes (falham)**

Em `lib.rs`, depois de `pub mod feeds;`: `pub mod status;`. Criar `status.rs` com os testes no fim:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    /// Servidor de um pedido: guarda o que recebeu e responde `reply` (ou nada, se vazio).
    fn fake(reply: Vec<u8>) -> (u16, mpsc::Receiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_millis(300))).unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 256];
            while got.len() < 18 {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                }
            }
            tx.send(got).unwrap();
            if !reply.is_empty() {
                s.write_all(&reply).unwrap();
            }
            thread::sleep(std::time::Duration::from_millis(800));
        });
        (port, rx)
    }

    /// Resposta de status com JSON curto (< 127 bytes, cada VarInt cabe num byte).
    fn status_frame(id: u8, json: &str) -> Vec<u8> {
        let mut payload = vec![id, json.len() as u8];
        payload.extend_from_slice(json.as_bytes());
        let mut frame = vec![payload.len() as u8];
        frame.extend(payload);
        frame
    }

    #[test]
    fn parse_address_like_helios() {
        assert_eq!(parse_address("jogar.oblyvium.com.br"), Some(("jogar.oblyvium.com.br".into(), 25565)));
        assert_eq!(parse_address("jogar.oblyvium.com.br:25572"), Some(("jogar.oblyvium.com.br".into(), 25572)));
        assert_eq!(parse_address("host:abc"), None);
        assert_eq!(parse_address(""), None);
    }

    #[tokio::test]
    async fn ping_sends_the_handshake_and_reads_the_status() {
        let (port, rx) = fake(status_frame(0, r#"{"players":{"online":3,"max":100}}"#));
        let json = ping("127.0.0.1", port, Duration::from_secs(2)).await.unwrap();
        assert_eq!(json["players"]["online"], 3);
        let [hi, lo] = port.to_be_bytes();
        let mut want = vec![15, 0x00, 47, 9];
        want.extend_from_slice(b"127.0.0.1");
        want.extend_from_slice(&[hi, lo, 1, 1, 0x00]);
        assert_eq!(rx.recv().unwrap(), want);
    }

    #[tokio::test]
    async fn ping_refuses_another_packet_type() {
        let (port, _rx) = fake(status_frame(5, "{}"));
        assert!(ping("127.0.0.1", port, Duration::from_secs(2)).await.is_err());
    }

    #[tokio::test]
    async fn ping_gives_up_on_a_silent_server() {
        let (port, _rx) = fake(Vec::new());
        let started = Instant::now();
        assert!(ping("127.0.0.1", port, Duration::from_millis(200)).await.is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    #[ignore = "rede: DNS e servidor de verdade"]
    async fn live_server_answers_through_srv() {
        let s = server_status("jogar.oblyvium.com.br").await.expect("sem status");
        assert!(s.max > 0);
    }
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `$C test -p launcher-core status`
Expected: erro de compilação.

- [ ] **Step 3: Implementar** (acima dos testes)

```rust
//! Jogadores online e ping do servidor (ServerStatusAPI do helios): registro SRV `_minecraft._tcp`, handshake do
//! protocolo 47 e o pedido de status.

use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

const PROTOCOL: u32 = 47;
/// Como o `socket.setTimeout(5000)` do helios: tempo sem nenhum byte, não tempo total.
const IDLE: Duration = Duration::from_secs(5);
/// shortcut: a 5.x desiste depois de 5 pedaços lidos; aqui o limite é o tamanho do pacote. Status com ícone cabe folgado.
const MAX_FRAME: u32 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub online: i64,
    pub max: i64,
    pub ping_ms: u64,
}

/// `host[:porta]` (parseAddress do helios); sem porta, 25565.
pub fn parse_address(address: &str) -> Option<(String, u16)> {
    let (host, port) = match address.split_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (address, 25565),
    };
    (!host.is_empty()).then(|| (host.to_string(), port))
}

/// O primeiro registro `_minecraft._tcp` (o helios usa `records[0]`), sem o ponto final do DNS.
async fn srv(host: &str) -> Option<(String, u16)> {
    let resolver = hickory_resolver::Resolver::builder_tokio().ok()?.build();
    let lookup = resolver.srv_lookup(format!("_minecraft._tcp.{host}")).await.ok()?;
    let record = lookup.iter().next()?;
    Some((record.target().to_utf8().trim_end_matches('.').to_string(), record.port()))
}

fn write_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn framed(payload: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, payload.len() as u32);
    out.extend(payload);
    out
}

/// VarInt do começo de `buf` e quantos bytes ocupou.
fn read_varint(buf: &[u8]) -> Option<(u32, usize)> {
    let mut value = 0u32;
    for (i, b) in buf.iter().take(5).enumerate() {
        value |= u32::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

async fn read_some(s: &mut TcpStream, buf: &mut [u8], idle: Duration) -> Result<usize, String> {
    match timeout(idle, s.read(buf)).await {
        Err(_) => Err("o servidor não respondeu a tempo".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(0)) => Err("o servidor fechou a conexão".into()),
        Ok(Ok(n)) => Ok(n),
    }
}

/// O JSON de status do servidor em `host:port`.
pub async fn ping(host: &str, port: u16, idle: Duration) -> Result<Value, String> {
    let mut s = timeout(idle, TcpStream::connect((host, port)))
        .await
        .map_err(|_| "o servidor não respondeu a tempo".to_string())?
        .map_err(|e| e.to_string())?;

    let mut handshake = vec![0x00];
    write_varint(&mut handshake, PROTOCOL);
    write_varint(&mut handshake, host.len() as u32);
    handshake.extend_from_slice(host.as_bytes());
    handshake.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake, 1); // estado 1 = status
    let mut out = framed(handshake);
    out.extend(framed(vec![0x00]));
    s.write_all(&out).await.map_err(|e| e.to_string())?;

    // Tamanho do pacote (VarInt) e depois o pacote inteiro.
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let (len, used) = loop {
        if let Some(v) = read_varint(&data) {
            break v;
        }
        if data.len() >= 5 {
            return Err("resposta inválida do servidor".into());
        }
        let n = read_some(&mut s, &mut buf, idle).await?;
        data.extend_from_slice(&buf[..n]);
    };
    if len > MAX_FRAME {
        return Err("resposta grande demais do servidor".into());
    }
    let end = used + len as usize;
    while data.len() < end {
        let n = read_some(&mut s, &mut buf, idle).await?;
        data.extend_from_slice(&buf[..n]);
    }
    let packet = &data[used..end];
    let (kind, a) = read_varint(packet).ok_or("resposta inválida do servidor")?;
    if kind != 0x00 {
        return Err(format!("tipo de pacote inesperado: {kind}"));
    }
    let (size, b) = read_varint(&packet[a..]).ok_or("resposta inválida do servidor")?;
    let text = packet.get(a + b..a + b + size as usize).ok_or("resposta inválida do servidor")?;
    serde_json::from_slice(text).map_err(|e| format!("status ilegível: {e}"))
}

/// `None` em qualquer falha, como o `catch` do electron.ts. O ping conta desde antes do SRV, como na 5.x.
pub async fn server_status(address: &str) -> Option<Status> {
    let started = Instant::now();
    let (mut host, mut port) = parse_address(address)?;
    if let Some((h, p)) = srv(&host).await {
        (host, port) = (h, p);
    }
    let json = ping(&host, port, IDLE).await.ok()?;
    Some(Status {
        online: json["players"]["online"].as_i64()?,
        max: json["players"]["max"].as_i64()?,
        ping_ms: started.elapsed().as_millis() as u64,
    })
}
```

A API do `hickory-resolver` 0.26 pode ter mudado de nome em relação ao código acima (`Resolver::builder_tokio`, `srv_lookup`, `target().to_utf8()`, `port()`): confira em `~/.cargo/registry/src/*/hickory-resolver-0.26.*/src` e adapte só o corpo de `srv`.

- [ ] **Step 4: Rodar os testes**

Run: `$C test -p launcher-core status`
Expected: 4 passam, 1 ignorado. Depois, com rede: `$C test -p launcher-core status -- --ignored` passa (o endereço da distribuição só funciona pelo SRV, porta 25572).

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core Cargo.lock
git commit -m "feat(core): status do servidor por SRV e ping" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Comandos do Tauri

**Files:**
- Modify: `crates/launcher-core/src/config/settings.rs`, `crates/launcher-core/src/feeds/mod.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/main.rs`

- [ ] **Step 1: Vistos na config (teste falha)**

No `impl Config` de `config/settings.rs`, depois de `set_maximized`:

```rust
    /// Ids de notificações já vistas (configmanager.js: getNotificationsSeen); fora do formato, lista vazia.
    pub fn notifications_seen(&self) -> Vec<String> {
        self.value["notificationsSeen"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    pub fn set_notifications_seen(&mut self, ids: &[String]) {
        self.value["notificationsSeen"] = ids.into();
    }
```

E um teste no módulo de testes de `settings.rs` (use o jeito como os testes vizinhos criam uma `Config`):

```rust
    #[test]
    fn notifications_seen_round_trip() {
        let mut c = /* Config nova, como nos testes vizinhos */;
        assert!(c.notifications_seen().is_empty());
        c.set_notifications_seen(&["a".into(), "b".into()]);
        assert_eq!(c.notifications_seen(), ["a", "b"]);
        c.value["notificationsSeen"] = serde_json::json!("quebrado");
        assert!(c.notifications_seen().is_empty());
    }
```

Se `value` não for acessível ali, use o caminho que os testes vizinhos usam para mexer no JSON. Run: `$C test -p launcher-core notifications_seen` → passa.

- [ ] **Step 2: Teste ao vivo dos feeds (ignorado)**

No fim de `feeds/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "rede: lê os arquivos que o site publica"]
    async fn live_feeds_parse_without_drops() {
        let c = super::client("test").unwrap();
        match super::notifications::fetch_feed(&c, super::notifications::FEED_URL, None).await.unwrap() {
            super::notifications::Fetched::Changed { feed, .. } => assert_eq!(feed.dropped, 0),
            other => panic!("{other:?}"),
        }
        let log = super::changelog::Cache::new().get(&c, super::changelog::CHANGELOG_URL).await.unwrap();
        assert!(!log.releases.is_empty());
        assert_eq!(log.dropped, 0);
    }
}
```

- [ ] **Step 3: Estado e comandos**

Em `src-tauri/src/commands.rs`:

Imports novos (junte aos existentes):

```rust
use launcher_core::feeds::{self, changelog, news, notifications};
use launcher_core::status;
use std::collections::HashSet;
use std::time::Instant;
```

`AppState` ganha dois campos:

```rust
    /// Feed de notificações entre uma leitura e outra (electron.ts: feedCache, feedEtag, feedClock).
    pub feed: Mutex<FeedState>,
    pub changelog: changelog::Cache,
```

E no fim do arquivo:

```rust
// ---- Fase 2c: status, notícias, notificações e changelog ----

#[derive(Default)]
pub struct FeedState {
    feed: Option<notifications::Feed>,
    etag: Option<String>,
    clock: Option<notifications::Clock>,
}

fn feed_lock(state: &AppState) -> MutexGuard<'_, FeedState> {
    state.feed.lock().unwrap_or_else(PoisonError::into_inner)
}

fn app_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Como a 5.x: a variável de ambiente troca a URL (testes e conferência).
fn env_url(var: &str, default: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| default.to_string())
}

#[tauri::command]
pub async fn server_status(state: State<'_, AppState>, server_id: String) -> Result<Option<status::Status>, String> {
    let address = distro(&state).and_then(|d| d.server(&server_id).and_then(|s| s.raw["address"].as_str().map(str::to_string)));
    Ok(match address {
        Some(a) => status::server_status(&a).await,
        None => None,
    })
}

#[tauri::command]
pub async fn load_news(app: AppHandle, state: State<'_, AppState>) -> Result<Option<Vec<news::Article>>, String> {
    let rss = distro(&state).and_then(|d| d.raw["rss"].as_str().map(str::to_string));
    let client = feeds::client(&app_version(&app))?;
    Ok(news::fetch_news(&client, rss.as_deref()).await)
}

/// electron.ts pollFeed: lê o feed (com ETag), guarda, limpa os vistos que saíram e devolve o que mostrar agora.
#[tauri::command]
pub async fn poll_feed(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<notifications::Item>, String> {
    let etag = feed_lock(&state).etag.clone();
    let url = env_url("OBLYVIUM_NOTIFICATIONS_URL", notifications::FEED_URL);
    let fetched = match feeds::client(&app_version(&app)) {
        Ok(c) => notifications::fetch_feed(&c, &url, etag.as_deref()).await,
        Err(e) => Err(e),
    };
    match fetched {
        Ok(notifications::Fetched::Changed { feed, etag, clock }) => {
            let seen = lock(&state).notifications_seen();
            let pruned = notifications::prune_seen(&seen, &feed);
            if pruned != seen {
                if let Err(e) = update(&state, |c| {
                    c.set_notifications_seen(&pruned);
                    Ok(())
                }) {
                    eprintln!("[feed] {e}");
                }
            }
            let mut f = feed_lock(&state);
            f.feed = Some(feed);
            f.etag = etag;
            f.clock = Some(clock);
        }
        Ok(notifications::Fetched::Unchanged { clock }) => {
            if clock.is_some() {
                feed_lock(&state).clock = clock;
            }
        }
        // Sem feed agora: mostra o que já tinha.
        Err(e) => eprintln!("[feed] {e}"),
    }
    let f = feed_lock(&state);
    let (Some(feed), Some(clock)) = (&f.feed, &f.clock) else { return Ok(Vec::new()) };
    let c = lock(&state);
    let seen: HashSet<String> = c.notifications_seen().into_iter().collect();
    Ok(notifications::pending_items(feed, c.selected_server(), &seen, notifications::feed_clock(clock, Instant::now())))
}

#[tauri::command(async)]
pub fn mark_feed_seen(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    update(&state, |c| {
        let mut seen = c.notifications_seen();
        for id in ids {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        c.set_notifications_seen(&seen);
        Ok(())
    })
    .map(drop)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseView {
    version: String,
    title: String,
    blocks: Vec<changelog::Block>,
    published_at: String,
}

/// As notas da versão em execução; sem notas ou com erro, `None` (electron.ts changelog).
#[tauri::command]
pub async fn load_changelog(app: AppHandle, state: State<'_, AppState>) -> Result<Option<ReleaseView>, String> {
    let version = app_version(&app);
    let client = feeds::client(&version)?;
    let url = env_url("OBLYVIUM_CHANGELOG_URL", changelog::CHANGELOG_URL);
    let log = match state.changelog.get(&client, &url).await {
        Ok(log) => log,
        Err(e) => {
            eprintln!("[changelog] {e}");
            return Ok(None);
        }
    };
    Ok(changelog::find_release(&log, &version).map(|r| ReleaseView {
        version: r.version.clone(),
        title: r.title.clone(),
        blocks: changelog::note_blocks(&r.notes),
        published_at: r.published_at.clone(),
    }))
}

/// Só http e https, no navegador do sistema (electron.ts openExternal); o resto é ignorado.
#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    let Some(href) = feeds::text::web_url(&url) else { return Ok(()) };
    app.opener().open_url(href, None::<&str>).map_err(|e| e.to_string())
}
```

A trava do feed e a da config nunca ficam presas juntas num `.await`; a única vez que as duas ficam presas ao mesmo tempo é no fim de `poll_feed` (feed, depois config), e nenhum outro lugar pega na ordem contrária.

- [ ] **Step 4: Registrar**

Em `src-tauri/src/main.rs`, no `AppState { ... }` do `setup`:

```rust
                feed: Mutex::new(Default::default()),
                changelog: launcher_core::feeds::changelog::Cache::new(),
```

E no `generate_handler!`, depois de `commands::logout`:

```rust
            commands::server_status,
            commands::load_news,
            commands::poll_feed,
            commands::mark_feed_seen,
            commands::load_changelog,
            commands::open_external,
```

- [ ] **Step 5: Rodar**

Run: `$C test --workspace` e `$C clippy --workspace --all-targets -- -D warnings`.
Expected: tudo passa, sem avisos.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core src-tauri
git commit -m "feat(tauri): comandos de status, notícias, notificações e changelog" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Interface

**Files:**
- Modify: `ui/src/backend/tauri.ts`

- [ ] **Step 1: Trocar a simulação**

No comentário do topo, trocar a linha da Fase 2b para dizer que a Fase 2c trouxe status, notícias, notificações e changelog. Importar `Article`, `FeedItem` e `ChangelogRelease` de `./types` (junte aos imports existentes). No objeto devolvido por `createTauriBackend`, depois dos métodos de conta:

```ts
    async serverStatus(serverId) {
      try {
        return await invoke<{ online: number; max: number; pingMs: number } | null>('server_status', { serverId })
      } catch (e) {
        fail('server_status')(e)
        return null
      }
    },
    async news() {
      try {
        return await invoke<Article[] | null>('load_news')
      } catch (e) {
        fail('load_news')(e)
        return null
      }
    },
    async pollFeed() {
      try {
        return await invoke<FeedItem[]>('poll_feed')
      } catch (e) {
        fail('poll_feed')(e)
        return []
      }
    },
    markFeedSeen(ids) {
      enqueue(() => invoke('mark_feed_seen', { ids })).catch(fail('mark_feed_seen'))
    },
    async changelog() {
      try {
        return await invoke<ChangelogRelease | null>('load_changelog')
      } catch (e) {
        fail('load_changelog')(e)
        return null
      }
    },
    openExternal(url) {
      invoke('open_external', { url }).catch(fail('open_external'))
    },
```

- [ ] **Step 2: Build**

Run: `npm --prefix ui run build`
Expected: passa (tsc, i18n, vite).

- [ ] **Step 3: Commit**

```bash
git add ui/src/backend/tauri.ts
git commit -m "feat(ui): status, notícias, notificações e changelog vindos do Rust" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: Verificação

- [ ] **Step 1: Testes, lint e rede**

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `npm --prefix ui run build`, e com rede `cargo test -p launcher-core -- --ignored` (feeds de verdade sem descartes; status de `jogar.oblyvium.com.br` pelo SRV).
Expected: tudo passa.

- [ ] **Step 2: Retrato da pasta de dados antes**

```powershell
Get-ChildItem "$env:APPDATA\.OblyviumLauncher" -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTime -Maximum | Select-Object Count, Maximum
```

- [ ] **Step 3: Conferência na janela (pelo jogador)**

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"; $env:OBLYVIUM_CONFIG_DIR = "$env:TEMP\oblyvium-tauri-2c"; npx tauri dev
```

Com a 5.x aberta ao lado para comparar:

1. Início: o card do servidor mostra jogadores online/máximo e ping, perto do que a 5.x mostra.
2. Notícias: o `rss` da distribuição de hoje é um texto de exemplo, então as duas mostram "Não foi possível carregar as notícias agora."
3. Notificações: o sino abre sem erro (o feed do site está vazio hoje).
4. Configurações: a versão de teste (0.1.0) não tem notas no changelog; a área fica como na 5.x quando não há notas.
5. Configurações → botões do repositório e de issues abrem no navegador do sistema.

- [ ] **Step 4: Retrato da pasta de dados depois**

Mesmo comando do Step 2: `Count` e `Maximum` iguais. Apagar a pasta temporária: `Remove-Item -Recurse -Force "$env:TEMP\oblyvium-tauri-2c"`.

- [ ] **Step 5: Registrar o resultado**

No fim de `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`:

```markdown
## Fase 2c (status, notícias, notificações, changelog)

- `cargo test --workspace`: <N> passaram; testes de rede (`--ignored`): <resultado>; clippy sem avisos; build da interface sem erro.
- Conferência na janela: <resultado de cada item>.
- Pasta de dados: mesma contagem e mesma data de alteração antes e depois.
- Diferenças da 5.x: datas do RSS só em RFC 2822/ISO; o ping limita o pacote a 1 MiB em vez de 5 leituras; quem espera uma leitura do changelog que falhou tenta de novo.
```

```bash
git add docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md
git commit -m "docs: resultado da Fase 2c" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
