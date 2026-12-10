//! Preparar um servidor: o `prepareFiles` da 5.x (arquivos da Mojang, pack da distribuição com as configurações
//! do jogador protegidas, mods do perfil na troca de versão) e, no Jogar, o conteúdo assinado (rede e loja),
//! nessa ordem.

use crate::content;
use crate::distro::{files, settings, Server};
use crate::download::cache::VerifyCache;
use crate::download::{engine, verify, Events};
use crate::{instance, mojang};
use std::path::Path;
use std::sync::atomic::AtomicBool;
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
    // shortcut: a verificação bloqueia a thread do runtime (~0,1 s com cache numa SSD); trocar por
    // spawn_blocking quando o comando do Tauri chamar isto.
    let mut bad = verify::invalid(&mojang_files, job.mode, &cache, &|_, _| {});
    bad.extend(settings::keep_player_settings(verify::invalid(&pack.assets, job.mode, &cache, &|_, _| {}), &pack.settings));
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
        verify::remember(&cache, &bad);
    }

    match instance::disable_mods_on_version_change(&game_dir, job.server.mc_version()) {
        Ok(d) => report.mods_disabled = d,
        Err(e) => eprintln!("[prepare] não deu para conferir os mods do perfil contra a versão do Minecraft: {e}"),
    }
    if let Some(remote) = &job.content {
        report.network = Some(content::sync_network(remote, &game_dir, &cache, ev).await?);
        report.store = Some(content::sync_store(remote, &game_dir, &cache, ev).await?);
    }
    if let Err(e) = cache.into_inner().unwrap_or_else(PoisonError::into_inner).save(job.cache) {
        eprintln!("[prepare] não gravou o cache de verificação: {e}");
    }
    Ok(report)
}
