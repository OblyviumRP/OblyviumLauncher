# Fase 3a (motor de download e arquivos da Mojang) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ter no `launcher-core` o motor de download da 6.0 e a lista dos arquivos da Mojang de uma versão (assets, bibliotecas, cliente, log config), instalando numa pasta de teste exatamente o que a 5.x instala em `common/`.

**Architecture:** `download` é genérico: `Asset {url, path, size, hash}`, verificação em paralelo com cache de tamanho+data (`verify`), e `engine::download_all` com fila de 15, `.part` + rename, hash conferido enquanto o arquivo chega, retomada por `Range` e as tentativas do helios. `mojang` monta a lista de `Asset` a partir do manifesto, do JSON da versão e do índice de assets, com a regra de bibliotecas do helios copiada à risca. Nada de Tauri nem de interface nesta etapa: a conferência é um exemplo (`cargo run --example mojang`) que instala numa pasta temporária e um script que compara com o `common/` da 5.x **só lendo**.

**Tech Stack:** Rust (reqwest 0.13, futures-util, sha1/md-5/sha2 0.10, serde_json, tokio), Node (só para rodar a regra do helios na conferência), Python (comparação de árvores).

Fase 3 dividida em 3a (este plano), 3b (pack da distribuição, configurações do jogador, conteúdo assinado; grava na pasta do jogo) e 3c (Java, migração de pastas de servidor, lixeira do perfil). Levantamento: `docs/superpowers/notes/2026-12-10-fase3-brief-download-java.md` (§1, §2, §7, "Proposed split") e `...-fase3-brief-conteudo.md`.

Decisões do Erick (2026-12-10): **cache de verificação adotado** (o "Verificar arquivos" refaz todos os hashes); **pasta de dados isolada** durante a Fase 3 — a `.OblyviumLauncher` continua só leitura até a conferência final bater hash a hash.

---

## Regras para quem implementa

- Worktree: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`, branch `feat/tauri-fase0`. Commits locais, **sem push**, sem `git stash`.
- `cargo` no bash: `/c/Users/Erick/.cargo/bin/cargo.exe`. Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`.
- Nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. Ler a `.OblyviumLauncher` só na Task 7. Não rodar `tauri dev`.
- Identificadores em inglês; comentários e mensagens em pt-BR.
- Fonte da verdade: `node_modules/helios-core/dist/dl/mojang/MojangIndexProcessor.js`, `node_modules/helios-core/dist/common/util/MojangUtils.js`, `node_modules/helios-core/dist/dl/DownloadEngine.js`, `node_modules/helios-core/dist/common/util/FileUtils.js`.
- Diferenças da 5.x que são de propósito (não "corrigir"):
  - grava `.part` e troca pelo arquivo final só depois de o hash bater (a 5.x grava direto no caminho final e só registra o erro);
  - grava o JSON da versão e o índice de assets com os bytes como vieram (a 5.x regrava re-serializado e baixa de novo a cada Jogar);
  - compara hash sem diferenciar maiúsculas (a 5.x usa `===`; os hashes de hoje são minúsculos);
  - arquivos repetidos na lista (assets com o mesmo hash) são baixados uma vez só (a 5.x baixa duas vezes no mesmo caminho, ao mesmo tempo);
  - caminho vindo de JSON remoto com `..`, absoluto ou com letra de disco é ignorado.
  - o JSON da versão e o índice de assets baixados são conferidos pelo sha1 antes de gravar (a 5.x grava o que chegar).
- Se o código do plano não compilar contra a API real, adapte o mínimo e diga cada desvio no relatório.

## Mapa de arquivos

| Arquivo | Task | Papel |
|---|---|---|
| `crates/launcher-core/Cargo.toml` | 1 | dependências novas |
| `crates/launcher-core/src/lib.rs` | 1, 4 | `pub mod download; pub mod mojang;` |
| `crates/launcher-core/src/download/mod.rs` | 1 | `Asset`, `safe_join`, `client` |
| `crates/launcher-core/src/download/hash.rs` | 1 | `Algo`, `Hasher`, `hash_file`, `hex_of`, `same` |
| `crates/launcher-core/src/download/cache.rs` | 2 | `VerifyCache` (tamanho + data + hash esperado) |
| `crates/launcher-core/src/download/verify.rs` | 2 | `Mode`, `invalid` (paralelo) |
| `crates/launcher-core/src/testserver.rs` | 3 | `Range` → 206 e corte no meio do corpo |
| `crates/launcher-core/src/download/engine.rs` | 3 | `download_all`, `Options`, `Progress`, `DlError` |
| `crates/launcher-core/src/mojang/mod.rs` | 4, 5 | `Endpoints`, `os`, `node_arch`, `assets` |
| `crates/launcher-core/src/mojang/rules.rs` | 4 | regra de bibliotecas do helios |
| `crates/launcher-core/src/mojang/index.rs` | 5 | manifesto, JSON da versão, índice de assets |
| `crates/launcher-core/src/mojang/files.rs` | 5 | lista de `Asset` da versão |
| `crates/launcher-core/examples/mojang.rs` | 6 | instala numa pasta de teste e mede |
| `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` | 7 | resultado |

---

### Task 1: Hash, `Asset` e caminhos seguros

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/lib.rs`
- Create: `crates/launcher-core/src/download/mod.rs`
- Create: `crates/launcher-core/src/download/hash.rs`

- [ ] **Step 1: Dependências**

Em `[dependencies]` de `crates/launcher-core/Cargo.toml`, acrescentar (mantendo a ordem alfabética):

```toml
futures-util = "0.3"
md-5 = "0.10"
sha1 = "0.10"
sha2 = "0.10"
```

e tirar `sha2 = "0.10"` de `[dev-dependencies]` (passa a ser dependência normal). Em `src/lib.rs`, depois de `pub mod distro;`:

```rust
pub mod download;
```

- [ ] **Step 2: Testes que falham**

Criar `crates/launcher-core/src/download/hash.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(hex_of(Algo::Sha1, b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex_of(Algo::Md5, b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex_of(Algo::Sha256, b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn incremental_equals_whole() {
        let mut h = Hasher::new(Algo::Sha1);
        h.update(b"a");
        h.update(b"bc");
        assert_eq!(h.hex(), hex_of(Algo::Sha1, b"abc"));
    }

    #[test]
    fn hash_file_reads_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f");
        std::fs::write(&p, vec![7u8; 200_000]).unwrap();
        assert_eq!(hash_file(&p, Algo::Md5).unwrap(), hex_of(Algo::Md5, &vec![7u8; 200_000]));
        assert!(hash_file(&dir.path().join("nao-existe"), Algo::Md5).is_err());
    }

    #[test]
    fn same_ignores_case() {
        assert!(same("ABCdef", "abcDEF"));
        assert!(!same("abc", "abd"));
    }
}
```

E `crates/launcher-core/src/download/mod.rs` só com:

```rust
pub mod hash;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn safe_join_accepts_relative_paths() {
        let base = Path::new("base");
        assert_eq!(safe_join(base, "a/b.jar"), Some(base.join("a").join("b.jar")));
        assert_eq!(safe_join(base, "./a"), Some(base.join("a")));
    }

    #[test]
    fn safe_join_rejects_escapes() {
        let base = Path::new("base");
        for bad in ["", ".", "../x", "a/../../x", "/etc/passwd"] {
            assert_eq!(safe_join(base, bad), None, "{bad}");
        }
        // No Linux/macOS estes são nomes normais de arquivo.
        if cfg!(windows) {
            for bad in ["C:/Windows/x", "C:x", "\\\\srv\\share\\x"] {
                assert_eq!(safe_join(base, bad), None, "{bad}");
            }
        }
    }
}
```

- [ ] **Step 3: Ver falhar**

Run: `cargo test -p launcher-core --lib download`
Expected: não compila (`hex_of`, `Hasher`, `safe_join` não existem).

- [ ] **Step 4: Implementar**

Em `download/hash.rs`, acima dos testes:

```rust
//! Hashes dos arquivos baixados: sha1 (Mojang), md5 (pack da distribuição), sha256 (conteúdo e Java).

use md5::Md5;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Algo {
    Sha1,
    Md5,
    Sha256,
}

pub enum Hasher {
    Sha1(Sha1),
    Md5(Md5),
    Sha256(Sha256),
}

impl Hasher {
    pub fn new(algo: Algo) -> Self {
        match algo {
            Algo::Sha1 => Hasher::Sha1(Sha1::new()),
            Algo::Md5 => Hasher::Md5(Md5::new()),
            Algo::Sha256 => Hasher::Sha256(Sha256::new()),
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        match self {
            Hasher::Sha1(h) => h.update(bytes),
            Hasher::Md5(h) => h.update(bytes),
            Hasher::Sha256(h) => h.update(bytes),
        }
    }

    /// Hexadecimal minúsculo.
    pub fn hex(self) -> String {
        match self {
            Hasher::Sha1(h) => to_hex(&h.finalize()),
            Hasher::Md5(h) => to_hex(&h.finalize()),
            Hasher::Sha256(h) => to_hex(&h.finalize()),
        }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hex_of(algo: Algo, bytes: &[u8]) -> String {
    let mut h = Hasher::new(algo);
    h.update(bytes);
    h.hex()
}

pub fn hash_file(path: &Path, algo: Algo) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Hasher::new(algo);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h.hex());
        }
        h.update(&buf[..n]);
    }
}

/// A 5.x compara com `===`; aqui sem diferenciar maiúsculas (hashes de hoje são minúsculos, mesmo resultado).
pub fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}
```

Em `download/mod.rs`, trocar `pub mod hash;` por:

```rust
//! Motor de download da Fase 3: hash conferido enquanto o arquivo chega, `.part` + rename, retomada por `Range`,
//! fila com limite fixo e verificação em paralelo com cache. Grava só nos caminhos que recebe.

pub mod hash;

use hash::Algo;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    pub path: PathBuf,
    /// Só para o progresso: quem decide se o arquivo vale é o hash.
    pub size: Option<u64>,
    /// `None`: basta existir (como o `servers.dat` do pack na 5.x).
    pub hash: Option<(Algo, String)>,
}

/// Junta um caminho relativo vindo de JSON remoto. Recusa vazio, absoluto, `..` e letra de disco.
pub fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    let mut any = false;
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(p) => {
                out.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

/// Cliente dos downloads: sem prazo total (arquivos grandes), mas com prazo para conectar e entre pedaços.
pub fn client(version: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}
```

(Os testes de `mod.rs` ficam no fim do arquivo.)

- [ ] **Step 5: Ver passar**

Run: `cargo test -p launcher-core --lib download`
Expected: 6 testes passam.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/lib.rs crates/launcher-core/src/download
git commit -m "feat(core): hashes e caminhos seguros para downloads" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Cache de verificação e verificação em paralelo

**Files:**
- Create: `crates/launcher-core/src/download/cache.rs`
- Create: `crates/launcher-core/src/download/verify.rs`
- Modify: `crates/launcher-core/src/download/mod.rs` (`pub mod cache; pub mod verify;`)

- [ ] **Step 1: Testes que falham**

`download/cache.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    fn file(dir: &Path, name: &str, body: &[u8]) -> (std::path::PathBuf, Metadata) {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        let m = fs::metadata(&p).unwrap();
        (p, m)
    }

    #[test]
    fn hit_needs_same_size_date_and_expected_hash() {
        let dir = tempfile::tempdir().unwrap();
        let (p, m) = file(dir.path(), "a", b"abc");
        let mut c = VerifyCache::default();
        assert!(!c.hit(&p, &m, "h1"));
        c.record(&p, &m, "H1");
        assert!(c.hit(&p, &m, "h1"));
        assert!(!c.hit(&p, &m, "h2"));

        let (_, bigger) = file(dir.path(), "a", b"abcd");
        assert!(!c.hit(&p, &bigger, "h1"));

        fs::write(&p, b"xyz").unwrap();
        File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert!(!c.hit(&p, &fs::metadata(&p).unwrap(), "h1"));
    }

    #[test]
    fn save_and_load_round_trip_only_when_changed() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("cache").join("verify.json");
        let mut c = VerifyCache::default();
        c.save(&store).unwrap();
        assert!(!store.exists());

        let (p, m) = file(dir.path(), "a", b"abc");
        c.record(&p, &m, "h1");
        c.save(&store).unwrap();
        let back = VerifyCache::load(&store);
        assert!(back.hit(&p, &m, "h1"));

        c.forget(&p);
        c.save(&store).unwrap();
        assert!(!VerifyCache::load(&store).hit(&p, &m, "h1"));
    }

    #[test]
    fn broken_file_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("verify.json");
        fs::write(&store, b"{nao e json").unwrap();
        let (p, m) = file(dir.path(), "a", b"abc");
        assert!(!VerifyCache::load(&store).hit(&p, &m, "h1"));
    }
}
```

`download/verify.rs`:

```rust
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
}
```

Em `download/mod.rs`, ao lado de `pub mod hash;`:

```rust
pub mod cache;
pub mod verify;
```

- [ ] **Step 2: Ver falhar**

Run: `cargo test -p launcher-core --lib download`
Expected: não compila (`VerifyCache`, `invalid`, `Mode` não existem).

- [ ] **Step 3: Implementar**

`download/cache.rs`, acima dos testes:

```rust
//! Arquivos já conferidos: se tamanho, data e hash esperado não mudaram, o Jogar não refaz o hash
//! (decisão do Erick, 2026-12-10). O "Verificar arquivos" ignora o cache e refaz tudo.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    mtime_ms: u64,
    hash: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct VerifyCache {
    entries: HashMap<String, Entry>,
    #[serde(skip)]
    dirty: bool,
}

fn stamp(meta: &Metadata) -> Option<(u64, u64)> {
    let ms = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some((meta.len(), u64::try_from(ms).ok()?))
}

fn key(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

impl VerifyCache {
    /// Arquivo ausente ou quebrado: cache vazio (só custa refazer os hashes).
    pub fn load(path: &Path) -> Self {
        fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn hit(&self, file: &Path, meta: &Metadata, hash: &str) -> bool {
        let (Some(e), Some((size, mtime_ms))) = (self.entries.get(&key(file)), stamp(meta)) else {
            return false;
        };
        e.size == size && e.mtime_ms == mtime_ms && e.hash.eq_ignore_ascii_case(hash)
    }

    pub fn record(&mut self, file: &Path, meta: &Metadata, hash: &str) {
        let Some((size, mtime_ms)) = stamp(meta) else { return };
        let e = Entry { size, mtime_ms, hash: hash.to_ascii_lowercase() };
        if self.entries.get(&key(file)) != Some(&e) {
            self.entries.insert(key(file), e);
            self.dirty = true;
        }
    }

    pub fn forget(&mut self, file: &Path) {
        if self.entries.remove(&key(file)).is_some() {
            self.dirty = true;
        }
    }

    /// Grava só se mudou, por arquivo temporário + rename.
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(self).map_err(io::Error::other)?)?;
        fs::rename(&tmp, path)?;
        self.dirty = false;
        Ok(())
    }
}
```

`download/verify.rs`, acima dos testes:

```rust
//! Quais arquivos faltam ou não batem, usando todos os núcleos. Regra do `validateLocalFile` do helios:
//! falta → inválido; sem hash → vale se existe; senão confere o hash (o tamanho nunca decide).

use super::cache::VerifyCache;
use super::hash::{hash_file, same};
use super::Asset;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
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
/// `progress(feitos, total)` é chamado de várias threads.
pub fn invalid(
    assets: &[Asset],
    mode: Mode,
    cache: &Mutex<VerifyCache>,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Vec<Asset> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let bad = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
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
```

- [ ] **Step 4: Ver passar**

Run: `cargo test -p launcher-core --lib download`
Expected: 11 testes passam (6 + 3 + 2).

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/download
git commit -m "feat(core): verificação em paralelo com cache de tamanho e data" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Motor de download

**Files:**
- Modify: `crates/launcher-core/src/testserver.rs`
- Create: `crates/launcher-core/src/download/engine.rs`
- Modify: `crates/launcher-core/src/download/mod.rs` (`pub mod engine;`)

- [ ] **Step 1: Servidor de teste com `Range` e corte**

Em `testserver.rs`:

1. `Route` ganha dois campos e dois métodos:

```rust
pub struct Route {
    path: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    ranges: bool,
    cut_first: Option<usize>,
}

impl Route {
    pub fn new(path: &str, status: u16, body: &str) -> Self {
        Route { path: path.into(), status, headers: Vec::new(), body: body.into(), ranges: false, cut_first: None }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Responde `Range: bytes=N-` com 206 (ou 416 se N passa do fim).
    pub fn ranges(mut self) -> Self {
        self.ranges = true;
        self
    }

    /// No primeiro pedido, manda só `n` bytes do corpo (com o Content-Length inteiro) e fecha a conexão.
    pub fn cut_first(mut self, n: usize) -> Self {
        self.cut_first = Some(n);
        self
    }
}
```

2. Em `serve_routes`, criar `let mut hits: HashMap<String, usize> = HashMap::new();` antes do `for stream` (dentro da thread) e trocar o trecho que vai de `log.lock().unwrap().push(...)` até o fim do laço por:

```rust
            log.lock().unwrap().push(Request { path: path.clone(), headers: headers.clone(), body: String::from_utf8_lossy(&body).into() });
            let hit = hits.entry(path.clone()).or_insert(0);
            *hit += 1;
            let first = *hit == 1;
            let (mut status, mut extra, mut resp, ranges, cut) = match routes.get(&path) {
                Some(r) => (r.status, r.headers.clone(), r.body.clone(), r.ranges, r.cut_first),
                None => (404, Vec::new(), String::new(), false, None),
            };
            let from = headers
                .get("range")
                .and_then(|v| v.strip_prefix("bytes="))
                .and_then(|v| v.strip_suffix('-'))
                .and_then(|v| v.parse::<usize>().ok());
            if let (true, 200, Some(from)) = (ranges, status, from) {
                if from < resp.len() {
                    extra.push(("Content-Range".into(), format!("bytes {from}-{}/{}", resp.len() - 1, resp.len())));
                    resp = resp[from..].to_string();
                    status = 206;
                } else {
                    resp = String::new();
                    status = 416;
                }
            }
            let mut head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n");
            for (k, v) in extra {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            if status == 304 {
                let _ = write!(s, "{head}\r\n");
            } else {
                let _ = write!(s, "{head}Content-Length: {}\r\n\r\n", resp.len());
                let send = match cut {
                    Some(n) if first => &resp.as_bytes()[..n.min(resp.len())],
                    _ => resp.as_bytes(),
                };
                let _ = s.write_all(send);
            }
```

Run: `cargo test --workspace`
Expected: tudo o que já passava continua passando (feeds, status, auth usam o servidor de teste).

- [ ] **Step 2: Testes que falham**

`download/engine.rs`:

```rust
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
```

Em `download/mod.rs`, ao lado dos outros: `pub mod engine;`.

- [ ] **Step 3: Ver falhar**

Run: `cargo test -p launcher-core --lib download::engine`
Expected: não compila (`download_all`, `Options`, `Progress`, `DlError`, `part_path` não existem).

- [ ] **Step 4: Implementar**

`download/engine.rs`, acima dos testes:

```rust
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
```

Notas:
- Se o `reqwest` não entregar os 10 bytes cortados como um pedaço antes do erro, os testes `dropped_connection_*` veem o segundo pedido sem `Range`. Nesse caso, mude só o teste de `resumes_with_range` para cortar com `cut_first(30)` e conferir `bytes=30-`; se nem assim chegar pedaço, diga no relatório em vez de afrouxar o teste.
- `last.done == 38` no primeiro teste: 36 + 2 bytes.

- [ ] **Step 5: Ver passar**

Run: `cargo test -p launcher-core --lib download`
Expected: 21 testes passam (11 + 10).

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/testserver.rs crates/launcher-core/src/download
git commit -m "feat(core): motor de download com retomada e hash na chegada" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Regra de bibliotecas do helios

**Files:**
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod mojang;` depois de `pub mod feeds;`)
- Create: `crates/launcher-core/src/mojang/mod.rs`
- Create: `crates/launcher-core/src/mojang/rules.rs`

- [ ] **Step 1: Testes que falham**

`mojang/rules.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn without_rules_natives_decide() {
        assert!(library_compatible(&json!({}), "windows"));
        assert!(library_compatible(&json!({"natives": null}), "linux"));
        assert!(library_compatible(&json!({"natives": {"windows": "natives-windows"}}), "windows"));
        assert!(!library_compatible(&json!({"natives": {"windows": "natives-windows"}}), "linux"));
    }

    #[test]
    fn first_rule_with_action_and_os_decides() {
        let only_windows = json!({"rules": [{"action": "allow", "os": {"name": "windows"}}]});
        assert!(library_compatible(&only_windows, "windows"));
        assert!(!library_compatible(&only_windows, "linux"));

        // A primeira não tem `os`: pulada. A segunda decide.
        let not_osx = json!({"rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}]});
        assert!(library_compatible(&not_osx, "windows"));
        assert!(!library_compatible(&not_osx, "osx"));

        // Nenhuma regra com `action` e `os`: vale.
        assert!(library_compatible(&json!({"rules": [{"action": "allow"}]}), "linux"));
        // Regras mandam mais que `natives`.
        assert!(library_compatible(&json!({"rules": [], "natives": {"osx": "x"}}), "windows"));
        // `os` sem `name`: allow não bate.
        assert!(!library_compatible(&json!({"rules": [{"action": "allow", "os": {"arch": "x86"}}]}), "windows"));
    }

    #[test]
    fn artifact_or_native_classifier() {
        let plain = json!({"downloads": {"artifact": {"path": "a.jar"}}});
        assert_eq!(library_artifact(&plain, "windows", "x64").unwrap()["path"], "a.jar");

        let native = json!({
            "natives": {"windows": "natives-windows-${arch}"},
            "downloads": {"classifiers": {"natives-windows-64": {"path": "n64.jar"}, "natives-windows-arm64": {"path": "arm.jar"}}}
        });
        assert_eq!(library_artifact(&native, "windows", "x64").unwrap()["path"], "n64.jar");
        assert_eq!(library_artifact(&native, "windows", "arm64").unwrap()["path"], "arm.jar");
        assert_eq!(library_artifact(&native, "linux", "x64"), None);

        let no_artifact = json!({"downloads": {}});
        assert_eq!(library_artifact(&no_artifact, "windows", "x64"), None);
    }

    #[test]
    fn node_names() {
        assert_eq!(super::super::node_arch_of("x86_64"), "x64");
        assert_eq!(super::super::node_arch_of("aarch64"), "arm64");
        assert_eq!(super::super::os_of("macos"), "osx");
        assert_eq!(super::super::os_of("windows"), "windows");
    }
}
```

`mojang/mod.rs`:

```rust
pub mod rules;
```

- [ ] **Step 2: Ver falhar**

Run: `cargo test -p launcher-core --lib mojang`
Expected: não compila.

- [ ] **Step 3: Implementar**

`mojang/rules.rs`, acima dos testes:

```rust
//! Quais bibliotecas do JSON da versão valem neste sistema: cópia de `isLibraryCompatible` do helios
//! (`common/util/MojangUtils.js`) e da escolha do artefato em `MojangIndexProcessor.validateLibraries`.
//! `os.arch` e versão do sistema nas regras são ignorados, como no helios.

use serde_json::Value;

/// `null` do JSON conta como ausente (o `== null` do JS).
fn present(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !v.is_null())
}

/// `validateLibraryRules`: a primeira regra que tem `action` e `os` decide; se nenhuma tem, vale.
fn rules_allow(rules: &[Value], os: &str) -> bool {
    for r in rules {
        let (Some(action), Some(rule_os)) = (present(r.get("action")), present(r.get("os"))) else { continue };
        let matches = rule_os.get("name").and_then(Value::as_str) == Some(os);
        match action.as_str() {
            Some("allow") => return matches,
            Some("disallow") => return !matches,
            _ => {}
        }
    }
    true
}

pub fn library_compatible(lib: &Value, os: &str) -> bool {
    match present(lib.get("rules")) {
        Some(rules) => rules.as_array().is_some_and(|r| rules_allow(r, os)),
        None => present(lib.get("natives")).is_none_or(|n| n.get(os).is_some()),
    }
}

/// O artefato a baixar: `downloads.artifact`, ou o classificador de `natives[os]` com `${arch}` trocado pela
/// arquitetura do Node sem o primeiro "x" (`x64` → `64`). `arch` é o nome do Node (`node_arch`).
pub fn library_artifact<'a>(lib: &'a Value, os: &str, arch: &str) -> Option<&'a Value> {
    if !library_compatible(lib, os) {
        return None;
    }
    let downloads = lib.get("downloads")?;
    match present(lib.get("natives")) {
        None => present(downloads.get("artifact")),
        Some(natives) => {
            // `replace` do JS com texto troca só a primeira ocorrência.
            let key = natives.get(os)?.as_str()?.replacen("${arch}", &arch.replacen('x', "", 1), 1);
            present(downloads.get("classifiers")?.get(&key))
        }
    }
}
```

`mojang/mod.rs`:

```rust
//! Arquivos da Mojang de uma versão (manifesto, JSON da versão, índice e objetos de assets, bibliotecas, cliente,
//! log config), como o `MojangIndexProcessor` do helios. Tudo vai para `common/`.

pub mod rules;

/// Nome do sistema como o helios (`getMojangOS`).
pub fn os_of(rust_os: &str) -> &str {
    match rust_os {
        "macos" => "osx",
        other => other,
    }
}

/// `process.arch` do Node.
pub fn node_arch_of(rust_arch: &str) -> &str {
    match rust_arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

pub fn os() -> &'static str {
    os_of(std::env::consts::OS)
}

pub fn node_arch() -> &'static str {
    node_arch_of(std::env::consts::ARCH)
}
```

E `pub mod mojang;` em `lib.rs` (depois de `pub mod feeds;`).

- [ ] **Step 4: Ver passar**

Run: `cargo test -p launcher-core --lib mojang`
Expected: 4 testes passam.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/lib.rs crates/launcher-core/src/mojang
git commit -m "feat(core): regra de bibliotecas da Mojang igual ao helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Manifesto, JSON da versão, índice de assets e a lista de arquivos

**Files:**
- Create: `crates/launcher-core/src/mojang/index.rs`
- Create: `crates/launcher-core/src/mojang/files.rs`
- Modify: `crates/launcher-core/src/mojang/mod.rs`

- [ ] **Step 1: Testes que falham**

`mojang/index.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve};

    // Formatação de propósito "estranha": o arquivo gravado tem que ter estes bytes, não um JSON re-serializado.
    const VERSION: &str = "{ \"id\" : \"26.3\",\n  \"assetIndex\": {\"id\": \"34\", \"url\": \"URL/idx\", \"sha1\": \"IDXSHA\"} }";
    const INDEX: &str = "{\"objects\": {}}";

    fn version_body(base: &str) -> String {
        VERSION.replace("URL", base).replace("IDXSHA", &hex_of(Algo::Sha1, INDEX.as_bytes()))
    }

    fn manifest(base: &str, version: &str) -> String {
        format!(
            r#"{{"versions": [{{"id": "26.3", "url": "{base}/v", "sha1": "{}"}}]}}"#,
            hex_of(Algo::Sha1, version.as_bytes())
        )
    }

    fn client() -> reqwest::Client {
        crate::download::client("test").unwrap()
    }

    #[tokio::test]
    async fn downloads_version_and_index_keeping_the_raw_bytes() {
        // Cada corpo cita a URL de outro servidor, então cada arquivo tem o seu servidor.
        let idx_srv = serve(&[("/idx", 200, INDEX)]);
        let v = version_body(&idx_srv.base);
        let v_srv = serve(&[("/v", 200, &v)]);
        let m = manifest(&v_srv.base, &v);
        let m_srv = serve(&[("/m", 200, &m)]);

        let dir = tempfile::tempdir().unwrap();
        let common = dir.path();
        let manifest_url = format!("{}/m", m_srv.base);
        let version = load_version(&client(), &manifest_url, common, "26.3").await.unwrap();
        assert_eq!(version["id"], "26.3");
        assert_eq!(std::fs::read_to_string(common.join("versions/26.3/26.3.json")).unwrap(), v);

        let index = load_asset_index(&client(), common, &version).await.unwrap();
        assert!(index["objects"].is_object());
        assert_eq!(std::fs::read_to_string(common.join("assets/indexes/34.json")).unwrap(), INDEX);

        // Segunda vez: o arquivo do disco bate com o sha1, então a versão não é baixada de novo.
        load_version(&client(), &manifest_url, common, "26.3").await.unwrap();
        assert_eq!(v_srv.requests().len(), 1);
        assert_eq!(m_srv.requests().len(), 2);
    }

    #[tokio::test]
    async fn without_manifest_reads_the_local_file_or_fails() {
        let dir = tempfile::tempdir().unwrap();
        let dead = format!("{}/m", dead_base());
        let err = load_version(&client(), &dead, dir.path(), "26.3").await.unwrap_err();
        assert!(err.contains("não existe no disco"), "{err}");

        let p = dir.path().join("versions/26.3/26.3.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"{"id": "26.3"}"#).unwrap();
        assert_eq!(load_version(&client(), &dead, dir.path(), "26.3").await.unwrap()["id"], "26.3");
    }

    #[tokio::test]
    async fn unknown_version_and_wrong_sha_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let srv = serve(&[("/m", 200, r#"{"versions": []}"#)]);
        let err = load_version(&client(), &format!("{}/m", srv.base), dir.path(), "26.3").await.unwrap_err();
        assert_eq!(err, "Versão inválida: 26.3.");

        let srv = serve(&[("/v", 200, "{}")]);
        let m = format!(r#"{{"versions": [{{"id": "26.3", "url": "{}/v", "sha1": "0000"}}]}}"#, srv.base);
        let srv2 = serve(&[("/m", 200, &m)]);
        let err = load_version(&client(), &format!("{}/m", srv2.base), dir.path(), "26.3").await.unwrap_err();
        assert!(err.contains("não confere"), "{err}");
        assert!(!dir.path().join("versions/26.3/26.3.json").exists());
    }
}
```


`mojang/files.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn lists_assets_libraries_client_and_log_config() {
        let common = Path::new("C");
        let version = json!({
            "id": "26.3",
            "downloads": {"client": {"url": "https://x/client.jar", "sha1": "c1", "size": 3}},
            "logging": {"client": {"file": {"id": "client-1.21.2.xml", "url": "https://x/log.xml", "sha1": "l1", "size": 4}}},
            "libraries": [
                {"name": "a", "downloads": {"artifact": {"path": "org/a/a.jar", "url": "https://x/a.jar", "sha1": "a1", "size": 5}}},
                {"name": "w", "rules": [{"action": "allow", "os": {"name": "windows"}}],
                 "downloads": {"artifact": {"path": "org/w/w-natives-windows.jar", "url": "https://x/w.jar", "sha1": "w1"}}},
                {"name": "m", "rules": [{"action": "allow", "os": {"name": "osx"}}],
                 "downloads": {"artifact": {"path": "org/m/m.jar", "url": "https://x/m.jar", "sha1": "m1"}}},
                {"name": "bad", "downloads": {"artifact": {"path": "../../fora.jar", "url": "https://x/f.jar", "sha1": "f1"}}}
            ]
        });
        let index = json!({"objects": {
            "icons/a.png": {"hash": "ab12", "size": 7},
            "icons/b.png": {"hash": "ab12", "size": 7},
            "x": {"hash": "../..", "size": 1}
        }});
        let list = game_assets(common, &version, &index, "windows", "x64", "https://res");
        let got: Vec<(String, String, Option<u64>, String)> = list
            .iter()
            .map(|a| (a.url.clone(), a.path.to_string_lossy().replace('\\', "/"), a.size, a.hash.clone().unwrap().1))
            .collect();
        assert_eq!(
            got,
            vec![
                ("https://res/ab/ab12".into(), "C/assets/objects/ab/ab12".into(), Some(7), "ab12".into()),
                ("https://x/a.jar".into(), "C/libraries/org/a/a.jar".into(), Some(5), "a1".into()),
                ("https://x/w.jar".into(), "C/libraries/org/w/w-natives-windows.jar".into(), None, "w1".into()),
                ("https://x/client.jar".into(), "C/versions/26.3/26.3.jar".into(), Some(3), "c1".into()),
                ("https://x/log.xml".into(), "C/assets/log_configs/client-1.21.2.xml".into(), Some(4), "l1".into()),
            ]
        );
        assert!(list.iter().all(|a| a.hash.as_ref().unwrap().0 == Algo::Sha1));
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `cargo test -p launcher-core --lib mojang`
Expected: não compila.

- [ ] **Step 3: Implementar**

`mojang/index.rs`, acima dos testes:

```rust
//! Manifesto de versões, JSON da versão e índice de assets (`MojangIndexProcessor.loadVersionJson`,
//! `loadAssetIndex`, `loadContentWithRemoteFallback`). Grava em `common/versions/<v>/` e `common/assets/indexes/`.

use crate::download::hash::{hex_of, same, Algo};
use crate::download::safe_join;
use serde_json::Value;
use std::fs;
use std::path::Path;

async fn get_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let res = client.get(url).send().await.map_err(|e| e.to_string())?;
    let res = res.error_for_status().map_err(|e| e.to_string())?;
    Ok(res.bytes().await.map_err(|e| e.to_string())?.to_vec())
}

fn parse(bytes: &[u8], what: &str) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("{what}: JSON inválido ({e})"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Não foi possível gravar {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    fs::write(&tmp, bytes).map_err(fail)?;
    fs::rename(&tmp, path).map_err(fail)
}

/// Usa o arquivo do disco se o sha1 bate; senão baixa, confere e grava.
/// Diferença da 5.x: grava os bytes como vieram (a 5.x regrava o JSON re-serializado, que nunca mais bate).
pub async fn json_with_remote_fallback(client: &reqwest::Client, url: &str, path: &Path, sha1: &str) -> Result<Value, String> {
    if let Ok(local) = fs::read(path) {
        if same(&hex_of(Algo::Sha1, &local), sha1) {
            return parse(&local, &path.display().to_string());
        }
    }
    let bytes = get_bytes(client, url).await?;
    if !same(&hex_of(Algo::Sha1, &bytes), sha1) {
        return Err(format!("O arquivo baixado não confere: {url}."));
    }
    write_atomic(path, &bytes)?;
    parse(&bytes, url)
}

/// Sem manifesto (sem internet), usa o JSON que estiver no disco, sem conferir, como o helios.
pub async fn load_version(client: &reqwest::Client, manifest_url: &str, common: &Path, mc: &str) -> Result<Value, String> {
    let invalid = || format!("Versão inválida: {mc}.");
    let path = safe_join(common, &format!("versions/{mc}/{mc}.json")).ok_or_else(invalid)?;
    let manifest = match get_bytes(client, manifest_url).await.and_then(|b| parse(&b, manifest_url)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[mojang] manifesto de versões: {e}");
            let local = fs::read(&path).map_err(|_| {
                format!("Não foi possível carregar o manifesto de versões e o JSON da versão {mc} não existe no disco.")
            })?;
            return parse(&local, &path.display().to_string());
        }
    };
    let info = manifest["versions"]
        .as_array()
        .and_then(|v| v.iter().find(|x| x["id"].as_str() == Some(mc)))
        .ok_or_else(invalid)?;
    let (Some(url), Some(sha1)) = (info["url"].as_str(), info["sha1"].as_str()) else { return Err(invalid()) };
    json_with_remote_fallback(client, url, &path, sha1).await
}

pub async fn load_asset_index(client: &reqwest::Client, common: &Path, version: &Value) -> Result<Value, String> {
    let ai = &version["assetIndex"];
    let (Some(id), Some(url), Some(sha1)) = (ai["id"].as_str(), ai["url"].as_str(), ai["sha1"].as_str()) else {
        return Err("O JSON da versão não tem índice de assets.".into());
    };
    let path = safe_join(common, &format!("assets/indexes/{id}.json")).ok_or_else(|| format!("Índice de assets inválido: {id}."))?;
    json_with_remote_fallback(client, url, &path, sha1)
        .await
        .map_err(|e| format!("Falha ao baixar o índice de assets {id}: {e}"))
}
```

`mojang/files.rs`, acima dos testes:

```rust
//! A lista de arquivos da versão, na ordem do helios: assets, bibliotecas, cliente, log config.

use super::rules::library_artifact;
use crate::download::hash::Algo;
use crate::download::{safe_join, Asset};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// Arquivo no formato da Mojang (`url`, `sha1`, `size`). Sem url, sem sha1 ou caminho inseguro: fica de fora.
fn file(base: &Path, rel: &str, v: &Value) -> Option<Asset> {
    Some(Asset {
        url: v["url"].as_str()?.to_string(),
        path: safe_join(base, rel)?,
        size: v["size"].as_u64(),
        hash: Some((Algo::Sha1, v["sha1"].as_str()?.to_string())),
    })
}

/// `os` e `arch` como o helios (`super::os()`, `super::node_arch()`). Caminhos repetidos entram uma vez.
pub fn game_assets(common: &Path, version: &Value, index: &Value, os: &str, arch: &str, resources: &str) -> Vec<Asset> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |a: Option<Asset>| {
        if let Some(a) = a {
            if seen.insert(a.path.clone()) {
                out.push(a);
            }
        }
    };

    let objects = common.join("assets").join("objects");
    for o in index["objects"].as_object().into_iter().flat_map(|m| m.values()) {
        let hash = o["hash"].as_str().filter(|h| h.len() > 2 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        push(hash.and_then(|h| {
            Some(Asset {
                url: format!("{resources}/{}/{h}", &h[..2]),
                path: safe_join(&objects, &format!("{}/{h}", &h[..2]))?,
                size: o["size"].as_u64(),
                hash: Some((Algo::Sha1, h.to_string())),
            })
        }));
    }

    let libraries = common.join("libraries");
    for lib in version["libraries"].as_array().into_iter().flatten() {
        push(library_artifact(lib, os, arch).and_then(|art| file(&libraries, art["path"].as_str()?, art)));
    }

    if let Some(id) = version["id"].as_str() {
        push(file(&common.join("versions"), &format!("{id}/{id}.jar"), &version["downloads"]["client"]));
    }

    let log = &version["logging"]["client"]["file"];
    if let Some(id) = log["id"].as_str() {
        push(file(&common.join("assets").join("log_configs"), id, log));
    }
    out
}
```

Em `mojang/mod.rs`: `pub mod files; pub mod index;` ao lado de `pub mod rules;`, e no fim:

```rust
use crate::download::Asset;
use std::path::Path;

pub const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const RESOURCES: &str = "https://resources.download.minecraft.net";

/// Endereços da Mojang; os testes trocam por um servidor local.
pub struct Endpoints {
    pub manifest: String,
    pub resources: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints { manifest: VERSION_MANIFEST.into(), resources: RESOURCES.into() }
    }
}

/// Manifesto → JSON da versão → índice de assets → lista de arquivos. Grava só os dois JSON em `common/`.
pub async fn assets(client: &reqwest::Client, ep: &Endpoints, common: &Path, mc: &str, os: &str, arch: &str) -> Result<Vec<Asset>, String> {
    let version = index::load_version(client, &ep.manifest, common, mc).await?;
    let idx = index::load_asset_index(client, common, &version).await?;
    Ok(files::game_assets(common, &version, &idx, os, arch, &ep.resources))
}
```

- [ ] **Step 4: Ver passar**

Run: `cargo test -p launcher-core --lib mojang`
Expected: 8 testes passam (4 + 3 + 1).

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/mojang
git commit -m "feat(core): lista dos arquivos da Mojang de uma versão" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Exemplo que instala numa pasta de teste

**Files:**
- Create: `crates/launcher-core/examples/mojang.rs`

- [ ] **Step 1: Escrever**

```rust
//! Instala os arquivos da Mojang de uma versão numa pasta de dados de TESTE e mede o tempo.
//! Uso: cargo run -p launcher-core --release --example mojang -- <pasta-de-dados> <versão> [--full] [--list-libs]
//! `--full` refaz todos os hashes (como "Verificar arquivos"); sem ele usa o cache (como Jogar).
//! `--list-libs` só imprime os caminhos das bibliotecas escolhidas (para comparar com o helios).

use launcher_core::download::{self, cache::VerifyCache, engine, verify};
use launcher_core::mojang;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(data), Some(mc)) = (args.first(), args.get(1)) else {
        return Err("uso: mojang <pasta-de-dados> <versão> [--full] [--list-libs]".into());
    };
    let data = PathBuf::from(data);
    // Fase 3: a pasta da 5.x só recebe gravação depois da conferência hash a hash.
    if data.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".OblyviumLauncher")) {
        return Err("recusado: use uma pasta de teste, não a .OblyviumLauncher".into());
    }
    let common = data.join("common");
    let client = download::client("fase3a")?;
    let list = mojang::assets(&client, &mojang::Endpoints::default(), &common, mc, mojang::os(), mojang::node_arch()).await?;

    if args.iter().any(|a| a == "--list-libs") {
        let libs = common.join("libraries");
        for a in &list {
            if let Ok(rel) = a.path.strip_prefix(&libs) {
                println!("{}", rel.to_string_lossy().replace('\\', "/"));
            }
        }
        return Ok(());
    }

    let cache_path = data.join("verify-cache.json");
    let cache = Mutex::new(VerifyCache::load(&cache_path));
    let mode = if args.iter().any(|a| a == "--full") { verify::Mode::Full } else { verify::Mode::Quick };
    let t = Instant::now();
    let bad = verify::invalid(&list, mode, &cache, &|_, _| {});
    println!("conferidos {} arquivos em {:.2?} ({mode:?}): {} a baixar", list.len(), t.elapsed(), bad.len());

    let t = Instant::now();
    let cancel = AtomicBool::new(false);
    engine::download_all(&client, &bad, &engine::Options::default(), &cancel, &|_| {})
        .await
        .map_err(|e| e.to_string())?;
    let bytes: u64 = bad.iter().filter_map(|a| a.size).sum();
    let secs = t.elapsed().as_secs_f64().max(0.001);
    println!("baixados {} arquivos, {:.1} MB em {:.1} s ({:.1} MB/s)", bad.len(), bytes as f64 / 1e6, secs, bytes as f64 / 1e6 / secs);

    // Confere de novo o que acabou de chegar; isso também põe os arquivos no cache.
    let again = verify::invalid(&bad, verify::Mode::Full, &cache, &|_, _| {});
    if !again.is_empty() {
        return Err(format!("{} arquivos não conferem depois do download", again.len()));
    }
    cache.into_inner().map_err(|e| e.to_string())?.save(&cache_path).map_err(|e| e.to_string())
}
```

- [ ] **Step 2: Compilar e conferir a recusa**

Run: `cargo build -p launcher-core --example mojang`
Expected: compila.

Run: `cargo run -p launcher-core --example mojang -- "C:/x/.OblyviumLauncher" 26.3`
Expected: sai com `recusado: use uma pasta de teste, não a .OblyviumLauncher` e não cria nada.

- [ ] **Step 3: Commit**

```bash
git add crates/launcher-core/examples/mojang.rs
git commit -m "feat(core): exemplo que instala os arquivos da Mojang numa pasta de teste" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Verificação

- [ ] **Step 1: Testes e lint**

Run: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`
Expected: tudo passa.

- [ ] **Step 2: Retrato da pasta de dados antes**

```powershell
Get-ChildItem "$env:APPDATA\.OblyviumLauncher" -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTime -Maximum | Select-Object Count, Maximum
```

- [ ] **Step 3: Instalação limpa numa pasta de teste**

```powershell
$t = "$env:TEMP\oblyvium-fase3a"
cargo run -p launcher-core --release --example mojang -- $t 26.3
cargo run -p launcher-core --release --example mojang -- $t 26.3
cargo run -p launcher-core --release --example mojang -- $t 26.3 --full
```

Expected: a primeira baixa tudo e mostra MB/s; a segunda confere com o cache e baixa 0; a terceira refaz todos os hashes e baixa 0. Anotar os três tempos.

- [ ] **Step 4: Mesmas bibliotecas que o helios**

Salvar em `%TEMP%\fase3a-libs.cjs` (fora do repositório):

```js
// Bibliotecas que o helios escolhe para o JSON da versão dado, neste sistema.
const path = require('path')
const { isLibraryCompatible, getMojangOS } = require(path.resolve(process.argv[2], 'node_modules/helios-core/dist/common/util/MojangUtils.js'))
const v = require(path.resolve(process.argv[3]))
for (const lib of v.libraries) {
  if (!isLibraryCompatible(lib.rules, lib.natives)) continue
  const art = lib.natives == null
    ? lib.downloads.artifact
    : lib.downloads.classifiers[lib.natives[getMojangOS()].replace('${arch}', process.arch.replace('x', ''))]
  console.log(art.path)
}
```

```powershell
node "$env:TEMP\fase3a-libs.cjs" . "$t\common\versions\26.3\26.3.json" | Sort-Object > "$env:TEMP\libs-helios.txt"
cargo run -p launcher-core --release --example mojang -- $t 26.3 --list-libs | Sort-Object > "$env:TEMP\libs-rust.txt"
Compare-Object (Get-Content "$env:TEMP\libs-helios.txt") (Get-Content "$env:TEMP\libs-rust.txt")
```

Expected: `Compare-Object` não imprime nada.

- [ ] **Step 5: Mesmos bytes que a 5.x (só lendo a `.OblyviumLauncher`)**

Salvar em `%TEMP%\fase3a-diff.py`:

```python
# Compara cada arquivo de <teste>/common com o mesmo caminho em <real>/common, por sha256. Só lê.
import hashlib, os, sys

test, real = sys.argv[1], sys.argv[2]

def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()

same = diff = missing = 0
for root, _, files in os.walk(test):
    for name in files:
        p = os.path.join(root, name)
        rel = os.path.relpath(p, test)
        q = os.path.join(real, rel)
        if not os.path.exists(q):
            missing += 1
            print('falta na 5.x:', rel)
        elif sha(p) != sha(q):
            diff += 1
            print('diferente:', rel)
        else:
            same += 1
print(f'iguais {same}, diferentes {diff}, faltando na 5.x {missing}')
```

```powershell
python -I "$env:TEMP\fase3a-diff.py" "$t\common" "$env:APPDATA\.OblyviumLauncher\common"
```

Expected: só dois "diferente": `versions\26.3\26.3.json` e `assets\indexes\34.json` (a 5.x regrava re-serializado; o Rust guarda os bytes da Mojang, que batem com o sha1 do manifesto). Nenhum "falta na 5.x". Se aparecer algo além disso, parar e investigar antes de seguir.

- [ ] **Step 6: Retrato depois e limpeza**

Mesmo comando do Step 2: `Count` e `Maximum` iguais. Depois:

```powershell
Remove-Item -Recurse -Force "$env:TEMP\oblyvium-fase3a", "$env:TEMP\fase3a-libs.cjs", "$env:TEMP\fase3a-diff.py", "$env:TEMP\libs-helios.txt", "$env:TEMP\libs-rust.txt"
```

- [ ] **Step 7: Registrar o resultado**

No fim de `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`:

```markdown
## Fase 3a (motor de download e arquivos da Mojang)

- `cargo test --workspace`: <N> passaram; clippy sem avisos.
- Instalação limpa dos arquivos da Mojang da 26.3 numa pasta de teste: <arquivos>, <MB> em <s> (<MB/s>).
  Conferência com cache (Jogar): <tempo>. Conferência completa ("Verificar arquivos"): <tempo>.
- Bibliotecas: a lista do Rust é igual à do helios (`isLibraryCompatible` rodado no Node sobre o mesmo JSON).
- Bytes: <iguais> arquivos iguais aos da `.OblyviumLauncher`; só `versions/26.3/26.3.json` e `assets/indexes/34.json`
  diferem (a 5.x regrava re-serializado; o Rust guarda os bytes da Mojang).
- Pasta de dados: mesma contagem e mesma data de alteração antes e depois (só leitura).
- Diferenças da 5.x de propósito: `.part` + hash antes de trocar o arquivo; JSON da Mojang com os bytes originais;
  hash sem diferenciar maiúsculas; assets repetidos baixados uma vez; caminho remoto com `..` ignorado.
```

```bash
git add docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md
git commit -m "docs: resultado da Fase 3a" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
