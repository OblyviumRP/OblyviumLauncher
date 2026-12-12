//! Quais arquivos faltam ou não batem, usando todos os núcleos. Regra do `validateLocalFile` do helios:
//! falta → inválido; sem hash → vale se existe; senão confere o hash (o tamanho nunca decide).

use super::cache::VerifyCache;
use super::hash::{hash_file, same};
use super::Asset;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Jogar: confia no cache de verificação.
    Quick,
    /// "Verificar arquivos": refaz todos os hashes.
    Full,
}

fn valid(a: &Asset, mode: Mode, cache: &Mutex<VerifyCache>) -> bool {
    let Ok(meta) = fs::metadata(&a.path) else { return false };
    if !meta.is_file() {
        return false;
    }
    let Some((algo, want)) = &a.hash else { return true };
    let lock = || cache.lock().unwrap_or_else(PoisonError::into_inner);
    if mode == Mode::Quick && lock().hit(&a.path, &meta, want) {
        return true;
    }
    let ok = hash_file(&a.path, *algo).is_ok_and(|got| same(&got, want));
    if ok {
        lock().record(&a.path, &meta, want);
    } else {
        lock().forget(&a.path);
    }
    ok
}

/// Os inválidos, na ordem da lista. Bloqueia: quem está em código assíncrono chama dentro de `spawn_blocking`.
/// `progress(feitos, total)` é chamado de várias threads, sem intervalo mínimo e fora de ordem às vezes:
/// quem mostra guarda o maior valor e limita a frequência.
pub fn invalid(
    assets: &[Asset],
    mode: Mode,
    cache: &Mutex<VerifyCache>,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Vec<Asset> {
    invalid_until(assets, mode, cache, progress, &AtomicBool::new(false))
}

/// O `invalid` que para de pegar arquivos quando `cancel` é marcado (o Parar). Cancelado, a lista não vale.
pub fn invalid_until(
    assets: &[Asset],
    mode: Mode,
    cache: &Mutex<VerifyCache>,
    progress: &(dyn Fn(usize, usize) + Sync),
    cancel: &AtomicBool,
) -> Vec<Asset> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let bad = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(4, |n| n.get()).min(16).min(assets.len()).max(1);
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                if cancel.load(Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Relaxed);
                let Some(a) = assets.get(i) else { break };
                if !valid(a, mode, cache) {
                    bad.lock().unwrap_or_else(PoisonError::into_inner).push(i);
                }
                progress(done.fetch_add(1, Relaxed) + 1, assets.len());
            });
        }
    });
    let mut idx = bad.into_inner().unwrap_or_else(PoisonError::into_inner);
    idx.sort_unstable();
    idx.into_iter().map(|i| assets[i].clone()).collect()
}

/// Põe no cache arquivos que acabaram de chegar pelo motor, que já conferiu o hash: não lê de novo.
pub fn remember(cache: &Mutex<VerifyCache>, assets: &[Asset]) {
    let mut c = cache.lock().unwrap_or_else(PoisonError::into_inner);
    for a in assets {
        if let (Some((_, want)), Ok(meta)) = (&a.hash, fs::metadata(&a.path)) {
            c.record(&a.path, &meta, want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::{hex_of, Algo};
    use std::path::Path;

    fn asset(dir: &Path, name: &str, body: &[u8]) -> Asset {
        Asset {
            url: format!("http://x/{name}"),
            path: dir.join(name),
            size: Some(body.len() as u64),
            hash: Some((Algo::Sha1, hex_of(Algo::Sha1, body))),
        }
    }

    #[test]
    fn a_cancelled_check_stops_taking_files() {
        let dir = tempfile::tempdir().unwrap();
        let list: Vec<Asset> = (0..50).map(|i| asset(dir.path(), &format!("f{i}"), b"x")).collect();
        let cache = Mutex::new(VerifyCache::default());
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let seen = AtomicUsize::new(0);
        invalid_until(&list, Mode::Full, &cache, &|_, _| {
            seen.fetch_add(1, Relaxed);
        }, &cancel);
        assert_eq!(seen.load(Relaxed), 0, "com o Parar já marcado nenhum arquivo é conferido");
    }

    #[test]
    fn missing_wrong_and_unhashed_files() {
        let dir = tempfile::tempdir().unwrap();
        let ok = asset(dir.path(), "ok", b"certo");
        fs::write(&ok.path, b"certo").unwrap();
        let wrong = asset(dir.path(), "wrong", b"certo");
        fs::write(&wrong.path, b"errado").unwrap();
        let missing = asset(dir.path(), "missing", b"x");
        let unhashed = Asset { hash: None, ..asset(dir.path(), "unhashed", b"x") };
        fs::write(&unhashed.path, b"qualquer coisa").unwrap();
        let unhashed_missing = Asset { hash: None, ..asset(dir.path(), "unhashed-missing", b"x") };
        let folder = asset(dir.path(), "folder", b"x");
        fs::create_dir(&folder.path).unwrap();

        let list = vec![ok, wrong.clone(), missing.clone(), unhashed, unhashed_missing.clone(), folder.clone()];
        let cache = Mutex::new(VerifyCache::default());
        let max = AtomicUsize::new(0);
        let bad = invalid(&list, Mode::Full, &cache, &|done, total| {
            assert_eq!(total, 6);
            max.fetch_max(done, Relaxed);
        });
        assert_eq!(bad, vec![wrong, missing, unhashed_missing, folder]);
        assert_eq!(max.load(Relaxed), 6);
    }

    #[test]
    fn quick_trusts_the_cache_and_full_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let a = asset(dir.path(), "a", b"original");
        fs::write(&a.path, b"original").unwrap();
        let cache = Mutex::new(VerifyCache::default());
        assert!(invalid(std::slice::from_ref(&a), Mode::Quick, &cache, &|_, _| {}).is_empty());

        // Mesmo tamanho e mesma data: o cache não percebe a troca (decisão do Erick); o modo Full percebe.
        let meta = fs::metadata(&a.path).unwrap();
        fs::write(&a.path, b"trocado!").unwrap();
        fs::File::options().write(true).open(&a.path).unwrap().set_modified(meta.modified().unwrap()).unwrap();
        assert!(invalid(std::slice::from_ref(&a), Mode::Quick, &cache, &|_, _| {}).is_empty());
        assert_eq!(invalid(std::slice::from_ref(&a), Mode::Full, &cache, &|_, _| {}), vec![a.clone()]);
        // O Full tirou a entrada: o próximo Quick refaz o hash.
        assert_eq!(invalid(std::slice::from_ref(&a), Mode::Quick, &cache, &|_, _| {}), vec![a]);
    }

    #[test]
    fn remembered_files_pass_the_quick_check_without_being_read() {
        use crate::download::hash::Algo;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.bin");
        std::fs::write(&f, b"abc").unwrap();
        // Hash errado de propósito: a conferência rápida confia no cache e não lê o arquivo; a completa lê.
        let a = Asset { url: String::new(), path: f, size: None, hash: Some((Algo::Sha1, "0".repeat(40))) };
        let cache = Mutex::new(VerifyCache::load(&dir.path().join("c.json")));
        remember(&cache, std::slice::from_ref(&a));
        assert!(invalid(std::slice::from_ref(&a), Mode::Quick, &cache, &|_, _| {}).is_empty());
        assert_eq!(invalid(std::slice::from_ref(&a), Mode::Full, &cache, &|_, _| {}).len(), 1);
    }
}
