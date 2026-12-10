//! Ticket de entrada do VAC (`vac.js` da 5.x) e o que o Jogar faz quando o site falha (o trecho do ticket no
//! `launch()` do launchservice). O proxy confere o ticket sozinho: o último emitido, guardado em disco, serve para
//! jogar com o site fora do ar.

use base64::alphabet::URL_SAFE;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::Engine;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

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

/// Ticket e chave que o mod do VAC lê do stdin do jogo.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub ticket: String,
    pub key: String,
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

/// `saveTicket`: só `ticket` e `key`, 0600 fora do Windows. Falha ao gravar só perde a reserva.
// shortcut: guarda só o último ticket; com várias contas, só a última que jogou tem reserva (igual à 5.x).
pub fn save(file: &Path, t: &Saved) {
    let body = json!({ "ticket": t.ticket, "key": t.key }).to_string();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut f) = options.open(file) {
        let _ = f.write_all(body.as_bytes());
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
    Some(Saved { ticket: ticket.into(), key: saved["key"].as_str()?.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 32 bytes 0x07 em base64url sem `=`, como o `Buffer.alloc(32, 7).toString('base64url')` do vac.test.js.
    const NONCE: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc";

    fn make(nick: &str, lv: &str, exp: i64) -> Saved {
        let payload = json!({ "nick": nick, "lv": lv, "exp": exp }).to_string();
        Saved { ticket: format!("{}.assinatura", B64.encode(payload)), key: "K".into() }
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
        assert_eq!(stdin(Some(&Saved { ticket: "T".into(), key: "K".into() })), "T\nK\n");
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
    fn save_does_not_fail_where_it_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        save(&dir.path().join("falta").join("vac-ticket.json"), &make("Steve", "6.0.0", 0));
    }
}
