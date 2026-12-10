//! Fila de downloads: limite fixo de simultâneos (15, como o helios), `.part` + rename, hash conferido enquanto o
//! arquivo chega, retomada por `Range` e as tentativas do helios (10, com 1 s entre elas, só em falha de conexão).

use super::hash::{same, Algo, Hasher};
use super::Asset;
use futures_util::{stream, TryStreamExt};
use reqwest::header::RANGE;
use reqwest::StatusCode;
use serde::Serialize;
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub struct Options {
    pub concurrency: usize,
    pub retries: u32,
    pub retry_delay: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options { concurrency: 15, retries: 10, retry_delay: Duration::from_secs(1) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// Bytes por segundo, medidos entre dois avisos.
    pub speed: u64,
    pub file: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DlError {
    Cancelled,
    Http { url: String, status: u16 },
    Network { url: String, message: String },
    Hash { path: PathBuf },
    Io { path: PathBuf, message: String },
}

impl fmt::Display for DlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DlError::Cancelled => write!(f, "Download cancelado."),
            DlError::Http { url, status } => write!(f, "O servidor respondeu {status} para {url}."),
            DlError::Network { url, message } => write!(f, "Falha de conexão ao baixar {url}: {message}"),
            DlError::Hash { path } => write!(f, "O arquivo baixado não confere: {}.", path.display()),
            DlError::Io { path, message } => write!(f, "Não foi possível gravar {}: {message}", path.display()),
        }
    }
}

const EMIT_EVERY: Duration = Duration::from_millis(200);

struct Meter {
    done: u64,
    total: u64,
    speed: u64,
    last_at: Instant,
    last_done: u64,
}

impl Meter {
    fn add(&mut self, n: u64, file: &str, progress: &(dyn Fn(Progress) + Sync)) {
        self.done += n;
        let dt = self.last_at.elapsed();
        if dt >= EMIT_EVERY {
            self.speed = (self.done.saturating_sub(self.last_done) as f64 / dt.as_secs_f64()) as u64;
            self.last_at = Instant::now();
            self.last_done = self.done;
            progress(Progress { done: self.done, total: self.total, speed: self.speed, file: file.to_string() });
        }
    }

    /// Bytes que vão ser baixados de novo (o arquivo recomeçou do zero).
    fn sub(&mut self, n: u64) {
        self.done = self.done.saturating_sub(n);
        self.last_done = self.last_done.min(self.done);
    }
}

pub fn part_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

enum Attempt {
    Retry(String),
    Fail(DlError),
}

struct Ctx<'a> {
    client: &'a reqwest::Client,
    cancel: &'a AtomicBool,
    meter: &'a Mutex<Meter>,
    progress: &'a (dyn Fn(Progress) + Sync),
}

impl Ctx<'_> {
    fn meter(&self) -> MutexGuard<'_, Meter> {
        self.meter.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn io_fail(path: &Path) -> impl Fn(io::Error) -> Attempt + Copy + '_ {
    move |e| Attempt::Fail(DlError::Io { path: path.to_path_buf(), message: e.to_string() })
}

/// O hash precisa também dos bytes que já estavam no `.part`.
fn feed(part: &Path, h: &mut Hasher) -> io::Result<()> {
    let mut f = File::open(part)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        h.update(&buf[..n]);
    }
}

// shortcut: grava com std::fs dentro do async (pedaços pequenos, disco local); trocar por spawn_blocking se a medição mostrar a fila parada em disco.
async fn fetch(cx: &Ctx<'_>, a: &Asset, counted: &mut u64) -> Result<(), Attempt> {
    let part = part_path(&a.path);
    let fail = io_fail(&part);
    if let Some(dir) = a.path.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut req = cx.client.get(&a.url);
    if have > 0 {
        req = req.header(RANGE, format!("bytes={have}-"));
    }
    let mut res = req.send().await.map_err(|e| Attempt::Retry(e.to_string()))?;
    let status = res.status();
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        // `.part` maior que o arquivo (outra versão dele): recomeça.
        let _ = fs::remove_file(&part);
        return Err(Attempt::Retry("retomada recusada".into()));
    }
    if !status.is_success() {
        return Err(Attempt::Fail(DlError::Http { url: a.url.clone(), status: status.as_u16() }));
    }
    let algo: Option<Algo> = a.hash.as_ref().map(|(al, _)| *al);
    let name = a.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let resumed = have > 0 && status == StatusCode::PARTIAL_CONTENT;
    let (mut file, mut hasher) = if resumed {
        let mut h = algo.map(Hasher::new);
        if let Some(h) = h.as_mut() {
            feed(&part, h).map_err(fail)?;
        }
        cx.meter().add(have.saturating_sub(*counted), &name, cx.progress);
        *counted = (*counted).max(have);
        (OpenOptions::new().append(true).open(&part).map_err(fail)?, h)
    } else {
        cx.meter().sub(*counted);
        *counted = 0;
        (File::create(&part).map_err(fail)?, algo.map(Hasher::new))
    };
    loop {
        if cx.cancel.load(Ordering::Relaxed) {
            return Err(Attempt::Fail(DlError::Cancelled));
        }
        match res.chunk().await {
            Ok(Some(bytes)) => {
                file.write_all(&bytes).map_err(fail)?;
                if let Some(h) = hasher.as_mut() {
                    h.update(&bytes);
                }
                *counted += bytes.len() as u64;
                cx.meter().add(bytes.len() as u64, &name, cx.progress);
            }
            Ok(None) => break,
            Err(e) => return Err(Attempt::Retry(e.to_string())),
        }
    }
    file.flush().map_err(fail)?;
    drop(file);
    if let (Some(h), Some((_, want))) = (hasher, &a.hash) {
        if !same(&h.hex(), want) {
            let _ = fs::remove_file(&part);
            cx.meter().sub(*counted);
            *counted = 0;
            // Retomada pode juntar pedaços de duas versões do arquivo: tenta do zero. Arquivo inteiro errado é erro.
            return Err(if resumed {
                Attempt::Retry("hash não confere depois da retomada".into())
            } else {
                Attempt::Fail(DlError::Hash { path: a.path.clone() })
            });
        }
    }
    fs::rename(&part, &a.path).map_err(io_fail(&a.path))
}

async fn one(cx: &Ctx<'_>, a: &Asset, opts: &Options) -> Result<(), DlError> {
    let mut counted = 0;
    let mut tries = 0;
    loop {
        match fetch(cx, a, &mut counted).await {
            Ok(()) => return Ok(()),
            Err(Attempt::Fail(e)) => return Err(e),
            Err(Attempt::Retry(message)) => {
                if tries >= opts.retries {
                    return Err(DlError::Network { url: a.url.clone(), message });
                }
                tries += 1;
                tokio::time::sleep(opts.retry_delay).await;
                if cx.cancel.load(Ordering::Relaxed) {
                    return Err(DlError::Cancelled);
                }
            }
        }
    }
}

/// Baixa todos (caminhos repetidos, uma vez só). Para no primeiro erro; o `.part` de quem estava no meio fica
/// para a próxima vez continuar. `progress` recebe no máximo um aviso a cada 200 ms, e um no fim.
pub async fn download_all(
    client: &reqwest::Client,
    assets: &[Asset],
    opts: &Options,
    cancel: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<(), DlError> {
    let mut seen = HashSet::new();
    let list: Vec<&Asset> = assets.iter().filter(|a| seen.insert(a.path.clone())).collect();
    let total = list.iter().filter_map(|a| a.size).sum();
    let meter = Mutex::new(Meter { done: 0, total, speed: 0, last_at: Instant::now(), last_done: 0 });
    let cx = Ctx { client, cancel, meter: &meter, progress };
    if cancel.load(Ordering::Relaxed) {
        return Err(DlError::Cancelled);
    }
    stream::iter(list.into_iter().map(Ok))
        .try_for_each_concurrent(opts.concurrency.max(1), |a| one(&cx, a, opts))
        .await?;
    let m = cx.meter();
    progress(Progress { done: m.done, total: m.total, speed: m.speed, file: String::new() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::hex_of;
    use crate::testserver::{dead_base, serve_routes, Route};
    use std::path::Path;

    const BODY: &str = "0123456789abcdefghijklmnopqrstuvwxyz";

    fn asset(base: &str, dir: &Path, name: &str, body: &str) -> Asset {
        Asset {
            url: format!("{base}/{name}"),
            path: dir.join("sub").join(name),
            size: Some(body.len() as u64),
            hash: Some((Algo::Sha1, hex_of(Algo::Sha1, body.as_bytes()))),
        }
    }

    fn quick() -> Options {
        Options { concurrency: 4, retries: 2, retry_delay: Duration::ZERO }
    }

    async fn run(assets: &[Asset], opts: &Options) -> (Result<(), DlError>, Vec<Progress>) {
        let seen = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let client = super::super::client("test").unwrap();
        let r = download_all(&client, assets, opts, &cancel, &|p| seen.lock().unwrap().push(p)).await;
        (r, seen.into_inner().unwrap())
    }

    // O motor vai rodar dentro de um comando async do Tauri: o futuro precisa ser Send.
    fn _assert_send<T: Send>(_: T) {}
    fn _download_all_is_send(c: &reqwest::Client, a: &[Asset], o: &Options, x: &AtomicBool, p: &(dyn Fn(Progress) + Sync)) {
        _assert_send(download_all(c, a, o, x, p));
    }

    #[tokio::test]
    async fn downloads_verifies_and_renames() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY), Route::new("/b", 200, "bb")]);
        let dir = tempfile::tempdir().unwrap();
        let list = vec![asset(&srv.base, dir.path(), "a", BODY), asset(&srv.base, dir.path(), "b", "bb")];
        let (r, seen) = run(&list, &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&list[0].path).unwrap(), BODY);
        assert_eq!(fs::read_to_string(&list[1].path).unwrap(), "bb");
        assert!(!part_path(&list[0].path).exists());
        let last = seen.last().unwrap();
        assert_eq!((last.done, last.total), (38, 38));
    }

    #[tokio::test]
    async fn wrong_hash_is_an_error_and_leaves_nothing() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY)]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", "outro conteúdo");
        let (r, _) = run(std::slice::from_ref(&a), &quick()).await;
        assert_eq!(r, Err(DlError::Hash { path: a.path.clone() }));
        assert!(!a.path.exists());
        assert!(!part_path(&a.path).exists());
        assert_eq!(srv.requests().len(), 1);
    }

    #[tokio::test]
    async fn http_error_is_not_retried() {
        let srv = serve_routes(vec![]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        let (r, _) = run(std::slice::from_ref(&a), &quick()).await;
        assert_eq!(r, Err(DlError::Http { url: a.url.clone(), status: 404 }));
        assert_eq!(srv.requests().len(), 1);
    }

    #[tokio::test]
    async fn dropped_connection_resumes_with_range() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY).ranges().cut_first(10)]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        let (r, seen) = run(std::slice::from_ref(&a), &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&a.path).unwrap(), BODY);
        let reqs = srv.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[1].headers.get("range").map(String::as_str), Some("bytes=10-"));
        assert_eq!(seen.last().unwrap().done, 36);
    }

    #[tokio::test]
    async fn dropped_connection_without_range_support_restarts() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY).cut_first(10)]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        let (r, seen) = run(std::slice::from_ref(&a), &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&a.path).unwrap(), BODY);
        assert_eq!(srv.requests().len(), 2);
        assert_eq!(seen.last().unwrap().done, 36);
    }

    #[tokio::test]
    async fn stale_part_from_an_earlier_run_is_resumed() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY).ranges()]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        fs::create_dir_all(a.path.parent().unwrap()).unwrap();
        fs::write(part_path(&a.path), &BODY[..10]).unwrap();
        let (r, _) = run(std::slice::from_ref(&a), &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&a.path).unwrap(), BODY);
        let reqs = srv.requests();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].headers.get("range").map(String::as_str), Some("bytes=10-"));
    }

    #[tokio::test]
    async fn part_longer_than_the_file_starts_over() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY).ranges()]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        fs::create_dir_all(a.path.parent().unwrap()).unwrap();
        fs::write(part_path(&a.path), "x".repeat(100)).unwrap();
        let (r, _) = run(std::slice::from_ref(&a), &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&a.path).unwrap(), BODY);
    }

    #[tokio::test]
    async fn dead_server_gives_network_error_after_retries() {
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&dead_base(), dir.path(), "a", BODY);
        let (r, _) = run(std::slice::from_ref(&a), &quick()).await;
        assert!(matches!(r, Err(DlError::Network { .. })), "{r:?}");
    }

    #[tokio::test]
    async fn cancel_stops_before_writing() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY)]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        let cancel = AtomicBool::new(true);
        let client = super::super::client("test").unwrap();
        let r = download_all(&client, std::slice::from_ref(&a), &quick(), &cancel, &|_| {}).await;
        assert_eq!(r, Err(DlError::Cancelled));
        assert!(!a.path.exists());
    }

    #[tokio::test]
    async fn replaces_an_existing_file_and_downloads_repeats_once() {
        let srv = serve_routes(vec![Route::new("/a", 200, BODY)]);
        let dir = tempfile::tempdir().unwrap();
        let a = asset(&srv.base, dir.path(), "a", BODY);
        fs::create_dir_all(a.path.parent().unwrap()).unwrap();
        fs::write(&a.path, "velho").unwrap();
        let (r, _) = run(&[a.clone(), a.clone()], &quick()).await;
        r.unwrap();
        assert_eq!(fs::read_to_string(&a.path).unwrap(), BODY);
        assert_eq!(srv.requests().len(), 1);
    }
}
