//! Motor de download da Fase 3: hash conferido enquanto o arquivo chega, `.part` + rename, retomada por `Range`,
//! fila com limite fixo e verificação em paralelo com cache. Grava só nos caminhos que recebe.

pub mod cache;
pub mod hash;
pub mod verify;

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
        // No Linux/macOS estes sÃ£o nomes normais de arquivo.
        if cfg!(windows) {
            for bad in ["C:/Windows/x", "C:x", "\\\\srv\\share\\x"] {
                assert_eq!(safe_join(base, bad), None, "{bad}");
            }
        }
    }
}
