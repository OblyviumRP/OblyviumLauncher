//! Ticket de entrada do VAC (`vac.js` da 5.x) e o que o Jogar faz quando o site falha (o trecho do ticket no
//! `launch()` do launchservice). O proxy confere o ticket sozinho: o último emitido, guardado em disco, serve para
//! jogar com o site fora do ar.

use crate::config::vault;
use base64::alphabet::URL_SAFE;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::Engine;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// Endereço do ticket (o caminho antigo em oblyvium.com.br também funciona).
pub const URL: &str = "https://api.oblyvium.com.br/api/launcher/ticket";
/// Margem para o jogo abrir antes de o ticket da reserva vencer.
const MARGIN_MS: i64 = 10 * 60 * 1000;
const UNREACHABLE: &str = "Não foi possível falar com o Oblyvium agora. Tente de novo em instantes.";

/// `base64url` do Node: escreve sem `=` e lê com ou sem.
const B64: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// `OBLYVIUM_TICKET_URL` troca o endereço, como na 5.x.
pub fn url() -> String {
    std::env::var("OBLYVIUM_TICKET_URL").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| URL.into())
}

/// Ticket e chave que o mod do VAC lê do stdin do jogo, e a chave do conteúdo cifrado (`OBLYVIUM_CONTEUDO_CHAVE`).
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub ticket: String,
    pub key: String,
    pub content_key: Option<String>,
}

/// O stdin do jogo: `ticket\nkey\n`, ou nada sem ticket.
pub fn stdin(t: Option<&Saved>) -> String {
    t.map(|t| format!("{}\n{}\n", t.ticket, t.key)).unwrap_or_default()
}

/// `ticketFailure`: código e texto para o jogador.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

fn fail(code: &str, message: &str) -> Failure {
    Failure { code: code.into(), message: message.into() }
}

/// `status` `None`: não houve resposta HTTP (rede, tempo esgotado, desafio sem os campos).
pub fn failure(status: Option<u16>, body: Option<&Value>) -> Failure {
    let Some(status) = status else { return fail("REDE", UNREACHABLE) };
    let site = body.and_then(|b| b.get("error"));
    let code = site.and_then(|s| s["code"].as_str());
    match code {
        Some("LAUNCHER_DESATUALIZADO") => fail(
            "LAUNCHER_DESATUALIZADO",
            "Atualize o launcher para jogar. A atualização começa agora e o launcher reabre sozinho.",
        ),
        Some("FORBIDDEN") => fail("FORBIDDEN", "Entre de novo com a Microsoft para jogar."),
        _ => match site.and_then(|s| s["message"].as_str()).filter(|m| !m.is_empty()) {
            Some(message) if status < 500 => Failure {
                code: code.map_or_else(|| format!("HTTP_{status}"), String::from),
                message: message.into(),
            },
            _ => Failure { code: format!("HTTP_{status}"), message: UNREACHABLE.into() },
        },
    }
}

/// `proofData`: o nonce decodificado e os campos na ordem do site. A impressão da máquina saiu na 4.1.10: a linha
/// dela fica vazia.
pub fn proof_data(nonce: &str, nick: &str, kind: &str, launcher_version: &str) -> Option<Vec<u8>> {
    let mut data = B64.decode(nonce).ok()?;
    data.extend_from_slice(format!("\n{nick}\n{kind}\n\n{launcher_version}").as_bytes());
    Some(data)
}

/// `saveTicket`: `ticket`, `key` e a chave do conteúdo cifrada pelo sistema (ou nada dela), 0600 fora do Windows. Falha ao gravar só perde a reserva.
// shortcut: guarda só o último ticket; com várias contas, só a última que jogou tem reserva (igual à 5.x).
pub fn save(file: &Path, t: &Saved) {
    let mut body = json!({ "ticket": t.ticket, "key": t.key });
    if let Some(sealed) = t.content_key.as_deref().and_then(vault::seal_secret) {
        body["conteudo"] = sealed.into();
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut f) = options.open(file) {
        let _ = f.write_all(body.to_string().as_bytes());
    }
}

/// `cachedTicket`: a reserva vale para o mesmo nick (sem diferenciar maiúsculas), a mesma versão do launcher (outra
/// versão traz outro VAC, que o proxy recusa) e se ainda faltam mais de 10 minutos para vencer.
pub fn cached(file: &Path, nick: &str, version: &str, now_ms: i64) -> Option<Saved> {
    let saved: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let ticket = saved["ticket"].as_str()?;
    let payload: Value = serde_json::from_slice(&B64.decode(ticket.split('.').next()?).ok()?).ok()?;
    let valid = payload["nick"].as_str()?.to_lowercase() == nick.to_lowercase()
        && payload["lv"].as_str() == Some(version)
        && payload["exp"].as_f64()? * 1000.0 > (now_ms + MARGIN_MS) as f64;
    if !valid {
        return None;
    }
    let content_key = saved["conteudo"].as_str().and_then(vault::open_secret);
    Some(Saved { ticket: ticket.into(), key: saved["key"].as_str()?.into(), content_key })
}

/// Tempo de cada chamada ao site, como o `timeout: 15000` do got (sem nova tentativa).
const TIMEOUT: Duration = Duration::from_secs(15);

/// HMAC da prova com a chave da versão (`vac::prove`).
pub type Prove<'a> = dyn Fn(&[u8]) -> Option<[u8; 32]> + Sync + 'a;

/// O pedido. `prove` é a prova do VAC (`vac::prove`) quando o build tem a chave; sem ela o pedido vai sem desafio,
/// como a 5.x sem o `vac_release.node`.
pub struct Request<'a> {
    /// Conta da config (`displayName`, `type`, `accessToken`).
    pub account: &'a Value,
    /// Id do servidor e versão da distribuição; com um dos dois vazio, nenhum vai.
    pub modpack: Option<(&'a str, &'a str)>,
    pub launcher_version: &'a str,
    pub prove: Option<&'a Prove<'a>>,
}

/// POST com JSON. Devolve o status e o `data` da resposta; fora de 2xx, a falha com o corpo do site.
async fn post(client: &reqwest::Client, url: &str, version: &str, body: &Value) -> Result<(u16, Value), Failure> {
    let res = client
        .post(url)
        .header(reqwest::header::USER_AGENT, format!("OblyviumRP/OblyviumLauncher/{version}"))
        .json(body)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| failure(None, None))?;
    let status = res.status().as_u16();
    let bytes = res.bytes().await.map_err(|_| failure(None, None))?;
    let parsed = serde_json::from_slice::<Value>(&bytes).ok();
    if !(200..300).contains(&status) {
        return Err(failure(Some(status), parsed.as_ref()));
    }
    let parsed = parsed.ok_or_else(|| failure(Some(status), None))?;
    Ok((status, parsed["data"].clone()))
}

/// `requestTicket`: desafio e prova quando há chave, depois o ticket.
pub async fn request(client: &reqwest::Client, url: &str, r: &Request<'_>) -> Result<Saved, Failure> {
    let premium = r.account["type"].as_str() == Some("microsoft");
    let kind = if premium { "premium" } else { "pirate" };
    let nick = r.account["displayName"].as_str().unwrap_or_default();
    let mut body = json!({ "nick": nick, "type": kind });
    if let (true, Some(token)) = (premium, r.account.get("accessToken")) {
        body["accessToken"] = token.clone();
    }
    body["launcherVersion"] = r.launcher_version.into();
    if let Some((id, version)) = r.modpack.filter(|(id, version)| !id.is_empty() && !version.is_empty()) {
        body["modpack"] = id.into();
        body["modpackVersion"] = version.into();
    }
    if let Some(prove) = r.prove {
        let (_, data) = post(client, &format!("{url}/desafio"), r.launcher_version, &json!({})).await?;
        let (Some(id), Some(nonce)) = (data["id"].as_str(), data["nonce"].as_str()) else {
            return Err(failure(None, None));
        };
        body["desafio"] = id.into();
        let proof = proof_data(nonce, nick, kind, r.launcher_version).and_then(|d| prove(&d)).ok_or_else(|| failure(None, None))?;
        body["prova"] = B64.encode(proof).into();
    }
    let (status, data) = post(client, url, r.launcher_version, &body).await?;
    match (data["ticket"].as_str(), data["key"].as_str()) {
        (Some(ticket), Some(key)) => Ok(Saved {
            ticket: ticket.into(),
            key: key.into(),
            content_key: data["conteudo"].as_str().filter(|c| !c.is_empty()).map(String::from),
        }),
        _ => Err(failure(Some(status), None)),
    }
}

/// Resultado do ticket no Jogar.
#[derive(Debug, Clone, PartialEq)]
pub enum Obtained {
    /// Emitido agora (e gravado como reserva).
    Fresh(Saved),
    /// O site falhou e o jogo abre mesmo assim: com a reserva, ou sem ticket.
    Fallback { failure: Failure, ticket: Option<Saved> },
    /// O jogo não abre: mostrar `title` e `failure.message`.
    Refused { failure: Failure, title: &'static str },
}

/// O trecho do ticket no `launch()` da 5.x. Site fora do ar (rede ou 5xx): a reserva, se ainda vale. Outra falha:
/// recusa, menos em desenvolvimento (`dev`, o `process.defaultApp` da 5.x), que abre sem ticket. Com
/// `LAUNCHER_DESATUALIZADO` a casca também dispara a atualização (nos dois casos).
pub async fn obtain(client: &reqwest::Client, url: &str, file: &Path, r: &Request<'_>, dev: bool, now_ms: i64) -> Obtained {
    let failure = match request(client, url, r).await {
        Ok(t) => {
            save(file, &t);
            return Obtained::Fresh(t);
        }
        Err(f) => f,
    };
    if failure.code == "REDE" || failure.code.starts_with("HTTP_5") {
        let nick = r.account["displayName"].as_str().unwrap_or_default();
        let ticket = cached(file, nick, r.launcher_version, now_ms);
        return Obtained::Fallback { failure, ticket };
    }
    if dev {
        return Obtained::Fallback { failure, ticket: None };
    }
    let title = if failure.code == "LAUNCHER_DESATUALIZADO" { "Launcher desatualizado" } else { "Não foi possível entrar" };
    Obtained::Refused { failure, title }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 32 bytes 0x07 em base64url sem `=`, como o `Buffer.alloc(32, 7).toString('base64url')` do vac.test.js.
    const NONCE: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc";

    fn make(nick: &str, lv: &str, exp: i64) -> Saved {
        let payload = json!({ "nick": nick, "lv": lv, "exp": exp }).to_string();
        Saved { ticket: format!("{}.assinatura", B64.encode(payload)), key: "K".into(), content_key: None }
    }

    #[test]
    fn proof_data_has_the_nonce_and_the_fields_in_the_site_order() {
        let d = proof_data(NONCE, "Steve", "pirate", "4.2.0").unwrap();
        assert_eq!(&d[..32], &[7u8; 32]);
        assert_eq!(&d[32..], b"\nSteve\npirate\n\n4.2.0");
        assert_eq!(proof_data(&format!("{NONCE}="), "a", "b", "c").unwrap()[..32], [7u8; 32], "aceita com `=`");
        assert!(proof_data("não é base64", "a", "b", "c").is_none());
    }

    #[test]
    fn failure_becomes_a_reason_for_the_player() {
        let http = |status, error: Value| failure(Some(status), Some(&json!({ "error": error })));
        assert_eq!(failure(None, None), Failure { code: "REDE".into(), message: UNREACHABLE.into() });
        assert_eq!(http(426, json!({"code": "LAUNCHER_DESATUALIZADO", "message": "x"})).code, "LAUNCHER_DESATUALIZADO");
        assert_eq!(http(403, json!({"code": "FORBIDDEN", "message": "x"})).message, "Entre de novo com a Microsoft para jogar.");
        let limited = http(429, json!({"code": "RATE_LIMITED", "message": "Aguarde um minuto."}));
        assert_eq!((limited.code.as_str(), limited.message.as_str()), ("RATE_LIMITED", "Aguarde um minuto."));
        assert_eq!(failure(Some(502), None).code, "HTTP_502");
        let no_code = http(400, json!({"message": "Nick inválido."}));
        assert_eq!((no_code.code.as_str(), no_code.message.as_str()), ("HTTP_400", "Nick inválido."));
        let server = http(503, json!({"code": "X", "message": "interno"}));
        assert_eq!((server.code.as_str(), server.message.as_str()), ("HTTP_503", UNREACHABLE), "5xx não mostra a mensagem do site");
        assert_eq!(http(400, json!({"code": "X", "message": ""})).message, UNREACHABLE, "mensagem vazia não conta");
    }

    #[test]
    fn stdin_has_ticket_and_key_or_nothing() {
        assert_eq!(stdin(Some(&Saved { ticket: "T".into(), key: "K".into(), content_key: Some("C".into()) })), "T\nK\n");
        assert_eq!(stdin(None), "");
    }

    #[test]
    fn last_ticket_counts_only_for_same_nick_and_version_far_from_expiring() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("vac-ticket.json");
        let now = 1_000_000_000;
        assert_eq!(cached(&file, "Steve", "6.0.0", now), None);
        let ok = make("Steve", "6.0.0", now / 1000 + 3600);
        save(&file, &ok);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!(r#"{{"ticket":"{}","key":"K"}}"#, ok.ticket));
        assert_eq!(cached(&file, "steve", "6.0.0", now), Some(ok));
        assert_eq!(cached(&file, "Alex", "6.0.0", now), None);
        save(&file, &make("Steve", "6.0.0", now / 1000 + 60));
        assert_eq!(cached(&file, "Steve", "6.0.0", now), None, "vence em menos de 10 minutos");
        save(&file, &make("Steve", "0.0.1", now / 1000 + 3600));
        assert_eq!(cached(&file, "Steve", "6.0.0", now), None, "outra versão do launcher");
        std::fs::write(&file, "{").unwrap();
        assert_eq!(cached(&file, "Steve", "6.0.0", now), None);
        std::fs::write(&file, format!(r#"{{"ticket":"{}"}}"#, make("Steve", "6.0.0", now / 1000 + 3600).ticket)).unwrap();
        assert_eq!(cached(&file, "Steve", "6.0.0", now), None, "sem key não vale");
    }

    #[test]
    fn content_key_is_kept_sealed_and_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("vac-ticket.json");
        let now = 1_000_000_000;
        let t = Saved { content_key: Some("CHAVE-DO-CONTEUDO".into()), ..make("Steve", "6.0.0", now / 1000 + 3600) };
        save(&file, &t);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("CHAVE-DO-CONTEUDO"), "{text}");
        assert_eq!(cached(&file, "Steve", "6.0.0", now), Some(t.clone()));
        let mut broken: Value = serde_json::from_str(&text).unwrap();
        broken["conteudo"] = "AAAA".into();
        std::fs::write(&file, broken.to_string()).unwrap();
        assert_eq!(cached(&file, "Steve", "6.0.0", now), Some(Saved { content_key: None, ..t }), "chave que não abre não derruba o ticket");
    }

    #[tokio::test]
    async fn content_key_comes_with_the_ticket() {
        let account = offline();
        let r = Request { account: &account, modpack: None, launcher_version: VERSION, prove: None };
        let with = serve(&[(PATH, 200, r#"{"data":{"ticket":"T","key":"K","conteudo":"C"}}"#)]);
        assert_eq!(ask(&with.base, &r).await.unwrap().content_key.as_deref(), Some("C"));
        let empty = serve(&[(PATH, 200, r#"{"data":{"ticket":"T","key":"K","conteudo":""}}"#)]);
        assert_eq!(ask(&empty.base, &r).await.unwrap().content_key, None);
    }

    #[test]
    fn save_does_not_fail_where_it_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        save(&dir.path().join("falta").join("vac-ticket.json"), &make("Steve", "6.0.0", 0));
    }

    use crate::testserver::{dead_base, serve};

    const PATH: &str = "/api/launcher/ticket";
    const VERSION: &str = "6.0.0";

    fn microsoft() -> Value {
        json!({ "type": "microsoft", "displayName": "Steve", "accessToken": "TOKEN" })
    }

    fn offline() -> Value {
        json!({ "type": "offline", "displayName": "Steve", "accessToken": "anything_here" })
    }

    async fn ask(base: &str, r: &Request<'_>) -> Result<Saved, Failure> {
        request(&reqwest::Client::new(), &format!("{base}{PATH}"), r).await
    }

    #[tokio::test]
    async fn microsoft_with_proof_sends_the_challenge_and_the_fields_in_order() {
        let challenge_path = format!("{PATH}/desafio");
        let challenge = format!(r#"{{"data":{{"id":"d1","nonce":"{NONCE}"}}}}"#);
        let srv = serve(&[(challenge_path.as_str(), 200, challenge.as_str()), (PATH, 200, r#"{"data":{"ticket":"T","key":"K","exp":1}}"#)]);
        let seen = std::sync::Mutex::new(Vec::new());
        let prove = |d: &[u8]| {
            seen.lock().unwrap().push(d.to_vec());
            Some([1u8; 32])
        };
        let account = microsoft();
        let r = Request { account: &account, modpack: Some(("oblyviumvulkan", "1.0.115")), launcher_version: VERSION, prove: Some(&prove) };
        assert_eq!(ask(&srv.base, &r).await.unwrap(), Saved { ticket: "T".into(), key: "K".into(), content_key: None });
        let reqs = srv.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].path, format!("{PATH}/desafio"));
        assert_eq!(reqs[0].body, "{}");
        assert_eq!(reqs[1].path, PATH);
        assert_eq!(reqs[1].headers["user-agent"], "OblyviumRP/OblyviumLauncher/6.0.0");
        assert_eq!(
            reqs[1].body,
            format!(
                r#"{{"nick":"Steve","type":"premium","accessToken":"TOKEN","launcherVersion":"6.0.0","modpack":"oblyviumvulkan","modpackVersion":"1.0.115","desafio":"d1","prova":"{}"}}"#,
                B64.encode([1u8; 32])
            )
        );
        assert_eq!(*seen.lock().unwrap(), [proof_data(NONCE, "Steve", "premium", VERSION).unwrap()]);
    }

    #[tokio::test]
    async fn without_proof_offline_goes_straight_to_the_ticket_without_the_token() {
        let srv = serve(&[(PATH, 200, r#"{"data":{"ticket":"T","key":"K"}}"#)]);
        let account = offline();
        let r = Request { account: &account, modpack: Some(("", "1.0.115")), launcher_version: VERSION, prove: None };
        ask(&srv.base, &r).await.unwrap();
        let reqs = srv.requests();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].body, r#"{"nick":"Steve","type":"pirate","launcherVersion":"6.0.0"}"#);
    }

    #[tokio::test]
    async fn site_answers_become_failures() {
        let account = offline();
        let r = Request { account: &account, modpack: None, launcher_version: VERSION, prove: None };
        let outdated = serve(&[(PATH, 426, r#"{"error":{"code":"LAUNCHER_DESATUALIZADO","message":"x"}}"#)]);
        assert_eq!(ask(&outdated.base, &r).await.unwrap_err().code, "LAUNCHER_DESATUALIZADO");
        assert_eq!(ask(&dead_base(), &r).await.unwrap_err().code, "REDE");
        let empty = serve(&[(PATH, 200, r#"{"data":{}}"#)]);
        assert_eq!(ask(&empty.base, &r).await.unwrap_err().code, "HTTP_200", "2xx sem ticket");
        let not_json = serve(&[(PATH, 200, "<html>")]);
        assert_eq!(ask(&not_json.base, &r).await.unwrap_err().code, "HTTP_200");
        let gateway = serve(&[(PATH, 502, "<html>")]);
        assert_eq!(ask(&gateway.base, &r).await.unwrap_err().code, "HTTP_502");

        let prove = |_: &[u8]| Some([1u8; 32]);
        let with_proof = Request { prove: Some(&prove), ..r };
        let challenge_path = format!("{PATH}/desafio");
        let no_nonce = serve(&[(challenge_path.as_str(), 200, r#"{"data":{"id":"d1"}}"#)]);
        assert_eq!(ask(&no_nonce.base, &with_proof).await.unwrap_err().code, "REDE");
        assert_eq!(no_nonce.requests().len(), 1, "não pede o ticket sem a prova");
        let numeric_id = serve(&[(challenge_path.as_str(), 200, r#"{"data":{"id":1,"nonce":"BwcH"}}"#)]);
        assert_eq!(ask(&numeric_id.base, &with_proof).await.unwrap_err().code, "REDE", "id tem que ser texto");
    }

    const NOW: i64 = 1_000_000_000;

    async fn get(base: String, file: &Path, r: &Request<'_>, dev: bool) -> Obtained {
        obtain(&reqwest::Client::new(), &format!("{base}{PATH}"), file, r, dev, NOW).await
    }

    #[tokio::test]
    async fn obtain_keeps_the_reserve_uses_it_when_the_site_is_down_and_refuses_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("vac-ticket.json");
        let account = offline();
        let r = Request { account: &account, modpack: None, launcher_version: VERSION, prove: None };

        let down = Obtained::Fallback { failure: failure(None, None), ticket: None };
        assert_eq!(get(dead_base(), &file, &r, false).await, down, "fora do ar e sem reserva: abre sem ticket");

        let good = make("Steve", VERSION, NOW / 1000 + 3600);
        let body = format!(r#"{{"data":{{"ticket":"{}","key":"K"}}}}"#, good.ticket);
        let issued = serve(&[(PATH, 200, body.as_str())]);
        assert_eq!(get(issued.base.clone(), &file, &r, false).await, Obtained::Fresh(good.clone()));
        assert_eq!(cached(&file, "Steve", VERSION, NOW), Some(good.clone()), "emitido vira reserva");

        let reserve = |failure| Obtained::Fallback { failure, ticket: Some(good.clone()) };
        assert_eq!(get(dead_base(), &file, &r, false).await, reserve(failure(None, None)));
        let busy = serve(&[(PATH, 503, "{}")]);
        assert_eq!(get(busy.base.clone(), &file, &r, false).await, reserve(failure(Some(503), None)));

        let forbidden = serve(&[(PATH, 403, r#"{"error":{"code":"FORBIDDEN","message":"x"}}"#)]);
        let Obtained::Refused { failure: f, title } = get(forbidden.base.clone(), &file, &r, false).await else { panic!("403 recusa") };
        assert_eq!((f.code.as_str(), title), ("FORBIDDEN", "Não foi possível entrar"));
        let outdated = serve(&[(PATH, 426, r#"{"error":{"code":"LAUNCHER_DESATUALIZADO","message":"x"}}"#)]);
        let Obtained::Refused { title, .. } = get(outdated.base.clone(), &file, &r, false).await else { panic!("426 recusa") };
        assert_eq!(title, "Launcher desatualizado");

        let Obtained::Fallback { ticket, .. } = get(forbidden.base.clone(), &file, &r, true).await else { panic!("dev abre") };
        assert_eq!(ticket, None, "em desenvolvimento abre sem ticket, sem olhar a reserva");
    }
}
