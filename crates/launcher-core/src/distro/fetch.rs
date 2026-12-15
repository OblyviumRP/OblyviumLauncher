//! Busca a distribuição (distromanager.js com o DistributionAPI do helios): o servidor primeiro e, se ele
//! falhar, a última cópia boa. A cópia fica na pasta do launcher em Tauri, nunca na pasta de dados.

use super::Distribution;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub const REMOTE_URL: &str = "https://launcher.oblyvium.com.br/distribution.json";
/// Mensagem nova (a 5.x só mostrava o erro cru) quando não há distribuição nenhuma.
pub const LOAD_ERROR: &str = "Não foi possível carregar a lista de servidores. Verifique a conexão e abra o launcher de novo.";
const FILE: &str = "distribution.json";

async fn pull_remote(url: &str) -> Result<Value, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(crate::download::redirects()).build().map_err(|e| e.to_string())?;
    let res = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn pull_local(dir: &Path) -> Option<Distribution> {
    let bytes = std::fs::read(dir.join(FILE)).ok()?;
    Distribution::parse(serde_json::from_slice(&bytes).ok()?).ok()
}

/// `.tmp` e troca, para uma queda no meio não estragar a cópia boa.
fn write_local(dir: &Path, raw: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("distribution.json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, &serde_json::to_vec(raw)?)?;
    f.sync_all()?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// A distribuição do servidor (gravando a cópia em `dir`) ou, sem ele, a cópia; `None` sem nenhuma das duas.
pub async fn load(url: &str, dir: &Path) -> Option<Distribution> {
    match pull_remote(url).await.and_then(Distribution::parse) {
        Ok(d) => {
            if let Err(e) = write_local(dir, &d.raw) {
                eprintln!("[distro] não gravou a cópia local: {e}");
            }
            Some(d)
        }
        Err(e) => {
            eprintln!("[distro] servidor falhou, usando a cópia local: {e}");
            pull_local(dir)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const GOOD: &str = r#"{"servers":[{"id":"rp"}]}"#;
    const CACHED: &str = r#"{"servers":[{"id":"cache"}]}"#;

    /// Servidor HTTP de uma resposta só, em 127.0.0.1.
    fn serve(status: u16, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/distribution.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                // Lê o pedido até a linha em branco que fecha os cabeçalhos.
                let mut reader = BufReader::new(&s);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    line.clear();
                }
                drop(reader);
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        url
    }

    /// Porta que ninguém escuta.
    fn dead_url() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/distribution.json", listener.local_addr().unwrap())
    }

    fn with_cache() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("distribution.json"), CACHED).unwrap();
        dir
    }

    #[tokio::test]
    async fn remote_distribution_is_used_and_cached() {
        let dir = tempfile::tempdir().unwrap();
        let d = load(&serve(200, GOOD), dir.path()).await.unwrap();
        assert_eq!(d.servers[0].id(), "rp");
        let saved: Value = serde_json::from_slice(&std::fs::read(dir.path().join("distribution.json")).unwrap()).unwrap();
        assert_eq!(saved, serde_json::from_str::<Value>(GOOD).unwrap());
    }

    #[tokio::test]
    async fn http_error_falls_back_to_the_cached_copy() {
        let dir = with_cache();
        assert_eq!(load(&serve(500, "erro"), dir.path()).await.unwrap().servers[0].id(), "cache");
    }

    #[tokio::test]
    async fn broken_json_falls_back_to_the_cached_copy() {
        let dir = with_cache();
        assert_eq!(load(&serve(200, "{ quebrado"), dir.path()).await.unwrap().servers[0].id(), "cache");
        assert_eq!(std::fs::read_to_string(dir.path().join("distribution.json")).unwrap(), CACHED, "a cópia boa fica");
    }

    #[tokio::test]
    async fn no_server_and_no_copy_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(&dead_url(), dir.path()).await.is_none());
    }
}
