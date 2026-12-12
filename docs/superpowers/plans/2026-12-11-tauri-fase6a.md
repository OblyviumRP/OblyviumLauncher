# Fase 6a — atualizador dentro do app

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O launcher em Tauri procura, baixa, confere e instala a versão nova dele mesmo pelo plugin oficial do Tauri, com o mesmo fluxo de tela da 5.x, e oferece o relatório quando uma atualização não reabre. É a última parte da interface que ainda é de mentira.

**Architecture:** O core ganha `update.rs` (endereço do feed por canal, marca da atualização pendente, `atualizacao.log`) e o relatório de falha da atualização em `crash/collect.rs`. A casca registra o `tauri-plugin-updater`, guarda a atualização achada e os bytes baixados num `UpdateState`, emite o evento `update` no formato do `UpdateEvent` da tela e recusa instalar com o jogo aberto. O `tauri.ts` troca os 5 métodos do mock. A identidade passa a ser a do beta.

**Tech Stack:** Rust (launcher-core, casca Tauri 2), `tauri-plugin-updater` 2.14 (novo), `serde_json` e `sha1`/redator já no core, React/TypeScript (`ui/src/backend/tauri.ts`, `ui/src/store/launcher.ts`).

**Spec:** `docs/superpowers/specs/2026-12-09-reescrita-tauri-design.md` seção 6 ("Updater") e seção 8 (Fase 6). A fonte do comportamento é a 5.x (mesma no worktree):
- `index.js` 16–28 (`atualizacao.log`, `atualizacao-pendente.json`), 42–123 (`initAutoUpdater`, `autoUpdateAction`)
- `ui/src/backend/electron.ts`: `onUpdate`/`checkForUpdate`/`checkForUpdateNow`/`downloadUpdate`/`installUpdate` 1473–1536, `pendingCrashReport`/`dismissCrashReport` 648–674, `allowPrerelease` 1274–1287
- `app/assets/js/crashreport.js` 401–446 (`pendingUpdateFailure`, `clearUpdateFailure`, `updateFailureReport`)
- `app/assets/js/core/launchservice.js` 576–590 (`LAUNCHER_DESATUALIZADO` dispara a busca)

## Decisões do Erick (2026-12-11)

- A Fase 6 é dividida em **6a** (este plano: atualizador no app, testado com feed local), **6b** (site aceita o feed do Tauri, `.sig` e `.app.tar.gz`, feed de beta, sem cache no JSON) e **6c** (CI com `tauri build` e o VAC dentro da CI, script de publicação, teste beta.1 → beta.2 pelo feed real nos três sistemas).
- O VAC passa a ser montado na CI (6c): a CI baixa o VacOblyvium, compila agente e mod e gera a chave da versão.
- A identidade do beta entra já: `identifier` `br.com.oblyvium.launcher.beta`, `productName` `Oblyvium Launcher Beta`.

## Decisões deste plano

- Feeds: estável `https://launcher.oblyvium.com.br/updates/latest-tauri.json`, beta `https://launcher.oblyvium.com.br/updates/latest-tauri-beta.json` (a 6b serve os dois). `allowPrerelease` ligado, ou versão atual com pré-lançamento (`6.0.0-beta.1`), escolhe o beta, como o `semver.prerelease` da 5.x. `OBLYVIUM_UPDATE_FEED` no ambiente troca o endereço (teste local; a assinatura continua conferida).
- Sem `dangerousInsecureTransportProtocol`: build de release só aceita `https`. O teste local usa instaladores de debug (`tauri build --debug`), onde o plugin só avisa.
- Instalação no Windows em modo `passive` (janelinha de progresso, sem clique). A 5.x instalava em silêncio; o `quiet` do Tauri não pede administrador e a documentação não recomenda. Diferença documentada.
- A marca `atualizacao-pendente.json` mantém os campos da 5.x (`de`, `para`, `em`): na Fase 8 a 5.x grava essa marca ao atualizar para a 6.0 e a 6.0 lê.
- A pasta de configuração continua `Oblyvium Launcher Tauri` (a pasta de dados é decisão da Fase 7).
- `installUpdate` passa a poder devolver `Promise` (o `invoke` não lança na hora); a store trata a recusa com `Promise.resolve(...).catch(showError)`.

## Global Constraints

- Identificadores, chaves e ids em inglês; texto do jogador em pt-BR, com os textos da 5.x: `Não foi possível verificar atualizações.`, `Jogo aberto` / `Feche o jogo antes de instalar a atualização.`, `Falha na atualização do launcher`.
- Nenhum teste fala com o site ou a internet; nenhum teste instala nada.
- A chave privada de assinatura do atualizador nunca passa pelo agente: o Erick gera, guarda e usa no próprio terminal. Só a chave pública entra no repositório.
- Nunca escrever em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher` (pastas da 5.x).
- `atualizacao.log` na pasta do launcher, linha `[<ISO>] [<NÍVEL>] <texto>`, vira `atualizacao.log.1` acima de 1 MiB.
- Busca: 10 s de limite (o `checkForUpdateNow` da 5.x); repete a cada 30 min depois da primeira.
- Em build de debug sem `OBLYVIUM_UPDATE_FEED` o atualizador não faz nada e o `checkForUpdateNow` devolve `none` (o `isDev` da 5.x).
- Clippy limpo com `-D warnings`; trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` em todo commit; commits locais.

## Review Focus

1. Sem internet ou feed fora do ar ao abrir e ao clicar em Jogar: um só evento `error`, o Jogar segue em até 10 s, nada de avisos repetidos a cada 30 min além do estado de erro (Task 3; teste no app).
2. Instalador com assinatura errada ou de outra chave: recusado antes de instalar, evento `error`, nada muda no disco (teste no app, Task 5).
3. Clicar em instalar com o jogo abrindo ou aberto: `Jogo aberto`, nenhuma marca gravada (Task 3, teste `install_refused_while_playing`).
4. Atualização que não reabre (instalador cancelado ou que falhou): na próxima abertura, um relatório com código -2 e `update {from, to}`; dispensar apaga a marca e não volta (Task 1, Task 4).
5. Busca periódica chegando no meio de um download: o download não recomeça nem perde os bytes, e um segundo `download_update` é ignorado (Task 3, teste `second_download_is_ignored`).

---

## Mapa de arquivos

| Arquivo | O quê |
|---|---|
| `crates/launcher-core/src/update.rs` (novo) | feed por canal, marca pendente, `atualizacao.log`, porcentagem |
| `crates/launcher-core/src/crash/collect.rs` | `update_failure_report` |
| `crates/launcher-core/src/lib.rs` | `pub mod update` |
| `src-tauri/Cargo.toml` | `tauri-plugin-updater` |
| `src-tauri/tauri.conf.json` | identidade do beta, `plugins.updater`, `createUpdaterArtifacts` |
| `src-tauri/src/update.rs` (novo) | `UpdateState` e comandos |
| `src-tauri/src/crash.rs` | relatório -2 no `pending_crash_report`, `dismiss` apaga a marca, `CrashDraft.update` |
| `src-tauri/src/play.rs` | `LAUNCHER_DESATUALIZADO` dispara a busca |
| `src-tauri/src/main.rs`, `tray.rs` | plugin, comandos, título e dica com o `productName` |
| `ui/src/backend/tauri.ts`, `types.ts`, `store/launcher.ts` | 5 métodos pelo Rust; `installUpdate` pode devolver `Promise` |

---

### Antes da Task 2: chave do atualizador (Erick)

- [ ] O Erick roda no próprio PowerShell (Win+R), com senha:

```powershell
cd E:\Oblyvium-Projects\OblyviumLauncher-tauri\src-tauri; npx tauri signer generate -w "$env:USERPROFILE\.tauri\oblyvium-updater.key"
```

- [ ] Guarda a chave privada e a senha no gerenciador de senhas (na 6c viram secrets da CI) e cola aqui só o conteúdo de `oblyvium-updater.key.pub`.

### Task 1: atualização no core

**Files:**
- Create: `crates/launcher-core/src/update.rs`
- Modify: `crates/launcher-core/src/lib.rs`, `crates/launcher-core/src/crash/collect.rs`

**Interfaces:**
- Consumes: `crash::{Report, ReportFile, Gpu, System}`, `crash::text::{Redactor, tail_lines}` e o leitor de arquivo do `collect` (o mesmo que o `launch_failure_report` usa para o `launcher.log`).
- Produces:
  - `pub const STABLE_FEED: &str`, `pub const BETA_FEED: &str` (os endereços acima)
  - `pub fn feed_url(current: &str, allow_prerelease: bool, override_url: Option<&str>) -> String`
  - `pub struct Pending { pub from: String, pub to: String, pub at_ms: i64 }` (JSON `de`, `para`, `em`)
  - `pub fn write_pending(launcher_dir: &Path, p: &Pending) -> io::Result<()>`
  - `pub struct UpdateFailure { pub from: String, pub to: String, pub at_ms: i64, pub current: String }`
  - `pub fn pending_failure(launcher_dir: &Path, current: &str, now_ms: i64) -> Option<UpdateFailure>`
  - `pub fn clear_pending(launcher_dir: &Path)`
  - `pub fn log(launcher_dir: &Path, level: &str, text: &str)`
  - `pub fn percent(done: u64, total: Option<u64>) -> u8`
  - `crash::collect::update_failure_report(launcher_dir: &Path, f: &UpdateFailure, redactor: &Redactor, gpus: Vec<Gpu>, now_ms: i64) -> Report`

- [ ] **Step 1: Escrever os testes (corpos com `todo!()`)**

```rust
#[test]
fn feed_follows_the_channel() {
    assert_eq!(feed_url("6.0.0", false, None), STABLE_FEED);
    assert_eq!(feed_url("6.0.0", true, None), BETA_FEED);
    assert_eq!(feed_url("6.0.0-beta.1", false, None), BETA_FEED);
    assert_eq!(feed_url("6.0.0", false, Some("http://127.0.0.1:8123/f.json")), "http://127.0.0.1:8123/f.json");
    assert_eq!(feed_url("6.0.0", false, Some("  ")), STABLE_FEED);
}

#[test]
fn pending_marker_round_trip_and_window() {
    // grava {de: "6.0.0-beta.1", para: "6.0.0-beta.2", em: 1_000}
    // atual = "6.0.0-beta.2" e now = 1_000 + 4 min: None e a marca some (reabriu a tempo)
    // marca de novo; atual = "6.0.0-beta.1": Some { current: "6.0.0-beta.1", .. } e a marca fica
    // atual = "6.0.0-beta.2", now = 1_000 + 6 min: Some (reabriu tarde)
    // arquivo quebrado ou `em` que não é número: None
    // clear_pending: arquivo some; chamar de novo não falha
}

#[test]
fn update_log_rotates_over_one_mib() {
    // log(dir, "INFO", "a") escreve uma linha que começa com "[" e termina em "[INFO] a\n"
    // atualizacao.log com 1 MiB + 1 byte: o próximo log renomeia para atualizacao.log.1 e começa outro
}

#[test]
fn percent_rounds_like_the_5x() {
    assert_eq!(percent(0, Some(200)), 0);
    assert_eq!(percent(1, Some(200)), 1); // Math.round(0.5)
    assert_eq!(percent(199, Some(200)), 100);
    assert_eq!(percent(50, None), 0);
    assert_eq!(percent(300, Some(200)), 100);
}

#[test]
fn update_failure_report_matches_the_5x() {
    // falha {from "6.0.0-beta.1", to "6.0.0-beta.2", at_ms: T, current "6.0.0-beta.1"}, com
    // atualizacao.log.1 e atualizacao.log contendo um token do redator
    // files[0].name == "atualizacao.txt", conteúdo começa com
    //   "Description: Falha na atualização do launcher\nDe 6.0.0-beta.1 para 6.0.0-beta.2, clique em "
    //   e termina com "O launcher continua na 6.0.0-beta.1; a 6.0.0-beta.2 não foi instalada.\n"
    // com current == to e now = T + 7 min: "A versão 6.0.0-beta.2 foi instalada, mas o launcher só abriu de novo 7 min depois do clique."
    // files seguintes: "atualizacao.log.1" e depois "atualizacao.log", com o token como [oculto]
    // system.java == "desconhecido", system.max_ram_mb == 0, system.mods vazio
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core update`
Expected: FAIL nos 5 testes com `not yet implemented`.

- [ ] **Step 3: Implementar**

`UPDATE_REOPEN_MS` = 5 min. `pending_failure` porta o `pendingUpdateFailure`: reabriu na versão `para` dentro da janela → apaga a marca e `None`. O ISO do `clique em` e do log é o `iso()` que o `collect` já usa. `system` vem do `crash::collect::system` com Java `desconhecido` e RAM máxima 0.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core update`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat(core): feed, marca e relatório da atualização como na 5.x`

### Task 2: identidade do beta e o plugin

**Files:**
- Modify: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/src/main.rs`, `src-tauri/src/tray.rs`

**Interfaces:**
- Produces: plugin registrado (`tauri_plugin_updater::Builder::new().build()`); título da janela e dica da bandeja = `app.package_info().name`.

- [ ] **Step 1:** `tauri-plugin-updater = "2.14"` na casca.
- [ ] **Step 2:** `tauri.conf.json`: `productName` `Oblyvium Launcher Beta`, `identifier` `br.com.oblyvium.launcher.beta`, `bundle.createUpdaterArtifacts: true`, `plugins.updater: { "pubkey": "<conteúdo do .pub do Erick>", "endpoints": ["https://launcher.oblyvium.com.br/updates/latest-tauri.json"], "windows": { "installMode": "passive" } }`. Sem `dangerousInsecureTransportProtocol`.
- [ ] **Step 3:** registrar o plugin no `main.rs`; título da janela (hoje `"Oblyvium Launcher"` em `main.rs:67`) e a dica da bandeja (`tray.rs:26`) pelo `package_info().name`.
- [ ] **Step 4: Verificar**

Run: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`
Expected: tudo verde; `npx tauri dev` abre com o título `Oblyvium Launcher Beta` (conferido na Task 5).

- [ ] **Step 5: Commit** — `feat(casca): identidade do beta e plugin do atualizador`

`tauri build` passa a exigir `TAURI_SIGNING_PRIVATE_KEY` no ambiente (para gerar os `.sig`); `tauri dev` e `cargo test` não.

### Task 3: comandos do atualizador

**Files:**
- Create: `src-tauri/src/update.rs`
- Modify: `src-tauri/src/main.rs`, `src-tauri/src/play.rs`

**Interfaces:**
- Consumes: Task 1 (`feed_url`, `write_pending`, `log`, `percent`); `play::PlayState{busy, game}` (o mesmo teste de "jogo aberto" do `delete_instance`); `config.allowPrerelease` pelo `commands::lock`.
- Produces:
  - Evento `update` com o JSON do `UpdateEvent` da tela: `{"kind":"checking"}`, `{"kind":"available","version"}`, `{"kind":"progress","percent"}`, `{"kind":"ready","version"}`, `{"kind":"none"}`, `{"kind":"error","message":"Não foi possível verificar atualizações."}`
  - `#[tauri::command] check_update(app)` — sem esperar; emite `checking` e depois `available`/`none`/`error`
  - `#[tauri::command] async check_update_now(app) -> String` — `"none"`, `"update"` ou `"error"`; também emite os eventos
  - `#[tauri::command] download_update(app)` — emite `progress` e `ready`, ou `error`
  - `#[tauri::command] install_update(app) -> Result<(), UserErr>`
  - `pub fn spawn_check(app: &AppHandle)` (para o `play.rs`)
  - `UpdateState { found: Mutex<Option<Update>>, bytes: Mutex<Option<Vec<u8>>>, downloading: AtomicBool }`

- [ ] **Step 1: Testes das partes puras (stubs com `todo!()`)**

```rust
#[test]
fn events_have_the_ui_shape() {
    assert_eq!(serde_json::to_value(Event::Available { version: "6.0.1".into() }).unwrap(), json!({"kind": "available", "version": "6.0.1"}));
    assert_eq!(serde_json::to_value(Event::Progress { percent: 42 }).unwrap(), json!({"kind": "progress", "percent": 42}));
    assert_eq!(serde_json::to_value(Event::None).unwrap(), json!({"kind": "none"}));
    assert_eq!(serde_json::to_value(Event::error()).unwrap(), json!({"kind": "error", "message": "Não foi possível verificar atualizações."}));
}

#[test]
fn install_refused_while_playing() {
    // can_install(busy = true, game = false) e (false, true): Err com título "Jogo aberto" e
    // mensagem "Feche o jogo antes de instalar a atualização."; (false, false): Ok
}

#[test]
fn second_download_is_ignored() {
    // let s = UpdateState::default(); s.start_download() == true; de novo == false; s.finish_download(); start == true
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p oblyvium-launcher update`
Expected: FAIL com `not yet implemented`.

- [ ] **Step 3: Implementar**

Updater por `app.updater_builder().endpoints(vec![url])?.timeout(10 s).build()?.check()`; `url` = `feed_url(versão do app, allowPrerelease, OBLYVIUM_UPDATE_FEED)`. Em debug sem `OBLYVIUM_UPDATE_FEED`: `check_update` não emite nada e `check_update_now` devolve `"none"`. Erro de qualquer passo: `log(dir, "ERRO", "Falha no atualizador: <erro>")` e evento `error`. `download_update` sem atualização achada ou com download em curso não faz nada; com bytes: `log("INFO", "Atualização <v> baixada")`. `install_update`: `can_install`, `log("INFO", "Jogador clicou em atualizar; fechando para instalar")`, `write_pending` (falha só vai para o log, como na 5.x), `update.install(bytes)`; fora do Windows, `app.restart()` depois. Ao abrir o app: `log("INFO", "Launcher <v> aberto em <exe>")`. No `play.rs`, `Fallback` ou `Refused` com `failure.code == "LAUNCHER_DESATUALIZADO"` chama `update::spawn_check`.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test --workspace` e clippy
Expected: PASS, clippy limpo.

- [ ] **Step 5: Commit** — `feat(casca): procurar, baixar e instalar a atualização`

### Task 4: relatório da atualização e a tela

**Files:**
- Modify: `src-tauri/src/crash.rs`, `ui/src/backend/tauri.ts`, `ui/src/backend/types.ts`, `ui/src/store/launcher.ts`

**Interfaces:**
- Consumes: Task 1 (`pending_failure`, `clear_pending`, `update_failure_report`); Task 3 (comandos e evento `update`).
- Produces: `CrashDraft.update: Option<UpdateInfo { from, to }>` (`skip_serializing_if = "Option::is_none"`).

- [ ] **Step 1: Teste (falha primeiro)**

```rust
#[test]
fn update_failure_draft_json() {
    // draft do relatório -2: serverId "launcher", code -2, "update": {"from": "6.0.0-beta.1", "to": "6.0.0-beta.2"}
    // e volta igual pelo Deserialize; um rascunho sem update não tem a chave "update"
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p oblyvium-launcher crash`
Expected: FAIL.

- [ ] **Step 3: Implementar**

`pending_crash_report` olha primeiro `pending_failure(launcher_dir, versão do app, agora)`: se houver, devolve o relatório -2 (redator de todas as contas, placas de vídeo) antes do `hs_err`. `dismiss_crash_report` também chama `clear_pending`. No `tauri.ts`: `onUpdate` escuta `update` e pede a primeira busca, depois `setInterval` de 30 min (o `ready` da 5.x); `checkForUpdate` → `check_update`; `checkForUpdateNow` → `check_update_now` (erro do `invoke` vira `'error'`); `downloadUpdate` → `download_update`; `installUpdate` → `invoke('install_update').catch(rethrow('Jogo aberto'))`. `types.ts`: `installUpdate(): void | Promise<void>`. Store: os dois lugares que chamam `installUpdate()` passam a `Promise.resolve(b.installUpdate()).catch((err) => get().showError(err))`. Tirar o `shortcut:` do atualizador e atualizar o comentário do topo do `tauri.ts` (nada mais vem do mock).

- [ ] **Step 4: Verificar**

Run: `cargo test --workspace`, clippy, `npx tsc --noEmit -p .` e `npx vitest run` em `ui/`
Expected: tudo verde; nenhum método do `Backend` vem do `...mock`.

- [ ] **Step 5: Commit** — `feat(tela): atualizador pelo Rust e relatório da atualização`

### Task 5: teste no app (com o Erick)

Feed local servido de uma pasta só para isso, instaladores de debug com a chave do Erick. O Erick define `TAURI_SIGNING_PRIVATE_KEY` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` no próprio PowerShell; o agente monta o `latest-tauri.json` a partir dos `.sig` gerados.

- [ ] Gerar `6.0.0-beta.1` e `6.0.0-beta.2`: `npx tauri build --debug --config '{"version":"6.0.0-beta.N"}'` (Erick, Win+R), copiar cada `*-setup.exe` e `.sig` para `target\feed-teste\`. Se o build de debug não gerar o `.sig`, o Erick assina com `npx tauri signer sign <setup.exe>` (mesmas variáveis).
- [ ] Servir `target\feed-teste\` em `http://127.0.0.1:8123/` e instalar a beta.1; abrir com `$env:OBLYVIUM_UPDATE_FEED="http://127.0.0.1:8123/latest-tauri.json"`.
- [ ] Conferir:
  - título e bandeja `Oblyvium Launcher Beta`;
  - aviso "Atualização 6.0.0-beta.2 disponível" e o Jogar pedindo para atualizar;
  - download com porcentagem na tarefa, janelinha do instalador, launcher volta na beta.2 (Sobre);
  - com o jogo aberto, instalar recusa com "Jogo aberto";
  - `.sig` trocado por outro arquivo: erro, nada instalado;
  - feed fora do ar: "Não foi possível verificar atualizações." e o Jogar segue;
  - marca `atualizacao-pendente.json` com `para` diferente da versão atual: relatório -2 ao abrir, com `atualizacao.txt` e o log; dispensar e reabrir: não volta;
  - `atualizacao.log` com as linhas de abrir, baixar e clicar;
  - datas das pastas da 5.x iguais antes e depois.
- [ ] Desinstalar a beta de teste e apagar `target\feed-teste\` no fim.

### Task 6: revisão e resultados

- [ ] Revisão final da branch (modelo mais capaz), uma rodada de correções com RED→GREEN.
- [ ] Seção "Fase 6a" no `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`: commits, testes, teste no app, diferenças da 5.x (modo `passive`, feeds JSON por canal, só `https` em release), menores que ficaram.
- [ ] Memória atualizada; próximo: 6b (site).
