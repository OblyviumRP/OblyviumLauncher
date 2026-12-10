# Fase 4c: Jogar ligado no app, pasta de dados isolada e entrada no servidor — plano de implementação

> **Para agentes:** SUB-SKILL OBRIGATÓRIA: use superpowers:subagent-driven-development (recomendado) ou superpowers:executing-plans para executar este plano task a task. Os passos usam checkbox (`- [ ]`).

**Objetivo:** o botão Jogar do launcher em Tauri faz o que o `launch()` da 5.x faz nos servidores oficiais: Java, arquivos, sessão, ticket do VAC, comando, processo, log, parar, janela e Discord. Tudo numa pasta de dados só do launcher de teste, e com a entrada no servidor de produção conferida com conta Microsoft e offline.

**Arquitetura:**
- **Core:** ganha três peças pequenas: `launch::natives_dir`, `vac::unpack_built_in` (o `vac.bin` embutido no binário) e o módulo `discord` (IPC do Discord numa thread própria, testado com uma conexão falsa).
- **Casca (`src-tauri`):**
  - um módulo novo, `play.rs`, com os comandos `play`, `answer_java`, `stop_game`, `verify_files`, `memory_warning` e `vulkan_problem`;
  - os eventos vão para a tela por um `Channel` do Tauri;
  - a pergunta "baixar o Java?" volta pelo comando `answer_java`;
  - a sonda do Vulkan roda no próprio executável com `--vulkan-probe`, num processo à parte, como a 5.x rodava num PowerShell à parte.
- **Tela:** só o `ui/src/backend/tauri.ts` muda.

**Tecnologia:** Rust 2021, Tauri 2 (`ipc::Channel`, `Manager`), `tokio::sync::oneshot` (já no app), `serde_json`, `ring` (já no core). Nenhuma dependência nova.

**Fonte da 5.x (ler antes de cada task, dentro do worktree):**
- `app/assets/js/core/launchservice.js`:
  - `launch`, `prepareFiles`, `verifyOnly`, `ensureJava`, `fetchJava`, `downloadJava`;
  - `watchGame` (parte da janela e do Discord), `stop`, `updateLauncherPresence`.
- `app/assets/js/discordwrapper.js` (inteiro).
- `app/assets/js/processbuilder.js`: `build()` (pasta dos nativos e `unpackVac`).
- `ui/src/backend/electron.ts`: `boot` (`updateLauncherPresence`), `launch`, `stop`, `verifyFiles`, `memoryWarning`, `vulkanProblem`.
- `app/assets/lang/en_US.toml`: `[js.landing.launch]`, `[js.landing.dlAsync]`, `[js.landing.systemScan]`, `[js.landing.discord]`; e `app/assets/lang/_custom.toml`: `[js.discord]`.

**Fora do escopo:**
- Fase 5:
  - instâncias e modpacks dos jogadores (`launchInstance`);
  - conteúdo bloqueado (`disableBlockedContent`, que precisa da Modrinth e da CurseForge);
  - relatório de queda e de falha (`prepareCrashReport` e afins devolvem `null` até lá).
- Fase 6: atualização automática. Com `LAUNCHER_DESATUALIZADO` o Jogar só mostra o erro.
- Mac e Linux: só o Windows é testado aqui. As máquinas de teste ainda estão pendentes na Fase 0.

**Regras (iguais às da 4a e 4b):**
- **TDD e commits:**
  - teste primeiro, ver falhar, implementar, ver passar;
  - commit no fim de cada task, com a mensagem do plano e a linha `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`;
  - nunca `--amend`, nunca push, nunca `git stash` sem nome.
- **Antes de cada commit:**
  - `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings` limpos;
  - cargo em `/c/Users/Erick/.cargo/bin/cargo.exe`; o `cargo test` aceita um filtro só;
  - o `feeds::changelog::tests::cache_reads_once_and_never_keeps_a_failure` falha às vezes sozinho: se só ele falhar, rode de novo;
  - com a tela mudada: `npm run build` em `ui/`.
- **Pastas:** nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. Nenhum teste automático fala com o site de verdade.
- **Idioma:** identificadores em inglês; comentários e mensagens ao jogador em português, com o texto exato da 5.x quando ele existe.
- **Código só de Unix** (`#[cfg(unix)]`) não compila aqui: escreva exatamente o do plano e anote no relatório que não foi compilado.
- **Ajustes:** se o código do plano não compilar, ou se um teste estiver errado, faça a menor correção que mantém a intenção e anote no relatório.

**Diferenças da 5.x que são de propósito:**
1. **Pasta de dados:** a pasta padrão é `<pasta do launcher de teste>/.OblyviumLauncher`, e não `%APPDATA%\.OblyviumLauncher`. O Jogar e o Verificar recusam uma pasta de dados que seja a da 5.x, ou que fique dentro dela. Isso vale até a Fase 7, que volta a usar a mesma pasta.
2. **Versão:** o launcher de teste se apresenta como `6.0.0` (o site só aceita `x.y.z` e só com chave registrada). Erick registra a chave da build de teste para a `6.0.0`, e o registro é sobrescrito quando a 6.0.0 de verdade for publicada.
3. **`vac.bin`:** vai dentro do executável (`include_bytes!`), e não ao lado nos recursos: um build sem as fontes do VAC continua compilando e abre o jogo sem o VAC, como a 5.x sem o `vac_release.node`.
4. **Sonda do Vulkan:** roda num processo à parte (o próprio launcher com `--vulkan-probe`, com prazo de 20 s como o PowerShell da 5.x). Um driver com defeito derruba esse processo, e não o launcher.
5. **Discord:** a conexão roda numa thread só dela. A 5.x esperava o Discord no mesmo laço do log; aqui um Discord travado nunca segura a leitura do jogo.
6. **Pergunta do Java:** a pergunta "baixar o Java?" chega à tela como evento, e a resposta volta pelo comando `answer_java`. O Parar durante a pergunta conta como "não".
7. **Erro ao baixar o Java:** qualquer erro na instalação do Java sai com o título "Erro Durante o Download do Java". Na 5.x só o "não achou" e o "arquivo corrompido" tinham esse título; os outros erros saíam com o título geral.

---

## Mapa dos arquivos

- **Core (`crates/launcher-core`):**
  - Modificar `build.rs`: cfg `vac_bundle` quando existe `vac-native/vac.bin`.
  - Modificar `src/vac.rs`: `unpack_built_in`, e o `unpack` passa a usar o mesmo `unpack_sealed`.
  - Modificar `src/launch/mod.rs`: `natives_dir`.
  - Criar `src/discord.rs`: `activity`, `Discord` (`start`, `set`, `details`, `clear`) e o laço `run`.
  - Modificar `src/lib.rs`: `pub mod discord;`.
- **Casca (`src-tauri`):**
  - Criar `src/play.rs`: `PlayState`, `PlayEvent`, comandos, `launcher_presence`, sonda do Vulkan e funções puras testadas.
  - Modificar `src/commands.rs`:
    - `AppState` ganha `play` e `discord`;
    - `lock`, `update`, `distro` e `UserErr::new` passam a `pub(crate)`;
    - entram `refresh_distribution` e `validate_selected`.
  - Modificar `src/main.rs`: pasta de dados isolada, `--vulkan-probe`, os comandos novos e o Discord no `setup`.
  - Modificar `tauri.conf.json`: `"version": "6.0.0"`.
- **Tela:** modificar `ui/src/backend/tauri.ts`: `launch`, `stop`, `verifyFiles`, `memoryWarning`, `vulkanProblem` e os relatórios em `null`.

---

### Task 1: pasta dos nativos e `vac.bin` embutido (core)

**Arquivos:** `crates/launcher-core/build.rs`, `crates/launcher-core/src/vac.rs`, `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: teste da pasta dos nativos.** No `mod tests` de `launch/mod.rs`:

```rust
    #[test]
    fn natives_dir_is_wcnatives_with_32_random_hex() {
        let a = natives_dir(Path::new("/tmp")).unwrap();
        let b = natives_dir(Path::new("/tmp")).unwrap();
        assert_eq!(a.parent().unwrap(), Path::new("/tmp").join("WCNatives"));
        let name = a.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 32);
        assert!(name.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_ne!(a, b);
        assert!(!a.exists(), "só o caminho: o build cria");
    }
```

- [ ] **Step 2:** `cargo test -p launcher-core --lib natives_dir` → falha (não existe `natives_dir`).

- [ ] **Step 3: implementar.** Em `launch/mod.rs`, perto de `os_release`:

```rust
/// `<temp>/WCNatives/<32 hex>`: a pasta dos nativos de uma abertura (`getTempNativeFolder` e `pseudoRandomBytes(16)`
/// da 5.x). Só o caminho: o `build` cria e o `game::spawn` apaga quando o jogo fecha.
pub fn natives_dir(temp: &Path) -> io::Result<PathBuf> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| io::Error::other("sem fonte de aleatório"))?;
    Ok(temp.join("WCNatives").join(b.iter().map(|x| format!("{x:02x}")).collect::<String>()))
}
```

- [ ] **Step 4:** `cargo test -p launcher-core --lib natives_dir` → passa.

- [ ] **Step 5: `vac_bundle` no build.rs.** Logo depois de `println!("cargo::rustc-check-cfg=cfg(vac_native)");`:

```rust
    println!("cargo::rustc-check-cfg=cfg(vac_bundle)");
    // O vac.bin vai dentro do executável (include_bytes!); sem ele o launcher abre o jogo sem o VAC.
    if Path::new("vac-native").join("vac.bin").exists() {
        println!("cargo::rustc-cfg=vac_bundle");
    }
```

- [ ] **Step 6: teste do `unpack_built_in`.** No `mod tests` de `vac.rs`:

```rust
    #[cfg(all(vac_native, vac_bundle))]
    #[test]
    fn built_in_bundle_unpacks_like_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vac-native").join("vac.bin");
        let (a1, m1) = unpack(&file, &tmp.path().join("arquivo")).unwrap().unwrap();
        let (a2, m2) = unpack_built_in(&tmp.path().join("embutido")).unwrap().unwrap();
        assert_eq!(std::fs::read(a1).unwrap(), std::fs::read(a2).unwrap());
        assert_eq!(std::fs::read(m1).unwrap(), std::fs::read(m2).unwrap());
    }

    #[cfg(not(all(vac_native, vac_bundle)))]
    #[test]
    fn without_the_vac_sources_the_game_opens_without_vac() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(unpack_built_in(tmp.path()).unwrap().is_none());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
```

- [ ] **Step 7:** `cargo test -p launcher-core --lib built_in` → falha (não existe `unpack_built_in`).

- [ ] **Step 8: implementar.** Trocar o `unpack` inteiro de `vac.rs` por:

```rust
/// O `vac.bin` do build, embutido quando o build-c.cjs gerou `vac-native/` (o mesmo arquivo que a 5.x leva nos recursos).
#[cfg(vac_bundle)]
const BUNDLE: Option<&[u8]> = Some(include_bytes!("../vac-native/vac.bin"));
#[cfg(not(vac_bundle))]
const BUNDLE: Option<&[u8]> = None;

/// Decifra e grava agente e mod em `dir`; a cópia decifrada é zerada antes de sair.
fn unpack_sealed(sealed: &[u8], dir: &std::path::Path) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let mut plain = open_bundle(sealed).ok_or_else(|| std::io::Error::other("vac.bin inválido"))?;
    let out = split(&plain, dir, &random_name);
    plain.fill(0);
    out
}

/// `unpackVac` da 5.x: agente e mod do `vac.bin` em `dir` com nomes aleatórios. `None` sem o módulo ou sem o
/// arquivo (o jogo abre sem o VAC, como na 5.x).
pub fn unpack(bundle: &std::path::Path, dir: &std::path::Path) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    if !available() || !bundle.exists() {
        return Ok(None);
    }
    unpack_sealed(&std::fs::read(bundle)?, dir).map(Some)
}

/// O `unpack` com o `vac.bin` embutido no executável.
pub fn unpack_built_in(dir: &std::path::Path) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    match BUNDLE {
        Some(sealed) if available() => unpack_sealed(sealed, dir).map(Some),
        _ => Ok(None),
    }
}
```

- [ ] **Step 9:** `cargo test -p launcher-core --lib vac` → passa. Aqui, onde há `vac-native/`, quem roda é o `built_in_bundle_unpacks_like_the_file`: confira o nome dele na saída.

- [ ] **Step 10:** testes do workspace e clippy, depois commit `feat(core): pasta dos nativos e vac.bin embutido no executável`.

---

### Task 2: status no Discord (core)

**Arquivos:** criar `crates/launcher-core/src/discord.rs`; modificar `crates/launcher-core/src/lib.rs`

- [ ] **Step 1:** em `lib.rs`, depois de `pub mod content;`, acrescentar `pub mod discord;`. Criar `discord.rs` só com o cabeçalho e os testes:

```rust
//! Status no Discord (`discordwrapper.js` da 5.x, com o `discord-rpc-patch`): uma conexão com o cliente do Discord
//! pelo IPC local, numa thread só dela, e quem chama nunca espera o Discord. Sem Discord aberto, a próxima mudança
//! de status tenta de novo.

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
```

- [ ] **Step 2:** `cargo test -p launcher-core --lib discord` → não compila (faltam `activity`, `Cmd`, `run`, `frame`, `read_frame`, `Stream`, `HANDSHAKE`, `FRAME`).

- [ ] **Step 3: implementar.** Entre o cabeçalho e o `mod tests`:

```rust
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
```

- [ ] **Step 4:** `cargo test -p launcher-core --lib discord` → os 6 passam.

- [ ] **Step 5:** testes do workspace e clippy, depois commit `feat(core): status no Discord pelo IPC numa thread própria`.

---

### Task 3: Jogar, Verificar, Parar, memória e Vulkan no app (casca)

**Arquivos:** criar `src-tauri/src/play.rs`; modificar `src-tauri/src/commands.rs`, `src-tauri/src/main.rs` e `src-tauri/tauri.conf.json`

- [ ] **Step 1: testes das funções puras.** Criar `src-tauri/src/play.rs` com o cabeçalho e os testes:

```rust
//! O Jogar da 5.x (`launch()` do launchservice) ligado no app: Java, arquivos, sessão, ticket, comando e processo,
//! mais a janela e o Discord que o `watchGame` mexia. Instâncias dos jogadores e conteúdo bloqueado são da Fase 5.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_folder_of_the_5x_is_refused() {
        let real = Path::new("C:/Users/x/AppData/Roaming/.OblyviumLauncher");
        let custom = Path::new("D:/Jogos/Oblyvium");
        let protected = [real.to_path_buf(), custom.to_path_buf()];
        assert!(protected_5x(real, &protected));
        assert!(protected_5x(Path::new("c:/users/X/appdata/roaming/.oblyviumlauncher/"), &protected), "maiúsculas e barra no fim");
        assert!(protected_5x(Path::new("C:/Users/x/AppData/Roaming/.OblyviumLauncher. "), &protected), "o Windows ignora ponto e espaço no fim");
        assert!(protected_5x(&real.join("common"), &protected), "dentro dela também");
        assert!(protected_5x(&custom.join("instances"), &protected));
        assert!(!protected_5x(Path::new("C:/Users/x/AppData/Roaming/Oblyvium Launcher Tauri/.OblyviumLauncher"), &protected));
        assert!(!protected_5x(Path::new("C:/Users/x/AppData/Roaming/.OblyviumLauncher2"), &protected), "nome parecido não é a pasta");
    }

    #[test]
    fn progress_phase_and_error_title_follow_the_step() {
        assert_eq!(phase_of("Validando integridade dos arquivos.."), "verify");
        assert_eq!(phase_of("Carregando informações do servidor.."), "verify");
        assert_eq!(phase_of("Baixando arquivos.."), "download");
        assert_eq!(phase_of("Baixando o conteúdo do Oblyvium"), "download");
        assert_eq!(prepare_error_title("Baixando arquivos.."), "Erro Durante o Download de Arquivos");
        assert_eq!(prepare_error_title("Validando integridade dos arquivos.."), "Erro Durante a Verificação de Arquivos");
        assert_eq!(prepare_error_title("Carregando informações do servidor.."), "Erro Durante a Verificação de Arquivos");
        assert_eq!(prepare_error_title("Baixando o conteúdo do Oblyvium"), FAILURE);
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(1, 4), 25.0);
    }

    #[test]
    fn vulkan_probe_exit_codes_round_trip() {
        for p in [None, Some(vulkan::Problem::NoLoader), Some(vulkan::Problem::NoSupport)] {
            assert_eq!(problem_from_exit(Some(exit_code_of(p))), p);
        }
        assert_eq!(problem_from_exit(Some(-1073741819)), None, "a sonda quebrou: não impede");
        assert_eq!(problem_from_exit(None), None, "passou do prazo");
    }
}
```

e em `main.rs`, depois de `mod msft;`, acrescentar `mod play;`.

- [ ] **Step 2:** `cargo test -p oblyvium-launcher play` → não compila.

- [ ] **Step 3: `commands.rs` aberto para o `play`.**
  - **Visibilidade:** trocar `fn lock(`, `fn update(` e `fn distro(` por `pub(crate) fn …`; no `impl UserErr`, trocar `fn new(` por `pub(crate) fn new(`.
  - **`AppState`:** acrescentar dois campos no fim:

```rust
    /// Uma abertura por vez, o jogo rodando e a pergunta do Java (`busy`/`running` do launchservice).
    pub play: crate::play::PlayState,
    pub discord: launcher_core::discord::Discord,
```

  - **`load_distribution`:** trocar o comando inteiro por:

```rust
/// `refreshDistributionOrFallback` + `syncDistribution`: a distribuição nova (ou a da memória, se o site falhar) e
/// a config acertada com ela.
pub(crate) async fn refresh_distribution(state: &AppState) -> Result<(Arc<Distribution>, DistroView), String> {
    let fresh = fetch::load(fetch::REMOTE_URL, &state.launcher_dir).await.map(Arc::new);
    let d = match fresh {
        Some(d) => {
            *state.distro.lock().unwrap_or_else(PoisonError::into_inner) = Some(d.clone());
            d
        }
        None => distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?,
    };
    let total = ram::total_memory();
    let c = update(state, |c| {
        sync::sync(c, &d, total, &profiles::now_iso());
        Ok(())
    })?;
    let v = view::view(&c, &d, total);
    Ok((d, v))
}

#[tauri::command]
pub async fn load_distribution(state: State<'_, AppState>) -> Result<DistroView, String> {
    let (_, v) = refresh_distribution(&state).await?;
    // O boot da 5.x põe o "No launcher" no Discord depois de carregar a distribuição.
    crate::play::launcher_presence(&state, false);
    Ok(v)
}
```

  - **`validate_selected_account`:** trocar o comando inteiro por:

```rust
/// `AuthManager.validateSelected`: renova a sessão Microsoft se precisar. Sem conta ou sem rede, vale.
pub(crate) async fn validate_selected(state: &AppState) -> bool {
    let Some(account) = lock(state).selected_account().cloned() else {
        return true;
    };
    let Ok(client) = microsoft::client() else {
        return true;
    };
    match auth::validate(&client, &microsoft::Endpoints::live(), &account, now_ms()).await {
        auth::Validation::Valid => true,
        auth::Validation::Expired => false,
        auth::Validation::Refreshed(t) => {
            let uuid = account["uuid"].as_str().unwrap_or_default();
            // Na 5.x a falha ao gravar também cai no "vale": a sessão nova só não fica para a próxima abertura.
            if let Err(e) = update(state, |c| {
                c.update_microsoft_account(uuid, &t);
                Ok(())
            }) {
                eprintln!("[contas] não gravou a sessão renovada: {e}");
            }
            true
        }
    }
}

#[tauri::command]
pub async fn validate_selected_account(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(validate_selected(&state).await)
}
```

  - **`now_ms`:** trocar `fn now_ms()` por `pub(crate) fn now_ms()`.

- [ ] **Step 4: implementar `play.rs`.** Entre o cabeçalho e o `mod tests`:

```rust
use crate::commands::{self, now_ms, AppState, UserErr};
use crate::tray;
use launcher_core::config::{self, profiles::config_key};
use launcher_core::discord;
use launcher_core::distro::{Distribution, Server};
use launcher_core::download::{self, engine::Progress, verify, Events};
use launcher_core::java::{self, probe, remote, Found};
use launcher_core::launch::{self, game, memory, ticket, vulkan, Inputs};
use launcher_core::{content, instance, mojang, prepare, vac};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio::sync::oneshot;

/// `landing.launch.failureTitle` da 5.x.
const FAILURE: &str = "Erro Durante o Lançamento";
const FATAL: &str = "Erro Fatal";
const NO_DISTRO: &str = "Não foi possível carregar o índice de distribuição. Tente de novo. Se continuar, envie o relatório para a staff.";
/// Argumento que faz o executável só rodar a sonda do Vulkan e sair.
pub const VULKAN_PROBE_ARG: &str = "--vulkan-probe";
/// Prazo da sonda (o `timeout: 20000` do PowerShell no `vulkan.js`).
const VULKAN_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct PlayState {
    busy: AtomicBool,
    /// O Parar marca; cada abertura ganha o seu.
    cancel: Mutex<Arc<AtomicBool>>,
    java_answer: Mutex<Option<oneshot::Sender<bool>>>,
    game: Mutex<Option<game::Game>>,
    /// O jogo é dono do status do Discord (`hasRPC` da 5.x).
    game_rpc: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O que a tela recebe durante o Jogar e o Verificar (os `LaunchHandlers` do contrato).
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PlayEvent {
    Status { text: String },
    Progress { phase: &'static str, percent: f64 },
    AskJava { major: u64 },
    ModsDisabled { files: Vec<String> },
    Log { stream: &'static str, line: String },
    Started,
    Exit { code: Option<i32>, started: bool, crash_report: Option<String>, stopped_by_player: bool },
}

/// Uma comparação de caminhos que o Windows também faria: sem maiúsculas, sem barra, ponto ou espaço no fim.
fn normalized(p: &Path) -> String {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    abs.to_string_lossy().replace('\\', "/").trim_end_matches(['/', '.', ' ']).to_lowercase()
}

/// A pasta de dados é a da 5.x ou fica dentro dela.
fn protected_5x(data: &Path, protected: &[PathBuf]) -> bool {
    let d = normalized(data);
    protected.iter().map(|p| normalized(p)).any(|p| d == p || d.starts_with(&format!("{p}/")))
}

/// A pasta padrão da 5.x e a que estiver na config da 5.x (o jogador pode ter mudado).
fn protected_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![config::sys_root().join(config::DATA_DIR)];
    let old = dirs::config_dir().map(|d| d.join("Oblyvium Launcher").join("config.json"));
    if let Some(v) = old.and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        if let Some(d) = v["settings"]["launcher"]["dataDirectory"].as_str() {
            dirs.push(d.into());
        }
    }
    dirs
}

/// Até a Fase 7 o launcher de teste não grava na pasta de dados da 5.x.
fn data_dir(state: &AppState) -> Result<PathBuf, UserErr> {
    let data = PathBuf::from(commands::lock(state).launcher_settings().data_directory);
    if protected_5x(&data, &protected_dirs()) {
        return Err(UserErr::new(
            FAILURE,
            "A pasta de dados é a do launcher atual. Escolha outra pasta nas configurações para testar esta versão.",
        ));
    }
    Ok(data)
}

fn phase_of(status: &str) -> &'static str {
    if status.starts_with("Baixando") {
        "download"
    } else {
        "verify"
    }
}

/// Os títulos do `prepareFiles` da 5.x; o conteúdo (rede e loja) caía no título geral.
fn prepare_error_title(last_status: &str) -> &'static str {
    match last_status {
        "Baixando arquivos.." => "Erro Durante o Download de Arquivos",
        s if s.starts_with("Baixando") => FAILURE,
        _ => "Erro Durante a Verificação de Arquivos",
    }
}

fn percent(done: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        done as f64 * 100.0 / total as f64
    }
}

fn send(ev: &Channel<PlayEvent>, e: PlayEvent) {
    let _ = ev.send(e);
}

fn launcher_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Arquivos do servidor (`prepareFiles`): distribuição de novo, Mojang, pack e, no Jogar, o conteúdo assinado.
async fn prepare_files(
    app: &AppHandle,
    state: &AppState,
    ev: &Channel<PlayEvent>,
    cancel: &AtomicBool,
    data: &Path,
    play: bool,
) -> Result<(Arc<Distribution>, String, String), UserErr> {
    let fatal = || UserErr::new(FATAL, NO_DISTRO);
    send(ev, PlayEvent::Status { text: "Carregando informações do servidor..".into() });
    let (d, _) = commands::refresh_distribution(state).await.map_err(|_| fatal())?;
    let server_id = commands::lock(state).selected_server().map(str::to_string).ok_or_else(fatal)?;
    let server = d.server(&server_id).ok_or_else(fatal)?;
    let profile = commands::lock(state).profiles(&server_id).selected;
    let client = download::client(&launcher_version(app)).map_err(|e| UserErr::new(FAILURE, e))?;
    let keys = content::Keys::production();
    let remote = content::Remote { client: &client, base: content::BASE, keys: &keys, retry_delay: Duration::from_secs(1), cancel };
    let endpoints = mojang::Endpoints::default();
    let cache = data.join("verify-cache.json");
    let job = prepare::Job {
        client: &client,
        data,
        server,
        profile: &profile,
        mojang: &endpoints,
        // O Verificar da 5.x não mexe no conteúdo e refaz todos os hashes.
        content: play.then_some(remote),
        mode: if play { verify::Mode::Quick } else { verify::Mode::Full },
        cache: &cache,
        cancel,
    };
    let last = Mutex::new(String::new());
    let status = |s: &str| {
        *lock(&last) = s.to_string();
        send(ev, PlayEvent::Status { text: s.into() });
    };
    let progress = |p: Progress| {
        let phase = phase_of(&lock(&last));
        send(ev, PlayEvent::Progress { phase, percent: percent(p.done, p.total) });
    };
    let report = prepare::run(&job, &Events { status: &status, progress: &progress })
        .await
        .map_err(|e| UserErr::new(prepare_error_title(&lock(&last)), e))?;
    if !report.mods_disabled.is_empty() {
        send(ev, PlayEvent::ModsDisabled { files: report.mods_disabled });
    }
    Ok((d.clone(), server_id, profile))
}

/// `ensureJava`: o Java da config, outro do runtime do launcher ou, se o jogador aceitar, um novo.
async fn ensure_java(app: &AppHandle, state: &AppState, ev: &Channel<PlayEvent>, cancel: &AtomicBool, data: &Path, server: &Server, key: &str) -> Result<bool, UserErr> {
    let current = commands::lock(state).java_executable(key).map(str::to_string);
    let (os, arch) = (std::env::consts::OS, mojang::node_arch());
    let (data2, supported, ev2) = (data.to_path_buf(), server.java.supported.clone(), ev.clone());
    let found = tauri::async_runtime::spawn_blocking(move || {
        java::find(current.as_deref(), &data2, &supported, os, arch, &probe::probe, &|s| send(&ev2, PlayEvent::Status { text: s.into() }))
    })
    .await
    .map_err(|e| UserErr::new(FAILURE, e.to_string()))?;
    let exec = match found {
        Found::Current => return Ok(true),
        Found::Other(exec) => exec,
        Found::Missing => {
            let (tx, rx) = oneshot::channel();
            *lock(&state.play.java_answer) = Some(tx);
            send(ev, PlayEvent::AskJava { major: server.java.suggested_major });
            if !rx.await.unwrap_or(false) || cancel.load(SeqCst) {
                return Ok(false);
            }
            let client = download::client(&launcher_version(app)).map_err(|e| UserErr::new(FAILURE, e))?;
            let status = |s: &str| send(ev, PlayEvent::Status { text: s.into() });
            let progress = |p: Progress| send(ev, PlayEvent::Progress { phase: "java", percent: percent(p.done, p.total) });
            java::install::install(&client, &remote::Endpoints::default(), &server.java, data, os, arch, cancel, &Events { status: &status, progress: &progress })
                .await
                .map_err(|e| UserErr::new("Erro Durante o Download do Java", e))?
        }
    };
    commands::update(state, |c| {
        c.set_java_executable(key, &exec);
        Ok(())
    })
    .map_err(|e| UserErr::new(FAILURE, e))?;
    Ok(true)
}

/// O Jogar inteiro até o processo aberto. `Ok(false)`: nada abriu (Java recusado ou Parar).
async fn run(app: &AppHandle, state: &AppState, ev: &Channel<PlayEvent>, cancel: &AtomicBool) -> Result<bool, UserErr> {
    let fatal = || UserErr::new(FATAL, NO_DISTRO);
    let failure = |e: String| UserErr::new(FAILURE, e);
    if commands::lock(state).selected_account().is_none() {
        return Err(UserErr::new(FAILURE, "Entre em uma conta antes de jogar."));
    }
    let data = data_dir(state)?;
    let d0 = commands::distro(state).ok_or_else(fatal)?;
    let server_id = commands::lock(state).selected_server().map(str::to_string).ok_or_else(fatal)?;
    let s0 = d0.server(&server_id).ok_or_else(fatal)?;
    let key0 = config_key(&server_id, &commands::lock(state).profiles(&server_id).selected);
    if !ensure_java(app, state, ev, cancel, &data, s0, &key0).await? || cancel.load(SeqCst) {
        return Ok(false);
    }

    let (d, server_id, profile) = prepare_files(app, state, ev, cancel, &data, true).await?;
    if cancel.load(SeqCst) {
        return Ok(false);
    }
    let server = d.server(&server_id).ok_or_else(fatal)?;
    let key = config_key(&server_id, &profile);
    send(ev, PlayEvent::Status { text: "Preparando para iniciar..".into() });
    // O token do Minecraft vence em 24h; sem renovar aqui o jogo abre com ele vencido e o servidor recusa.
    if !commands::validate_selected(state).await {
        return Err(failure("A sessão da conta expirou. Entre de novo com a Microsoft para jogar.".into()));
    }
    let account = commands::lock(state).selected_account().cloned().ok_or_else(|| failure("Entre em uma conta antes de jogar.".into()))?;
    let common = data.join("common");
    let game_dir = instance::game_dir(&data, &profile, &server_id).ok_or_else(fatal)?;
    let version = launcher_version(app);
    let client = download::client(&version).map_err(failure)?;
    let loader = launch::loader::load(server, &common, &game_dir).map_err(failure)?;
    let vanilla = mojang::index::load_version(&client, mojang::VERSION_MANIFEST, &common, server.mc_version()).await.map_err(failure)?;

    let prove: &ticket::Prove = &vac::prove;
    let distro_version = d.raw["version"].as_str().unwrap_or_default();
    let request = ticket::Request {
        account: &account,
        modpack: Some((server_id.as_str(), distro_version)),
        launcher_version: &version,
        prove: vac::available().then_some(prove),
    };
    let file = state.launcher_dir.join("vac-ticket.json");
    // Em build de desenvolvimento (o `process.defaultApp` da 5.x) um ticket recusado não impede de abrir.
    let saved = match ticket::obtain(&client, &ticket::url(), &file, &request, cfg!(debug_assertions), now_ms()).await {
        ticket::Obtained::Fresh(t) => {
            eprintln!("[jogo] ticket emitido");
            Some(t)
        }
        ticket::Obtained::Fallback { failure, ticket } => {
            eprintln!("[jogo] ticket não emitido ({}): {}", failure.code, if ticket.is_some() { "usando o último" } else { "abrindo sem ticket" });
            ticket
        }
        ticket::Obtained::Refused { failure, title } => return Err(UserErr::new(title, failure.message)),
    };
    if cancel.load(SeqCst) {
        return Ok(false);
    }

    send(ev, PlayEvent::Status { text: "Iniciando o jogo..".into() });
    let natives = launch::natives_dir(&std::env::temp_dir()).map_err(|e| failure(e.to_string()))?;
    let dock_icon = app.path().resource_dir().unwrap_or_default().join("minecraft.icns");
    let release = launch::os_release();
    let config = commands::lock(state).clone();
    let started_at = SystemTime::now();
    let built = launch::build(&Inputs {
        server,
        vanilla: &vanilla,
        loader: &loader,
        account: &account,
        config: &config,
        config_key: &key,
        common: &common,
        game_dir: &game_dir,
        natives: &natives,
        launcher_version: &version,
        dock_icon: &dock_icon,
        os: mojang::os(),
        arch: mojang::node_arch(),
        os_release: &release,
        vac: &|dir: &Path| vac::unpack_built_in(dir),
    });
    let command = match built {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&natives);
            return Err(failure(e));
        }
    };
    eprintln!("[jogo] {}", game::loggable(&command.args, account["accessToken"].as_str()).join(" "));
    let on_play = config.launcher_settings().launcher_on_play;
    let player = account["displayName"].as_str().unwrap_or_default();
    // A trava fica até o Discord estar ligado: um jogo que fecha na hora espera aqui e encontra o estado certo.
    let mut slot = lock(&state.play.game);
    let spawned = game::spawn(
        &game::Spawn { command: &command, stdin: &ticket::stdin(saved.as_ref()), natives: Some(&natives), player, started_at },
        sink(app.clone(), ev.clone(), on_play),
    );
    let g = match spawned {
        Ok(g) => g,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&natives);
            return Err(failure(e.to_string()));
        }
    };
    *slot = Some(g);
    // `startRpc`: o jogo assume o Discord com "Aguardando Cliente..".
    if config.launcher_settings().discord_presence {
        if let Some((id, a)) = discord::activity(&d.raw["discord"], &server.raw["discord"], "Aguardando Cliente..") {
            state.discord.set(id, a, true);
            state.play.game_rpc.store(true, SeqCst);
        }
    }
    drop(slot);
    Ok(true)
}

/// Os eventos do jogo viram janela, Discord e tela (`watchGame`).
fn sink(app: AppHandle, ev: Channel<PlayEvent>, on_play: String) -> game::Sink {
    Arc::new(move |e| {
        let state = app.state::<AppState>();
        let rpc = state.play.game_rpc.load(SeqCst);
        match e {
            game::Event::Log { stderr, line } => send(&ev, PlayEvent::Log { stream: if stderr { "stderr" } else { "stdout" }, line }),
            game::Event::Detected => match on_play.as_str() {
                "tray" => {
                    if let Err(e) = tray::hide_to_tray(app.clone()) {
                        eprintln!("[jogo] não escondeu o launcher: {e}");
                    }
                }
                "minimize" => {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.minimize();
                    }
                }
                _ => {}
            },
            game::Event::Started => {
                if rpc && lock(&state.play.game).is_some() {
                    state.discord.details("Carregando jogo..");
                }
                send(&ev, PlayEvent::Started);
            }
            game::Event::Joining if rpc => state.discord.details("Entrando no Oblyvium!"),
            game::Event::Joined if rpc => state.discord.details("Explorando o Reino!"),
            game::Event::Joining | game::Event::Joined => {}
            game::Event::Exit(x) => {
                *lock(&state.play.game) = None;
                tray::show_launcher(&app);
                if state.play.game_rpc.swap(false, SeqCst) {
                    launcher_presence(&state, true);
                }
                send(
                    &ev,
                    PlayEvent::Exit {
                        code: x.code,
                        started: x.started,
                        crash_report: x.crash_report.map(|p| p.to_string_lossy().into_owned()),
                        stopped_by_player: x.stopped_by_player,
                    },
                );
            }
        }
    })
}

/// `updateLauncherPresence`: "No launcher" no Discord, a não ser que o jogo esteja com ele.
pub fn launcher_presence(state: &AppState, reset_timer: bool) {
    let c = commands::lock(state);
    if !c.launcher_settings().discord_presence {
        state.discord.clear();
        return;
    }
    if state.play.game_rpc.load(SeqCst) {
        return;
    }
    let Some(d) = commands::distro(state) else { return };
    let server = c.selected_server().and_then(|id| d.server(id)).map_or(&Value::Null, |s| &s.raw["discord"]);
    match discord::activity(&d.raw["discord"], server, "No launcher") {
        Some((id, a)) => state.discord.set(id, a, reset_timer),
        None => state.discord.clear(),
    }
}

/// Marca ocupado; `None` se já há uma abertura ou um jogo rodando (a 5.x devolve `false`).
fn begin(state: &AppState) -> Option<Arc<AtomicBool>> {
    if lock(&state.play.game).is_some() || state.play.busy.swap(true, SeqCst) {
        return None;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *lock(&state.play.cancel) = cancel.clone();
    Some(cancel)
}

#[tauri::command]
pub async fn play(app: AppHandle, state: State<'_, AppState>, events: Channel<PlayEvent>) -> Result<bool, UserErr> {
    let Some(cancel) = begin(&state) else { return Ok(false) };
    let result = run(&app, &state, &events, &cancel).await;
    state.play.busy.store(false, SeqCst);
    match result {
        Ok(true) => Ok(true),
        // Cancelado pelo Parar: a 5.x não mostra erro.
        _ if cancel.load(SeqCst) => Ok(false),
        other => other,
    }
}

/// `verifyOnly`: confere e baixa os arquivos sem abrir o jogo nem mexer no conteúdo.
#[tauri::command]
pub async fn verify_files(app: AppHandle, state: State<'_, AppState>, events: Channel<PlayEvent>) -> Result<bool, UserErr> {
    let Some(cancel) = begin(&state) else { return Ok(false) };
    let result = match data_dir(&state) {
        Ok(data) => prepare_files(&app, &state, &events, &cancel, &data, false).await.map(|_| true),
        Err(e) => Err(e),
    };
    state.play.busy.store(false, SeqCst);
    match result {
        Ok(_) => Ok(true),
        _ if cancel.load(SeqCst) => Ok(false),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub fn answer_java(state: State<'_, AppState>, accept: bool) {
    if let Some(tx) = lock(&state.play.java_answer).take() {
        let _ = tx.send(accept);
    }
}

/// `stop`: cancela a preparação e fecha o jogo.
#[tauri::command]
pub fn stop_game(state: State<'_, AppState>) {
    lock(&state.play.cancel).store(true, SeqCst);
    lock(&state.play.java_answer).take();
    if let Some(g) = lock(&state.play.game).as_ref() {
        g.stop();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLow {
    free_mb: f64,
    need_mb: f64,
}

/// `memoryWarning` com a memória máxima do perfil. O PowerShell leva até 10 s: fora da thread do app.
#[tauri::command]
pub async fn memory_warning(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Option<MemoryLow>, String> {
    let key = config_key(&server_id, &profile_id);
    let max = memory::ram_mb(commands::lock(&state).value()["javaConfig"][&key]["maxRAM"].as_str().unwrap_or_default());
    let low = tauri::async_runtime::spawn_blocking(move || memory::warning(max)).await.map_err(|e| e.to_string())?;
    Ok(low.map(|l| MemoryLow { free_mb: l.free_mb, need_mb: l.need_mb }))
}

fn exit_code_of(p: Option<vulkan::Problem>) -> i32 {
    match p {
        None => 0,
        Some(vulkan::Problem::NoLoader) => 10,
        Some(vulkan::Problem::NoSupport) => 11,
    }
}

/// Código de saída da sonda; `None` quando passou do prazo. Sonda que quebrou não impede de jogar.
fn problem_from_exit(code: Option<i32>) -> Option<vulkan::Problem> {
    match code {
        Some(10) => Some(vulkan::Problem::NoLoader),
        Some(11) => Some(vulkan::Problem::NoSupport),
        _ => None,
    }
}

/// O que o processo da sonda faz (`main` com `--vulkan-probe`).
pub fn vulkan_probe_exit_code() -> i32 {
    exit_code_of(vulkan::problem())
}

/// A sonda no próprio executável, num processo à parte; o resultado fica guardado, como na 5.x.
fn vulkan_in_child() -> Option<vulkan::Problem> {
    static CACHE: OnceLock<Option<vulkan::Problem>> = OnceLock::new();
    *CACHE.get_or_init(|| {
        let mut cmd = std::process::Command::new(std::env::current_exe().ok()?);
        cmd.arg(VULKAN_PROBE_ARG);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().ok()?;
        let deadline = Instant::now() + VULKAN_TIMEOUT;
        let code = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s.code(),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        problem_from_exit(code)
    })
}

/// `vulkanProblem`: só servidores com "vulkan" no id.
#[tauri::command]
pub async fn vulkan_problem(server_id: String) -> Result<bool, String> {
    if !vulkan::applies(&server_id) {
        return Ok(false);
    }
    let p = tauri::async_runtime::spawn_blocking(vulkan_in_child).await.map_err(|e| e.to_string())?;
    Ok(p.is_some())
}
```

- [ ] **Step 5: `main.rs`.**
  - **Pasta de dados:** trocar `let loaded = launcher_core::config::load(&dir, &launcher_core::config::sys_root(), false)?;` por:

```rust
            // Pasta de dados padrão dentro da pasta do launcher de teste: até a Fase 7 nada vai para a da 5.x.
            let loaded = launcher_core::config::load(&dir, &dir, false)?;
```

    e trocar o comentário da linha de cima ("Até a Fase 7 o launcher em Tauri não é o launcher do jogador e não pode levar a config da 5.x.") por "Até a Fase 7 o launcher em Tauri não leva a config nem a pasta de dados da 5.x."

  - **`AppState`:** no `app.manage(commands::AppState { … })`, acrescentar:

```rust
                play: Default::default(),
                discord: launcher_core::discord::Discord::start(),
```

  - **Sonda do Vulkan:** no começo de `fn main()`, antes do `tauri::Builder`:

```rust
    // A sonda do Vulkan roda neste mesmo executável, num processo à parte: um driver com defeito derruba só ela.
    if std::env::args().nth(1).as_deref() == Some(play::VULKAN_PROBE_ARG) {
        std::process::exit(play::vulkan_probe_exit_code());
    }
```

  - **Comandos:** no `generate_handler!`, depois de `commands::open_external,`:

```rust
            play::play,
            play::verify_files,
            play::answer_java,
            play::stop_game,
            play::memory_warning,
            play::vulkan_problem,
```

- [ ] **Step 6:** em `src-tauri/tauri.conf.json`, trocar `"version": "0.1.0"` por `"version": "6.0.0"`.

- [ ] **Step 7:** `cargo test -p oblyvium-launcher play` → os 3 passam. Depois, testes do workspace e clippy.

- [ ] **Step 8: a sonda à parte responde igual à de dentro.** `cargo build -p oblyvium-launcher`, depois:
  - `target/debug/oblyvium-launcher.exe --vulkan-probe; echo $?` → `0` nesta máquina (a 4b achou "sem problema" aqui);
  - a janela do launcher não abre;
  - anotar no relatório.

- [ ] **Step 9:** commit `feat(app): Jogar, Verificar, Parar, memória e Vulkan ligados no launcher, com a pasta de dados isolada`.

---

### Task 4: a tela usa os comandos novos

**Arquivo:** `ui/src/backend/tauri.ts`

- [ ] **Step 1:** no import do `@tauri-apps/api/core`, trazer `Channel`: `import { Channel, invoke } from '@tauri-apps/api/core'`. No import de tipos, acrescentar `LaunchHandlers` e `LaunchProgress`. Depois de `type LoginReply …`:

```ts
/** Eventos do Jogar e do Verificar (PlayEvent do Rust). */
type PlayEvent =
  | { kind: 'status'; text: string }
  | { kind: 'progress'; phase: LaunchProgress['phase']; percent: number }
  | { kind: 'askJava'; major: number }
  | { kind: 'modsDisabled'; files: string[] }
  | { kind: 'log'; stream: 'stdout' | 'stderr'; line: string }
  | { kind: 'started' }
  | { kind: 'exit'; code: number | null; started: boolean; crashReport: string | null; stoppedByPlayer: boolean }

/** Canal que entrega os eventos aos handlers; a pergunta do Java volta pelo answer_java. */
function playChannel(h: Partial<LaunchHandlers>): Channel<PlayEvent> {
  const ch = new Channel<PlayEvent>()
  ch.onmessage = (e) => {
    switch (e.kind) {
      case 'status': h.onStatus?.(e.text); break
      case 'progress': h.onProgress?.({ phase: e.phase, percent: e.percent }); break
      case 'askJava':
        void Promise.resolve(h.askDownloadJava?.({ major: e.major }) ?? false)
          .catch(() => false)
          .then((accept) => invoke('answer_java', { accept }))
          .catch((err) => console.error('[tauri] answer_java', err))
        break
      case 'modsDisabled': h.onModsDisabled?.(e.files); break
      case 'log': h.onLog?.({ stream: e.stream, line: e.line }); break
      case 'started': h.onStarted?.(); break
      case 'exit': h.onExit?.({ code: e.code, started: e.started, crashReport: e.crashReport, stoppedByPlayer: e.stoppedByPlayer }); break
    }
  }
  return ch
}
```

- [ ] **Step 2:** trocar o `launch()` provisório (o comentário `// shortcut: abrir o jogo chega na Fase 4…` e o método) por:

```ts
    async launch(h) {
      try {
        return await invoke<boolean>('play', { events: playChannel(h) })
      } catch (e) {
        throw toUserError(e, 'Não foi possível abrir o jogo')
      }
    },
    stop() {
      invoke('stop_game').catch(fail('stop_game'))
    },
    async verifyFiles(h) {
      try {
        return await invoke<boolean>('verify_files', { events: playChannel(h) })
      } catch (e) {
        throw toUserError(e, 'Erro Durante a Verificação de Arquivos')
      }
    },
    async memoryWarning(serverId, profileId) {
      try {
        return await invoke<{ freeMb: number; needMb: number } | null>('memory_warning', { serverId, profileId })
      } catch (e) {
        fail('memory_warning')(e)
        return null
      }
    },
    async vulkanProblem(serverId) {
      try {
        return (await invoke<boolean>('vulkan_problem', { serverId })) ? true : null
      } catch (e) {
        fail('vulkan_problem')(e)
        return null
      }
    },
    // shortcut: os relatórios de queda e de falha chegam na Fase 5; até lá nada aparece (o mock mostraria um de mentira).
    async prepareCrashReport() {
      return null
    },
    async prepareLaunchFailureReport() {
      return null
    },
    async pendingCrashReport() {
      return null
    },
    async dismissCrashReport() {},
```

- [ ] **Step 3:** em `ui/`: `npm run build` → sem erro de tipo. Atualizar o comentário do topo do arquivo: "A Fase 4c trouxe o Jogar, o Verificar, o Parar e os avisos de memória e de Vulkan."

- [ ] **Step 4:** commit `feat(ui): Jogar, Verificar e Parar pelo Rust no launcher em Tauri`.

---

### Task 5 (com o Erick): chave da 6.0.0 e entrada no servidor

Esta task não tem código. O controlador prepara e confere; o Erick faz o que precisa da conta e da chave de publicação dele.

- [ ] **Step 1: chave da build de teste no site (Erick).**
  - A chave de publicação (`LAUNCHER_PUBLISH_KEY`) é a mesma que o CI da 5.x usa, e nunca passa pelo controlador.
  - O controlador prepara os dois arquivos numa pasta temporária fora do repositório, sem mostrar a chave. Em PowerShell, dentro do worktree:

```powershell
$k = Join-Path $env:TEMP 'oblyvium-6.0.0-chave'; New-Item -ItemType Directory -Force $k | Out-Null
node -e "const fs=require('fs');const r=JSON.parse(fs.readFileSync('crates/launcher-core/vac-native/release-key.json','utf8'));fs.writeFileSync(process.argv[1]+'/release-key.json',JSON.stringify({version:'6.0.0',key:r.key,vac:r.vac}));fs.writeFileSync(process.argv[1]+'/latest.yml','version: 6.0.0\n')" $k
```

  - O Erick roda, com a chave dele no ambiente:

```powershell
node -e "require('./scripts/publish-update.cjs').registerReleaseKey({baseUrl:'https://staff.oblyvium.com.br',key:process.env.LAUNCHER_PUBLISH_KEY,distDir:process.argv[1],feed:'latest.yml',keyFile:process.argv[1]+'/release-key.json'}).catch(e=>{console.error(e.message);process.exit(1)})" $k
```

  - Saída esperada: `registered release key for 6.0.0`.
  - Depois: `Remove-Item -Recurse -Force $k`.

- [ ] **Step 2: pasta da 5.x antes.**
  - Guardar a data da última mudança em `%APPDATA%\.OblyviumLauncher` e em `%APPDATA%\Oblyvium Launcher`, só leitura: `(Get-ChildItem -Recurse -File <pasta> | Measure-Object LastWriteTime -Maximum).Maximum`.
  - O Discord do Erick fica aberto.

- [ ] **Step 3: abrir.**
  - Rodar o launcher com `cargo tauri dev`, dentro de `src-tauri`, em segundo plano, com a saída num arquivo.
  - O Erick entra com a conta Microsoft dele e escolhe o servidor principal, com "esconder na bandeja".

- [ ] **Step 4: Jogar com a conta Microsoft.** Conferir:
  - o Java é perguntado e baixado para `%APPDATA%\Oblyvium Launcher Tauri\.OblyviumLauncher\runtime`;
  - os arquivos vão para a mesma pasta;
  - o log mostra `[jogo] ticket emitido` (e não "não emitido");
  - o launcher vai para a bandeja quando o jogo abre;
  - o Discord mostra "Aguardando Cliente..", depois "Carregando jogo..", "Entrando no Oblyvium!" e "Explorando o Reino!";
  - o Erick entra no servidor;
  - ao fechar o jogo, a janela volta, o Discord volta para "No launcher" e a pasta `WCNatives/<hex>` desta abertura sumiu.

- [ ] **Step 5: offline e Parar.** Jogar de novo com uma conta offline:
  - o ticket é emitido e o Erick entra no servidor;
  - o Parar com o jogo aberto fecha o jogo e o `onExit` chega com `stoppedByPlayer`.

- [ ] **Step 6: Parar durante a preparação.** Parar no meio do download de um perfil novo: o Jogar termina sem erro na tela.

- [ ] **Step 7: pasta da 5.x depois.** As duas datas do Step 2 não mudaram.

- [ ] **Step 8:** fechar o launcher de teste (só o processo que o controlador abriu) e anotar tudo no relatório: o que passou, o que não passou e o que não deu para conferir.

---

### Task 6 (controlador): revisão, resultado e memória

- [ ] **Step 1: revisão independente** (`superpowers:code-reviewer`) de `0ea3fc9..HEAD` desta fase. Pontos a pedir:
  - comparar com `launchservice.js` (`launch`, `prepareFiles`, `verifyOnly`, `ensureJava`, `watchGame`, `stop`, `updateLauncherPresence`), `discordwrapper.js` e `electron.ts`;
  - concorrência entre o `play`, o `stop_game` e o `Exit`;
  - Unix não compilado.

  Corrigir o que for real e fazer commit `fix: correções da revisão da Fase 4c`.

- [ ] **Step 2: resultado.** Acrescentar "## Fase 4c" em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`, com:
  - os commits;
  - os testes;
  - o resultado da Task 5, passo a passo;
  - a revisão;
  - o que ficou para depois: Mac e Linux, conteúdo bloqueado e relatórios (Fase 5), atualização (Fase 6).

  Commit `docs: resultado da Fase 4c`.

- [ ] **Step 3: memória.**
  - Atualizar a linha do launcher em `MEMORY.md` e acrescentar uma linha datada em `project_launcher_tauri.md`, com a 4c feita e a Fase 4 fechada (ou o que faltar).
  - Anotar que a chave da 6.0.0 está registrada no site para a build de teste.
