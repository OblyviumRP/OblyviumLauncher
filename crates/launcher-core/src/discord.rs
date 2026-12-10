//! Status no Discord (`discordwrapper.js` da 5.x, com o `discord-rpc-patch`): uma conexão com o cliente do Discord
//! pelo IPC local, numa thread só dela, e quem chama nunca espera o Discord. Sem Discord aberto, a próxima mudança
//! de status tenta de novo.

use serde_json::{json, Map, Value};
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
/// Maior quadro aceito do Discord (o READY tem o usuário; 1 MB sobra).
const MAX_FRAME: usize = 1 << 20;

/// A conexão com o Discord (pipe no Windows, socket fora dele; nos testes, uma falsa).
pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// O texto de um valor como o JavaScript poria num template (`${shortId}`).
fn js_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "undefined".into(),
        other => other.to_string(),
    }
}

/// `setPresence`: o `clientId` e a atividade a partir do `discord` da distribuição e do servidor. `None` sem
/// `clientId` ou sem o `discord` do servidor (a 5.x desliga o status nesses casos).
pub fn activity(distro: &Value, server: &Value, details: &str) -> Option<(String, Value)> {
    let id = match &distro["clientId"] {
        Value::Null => return None,
        v => js_text(v),
    };
    if server.is_null() {
        return None;
    }
    // Sem a imagem, o campo fica de fora (o JSON.stringify da 5.x tira os `undefined`).
    let mut assets = Map::new();
    for (to, from) in [
        ("large_image", &server["largeImageKey"]),
        ("large_text", &server["largeImageText"]),
        ("small_image", &distro["smallImageKey"]),
        ("small_text", &distro["smallImageText"]),
    ] {
        if !from.is_null() {
            assets.insert(to.into(), from.clone());
        }
    }
    let state = format!("Servidor: {}", js_text(&server["shortId"]));
    Some((id, json!({ "details": details, "state": state, "assets": assets, "instance": false })))
}

/// O que a thread do Discord recebe.
enum Cmd {
    /// `setPresence`: `reset` recomeça o tempo de jogo.
    Set { client_id: String, activity: Value, reset: bool },
    /// `updateDetails`: só a primeira linha; sem status, nada.
    Details(String),
    /// `shutdownRPC`: apaga o status e esquece.
    Clear,
}

/// O status do Discord. Clonar não abre outra conexão.
#[derive(Clone)]
pub struct Discord {
    tx: mpsc::Sender<Cmd>,
}

impl Discord {
    /// Abre a thread do Discord; ela fecha quando o último `Discord` sai.
    pub fn start() -> Discord {
        let (tx, rx) = mpsc::channel();
        let now = || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        std::thread::spawn(move || run(rx, &connect, &now, std::process::id()));
        Discord { tx }
    }

    pub fn set(&self, client_id: String, activity: Value, reset_timer: bool) {
        let _ = self.tx.send(Cmd::Set { client_id, activity, reset: reset_timer });
    }

    pub fn details(&self, details: &str) {
        let _ = self.tx.send(Cmd::Details(details.into()));
    }

    pub fn clear(&self) {
        let _ = self.tx.send(Cmd::Clear);
    }
}

fn frame(op: u32, body: &Value) -> Vec<u8> {
    let json = body.to_string();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend(op.to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(json.as_bytes());
    out
}

fn read_frame(r: &mut dyn Read) -> io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[..4].try_into().expect("4 bytes"));
    let len = u32::from_le_bytes(head[4..].try_into().expect("4 bytes")) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::other("quadro do Discord grande demais"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

fn handshake(s: &mut dyn Stream, client_id: &str) -> io::Result<()> {
    s.write_all(&frame(HANDSHAKE, &json!({ "v": 1, "client_id": client_id })))?;
    read_frame(s).map(|_| ())
}

fn send(s: &mut dyn Stream, pid: u32, activity: Option<&Value>, nonce: u64) -> io::Result<()> {
    let body = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": pid, "activity": activity }, "nonce": nonce.to_string() });
    s.write_all(&frame(FRAME, &body))?;
    read_frame(s).map(|_| ())
}

/// O laço da thread: guarda a atividade e o tempo, conecta quando precisa e manda cada mudança.
fn run(cmds: impl IntoIterator<Item = Cmd>, connect: &dyn Fn() -> Option<Box<dyn Stream>>, now: &dyn Fn() -> i64, pid: u32) {
    let mut conn: Option<Box<dyn Stream>> = None;
    let mut client: Option<String> = None;
    let mut current: Option<Value> = None;
    let mut nonce = 0u64;
    let close = |conn: &mut Option<Box<dyn Stream>>, nonce: &mut u64| {
        if let Some(mut s) = conn.take() {
            *nonce += 1;
            let _ = send(s.as_mut(), pid, None, *nonce);
        }
    };
    for cmd in cmds {
        match cmd {
            Cmd::Set { client_id, mut activity, reset } => {
                let kept = current.as_ref().and_then(|a| a["timestamps"]["start"].as_i64()).filter(|_| !reset);
                activity["timestamps"] = json!({ "start": kept.unwrap_or_else(now) });
                current = Some(activity);
                if client.as_deref() != Some(client_id.as_str()) {
                    close(&mut conn, &mut nonce);
                    client = Some(client_id);
                }
            }
            Cmd::Details(d) => match current.as_mut() {
                Some(a) => a["details"] = d.into(),
                None => continue,
            },
            Cmd::Clear => {
                close(&mut conn, &mut nonce);
                client = None;
                current = None;
                continue;
            }
        }
        if conn.is_none() {
            conn = client.as_deref().and_then(|id| {
                let mut s = connect()?;
                handshake(s.as_mut(), id).ok()?;
                Some(s)
            });
        }
        if let (Some(s), Some(a)) = (conn.as_mut(), current.as_ref()) {
            nonce += 1;
            if send(s.as_mut(), pid, Some(a), nonce).is_err() {
                conn = None;
            }
        }
    }
}

/// O cliente do Discord escuta em `discord-ipc-0` a `discord-ipc-9`.
#[cfg(windows)]
fn connect() -> Option<Box<dyn Stream>> {
    (0..10).find_map(|i| {
        let pipe = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\?\pipe\discord-ipc-{i}")).ok()?;
        Some(Box::new(pipe) as Box<dyn Stream>)
    })
}

#[cfg(unix)]
fn connect() -> Option<Box<dyn Stream>> {
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(std::env::var_os).unwrap_or_else(|| "/tmp".into());
    (0..10).find_map(|i| {
        let s = std::os::unix::net::UnixStream::connect(std::path::Path::new(&dir).join(format!("discord-ipc-{i}"))).ok()?;
        Some(Box::new(s) as Box<dyn Stream>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::{Arc, Mutex};

    /// Conexão falsa: responde a tudo com um quadro vazio e guarda o que o launcher mandou.
    struct Fake {
        replies: io::Cursor<Vec<u8>>,
        sent: Arc<Mutex<Vec<u8>>>,
    }

    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.replies.read(b)
        }
    }

    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.sent.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn fake(sent: &Arc<Mutex<Vec<u8>>>) -> Box<dyn Stream> {
        let mut replies = Vec::new();
        for _ in 0..20 {
            replies.extend(frame(FRAME, &json!({})));
        }
        Box::new(Fake { replies: io::Cursor::new(replies), sent: sent.clone() })
    }

    /// Os quadros mandados: (opcode, json).
    fn frames(sent: &Arc<Mutex<Vec<u8>>>) -> Vec<(u32, Value)> {
        let bytes = sent.lock().unwrap().clone();
        let mut r = io::Cursor::new(bytes);
        let mut out = Vec::new();
        while (r.position() as usize) < r.get_ref().len() {
            out.push(read_frame(&mut r).unwrap());
        }
        out
    }

    fn distro() -> Value {
        json!({ "clientId": "123", "smallImageKey": "pequena", "smallImageText": "Oblyvium" })
    }

    fn server() -> Value {
        json!({ "shortId": "RP", "largeImageKey": "grande", "largeImageText": "Reino" })
    }

    fn set(details: &str, reset: bool) -> Cmd {
        let (client_id, activity) = activity(&distro(), &server(), details).unwrap();
        Cmd::Set { client_id, activity, reset }
    }

    #[test]
    fn activity_has_the_5x_fields_and_drops_the_missing_images() {
        let (id, a) = activity(&distro(), &server(), "No launcher").unwrap();
        assert_eq!(id, "123");
        assert_eq!(
            a,
            json!({
                "details": "No launcher",
                "state": "Servidor: RP",
                "assets": { "large_image": "grande", "large_text": "Reino", "small_image": "pequena", "small_text": "Oblyvium" },
                "instance": false
            })
        );
        let (_, a) = activity(&json!({ "clientId": "123" }), &json!({ "shortId": "RP" }), "x").unwrap();
        assert_eq!(a["assets"], json!({}));
        assert!(activity(&json!({}), &server(), "x").is_none(), "sem clientId a 5.x desliga o status");
        assert!(activity(&distro(), &Value::Null, "x").is_none(), "sem o discord do servidor também");
    }

    #[test]
    fn handshakes_once_then_sets_and_updates_the_details() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let connects = Cell::new(0);
        let connect = || {
            connects.set(connects.get() + 1);
            Some(fake(&sent))
        };
        run(vec![set("No launcher", true), Cmd::Details("Carregando jogo..".into())], &connect, &|| 1000, 42);
        assert_eq!(connects.get(), 1);
        let f = frames(&sent);
        assert_eq!(f[0], (HANDSHAKE, json!({ "v": 1, "client_id": "123" })));
        assert_eq!(f[1].0, FRAME);
        assert_eq!(f[1].1["cmd"], "SET_ACTIVITY");
        assert_eq!(f[1].1["args"]["pid"], 42);
        assert_eq!(f[1].1["args"]["activity"]["details"], "No launcher");
        assert_eq!(f[1].1["args"]["activity"]["timestamps"], json!({ "start": 1000 }));
        assert_eq!(f[2].1["args"]["activity"]["details"], "Carregando jogo..");
        assert_ne!(f[1].1["nonce"], f[2].1["nonce"]);
        assert_eq!(f.len(), 3);
    }

    #[test]
    fn timer_stays_unless_reset_and_restarts_after_clear() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let clock = Cell::new(0);
        let now = || {
            clock.set(clock.get() + 1);
            clock.get()
        };
        let connect = || Some(fake(&sent));
        run(vec![set("a", true), set("b", false), set("c", true), Cmd::Clear, set("d", false)], &connect, &now, 1);
        let starts: Vec<Value> = frames(&sent)
            .into_iter()
            .filter(|(op, v)| *op == FRAME && !v["args"]["activity"].is_null())
            .map(|(_, v)| v["args"]["activity"]["timestamps"]["start"].clone())
            .collect();
        assert_eq!(starts, [json!(1), json!(1), json!(2), json!(3)]);
    }

    #[test]
    fn tries_again_when_discord_was_closed() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let open = Cell::new(false);
        let connect = || {
            let ok = open.get();
            open.set(true);
            ok.then(|| fake(&sent))
        };
        run(vec![set("a", true), Cmd::Details("b".into())], &connect, &|| 1, 1);
        let f = frames(&sent);
        assert_eq!(f[0].0, HANDSHAKE);
        assert_eq!(f[1].1["args"]["activity"]["details"], "b");
        assert_eq!(f.len(), 2);
    }

    #[test]
    fn clear_sends_an_empty_activity_and_forgets_it() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let connect = || Some(fake(&sent));
        run(vec![set("a", true), Cmd::Clear, Cmd::Details("b".into())], &connect, &|| 1, 1);
        let f = frames(&sent);
        assert_eq!(f.len(), 3);
        assert!(f[2].1["args"]["activity"].is_null());
    }

    #[test]
    fn a_new_client_id_reconnects() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let connects = Cell::new(0);
        let connect = || {
            connects.set(connects.get() + 1);
            Some(fake(&sent))
        };
        let (_, a) = activity(&distro(), &server(), "x").unwrap();
        run(vec![set("a", true), Cmd::Set { client_id: "999".into(), activity: a, reset: false }], &connect, &|| 1, 1);
        assert_eq!(connects.get(), 2);
        let handshakes: Vec<Value> = frames(&sent).into_iter().filter(|(op, _)| *op == HANDSHAKE).map(|(_, v)| v).collect();
        assert_eq!(handshakes, [json!({ "v": 1, "client_id": "123" }), json!({ "v": 1, "client_id": "999" })]);
    }
}
