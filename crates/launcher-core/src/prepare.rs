//! Preparar um servidor: o `prepareFiles` da 5.x (arquivos da Mojang, pack da distribuição com as configurações
//! do jogador protegidas, mods do perfil na troca de versão) e, no Jogar, o conteúdo assinado (rede e loja),
//! nessa ordem.

use crate::content;
use crate::distro::{files, settings, Server};
use crate::download::cache::VerifyCache;
use crate::download::engine::{self, DlError};
use crate::download::{verify, Asset, Events};
use crate::{instance, mojang};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

pub struct Job<'a> {
    pub client: &'a reqwest::Client,
    /// Pasta de dados (`settings.launcher.dataDirectory`).
    pub data: &'a Path,
    pub server: &'a Server,
    pub profile: &'a str,
    pub mojang: &'a mojang::Endpoints,
    /// `Some` no Jogar; `None` no "Verificar arquivos", que na 5.x não mexe no conteúdo.
    pub content: Option<content::Remote<'a>>,
    pub mode: verify::Mode,
    /// Arquivo do cache de verificação.
    pub cache: &'a Path,
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Arquivos conferidos (Mojang + pack).
    pub checked: usize,
    pub pack_files: usize,
    pub downloaded: usize,
    /// Soma dos tamanhos conhecidos dos baixados (Mojang + pack).
    pub bytes: u64,
    pub mods_disabled: Vec<String>,
    /// `None` quando o conteúdo não roda (Verificar arquivos); `Some(false)` quando a lista não veio.
    pub network: Option<bool>,
    pub store: Option<bool>,
}

pub async fn run(job: &Job<'_>, ev: &Events<'_>) -> Result<Report, String> {
    let common = job.data.join("common");
    let game_dir = instance::game_dir(job.data, job.profile, job.server.id())
        .ok_or_else(|| format!("Pasta inválida para o servidor {} no perfil {}.", job.server.id(), job.profile))?;
    (ev.status)("Carregando informações do servidor..");
    let mojang_files = mojang::assets(job.client, job.mojang, &common, job.server.mc_version(), mojang::os(), mojang::node_arch()).await?;
    let pack = files::pack(job.server, &common, &game_dir);

    (ev.status)("Validando integridade dos arquivos..");
    let cache = Mutex::new(VerifyCache::load(job.cache));
    let result = run_steps(job, ev, &cache, &mojang_files, &pack, &game_dir).await;
    // Salva o cache seja qual for o resultado: o que já foi conferido não se perde numa falha ou num cancelamento.
    if let Err(e) = cache.into_inner().unwrap_or_else(PoisonError::into_inner).save(job.cache) {
        eprintln!("[prepare] não gravou o cache de verificação: {e}");
    }
    result
}

async fn run_steps(
    job: &Job<'_>,
    ev: &Events<'_>,
    cache: &Mutex<VerifyCache>,
    mojang_files: &[Asset],
    pack: &files::Pack,
    game_dir: &Path,
) -> Result<Report, String> {
    // shortcut: a verificação bloqueia a thread do runtime (~0,1 s com cache numa SSD); trocar por
    // spawn_blocking quando o comando do Tauri chamar isto.
    let mut bad = verify::invalid(mojang_files, job.mode, cache, &|_, _| {});
    bad.extend(settings::keep_player_settings(verify::invalid(&pack.assets, job.mode, cache, &|_, _| {}), &pack.settings));
    let mut report = Report {
        checked: mojang_files.len() + pack.assets.len(),
        pack_files: pack.assets.len(),
        downloaded: bad.len(),
        bytes: bad.iter().filter_map(|a| a.size).sum(),
        ..Report::default()
    };
    if !bad.is_empty() {
        (ev.status)("Baixando arquivos..");
        engine::download_all(job.client, &bad, &engine::Options::default(), job.cancel, ev.progress)
            .await
            .map_err(|e| e.to_string())?;
        verify::remember(cache, &bad);
    }

    // Como na 5.x, o cancelamento é conferido antes de mexer nos mods do perfil.
    if job.cancel.load(Relaxed) {
        return Err(DlError::Cancelled.to_string());
    }
    match instance::disable_mods_on_version_change(game_dir, job.server.mc_version()) {
        Ok(d) => report.mods_disabled = d,
        Err(e) => eprintln!("[prepare] não deu para conferir os mods do perfil contra a versão do Minecraft: {e}"),
    }
    if let Some(remote) = &job.content {
        if job.cancel.load(Relaxed) {
            return Err(DlError::Cancelled.to_string());
        }
        report.network = Some(content::sync_network(remote, game_dir, cache, ev).await?);
        report.store = Some(content::sync_store(remote, game_dir, cache, ev).await?);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    // O Jogar roda dentro de um comando async do Tauri: o futuro precisa ser Send.
    fn _assert_send<T: Send>(_: T) {}
    fn _run_is_send(job: &Job<'_>, ev: &Events<'_>) {
        _assert_send(run(job, ev));
    }
}
