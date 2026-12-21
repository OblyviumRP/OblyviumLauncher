//! Preparar um servidor: o `prepareFiles` da 5.x (arquivos da Mojang, pack da distribuição com as configurações
//! do jogador protegidas, mods do perfil na troca de versão) e, no Jogar, o conteúdo assinado (rede e loja),
//! nessa ordem.

use crate::content;
use crate::curseforge::CurseForge;
use crate::modrinth::{self, Modrinth};
use crate::profile_content::describe::{self, BlockedItem};
use crate::distro::{files, settings, Server};
use crate::download::cache::VerifyCache;
use crate::download::engine::{self, DlError};
use crate::download::{verify, Asset, Events};
use crate::{instance, mojang};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

/// Os clientes que conferem a lista de bloqueio da staff. A casca guarda um de cada por processo.
pub struct Sources<'a> {
    pub modrinth: &'a Modrinth,
    pub curseforge: &'a CurseForge,
}

pub struct Job<'a> {
    pub client: &'a reqwest::Client,
    /// Pasta de dados (`settings.launcher.dataDirectory`).
    pub data: &'a Path,
    pub server: &'a Server,
    pub profile: &'a str,
    pub mojang: &'a mojang::Endpoints,
    /// `Some` no Jogar; `None` no "Verificar arquivos", que na 5.x não mexe no conteúdo.
    pub content: Option<content::Remote<'a>>,
    /// `Some` no Jogar e no Verificar de servidor (a 5.x confere nos dois); `None` desliga o passo.
    pub sources: Option<Sources<'a>>,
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
    /// Arquivos proibidos pela staff que este preparo desligou.
    pub blocked: Vec<BlockedItem>,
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

/// Atualizar em segundo plano: baixa o que falta da Mojang e da pasta comum do pack, `opts` arquivos por vez,
/// e grava no mesmo cache de verificação que o Jogar usa. Não mexe na pasta do jogo (mods do perfil, conteúdo).
pub async fn prefetch(job: &Job<'_>, opts: &engine::Options, progress: &(dyn Fn(engine::Progress) + Sync)) -> Result<usize, String> {
    let targets = shared_files(job).await?;
    let cache = Mutex::new(VerifyCache::load(job.cache));
    let bad = blocking(|| verify::invalid_until(&targets, verify::Mode::Quick, &cache, &|_, _| {}, job.cancel));
    let result = if bad.is_empty() || job.cancel.load(Relaxed) {
        Ok(0)
    } else {
        engine::download_all(job.client, &bad, opts, job.cancel, progress).await.map_err(|e| e.to_string()).map(|_| {
            verify::remember(&cache, &bad);
            bad.len()
        })
    };
    if let Err(e) = cache.into_inner().unwrap_or_else(PoisonError::into_inner).save(job.cache) {
        eprintln!("[prepare] não gravou o cache de verificação: {e}");
    }
    result
}

/// Bytes que o `prefetch` baixaria agora (sem baixar nem gravar o cache): o "Falta baixar" do Início.
/// Não conta os mods do perfil, que só o Jogar confere.
pub async fn missing_bytes(job: &Job<'_>) -> Result<u64, String> {
    let targets = shared_files(job).await?;
    let cache = Mutex::new(VerifyCache::load(job.cache));
    let bad = blocking(|| verify::invalid_until(&targets, verify::Mode::Quick, &cache, &|_, _| {}, job.cancel));
    Ok(bytes_of(&bad))
}

/// Arquivo sem tamanho conhecido conta 1 byte: assim o "Falta baixar" não some com arquivo faltando.
fn bytes_of(assets: &[Asset]) -> u64 {
    assets.iter().map(|a| a.size.unwrap_or(0).max(1)).sum()
}

/// Os arquivos da Mojang e da pasta comum do pack: os que o segundo plano pode baixar sem tocar na pasta do jogo.
async fn shared_files(job: &Job<'_>) -> Result<Vec<Asset>, String> {
    let common = job.data.join("common");
    let game_dir = instance::game_dir(job.data, job.profile, job.server.id())
        .ok_or_else(|| format!("Pasta inválida para o servidor {} no perfil {}.", job.server.id(), job.profile))?;
    let mut targets = mojang::assets(job.client, job.mojang, &common, job.server.mc_version(), mojang::os(), mojang::node_arch()).await?;
    targets.extend(only_under(files::pack(job.server, &common, &game_dir).assets, &common));
    Ok(targets)
}

/// Só os arquivos dentro de `dir` (a pasta comum): o resto é da pasta do jogo.
fn only_under(assets: Vec<Asset>, dir: &Path) -> Vec<Asset> {
    assets.into_iter().filter(|a| a.path.starts_with(dir)).collect()
}

/// O hash de milhares de arquivos (o Verificar refaz todos) não pode parar uma thread do runtime do Tauri.
pub(crate) fn blocking<T>(f: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(f),
        _ => f(),
    }
}

async fn run_steps(
    job: &Job<'_>,
    ev: &Events<'_>,
    cache: &Mutex<VerifyCache>,
    mojang_files: &[Asset],
    pack: &files::Pack,
    game_dir: &Path,
) -> Result<Report, String> {
    // Progresso da conferência numa conta só (Mojang e pack), um aviso por ponto percentual.
    let total = mojang_files.len() + pack.assets.len();
    let shown = AtomicU64::new(0);
    let tick = |offset: usize| {
        let shown = &shown;
        move |done: usize, _: usize| {
            let d = (offset + done) as u64;
            let pct = d * 100 / total.max(1) as u64;
            if shown.fetch_max(pct + 1, Relaxed) < pct + 1 {
                (ev.progress)(engine::Progress { done: d, total: total as u64, speed: 0, file: String::new(), files: 0 });
            }
        }
    };
    let bad = blocking(|| {
        let mut bad = verify::invalid_until(mojang_files, job.mode, cache, &tick(0), job.cancel);
        let pack_bad = verify::invalid_until(&pack.assets, job.mode, cache, &tick(mojang_files.len()), job.cancel);
        bad.extend(settings::keep_player_settings(pack_bad, &pack.settings));
        bad
    });
    if job.cancel.load(Relaxed) {
        return Err(DlError::Cancelled.to_string());
    }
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
    if let Some(s) = &job.sources {
        report.blocked = describe::disable_blocked(s.modrinth, s.curseforge, game_dir, &modrinth::blocklist(job.server)).await;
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
    use std::path::PathBuf;

    #[test]
    fn background_keeps_only_files_in_the_common_folder() {
        let asset = |p: &str| Asset { url: String::new(), path: PathBuf::from(p), size: None, hash: None };
        let kept = only_under(vec![asset("/d/common/libraries/a.jar"), asset("/d/instances/rp/mods/b.jar"), asset("/d/commonx/c.jar")], Path::new("/d/common"));
        assert_eq!(kept.iter().map(|a| a.path.clone()).collect::<Vec<_>>(), [PathBuf::from("/d/common/libraries/a.jar")]);
    }

    #[test]
    fn a_missing_file_without_a_size_still_counts() {
        let asset = |size| Asset { url: String::new(), path: PathBuf::new(), size, hash: None };
        assert_eq!(bytes_of(&[asset(None), asset(Some(0))]), 2, "o Início não pode dizer pronto faltando arquivo");
        assert_eq!(bytes_of(&[asset(Some(10)), asset(None)]), 11);
        assert_eq!(bytes_of(&[]), 0);
    }

    fn _prefetch_is_send(job: &Job<'_>) {
        _assert_send(prefetch(job, &engine::Options::default(), &|_| {}));
        _assert_send(missing_bytes(job));
    }

    // O Jogar roda dentro de um comando async do Tauri: o futuro precisa ser Send.
    fn _assert_send<T: Send>(_: T) {}
    fn _run_is_send(job: &Job<'_>, ev: &Events<'_>) {
        _assert_send(run(job, ev));
    }
}
