//! Baixar e abrir o JDK (`launchservice.js`: fetchJava; `JavaGuard.js`: extractJdk).

use super::probe::exec_from_root;
use super::remote::{self, Endpoints};
use super::runtime_dir;
use crate::distro::java::JavaOptions;
use crate::download::engine::{self, DlError};
use crate::download::{safe_join, Asset, Events};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::atomic::AtomicBool;

pub const NOT_FOUND: &str = "Falha ao encontrar uma distribuição OpenJDK.";
pub const CORRUPTED: &str = "O JDK baixado possui hash inválido, o arquivo pode estar corrompido.";

/// Um nome vindo da rede como item direto de `dir`.
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    safe_join(dir, name).filter(|p| p.parent() == Some(dir))
}

/// Baixa o JDK do servidor (o maior sugerido e a distribuição da `java`) para `<dados>/runtime/<arch>` e
/// devolve o executável. Quem chama grava com `Config::set_java_executable`.
#[allow(clippy::too_many_arguments)]
pub async fn install(
    client: &reqwest::Client,
    ep: &Endpoints,
    java: &JavaOptions,
    data: &Path,
    os: &str,
    arch: &str,
    cancel: &AtomicBool,
    ev: &Events<'_>,
) -> Result<String, String> {
    let major = java.suggested_major;
    (ev.status)("Preparando Download do Java..");
    let jdk = remote::latest(client, ep, major, &java.distribution, os, arch).await?.ok_or(NOT_FOUND)?;
    let dir = runtime_dir(data, arch);
    let archive = child(&dir, &jdk.name).ok_or_else(|| format!("Nome de arquivo do JDK inválido: {}", jdk.name))?;
    let asset = Asset { url: jdk.url, path: archive.clone(), size: jdk.size, hash: jdk.hash };
    (ev.status)(&format!("Baixando Java {major}"));
    let opts = engine::Options { concurrency: 1, ..engine::Options::default() };
    match engine::download_all(client, slice::from_ref(&asset), &opts, cancel, ev.progress).await {
        Ok(()) => {}
        Err(DlError::Hash { .. }) => return Err(CORRUPTED.into()),
        Err(e) => return Err(e.to_string()),
    }
    (ev.status)("Extraindo Java");
    // shortcut: extrai na thread do runtime (~300 MB, alguns segundos); trocar por spawn_blocking quando o
    // comando do Tauri chamar isto.
    let root = extract(&archive, &dir).map_err(|e| format!("Falha ao extrair o Java: {e}"))?;
    let exec = exec_from_root(&root, os);
    if !exec.exists() {
        return Err(format!("O Java extraído não tem {}", exec.display()));
    }
    (ev.status)("Java Instalado!");
    Ok(exec.to_string_lossy().into_owned())
}

/// Abre o arquivo numa pasta temporária ao lado e põe a pasta de cima dele em `dir`, no lugar de uma de mesmo
/// nome (que não passou na conferência, senão o Java não seria baixado): a velha só é apagada depois que a nova
/// entrou, e volta se a troca falhar. Apaga o arquivo e a temporária no fim, dando certo ou não. Devolve a pasta
/// do JDK.
fn extract(archive: &Path, dir: &Path) -> io::Result<PathBuf> {
    let name = archive.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = dir.join(format!(".{name}.extraindo"));
    let _ = fs::remove_dir_all(&tmp);
    let result = unpack(archive, &tmp, name.ends_with("zip")).and_then(|top| {
        let target = child(dir, &top).ok_or_else(|| io::Error::other(format!("pasta inválida no arquivo do JDK: {top}")))?;
        let old = dir.join(format!(".{top}.velho"));
        let _ = fs::remove_dir_all(&old);
        let had_old = target.exists();
        if had_old {
            rename_retrying(&target, &old)?;
        }
        if let Err(e) = rename_retrying(&tmp.join(&top), &target) {
            if had_old {
                let _ = fs::rename(&old, &target);
            }
            return Err(e);
        }
        let _ = fs::remove_dir_all(&old);
        Ok(target)
    });
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_file(archive);
    result
}

/// Logo depois de extrair, o antivírus do Windows ainda segura arquivos da pasta nova e o rename dá acesso negado
/// por um instante (o motor de download repete pelo mesmo motivo).
fn rename_retrying(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            other => return other,
        }
    }
}

/// Extrai em `into` e devolve a pasta de cima do primeiro item (`jdk-25.0.4.1+1`), como o `extractJdk` da 5.x.
fn unpack(archive: &Path, into: &Path, is_zip: bool) -> io::Result<String> {
    fs::create_dir_all(into)?;
    let file = fs::File::open(archive)?;
    let first: Option<String> = if is_zip {
        let mut z = zip::ZipArchive::new(file).map_err(io::Error::other)?;
        let first = z.name_for_index(0).and_then(|r| r.ok()).map(|s| s.to_string());
        z.extract(into).map_err(io::Error::other)?;
        first
    } else {
        let mut t = tar::Archive::new(flate2::read::GzDecoder::new(file));
        let mut first = None;
        for entry in t.entries()? {
            let mut entry = entry?;
            if first.is_none() {
                first = Some(entry.path()?.to_string_lossy().into_owned());
            }
            entry.unpack_in(into)?;
        }
        first
    };
    first
        .as_deref()
        .and_then(|f| f.split(['/', '\\']).find(|c| !c.is_empty() && *c != "."))
        .map(str::to_string)
        .ok_or_else(|| io::Error::other("arquivo do JDK vazio"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::client;
    use crate::download::hash::{hex_of, Algo};
    use crate::testserver::{serve_routes, Route, Server};
    use serde_json::json;
    use std::io::Write;
    use std::sync::Mutex;

    const TOP: &str = "jdk-25.0.9+1";

    fn zip_of(top: &str) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.add_directory(format!("{top}/"), o).unwrap();
        w.start_file(format!("{top}/bin/javaw.exe"), o).unwrap();
        w.write_all(b"java").unwrap();
        w.start_file(format!("{top}/lib/modules"), o).unwrap();
        w.write_all(b"modulos").unwrap();
        w.finish().unwrap().into_inner()
    }

    fn tar_gz_of(top: &str) -> Vec<u8> {
        let enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut b = tar::Builder::new(enc);
        let mut h = tar::Header::new_gnu();
        h.set_size(4);
        h.set_mode(0o755);
        h.set_cksum();
        b.append_data(&mut h, format!("{top}/bin/java"), &b"java"[..]).unwrap();
        b.into_inner().unwrap().finish().unwrap()
    }

    /// Um servidor com o arquivo e outro com a lista do Adoptium apontando para ele (o endereço do primeiro
    /// só existe depois que ele sobe).
    fn servers(name: &str, body: Vec<u8>, checksum: &str, os: &str) -> (Server, Server) {
        let files = serve_routes(vec![Route::bytes(&format!("/{name}"), 200, body.clone())]);
        let list = json!([{ "version": { "major": 25 }, "binary": { "os": os, "image_type": "jdk", "architecture": "x64",
            "package": { "link": format!("{}/{name}", files.base), "size": body.len(), "name": name, "checksum": checksum } } }]);
        let api = serve_routes(vec![Route::new("/25/hotspot", 200, &list.to_string())]);
        (files, api)
    }

    fn java25() -> JavaOptions {
        JavaOptions { supported: ">=25.x".into(), suggested_major: 25, distribution: "TEMURIN".into() }
    }

    async fn run(api: &Server, data: &Path, os: &str) -> (Result<String, String>, Vec<String>) {
        let ep = Endpoints { adoptium: format!("{}/", api.base), corretto: format!("{}/", api.base) };
        let cancel = AtomicBool::new(false);
        let seen = Mutex::new(Vec::new());
        let status = |s: &str| seen.lock().unwrap().push(s.to_string());
        let ev = Events { status: &status, progress: &|_| {} };
        let out = install(&client("teste").unwrap(), &ep, &java25(), data, os, "x64", &cancel, &ev).await;
        (out, seen.into_inner().unwrap())
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[tokio::test]
    async fn zip_is_downloaded_extracted_and_removed() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body.clone(), &hex_of(Algo::Sha256, &body), "windows");
        let data = tempfile::tempdir().unwrap();
        let (out, statuses) = run(&api, data.path(), "windows").await;
        let runtime = runtime_dir(data.path(), "x64");
        let exec = runtime.join(TOP).join("bin").join("javaw.exe");
        assert_eq!(out, Ok(exec.to_string_lossy().into_owned()));
        assert_eq!(fs::read_to_string(&exec).unwrap(), "java");
        assert_eq!(names(&runtime), [TOP]);
        assert_eq!(statuses, ["Preparando Download do Java..", "Baixando Java 25", "Extraindo Java", "Java Instalado!"]);
    }

    #[tokio::test]
    async fn tar_gz_works_the_same() {
        let body = tar_gz_of(TOP);
        let (_files, api) = servers("jdk.tar.gz", body.clone(), &hex_of(Algo::Sha256, &body), "linux");
        let data = tempfile::tempdir().unwrap();
        let (out, _) = run(&api, data.path(), "linux").await;
        let runtime = runtime_dir(data.path(), "x64");
        assert_eq!(out, Ok(runtime.join(TOP).join("bin").join("java").to_string_lossy().into_owned()));
        assert_eq!(names(&runtime), [TOP]);
    }

    #[tokio::test]
    async fn corrupted_download_leaves_nothing_behind() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body, &"0".repeat(64), "windows");
        let data = tempfile::tempdir().unwrap();
        let (out, _) = run(&api, data.path(), "windows").await;
        assert_eq!(out, Err(CORRUPTED.into()));
        let runtime = runtime_dir(data.path(), "x64");
        assert!(!runtime.join(TOP).exists());
        assert!(!runtime.join("jdk.zip").exists());
    }

    #[tokio::test]
    async fn broken_folder_with_the_same_name_is_replaced() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body.clone(), &hex_of(Algo::Sha256, &body), "windows");
        let data = tempfile::tempdir().unwrap();
        let old = runtime_dir(data.path(), "x64").join(TOP);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("velho.txt"), "x").unwrap();
        assert!(run(&api, data.path(), "windows").await.0.is_ok());
        assert!(!old.join("velho.txt").exists());
        assert!(old.join("bin").join("javaw.exe").exists());
    }

    #[tokio::test]
    async fn unsafe_names_and_missing_jdk_are_errors() {
        let (files, _api) = servers("x.zip", zip_of(TOP), "", "windows");
        let data = tempfile::tempdir().unwrap();
        // O nome do arquivo vem do JSON: um que sai da pasta é recusado antes de baixar.
        let list = json!([{ "version": { "major": 25 }, "binary": { "os": "windows", "image_type": "jdk", "architecture": "x64",
            "package": { "link": format!("{}/x.zip", files.base), "size": 1, "name": "../fora.zip", "checksum": "" } } }]);
        let bad = serve_routes(vec![Route::new("/25/hotspot", 200, &list.to_string())]);
        assert!(run(&bad, data.path(), "windows").await.0.is_err());
        assert!(files.requests().is_empty());
        let empty = serve_routes(vec![Route::new("/25/hotspot", 200, "[]")]);
        assert_eq!(run(&empty, data.path(), "windows").await.0, Err(NOT_FOUND.into()));
        assert!(!data.path().join("fora.zip").exists());
    }
}
