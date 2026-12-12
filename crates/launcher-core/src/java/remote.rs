//! Onde baixar o JDK (`JavaGuard.js`: latestOpenJDK, latestAdoptium, latestCorretto).

use crate::download::hash::Algo;
use serde_json::Value;

pub struct Endpoints {
    /// Termina em `/`; o pedido é `<adoptium><major>/hotspot?vendor=eclipse`.
    pub adoptium: String,
    /// Termina em `/`; `latest/<arquivo>` e `latest_checksum/<arquivo>`.
    pub corretto: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints { adoptium: "https://api.adoptium.net/v3/assets/latest/".into(), corretto: "https://corretto.aws/downloads/".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jdk {
    pub url: String,
    pub size: Option<u64>,
    /// Nome do arquivo (`OpenJDK25U-jdk_x64_windows_hotspot_25.0.4.1_1.zip`), gravado em `runtime/<arch>`.
    pub name: String,
    /// `None`: basta existir, como no helios.
    pub hash: Option<(Algo, String)>,
}

/// Fora de ARM, x64 (o helios também baixa x64 para qualquer outra arquitetura).
fn jdk_arch(arch: &str) -> &'static str {
    if arch == "arm64" {
        "aarch64"
    } else {
        "x64"
    }
}

/// A entrada `jdk` do sistema e da arquitetura na lista do Adoptium.
pub fn pick_adoptium(list: &Value, major: u64, os: &str, arch: &str) -> Option<Jdk> {
    let os = match os {
        "windows" => "windows",
        "macos" => "mac",
        other => other,
    };
    let e = list.as_array()?.iter().find(|e| {
        e["version"]["major"].as_u64() == Some(major)
            && e["binary"]["os"] == os
            && e["binary"]["image_type"] == "jdk"
            && e["binary"]["architecture"] == jdk_arch(arch)
    })?;
    let p = &e["binary"]["package"];
    Some(Jdk {
        url: p["link"].as_str()?.to_string(),
        size: p["size"].as_u64(),
        name: p["name"].as_str()?.to_string(),
        hash: p["checksum"].as_str().filter(|h| !h.is_empty()).map(|h| (Algo::Sha256, h.to_string())),
    })
}

pub fn corretto_name(major: u64, os: &str, arch: &str) -> String {
    let (os, ext) = match os {
        "windows" => ("windows", "zip"),
        "macos" => ("macos", "tar.gz"),
        other => (other, "tar.gz"),
    };
    format!("amazon-corretto-{major}-{}-{os}-jdk.{ext}", jdk_arch(arch))
}

/// `distribution`: `TEMURIN` (Adoptium), `CORRETTO`, ou vazio (Corretto no macOS, Adoptium no resto).
/// `Ok(None)` se não achou ou a rede falhou (a 5.x mostra "Falha ao encontrar uma distribuição OpenJDK.").
pub async fn latest(client: &reqwest::Client, ep: &Endpoints, major: u64, distribution: &str, os: &str, arch: &str) -> Result<Option<Jdk>, String> {
    let corretto = match distribution {
        "" => os == "macos",
        "TEMURIN" => false,
        "CORRETTO" => true,
        other => return Err(format!("Unknown distribution '{other}'")),
    };
    let found = if corretto { latest_corretto(client, ep, major, os, arch).await } else { latest_adoptium(client, ep, major, os, arch).await };
    Ok(found.inspect_err(|e| eprintln!("[java] não achou o JDK {major}: {e}")).ok().flatten())
}

async fn latest_adoptium(client: &reqwest::Client, ep: &Endpoints, major: u64, os: &str, arch: &str) -> Result<Option<Jdk>, reqwest::Error> {
    let url = format!("{}{major}/hotspot?vendor=eclipse", ep.adoptium);
    let list: Value = client.get(url).send().await?.error_for_status()?.json().await?;
    Ok(pick_adoptium(&list, major, os, arch))
}

async fn latest_corretto(client: &reqwest::Client, ep: &Endpoints, major: u64, os: &str, arch: &str) -> Result<Option<Jdk>, reqwest::Error> {
    let name = corretto_name(major, os, arch);
    let url = format!("{}latest/{name}", ep.corretto);
    let head = client.head(&url).send().await?.error_for_status()?;
    let size = head.headers().get(reqwest::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let md5 = client.get(format!("{}latest_checksum/{name}", ep.corretto)).send().await?.error_for_status()?.text().await?;
    Ok(Some(Jdk { url, size, name, hash: Some((Algo::Md5, md5.trim().to_string())) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::client;
    use crate::testserver::{serve, serve_routes, Route};
    use serde_json::json;

    fn entry(major: u64, os: &str, image: &str, arch: &str, name: &str) -> Value {
        json!({ "version": { "major": major }, "binary": { "os": os, "image_type": image, "architecture": arch,
            "package": { "link": format!("https://x/{name}"), "size": 10, "name": name, "checksum": "ab" } } })
    }

    fn list() -> Value {
        json!([
            entry(25, "windows", "jre", "x64", "jre.zip"),
            entry(25, "windows", "jdk", "aarch64", "arm.zip"),
            entry(25, "linux", "jdk", "x64", "linux.tar.gz"),
            entry(21, "windows", "jdk", "x64", "jdk21.zip"),
            entry(25, "windows", "jdk", "x64", "jdk25.zip"),
            entry(25, "mac", "jdk", "aarch64", "mac.tar.gz")
        ])
    }

    #[test]
    fn adoptium_entry_is_the_jdk_of_this_system() {
        let j = pick_adoptium(&list(), 25, "windows", "x64").unwrap();
        assert_eq!(j, Jdk { url: "https://x/jdk25.zip".into(), size: Some(10), name: "jdk25.zip".into(), hash: Some((Algo::Sha256, "ab".into())) });
        assert_eq!(pick_adoptium(&list(), 25, "windows", "arm64").unwrap().name, "arm.zip");
        assert_eq!(pick_adoptium(&list(), 25, "macos", "arm64").unwrap().name, "mac.tar.gz");
        assert_eq!(pick_adoptium(&list(), 25, "macos", "x64"), None);
        assert_eq!(pick_adoptium(&json!({}), 25, "windows", "x64"), None);
    }

    #[test]
    fn corretto_file_names() {
        assert_eq!(corretto_name(25, "windows", "x64"), "amazon-corretto-25-x64-windows-jdk.zip");
        assert_eq!(corretto_name(25, "macos", "arm64"), "amazon-corretto-25-aarch64-macos-jdk.tar.gz");
        assert_eq!(corretto_name(21, "linux", "x64"), "amazon-corretto-21-x64-linux-jdk.tar.gz");
    }

    fn ep(base: &str) -> Endpoints {
        Endpoints { adoptium: format!("{base}/"), corretto: format!("{base}/") }
    }

    #[tokio::test]
    async fn temurin_comes_from_adoptium() {
        let srv = serve(&[("/25/hotspot", 200, &list().to_string())]);
        let got = latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await.unwrap();
        assert_eq!(got.unwrap().name, "jdk25.zip");
        assert_eq!(srv.requests()[0].path, "/25/hotspot");
    }

    #[tokio::test]
    async fn adoptium_failure_or_empty_list_is_none() {
        let srv = serve(&[("/25/hotspot", 500, "")]);
        assert_eq!(latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await, Ok(None));
        let srv = serve(&[("/25/hotspot", 200, "[]")]);
        assert_eq!(latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await, Ok(None));
    }

    #[tokio::test]
    async fn corretto_size_comes_from_head_and_md5_from_the_checksum_url() {
        let name = "amazon-corretto-25-x64-windows-jdk.zip";
        let srv = serve_routes(vec![
            Route::new(&format!("/latest/{name}"), 200, "12345678"),
            Route::new(&format!("/latest_checksum/{name}"), 200, "abc\n"),
        ]);
        let got = latest(&client("teste").unwrap(), &ep(&srv.base), 25, "CORRETTO", "windows", "x64").await.unwrap().unwrap();
        assert_eq!(got, Jdk { url: format!("{}/latest/{name}", srv.base), size: Some(8), name: name.into(), hash: Some((Algo::Md5, "abc".into())) });
    }

    #[tokio::test]
    async fn no_distribution_means_corretto_on_mac_and_unknown_is_an_error() {
        let srv = serve(&[]);
        let c = client("teste").unwrap();
        assert_eq!(latest(&c, &ep(&srv.base), 25, "", "macos", "arm64").await, Ok(None));
        assert!(srv.requests()[0].path.starts_with("/latest/amazon-corretto-25-aarch64-macos"));
        assert_eq!(latest(&c, &ep(&srv.base), 25, "ZULU", "windows", "x64").await, Err("Unknown distribution 'ZULU'".into()));
    }
}
