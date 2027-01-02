//! O Jogar da 5.x (`launch()` do launchservice) ligado no app: Java, arquivos, sessão, ticket, comando e processo,
//! mais a janela e o Discord que o `watchGame` mexia. Instâncias dos jogadores e conteúdo bloqueado são da Fase 5.

use crate::commands::{self, now_ms, AppState, UserErr};
use crate::{crash, tray};
use launcher_core::config::{self, profiles::config_key};
use launcher_core::discord;
use launcher_core::distro::{Distribution, Server};
use launcher_core::download::{self, engine::Progress, verify, Events};
use launcher_core::java::{self, probe, remote, Found};
use launcher_core::launch::{self, game, memory, ticket, vulkan, Inputs};
use launcher_core::distro::java::JavaOptions;
use launcher_core::instances::{args, install, store};
use launcher_core::{content, instance, mojang, prepare, vac};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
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
    /// O alvo da abertura em andamento: o Encerrar de outro jogo não cancela esta.
    preparing: Mutex<Option<String>>,
    /// O Parar marca; cada abertura ganha o seu.
    cancel: Mutex<Arc<AtomicBool>>,
    java_answer: Mutex<Option<oneshot::Sender<bool>>>,
    detached: AtomicBool,
    /// Os jogos abertos, pelo alvo: o id do servidor oficial ou do modpack do jogador.
    games: Mutex<HashMap<String, game::Game>>,
    /// A tela de cada jogo aberto, pelo alvo: um reload da janela pega de volta o log e os eventos.
    watches: Mutex<HashMap<String, Arc<Watch>>>,
    /// O jogo é dono do status do Discord (`hasRPC` da 5.x).
    game_rpc: AtomicBool,
    /// A última saída do jogo, para o relatório de queda (`lastExit` da 5.x).
    pub(crate) last_exit: Mutex<Option<LastExit>>,
    /// A última falha ao abrir, para o relatório de falha (`lastFailure` da 5.x).
    pub(crate) last_failure: Mutex<Option<launcher_core::crash::collect::Failure>>,
    /// Download em segundo plano: o Jogar e as outras tarefas marcam para ele parar.
    pub(crate) bg_cancel: Mutex<Arc<AtomicBool>>,
    /// Preso enquanto o download em segundo plano roda; o Jogar espera ele soltar antes de conferir os arquivos.
    pub(crate) bg: tokio::sync::Mutex<()>,
}

/// O que o relatório precisa saber da última saída do jogo.
#[derive(Clone, Debug)]
pub(crate) struct LastExit {
    pub code: Option<i32>,
    pub crash_report: Option<PathBuf>,
    pub game_dir: PathBuf,
    pub started_at_ms: i64,
    pub server_id: String,
    pub config_key: Option<String>,
    pub instance: bool,
}

/// O que o `sink` guarda da abertura para montar o `LastExit` quando o jogo sair.
struct ExitInfo {
    game_dir: PathBuf,
    started_at_ms: i64,
    server_id: String,
    config_key: Option<String>,
    instance: bool,
    /// O perfil do servidor oficial; o modpack do jogador não tem.
    profile_id: Option<String>,
}

/// Linhas guardadas por jogo para a tela depois de um reload (o `MAX_LOGS` da tela).
const KEPT_LINES: usize = 5000;

/// O canal da tela de um jogo e as últimas linhas dele. A mesma trava guarda os dois:
/// trocar o canal e copiar as linhas acontecem entre duas linhas, nenhuma se perde nem repete.
pub(crate) struct Watch {
    inner: Mutex<WatchInner>,
    profile_id: Option<String>,
    started_at_ms: i64,
}

struct WatchInner {
    ev: Channel<PlayEvent>,
    lines: VecDeque<LogView>,
    started: bool,
}

#[derive(Serialize, Clone)]
pub struct LogView {
    stream: &'static str,
    line: String,
}

impl Watch {
    fn send(&self, e: PlayEvent) {
        let mut w = lock(&self.inner);
        match &e {
            PlayEvent::Log { stream, line } => {
                if w.lines.len() == KEPT_LINES {
                    w.lines.pop_front();
                }
                w.lines.push_back(LogView { stream, line: line.clone() });
            }
            PlayEvent::Started => w.started = true,
            _ => {}
        }
        send(&w.ev, e);
    }
}

/// Um jogo aberto, como a tela recarregada precisa dele.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenGame {
    target: String,
    profile_id: Option<String>,
    started_at_ms: i64,
    started: bool,
    lines: Vec<LogView>,
}

/// Os alvos dos jogos abertos.
#[tauri::command]
pub fn open_games(state: State<'_, AppState>) -> Vec<String> {
    lock(&state.play.games).keys().cloned().collect()
}

/// O alvo da abertura em andamento, para a tela recarregada esperar por ela.
#[tauri::command]
pub fn preparing_target(state: State<'_, AppState>) -> Option<String> {
    // Quem ouvia o canal desta abertura sumiu no reload: a pergunta do Java não teria resposta e prenderia o Jogar.
    let preparing = lock(&state.play.preparing);
    if preparing.is_some() {
        state.play.detached.store(true, SeqCst);
        lock(&state.play.java_answer).take();
    }
    preparing.clone()
}

/// Passa os eventos do jogo de `target` para o canal novo e devolve o que a tela perdeu. `None`: o jogo já fechou.
#[tauri::command]
pub fn reattach_game(state: State<'_, AppState>, target: String, events: Channel<PlayEvent>) -> Option<OpenGame> {
    if !lock(&state.play.games).contains_key(&target) {
        return None;
    }
    let watch = lock(&state.play.watches).get(&target).cloned()?;
    let mut w = lock(&watch.inner);
    w.ev = events;
    Some(OpenGame { target, profile_id: watch.profile_id.clone(), started_at_ms: watch.started_at_ms, started: w.started, lines: w.lines.iter().cloned().collect() })
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O que a tela mostra de cada item desligado: `{ title, type }`.
#[derive(Serialize, Clone)]
pub struct BlockedView {
    title: String,
    #[serde(rename = "type")]
    kind: launcher_core::profile_content::Kind,
}

/// O que a tela recebe durante o Jogar e o Verificar (os `LaunchHandlers` do contrato).
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PlayEvent {
    Status { text: String },
    /// `files`: arquivos baixados numa leva, só no aviso final dela (o Reparar soma e mostra).
    /// `done`/`total` em bytes da leva e `speed` em bytes por segundo.
    Progress { phase: &'static str, percent: f64, files: u64, done: u64, total: u64, speed: u64 },
    AskJava { major: u64 },
    ModsDisabled { files: Vec<String> },
    /// Itens proibidos pela staff que foram desligados (`onBlocked`).
    Blocked { items: Vec<BlockedView> },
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
pub(crate) fn data_dir(state: &AppState) -> Result<PathBuf, UserErr> {
    data_dir_of(&commands::lock(state))
}

/// O `data_dir` com a config já travada.
pub(crate) fn data_dir_of(c: &launcher_core::config::Config) -> Result<PathBuf, UserErr> {
    let data = PathBuf::from(c.launcher_settings().data_directory);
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

pub(crate) fn progress_event(phase: &'static str, p: &Progress) -> PlayEvent {
    PlayEvent::Progress { phase, percent: percent(p.done, p.total), files: p.files, done: p.done, total: p.total, speed: p.speed }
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
        sources: Some(prepare::Sources { modrinth: &state.modrinth, curseforge: &state.curseforge }),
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
        send(ev, progress_event(phase, &p));
    };
    let report = prepare::run(&job, &Events { status: &status, progress: &progress })
        .await
        .map_err(|e| UserErr::new(prepare_error_title(&lock(&last)), e))?;
    if !report.mods_disabled.is_empty() {
        send(ev, PlayEvent::ModsDisabled { files: report.mods_disabled });
    }
    if !report.blocked.is_empty() {
        let items = report.blocked.into_iter().map(|b| BlockedView { title: b.title, kind: b.kind }).collect();
        send(ev, PlayEvent::Blocked { items });
    }
    Ok((d.clone(), server_id, profile))
}

fn java_question(play: &PlayState, cancel: &AtomicBool) -> Option<oneshot::Receiver<bool>> {
    let mut answer = lock(&play.java_answer);
    if play.detached.load(SeqCst) || cancel.load(SeqCst) {
        return None;
    }
    let (tx, rx) = oneshot::channel();
    *answer = Some(tx);
    Some(rx)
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
            let Some(rx) = java_question(&state.play, cancel) else { return Ok(false) };
            if ev.send(PlayEvent::AskJava { major: server.java.suggested_major }).is_err() {
                lock(&state.play.java_answer).take();
                return Ok(false);
            }
            if !rx.await.unwrap_or(false) || cancel.load(SeqCst) {
                return Ok(false);
            }
            let client = download::client(&launcher_version(app)).map_err(|e| UserErr::new(FAILURE, e))?;
            let status = |s: &str| send(ev, PlayEvent::Status { text: s.into() });
            let progress = |p: Progress| send(ev, progress_event("java", &p));
            java::install::install(&client, &remote::Endpoints::default(), &server.java, data, os, arch, cancel, &Events { status: &status, progress: &progress })
                .await
                .map_err(|e| UserErr::new("Erro Durante o Download do Java", e))?
        }
    };
    commands::update(state, |c| {
        c.set_java_executable(key, &exec);
        Ok(())
    })
    .map(drop)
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
            if failure.code == "LAUNCHER_DESATUALIZADO" {
                crate::update::spawn_check(app);
            }
            eprintln!("[jogo] ticket não emitido ({}): {}", failure.code, if ticket.is_some() { "usando o último" } else { "abrindo sem ticket" });
            ticket
        }
        ticket::Obtained::Refused { failure, title } => {
            if failure.code == "LAUNCHER_DESATUALIZADO" {
                crate::update::spawn_check(app);
            }
            return Err(UserErr::new(title, failure.message));
        }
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
    let exit_info = ExitInfo { game_dir: game_dir.clone(), started_at_ms: now_ms(), server_id: server_id.clone(), config_key: Some(key.clone()), instance: false, profile_id: Some(profile.clone()) };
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
    let player = account["displayName"].as_str().unwrap_or_default();
    // A trava fica até o Discord estar ligado: um jogo que fecha na hora espera aqui e encontra o estado certo.
    let mut slot = lock(&state.play.games);
    // O Parar marca o cancel antes de olhar o jogo: ou ele vê o jogo aberto, ou o jogo não abre aqui.
    if cancel.load(SeqCst) {
        let _ = std::fs::remove_dir_all(&natives);
        return Ok(false);
    }
    let spawned = game::spawn(
        &game::Spawn { command: &command, stdin: &ticket::stdin(saved.as_ref()), content_key: saved.as_ref().and_then(|t| t.content_key.as_deref()), natives: Some(&natives), player, started_at, modpack: false },
        official_sink(app, ev, exit_info, &server_id, started_at),
    );
    let g = match spawned {
        Ok(g) => g,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&natives);
            return Err(failure(e.to_string()));
        }
    };
    slot.insert(server_id.clone(), g);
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

/// Memória e tamanho da janela de um modpack: os dele, ou os globais (`ramMb ?? round((maxRAM ?? 4) * 1024)`).
fn instance_sizes(i: &store::Instance, global_max_gb: Option<f64>, game_width: u64, game_height: u64) -> (u64, u64, u64) {
    let ram = i.ram_mb.unwrap_or_else(|| (global_max_gb.unwrap_or(4.0) * 1024.0).round() as u64);
    (ram, i.width.unwrap_or(game_width), i.height.unwrap_or(game_height))
}

/// `javaForInstance`: o Java escolhido no modpack, um do runtime do launcher ou um novo, baixado sem perguntar.
async fn instance_java(app: &AppHandle, ev: &Channel<PlayEvent>, cancel: &AtomicBool, data: &Path, inst: &store::Instance, major: u32) -> Result<String, UserErr> {
    if let Some(p) = inst.java_path.as_deref().filter(|p| !p.is_empty()) {
        return Ok(p.to_string());
    }
    let (os, arch) = (mojang::os(), mojang::node_arch());
    let supported = format!("{major}.x");
    let (data2, supported2, ev2) = (data.to_path_buf(), supported.clone(), ev.clone());
    let found = tauri::async_runtime::spawn_blocking(move || {
        java::find(None, &data2, &supported2, os, arch, &probe::probe, &|s| send(&ev2, PlayEvent::Status { text: s.into() }))
    })
    .await
    .map_err(|e| UserErr::new(FAILURE, e.to_string()))?;
    if let Found::Other(exec) = found {
        return Ok(exec);
    }
    // O `latestOpenJDK(major)` da 5.x: Temurin, Corretto no macOS.
    let options = JavaOptions { supported, suggested_major: u64::from(major), distribution: if os == "darwin" { "CORRETTO" } else { "TEMURIN" }.into() };
    let client = download::client(&launcher_version(app)).map_err(|e| UserErr::new(FAILURE, e))?;
    let status = |s: &str| send(ev, PlayEvent::Status { text: s.into() });
    let progress = |p: Progress| send(ev, progress_event("java", &p));
    java::install::install(&client, &remote::Endpoints::default(), &options, data, os, arch, cancel, &Events { status: &status, progress: &progress })
        .await
        .map_err(|e| UserErr::new("Erro Durante o Download do Java", e))
}

/// Soma o tempo de jogo ao que está no disco agora (`onFinish` do `launchInstance`).
fn add_play_time(data: &Path, id: &str, started_at: SystemTime) {
    let Some(cur) = store::get(data, id) else { return };
    let ms = started_at.elapsed().unwrap_or_default().as_millis() as f64;
    if let Err(e) = store::update(data, id, &serde_json::json!({ "playTimeMs": cur.play_time_ms + ms })) {
        eprintln!("[modpacks] tempo de jogo não gravado: {e}");
    }
}

/// O `sink` de um servidor oficial, somando o tempo de jogo na config antes de avisar a tela (que relê a lista).
fn official_sink(app: &AppHandle, ev: &Channel<PlayEvent>, info: ExitInfo, server_id: &str, started_at: SystemTime) -> game::Sink {
    let inner = sink(app.clone(), ev.clone(), info);
    let (app, id) = (app.clone(), server_id.to_string());
    Arc::new(move |e| {
        if let Some(ms) = official_play_time_ms(&e, started_at) {
            if let Err(err) = commands::update(&app.state::<AppState>(), |c| {
                c.add_play_time(&id, ms);
                Ok(())
            }) {
                eprintln!("[jogo] tempo de jogo não gravado: {err}");
            }
        }
        inner(e)
    })
}

/// Tempo a somar quando o jogo fecha: só se ele chegou a abrir (queda na partida não conta).
fn official_play_time_ms(e: &game::Event, started_at: SystemTime) -> Option<f64> {
    match e {
        game::Event::Exit(x) if x.started => Some(started_at.elapsed().unwrap_or_default().as_millis() as f64),
        _ => None,
    }
}

/// O que a instalação de um modpack do jogador deixa pronto para abrir o jogo.
struct Installed {
    data: PathBuf,
    common: PathBuf,
    game_dir: PathBuf,
    inst: store::Instance,
    version: Value,
    java: String,
    launcher: String,
    platform: install::Platform,
    index: Value,
}

/// Mojang, loader, bibliotecas e Java de um modpack do jogador. `repair`: esquece o cache de verificação das pastas
/// dele antes, para refazer todos os hashes (o Reparar). `Ok(None)` = cancelado.
async fn install_instance(app: &AppHandle, state: &AppState, ev: &Channel<PlayEvent>, cancel: &AtomicBool, id: &str, repair: bool) -> Result<Option<Installed>, UserErr> {
    let failure = |e: String| UserErr::new(FAILURE, e);
    let data = data_dir(state)?;
    let common = data.join("common");
    let inst = crate::content::modpack(&data, id)?;
    let game_dir = store::game_dir(&data, id).map_err(|e| failure(e.to_string()))?;
    std::fs::create_dir_all(&game_dir).map_err(|e| failure(e.to_string()))?;
    send(ev, PlayEvent::Status { text: "Carregando a versão do Minecraft".into() });
    let version = state.meta.resolve(&common, &inst.mc_version, &inst.loader, inst.loader_version.as_deref()).await.map_err(|e| {
        eprintln!("[modpacks] versão não carregou: {e}");
        UserErr::new("Versão indisponível", "Não foi possível baixar as informações desta versão. Verifique a conexão e tente de novo.")
    })?;
    if cancel.load(SeqCst) {
        return Ok(None);
    }
    let java = instance_java(app, ev, cancel, &data, &inst, install::java_major(&version)).await?;
    if cancel.load(SeqCst) {
        return Ok(None);
    }

    let launcher = launcher_version(app);
    let client = download::client(&launcher).map_err(failure)?;
    let platform = install::Platform::current();
    let cache_file = data.join("verify-cache.json");
    let mut loaded = download::cache::VerifyCache::load(&cache_file);
    if repair {
        loaded.forget_under(&common);
        loaded.forget_under(&game_dir);
    }
    let cache = Mutex::new(loaded);
    let status = |s: &str| send(ev, PlayEvent::Status { text: s.into() });
    let progress = |p: Progress| {
        let phase = if p.file.is_empty() { "verify" } else { "download" };
        send(ev, progress_event(phase, &p));
    };
    let events = Events { status: &status, progress: &progress };
    let java_path = PathBuf::from(&java);
    let job = install::Job {
        client: &client,
        common: &common,
        game_dir: &game_dir,
        version: &version,
        java: &java_path,
        platform: &platform,
        cache: &cache,
        cancel,
        events: &events,
        run: &install::spawn_processor,
    };
    let installed = install::install(&job).await;
    if let Err(e) = cache.into_inner().unwrap_or_else(PoisonError::into_inner).save(&cache_file) {
        eprintln!("[modpacks] cache de verificação não gravado: {e}");
    }
    let index = match installed {
        Ok(i) => i,
        Err(install::InstallError::Cancelled) => return Ok(None),
        Err(e) => return Err(UserErr::new("Não foi possível instalar", e.to_string())),
    };
    if cancel.load(SeqCst) {
        return Ok(None);
    }
    Ok(Some(Installed { data, common, game_dir, inst, version, java, launcher, platform, index }))
}

/// O Jogar de um modpack dos jogadores (`launchInstance` da 5.x), sem ticket e sem Discord do jogo.
async fn run_instance(app: &AppHandle, state: &AppState, ev: &Channel<PlayEvent>, cancel: &AtomicBool, id: &str) -> Result<bool, UserErr> {
    let failure = |e: String| UserErr::new(FAILURE, e);
    if commands::lock(state).selected_account().is_none() {
        return Err(failure("Entre em uma conta antes de jogar.".into()));
    }
    let Some(Installed { data, common, game_dir, inst, version, java, launcher, platform, index }) = install_instance(app, state, ev, cancel, id, false).await? else {
        return Ok(false);
    };

    send(ev, PlayEvent::Status { text: "Preparando para iniciar..".into() });
    if !commands::validate_selected(state).await {
        return Err(failure("A sessão da conta expirou. Entre de novo com a Microsoft para jogar.".into()));
    }
    let account = commands::lock(state).selected_account().cloned().ok_or_else(|| failure("Entre em uma conta antes de jogar.".into()))?;
    let natives = launch::natives_dir(&std::env::temp_dir()).map_err(|e| failure(e.to_string()))?;
    let (global, game, client_token) = {
        let c = commands::lock(state);
        (c.global_max_ram(), c.game_settings(&[], config::ram::total_memory()), c.value()["clientToken"].as_str().map(str::to_string))
    };
    let (ram_mb, width, height) = instance_sizes(&inst, global, game.width, game.height);
    let (common2, game_dir2, natives2, account2, launcher2) = (common.clone(), game_dir.clone(), natives.clone(), account.clone(), launcher.clone());
    let (jvm_args, fullscreen) = (inst.jvm_args.clone(), inst.fullscreen);
    let built = tauri::async_runtime::spawn_blocking(move || {
        args::build_args(&args::ArgsInput {
            common: &common2,
            game_dir: &game_dir2,
            version: &version,
            index: &index,
            natives: &natives2,
            account: &account2,
            ram_mb,
            jvm_args: &jvm_args,
            width,
            height,
            fullscreen,
            launcher_version: &launcher2,
            client_token: client_token.as_deref(),
            platform: &platform,
        })
    })
    .await
    .map_err(|e| failure(e.to_string()))
    .and_then(|r| r.map_err(|e| failure(e.to_string())));
    let args = match built {
        Ok(a) => a,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&natives);
            return Err(e);
        }
    };
    send(ev, PlayEvent::Status { text: "Iniciando o jogo..".into() });
    let command = launch::Command { program: java, args, cwd: game_dir.clone() };
    eprintln!("[modpacks] {}", game::loggable(&command.args, account["accessToken"].as_str()).join(" "));
    let player = account["displayName"].as_str().unwrap_or_default();
    let started_at = SystemTime::now();
    let exit_info = ExitInfo { game_dir: game_dir.clone(), started_at_ms: now_ms(), server_id: id.to_string(), config_key: None, instance: true, profile_id: None };
    let inner = sink(app.clone(), ev.clone(), exit_info);
    let (data2, id2) = (data.clone(), id.to_string());
    let on: game::Sink = Arc::new(move |e| {
        if let game::Event::Exit(x) = &e {
            if x.started {
                add_play_time(&data2, &id2, started_at);
            }
        }
        inner(e)
    });
    let mut slot = lock(&state.play.games);
    if cancel.load(SeqCst) {
        let _ = std::fs::remove_dir_all(&natives);
        return Ok(false);
    }
    let spawned = game::spawn(&game::Spawn { command: &command, stdin: "", content_key: None, natives: Some(&natives), player, started_at, modpack: true }, on);
    let g = match spawned {
        Ok(g) => g,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&natives);
            return Err(failure(e.to_string()));
        }
    };
    slot.insert(id.to_string(), g);
    drop(slot);
    let _ = store::update(&data, id, &serde_json::json!({ "lastPlayed": config::profiles::now_iso() }));
    if commands::lock(state).launcher_settings().discord_presence {
        let playing = commands::distro(state)
            .and_then(|d| discord::instance_activity(&d.raw["discord"], &inst.mc_version, &inst.loader, &format!("Jogando {}", inst.name)));
        if let Some((client_id, a)) = playing {
            state.discord.set(client_id, a, true);
        }
    }
    Ok(true)
}

/// Os eventos do jogo viram janela, Discord e tela (`watchGame`).
fn sink(app: AppHandle, ev: Channel<PlayEvent>, info: ExitInfo) -> game::Sink {
    let watch = Arc::new(Watch {
        inner: Mutex::new(WatchInner { ev, lines: VecDeque::new(), started: false }),
        profile_id: info.profile_id.clone(),
        started_at_ms: info.started_at_ms,
    });
    // Antes do spawn: se ele falhar, o `reattach_game` não acha o jogo em `games` e ignora este.
    lock(&app.state::<AppState>().play.watches).insert(info.server_id.clone(), watch.clone());
    Arc::new(move |e| {
        let state = app.state::<AppState>();
        let rpc = state.play.game_rpc.load(SeqCst);
        match e {
            game::Event::Log { stderr, line } => watch.send(PlayEvent::Log { stream: if stderr { "stderr" } else { "stdout" }, line }),
            // `launcherOnPlay` lido na hora, como na 5.x; a trava da config solta antes de esconder a janela.
            game::Event::Detected => {
                let on_play = commands::lock(&state).launcher_settings().launcher_on_play;
                match on_play.as_str() {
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
                }
            }
            game::Event::Started => {
                if rpc && lock(&state.play.games).contains_key(&info.server_id) {
                    state.discord.details("Carregando jogo..");
                }
                watch.send(PlayEvent::Started);
            }
            game::Event::Joining if rpc => state.discord.details("Entrando no Oblyvium!"),
            game::Event::Joined if rpc => state.discord.details("Explorando o Reino!"),
            game::Event::Joining | game::Event::Joined => {}
            game::Event::Exit(x) => {
                lock(&state.play.games).remove(&info.server_id);
                // Só o deste jogo: um novo do mesmo alvo pode já ter posto o seu.
                let mut watches = lock(&state.play.watches);
                if watches.get(&info.server_id).is_some_and(|w| Arc::ptr_eq(w, &watch)) {
                    watches.remove(&info.server_id);
                }
                drop(watches);
                *lock(&state.play.last_exit) = Some(LastExit {
                    code: x.code,
                    crash_report: x.crash_report.clone(),
                    game_dir: info.game_dir.clone(),
                    started_at_ms: info.started_at_ms,
                    server_id: info.server_id.clone(),
                    config_key: info.config_key.clone(),
                    instance: info.instance,
                });
                tray::show_launcher(&app);
                // O modpack do jogador também põe status ("Jogando …"): no fim, volta ao "No launcher".
                if state.play.game_rpc.swap(false, SeqCst) || info.instance {
                    launcher_presence(&state, true);
                }
                watch.send(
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
    // Antes da config: nunca segurar as duas travas juntas.
    let playing = !lock(&state.play.games).is_empty();
    let c = commands::lock(state);
    if !c.launcher_settings().discord_presence {
        state.discord.clear();
        return;
    }
    // Com o jogo aberto o status é o da partida ("Jogando …"), não o "No launcher".
    if playing || state.play.game_rpc.load(SeqCst) {
        return;
    }
    let Some(d) = commands::distro(state) else { return };
    let chosen = match c.selected_instance() {
        Some(id) => data_dir_of(&c)
            .ok()
            .and_then(|data| store::get(&data, id))
            .and_then(|i| discord::instance_activity(&d.raw["discord"], &i.mc_version, &i.loader, "No launcher")),
        None => {
            let server = c.selected_server().and_then(|id| d.server(id)).map_or(&Value::Null, |s| &s.raw["discord"]);
            discord::activity(&d.raw["discord"], server, "No launcher")
        }
    };
    match chosen {
        Some((id, a)) => state.discord.set(id, a, reset_timer),
        None => state.discord.clear(),
    }
}

/// O "ocupado" do Jogar, segurado enquanto o conteúdo do perfil muda: o Jogar e o Verificar não começam no meio.
pub(crate) struct Hold<'a>(&'a AppState);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        lock(&self.0.play.preparing).take();
        self.0.play.busy.store(false, SeqCst);
    }
}

/// `Err` com o jogo aberto ou uma abertura em andamento. Diferença da 5.x, que só conferia no começo da importação.
pub(crate) fn hold<'a>(state: &'a AppState, message: &str) -> Result<Hold<'a>, UserErr> {
    if !lock(&state.play.games).is_empty() || state.play.busy.swap(true, SeqCst) {
        return Err(UserErr::new("Jogo aberto", message));
    }
    lock(&state.play.bg_cancel).store(true, SeqCst);
    Ok(Hold(state))
}

/// Abertura em andamento e jogo rodando, para o atualizador recusar a instalação.
pub(crate) fn busy_and_game(state: &AppState) -> (bool, bool) {
    (state.play.busy.load(SeqCst), !lock(&state.play.games).is_empty())
}

pub(crate) const SAME_TARGET: &str = "Esse modpack já está aberto.";
pub(crate) const OTHER_OFFICIAL: &str = "Já tem um modpack do Oblyvium aberto. Feche ele antes de abrir outro.";

/// Se `target` pode abrir com `open` rodando. `Err(None)`: recusa calada (opção desligada, como antes);
/// `Err(Some(texto))`: o jogador vê o motivo. Oficiais entram no mesmo servidor com a mesma conta: um por vez.
fn may_open<'a>(open: impl IntoIterator<Item = &'a str>, target: &str, multiple: bool) -> Result<(), Option<&'static str>> {
    let open: Vec<&str> = open.into_iter().collect();
    if open.is_empty() {
        return Ok(());
    }
    if !multiple {
        return Err(None);
    }
    if open.contains(&target) {
        return Err(Some(SAME_TARGET));
    }
    let official = |id: &str| !store::is_id(id);
    if official(target) && open.iter().any(|id| official(id)) {
        return Err(Some(OTHER_OFFICIAL));
    }
    Ok(())
}

/// Marca ocupado. `Ok(None)` se já há uma abertura, ou um jogo rodando que impede este (a 5.x devolve `false`).
/// `target` `None` (o Verificar): nenhum jogo aberto, porque ele reescreve os arquivos.
fn begin(state: &AppState, target: Option<&str>) -> Result<Option<Arc<AtomicBool>>, UserErr> {
    let multiple = target.is_some() && commands::lock(state).launcher_settings().allow_multiple_games;
    {
        let games = lock(&state.play.games);
        if let Err(why) = may_open(games.keys().map(String::as_str), target.unwrap_or_default(), multiple) {
            return why.map_or(Ok(None), |m| Err(UserErr::new("Jogo aberto", m)));
        }
    }
    if state.play.busy.swap(true, SeqCst) {
        return Ok(None);
    }
    lock(&state.play.bg_cancel).store(true, SeqCst);
    {
        let mut preparing = lock(&state.play.preparing);
        state.play.detached.store(false, SeqCst);
        *preparing = target.map(str::to_string);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *lock(&state.play.cancel) = cancel.clone();
    Ok(Some(cancel))
}

#[tauri::command]
pub async fn play(app: AppHandle, state: State<'_, AppState>, events: Channel<PlayEvent>) -> Result<bool, UserErr> {
    // Modpack com arquivo faltando ou troca de versão no meio não abre.
    // Fora do `if let`: a trava da config viveria até o fim do bloco e o `data_dir` travaria de novo (deadlock).
    let selected = commands::lock(&state).selected_instance().filter(|i| launcher_core::instances::store::is_id(i)).map(str::to_string);
    if let Some(id) = selected {
        let data = data_dir(&state)?;
        if !launcher_core::curseforge::modpack::pending(&data, &id).is_empty() {
            return Err(UserErr::new("Faltam arquivos", "Baixe os arquivos que faltam do modpack antes de jogar."));
        }
        if launcher_core::instances::switch::is_switching(&data, &id) {
            return Err(UserErr::new("Troca não terminou", "A troca de versão do modpack não terminou. Cancele a troca na página do modpack."));
        }
    }
    let target = {
        let c = commands::lock(&state);
        c.selected_instance().or(c.selected_server()).map(str::to_string)
    };
    let Some(cancel) = begin(&state, Some(target.as_deref().unwrap_or_default()))? else { return Ok(false) };
    let _busy = Hold(&state); // solta o ocupado mesmo num panic
    drop(state.play.bg.lock().await);
    let chosen = commands::lock(&state).selected_instance().map(str::to_string);
    let result = match &chosen {
        Some(id) => run_instance(&app, &state, &events, &cancel, id).await,
        None => run(&app, &state, &events, &cancel).await,
    };
    match result {
        Ok(done) => Ok(done),
        // Cancelado pelo Parar: a 5.x não mostra erro.
        _ if cancel.load(SeqCst) => Ok(false),
        Err(e) => {
            let server = chosen.or_else(|| commands::lock(&state).selected_server().map(str::to_string));
            Err(crash::failed(&state, "Falha ao abrir o jogo", server.as_deref().unwrap_or("desconhecido"), &e))
        }
    }
}

/// `verifyOnly`: confere e baixa os arquivos sem abrir o jogo nem mexer no conteúdo.
#[tauri::command]
pub async fn verify_files(app: AppHandle, state: State<'_, AppState>, events: Channel<PlayEvent>) -> Result<bool, UserErr> {
    let Some(cancel) = begin(&state, None)? else { return Ok(false) };
    let _busy = Hold(&state); // solta o ocupado mesmo num panic
    drop(state.play.bg.lock().await);
    let instance = commands::lock(&state).selected_instance().map(str::to_string);
    let result = match (&instance, data_dir(&state)) {
        // O Reparar de um modpack do jogador: refaz os hashes de Mojang, loader e bibliotecas (o Java só é procurado e testado).
        (Some(id), Ok(_)) => install_instance(&app, &state, &events, &cancel, id, true).await.map(|r| r.is_some()),
        (None, Ok(data)) => prepare_files(&app, &state, &events, &cancel, &data, false).await.map(|_| true),
        (_, Err(e)) => Err(e),
    };
    match result {
        Ok(done) => Ok(done),
        _ if cancel.load(SeqCst) => Ok(false),
        Err(e) => {
            let server = {
                let c = commands::lock(&state);
                c.selected_instance().or(c.selected_server()).map(str::to_string)
            };
            Err(crash::failed(&state, "Falha ao verificar os arquivos", server.as_deref().unwrap_or("desconhecido"), &e))
        }
    }
}

#[tauri::command]
pub fn answer_java(state: State<'_, AppState>, accept: bool) {
    let tx = lock(&state.play.java_answer).take();
    if let Some(tx) = tx {
        let _ = tx.send(accept);
    }
}

/// `stop`: cancela a preparação e fecha o jogo.
#[tauri::command]
pub fn stop_game(state: State<'_, AppState>, target: Option<String>) {
    // Com alvo, só a abertura e o jogo dele: os outros jogos seguem abertos. Sem alvo, a abertura em andamento.
    let preparing = lock(&state.play.preparing).clone();
    if target.is_none() || preparing == target {
        lock(&state.play.cancel).store(true, SeqCst);
        lock(&state.play.java_answer).take();
    }
    if let Some(t) = target {
        if let Some(g) = lock(&state.play.games).get(&t) {
            g.stop();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLow {
    free_mb: f64,
    need_mb: f64,
}

/// `memoryWarning` com a memória máxima do perfil, ou a do modpack (`ramMb ?? maxRAM global * 1024`, global 4 GB
/// sem valor). O PowerShell leva até 10 s: fora da thread do app.
#[tauri::command]
pub async fn memory_warning(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Option<MemoryLow>, String> {
    let max = if launcher_core::instances::store::is_id(&server_id) {
        // A 5.x devolve `null` em qualquer erro.
        let Ok(data) = data_dir(&state) else { return Ok(None) };
        let Some(i) = launcher_core::instances::store::get(&data, &server_id) else { return Ok(None) };
        let global = commands::lock(&state).global_max_ram().unwrap_or(4.0);
        i.ram_mb.map_or((global * 1024.0).round(), |r| r as f64)
    } else {
        let key = config_key(&server_id, &profile_id);
        memory::ram_mb(commands::lock(&state).value()["javaConfig"][&key]["maxRAM"].as_str().unwrap_or_default())
    };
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

#[cfg(test)]
mod tests {
    #[test]
    fn reload_before_java_probe_finishes_skips_question() {
        let play = PlayState::default();
        let cancel = AtomicBool::new(false);
        play.detached.store(true, SeqCst);
        assert!(java_question(&play, &cancel).is_none());
        play.detached.store(false, SeqCst);
        assert!(java_question(&play, &cancel).is_some());
    }

    #[test]
    fn a_reloaded_window_gets_the_last_lines_and_whether_the_game_opened() {
        let sent = Arc::new(Mutex::new(0usize));
        let count = sent.clone();
        let ev = Channel::new(move |_| {
            *lock(&count) += 1;
            Ok(())
        });
        let w = Watch { inner: Mutex::new(WatchInner { ev, lines: VecDeque::new(), started: false }), profile_id: None, started_at_ms: 0 };
        for i in 0..=KEPT_LINES {
            w.send(PlayEvent::Log { stream: "stdout", line: i.to_string() });
        }
        w.send(PlayEvent::Started);
        let inner = lock(&w.inner);
        assert_eq!(inner.lines.len(), KEPT_LINES, "guarda só as últimas");
        assert_eq!(inner.lines.front().map(|l| l.line.as_str()), Some("1"));
        assert!(inner.started);
        assert_eq!(*lock(&sent), KEPT_LINES + 2, "a tela recebe tudo na hora");
    }

    #[test]
    fn a_second_game_needs_the_option_and_another_target() {
        let none: [&str; 0] = [];
        let official = ["oblyviumvulkan"];
        let modpack = ["inst-0a1b2c3d"];
        assert_eq!(super::may_open(none, "oblyviumleve", false), Ok(()));
        // Desligada: nenhum segundo jogo (a tela não mostra erro, como antes).
        assert_eq!(super::may_open(official, modpack[0], false), Err(None));
        // Ligada: outro modpack sim; o mesmo alvo e um segundo oficial não.
        assert_eq!(super::may_open(official, modpack[0], true), Ok(()));
        assert_eq!(super::may_open(modpack, "oblyviumleve", true), Ok(()));
        assert_eq!(super::may_open(modpack, modpack[0], true), Err(Some(super::SAME_TARGET)));
        assert_eq!(super::may_open(official, "oblyviumvulkan", true), Err(Some(super::SAME_TARGET)));
        assert_eq!(super::may_open(official, "oblyviumleve", true), Err(Some(super::OTHER_OFFICIAL)));
    }

    use super::*;

    #[test]
    fn official_play_time_counts_only_a_game_that_started() {
        let exit = |started| game::Event::Exit(game::Exit { code: Some(0), started, stopped_by_player: false, crash_report: None });
        let long_ago = SystemTime::now() - std::time::Duration::from_secs(60);
        assert!(official_play_time_ms(&exit(true), long_ago).is_some_and(|ms| ms >= 60_000.0));
        assert_eq!(official_play_time_ms(&exit(false), long_ago), None);
        assert_eq!(official_play_time_ms(&game::Event::Started, long_ago), None);
    }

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
    fn progress_carries_bytes_and_speed_to_the_screen() {
        let p = Progress { done: 1024, total: 4096, speed: 512, file: "a.jar".into(), files: 0 };
        assert_eq!(
            serde_json::to_value(progress_event("download", &p)).unwrap(),
            serde_json::json!({"kind": "progress", "phase": "download", "percent": 25.0, "files": 0, "done": 1024, "total": 4096, "speed": 512})
        );
    }

    #[test]
    fn instance_launch_inputs_follow_the_5x() {
        let tmp = tempfile::tempdir().unwrap();
        let new = store::NewInstance { name: "A", mc_version: "1.20.1", loader: "vanilla", loader_version: None, source: None };
        let mut i = store::create(tmp.path(), new).unwrap();
        assert_eq!((i.ram_mb, i.width), (None, None));
        i.height = Some(600);
        assert_eq!(instance_sizes(&i, Some(3.0), 1280, 720), (3072, 1280, 600));
        assert_eq!(instance_sizes(&i, None, 1280, 720).0, 4096, "sem maxRAM global vale 4 GB");
        assert_eq!(instance_sizes(&i, Some(2.5), 1, 1).0, 2560);
        i.ram_mb = Some(2048);
        assert_eq!(instance_sizes(&i, Some(3.0), 1280, 720).0, 2048);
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
