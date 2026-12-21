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
const TOTAL: Duration = Duration::from_secs(15);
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
pub(crate) async fn srv(host: &str) -> Option<(String, u16)> {
    let resolver = hickory_resolver::Resolver::builder_tokio().ok()?.build().ok()?;
    let lookup = resolver.srv_lookup(format!("_minecraft._tcp.{host}")).await.ok()?;
    let srv = lookup.answers().iter().find_map(|r| match &r.data {
        hickory_resolver::proto::rr::RData::SRV(srv) => Some(srv),
        _ => None,
    })?;
    Some((srv.target.to_utf8().trim_end_matches('.').to_string(), srv.port))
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
    // Prazo total (SRV + conexão + leituras): um servidor que manda um byte por vez não segura o card.
    timeout(TOTAL, status_inner(address)).await.ok()?
}

async fn status_inner(address: &str) -> Option<Status> {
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

/// O status público do site: sabe de manutenção e reinício, que o ping (respondido pelo proxy) não mostra.
pub const SITE_URL: &str = "https://oblyvium.com.br/api/public/status";
const SITE_STATES: [&str; 5] = ["online", "starting", "restarting", "maintenance", "offline"];
const MAX_SITE_SERVERS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteServer {
    pub name: String,
    pub state: String,
    /// O site mediu o servidor instável no último minuto.
    pub unstable: bool,
    pub message: Option<String>,
    pub expected_back_at: Option<i64>,
}

fn short_text(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?.trim();
    (!s.is_empty()).then(|| s.chars().take(max).collect())
}

fn parse_site(data: &Value) -> Vec<SiteServer> {
    let list = data["servers"].as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .filter_map(|s| {
            Some(SiteServer {
                name: short_text(&s["name"], 40)?,
                state: s["state"].as_str().filter(|x| SITE_STATES.contains(x))?.to_string(),
                unstable: s["health"] == "unstable",
                message: short_text(&s["maintenance"]["message"], 200),
                expected_back_at: s["maintenance"]["expectedBackAt"].as_i64().filter(|n| *n > 0),
            })
        })
        .take(MAX_SITE_SERVERS)
        .collect()
}

/// Os servidores publicados no site; vazio se ele não responder (o ping continua valendo).
pub async fn site_status(client: &reqwest::Client, url: &str) -> Vec<SiteServer> {
    let read = async {
        let res = client.get(url).timeout(IDLE).send().await.ok()?.error_for_status().ok()?;
        // shortcut: lê o corpo inteiro; o endereço é o nosso site. Ler em partes se isso mudar.
        res.json::<Value>().await.ok()
    };
    read.await.map(|v| parse_site(&v)).unwrap_or_default()
}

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
    async fn site_status_keeps_only_valid_servers_and_survives_errors() {
        let body = serde_json::json!({ "updatedAt": 1, "servers": [
            { "name": " Oblyvium ", "state": "maintenance", "players": 0, "health": null, "maintenance": { "message": "mapa novo", "expectedBackAt": 1_797_900_000_000i64 } },
            { "name": "Arena", "state": "online", "players": 4, "health": "unstable" },
            { "name": "Estranho", "state": "explodiu" },
            { "state": "online" }
        ]});
        let s = crate::testserver::serve(&[("/ok", 200, &body.to_string()), ("/quebrado", 200, "<html>"), ("/fora", 503, "{}")]);
        let c = reqwest::Client::new();
        let got = site_status(&c, &format!("{}/ok", s.base)).await;
        assert_eq!(got.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Oblyvium", "Arena"]);
        assert_eq!((got[0].message.as_deref(), got[0].expected_back_at), (Some("mapa novo"), Some(1_797_900_000_000)));
        assert!(got[1].unstable && !got[0].unstable);
        assert!(site_status(&c, &format!("{}/quebrado", s.base)).await.is_empty());
        assert!(site_status(&c, &format!("{}/fora", s.base)).await.is_empty());
    }

    #[tokio::test]
    #[ignore = "rede: DNS e servidor de verdade"]
    async fn live_server_answers_through_srv() {
        let s = server_status("jogar.oblyvium.com.br").await.expect("sem status");
        assert!(s.max > 0);
    }
}
