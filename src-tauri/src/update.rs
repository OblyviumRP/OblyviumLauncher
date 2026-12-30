//! Atualização do launcher (initAutoUpdater/autoUpdateAction do index.js e checkForUpdateNow do electron.ts da 5.x).
use crate::commands::{self, AppState, UserErr};
use crate::play::lock;
use launcher_core::update as core;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// O que a tela recebe no evento `update`.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Event {
    Checking,
    Available { version: String },
    Progress { percent: u8 },
    Ready { version: String, restored: bool },
    None,
    Error { message: String },
}

impl Event {
    fn error() -> Self {
        Event::Error { message: "Não foi possível verificar atualizações.".into() }
    }
}

#[derive(Default)]
pub struct UpdateState {
    /// A atualização achada, até o download.
    found: Mutex<Option<Update>>,
    /// Os bytes baixados com a atualização de onde vieram, até a instalação.
    ready: Mutex<Option<(Update, Vec<u8>)>>,
    downloading: AtomicBool,
}

impl UpdateState {
    /// `false` se já há um download em curso.
    fn start_download(&self) -> bool {
        !self.downloading.swap(true, SeqCst)
    }

    /// Buscar no meio do download, ou com a atualização já baixada, trocaria a atualização sob os bytes.
    fn should_check(&self) -> bool {
        !self.downloading.load(SeqCst) && lock(&self.ready).is_none()
    }

    fn finish_download(&self) {
        self.downloading.store(false, SeqCst);
    }
}

/// A 5.x recusa instalar com abertura em andamento ou jogo rodando.
fn can_install(busy: bool, game: bool) -> Result<(), UserErr> {
    if busy || game {
        return Err(UserErr::new("Jogo aberto", "Feche o jogo antes de instalar a atualização."));
    }
    Ok(())
}

/// O `isDev` da 5.x: em build de debug só procura com o feed de teste.
fn disabled() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OBLYVIUM_UPDATE_FEED").is_none()
}

fn send(app: &AppHandle, e: Event) {
    let _ = app.emit("update", e);
}

fn fail(app: &AppHandle, what: impl std::fmt::Display) -> Event {
    core::log(&app.state::<AppState>().launcher_dir, "ERRO", &format!("Falha no atualizador: {what}"));
    Event::error()
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let url = {
        let app_state = app.state::<AppState>();
        let c = commands::lock(&app_state);
        let feed = std::env::var("OBLYVIUM_UPDATE_FEED").ok();
        core::feed_url(&app.package_info().version.to_string(), c.launcher_settings().allow_prerelease, feed.as_deref())
    };
    let url = url.parse().map_err(|e| format!("{e}"))?;
    let updater = app.updater_builder().endpoints(vec![url]).map_err(|e| e.to_string())?.timeout(CHECK_TIMEOUT).build().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

/// Procura e emite `checking` e depois `available`, `none` ou `error`. Com a atualização já baixada, não refaz nada.
async fn check(app: &AppHandle) -> Event {
    let state = app.state::<UpdateState>();
    if let Some(version) = lock(&state.ready).as_ref().map(|(u, _)| u.version.clone()) {
        let event = Event::Ready { version, restored: true };
        send(app, event.clone());
        return event;
    }
    if !state.should_check() {
        return Event::None;
    }
    send(app, Event::Checking);
    let event = match find(app).await {
        Ok(Some(u)) => {
            let version = u.version.clone();
            core::log(&app.state::<AppState>().launcher_dir, "INFO", &format!("Atualização {version} disponível"));
            *lock(&state.found) = Some(u);
            Event::Available { version }
        }
        Ok(None) => Event::None,
        Err(e) => fail(app, e),
    };
    send(app, event.clone());
    event
}

pub fn spawn_check(app: &AppHandle) {
    if disabled() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        check(&app).await;
    });
}

/// A busca começa pela tela (`check_update`), depois que ela registrou o ouvinte do evento.
pub fn log_opened(app: &AppHandle) {
    let dir = &app.state::<AppState>().launcher_dir;
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    core::log(dir, "INFO", &format!("Launcher {} aberto em {exe}", app.package_info().version));
}

#[tauri::command]
pub fn check_update(app: AppHandle) {
    spawn_check(&app);
}

#[tauri::command]
pub async fn check_update_now(app: AppHandle) -> String {
    if disabled() {
        return "none".into();
    }
    match check(&app).await {
        Event::Available { .. } | Event::Ready { .. } => "update",
        Event::Error { .. } => "error",
        _ => "none",
    }
    .into()
}

#[tauri::command]
pub async fn download_update(app: AppHandle, state: tauri::State<'_, UpdateState>) -> Result<(), ()> {
    let Some(update) = lock(&state.found).clone() else { return Ok(()) };
    if !state.start_download() {
        return Ok(());
    }
    let (mut done, mut last) = (0u64, 0u8);
    let result = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let percent = core::percent(done, total);
                if percent != last {
                    last = percent;
                    send(&app, Event::Progress { percent });
                }
            },
            || {},
        )
        .await;
    state.finish_download();
    match result {
        Ok(bytes) => {
            core::log(&app.state::<AppState>().launcher_dir, "INFO", &format!("Atualização {} baixada", update.version));
            let version = update.version.clone();
            *lock(&state.ready) = Some((update, bytes));
            send(&app, Event::Ready { version, restored: false });
        }
        Err(e) => {
            let event = fail(&app, e);
            send(&app, event);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn install_update(app: AppHandle, state: tauri::State<'_, UpdateState>) -> Result<(), UserErr> {
    let app_state = app.state::<AppState>();
    let (busy, game) = crate::play::busy_and_game(&app_state);
    can_install(busy, game)?;
    let ready = lock(&state.ready);
    let Some((update, bytes)) = ready.as_ref() else { return Ok(()) };
    let dir = &app_state.launcher_dir;
    core::log(dir, "INFO", "Jogador clicou em atualizar; fechando para instalar");
    let marker = core::Pending { from: update.current_version.clone(), to: update.version.clone(), at_ms: commands::now_ms() };
    if let Err(e) = core::write_pending(dir, &marker) {
        core::log(dir, "ERRO", &format!("Não foi possível gravar a marca de atualização: {e}"));
    }
    // No Windows o instalador abre e o processo sai aqui dentro.
    update.install(bytes).map_err(|e| {
        core::log(dir, "ERRO", &format!("Falha no atualizador: {e}"));
        UserErr::new("Falha na atualização do launcher", e.to_string())
    })?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_have_the_ui_shape() {
        assert_eq!(serde_json::to_value(Event::Available { version: "6.0.1".into() }).unwrap(), json!({"kind": "available", "version": "6.0.1"}));
        assert_eq!(serde_json::to_value(Event::Progress { percent: 42 }).unwrap(), json!({"kind": "progress", "percent": 42}));
        assert_eq!(serde_json::to_value(Event::Ready { version: "6".into(), restored: true }).unwrap(), json!({"kind":"ready","version":"6","restored":true}));
        assert_eq!(serde_json::to_value(Event::None).unwrap(), json!({"kind": "none"}));
        assert_eq!(serde_json::to_value(Event::error()).unwrap(), json!({"kind": "error", "message": "Não foi possível verificar atualizações."}));
    }

    #[test]
    fn install_refused_while_playing() {
        for (busy, game) in [(true, false), (false, true)] {
            let e = serde_json::to_value(can_install(busy, game).unwrap_err()).unwrap();
            assert_eq!(e["title"], "Jogo aberto");
            assert_eq!(e["message"], "Feche o jogo antes de instalar a atualização.");
        }
        assert!(can_install(false, false).is_ok());
    }

    #[test]
    fn check_is_skipped_while_downloading_or_ready() {
        let s = UpdateState::default();
        assert!(s.should_check());
        assert!(s.start_download());
        assert!(!s.should_check());
        s.finish_download();
        assert!(s.should_check());
    }

    #[test]
    fn second_download_is_ignored() {
        let s = UpdateState::default();
        assert!(s.start_download());
        assert!(!s.start_download());
        s.finish_download();
        assert!(s.start_download());
    }
}
