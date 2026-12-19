# Fase 5c — skins e relatórios de falha no app

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O launcher em Tauri troca skin e capa da conta Microsoft, guarda a biblioteca de skins e monta e envia os relatórios de queda, de falha ao abrir e de log como a 5.x, com a mesma interface.

**Architecture:** O core ganha `skins.rs` (API de perfil do Minecraft e biblioteca local) e o módulo `crash/` (texto do relatório, coleta dos arquivos, teste de rede, eventos e placas de vídeo do Windows, envio). A casca guarda a última saída do jogo e a última falha no `PlayState`, grava o `launcher.log` e expõe os comandos. O `tauri.ts` troca os 16 métodos que ainda são do mock ou devolvem `null`. Fecha a Fase 5.

**Tech Stack:** Rust (launcher-core, casca Tauri 2), `reqwest` (+ feature `multipart`), `hickory-resolver`, `sysinfo`, `base64`, `sha1` (já no core), `tauri-plugin-dialog` (já na casca), React/TypeScript (`ui/src/backend/tauri.ts`).

**Spec:** não há spec à parte. A fonte é a 5.x (mesma no worktree):
- `app/assets/js/core/skins.js` (todo)
- `app/assets/js/crashreport.js` (todo, menos `pendingUpdateFailure`, `clearUpdateFailure` e `updateFailureReport`)
- `ui/src/backend/electron.ts`: `REPORT_*` e `reportState` 75–96, `failed` 332–337, `bufToDataUrl`/`dataUrlToBuffer`/`mcToken`/`libraryEntry` 389–415, `launch` 571–603, relatórios 608–735, skins 1353–1432
- `index.js` 193–199 (`GPU_INFO`)
- `app/assets/js/core/launchservice.js` 517, 604, 707 (o que o `onExit` leva)

## Decisões do Erick (2026-12-11)

- Placas de vídeo: o Electron dava o `getGPUInfo`; aqui vêm de uma consulta ao Windows pelo PowerShell (`Win32_VideoController`), como os eventos do Windows que o relatório já lê.
- Falha na atualização do launcher (`atualizacao-pendente.json`): fica para a fase do atualizador, que é quem grava a marca. O `pendingCrashReport` aqui só olha o `hs_err` pendente.
- Segredos tirados do relatório: o `accessToken` **e** o `microsoft.access_token` e o `microsoft.refresh_token` de **todas** as contas salvas (a 5.x tirava só o `accessToken` da conta escolhida). Diferença documentada.
- O estado dos relatórios de log (último envio e hashes enviados, `localStorage oblyvium.relatorios` na 5.x) vai para `relatorios.json` na pasta do launcher (`AppState.launcher_dir`), como o `selectedInstance` foi para o `config.json`.

## Global Constraints

- Identificadores, chaves e ids em inglês; só o texto do jogador em pt-BR, com os mesmos textos da 5.x (passam pelo `t()` da tela). Os textos que vão no relatório (`[oculto]`, `[... cortado ...]`, `Teste de rede em …`) são os da 5.x, letra por letra: o site e a staff leem.
- Nenhum teste fala com a Mojang, o site (`api.oblyvium.com.br`) ou a internet: `testserver`, endereços injetados, PowerShell injetado.
- Nunca escrever em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher` (pastas da 5.x).
- Skins: `https://api.minecraftservices.com/minecraft/profile`; PNG de 64×64 ou 64×32, até 256 KiB; biblioteca até 60 skins em `<dados>/skins/library.json` + `<id>.png`; nome até 32 caracteres, sem controle, vazio vira `Skin`; texturas só de `textures.minecraft.net` (http vira https).
- Relatório: `CRASH_URL` = `OBLYVIUM_CRASH_URL` ou `https://api.oblyvium.com.br/api/launcher/crash`; `MAX_FILE_CHARS` 500000; `LOG_LINES` 1500; segredo só com 8+ caracteres; `user-agent` `OblyviumRP/OblyviumLauncher/<versão>`; tempo 30 s, sem repetir.
- Relatório de log: espera de 10 min entre envios; guarda os últimos 50 hashes.
- Teste de rede: 4 conexões TCP de 1500 ms; ping de status com limite de 5 s; site `https://api.oblyvium.com.br` por `HEAD` com 4 s; SRV só quando a porta é 25565.
- PowerShell: `-NoProfile -NonInteractive -Command`, sem janela (`CREATE_NO_WINDOW`), 20 s, saída até 4 MiB; qualquer erro vira `None`.
- Clippy limpo com `-D warnings`; trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` em todo commit; commits locais, sem push.

## Review Focus

1. Token de qualquer conta, nome de usuário do Windows num caminho ou `--accessToken x` dentro do `latest.log`, do `hs_err` ou do `launcher.log`: saem como `[oculto]`/`%USERPROFILE%` antes de o rascunho sair do Rust (Task 2 e Task 6).
2. Skin que não é PNG, 64×63 ou acima de 256 KiB, pelo arquivo, pela biblioteca ou pelo data URL: recusada com o texto da 5.x antes de qualquer pedido à Mojang (Task 1).
3. `library.json` editado por fora com `"file": "../../x.png"` ou id com `/`: só o nome do arquivo é usado, nada fora de `<dados>/skins` é lido ou apagado (Task 1).
4. `latest.log` de centenas de MB, ou 10000 linhas iguais: o arquivo do relatório fica em até 1500 linhas e 500000 caracteres, com as repetidas dobradas (Task 2).
5. Enviar sem internet ou com o site recusando: "Relatório não enviado" com a mensagem do site quando ela vier, e o relatório de log não conta para a espera nem para os hashes (Task 4 e Task 6).

---

## Mapa de arquivos

| Arquivo | O quê |
|---|---|
| `crates/launcher-core/src/skins.rs` (novo) | perfil, skin, capa, textura e biblioteca |
| `crates/launcher-core/src/crash/mod.rs` (novo) | tipos `Report`, `System`, `Gpu`, `ReportFile` |
| `crates/launcher-core/src/crash/text.rs` (novo) | redator e textos (cortar, dobrar, mods, Java, RAM, quedas, eventos) |
| `crates/launcher-core/src/crash/collect.rs` (novo) | arquivos do relatório, `hs_err` pendente, visto, `launcher.log`, falha ao abrir |
| `crates/launcher-core/src/crash/net.rs` (novo) | teste de rede e envio |
| `crates/launcher-core/src/crash/windows.rs` (novo) | eventos do Windows e placas de vídeo pelo PowerShell |
| `crates/launcher-core/src/status.rs` | `srv` vira `pub(crate)` |
| `crates/launcher-core/Cargo.toml` | feature `multipart` no `reqwest` |
| `src-tauri/src/skins.rs` (novo) | comandos das skins |
| `src-tauri/src/crash.rs` (novo) | comandos dos relatórios; `relatorios.json` |
| `src-tauri/src/play.rs` | `last_exit` e `last_failure` no `PlayState`; `failed` no Jogar e no Verificar |
| `src-tauri/src/main.rs` | registrar os comandos |
| `ui/src/backend/tauri.ts` | 16 métodos pelo Rust |
| `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` | seção "Fase 5c" |

---

### Task 1: skins no core

**Files:**
- Create: `crates/launcher-core/src/skins.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod skins;`), `crates/launcher-core/Cargo.toml` (`reqwest` com `"multipart"`)

**Interfaces:**
- Produces:
  - `pub enum SkinError { TooLarge, NotPng, BadSize(u32, u32), Network, Unauthorized, RateLimited, Http(u16), BadUrl, NotFound, LibraryFull, Io(String) }` com `code(&self) -> &'static str` (`TOO_LARGE`, `NOT_PNG`, `BAD_SIZE`, `NETWORK`, `UNAUTHORIZED`, `RATE_LIMITED`, `HTTP`, `BAD_URL`, `NOT_FOUND`, `LIBRARY_FULL`, `IO`) e `Display` com o texto da 5.x. `Network` tem dois textos na 5.x: `"Sem conexão com os servidores do Minecraft."` na API e `"Sem conexão para baixar a skin."` na textura — use `NetworkTexture` como variante à parte (código `NETWORK` também). `Http` também: `"Os servidores do Minecraft recusaram o pedido ({n})."` e `"Não foi possível baixar a skin ({n})."` → `HttpTexture(u16)`.
  - `#[derive(Serialize)] pub struct Profile { skin: Option<ActiveSkin>, capes: Vec<Cape> }`, `ActiveSkin { url, variant }`, `Cape { id, alias, url, active }` — o JSON é o `SkinProfile` de `ui/src/backend/types.ts` (a 5.x mandava também `id` e `name`, que a tela não lê: ficam de fora).
  - `pub struct Api { base: String }` com `Api::live()` e `Api::at(base)`; `async fn profile(&self, c: &Client, token: &str) -> Result<Profile, SkinError>`, `upload(&self, c, token, png: &[u8], variant: &str)`, `reset(&self, c, token)`, `set_cape(&self, c, token, cape: Option<&str>)`.
  - `pub async fn download_texture(c: &Client, url: &str) -> Result<Vec<u8>, SkinError>`; para teste, `download_texture_with(c, url, host_ok: &dyn Fn(&str) -> bool)` (a pública passa `|h| h == "textures.minecraft.net"`).
  - `#[derive(Serialize, Deserialize, Clone)] pub struct LibraryEntry { id, name, variant, file, hash, #[serde(rename = "addedAt")] added_at }`
  - `pub fn validate(png: &[u8]) -> Result<(), SkinError>`, `pub fn variant_of(v: &str) -> &'static str`, `pub fn library(data: &Path) -> Vec<LibraryEntry>`, `pub fn read_library_skin(data, id) -> Result<(LibraryEntry, Vec<u8>), SkinError>`, `pub fn add_to_library(data, png, name, variant) -> Result<LibraryEntry, SkinError>`, `pub fn update_library_entry(data, id, name: Option<&str>, variant: Option<&str>) -> Result<LibraryEntry, SkinError>`, `pub fn remove_from_library(data, id) -> Result<(), SkinError>`.

- [ ] **Step 1: Write the failing tests** em `skins.rs`:
  - `validate_follows_the_5x`: PNG 64×64 e 64×32 passam; 64×63 → `BadSize(64, 63)` com texto `"A skin precisa ter 64×64 pixels (este arquivo tem 64×63)."`; bytes `b"GIF89a…"` → `NotPng`; 256 KiB + 1 → `TooLarge`. Monte o cabeçalho PNG à mão (assinatura + `IHDR` + largura/altura big-endian).
  - `profile_calls_follow_the_5x` (servidor de teste): `GET /minecraft/profile` com `Authorization: Bearer T` devolve `{"skins":[{"state":"INACTIVE",…},{"state":"ACTIVE","url":"u","variant":"SLIM"}],"capes":[{"id":"c","alias":"A","url":"cu","state":"ACTIVE"}]}` → `Profile { skin: Some(url "u", variant "slim"), capes: [active true] }`; 401 → `Unauthorized`; 429 → `RateLimited`; 500 → `Http(500)`; endereço morto (`dead_base`) → `Network`; `set_cape(None)` faz `DELETE /minecraft/profile/capes/active`, `set_cape(Some("c"))` faz `PUT` com corpo `{"capeId":"c"}` e `Content-Type: application/json`; `reset` faz `DELETE …/skins/active`; `upload` faz `POST …/skins` multipart com campos `variant` e `file` (nome `skin.png`, `image/png`); corpo vazio na resposta → perfil vazio.
  - `texture_only_from_minecraft_net`: `ftp://textures.minecraft.net/a` e `https://outro.net/a` → `BadUrl` sem pedido; pelo `download_texture_with` com `host_ok` aceitando o servidor de teste, um PNG 64×64 volta os bytes e um texto qualquer → `NotPng`. (A troca de `http` por `https` não dá para testar no `testserver`; fica para a revisão.)
  - `library_dedupes_limits_and_stays_inside`: adicionar o mesmo PNG duas vezes devolve a mesma entrada; nome `"\u{1}  "` vira `"Skin"`, nome de 40 letras vira 32; 61ª skin → `LibraryFull` com `"A biblioteca aceita até 60 skins."`; `library.json` com `"file": "../../fora.png"` e um `fora.png` ao lado da pasta de dados: `read_library_skin` lê `skins/fora.png` (não existe → erro de leitura), `remove_from_library` não apaga o `fora.png` de fora; `library.json` quebrado ou que não é lista → lista vazia; entrada sem `id`/`file` string some.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p launcher-core skins::`
Expected: FAIL (o módulo não existe)

- [ ] **Step 3: Implement** em `skins.rs`. `library.json` gravado por `download::write_atomic` (a 5.x usava `.tmp` + move) com 2 espaços; id = 12 hex aleatórios (`ring::rand`); `hash` = sha1 hex; `added_at` = ISO como `config::profiles::now_iso()`. `variant_of`: `"slim"` sem caixa vira `slim`, o resto `classic`. Arquivo da entrada só pelo `Path::file_name` do `file` (o `path.basename` da 5.x).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p launcher-core skins::`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/skins.rs crates/launcher-core/src/lib.rs crates/launcher-core/Cargo.toml Cargo.lock
git commit -m "feat(core): skins e biblioteca como na 5.x"
```

---

### Task 2: texto do relatório

**Files:**
- Create: `crates/launcher-core/src/crash/mod.rs`, `crates/launcher-core/src/crash/text.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod crash;`)

**Interfaces:**
- Produces (em `crash/mod.rs`, JSON igual ao `CrashDraft` da tela; todos com `Serialize, Deserialize, Clone, Debug, PartialEq`, porque a tela devolve o rascunho no `send_crash_report`):
  - `pub struct ReportFile { pub name: String, pub content: String }`
  - `pub struct Gpu { pub name, pub vendor, pub driver }`
  - `pub struct System { pub os: String, pub java: String, #[serde(rename = "totalRamMb")] pub total_ram_mb: u64, #[serde(rename = "maxRamMb")] pub max_ram_mb: u64, pub mods: Vec<String>, pub gpus: Vec<Gpu> }`
  - `pub struct Report { pub files: Vec<ReportFile>, pub system: System }`
- Produces (em `crash/text.rs`):
  - `pub struct Redactor` com `Redactor::new(secrets: &[String], home: Option<&str>, user: Option<&str>)` e `redact(&self, text: &str) -> String` — as regras do `redactor` da 5.x, na mesma ordem.
  - `pub fn head(text: &str) -> String`, `pub fn fold_repeats(lines: &[&str]) -> Vec<String>`, `pub fn tail_lines(text: &str) -> String`, `pub fn mods_from_log(log: &str) -> Vec<String>`, `pub fn java_from(texts: &[&str]) -> String`, `pub fn ram_mb(v: &str) -> u64`, `pub fn drops_from_log(log: &str) -> Vec<String>`, `pub fn drop_file(drops: &[String]) -> String`, `pub fn events_text(json: &str) -> Option<String>` (`textoEventos`).
  - Tamanhos em caracteres (`chars`), não bytes: a 5.x contava unidades UTF-16; ruling se aparecer diferença em emoji.

- [ ] **Step 1: Write the failing tests** em `text.rs`, com os valores da 5.x:
  - `redactor_hides_secrets_paths_and_tokens`: segredos `["abcdefgh", "curto"]`, home `C:\Users\Joao`, user `Joao` sobre `"abcdefgh curto --accessToken xyz\nUSERNAME=Joao\nC:\Users\Joao\a C:/Users/Joao/b D:\Users\Joao\c"` → `"[oculto] curto --accessToken [oculto]\nUSERNAME=[oculto]\n%USERPROFILE%\a %USERPROFILE%/b D:\Users\[oculto]\c"`.
  - `tail_lines_folds_and_cuts`: 3 linhas `[10:00:00] x`, `[10:00:01] x`, `[10:00:02] x` → `"[10:00:00] x\n[... linha repetida mais 2 vezes ...]"`; 2000 linhas diferentes → começa com `"[... início cortado ...]\n"` e tem 1501 linhas; linha de 600000 caracteres → `"[... início cortado ...]\n"` + os últimos 500000; `head` de 500001 caracteres termina em `"\n[... cortado ...]"`.
  - `mods_java_ram_follow_the_5x`: `"Loading 2 mods:\n\t- fabric 1.0\n\t- sodium 0.5\n\t\t\\-- sub\n[x]"` → `["fabric 1.0", "sodium 0.5"]`; sem a linha → `[]`; `java_from(["  Java Version: 21.0.3, Eclipse"])` → `"21.0.3, Eclipse"`; `"# JRE version: OpenJDK (17)"` → `"OpenJDK (17)"`; nada → `"desconhecido"`; `ram_mb("4G")` 4096, `"2048m"` 2048, `"x"` 0.
  - `drops_skip_server_side_reasons`: linhas `[12:00:00] [Netty/WARN]: Client disconnected with reason: Timed out`, `… reason: Server closed`, `… reason: You are banned` → `["[12:00:00] Timed out"]`; `drop_file` → `"Description: Queda do servidor\n[12:00:00] Timed out\n"`.
  - `events_keep_only_java`: JSON lista com um evento cujo `texto` tem `javaw.exe` e outro sem → só o primeiro, formato `"[hora] fonte (1000)\ntexto\n"`; objeto único vira lista; JSON quebrado → `None`; nenhum de Java → `None`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p launcher-core crash::text`
Expected: FAIL

- [ ] **Step 3: Implement** em `crash/text.rs` e os tipos em `crash/mod.rs`. Regex com `regex::escape` nos segredos e no home; `(?i)` onde a 5.x usa `i`, `(?m)` onde usa `m`. Os limites de `mods_from_log` (200 caracteres, 500 mods), de `java_from` (160) e de `drops_from_log` (300, últimos 50) vêm da 5.x.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p launcher-core crash::text`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/crash crates/launcher-core/src/lib.rs
git commit -m "feat(core): texto do relatório de falha como na 5.x"
```

---

### Task 3: coleta dos arquivos, Windows e falha ao abrir

**Files:**
- Create: `crates/launcher-core/src/crash/collect.rs`, `crates/launcher-core/src/crash/windows.rs`

**Interfaces:**
- Consumes: Task 2.
- Produces (em `windows.rs`):
  - `pub type Run<'a> = &'a (dyn Fn(&str) -> Option<String> + Sync)`; `pub fn powershell(script: &str) -> Option<String>` (o `rodarPowerShell`, com as regras das Global Constraints).
  - `pub fn events_since(started_at_ms: Option<i64>, now_ms: i64, run: Run) -> Option<String>` — `None` fora do Windows; minutos = `min(1440, ceil((now - (started ?? now - 3600000)) / 60000) + 2)`; o script da 5.x, letra por letra.
  - `pub fn gpus(run: Run) -> Vec<Gpu>` — script `[Console]::OutputEncoding = [Text.Encoding]::UTF8; @(Get-CimInstance Win32_VideoController | Select-Object Name, AdapterCompatibility, DriverVersion) | ConvertTo-Json -Compress`; tira quem tem `AdapterCompatibility` `Microsoft` (o `0x1414` da 5.x); até 8; `name` 200, `vendor` 120, `driver` 120 caracteres; `vendor` normaliza `NVIDIA`/`Advanced Micro Devices, Inc.`→`AMD`/`Intel Corporation`→`Intel`, o resto como veio.
- Produces (em `collect.rs`):
  - `pub struct Collect<'a> { pub game_dir: &'a Path, pub crash_report: Option<&'a Path>, pub started_at_ms: Option<i64>, pub max_ram_mb: u64, pub redactor: &'a Redactor, pub gpus: Vec<Gpu>, pub tmp_dir: &'a Path, pub events: Option<String> }` — `events` já buscado (ou `None`), para a casca pular quando há quedas.
  - `pub fn collect(c: &Collect) -> Report` — a ordem dos arquivos da 5.x: crash report, `hs_err` (pasta do jogo, senão o mais novo do `tmp_dir` com `KnotClient` ou `net.minecraft`), `travamentos/travamento-*.txt`, `latest.log` (`tail_lines`), `eventos-windows.txt`; "mais novo" vale com 2 s de folga antes do `started_at`.
  - `pub fn system(java: String, max_ram_mb: u64, mods: Vec<String>, gpus: Vec<Gpu>) -> System` — `os` = `"{long_os_version} {kernel_version} ({node_arch})"` pelo `sysinfo` (ruling: a 5.x usava `os.version()`/`os.release()`), cortado em 160; RAM total pelo `sysinfo`.
  - `pub fn session_drops(game_dir: &Path, started_at_ms: i64) -> Vec<String>`
  - `pub struct Pending { pub game_dir: PathBuf, pub server_id: String, pub mtime_ms: i64 }`, `pub fn pending_hs_err(instances_dir: &Path, seen_ms: Option<i64>, now_ms: i64) -> Option<Pending>` — pastas de `instances` menos `.perfis`, mais `.perfis/<p>/<servidor>`; janela de 24 h.
  - `pub fn read_seen(launcher_dir: &Path) -> Option<i64>`, `pub fn write_seen(launcher_dir: &Path, ms: i64)` (arquivo `crash-visto`).
  - `pub struct Failure { pub context: String, pub server_id: String, pub title: String, pub message: String, pub detail: String, pub at_ms: i64 }`, `pub fn log_failure(launcher_dir: &Path, f: &Failure)` (`registrarFalha`: `launcher.log`, gira para `launcher.log.1` acima de 1 MiB), `pub fn launch_failure_report(launcher_dir: &Path, f: &Failure, redactor: &Redactor, gpus: Vec<Gpu>) -> Report`.

- [ ] **Step 1: Write the failing tests**
  - `windows.rs` `events_and_gpus_parse_the_powershell_output`: `run` falso que guarda o script e devolve um JSON; `events_since(Some(now - 600000), now, run)` manda `AddMinutes(-12)` e devolve o texto do evento de Java; saída vazia → `None`; `gpus` com `[{"Name":"RTX 3060","AdapterCompatibility":"NVIDIA","DriverVersion":"32.0"},{"Name":"Microsoft Basic Display Adapter","AdapterCompatibility":"Microsoft","DriverVersion":"10"}]` → um só, vendor `NVIDIA`; objeto único (uma placa) também vira lista; `run` → `None` dá `[]`.
  - `collect.rs` `collect_picks_files_like_the_5x`: pasta temporária com `crash-reports/c.txt` (texto com `Java Version: 21` e o token `segredo123`), `hs_err_pid1.log` novo, `hs_err_pid2.log` com data de 3 h antes (some), `travamentos/travamento-2026-12-11.txt`, `logs/latest.log` com `Loading 1 mods:\n\t- a 1\n`; `events: Some("e")` → nomes na ordem `c.txt`, `hs_err_pid1.log`, `travamento-2026-12-11.txt`, `latest.log`, `eventos-windows.txt`; o token virou `[oculto]`; `system.java` `"21"`; `system.mods` `["a 1"]`. Use `File::set_modified` para as datas.
  - `pending_hs_err_scans_profiles_and_respects_seen`: `instances/rp/hs_err_pid1.log` e `instances/.perfis/p1/rp2/hs_err_pid2.log` (mais novo) → `server_id` `rp2`; com `seen` depois dos dois → `None`; arquivo de 25 h antes → `None`.
  - `failure_log_rotates_and_report_has_falha_txt`: `log_failure` acima de 1 MiB cria `launcher.log.1`; o texto gravado é `"[<iso>] Falha ao abrir o jogo (rp): Título: Mensagem\ndetalhe\n\n"`; `launch_failure_report` tem `falha.txt` começando com `"Description: Falha ao abrir o jogo\nTítulo: Mensagem\nEm "` e `launcher.log`; `system.java` `"desconhecido"`, `max_ram_mb` 0.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p launcher-core crash::`
Expected: FAIL nos novos

- [ ] **Step 3: Implement** em `windows.rs` e `collect.rs`. `powershell` com `std::process::Command` e `creation_flags(0x0800_0000)` no Windows; o tempo de 20 s com `wait_timeout` à mão (thread que mata o filho) — nada de dependência nova.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p launcher-core crash::`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/crash
git commit -m "feat(core): arquivos do relatório, Windows e falha ao abrir como na 5.x"
```

---

### Task 4: teste de rede e envio

**Files:**
- Create: `crates/launcher-core/src/crash/net.rs`
- Modify: `crates/launcher-core/src/status.rs` (`srv` → `pub(crate)`)

**Interfaces:**
- Consumes: Task 2 (`Report`), `status::ping`, `status::srv`.
- Produces:
  - `pub struct Probe { pub ok: bool, pub ms: u64, pub error: Option<String> }`
  - `pub struct Checks<'a> { pub srv, pub lookup, pub connect, pub status, pub site }` — closures assíncronas injetáveis (use `BoxFuture` do `futures-util`); `Checks::live(client: &Client)` liga no DNS do sistema (`tokio::net::lookup_host`), `status::srv`, `TcpStream::connect` com 1500 ms, `status::ping` e `HEAD https://api.oblyvium.com.br` com 4 s.
  - `pub async fn network_check(host: &str, port: u16, checks: &Checks<'_>) -> String` — devolve o `networkFile` da 5.x; DNS, as 4 conexões em sequência, ping e site em paralelo; ping com 5 s.
  - `pub struct Sent { pub nick, pub server_id, pub exit_code: i32, pub description, pub system: System, pub files: Vec<ReportFile> }` serializado com as chaves da 5.x (`nick`, `serverId`, `exitCode`, `description`, `system`, `files`) mais `launcherVersion`.
  - `pub fn crash_url() -> String` (`OBLYVIUM_CRASH_URL` ou o padrão); `pub async fn send(c: &Client, url: &str, version: &str, s: &Sent) -> Result<(), String>` — erro = `body.error.message` quando for texto, senão `"Não foi possível enviar o relatório. Confira a internet e tente de novo."`.

- [ ] **Step 1: Write the failing tests**
  - `network_file_follows_the_5x`: `Checks` falsos — SRV devolve `("mc.x", 25570)`, DNS `["1.2.3.4"]`, TCP ok 10 ms nas 4 vezes menos a 3ª (`"ECONNREFUSED"`), ping ok com `{"players":{"online":5},"version":{"name":"1.21"}}`, site falha `"tempo esgotado"` → linhas `Teste de rede em <iso> até jogar.x:25565 (SRV: mc.x:25570)`, `DNS: 1.2.3.4 (… ms)`, `TCP no proxy: 3/4 conectaram, … ms`, `  falha: ECONNREFUSED`, `Ping de status do Minecraft: … ms, 5 online, versão 1.21`, `Site (api.oblyvium.com.br): falhou (tempo esgotado)`. Compare tirando os números de ms com regex. Com porta 25570 o SRV não é chamado.
  - `send_posts_the_5x_body`: servidor de teste recebe `POST` com `user-agent` `OblyviumRP/OblyviumLauncher/6.0.0` e JSON com `launcherVersion` `"6.0.0"` e `exitCode`; resposta 400 `{"error":{"message":"Muito grande"}}` → `Err("Muito grande")`; 500 sem corpo → o texto padrão; `dead_base` → o texto padrão.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p launcher-core crash::net`
Expected: FAIL

- [ ] **Step 3: Implement** em `net.rs`. O ping da 5.x usa o protocolo 47; o `status::ping` do core já faz o handshake do helios — use como está.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p launcher-core crash::net`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/crash/net.rs crates/launcher-core/src/status.rs
git commit -m "feat(core): teste de rede e envio do relatório como na 5.x"
```

---

### Task 5: comandos das skins

**Files:**
- Create: `src-tauri/src/skins.rs`
- Modify: `src-tauri/src/main.rs`

**Interfaces:**
- Consumes: Task 1; `commands::{lock, validate_selected, UserErr}`; `play::data_dir`.
- Produces os comandos (nomes do `invoke`): `skin_profile() -> Profile`, `upload_skin(data_url, variant) -> Profile`, `reset_skin() -> Profile`, `set_cape(cape_id: Option<String>) -> Profile`, `skin_library() -> Vec<LibrarySkin>`, `add_skin_from_file(title: String) -> Option<LibrarySkin>`, `add_skin_from_current(name) -> Option<LibrarySkin>`, `rename_library_skin(id, name)`, `remove_library_skin(id)`, `apply_library_skin(id, variant) -> Profile`, com `#[derive(Serialize)] struct LibrarySkin { id, name, variant, #[serde(rename = "dataUrl")] data_url }`.
- Regras da 5.x (electron.ts 389–415 e 1353–1432):
  - `mc_token`: conta escolhida não Microsoft (ou nenhuma) → `UserErr("Skins indisponíveis", "Skins só podem ser trocadas em contas Microsoft.")`; `validate_selected` falso → `("Sessão expirada", "Entre de novo na conta Microsoft para trocar a skin.")`; o token é o `accessToken` lido **depois** de validar.
  - Títulos dos erros: `skin_profile` "Skins indisponíveis"; `upload_skin` e `apply_library_skin` "Não foi possível aplicar a skin"; `reset_skin` "Não foi possível voltar à skin padrão"; `set_cape` "Não foi possível trocar a capa"; `add_skin_from_file` "Não foi possível adicionar a skin"; `add_skin_from_current` "Não foi possível salvar a skin". O `UserErr` do `mc_token` sai como está (o `asUserError` da 5.x mantinha o título dele).
  - Data URL só `data:image/png;base64,…`; outro → `("Skin inválida", "Escolha um arquivo .png.")`.
  - `skin_library` pula a entrada cujo arquivo não lê. `add_skin_from_file`: diálogo com o título que a tela manda (`Escolha uma skin (.png 64×64)`), filtro `Skin` / `png`, nome = nome do arquivo sem `.png`, variante `classic`. `add_skin_from_current`: perfil sem skin → `None`. `apply_library_skin` grava a variante na entrada antes de enviar.
  - `rename_library_skin` e `remove_library_skin` repassam o erro sem título próprio (a 5.x não tinha `try`).
  - Comandos que falam com a Mojang são `async`; os da biblioteca, `(async)` síncronos.

- [ ] **Step 1: Write the failing test** `data_url_and_account_rules` em `skins.rs` (funções puras `png_from_data_url(&str) -> Result<Vec<u8>, UserErr>` e `microsoft_only(account: Option<&Value>) -> Result<(), UserErr>`): data URL válido volta os bytes; `data:image/jpeg;base64,AA==` e texto qualquer → "Skin inválida"; conta `offline` e `None` → "Skins indisponíveis"; `microsoft` passa.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p oblyvium-launcher skins::`
Expected: FAIL

- [ ] **Step 3: Implement** os comandos e registre no `main.rs`. O `Api::live()` e um `reqwest::Client` do core (o mesmo `download::client(versão)` que a casca já usa).

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, sem avisos

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/skins.rs src-tauri/src/main.rs
git commit -m "feat(casca): comandos das skins como na 5.x"
```

---

### Task 6: comandos dos relatórios e a última saída do jogo

**Files:**
- Create: `src-tauri/src/crash.rs`
- Modify: `src-tauri/src/play.rs`, `src-tauri/src/main.rs`

**Interfaces:**
- Consumes: Tasks 2–4; `play::{run, run_instance, sink, data_dir}`, `commands::{lock, distro, UserErr}`, `status::parse_address`.
- Produces:
  - Em `play.rs`: `pub(crate) struct LastExit { pub code: Option<i32>, pub crash_report: Option<PathBuf>, pub game_dir: PathBuf, pub started_at_ms: i64, pub server_id: String, pub config_key: Option<String>, pub instance: bool }` e `PlayState.last_exit: Mutex<Option<LastExit>>`, preenchido no `game::Event::Exit` (o `sink` ganha um `ExitInfo { game_dir, started_at_ms, server_id, config_key, instance }`). `PlayState.last_failure: Mutex<Option<crash::Failure>>`.
  - `failed(state, context, server_id, err: &UserErr) -> UserErr` em `crash.rs`: guarda a `Failure` (`detail` = a mensagem, ruling: não há pilha do JS) e chama `log_failure`. `play` chama com `"Falha ao abrir o jogo"` e `verify_files` com `"Falha ao verificar os arquivos"` em todo `Err` que não seja cancelamento; `server_id` = modpack escolhido, senão servidor escolhido, senão `"desconhecido"`.
  - `fn secrets(c: &Config) -> Vec<String>` — de todas as contas: `accessToken`, `microsoft.access_token`, `microsoft.refresh_token` (decisão do Erick).
  - `fn redactor(c: &Config) -> Redactor` com home e usuário do sistema (`dirs::home_dir`, `USERNAME`/`USER`).
  - `fn max_ram_mb(c: &Config, key: &str) -> u64` = `ram_mb(javaConfig[key].maxRAM)`.
  - Comandos: `prepare_crash_report() -> Option<CrashDraft>`, `prepare_launch_failure_report() -> Option<CrashDraft>`, `pending_crash_report() -> Option<CrashDraft>`, `dismiss_crash_report()`, `send_crash_report(draft: CrashDraft, description: String)`, `prepare_log_report(server_id, profile_id) -> CrashDraft`, com `CrashDraft` serializado como o tipo da tela (`serverId`, `code`, `manual?`, `logHash?`, `files`, `system`, `drops?`, `failure?`; sem `update`).
- Regras da 5.x (electron.ts 608–735):
  - `prepare_crash_report`: sem saída, código `None` ou modpack → `None`. Código 0: `session_drops`; sem quedas → `None`. Com quedas o `collect` vai sem eventos do Windows. Teste de rede quando o servidor da distribuição tem endereço (`parse_address` do `address`), erro vira sem arquivo. `conexao.txt` no fim; `queda.txt` (`drop_file`) no começo; `drops` só quando há quedas.
  - `prepare_launch_failure_report`: tira a falha guardada; `code` -3; `failure: { title, message }`.
  - `pending_crash_report`: só o `hs_err` pendente (decisão do Erick: a parte da atualização fica para o atualizador); `started_at` = `mtime - 60000`; `max_ram` pela chave `server_id` (como a 5.x); `code` -1.
  - `dismiss_crash_report`: `write_seen(agora)`.
  - `send_crash_report`: `nick` = `displayName` da conta escolhida ou `"desconhecido"`; erro → `UserErr("Relatório não enviado", mensagem)`; com `logHash`, grava `relatorios.json` `{ "last": agora, "hashes": [...últimos 50] }` só depois de enviar.
  - `prepare_log_report`: sem `logs/latest.log` → `("Sem log para enviar", "Abra o jogo uma vez com este modpack para gerar o log.")`; hash já enviado → `("Log já enviado", "Este log já foi enviado para a staff. Abra o jogo de novo para gerar um log novo.")`; menos de 10 min do último → `("Aguarde para enviar de novo", "Você enviou um relatório há pouco. Tente de novo em {min} min.")` com `with_var("min", …)` arredondando para cima; `started_at` = `mtime - 3 h`; `code` = o da última saída se for do mesmo servidor, senão 0; `manual: true`, `logHash` = sha1 do `latest.log`. A pasta do jogo é a do `content::game_dir_of` (servidor e perfil, ou modpack).
  - Placas de vídeo: `windows::gpus(&windows::powershell)` em cada relatório, dentro de `spawn_blocking`.

- [ ] **Step 1: Write the failing tests** em `crash.rs` (funções puras):
  - `secrets_cover_every_account`: config com uma conta Microsoft (`accessToken` `MC`, `microsoft.access_token` `MS`, `refresh_token` `RT`) e uma offline → contém `MC`, `MS`, `RT` e o token da offline.
  - `report_state_cooldown_and_hashes`: `fn check_log_report(state: &ReportState, hash: &str, now_ms: i64) -> Result<(), UserErr>` — hash na lista → "Log já enviado"; `last` há 4 min → "Aguarde para enviar de novo" com `min` `6`; `last` há 11 min → ok; `ReportState::read` de arquivo quebrado → `{ last: 0, hashes: [] }`; `with_sent(hash, now)` guarda só os últimos 50.
  - `crash_draft_json_matches_the_ui`: `CrashDraft` com `drops: None` e `failure: None` não escreve essas chaves; com `manual: true` escreve `"manual": true` e `"logHash"`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oblyvium-launcher crash::`
Expected: FAIL

- [ ] **Step 3: Implement** `crash.rs`, as mudanças no `play.rs` e o registro no `main.rs`.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, sem avisos

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/crash.rs src-tauri/src/play.rs src-tauri/src/main.rs
git commit -m "feat(casca): relatórios de queda, falha e log como na 5.x"
```

---

### Task 7: interface pelo Rust

**Files:**
- Modify: `ui/src/backend/tauri.ts`

**Interfaces:**
- Consumes: os comandos das Tasks 5 e 6.
- Troca os 16 métodos (`skinProfile`, `uploadSkin`, `resetSkin`, `setCape`, `skinLibrary`, `addSkinFromFile`, `addSkinFromCurrent`, `renameLibrarySkin`, `removeLibrarySkin`, `applyLibrarySkin`, `prepareCrashReport`, `prepareLaunchFailureReport`, `pendingCrashReport`, `dismissCrashReport`, `sendCrashReport`, `prepareLogReport`) por `invoke` com `rethrow`/`toUserError` como os vizinhos. `addSkinFromFile` manda `title: t('Escolha uma skin (.png 64×64)')`. Tira o comentário `shortcut:` dos relatórios e atualiza o cabeçalho do arquivo (a Fase 5c trouxe skins e relatórios; o mock fica só com o atualizador). Nenhum dos 16 pode sobrar vindo do `...mock`.

- [ ] **Step 1: Implement** e confira que nenhum dos 16 sobra no mock (o mesmo `node -e` que listou os métodos faltando, agora sem esses nomes).
- [ ] **Step 2: Run** `npx tsc --noEmit -p .` e `npx vitest run` em `ui/`. Expected: sem erros, 5/5.
- [ ] **Step 3: Commit**

```bash
git add ui/src/backend/tauri.ts
git commit -m "feat(tela): skins e relatórios pelo Rust"
```

---

### Task 8: teste no app (com o Erick)

Rodar fora do app do Claude (Win+R → PowerShell):
`cd E:\Oblyvium-Projects\OblyviumLauncher-tauri\src-tauri; npx tauri dev *> E:\Oblyvium-Projects\OblyviumLauncher-tauri\target\fase5c-teste.log`

Antes e depois: `Get-Item "$env:APPDATA\.OblyviumLauncher","$env:APPDATA\Oblyvium Launcher" | Select-Object FullName, LastWriteTime` (as datas não podem mudar).

Lista para o Erick:
- Conta Microsoft: a tela de skins mostra a skin e as capas; trocar a capa e tirar; enviar uma skin `.png`; voltar à padrão; arquivo errado (JPG, 64×63) mostra o aviso.
- Biblioteca: adicionar do arquivo, salvar a atual, renomear, aplicar como slim, remover; fechar e abrir o launcher e a biblioteca continua.
- Conta offline: a tela avisa que skins são só de conta Microsoft.
- Relatório de log: em um servidor, "Enviar log" monta o relatório e mostra os arquivos sem o token. Enviar vai para o site de verdade: só se o Erick quiser. Sem internet, enviar mostra "Relatório não enviado" e o mesmo log pode ser montado de novo (não contou como enviado).
- Queda: fechar o jogo à força (Gerenciador de Tarefas) → aparece o relatório de queda com `latest.log` e sem o token; abrir o relatório não pode travar a tela (o teste de rede leva até ~6 s).
- Falha ao abrir: com a pasta de Java apagada ou endereço de download quebrado, o aviso de falha oferece o relatório com `falha.txt`.

Depois: ler `target/fase5c-teste.log`.

### Task 9: revisão e resultados

- Pacote de revisão da faixa da 5c e um revisor novo no modelo mais forte; uma passada de correções, cada uma RED→GREEN.
- Seção "Fase 5c" em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` (commits, testes, teste no app, diferenças da 5.x, menores que ficaram) e o fim da Fase 5.
- Memória e apagar o workspace.
