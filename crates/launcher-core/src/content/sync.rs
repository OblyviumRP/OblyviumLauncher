//! Pack da rede (`sincronizarRede`) e loja (`sincronizar`). Falha da lista ou da assinatura não impede o jogo
//! de abrir (fica o que já está na pasta); arquivo que chega diferente impede.

use super::format::{is_sha256, parse_manifest, parse_network, StoreFile};
use super::sig::{verify_any, Keys};
use crate::download::cache::VerifyCache;
use crate::download::engine::{self, DlError};
use crate::download::hash::{hex_of, Algo};
use crate::download::{verify, write_atomic, Asset, Events};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// Status que o `got` da 5.x repete.
const RETRY_STATUS: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];
/// Arquivos da loja ao mesmo tempo, como a 5.x.
const STORE_CONCURRENCY: usize = 12;

pub struct Remote<'a> {
    pub client: &'a reqwest::Client,
    /// Termina em `/` (`content::BASE`).
    pub base: &'a str,
    pub keys: &'a Keys,
    /// Espera antes da 2ª tentativa; a da 3ª é o dobro (a 5.x: 1 s e 2 s).
    pub retry_delay: Duration,
    pub cancel: &'a AtomicBool,
}

impl Remote<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    /// Arquivo pequeno, com as regras do `got` da 5.x: sem cache, 120 s no total, até 2 tentativas a mais
    /// em erro de rede ou nos status que ele repete.
    async fn fetch(&self, rel: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}{rel}", self.base);
        let mut wait = self.retry_delay;
        let mut attempt = 0;
        loop {
            if self.cancelled() {
                return Err(DlError::Cancelled.to_string());
            }
            let once = async {
                let sent = self.client.get(&url).header("cache-control", "no-cache").timeout(Duration::from_secs(120)).send().await;
                // Erro = (mensagem, vale repetir).
                match sent {
                    Ok(res) if res.status().is_success() => match res.bytes().await {
                        Ok(b) => Ok(b.to_vec()),
                        Err(e) => Err((DlError::Network { url: url.clone(), message: e.to_string() }.to_string(), true)),
                    },
                    Ok(res) => {
                        let status = res.status().as_u16();
                        Err((DlError::Http { url: url.clone(), status }.to_string(), RETRY_STATUS.contains(&status)))
                    }
                    Err(e) => Err((DlError::Network { url: url.clone(), message: e.to_string() }.to_string(), !e.is_builder())),
                }
            };
            // Cancelar vale também com o pedido em andamento.
            let cancelled = async {
                while !self.cancelled() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            };
            let err = tokio::select! {
                r = once => match r {
                    Ok(b) => return Ok(b),
                    Err((msg, false)) => return Err(msg),
                    Err((msg, true)) => msg,
                },
                () = cancelled => return Err(DlError::Cancelled.to_string()),
            };
            if attempt == 2 {
                return Err(err);
            }
            attempt += 1;
            tokio::time::sleep(wait).await;
            wait *= 2;
        }
    }

    /// O jogo abre com o que já está na pasta; cancelar, não.
    fn skipped(&self, what: &str, e: &str) -> Result<bool, String> {
        if self.cancelled() {
            return Err(DlError::Cancelled.to_string());
        }
        eprintln!("[conteúdo] {what}: {e}; o jogo abre com o que já está na instância.");
        Ok(false)
    }
}

/// Um por linha, com `\n` no fim (lista vazia vira só `\n`), como a 5.x grava.
fn lines<S: AsRef<str>>(items: &[S]) -> String {
    let mut s = items.iter().map(AsRef::as_ref).collect::<Vec<_>>().join("\n");
    s.push('\n');
    s
}

async fn download(r: &Remote<'_>, files: &[Asset], concurrency: usize, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<(), String> {
    let opts = engine::Options { concurrency, ..engine::Options::default() };
    engine::download_all(r.client, files, &opts, r.cancel, ev.progress).await.map_err(|e| e.to_string())?;
    verify::remember(cache, files);
    Ok(())
}

/// `<jogo>/oblyvium/conteudo/rede/principal.zip` (o pack assinado da rede) e `cobre.txt`.
/// `Ok(false)` se a lista não veio ou não confere.
pub async fn sync_network(r: &Remote<'_>, game_dir: &Path, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<bool, String> {
    let dir = game_dir.join("oblyvium").join("conteudo").join("rede");
    let fetched = async { Ok::<_, String>((r.fetch("rede/atual.txt").await?, r.fetch("rede/atual.txt.sig").await?)) }.await;
    let (list, signature) = match fetched {
        Ok(x) => x,
        Err(e) => return r.skipped("pack da rede: lista indisponível", &e),
    };
    if !verify_any(&list, &String::from_utf8_lossy(&signature), &r.keys.network) {
        return r.skipped("pack da rede", "assinatura inválida");
    }
    let net = match parse_network(&String::from_utf8_lossy(&list)) {
        Ok(n) => n,
        Err(e) => return r.skipped("pack da rede", &e),
    };
    let zip = Asset {
        url: format!("{}rede/{}.zip", r.base, net.sha256),
        path: dir.join("principal.zip"),
        size: net.size,
        hash: Some((Algo::Sha256, net.sha256.clone())),
    };
    let zip = slice::from_ref(&zip);
    // shortcut: hash bloqueante dentro do async (um arquivo, com cache); mover para spawn_blocking junto com a loja.
    if !verify::invalid(zip, verify::Mode::Quick, cache, &|_, _| {}).is_empty() {
        (ev.status)("Baixando as texturas do Oblyvium");
        download(r, zip, 1, cache, ev).await?;
    }
    write_atomic(&dir.join("cobre.txt"), lines(&net.covers).as_bytes())?;
    Ok(true)
}

/// `loja/<2 primeiros>/<sha256>`, sem extensão (`caminhoNaLoja`).
fn store_asset(base: &str, root: &Path, f: &StoreFile) -> Asset {
    let (dir, h) = (&f.sha256[..2], &f.sha256);
    Asset {
        url: format!("{base}loja/{dir}/{h}"),
        path: root.join("loja").join(dir).join(h),
        size: f.size,
        hash: Some((Algo::Sha256, h.clone())),
    }
}

fn manifest_ok(data: &[u8], signature: &str, hash: &str, keys: &Keys) -> bool {
    hex_of(Algo::Sha256, data) == hash && verify_any(data, signature, &keys.store)
}

/// O manifesto `hash`: a cópia local se ainda confere, senão a do servidor. `None` se a do servidor não confere.
/// Só grava o que veio do servidor, conferiu e foi lido sem erro.
async fn manifest(r: &Remote<'_>, root: &Path, hash: &str) -> Result<Option<Vec<StoreFile>>, String> {
    let dir = root.join("manifestos");
    let (file, sig_file): (PathBuf, PathBuf) = (dir.join(format!("{hash}.manifesto")), dir.join(format!("{hash}.manifesto.sig")));
    if let (Ok(data), Ok(signature)) = (fs::read(&file), fs::read_to_string(&sig_file)) {
        if manifest_ok(&data, &signature, hash, r.keys) {
            return parse_manifest(&String::from_utf8_lossy(&data)).map(Some);
        }
    }
    let data = r.fetch(&format!("manifestos/{hash}.manifesto")).await?;
    let signature = String::from_utf8_lossy(&r.fetch(&format!("manifestos/{hash}.manifesto.sig")).await?).into_owned();
    if !manifest_ok(&data, &signature, hash, r.keys) {
        return Ok(None);
    }
    let files = parse_manifest(&String::from_utf8_lossy(&data))?;
    write_atomic(&file, &data)?;
    write_atomic(&sig_file, signature.as_bytes())?;
    Ok(Some(files))
}

/// Apaga da instância o que os manifestos em uso não citam: arquivos abertos da loja, manifestos velhos e os packs
/// por servidor de antes do pack da rede. Só nomes que o launcher cria.
fn remove_open_leftovers(root: &Path, accepted: &[(String, Vec<StoreFile>)]) -> std::io::Result<usize> {
    let used: HashSet<&str> = accepted.iter().flat_map(|(_, f)| f).map(|f| f.sha256.as_str()).collect();
    let mut removed = 0;
    for dir in fs::read_dir(root.join("loja"))? {
        let dir = dir?;
        let prefix = dir.file_name().to_string_lossy().into_owned();
        if prefix.len() != 2 || !dir.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(dir.path())? {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            if is_sha256(&name) && name.starts_with(&prefix) && !used.contains(name.as_str()) {
                fs::remove_file(file.path())?;
                removed += 1;
            }
        }
    }
    for file in fs::read_dir(root.join("manifestos"))? {
        let file = file?;
        let name = file.file_name().to_string_lossy().into_owned();
        let hash = name.strip_suffix(".sig").unwrap_or(&name).strip_suffix(".manifesto").unwrap_or_default();
        if is_sha256(hash) && !accepted.iter().any(|(h, _)| h == hash) {
            fs::remove_file(file.path())?;
        }
    }
    for name in ["1-lobby", "2-release"] {
        let dir = root.join("conteudo").join(name);
        if dir.is_dir() {
            fs::remove_dir_all(dir)?;
        }
    }
    Ok(removed)
}

/// Manifestos em uso (`em-uso.txt` do servidor, cada um conferido pelo hash do nome e pela assinatura) e os
/// arquivos deles na loja. Grava `em-uso.txt` local com os aceitos. `Ok(false)` se a lista não veio.
pub async fn sync_store(r: &Remote<'_>, game_dir: &Path, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<bool, String> {
    let root = game_dir.join("oblyvium");
    let wanted: Vec<String> = match r.fetch("em-uso.txt").await {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').split('\n').map(str::trim).filter(|l| is_sha256(l)).map(str::to_string).collect(),
        Err(e) => return r.skipped("loja: lista de manifestos indisponível", &e),
    };
    let mut accepted: Vec<(String, Vec<StoreFile>)> = Vec::new();
    let total = wanted.len();
    for hash in wanted {
        match manifest(r, &root, &hash).await {
            Ok(Some(files)) => accepted.push((hash, files)),
            Ok(None) => eprintln!("[conteúdo] manifesto {hash} com assinatura ou hash inválido; ignorado."),
            Err(_) if r.cancelled() => return Err(DlError::Cancelled.to_string()),
            Err(e) => eprintln!("[conteúdo] manifesto {hash} não baixado: {e}"),
        }
    }
    let mut seen = HashSet::new();
    let files: Vec<Asset> = accepted
        .iter()
        .flat_map(|(_, f)| f)
        .filter(|f| seen.insert(f.sha256.as_str()))
        .map(|f| store_asset(r.base, &root, f))
        .collect();
    // shortcut: hash bloqueante dentro do async; no 1º uso sobre uma loja preenchida pela 5.x cada arquivo é lido uma vez; mover para spawn_blocking quando o comando do Tauri chamar isto.
    let missing = verify::invalid(&files, verify::Mode::Quick, cache, &|_, _| {});
    if !missing.is_empty() {
        (ev.status)("Baixando o conteúdo do Oblyvium");
        download(r, &missing, STORE_CONCURRENCY, cache, ev).await?;
    }
    let hashes: Vec<&str> = accepted.iter().map(|(h, _)| h.as_str()).collect();
    write_atomic(&root.join("em-uso.txt"), lines(&hashes).as_bytes())?;
    let encrypted = |(_, files): &(String, Vec<StoreFile>)| files.iter().any(|f| f.path == "indice");
    if total > 0 && accepted.len() == total && accepted.iter().all(encrypted) {
        match remove_open_leftovers(&root, &accepted) {
            Ok(n) => eprintln!("[conteúdo] {n} arquivo(s) antigo(s) apagado(s)"),
            Err(e) => eprintln!("[conteúdo] arquivos antigos não apagados: {e}"),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::sig::test_keys::{pair, sign};
    use crate::download::client;
    use crate::testserver::{serve_routes, Route};
    use ring::signature::Ed25519KeyPair;

    fn sha(s: &str) -> String {
        hex_of(Algo::Sha256, s.as_bytes())
    }

    struct Fx {
        keys: Keys,
        store: Ed25519KeyPair,
        net: Ed25519KeyPair,
    }

    fn fx() -> Fx {
        let (store, s) = pair();
        let (net, n) = pair();
        Fx { keys: Keys { store: vec![s], network: vec![n] }, store, net }
    }

    #[derive(Clone, Copy)]
    enum Which {
        Network,
        Store,
    }

    /// Roda a sincronização e devolve o resultado e os avisos de status.
    async fn run(which: Which, base: &str, keys: &Keys, game: &Path) -> (Result<bool, String>, Vec<String>) {
        let client = client("teste").unwrap();
        let cancel = AtomicBool::new(false);
        let r = Remote { client: &client, base, keys, retry_delay: Duration::from_millis(10), cancel: &cancel };
        let cache = Mutex::new(VerifyCache::load(&game.join("nada.json")));
        let seen = Mutex::new(Vec::new());
        let status = |s: &str| seen.lock().unwrap().push(s.to_string());
        let ev = Events { status: &status, progress: &|_| {} };
        let out = match which {
            Which::Network => sync_network(&r, game, &cache, &ev).await,
            Which::Store => sync_store(&r, game, &cache, &ev).await,
        };
        (out, seen.into_inner().unwrap())
    }

    fn net_routes(f: &Fx, list: &str, zip: &str) -> Vec<Route> {
        vec![
            Route::new("/rede/atual.txt", 200, list),
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.net, list.as_bytes())),
            Route::new(&format!("/rede/{}.zip", sha(zip)), 200, zip),
        ]
    }

    fn net_list(zip: &str, covers: &str) -> String {
        format!("oblyvium-rede 1\npack {} {}\ncobre {covers}\n", sha(zip), zip.len())
    }

    #[tokio::test]
    async fn network_pack_is_downloaded_and_covers_written() {
        let f = fx();
        let c = "c".repeat(40);
        let srv = serve_routes(net_routes(&f, &net_list("zip", &c), "zip"));
        let game = tempfile::tempdir().unwrap();
        let (out, statuses) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        let dir = game.path().join("oblyvium/conteudo/rede");
        assert_eq!(fs::read_to_string(dir.join("principal.zip")).unwrap(), "zip");
        assert_eq!(fs::read_to_string(dir.join("cobre.txt")).unwrap(), format!("{c}\n"));
        assert_eq!(statuses, ["Baixando as texturas do Oblyvium"]);
    }

    #[tokio::test]
    async fn unchanged_network_pack_is_not_downloaded_again() {
        let f = fx();
        let srv = serve_routes(net_routes(&f, &net_list("zip", &"c".repeat(40)), "zip"));
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/conteudo/rede");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("principal.zip"), "zip").unwrap();
        let (out, statuses) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        assert!(statuses.is_empty());
        assert!(!srv.requests().iter().any(|q| q.path.ends_with(".zip")));
    }

    #[tokio::test]
    async fn bad_network_signature_keeps_the_old_pack() {
        let f = fx();
        let list = net_list("zip", &"c".repeat(40));
        let srv = serve_routes(vec![
            Route::new("/rede/atual.txt", 200, &list),
            // Assinada com a chave da loja: não vale para a rede.
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.store, list.as_bytes())),
        ]);
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/conteudo/rede");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("principal.zip"), "velho").unwrap();
        let (out, _) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(false));
        assert_eq!(fs::read_to_string(dir.join("principal.zip")).unwrap(), "velho");
        assert!(!dir.join("cobre.txt").exists());
    }

    #[tokio::test]
    async fn missing_lists_are_not_an_error_and_write_nothing() {
        let f = fx();
        let srv = serve_routes(vec![]);
        let game = tempfile::tempdir().unwrap();
        for which in [Which::Network, Which::Store] {
            let (out, _) = run(which, &format!("{}/", srv.base), &f.keys, game.path()).await;
            assert_eq!(out, Ok(false));
        }
        assert!(!game.path().join("oblyvium").exists());
    }

    #[tokio::test]
    async fn network_pack_with_wrong_bytes_fails() {
        let f = fx();
        let list = net_list("zip", &"c".repeat(40));
        let srv = serve_routes(vec![
            Route::new("/rede/atual.txt", 200, &list),
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.net, list.as_bytes())),
            Route::new(&format!("/rede/{}.zip", sha("zip")), 200, "zap"),
        ]);
        let game = tempfile::tempdir().unwrap();
        let (out, _) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert!(out.is_err());
    }

    fn manifest_text(files: &[(&str, &str)]) -> String {
        let mut t = String::from("oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\n");
        for (body, path) in files {
            t.push_str(&format!("arquivo {} {} {path}\n", sha(body), body.len()));
        }
        t
    }

    /// Hash do manifesto e as rotas dele e da assinatura.
    fn manifest_routes(kp: &Ed25519KeyPair, text: &str) -> (String, Vec<Route>) {
        let h = sha(text);
        let routes = vec![
            Route::new(&format!("/manifestos/{h}.manifesto"), 200, text),
            Route::new(&format!("/manifestos/{h}.manifesto.sig"), 200, &sign(kp, text.as_bytes())),
        ];
        (h, routes)
    }

    fn store_route(body: &str) -> Route {
        let h = sha(body);
        Route::new(&format!("/loja/{}/{h}", &h[..2]), 200, body)
    }

    fn in_store(game: &Path, body: &str) -> PathBuf {
        let h = sha(body);
        game.join("oblyvium/loja").join(&h[..2]).join(&h)
    }

    #[tokio::test]
    async fn store_takes_signed_manifests_and_their_files() {
        let f = fx();
        let (a, ra) = manifest_routes(&f.store, &manifest_text(&[("x", "modelos/x.obm"), ("y", "pasta com espaço/y.obm")]));
        let (b, rb) = manifest_routes(&f.store, &manifest_text(&[("x", "outro/x.obm")]));
        let (other, _) = pair();
        let (c, rc) = manifest_routes(&other, &manifest_text(&[("z", "z.obm")]));
        let mut routes = vec![
            Route::new("/em-uso.txt", 200, &format!("\u{feff}{a}\n{c}\nnão é hash\n{b}\n")),
            store_route("x"),
            store_route("y"),
            store_route("z"),
        ];
        routes.extend(ra);
        routes.extend(rb);
        routes.extend(rc);
        let srv = serve_routes(routes);
        let game = tempfile::tempdir().unwrap();
        let (out, statuses) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        let root = game.path().join("oblyvium");
        assert_eq!(fs::read_to_string(root.join("em-uso.txt")).unwrap(), format!("{a}\n{b}\n"));
        assert_eq!(fs::read_to_string(in_store(game.path(), "x")).unwrap(), "x");
        assert_eq!(fs::read_to_string(in_store(game.path(), "y")).unwrap(), "y");
        assert!(!in_store(game.path(), "z").exists());
        assert!(root.join(format!("manifestos/{a}.manifesto.sig")).exists());
        assert!(!root.join(format!("manifestos/{c}.manifesto")).exists());
        let x = sha("x");
        assert_eq!(srv.requests().iter().filter(|q| q.path.ends_with(&x)).count(), 1);
        assert_eq!(statuses, ["Baixando o conteúdo do Oblyvium"]);
    }

    #[tokio::test]
    async fn open_files_leave_only_when_every_manifest_is_encrypted() {
        let f = fx();
        let (open, ro) = manifest_routes(&f.store, &manifest_text(&[("x", "modelos/x.obm")]));
        let (closed, rc) = manifest_routes(&f.store, &manifest_text(&[("y", "indice")]));
        let game = tempfile::tempdir().unwrap();
        let root = game.path().join("oblyvium");
        for (list, x_stays) in [(format!("{closed}\n{open}\n"), true), (format!("{closed}\n"), false)] {
            let mut routes = vec![Route::new("/em-uso.txt", 200, &list), store_route("x"), store_route("y")];
            routes.extend(manifest_routes(&f.store, &manifest_text(&[("x", "modelos/x.obm")])).1);
            routes.extend(manifest_routes(&f.store, &manifest_text(&[("y", "indice")])).1);
            let srv = serve_routes(routes);
            fs::create_dir_all(root.join("conteudo/2-release")).unwrap();
            fs::create_dir_all(root.join("conteudo/rede")).unwrap();
            assert_eq!(run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await.0, Ok(true));
            assert!(in_store(game.path(), "y").exists());
            assert_eq!(in_store(game.path(), "x").exists(), x_stays);
            assert_eq!(root.join(format!("manifestos/{open}.manifesto.sig")).exists(), x_stays);
            assert_eq!(root.join("conteudo/2-release").exists(), x_stays);
            assert!(root.join(format!("manifestos/{closed}.manifesto")).exists() && root.join("conteudo/rede").exists());
        }
        assert_eq!((ro.len(), rc.len()), (2, 2));
    }

    #[tokio::test]
    async fn local_manifest_that_still_verifies_is_not_downloaded() {
        let f = fx();
        let text = manifest_text(&[("x", "x.obm")]);
        let a = sha(&text);
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/manifestos");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{a}.manifesto")), &text).unwrap();
        fs::write(dir.join(format!("{a}.manifesto.sig")), sign(&f.store, text.as_bytes())).unwrap();
        let srv = serve_routes(vec![Route::new("/em-uso.txt", 200, &format!("{a}\n")), store_route("x")]);
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        assert!(!srv.requests().iter().any(|q| q.path.starts_with("/manifestos/")));
        assert_eq!(fs::read_to_string(in_store(game.path(), "x")).unwrap(), "x");
    }

    #[tokio::test]
    async fn store_file_with_wrong_bytes_fails() {
        let f = fx();
        let (a, ra) = manifest_routes(&f.store, &manifest_text(&[("x", "x.obm")]));
        let x = sha("x");
        let mut routes = vec![Route::new("/em-uso.txt", 200, &format!("{a}\n")), Route::new(&format!("/loja/{}/{x}", &x[..2]), 200, "w")];
        routes.extend(ra);
        let srv = serve_routes(routes);
        let game = tempfile::tempdir().unwrap();
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert!(out.is_err());
        assert!(!game.path().join("oblyvium/em-uso.txt").exists());
    }

    fn hits(srv: &crate::testserver::Server, path: &str) -> usize {
        srv.requests().iter().filter(|q| q.path == path).count()
    }

    #[tokio::test]
    async fn fetch_retries_only_the_statuses_the_5x_retries() {
        let f = fx();
        let game = tempfile::tempdir().unwrap();
        let srv = serve_routes(vec![Route::new("/em-uso.txt", 503, "")]);
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(false));
        assert_eq!(hits(&srv, "/em-uso.txt"), 3);
        let srv = serve_routes(vec![Route::new("/em-uso.txt", 404, "")]);
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(false));
        assert_eq!(hits(&srv, "/em-uso.txt"), 1);
    }

    #[tokio::test]
    async fn local_manifest_with_a_wrong_signature_is_downloaded_again() {
        let f = fx();
        let text = manifest_text(&[("x", "x.obm")]);
        let (a, mut routes) = manifest_routes(&f.store, &text);
        routes.extend([Route::new("/em-uso.txt", 200, &format!("{a}\n")), store_route("x")]);
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/manifestos");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{a}.manifesto")), &text).unwrap();
        fs::write(dir.join(format!("{a}.manifesto.sig")), sign(&pair().0, text.as_bytes())).unwrap();
        let srv = serve_routes(routes);
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        assert_eq!(hits(&srv, &format!("/manifestos/{a}.manifesto")), 1);
        let root = game.path().join("oblyvium");
        assert_eq!(fs::read_to_string(root.join("em-uso.txt")).unwrap(), format!("{a}\n"));
        assert_eq!(fs::read_to_string(dir.join(format!("{a}.manifesto.sig"))).unwrap(), sign(&f.store, text.as_bytes()));
    }

    #[tokio::test]
    async fn cancel_interrupts_a_request_in_flight() {
        let f = fx();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        // Aceita e nunca responde.
        std::thread::spawn(move || {
            let held: Vec<_> = listener.incoming().flatten().collect();
            std::thread::sleep(Duration::from_secs(10));
            drop(held);
        });
        let client = client("teste").unwrap();
        let cancel = AtomicBool::new(false);
        let r = Remote { client: &client, base: &base, keys: &f.keys, retry_delay: Duration::from_millis(10), cancel: &cancel };
        let cache = Mutex::new(VerifyCache::load(Path::new("nada.json")));
        let ev = Events { status: &|_| {}, progress: &|_| {} };
        let game = tempfile::tempdir().unwrap();
        let stop = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            cancel.store(true, Relaxed);
        };
        let (out, ()) = tokio::time::timeout(Duration::from_secs(2), async { tokio::join!(sync_store(&r, game.path(), &cache, &ev), stop) })
            .await
            .expect("o cancelamento não interrompeu o pedido");
        assert!(out.unwrap_err().contains("cancelado"));
    }

    // Os dois rodam dentro de um comando async do Tauri: os futuros precisam ser Send.
    fn _assert_send<T: Send>(_: T) {}
    fn _sync_is_send(r: &Remote<'_>, g: &Path, c: &Mutex<VerifyCache>, ev: &Events<'_>) {
        _assert_send(sync_network(r, g, c, ev));
        _assert_send(sync_store(r, g, c, ev));
    }
}
