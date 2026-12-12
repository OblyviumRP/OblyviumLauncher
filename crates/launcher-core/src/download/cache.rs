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
    mtime_ns: u64,
    hash: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct VerifyCache {
    entries: HashMap<String, Entry>,
    #[serde(skip)]
    dirty: bool,
}

fn stamp(meta: &Metadata) -> Option<(u64, u64)> {
    let ns = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), u64::try_from(ns).ok()?))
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
        let (Some(e), Some((size, mtime_ns))) = (self.entries.get(&key(file)), stamp(meta)) else {
            return false;
        };
        e.size == size && e.mtime_ns == mtime_ns && e.hash.eq_ignore_ascii_case(hash)
    }

    pub fn record(&mut self, file: &Path, meta: &Metadata, hash: &str) {
        let Some((size, mtime_ns)) = stamp(meta) else { return };
        let e = Entry { size, mtime_ns, hash: hash.to_ascii_lowercase() };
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

    /// Esquece tudo dentro de `dir` (o Reparar): o próximo uso refaz esses hashes. Compara por componente de caminho.
    pub fn forget_under(&mut self, dir: &Path) {
        let before = self.entries.len();
        self.entries.retain(|k, _| !Path::new(k).starts_with(dir));
        self.dirty |= self.entries.len() != before;
    }

    /// Grava só se mudou, por arquivo temporário + rename.
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Nome por processo: dois launchers gravando juntos não misturam o temporário.
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(self).map_err(io::Error::other)?)?;
        fs::rename(&tmp, path)?;
        self.dirty = false;
        Ok(())
    }
}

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
    fn forget_under_drops_only_entries_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["a/sub", "b", "ab"] {
            fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let mut c = VerifyCache::default();
        let files: Vec<_> = ["a/x.jar", "a/sub/y.jar", "b/z.jar", "ab/w.jar"].iter().map(|n| file(dir.path(), n, b"abc")).collect();
        for (p, m) in &files {
            c.record(p, m, "h");
        }
        c.forget_under(&dir.path().join("a"));
        let hits: Vec<bool> = files.iter().map(|(p, m)| c.hit(p, m, "h")).collect();
        assert_eq!(hits, [false, false, true, true], "ab/ não é a/");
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
