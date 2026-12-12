# Fase 4b: ticket, processo do jogo, memória e Vulkan — plano de implementação

> **Para agentes:** SUB-SKILL OBRIGATÓRIA: use superpowers:subagent-driven-development (recomendado) ou superpowers:executing-plans para executar este plano task a task. Os passos usam checkbox (`- [ ]`).

**Objetivo:** o `launcher-core` tem tudo o que o Jogar da 5.x faz depois de montar o comando: pede o ticket do VAC (com a reserva em disco), abre o jogo com o ticket no stdin, lê o log, detecta que o jogo abriu e que entrou no servidor, para o jogo, apaga os nativos no fim, acha o relatório de queda, avisa de memória baixa e checa o Vulkan.

**Arquitetura:** quatro arquivos novos no módulo `launch`. `ticket` é o `vac.js` (pedido, prova, reserva, motivo da falha) mais o trecho do `launch()` do launchservice que decide o que fazer quando o site falha. `game` é o `spawn` do `ProcessBuilder.build()` mais o `watchGame` do launchservice, sem janela nem Discord: ele só emite eventos (`Detected`, `Started`, `Joining`, `Joined`, `Exit`) que a casca (4c) liga na janela, na bandeja e no Discord. `memory` é o `memory.js` e `vulkan` é o `vulkan.js` com o `vulkan-1.dll` carregado direto. Nada aqui é ligado no app: isso é a 4c.

**Tecnologia:** Rust 2021, `reqwest` (já no core), `base64` (já), `serde_json`, `regex`, threads da biblioteca padrão para ler o processo, FFI do Windows (`GlobalMemoryStatusEx`, `GetDiskFreeSpaceExW`, `LoadLibraryExW`). Dependência nova só fora do Windows: `libc` (`setsid` e `SIGTERM`, como o Node faz).

**Fonte da 5.x (ler antes de cada task, dentro do worktree):**
- `app/assets/js/vac.js` (inteiro) e `test/vac.test.js`
- `app/assets/js/core/launchservice.js`: `stop`, `newestCrashReport`, `watchGame`, `GAME_LAUNCH_REGEX`, `GAME_JOINED_REGEX`, `MIN_LINGER` e o trecho do ticket em `launch()` (de `const ticketFile` até `proc.stdin.end`)
- `app/assets/js/processbuilder.js`: `launchEnv` e `build()` (o `spawn`, o token escondido no log, a pasta dos nativos apagada no `close`)
- `app/assets/js/memory.js` e `test/memory.test.js`; `ramMb` em `app/assets/js/crashreport.js`
- `app/assets/js/vulkan.js` e `test/vulkan.test.js`; `memoryWarning` e `vulkanProblem` em `ui/src/backend/electron.ts`

**Fora do escopo (4c):** ligar no app (comandos do Tauri, ocupado/rodando, uma abertura por vez), esconder ou minimizar a janela (`launcherOnPlay`), Discord, renovar a sessão Microsoft antes de abrir, disparar a atualização com `LAUNCHER_DESATUALIZADO`, caminho do `vac.bin` nos recursos do app, pasta dos nativos (`<temp>/WCNatives/<32 hex>`), pasta de dados isolada, entrar no servidor de verdade. As instâncias dos jogadores (`launchInstance`, log em XML do log4j) são da Fase 5.

**Regras (iguais às da 4a):**
- TDD: teste primeiro, ver falhar, implementar, ver passar. Commit no fim de cada task com a mensagem do plano e a linha `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Nunca `--amend`, nunca push, nunca `git stash` sem nome.
- Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings` limpos (cargo em `/c/Users/Erick/.cargo/bin/cargo.exe`; o `cargo test` aceita um filtro só). O `feeds::changelog::tests::cache_reads_once_and_never_keeps_a_failure` falha às vezes sozinho: se só ele falhar, rode de novo.
- Nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. Nenhum teste fala com o site de verdade.
- Identificadores em inglês; comentários e mensagens ao jogador em português.
- Código só de Unix (`#[cfg(unix)]`) não compila aqui: escreva exatamente o do plano e anote no relatório que não foi compilado.
- Se o código do plano não compilar ou um teste estiver errado, faça a menor correção que mantém a intenção e anote no relatório.

**Diferenças da 5.x que são de propósito:**
1. Java que não existe ou não abre: erro do `spawn` na hora. A 5.x deixava o Jogar seguir e terminava com código -1.
2. Log lido em linhas inteiras. A 5.x quebrava cada pedaço lido do pipe em linhas, e uma linha que chegasse em dois pedaços virava duas (e podia perder a linha que diz que o jogo abriu).
3. Nome do jogador escapado na expressão do "entrou no servidor". Na 5.x um nome com `.` casava outros nomes e um com `(` quebrava o Jogar depois de o jogo abrir.
4. Resposta 2xx do ticket sem `data.ticket` e `data.key` em texto: falha `HTTP_<status>`. Reserva em disco sem os dois: não vale. Desafio sem `id` e `nonce` em texto, ou `nonce` que não é base64url: falha `REDE`. Na 5.x a resposta sem ticket abria o jogo com `undefined` no stdin, e um nonce com caracteres errados era decodificado pela metade.
5. Vulkan: o `vulkan-1.dll` só é procurado no System32 (`LOAD_LIBRARY_SEARCH_SYSTEM32`) e a sonda roda dentro do launcher, sem PowerShell. A 5.x seguia a busca padrão do Windows (que inclui o `PATH`). O resultado entra no cache sempre; na 5.x, uma falha ao rodar o PowerShell não entrava.

---

## Mapa dos arquivos

- Criar `crates/launcher-core/src/launch/ticket.rs`: `URL`, `url`, `Saved`, `stdin`, `Failure`, `failure`, `proof_data`, `save`, `cached`, `Request`, `request`, `Obtained`, `obtain`.
- Criar `crates/launcher-core/src/launch/memory.rs`: `PageFile`, `Low`, `growth_mb`, `low_memory`, `page_files_from`, `ram_mb`, `warning`.
- Criar `crates/launcher-core/src/launch/vulkan.rs`: `Problem`, `applies`, `problem`.
- Criar `crates/launcher-core/src/launch/game.rs`: `Event`, `Exit`, `Sink`, `Spawn`, `Game`, `spawn`, `loggable`, `newest_crash_report`, `MIN_LINGER`.
- Modificar `crates/launcher-core/src/launch/mod.rs`: os quatro `pub mod`.
- Modificar `crates/launcher-core/Cargo.toml`: `libc` só fora do Windows.

---

### Task 1: ticket sem rede (prova, motivo da falha, reserva)

**Files:**
- Create: `crates/launcher-core/src/launch/ticket.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: Escrever os testes**

Em `crates/launcher-core/src/launch/mod.rs`, depois de `pub mod mods;`:

```rust
pub mod ticket;
```

Criar `crates/launcher-core/src/launch/ticket.rs` só com os testes (o código vem no Step 3):

```rust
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
```

- [ ] **Step 2: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::ticket`
Expected: não compila (`Saved`, `failure`, `proof_data`... não existem).

- [ ] **Step 3: Implementar**

No começo de `crates/launcher-core/src/launch/ticket.rs`, antes dos testes:

```rust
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
```

- [ ] **Step 4: Ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::ticket`
Expected: os 5 testes passam.

- [ ] **Step 5: Commit**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/launch/mod.rs crates/launcher-core/src/launch/ticket.rs
git commit -m "feat(core): prova, motivo da falha e reserva do ticket do VAC" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: pedido do ticket e o que fazer quando o site falha

**Files:**
- Modify: `crates/launcher-core/src/launch/ticket.rs`

- [ ] **Step 1: Escrever os testes**

Dentro de `mod tests` de `ticket.rs`, no fim:

```rust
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
        assert_eq!(ask(&srv.base, &r).await.unwrap(), Saved { ticket: "T".into(), key: "K".into() });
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
```

- [ ] **Step 2: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::ticket`
Expected: não compila (`Request`, `request`, `obtain`, `Obtained` não existem).

- [ ] **Step 3: Implementar**

Em `ticket.rs`, junto dos outros `use`:

```rust
use std::time::Duration;
```

Depois de `cached`:

```rust
/// Tempo de cada chamada ao site, como o `timeout: 15000` do got (sem nova tentativa).
const TIMEOUT: Duration = Duration::from_secs(15);

/// O pedido. `prove` é a prova do VAC (`vac::prove`) quando o build tem a chave; sem ela o pedido vai sem desafio,
/// como a 5.x sem o `vac_release.node`.
pub struct Request<'a> {
    /// Conta da config (`displayName`, `type`, `accessToken`).
    pub account: &'a Value,
    /// Id do servidor e versão da distribuição; com um dos dois vazio, nenhum vai.
    pub modpack: Option<(&'a str, &'a str)>,
    pub launcher_version: &'a str,
    pub prove: Option<&'a (dyn Fn(&[u8]) -> Option<[u8; 32]> + Sync)>,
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
        let (Some(id), Some(nonce)) = (data.get("id"), data["nonce"].as_str()) else {
            return Err(failure(None, None));
        };
        body["desafio"] = id.clone();
        let proof = proof_data(nonce, nick, kind, r.launcher_version).and_then(|d| prove(&d)).ok_or_else(|| failure(None, None))?;
        body["prova"] = B64.encode(proof).into();
    }
    let (status, data) = post(client, url, r.launcher_version, &body).await?;
    match (data["ticket"].as_str(), data["key"].as_str()) {
        (Some(ticket), Some(key)) => Ok(Saved { ticket: ticket.into(), key: key.into() }),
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
```

- [ ] **Step 4: Ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::ticket`
Expected: os 9 testes passam.

- [ ] **Step 5: Commit**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/launch/ticket.rs
git commit -m "feat(core): pedido do ticket com desafio e reserva quando o site cai" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: aviso de memória

**Files:**
- Create: `crates/launcher-core/src/launch/memory.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: Escrever os testes**

Em `launch/mod.rs`, depois de `pub mod maven;`:

```rust
pub mod memory;
```

Criar `crates/launcher-core/src/launch/memory.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(alloc_mb: f64, max_mb: f64, volume_mb: f64, volume_free_mb: f64) -> PageFile {
        PageFile { alloc_mb, max_mb, volume_mb, volume_free_mb }
    }

    #[test]
    fn managed_paging_grows_up_to_3x_ram_or_an_eighth_of_the_disk_limited_by_free_space() {
        assert_eq!(growth_mb(&file(1280.0, 0.0, 476000.0, 200000.0), 8192.0), 24576.0 - 1280.0);
        assert_eq!(growth_mb(&file(1280.0, 0.0, 476000.0, 3000.0), 8192.0), 3000.0);
        assert_eq!(growth_mb(&file(30483.0, 0.0, 243864.0, 67300.0), 32692.0), 0.0);
        assert_eq!(growth_mb(&file(2048.0, 4096.0, 476000.0, 200000.0), 8192.0), 2048.0);
    }

    #[test]
    fn an_8_gb_pc_with_managed_paging_gets_no_false_warning() {
        let paging = [file(1280.0, 0.0, 476000.0, 100000.0)];
        assert_eq!(low_memory(2500.0, 8192.0, &paging, 4096.0), None);
        assert_eq!(low_memory(2500.0, 8192.0, &[], 4096.0), Some(Low { free_mb: 2500.0, need_mb: 6144.0 }));
    }

    #[test]
    fn paging_at_the_ceiling_warns_like_the_2026_11_02_crash() {
        let full = [file(30483.0, 0.0, 243864.0, 67300.0)];
        assert_eq!(low_memory(5900.0, 32692.0, &full, 4096.0), Some(Low { free_mb: 5900.0, need_mb: 6144.0 }));
        assert_eq!(low_memory(7000.0, 32692.0, &full, 4096.0), None);
        assert_eq!(low_memory(f64::NAN, 0.0, &[], 4096.0), None);
        assert_eq!(low_memory(100.0, 0.0, &[], 0.0), None);
        assert_eq!(low_memory(100.4 + 0.5, 0.0, &[], 4096.0).unwrap().free_mb, 100.0, "arredonda para baixo");
    }

    #[test]
    fn reads_the_powershell_output_managed_ignores_the_max_manual_uses_it() {
        let names = std::cell::RefCell::new(Vec::new());
        let volume = |n: &str| {
            names.borrow_mut().push(n.to_string());
            (476000.0, 200000.0)
        };
        let auto = page_files_from(&json!({"auto": true, "usage": {"name": "C:/pagefile.sys", "alloc": 1280}, "settings": []}), &volume);
        assert_eq!(auto, [file(1280.0, 0.0, 476000.0, 200000.0)]);
        assert_eq!(*names.borrow(), ["C:/pagefile.sys"]);
        let manual = page_files_from(
            &json!({"auto": false, "usage": [{"name": "C:/pagefile.sys", "alloc": 2048}], "settings": [{"name": "c:/pagefile.sys", "max": 4096}]}),
            &volume,
        );
        assert_eq!(manual[0].max_mb, 4096.0);
        assert!(page_files_from(&json!({"auto": true}), &volume).is_empty());
        assert_eq!(page_files_from(&json!({"usage": [{"name": "D:/p.sys", "alloc": "x"}]}), &volume)[0].alloc_mb, 0.0, "`Number(x) || 0`");
    }

    #[test]
    fn ram_mb_reads_the_config_value() {
        assert_eq!(ram_mb("4G"), 4096.0);
        assert_eq!(ram_mb(" 512m "), 512.0);
        assert_eq!(ram_mb("4"), 0.0);
        assert_eq!(ram_mb("4.5G"), 0.0);
        assert_eq!(ram_mb(""), 0.0);
        assert_eq!(ram_mb("G"), 0.0);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_commit_limit_of_this_machine() {
        assert!(commit_free_kb().is_some_and(|kb| kb > 0.0));
    }

    /// Mostra os arquivos de paginação desta máquina (PowerShell, alguns segundos).
    #[cfg(windows)]
    #[test]
    #[ignore = "roda o PowerShell; rodar com --ignored"]
    fn reads_the_page_files_of_this_machine() {
        let files = read_page_files();
        println!("{files:?}");
        assert!(files.iter().all(|f| f.volume_mb > 0.0), "disco de cada arquivo lido");
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::memory`
Expected: não compila.

- [ ] **Step 3: Implementar**

No começo de `memory.rs`:

```rust
//! Aviso de memória antes de abrir o jogo (`memory.js` da 5.x): o que ainda dá para alocar (o commit livre) mais o
//! quanto os arquivos de paginação ainda crescem tem que cobrir a memória do jogo mais 2 GB.

use crate::distro::js_truthy;
use crate::launch::maven::{js_string, number};
use serde_json::Value;
use std::collections::HashMap;

const MARGIN_MB: f64 = 2048.0;
const MB: f64 = 1_048_576.0;

/// Um arquivo de paginação: alocado, máximo manual (0 = gerenciado pelo Windows) e o disco onde ele fica.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PageFile {
    pub alloc_mb: f64,
    pub max_mb: f64,
    pub volume_mb: f64,
    pub volume_free_mb: f64,
}

/// Falta memória: o que sobra e o que o jogo precisa, em MB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Low {
    pub free_mb: f64,
    pub need_mb: f64,
}

/// `growthMb`: quanto o arquivo ainda cresce. Gerenciado vai até 3x a RAM (no mínimo 4 GB) ou 1/8 do disco.
pub fn growth_mb(f: &PageFile, total_ram_mb: f64) -> f64 {
    let system_cap = (3.0 * total_ram_mb).max(4096.0).min(f.volume_mb / 8.0);
    let cap = if f.max_mb > 0.0 { f.max_mb } else { system_cap };
    (cap - f.alloc_mb).min(f.volume_free_mb).max(0.0)
}

/// `lowMemory`: `None` quando dá (ou quando não dá para medir).
pub fn low_memory(commit_free_mb: f64, total_ram_mb: f64, page_files: &[PageFile], max_ram_mb: f64) -> Option<Low> {
    if !commit_free_mb.is_finite() || max_ram_mb.is_nan() || max_ram_mb <= 0.0 {
        return None;
    }
    let free_mb = (commit_free_mb + page_files.iter().map(|f| growth_mb(f, total_ram_mb)).sum::<f64>()).floor();
    let need_mb = max_ram_mb + MARGIN_MB;
    (free_mb < need_mb).then_some(Low { free_mb, need_mb })
}

/// `Number(x) || 0`.
fn num(v: &Value) -> f64 {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => number(s),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    if n.is_nan() { 0.0 } else { n }
}

/// O `list` do memory.js: nada, um item solto ou uma lista (o `ConvertTo-Json` não faz lista de um item só).
fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Null => Vec::new(),
        Value::Array(a) => a.iter().collect(),
        other => vec![other],
    }
}

/// `pageFilesFrom`: a saída do PowerShell (`auto`, `usage`, `settings`). `volume` dá o tamanho e o livre do disco
/// de um arquivo, em MB.
pub fn page_files_from(json: &Value, volume: &dyn Fn(&str) -> (f64, f64)) -> Vec<PageFile> {
    let settings: HashMap<String, f64> = list(&json["settings"]).into_iter().map(|s| (js_string(&s["name"]).to_lowercase(), num(&s["max"]))).collect();
    let auto = js_truthy(&json["auto"]);
    list(&json["usage"])
        .into_iter()
        .map(|u| {
            let name = js_string(&u["name"]);
            let (volume_mb, volume_free_mb) = volume(&name);
            PageFile {
                alloc_mb: num(&u["alloc"]),
                max_mb: if auto { 0.0 } else { settings.get(&name.to_lowercase()).copied().unwrap_or(0.0) },
                volume_mb,
                volume_free_mb,
            }
        })
        .collect()
}

/// `ramMb` do crashreport.js: `4G` → 4096, `512M` → 512, outra coisa → 0. A 4c passa o `maxRAM` do perfil.
pub fn ram_mb(value: &str) -> f64 {
    let t = value.trim();
    let Some(unit) = t.chars().last() else { return 0.0 };
    let digits = &t[..t.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0.0;
    }
    let n: f64 = digits.parse().unwrap_or(0.0);
    match unit {
        'G' | 'g' => n * 1024.0,
        'M' | 'm' => n,
        _ => 0.0,
    }
}

/// `memoryWarning`: primeiro sem os arquivos de paginação; só se faltar, lê os arquivos (PowerShell) e confere de novo.
pub fn warning(max_ram_mb: f64) -> Option<Low> {
    let commit_free_mb = commit_free_kb()? / 1024.0;
    let total_ram_mb = crate::config::ram::total_memory() as f64 / MB;
    low_memory(commit_free_mb, total_ram_mb, &[], max_ram_mb)?;
    low_memory(commit_free_mb, total_ram_mb, &read_page_files(), max_ram_mb)
}

/// O `swapFree` do Electron no Windows: o commit livre (`ullAvailPageFile`), em KB.
#[cfg(windows)]
fn commit_free_kb() -> Option<f64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    }
    let mut m = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: m tem o tamanho declarado em `length`; a função só preenche a estrutura.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Some((m.avail_page_file / 1024) as f64)
}

/// Fora do Windows, o que o Electron dá: `swapFree` no Linux, `free` no macOS. Não conferido contra a 5.x.
#[cfg(not(windows))]
fn commit_free_kb() -> Option<f64> {
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_memory();
    let bytes = if cfg!(target_os = "linux") { sys.free_swap() } else { sys.free_memory() };
    Some((bytes / 1024) as f64)
}

#[cfg(windows)]
const PAGEFILES_PS: &str = concat!(
    "$c=Get-CimInstance Win32_ComputerSystem;",
    "$u=@(Get-CimInstance Win32_PageFileUsage | % { @{ name=$_.Name; alloc=$_.AllocatedBaseSize } });",
    "$s=@(Get-CimInstance Win32_PageFileSetting | % { @{ name=$_.Name; max=$_.MaximumSize } });",
    "@{ auto=$c.AutomaticManagedPagefile; usage=$u; settings=$s } | ConvertTo-Json -Compress -Depth 4"
);

/// `readPageFiles`: PowerShell escondido, 10 s no máximo; qualquer falha é lista vazia.
#[cfg(windows)]
fn read_page_files() -> Vec<PageFile> {
    let Some(out) = powershell(PAGEFILES_PS, std::time::Duration::from_secs(10)) else { return Vec::new() };
    serde_json::from_str::<Value>(&out).map(|j| page_files_from(&j, &volume_of)).unwrap_or_default()
}

#[cfg(not(windows))]
fn read_page_files() -> Vec<PageFile> {
    Vec::new()
}

/// Saída de um PowerShell sem janela, como o `execFile` da 5.x: `None` se não abriu, saiu com erro ou passou do tempo.
#[cfg(windows)]
fn powershell(script: &str, timeout: std::time::Duration) -> Option<String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let deadline = std::time::Instant::now() + timeout;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = reader.join().ok()?;
    ok.then_some(out)
}

/// `volumeOf`: tamanho e livre do disco do arquivo (raiz como o `path.parse(file).root`), em MB; erro é (0, 0).
#[cfg(windows)]
fn volume_of(file: &str) -> (f64, f64) {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path, PathBuf};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let mut root = PathBuf::new();
    for c in Path::new(file).components() {
        match c {
            Component::Prefix(_) | Component::RootDir => root.push(c),
            _ => break,
        }
    }
    if root.as_os_str().is_empty() {
        return (0.0, 0.0);
    }
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: caminho terminado em zero; os três ponteiros são de u64 locais.
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) } == 0 {
        return (0.0, 0.0);
    }
    (total as f64 / MB, avail as f64 / MB)
}
```

- [ ] **Step 4: Ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::memory`
Expected: 6 passam, 1 ignorado.

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib reads_the_page_files_of_this_machine -- --ignored --nocapture`
Expected: passa e mostra a lista (anote no relatório o que saiu).

- [ ] **Step 5: Commit**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/launch/mod.rs crates/launcher-core/src/launch/memory.rs
git commit -m "feat(core): aviso de memória com o commit livre e a paginação" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: checagem de Vulkan

**Files:**
- Create: `crates/launcher-core/src/launch/vulkan.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: Escrever os testes**

Em `launch/mod.rs`, depois de `pub mod ticket;`:

```rust
pub mod vulkan;
```

Criar `crates/launcher-core/src/launch/vulkan.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn props(names: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; names.len() * PROPERTIES];
        for (i, n) in names.iter().enumerate() {
            b[i * PROPERTIES..][..n.len()].copy_from_slice(n.as_bytes());
        }
        b
    }

    #[test]
    fn surface_is_found_by_its_exact_name() {
        assert!(has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface"]), 2));
        assert!(!has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface_x"]), 2));
        assert!(!has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface"]), 1), "só as `count` primeiras");
    }

    #[test]
    fn only_vulkan_servers_are_checked() {
        assert!(applies("OblyviumVulkan"));
        assert!(!applies("oblyvium"));
    }

    /// Mesma resposta que o `vulkanProblem` da 5.x (o vulkan.js de verdade, rodado pelo node) nesta máquina.
    #[cfg(windows)]
    #[test]
    #[ignore = "roda o node e o PowerShell; rodar com --ignored"]
    fn same_answer_as_the_5x_probe() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let out = std::process::Command::new("node")
            .current_dir(root)
            .args(["-e", "require('./app/assets/js/vulkan').vulkanProblem().then(r => console.log(String(r)))"])
            .output()
            .unwrap();
        let js = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let expected = match js.as_str() {
            "sem-loader" => Some(Problem::NoLoader),
            "sem-suporte" => Some(Problem::NoSupport),
            _ => None,
        };
        println!("5.x: {js}; Rust: {:?}", problem());
        assert_eq!(problem(), expected);
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::vulkan`
Expected: não compila.

- [ ] **Step 3: Implementar**

No começo de `vulkan.rs`:

```rust
//! Checagem de Vulkan antes de abrir um servidor Vulkan (`vulkan.js` da 5.x): sem o loader do Vulkan ou sem
//! `VK_KHR_surface` o jogo não abre. A 5.x fazia a sonda num PowerShell; aqui o `vulkan-1.dll` é carregado direto.
//! Um driver com defeito que quebre na sonda derruba o processo que a roda: a 4c decide se roda num processo à parte.

/// O que impede o Vulkan (`sem-loader` e `sem-suporte` na 5.x). Erro na sonda não impede: `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NoLoader,
    NoSupport,
}

/// Só servidores com "vulkan" no id passam pela checagem (`vulkanProblem` do backend da 5.x).
pub fn applies(server_id: &str) -> bool {
    server_id.to_lowercase().contains("vulkan")
}

#[cfg_attr(not(windows), allow(dead_code))]
const SURFACE: &[u8] = b"VK_KHR_surface";
/// `VkExtensionProperties`: nome de 256 bytes e a versão (u32).
#[cfg_attr(not(windows), allow(dead_code))]
const PROPERTIES: usize = 260;

/// Alguma das `count` primeiras `VkExtensionProperties` de `buf` se chama `VK_KHR_surface`?
#[cfg_attr(not(windows), allow(dead_code))]
fn has_surface(buf: &[u8], count: usize) -> bool {
    buf.chunks_exact(PROPERTIES).take(count).any(|p| {
        let name = &p[..256];
        let end = name.iter().position(|&b| b == 0).unwrap_or(256);
        &name[..end] == SURFACE
    })
}

/// Resultado guardado depois da primeira sonda, como na 5.x.
#[cfg(windows)]
pub fn problem() -> Option<Problem> {
    static CACHE: std::sync::OnceLock<Option<Problem>> = std::sync::OnceLock::new();
    *CACHE.get_or_init(probe)
}

/// Fora do Windows não há checagem.
#[cfg(not(windows))]
pub fn problem() -> Option<Problem> {
    None
}

#[cfg(windows)]
type Enumerate = unsafe extern "system" fn(layer: *const u8, count: *mut u32, props: *mut u8) -> i32;

/// O `PROBE_PS` da 5.x: sem o dll (ou sem conseguir carregar) é `NoLoader`; função ausente ou segunda chamada com
/// erro é erro (`None`).
#[cfg(windows)]
fn probe() -> Option<Problem> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let name: Vec<u16> = "vulkan-1.dll".encode_utf16().chain([0]).collect();
    // SAFETY: nome terminado em zero; o módulo é liberado no fim.
    let lib = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if lib.is_null() {
        return Some(Problem::NoLoader);
    }
    // SAFETY: lib é um módulo carregado e o nome termina em zero.
    let f = unsafe { GetProcAddress(lib, c"vkEnumerateInstanceExtensionProperties".as_ptr().cast()) };
    let out = if f.is_null() {
        None
    } else {
        // SAFETY: é a função do Vulkan com essa assinatura (VKAPI_CALL é a convenção "system").
        enumerate(unsafe { std::mem::transmute::<*mut c_void, Enumerate>(f) })
    };
    // SAFETY: lib veio do LoadLibraryExW acima e não é mais usado.
    unsafe { FreeLibrary(lib) };
    out
}

#[cfg(windows)]
fn enumerate(f: Enumerate) -> Option<Problem> {
    let mut count = 0u32;
    // SAFETY: camada nula e lista nula pedem só a quantidade.
    if unsafe { f(std::ptr::null(), &mut count, std::ptr::null_mut()) } != 0 || count == 0 {
        return Some(Problem::NoSupport);
    }
    let mut buf = vec![0u8; count as usize * PROPERTIES];
    // SAFETY: buf tem lugar para `count` VkExtensionProperties de 260 bytes.
    if unsafe { f(std::ptr::null(), &mut count, buf.as_mut_ptr()) } != 0 {
        return None;
    }
    if has_surface(&buf, count as usize) { None } else { Some(Problem::NoSupport) }
}
```

- [ ] **Step 4: Ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::vulkan`
Expected: 2 passam, 1 ignorado.

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib same_answer_as_the_5x_probe -- --ignored --nocapture`
Expected: passa; anote no relatório as duas respostas (nesta máquina, que roda o servidor Vulkan, o esperado é `null` / `None`).

- [ ] **Step 5: Commit**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/launch/mod.rs crates/launcher-core/src/launch/vulkan.rs
git commit -m "feat(core): checagem de Vulkan carregando o vulkan-1 direto" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: processo do jogo (abrir, log, abriu, entrou, parar, fim)

Uma task só: as partes puras (leitura do log, relatório de queda) sem o `spawn` deixariam código sem uso, e o clippy recusa.

**Files:**
- Create: `crates/launcher-core/src/launch/game.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`, `crates/launcher-core/Cargo.toml`

- [ ] **Step 1: Escrever os testes**

Em `launch/mod.rs`, depois de `pub mod classpath;`:

```rust
pub mod game;
```

Em `crates/launcher-core/Cargo.toml`, no fim:

```toml
[target.'cfg(unix)'.dependencies]
libc = "0.2"
```

Criar `crates/launcher-core/src/launch/game.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Instant, UNIX_EPOCH};

    const FABRIC: &str = "[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2";

    #[test]
    fn launch_line_counts_on_stdout_only_and_once() {
        let mut w = Watch::new("Steve");
        assert_eq!(w.line(true, FABRIC), [Event::Log { stderr: true, line: FABRIC.into() }]);
        let padded = format!("  {FABRIC}  ");
        assert_eq!(w.line(false, &padded), [Event::Log { stderr: false, line: padded.clone() }, Event::Detected]);
        assert!(w.started);
        assert_eq!(w.line(false, FABRIC).len(), 1, "só a primeira");
    }

    #[test]
    fn forge_launch_lines_count_too() {
        for l in [
            "[12:00:00] [main/INFO]: MinecraftForge v14.23.5.2860 Initialized",
            "[12:00:00] [main/INFO]: ModLauncher 10.0.9+10.0.9+main.dcd20f30 starting: java version 17.0.8",
        ] {
            assert!(Watch::new("Steve").line(false, l).contains(&Event::Detected), "{l}");
        }
        let bare = "Loading Minecraft 26.3 with Fabric Loader 0.17.2";
        assert!(!Watch::new("Steve").line(false, bare).contains(&Event::Detected), "sem o `[..]: ` não conta");
    }

    #[test]
    fn blank_lines_are_dropped() {
        assert!(Watch::new("Steve").line(false, "  \t ").is_empty());
    }

    #[test]
    fn joining_and_joined_only_after_the_start_and_with_the_player_name() {
        let mut w = Watch::new("Ste.ve");
        let sound = "[12:00:05] [Render thread/INFO]: Sound engine started";
        let joined = "[12:00:09] [Render thread/INFO]: [CHAT] Ste.ve joined the game";
        assert_eq!(w.line(false, sound).len(), 1, "antes de abrir não conta");
        w.line(false, FABRIC);
        assert_eq!(w.line(true, sound).last(), Some(&Event::Joining), "vale no stderr também");
        assert_eq!(w.line(false, joined).last(), Some(&Event::Joined));
        assert_eq!(w.line(false, "[x]: [CHAT] SteXve joined the game").len(), 1, "o ponto do nome não é curinga");
    }

    #[test]
    fn loggable_hides_the_first_copy_of_the_token() {
        let args: Vec<String> = ["--accessToken", "TOK", "x", "TOK"].map(String::from).to_vec();
        assert_eq!(loggable(&args, Some("TOK")), ["--accessToken", "**********", "x", "TOK"]);
        assert_eq!(loggable(&args, Some("outro")), args);
        assert_eq!(loggable(&args, None), args);
    }

    #[test]
    fn newest_crash_report_since_the_start() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH), None, "sem pasta");
        let dir = tmp.path().join("crash-reports");
        fs::create_dir_all(&dir).unwrap();
        let at = |name: &str, secs: u64| {
            let p = dir.join(name);
            fs::write(&p, "x").unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
            p
        };
        at("velho.txt", 1_000);
        let newest = at("a.txt", 2_000);
        at("b.txt", 1_500);
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(1_200)), Some(newest.clone()));
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(2_000)), Some(newest), "o próprio instante conta");
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(3_000)), None);
    }

    /// Jogo falso: um .bat no Windows, um sh fora dele.
    #[cfg(windows)]
    fn script(dir: &Path, body: &str) -> String {
        let p = dir.join("jogo.bat");
        fs::write(&p, format!("@echo off\r\n{}\r\n", body.replace('\n', "\r\n"))).unwrap();
        p.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("jogo.sh");
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    }

    /// Devolve o stdin, diz que abriu, escreve no stderr, mostra a pasta e sai com 3.
    #[cfg(windows)]
    const RUNS: &str = "findstr \"^\"\necho [12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2\necho erro 1>&2\ncd\nexit /b 3";
    #[cfg(unix)]
    const RUNS: &str = "cat\necho '[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2'\necho erro >&2\npwd\nexit 3";
    /// Diz que abriu e fica rodando (sem processo filho, para o pipe fechar quando ele morre).
    #[cfg(windows)]
    const WAITS: &str = "echo [12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2\n:loop\ngoto loop";
    #[cfg(unix)]
    const WAITS: &str = "echo '[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2'\nexec sleep 30";

    /// Abre e junta os eventos até o fim (e o `Started`). Com `stop`, para o jogo quando ele abre.
    fn run(command: &Command, stdin: &str, natives: Option<&Path>, stop: bool) -> Vec<Event> {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: Sink = Arc::new(move |e| {
            let _ = tx.send(e);
        });
        // Dez segundos atrás: o `MIN_LINGER` já passou e o `Started` sai logo.
        let started_at = SystemTime::now() - Duration::from_secs(10);
        let game = spawn(&Spawn { command, stdin, natives, player: "Steve", started_at }, sink).unwrap();
        assert!(game.pid() > 0);
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut events = Vec::new();
        while !(events.iter().any(|e| matches!(e, Event::Exit(_))) && events.contains(&Event::Started)) {
            let e = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("o jogo falso não terminou");
            if stop && e == Event::Detected {
                game.stop();
            }
            events.push(e);
        }
        events
    }

    fn exit_of(events: &[Event]) -> &Exit {
        events.iter().find_map(|e| if let Event::Exit(x) = e { Some(x) } else { None }).unwrap()
    }

    #[test]
    fn spawn_feeds_the_ticket_reads_the_logs_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("jogo");
        let crash = game_dir.join("crash-reports").join("crash.txt");
        fs::create_dir_all(crash.parent().unwrap()).unwrap();
        fs::write(&crash, "x").unwrap();
        let natives = tmp.path().join("natives");
        fs::create_dir_all(&natives).unwrap();
        let command = Command { program: script(tmp.path(), RUNS), args: Vec::new(), cwd: game_dir.clone() };
        let events = run(&command, "TICKET\nKEY\n", Some(&natives), false);

        let lines = |stderr: bool| -> Vec<String> {
            events.iter().filter_map(|e| match e { Event::Log { stderr: s, line } if *s == stderr => Some(line.trim().to_string()), _ => None }).collect()
        };
        let out = lines(false);
        assert_eq!(out[..3], ["TICKET", "KEY", FABRIC]);
        assert!(out[3].ends_with("jogo"), "roda na pasta do jogo: {}", out[3]);
        assert_eq!(lines(true), ["erro"]);
        let pos = |x: &Event| events.iter().position(|e| e == x).unwrap();
        assert!(pos(&Event::Detected) < pos(&Event::Started));
        let exit = exit_of(&events);
        assert_eq!(exit.code, Some(3));
        assert!(exit.started && !exit.stopped_by_player);
        assert_eq!(exit.crash_report.as_deref(), Some(crash.as_path()));
        assert!(!natives.exists(), "pasta dos nativos apagada no fim");
    }

    #[test]
    fn stop_ends_the_game_and_marks_it() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("jogo");
        fs::create_dir_all(&game_dir).unwrap();
        let command = Command { program: script(tmp.path(), WAITS), args: Vec::new(), cwd: game_dir };
        let exit = exit_of(&run(&command, "", None, true)).clone();
        assert!(exit.stopped_by_player && exit.started);
        assert_ne!(exit.code, Some(0));
        assert_eq!(exit.crash_report, None, "sem pasta de relatórios");
    }

    #[test]
    fn missing_java_is_an_error_right_away() {
        let tmp = tempfile::tempdir().unwrap();
        let command = Command { program: tmp.path().join("falta.exe").to_string_lossy().into_owned(), args: Vec::new(), cwd: tmp.path().to_path_buf() };
        let sink: Sink = Arc::new(|_| {});
        let spawn_at = Spawn { command: &command, stdin: "", natives: None, player: "Steve", started_at: SystemTime::now() };
        assert!(spawn(&spawn_at, sink).is_err());
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::game`
Expected: não compila.

- [ ] **Step 3: Implementar**

No começo de `game.rs`:

```rust
//! Processo do jogo: o `spawn` do `ProcessBuilder.build()` e o `watchGame` do launchservice da 5.x. Sem janela nem
//! Discord: os eventos dizem o que aconteceu e a casca (4c) esconde o launcher, mostra de novo e atualiza o Discord.

use super::Command;
use regex::Regex;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

/// `GAME_LAUNCH_REGEX`: a linha que diz que o jogo abriu.
static LAUNCHED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[.+\]: (?:MinecraftForge .+ Initialized|ModLauncher .+ starting: .+|Loading Minecraft .+ with Fabric Loader .+)$").expect("regex")
});
/// `GAME_JOINED_REGEX`: o som liga quando o jogador está entrando no servidor.
static JOINING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[.+\]: Sound engine started").expect("regex"));

/// Tempo mínimo entre o Jogar e o `Started` (a tela de carregamento não pisca).
pub const MIN_LINGER: Duration = Duration::from_secs(5);

/// O que acontece com o jogo, na ordem em que acontece.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Uma linha do jogo, sem a quebra de linha (`stderr` falso = stdout).
    Log { stderr: bool, line: String },
    /// O jogo abriu: hora de esconder ou minimizar o launcher (`launcherOnPlay`).
    Detected,
    /// `MIN_LINGER` depois do Jogar (ou na hora, se já passou): o `onStarted` e o Discord em "carregando".
    /// Pode chegar depois do `Exit`, como na 5.x.
    Started,
    /// Discord: entrando no servidor.
    Joining,
    /// Discord: entrou no servidor.
    Joined,
    /// O jogo fechou; é o último evento do processo (fora o `Started`, acima).
    Exit(Exit),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Exit {
    /// `None` quando o processo morreu por sinal (o `null` do Node).
    pub code: Option<i32>,
    /// A linha de início apareceu.
    pub started: bool,
    pub stopped_by_player: bool,
    /// O relatório de queda mais novo desde o Jogar, quando o código não é 0.
    pub crash_report: Option<PathBuf>,
}

/// Para onde vão os eventos (chamado das threads de leitura e de espera).
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// O que o `spawn` precisa além do comando.
pub struct Spawn<'a> {
    pub command: &'a Command,
    /// `ticket::stdin`: o jogo lê o ticket do stdin, que fecha logo depois.
    pub stdin: &'a str,
    /// Pasta dos nativos desta abertura: apagada quando o jogo fecha.
    pub natives: Option<&'a Path>,
    /// `displayName` da conta, para o "entrou no servidor".
    pub player: &'a str,
    /// Marcado antes do `build` (a 5.x marca antes de extrair os nativos): conta para o `MIN_LINGER` e para o relatório.
    pub started_at: SystemTime,
}

/// O que o `emitLines` da 5.x decide linha a linha.
struct Watch {
    started: bool,
    joined: Regex,
}

impl Watch {
    fn new(player: &str) -> Watch {
        let joined = Regex::new(&format!(r"\[.+\]: \[CHAT\] {} joined the game", regex::escape(player))).expect("regex");
        Watch { started: false, joined }
    }

    /// Eventos de uma linha: nada para linha em branco; o log; depois o início (só no stdout, uma vez) ou, já
    /// aberto, entrou/entrando (nas duas saídas).
    fn line(&mut self, stderr: bool, line: &str) -> Vec<Event> {
        if line.trim().is_empty() {
            return Vec::new();
        }
        let mut out = vec![Event::Log { stderr, line: line.to_string() }];
        if !self.started && !stderr && LAUNCHED.is_match(line.trim()) {
            self.started = true;
            out.push(Event::Detected);
        } else if self.started {
            if self.joined.is_match(line) {
                out.push(Event::Joined);
            } else if JOINING.is_match(line) {
                out.push(Event::Joining);
            }
        }
        out
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Argumentos para o log, com a primeira cópia do token trocada por `**********` (o `findIndex` da 5.x).
pub fn loggable(args: &[String], token: Option<&str>) -> Vec<String> {
    let mut out = args.to_vec();
    if let Some(i) = token.and_then(|t| args.iter().position(|a| a == t)) {
        out[i] = "**********".into();
    }
    out
}

/// `newestCrashReport`: o arquivo de `crash-reports` mais novo desde `since`; qualquer erro de leitura é `None`.
pub fn newest_crash_report(game_dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(game_dir.join("crash-reports")).ok()? {
        let path = entry.ok()?.path();
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        if modified >= since && best.as_ref().is_none_or(|(b, _)| modified > *b) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Lê uma saída em linhas inteiras e manda os eventos; no início, agenda o `Started` para depois do `MIN_LINGER`.
fn pump(stream: impl Read, stderr: bool, watch: Arc<Mutex<Watch>>, on: Sink, started_at: SystemTime) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&buf);
        let events = lock(&watch).line(stderr, text.trim_end_matches(['\n', '\r']));
        for e in events {
            let detected = e == Event::Detected;
            on(e);
            if detected {
                let on = on.clone();
                let wait = MIN_LINGER.saturating_sub(started_at.elapsed().unwrap_or_default());
                thread::spawn(move || {
                    thread::sleep(wait);
                    on(Event::Started);
                });
            }
        }
    }
}

/// `detached: true` do Node: no Windows, sem console e em grupo próprio; fora dele, sessão própria (`setsid`).
#[cfg(windows)]
fn detach(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
fn detach(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: só chama setsid entre o fork e o exec; a libuv também ignora o resultado.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

/// Espera o processo sem segurar a trava, para o `stop` poder matar enquanto isso.
fn wait(child: &Mutex<Child>) -> Option<i32> {
    loop {
        match lock(child).try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// O jogo aberto.
pub struct Game {
    pid: u32,
    #[cfg_attr(unix, allow(dead_code))]
    child: Arc<Mutex<Child>>,
    stopped: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Game {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// `proc.kill()` da 5.x: `SIGTERM` fora do Windows, `TerminateProcess` no Windows. A saída fica marcada como
    /// pedida pelo jogador.
    pub fn stop(&self) {
        if self.done.load(SeqCst) {
            return;
        }
        self.stopped.store(true, SeqCst);
        #[cfg(unix)]
        {
            // SAFETY: kill só manda o sinal; o processo ainda não foi esperado (`done` falso), então o pid é dele.
            unsafe { libc::kill(self.pid as libc::pid_t, libc::SIGTERM) };
        }
        #[cfg(not(unix))]
        {
            let _ = lock(&self.child).kill();
        }
    }
}

/// Abre o jogo fora das variáveis de onde a JVM lê opções extras (`launchEnv`), na pasta do jogo, desanexado,
/// com `stdin` escrito e fechado. Quando os dois pipes fecham e o processo sai: apaga os nativos, procura o relatório
/// de queda (código diferente de 0) e manda o `Exit`.
pub fn spawn(s: &Spawn, on: Sink) -> io::Result<Game> {
    let c = s.command;
    let mut cmd = std::process::Command::new(&c.program);
    cmd.args(&c.args).current_dir(&c.cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, _) in std::env::vars_os() {
        if super::blocked_env(&key.to_string_lossy()) {
            cmd.env_remove(&key);
        }
    }
    detach(&mut cmd);
    let mut child = cmd.spawn()?;
    // Escrever e fechar, como o `stdin.end` da 5.x; um jogo que já saiu não é erro.
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(s.stdin.as_bytes());
    }
    let out = child.stdout.take().expect("stdout com pipe");
    let err = child.stderr.take().expect("stderr com pipe");
    let watch = Arc::new(Mutex::new(Watch::new(s.player)));
    let started_at = s.started_at;
    let streams: [(Box<dyn Read + Send>, bool); 2] = [(Box::new(out), false), (Box::new(err), true)];
    let readers = streams.map(|(stream, stderr)| {
        let (watch, on) = (watch.clone(), on.clone());
        thread::spawn(move || pump(stream, stderr, watch, on, started_at))
    });

    let pid = child.id();
    let child = Arc::new(Mutex::new(child));
    let stopped = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (child, stopped, done) = (child.clone(), stopped.clone(), done.clone());
        let natives = s.natives.map(Path::to_path_buf);
        let game_dir = c.cwd.clone();
        thread::spawn(move || {
            for r in readers {
                let _ = r.join();
            }
            let code = wait(&child);
            done.store(true, SeqCst);
            if let Some(n) = natives {
                let _ = std::fs::remove_dir_all(n);
            }
            let crash_report = if code == Some(0) { None } else { newest_crash_report(&game_dir, started_at) };
            let started = lock(&watch).started;
            on(Event::Exit(Exit { code, started, stopped_by_player: stopped.load(SeqCst), crash_report }));
        });
    }
    Ok(Game { pid, child, stopped, done })
}
```

- [ ] **Step 4: Ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::game`
Expected: os 9 testes passam.

Rode o mesmo comando mais duas vezes: os testes de processo têm threads e não podem falhar às vezes. Se algum falhar uma vez, é defeito (ordem de eventos, trava): investigue, não aumente prazos.

- [ ] **Step 5: Commit**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/launch/mod.rs crates/launcher-core/src/launch/game.rs
git commit -m "feat(core): processo do jogo com ticket no stdin, log, início, parar e limpeza" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6 (controlador): revisão e resultado

- Revisão independente das Tasks 1 a 5 contra `vac.js`, `memory.js`, `vulkan.js`, `launchservice.js` (`watchGame`, `stop`, `newestCrashReport`, trecho do ticket) e `processbuilder.js` (`launchEnv`, `spawn`, `close`), com a lista de diferenças de propósito acima. Pedir atenção ao código só de Unix, que não foi compilado.
- `cargo test --workspace` e clippy limpos; os dois testes ignorados rodados com `--ignored` e a saída anotada.
- Seção "## Fase 4b" em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`: commits, resultado, o que ficou como está, o que não foi coberto e a lista para a 4c (ordem do Jogar: Java → `prepare::run` → sessão Microsoft → `ticket::obtain` → `build` com a pasta dos nativos e o `vac::unpack` → `game::spawn` com `ticket::stdin`; `loggable` no log; eventos na janela, bandeja e Discord; aviso de memória com `ram_mb` do `maxRAM` do perfil; Vulkan só quando `applies`; decidir se a sonda do Vulkan roda num processo à parte).
- Commit: `docs: resultado da Fase 4b`.
