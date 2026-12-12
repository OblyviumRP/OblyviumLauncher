//! Teste de rede até o servidor e envio do relatório (porta de `networkCheck`, `networkFile` e `send` da 5.x).
use super::{ReportFile, System};
use futures_util::future::BoxFuture;
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::time::timeout;

const CRASH_DEFAULT: &str = "https://api.oblyvium.com.br/api/launcher/crash";
const SITE_URL: &str = "https://api.oblyvium.com.br";
const TCP_ATTEMPTS: usize = 4;
const TCP_TIMEOUT: Duration = Duration::from_millis(1500);
const STATUS_LIMIT: Duration = Duration::from_secs(5);
const SITE_TIMEOUT: Duration = Duration::from_secs(4);
const SRV_TIMEOUT: Duration = Duration::from_secs(2);
const SEND_TIMEOUT: Duration = Duration::from_secs(30);
const SEND_FALLBACK: &str = "Não foi possível enviar o relatório. Confira a internet e tente de novo.";

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub ok: bool,
    pub ms: u64,
    pub error: Option<String>,
}

type Srv<'a> = Box<dyn Fn(&str) -> BoxFuture<'a, Option<(String, u16)>> + Send + Sync + 'a>;
type Lookup<'a> = Box<dyn Fn(&str) -> BoxFuture<'a, Result<Vec<String>, String>> + Send + Sync + 'a>;
type Connect<'a> = Box<dyn Fn(&str, u16) -> BoxFuture<'a, Probe> + Send + Sync + 'a>;
type Status<'a> = Box<dyn Fn(&str, u16) -> BoxFuture<'a, Result<Value, String>> + Send + Sync + 'a>;
type Site<'a> = Box<dyn Fn() -> BoxFuture<'a, Result<(), String>> + Send + Sync + 'a>;

pub struct Checks<'a> {
    pub srv: Srv<'a>,
    pub lookup: Lookup<'a>,
    pub connect: Connect<'a>,
    pub status: Status<'a>,
    pub site: Site<'a>,
}

impl<'a> Checks<'a> {
    pub fn live(client: &'a Client) -> Self {
        Checks {
            srv: Box::new(|h| {
                let h = h.to_string();
                // Um resolvedor quebrado não pode segurar o relatório: sem resposta em 2 s, sem registro SRV.
                Box::pin(async move { timeout(SRV_TIMEOUT, crate::status::srv(&h)).await.ok().flatten() })
            }),
            lookup: Box::new(|h| {
                let h = h.to_string();
                Box::pin(async move {
                    // Sem prazo, o resolvedor do Windows segura a tela por dezenas de segundos.
                    let found = timeout(SRV_TIMEOUT, tokio::net::lookup_host((h.as_str(), 0)))
                        .await
                        .map_err(|_| "tempo esgotado".to_string())?
                        .map_err(|e| e.to_string())?;
                    Ok(found.map(|a| a.ip().to_string()).collect())
                })
            }),
            connect: Box::new(|h, p| {
                let h = h.to_string();
                Box::pin(async move {
                    let started = Instant::now();
                    let error = match timeout(TCP_TIMEOUT, TcpStream::connect((h.as_str(), p))).await {
                        Ok(Ok(_)) => None,
                        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Some("ECONNREFUSED".to_string()),
                        Ok(Err(e)) => Some(e.to_string()),
                        Err(_) => Some("tempo esgotado".to_string()),
                    };
                    Probe { ok: error.is_none(), ms: started.elapsed().as_millis() as u64, error }
                })
            }),
            status: Box::new(|h, p| {
                let h = h.to_string();
                Box::pin(async move { crate::status::ping(&h, p, STATUS_LIMIT).await })
            }),
            site: Box::new(move || {
                Box::pin(async move {
                    // Qualquer resposta HTTP conta: só falha de conexão ou tempo é falha.
                    let sent = client.head(SITE_URL).timeout(SITE_TIMEOUT).send().await;
                    sent.map(|_| ()).map_err(|e| if e.is_timeout() { "tempo esgotado".to_string() } else { e.to_string() })
                })
            }),
        }
    }
}

/// Resultado medido de uma checagem; o erro vai cortado em 120 caracteres como na 5.x.
async fn measure<T>(fut: impl std::future::Future<Output = Result<T, String>>) -> (Result<T, String>, u64) {
    let started = Instant::now();
    let r = fut.await.map_err(|e| e.chars().take(120).collect::<String>());
    (r, started.elapsed().as_millis() as u64)
}

pub async fn network_check(host: &str, port: u16, checks: &Checks<'_>) -> String {
    let at = crate::config::profiles::now_iso();
    let address = format!("{host}:{port}");
    let (mut host, mut port) = (host.to_string(), port);
    // Sem porta no endereço o Minecraft segue o SRV.
    if port == 25565 {
        if let Some((h, p)) = (checks.srv)(&host).await {
            host = h;
            port = p;
        }
    }
    let (dns, dns_ms) = measure((checks.lookup)(&host)).await;
    let tcp_run = async {
        let mut out = Vec::new();
        for _ in 0..TCP_ATTEMPTS {
            out.push((checks.connect)(&host, port).await);
        }
        out
    };
    let ping = measure(async { timeout(STATUS_LIMIT, (checks.status)(&host, port)).await.unwrap_or_else(|_| Err("tempo esgotado".into())) });
    let (tcp, (ping, ping_ms), (web, web_ms)) = tokio::join!(tcp_run, ping, measure((checks.site)()));

    let target = format!("{host}:{port}");
    let mut lines = vec![format!("Teste de rede em {at} até {address}") + &if address == target { String::new() } else { format!(" (SRV: {target})") }];
    lines.push(match dns {
        Ok(a) => format!("DNS: {} ({dns_ms} ms)", a.join(", ")),
        Err(e) => format!("DNS: falhou ({e})"),
    });
    let okms: Vec<String> = tcp.iter().filter(|t| t.ok).map(|t| t.ms.to_string()).collect();
    lines.push(format!("TCP no proxy: {}/{} conectaram", okms.len(), tcp.len()) + &if okms.is_empty() { String::new() } else { format!(", {} ms", okms.join(" / ")) });
    for t in tcp.iter().filter(|t| !t.ok) {
        lines.push(format!("  falha: {}", t.error.as_deref().unwrap_or("")));
    }
    lines.push(match ping {
        Ok(v) => {
            let online = v["players"]["online"].as_i64().map_or("?".to_string(), |n| n.to_string());
            let version = v["version"]["name"].as_str().unwrap_or("?");
            format!("Ping de status do Minecraft: {ping_ms} ms, {online} online, versão {version}")
        }
        Err(e) => format!("Ping de status do Minecraft: falhou ({e})"),
    });
    lines.push(match web {
        Ok(()) => format!("Site (api.oblyvium.com.br): respondeu em {web_ms} ms"),
        Err(e) => format!("Site (api.oblyvium.com.br): falhou ({e})"),
    });
    lines.join("\n") + "\n"
}

#[derive(Serialize, Clone, Debug)]
pub struct Sent {
    pub nick: String,
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(rename = "exitCode")]
    pub exit_code: i32,
    pub description: String,
    pub system: System,
    pub files: Vec<ReportFile>,
}

pub fn crash_url() -> String {
    std::env::var("OBLYVIUM_CRASH_URL").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| CRASH_DEFAULT.to_string())
}

pub async fn send(c: &Client, url: &str, version: &str, s: &Sent) -> Result<(), String> {
    let mut body = serde_json::to_value(s).map_err(|e| e.to_string())?;
    body["launcherVersion"] = Value::String(version.to_string());
    let sent = c
        .post(url)
        .header("user-agent", format!("OblyviumRP/OblyviumLauncher/{version}"))
        .timeout(SEND_TIMEOUT)
        .json(&body)
        .send()
        .await;
    let Ok(res) = sent else { return Err(SEND_FALLBACK.into()) };
    if res.status().is_success() {
        return Ok(());
    }
    let message = res.json::<Value>().await.ok().and_then(|v| v["error"]["message"].as_str().map(String::from));
    Err(message.unwrap_or_else(|| SEND_FALLBACK.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;
    use crate::testserver::{dead_base, serve_routes, Route};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn fake<'a>(srv_calls: Arc<AtomicUsize>) -> Checks<'a> {
        let tcp = Arc::new(AtomicUsize::new(0));
        Checks {
            srv: Box::new(move |_| {
                srv_calls.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Some(("mc.x".to_string(), 25570)) })
            }),
            lookup: Box::new(|_| Box::pin(async { Ok(vec!["1.2.3.4".to_string()]) })),
            connect: Box::new(move |_, _| {
                let n = tcp.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move {
                    if n == 2 {
                        Probe { ok: false, ms: 0, error: Some("ECONNREFUSED".into()) }
                    } else {
                        Probe { ok: true, ms: 10, error: None }
                    }
                })
            }),
            status: Box::new(|_, _| Box::pin(async { Ok(json!({"players":{"online":5},"version":{"name":"1.21"}})) })),
            site: Box::new(|| Box::pin(async { Err("tempo esgotado".to_string()) })),
        }
    }

    fn strip_ms(s: &str) -> String {
        let iso = Regex::new(r"\d{4}-\d\d-\d\dT[\d:.]+Z").unwrap();
        let ms = Regex::new(r"\d+(?: / \d+)* ms").unwrap();
        ms.replace_all(&iso.replace_all(s, "<iso>"), "<ms>").into_owned()
    }

    #[tokio::test]
    async fn network_file_follows_the_5x() {
        let calls = Arc::new(AtomicUsize::new(0));
        let out = network_check("jogar.x", 25565, &fake(calls.clone())).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            strip_ms(&out),
            "Teste de rede em <iso> até jogar.x:25565 (SRV: mc.x:25570)\n\
             DNS: 1.2.3.4 (<ms>)\n\
             TCP no proxy: 3/4 conectaram, <ms>\n\
             \x20 falha: ECONNREFUSED\n\
             Ping de status do Minecraft: <ms>, 5 online, versão 1.21\n\
             Site (api.oblyvium.com.br): falhou (tempo esgotado)\n"
        );
        assert!(out.contains("3/4 conectaram, 10 / 10 / 10 ms"));
    }

    #[tokio::test]
    async fn srv_is_skipped_off_the_default_port() {
        let calls = Arc::new(AtomicUsize::new(0));
        let out = network_check("jogar.x", 25570, &fake(calls.clone())).await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(out.lines().next().unwrap().ends_with("até jogar.x:25570"));
    }

    fn sent() -> Sent {
        Sent {
            nick: "Steve".into(),
            server_id: "main".into(),
            exit_code: 1,
            description: "d".into(),
            system: System { os: "o".into(), java: "j".into(), total_ram_mb: 1, max_ram_mb: 1, mods: vec![], gpus: vec![] },
            files: vec![],
        }
    }

    #[tokio::test]
    async fn send_posts_the_5x_body() {
        let c = crate::download::client("6.0.0").unwrap();
        let ok = serve_routes(vec![Route::new("/crash", 200, "{}")]);
        send(&c, &format!("{}/crash", ok.base), "6.0.0", &sent()).await.unwrap();
        let req = ok.requests().pop().unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.headers["user-agent"], "OblyviumRP/OblyviumLauncher/6.0.0");
        let body: Value = serde_json::from_str(&req.body).unwrap();
        assert_eq!(body["launcherVersion"], "6.0.0");
        assert_eq!(body["exitCode"], 1);
        assert_eq!(body["serverId"], "main");

        let big = serve_routes(vec![Route::new("/crash", 400, r#"{"error":{"message":"Muito grande"}}"#)]);
        assert_eq!(send(&c, &format!("{}/crash", big.base), "6.0.0", &sent()).await, Err("Muito grande".to_string()));
        let boom = serve_routes(vec![Route::new("/crash", 500, "")]);
        assert_eq!(send(&c, &format!("{}/crash", boom.base), "6.0.0", &sent()).await, Err(SEND_FALLBACK.to_string()));
        assert_eq!(send(&c, &format!("{}/crash", dead_base()), "6.0.0", &sent()).await, Err(SEND_FALLBACK.to_string()));
    }
}
