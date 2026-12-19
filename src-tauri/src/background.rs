//! Atualizar em segundo plano: a cada 30 minutos, com o launcher aberto e nada rodando, baixa a versão nova
//! dos servidores oficiais (Mojang e pasta comum do pack) para o Jogar só conferir.

use crate::commands::{self, AppState};
use crate::play;
use launcher_core::distro::Distribution;
use launcher_core::download::{self, verify};
use launcher_core::{mojang, prepare};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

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
    if !commands::lock(state).launcher_settings().background_updates {
        return None;
    }
    let Ok(_running) = state.play.bg.try_lock() else { return None };
    let cancel = Arc::new(AtomicBool::new(false));
    *play::lock(&state.play.bg_cancel) = cancel.clone();
    // Só depois de guardar o flag: o `begin` marca ocupado antes de cancelar, então um Jogar no meio não se perde.
    let (busy, game) = play::busy_and_game(state);
    if busy || game {
        return None;
    }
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
        let job = prepare::Job {
            client: &client,
            data: &data,
            server,
            profile: &profile,
            mojang: &endpoints,
            content: None,
            sources: None,
            mode: verify::Mode::Quick,
            cache: &cache,
            cancel: &cancel,
        };
        match prepare::prefetch(&job).await {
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
}
