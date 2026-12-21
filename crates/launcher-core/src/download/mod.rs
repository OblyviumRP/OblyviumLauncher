//! Motor de download da Fase 3: hash conferido enquanto o arquivo chega, `.part` + rename, retomada por `Range`,
//! fila com limite fixo e verificação em paralelo com cache. Grava só nos caminhos que recebe.

pub mod cache;
pub mod engine;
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

/// Avisos para a interface enquanto um servidor é preparado.
pub struct Events<'a> {
    /// Frase curta em pt-BR ("Baixando arquivos..").
    pub status: &'a (dyn Fn(&str) + Sync),
    pub progress: &'a (dyn Fn(engine::Progress) + Sync),
}

/// Grava inteiro num `.part` ao lado e troca pelo final (quem lê nunca vê o arquivo pela metade).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_io(path, bytes).map_err(|e| format!("Não foi possível gravar {}: {e}", path.display()))
}

/// Igual ao `write_atomic`, mas guarda o `io::Error` (quem mostra a causa ao jogador precisa do `ErrorKind`).
pub fn write_atomic_io(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    // sync_all antes do rename: uma queda de energia não pode deixar o arquivo final vazio.
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// Junta um caminho relativo vindo de JSON remoto. Recusa vazio, absoluto, `..` e letra de disco.
pub fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    let mut any = false;
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(p) if windows_safe(&p.to_string_lossy()) => {
                out.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

/// Nomes que o Windows trata de outro jeito (fluxo alternativo, dispositivo, ponto ou espaço no fim) e que fariam o
/// download falhar ou cair em outro lugar: ficam de fora em todos os sistemas, para a lista ser a mesma.
fn windows_safe(name: &str) -> bool {
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = RESERVED.contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    !name.contains(':') && !name.chars().any(char::is_control) && !name.ends_with(['.', ' ']) && !device
}

/// Redirecionamentos de quem baixa arquivo ou lista: depois de um endereço https, só outro https de um site.
/// O GitHub e o GitLab mandam para outro domínio, então a lista de sites vale só para o primeiro endereço.
pub fn redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() >= 10 {
            return a.error("redirecionamentos demais");
        }
        if a.previous().iter().all(|from| redirect_ok(from, a.url())) {
            a.follow()
        } else {
            a.error("redirecionamento para um endereço não permitido")
        }
    })
}

/// shortcut: não confere o IP de um nome que aponta para a rede local; conferir no DNS se isso virar problema.
fn redirect_ok(from: &url::Url, to: &url::Url) -> bool {
    let site = matches!(to.host(), Some(url::Host::Domain(d)) if d != "localhost" && !d.ends_with(".localhost") && !d.ends_with(".local"));
    from.scheme() != "https" || (to.scheme() == "https" && site)
}

/// Cliente dos downloads: sem prazo total (arquivos grandes), mas com prazo para conectar e entre pedaços.
pub fn client(version: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirects())
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn https_only_redirects_to_another_https_site() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let gh = u("https://github.com/a/b/releases/download/1/x.jar");
        assert!(redirect_ok(&gh, &u("https://release-assets.githubusercontent.com/x")));
        for bad in ["http://github.com/x", "https://127.0.0.1/x", "https://192.168.0.1/x", "https://[::1]/x", "https://localhost/x", "https://nas.local/x", "file:///c:/x"] {
            assert!(!redirect_ok(&gh, &u(bad)), "{bad}");
        }
        // Os testes usam http em 127.0.0.1.
        assert!(redirect_ok(&u("http://127.0.0.1:1/a"), &u("http://127.0.0.1:1/b")));
    }

    #[test]
    fn write_atomic_io_keeps_the_error_kind() {
        let dir = tempfile::tempdir().unwrap();
        // Trocar um arquivo por uma pasta: no Windows é acesso negado (PermissionDenied), nunca `Other`.
        std::fs::create_dir(dir.path().join("options.txt")).unwrap();
        let e = write_atomic_io(&dir.path().join("options.txt"), b"x").unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::Other);
        if cfg!(windows) {
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
        }
        assert!(write_atomic(&dir.path().join("options.txt"), b"x").unwrap_err().starts_with("Não foi possível gravar"));
    }

    #[test]
    fn safe_join_accepts_relative_paths() {
        let base = Path::new("base");
        assert_eq!(safe_join(base, "a/b.jar"), Some(base.join("a").join("b.jar")));
        assert_eq!(safe_join(base, "./a"), Some(base.join("a")));
    }

    #[test]
    fn safe_join_rejects_escapes() {
        let base = Path::new("base");
        for bad in ["", ".", "../x", "a/../../x", "/etc/passwd", "a/b.jar:ads", "CON", "a/nul.txt", "a/com1", "a/b.", "a/b ", "a/\u{1}b"] {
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
