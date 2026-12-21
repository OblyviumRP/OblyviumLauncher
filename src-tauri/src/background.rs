//! Atualizar em segundo plano: a cada 30 minutos, com o launcher aberto e nada rodando, baixa a versão nova
//! dos servidores oficiais (Mojang e pasta comum do pack) para o Jogar só conferir.

use crate::commands::{self, AppState};
use crate::play;
use launcher_core::distro::Distribution;
use crate::commands::UserErr;
use launcher_core::download::{self, engine, verify};
use launcher_core::{mojang, prepare};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

const EVERY: Duration = Duration::from_secs(30 * 60);

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // O que o launcher já tinha no começo de cada ciclo; só baixa o servidor que mudou desde então.
        let mut seen: Option<HashMap<String, Value>> = None;
        loop {
            tokio::time::sleep(EVERY).await;
            let state = app.state::<AppState>();
            if let Some(next) = tick(&app, &state, seen.as_ref()).await {
                seen = Some(next);
            }
        }
    });
}

fn servers_of(d: &Distribution) -> HashMap<String, Value> {
    d.servers.iter().filter(|s| s.listed()).map(|s| (s.id().to_string(), s.raw.clone())).collect()
}

/// Servidores novos ou com o JSON diferente do visto antes; sem nada visto ainda, nenhum.
fn changed(before: Option<&HashMap<String, Value>>, now: &HashMap<String, Value>) -> Vec<String> {
    let Some(before) = before else { return Vec::new() };
    let mut ids: Vec<String> = now.iter().filter(|(id, raw)| before.get(*id) != Some(raw)).map(|(id, _)| id.clone()).collect();
    ids.sort();
    ids
}

/// `None` quando o ciclo não rodou (desligado, jogo aberto, outra tarefa): o que foi visto continua valendo.
async fn tick(app: &AppHandle, state: &AppState, seen: Option<&HashMap<String, Value>>) -> Option<HashMap<String, Value>> {
    let (_running, cancel) = claim(state)?;
    let before = seen.cloned().or_else(|| commands::distro(state).as_deref().map(servers_of));
    let (d, _) = commands::refresh_distribution(state).await.ok()?;
    let now = servers_of(&d);
    let data = play::data_dir(state).ok()?;
    let client = download::client(&app.package_info().version.to_string()).ok()?;
    let endpoints = mojang::Endpoints::default();
    let cache = data.join("verify-cache.json");
    for id in changed(before.as_ref(), &now) {
        if cancel.load(SeqCst) {
            // Parou no meio: o ciclo seguinte tenta de novo a partir do que já tinha.
            return before;
        }
        let Some(server) = d.server(&id) else { continue };
        let profile = commands::lock(state).profiles(&id).selected;
        let job = prepare::Job { client: &client, data: &data, server, profile: &profile, mojang: &endpoints, content: None, sources: None, mode: verify::Mode::Quick, cache: &cache, cancel: &cancel };
        let low = engine::Options { concurrency: 3, ..engine::Options::default() };
        match prepare::prefetch(&job, &low, &|_| {}).await {
            Ok(n) => eprintln!("[segundo plano] {id}: {n} arquivos baixados"),
            Err(e) => {
                eprintln!("[segundo plano] {id}: {e}");
                return before;
            }
        }
    }
    // Cancelado no último servidor: o `prefetch` volta `Ok(0)`, mas ele ainda não está completo.
    if cancel.load(SeqCst) {
        return before;
    }
    Some(now)
}

/// Pega a vez do segundo plano: `None` com a opção desligada, outra tarefa ou jogo aberto.
fn claim(state: &AppState) -> Option<(tokio::sync::MutexGuard<'_, ()>, Arc<AtomicBool>)> {
    if !commands::lock(state).launcher_settings().background_updates {
        return None;
    }
    let running = state.play.bg.try_lock().ok()?;
    let cancel = Arc::new(AtomicBool::new(false));
    *play::lock(&state.play.bg_cancel) = cancel.clone();
    // Só depois de guardar o flag: o `begin` marca ocupado antes de cancelar, então um Jogar no meio não se perde.
    let (busy, game) = play::busy_and_game(state);
    (!busy && !game).then_some((running, cancel))
}

/// Logo depois das boas-vindas: baixa o servidor escolhido com a tela mostrando, para o primeiro Jogar só conferir.
/// `false` quando não rodou (opção desligada, outra tarefa) ou o Jogar cancelou para assumir.
#[tauri::command]
pub async fn prefetch_now(app: AppHandle, state: State<'_, AppState>, server_id: String, events: Channel<play::PlayEvent>) -> Result<bool, UserErr> {
    let Some((_running, cancel)) = claim(&state) else { return Ok(false) };
    let fail = |e: String| UserErr::new("Erro Durante o Download de Arquivos", e);
    let d = match commands::distro(&state) {
        Some(d) => d,
        None => commands::refresh_distribution(&state).await.map_err(|e| fail(e.to_string()))?.0,
    };
    let Some(server) = d.server(&server_id) else { return Ok(false) };
    let data = play::data_dir(&state)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| fail(e.to_string()))?;
    let profile = commands::lock(&state).profiles(&server_id).selected;
    let (endpoints, cache) = (mojang::Endpoints::default(), data.join("verify-cache.json"));
    let job = prepare::Job { client: &client, data: &data, server, profile: &profile, mojang: &endpoints, content: None, sources: None, mode: verify::Mode::Quick, cache: &cache, cancel: &cancel };
    let progress = |p: engine::Progress| {
        let _ = events.send(play::progress_event("download", &p));
    };
    let r = prepare::prefetch(&job, &engine::Options::default(), &progress).await;
    prefetch_outcome(r, cancel.load(SeqCst)).map_err(fail)
}

/// `false` quando o Jogar cancelou (o download pode ter sido cortado no meio, o que volta como erro): a tela mostra "Continua no Jogar".
fn prefetch_outcome(r: Result<usize, String>, cancelled: bool) -> Result<bool, String> {
    if cancelled {
        return Ok(false);
    }
    r.map(|_| true)
}

/// O "Falta baixar" do Início: bytes da Mojang e da pasta comum que ainda não estão no disco. Não baixa nada.
#[tauri::command]
pub async fn missing_download(app: AppHandle, state: State<'_, AppState>, server_id: String) -> Result<u64, UserErr> {
    let fail = |e: String| UserErr::new("Erro Durante a Verificação de Arquivos", e);
    let Some(d) = commands::distro(&state) else { return Ok(0) };
    let Some(server) = d.server(&server_id) else { return Ok(0) };
    let data = play::data_dir(&state)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| fail(e.to_string()))?;
    let profile = commands::lock(&state).profiles(&server_id).selected;
    let (endpoints, cache, cancel) = (mojang::Endpoints::default(), data.join("verify-cache.json"), AtomicBool::new(false));
    let job = prepare::Job { client: &client, data: &data, server, profile: &profile, mojang: &endpoints, content: None, sources: None, mode: verify::Mode::Quick, cache: &cache, cancel: &cancel };
    prepare::missing_bytes(&job).await.map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_new_or_changed_servers_are_downloaded() {
        let map = |v: Value| serde_json::from_value::<HashMap<String, Value>>(v).unwrap();
        let before = map(json!({ "rp": { "version": "1" }, "lobby": { "version": "1" } }));
        let now = map(json!({ "rp": { "version": "2" }, "lobby": { "version": "1" }, "novo": { "version": "1" } }));
        assert_eq!(changed(Some(&before), &now), ["novo", "rp"]);
        assert!(changed(None, &now).is_empty(), "sem nada visto, não baixa tudo de uma vez");
        assert!(changed(Some(&now), &now).is_empty());
    }

    #[test]
    fn a_download_cut_by_play_is_not_an_error() {
        assert_eq!(prefetch_outcome(Err("Download cancelado.".into()), true), Ok(false));
        assert_eq!(prefetch_outcome(Err("sem rede".into()), false), Err("sem rede".to_string()));
        assert_eq!(prefetch_outcome(Ok(3), false), Ok(true));
        assert_eq!(prefetch_outcome(Ok(0), true), Ok(false));
    }
}
