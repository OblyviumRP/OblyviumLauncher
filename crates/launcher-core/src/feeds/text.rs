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
