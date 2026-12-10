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
            let local = fs::read(&path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    format!("Não foi possível carregar o manifesto de versões e o JSON da versão {mc} não existe no disco.")
                }
                _ => format!("Não foi possível ler {}: {e}", path.display()),
            })?;
            return parse(&local, &path.display().to_string());
        }
    };
    let info = manifest["versions"]
        .as_array()
        .and_then(|v| v.iter().find(|x| x["id"].as_str() == Some(mc)))
        .ok_or_else(invalid)?;
    let (Some(url), Some(sha1)) = (info["url"].as_str(), info["sha1"].as_str()) else { return Err(invalid()) };
    json_with_remote_fallback(client, url, &path, sha1)
        .await
        .map_err(|e| format!("Falha ao baixar o JSON da versão {mc}: {e}"))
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
