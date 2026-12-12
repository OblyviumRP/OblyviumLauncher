//! Compartilhar log pelo mclo.gs (`POST /1/log` com o campo `content`; volta `{success, url}` ou `{success, error}`).

use crate::crash::text::Redactor;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

pub const API: &str = "https://api.mclo.gs";
/// Limites da API do mclo.gs (10 MiB e 25 mil linhas); acima disso ela corta ou recusa.
const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_LINES: usize = 25_000;

static CLIENT_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(--clientToken[\s=]+)\S+").unwrap());

/// Tokens das contas e `--accessToken`/`--clientToken` viram `[oculto]`; a pasta do usuário vira `~`.
pub fn clean(text: &str, redactor: &Redactor) -> String {
    let out = redactor.redact(text).replace("%USERPROFILE%", "~");
    CLIENT_TOKEN.replace_all(&out, "${1}[oculto]").into_owned()
}

/// As últimas linhas que cabem nos limites do mclo.gs (o fim do log é o que importa para achar o erro).
pub fn tail(text: &str) -> &str {
    let by_lines = text.rmatch_indices('\n').nth(MAX_LINES - 1).map_or(0, |(i, _)| i + 1);
    let by_bytes = text.len().saturating_sub(MAX_BYTES);
    if by_bytes <= by_lines {
        return &text[by_lines..];
    }
    // Corte por tamanho: começa na linha seguinte, para não mandar meia linha.
    // Busca nos bytes: `by_bytes` pode cair no meio de um caractere, e '\n' nunca está dentro de um.
    let start = text.as_bytes()[by_bytes..].iter().position(|&b| b == b'\n').map_or(text.len(), |i| by_bytes + i + 1);
    &text[start..]
}

pub async fn upload(client: &reqwest::Client, base: &str, text: &str) -> Result<String, String> {
    let res = client
        .post(format!("{base}/1/log"))
        .form(&[("content", tail(text))])
        .send()
        .await
        .map_err(|e| format!("Sem conexão com o mclo.gs: {e}"))?;
    let body: Value = res.json().await.map_err(|e| format!("Resposta inválida do mclo.gs: {e}"))?;
    match (body["success"].as_bool(), body["url"].as_str()) {
        (Some(true), Some(url)) if url.starts_with("https://mclo.gs/") => Ok(url.to_string()),
        _ => Err(body["error"].as_str().unwrap_or("O mclo.gs recusou o log.").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::serve;

    #[test]
    fn clean_hides_tokens_and_the_user_folder() {
        let r = Redactor::new(&["tokendaconta123".into()], Some(r"C:\Users\Erick"), Some("Erick"));
        let log = r"--accessToken tokendaconta123 --clientToken abc123 C:\Users\Erick\AppData\x Nick";
        assert_eq!(clean(log, &r), r"--accessToken [oculto] --clientToken [oculto] ~\AppData\x Nick");
    }

    #[test]
    fn tail_keeps_the_end_of_a_long_log() {
        let small = "a\nb\nc";
        assert_eq!(tail(small), small);
        let long: String = (0..MAX_LINES + 10).map(|i| format!("{i}\n")).collect();
        let cut = tail(&long);
        assert!(cut.lines().count() < MAX_LINES && cut.ends_with(&format!("{}\n", MAX_LINES + 9)));
        assert!(cut.starts_with(char::is_numeric), "começa no início de uma linha");
        let wide = "é".repeat(MAX_BYTES) + "\nfim";
        assert_eq!(tail(&wide), "fim", "corte por tamanho cai numa linha inteira, nunca no meio de um caractere");
        let odd = "é".repeat(MAX_BYTES) + "\nfim!";
        assert_eq!(tail(&odd), "fim!", "corte em posição ímpar, no meio de um 'é'");
    }

    #[tokio::test]
    async fn upload_returns_the_link_or_the_error() {
        let ok = serve(&[("/1/log", 200, r#"{"success":true,"id":"abc","url":"https://mclo.gs/abc"}"#)]);
        let client = reqwest::Client::new();
        assert_eq!(upload(&client, &ok.base, "linha").await.as_deref(), Ok("https://mclo.gs/abc"));
        assert_eq!(ok.requests()[0].body, "content=linha");
        let bad = serve(&[("/1/log", 400, r#"{"success":false,"error":"Required POST argument 'content' is empty."}"#)]);
        assert_eq!(upload(&client, &bad.base, "").await, Err("Required POST argument 'content' is empty.".into()));
        let other = serve(&[("/1/log", 200, r#"{"success":true,"url":"https://evil.example/x"}"#)]);
        assert!(upload(&client, &other.base, "x").await.is_err(), "link de outro site não vai para o jogador");
    }
}
