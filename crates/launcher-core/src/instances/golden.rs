//! Teste dourado dos modpacks: versão montada, lista de arquivos, assets antigos, processadores do Forge, argumentos
//! e nativos têm que dar o mesmo que a 5.x deu em `tests/golden/esperado-instancias` (gerado por
//! `tests/golden/gerar-instancias.cjs`, que roda o `install` inteiro; aqui as partes são chamadas uma a uma, com os
//! mesmos arquivos falsos no lugar do download).

use super::args::{build_args, ArgsInput};
use super::install::{copy_legacy_assets, files, legacy_assets_dir, run_processors, Platform, ProcessorCall};
use super::meta::Meta;
use super::text;
use crate::testserver::{serve_fn, Reply, Server};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

fn read(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

/// A meta servida dos arquivos de `meta/` (caminho com `/` trocado por `_`), como o `got` falso do gerador.
fn meta_server() -> Server {
    let dir = golden().join("meta");
    serve_fn(move |r| {
        let name = r.path.trim_start_matches('/').replace('/', "_");
        match fs::read(dir.join(name)) {
            Ok(b) => Reply::bytes(200, b),
            Err(_) => Reply::bytes(404, Vec::new()),
        }
    })
}

/// O jar falso do gerador (`jarFalso`), entrada por entrada.
fn fake_jar(path: &Path) {
    let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
    let o = zip::write::SimpleFileOptions::default();
    let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let files = [
        ("META-INF/MANIFEST.MF".to_string(), format!("Manifest-Version: 1.0\r\nMain-Class: falso.{stem}\r\n")),
        (format!("META-INF/{stem}.dll"), "x".to_string()),
        (format!("{stem}.dll"), "d".to_string()),
        (format!("linux/{stem}.so"), "s".to_string()),
    ];
    for (name, body) in files {
        w.start_file(name, o).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.add_directory("pasta/", o).unwrap();
    for (name, body) in [(format!("{stem}.dll.sha1"), "h"), (format!("{stem}.txt"), "t")] {
        w.start_file(name, o).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

/// `arquivoFalso` do gerador.
fn fake_file(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if path.extension().is_some_and(|e| e == "jar") {
        fake_jar(path);
    } else {
        fs::write(path, "x").unwrap();
    }
}

/// `listar` do gerador: pasta termina em `\`, tudo em ordem.
fn listing(dir: &Path, base: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
        if e.file_type().unwrap().is_dir() {
            out.push(format!("{rel}\\"));
            out.extend(listing(&p, base));
        } else {
            out.push(rel);
        }
    }
    out.sort();
    out
}

async fn run(case: &Value, release: &str) -> Value {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let common = root.join("dados").join("common");
    let game_dir = root.join("dados").join("instancias").join("inst-00000000").join("jogo");
    fs::create_dir_all(&game_dir).unwrap();
    let java = root.join("java").join("bin").join("javaw.exe");
    let natives = root.join("WCNatives").join("0".repeat(32));
    let p = Platform { os: "windows".into(), arch: "x64".into(), release: release.into() };
    let srv = meta_server();
    let meta = Meta::with_base(&srv.base).unwrap();
    let inst = &case["instancia"];
    let version = meta
        .resolve(&common, inst["mcVersion"].as_str().unwrap(), inst["loader"].as_str().unwrap(), inst["loaderVersion"].as_str())
        .await
        .unwrap();

    // O índice: o gerador grava o do caso no lugar do download.
    let index = case["indice"].clone();
    let index_path = common.join("assets").join("indexes").join(format!("{}.json", version["assetIndex"]["id"].as_str().unwrap()));
    fs::create_dir_all(index_path.parent().unwrap()).unwrap();
    fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();

    let list = files(&common, &version, &index, &p).unwrap();
    for a in &list {
        fake_file(&a.path);
    }
    copy_legacy_assets(&common, &version, &game_dir, &index).unwrap();

    // O primeiro aviso é do `install`, que este teste chama por partes.
    let statuses = Mutex::new(vec!["Conferindo os arquivos do jogo".to_string()]);
    let calls = Mutex::new(Vec::new());
    let record = |c: &ProcessorCall, _: &AtomicBool| -> Result<(), String> {
        calls.lock().unwrap().push(c.clone());
        Ok(())
    };
    let status = |s: &str| statuses.lock().unwrap().push(s.to_string());
    run_processors(&common, &version, &java, &p, &AtomicBool::new(false), &status, &record).unwrap();

    let args = build_args(&ArgsInput {
        common: &common,
        game_dir: &game_dir,
        version: &version,
        index: &index,
        natives: &natives,
        account: &case["conta"],
        ram_mb: inst["ramMb"].as_u64().unwrap(),
        jvm_args: inst["jvmArgs"].as_str().unwrap(),
        width: inst["width"].as_u64().unwrap(),
        height: inst["height"].as_u64().unwrap(),
        fullscreen: inst["fullscreen"].as_bool().unwrap(),
        launcher_version: case["launcherVersion"].as_str().unwrap(),
        client_token: case["clientToken"].as_str(),
        platform: &p,
    })
    .unwrap();

    let raiz = text(&root);
    let swap = |s: &str| s.replace(&raiz, "<RAIZ>");
    let legacy = legacy_assets_dir(&common, &version, &game_dir, &index).unwrap();
    json!({
        "osRelease": release,
        "versao": version,
        "arquivos": list.iter().map(|a| json!({
            "url": a.url, "path": swap(&text(&a.path)), "sha1": a.hash.as_ref().map(|h| h.1.clone()), "size": a.size
        })).collect::<Vec<_>>(),
        "status": statuses.into_inner().unwrap(),
        "processadores": calls.into_inner().unwrap().iter().map(|c| json!({
            "program": swap(&text(&c.program)), "args": c.args.iter().map(|a| swap(a)).collect::<Vec<_>>(), "cwd": swap(&text(&c.cwd))
        })).collect::<Vec<_>>(),
        "legado": legacy.map_or_else(Vec::new, |d| listing(&d, &d)),
        "args": args.iter().map(|a| swap(a)).collect::<Vec<_>>(),
        "nativos": listing(&natives, &natives),
    })
}

#[cfg(windows)]
#[tokio::test]
async fn golden_instances_match_the_5x() {
    let dir = golden().join("casos-instancias");
    let mut names: Vec<String> =
        fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".json")).collect();
    names.sort();
    assert_eq!(names.len(), 5, "{names:?}");
    // O `splitArgs` da 5.x.
    let old_split = regex::Regex::new(r#""([^"]*)"|'([^']*)'|(\S+)"#).unwrap();
    for name in names {
        let case = read(&dir.join(&name));
        let mut want = read(&golden().join("esperado-instancias").join(&name));
        // Diferença pedida pelo Erick: só os nativos desta arquitetura (x64); a 5.x extraía também os de arm64 e x86.
        let other = |n: &Value| ["-arm64.", "-x86.", "-arm32."].iter().any(|s| n.as_str().unwrap_or("").contains(s));
        let kept: Vec<Value> = want["nativos"].as_array().unwrap().iter().filter(|n| !other(n)).cloned().collect();
        want["nativos"] = Value::Array(kept);
        // Diferença pedida pelo Erick: aspas no meio juntam o argumento do jogador; troca o pedaço que a 5.x separou.
        let jvm = case["instancia"]["jvmArgs"].as_str().unwrap();
        let old: Vec<Value> = old_split
            .captures_iter(jvm)
            .map(|c| Value::from(c.get(1).or(c.get(2)).or(c.get(3)).map_or("", |m| m.as_str())))
            .collect();
        let new: Vec<Value> = super::args::split_args(jvm).into_iter().map(Value::from).collect();
        let list = want["args"].as_array_mut().unwrap();
        if let Some(at) = (!old.is_empty()).then(|| list.windows(old.len()).position(|x| x == old.as_slice())).flatten() {
            list.splice(at..at + old.len(), new);
        }
        let got = run(&case, want["osRelease"].as_str().unwrap()).await;
        let (g, w) = (got["args"].as_array().unwrap(), want["args"].as_array().unwrap());
        for (n, (a, b)) in g.iter().zip(w).enumerate() {
            assert_eq!(a, b, "{name}: argumento {n}");
        }
        assert_eq!(g.len(), w.len(), "{name}: quantidade de argumentos");
        for key in ["versao", "arquivos", "status", "processadores", "legado", "nativos"] {
            assert_eq!(got[key], want[key], "{name}: {key}");
        }
    }
}
