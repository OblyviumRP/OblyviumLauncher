//! Teste dourado: o `build` tem que dar o mesmo que o `ProcessBuilder` da 5.x deu em `tests/golden/esperado`
//! (gerado por `tests/golden/gerar.cjs`). Mais o formato do macOS, que a 5.x só roda no Mac.

use super::*;
use crate::config::profiles::config_key;
use crate::config::test_config;
use crate::distro::Distribution;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

fn read(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

/// Monta os arquivos do caso em `data`, como o `montar` do gerar.cjs.
fn layout(data: &Path, case: &Value) {
    for (rel, name) in case["manifestos"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(golden().join("manifestos").join(name.as_str().unwrap()), &to).unwrap();
    }
    for (rel, model) in case["zips"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        let stem = to.file_stem().unwrap().to_string_lossy().into_owned();
        let mut w = zip::ZipWriter::new(fs::File::create(&to).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (entry, body) in case["modelos"][model.as_str().unwrap()].as_object().unwrap() {
            let entry = entry.replace("{jar}", &stem);
            if entry.ends_with('/') {
                w.add_directory(entry, o).unwrap();
            } else {
                w.start_file(entry, o).unwrap();
                w.write_all(body.as_str().unwrap().replace("{jar}", &stem).as_bytes()).unwrap();
            }
        }
        w.finish().unwrap();
    }
    for (rel, body) in case["arquivos"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, body.as_str().unwrap()).unwrap();
    }
}

/// Lista recursiva como o `listar` do gerar.cjs: pasta termina em `\`, tudo em ordem.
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

struct Run {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    game_dir: PathBuf,
    natives: PathBuf,
    result: Result<Command, String>,
}

/// Roda o `build` de um caso. `os`/`release` mudam só no teste do macOS.
fn run(case: &Value, os: &str, release: &str) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let data = root.join("dados");
    let common = data.join("common");
    layout(&data, case);
    let id = case["servidor"]["id"].as_str().unwrap().to_string();
    let distro = Distribution::parse(json!({ "version": "1.0.0", "servers": [case["servidor"]] })).unwrap();
    let server = distro.server(&id).unwrap();
    let profile = case["perfil"].as_str().unwrap_or("padrao");
    let key = config_key(&id, profile);
    let game_dir = crate::instance::game_dir(&data, profile, &id).unwrap();
    let java = data.join("runtime").join("x64").join("jdk").join("bin").join("javaw.exe");
    let cfg = &case["config"];
    let mut value = json!({
        "settings": { "game": { "autoConnectServer": cfg["autoConnect"] }, "launcher": { "dataDirectory": text(&data) } },
        "javaConfig": {}, "gameConfig": {},
        "modConfigurations": [{ "id": key, "mods": cfg["mods"] }]
    });
    value["javaConfig"][&key] = json!({ "maxRAM": cfg["maxRAM"], "executable": text(&java) });
    value["gameConfig"][&key] = cfg["game"].clone();
    let config = test_config(value);
    let mc = server.mc_version().to_string();
    let vanilla = read(&common.join("versions").join(&mc).join(format!("{mc}.json")));
    let loader = loader::load(server, &common, &game_dir).unwrap();
    let natives = root.join("WCNatives").join("0".repeat(32));
    let vac_on = case["vac"].as_bool().unwrap();
    let vac = move |d: &Path| -> io::Result<Option<(PathBuf, PathBuf)>> {
        if !vac_on {
            return Ok(None);
        }
        fs::create_dir_all(d)?;
        let (a, m) = (d.join("vac-agente.jar"), d.join("vac-mod.jar"));
        fs::write(&a, "a")?;
        fs::write(&m, "m")?;
        Ok(Some((a, m)))
    };
    let inputs = Inputs {
        server,
        vanilla: &vanilla,
        loader: &loader,
        account: &case["conta"],
        config: &config,
        config_key: &key,
        common: &common,
        game_dir: &game_dir,
        natives: &natives,
        launcher_version: case["launcherVersion"].as_str().unwrap(),
        dock_icon: Path::new("/app/minecraft.icns"),
        os,
        arch: "x64",
        os_release: release,
        vac: &vac,
    };
    let result = build(&inputs);
    Run { _tmp: tmp, root, data, game_dir, natives, result }
}

#[cfg(windows)]
#[test]
fn golden_arguments_match_the_5x() {
    let mut names: Vec<String> = fs::read_dir(golden().join("casos"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 4, "{names:?}");
    for name in names {
        let case = read(&golden().join("casos").join(&name));
        let want = read(&golden().join("esperado").join(&name));
        let r = run(&case, "windows", want["osRelease"].as_str().unwrap());
        let cmd = r.result.as_ref().unwrap_or_else(|e| panic!("{name}: {e}"));
        let raiz = text(&r.root);
        let escaped = serde_json::to_string(&raiz).unwrap();
        let escaped = &escaped[1..escaped.len() - 1];
        let swap = |s: &str| s.replace(&raiz, "<RAIZ>").replace(escaped, "<RAIZ>");
        let file = |p: PathBuf| fs::read_to_string(p).ok().map(|s| swap(&s));
        let versions = r.data.join("common").join("versions");
        let from_case: Vec<String> = case["manifestos"].as_object().unwrap().keys().map(|k| k.replace('/', "\\")).collect();
        let mut written = serde_json::Map::new();
        for rel in listing(&versions, &versions) {
            if rel.ends_with(".json") && !from_case.contains(&format!("common\\versions\\{rel}")) {
                written.insert(rel.clone(), json!(file(versions.join(&rel))));
            }
        }
        let got = json!({
            "osRelease": want["osRelease"],
            "program": swap(&cmd.program),
            "cwd": swap(&text(&cmd.cwd)),
            "args": cmd.args.iter().map(|a| swap(a)).collect::<Vec<_>>(),
            "nativos": listing(&r.natives, &r.natives),
            "arquivos": {
                "forgeMods.list": file(r.game_dir.join("forgeMods.list")),
                "forgeModList.json": file(r.game_dir.join("forgeModList.json")),
                "liteloaderModList.json": file(r.game_dir.join("liteloaderModList.json")),
                "sentinel": r.game_dir.join("sentinel").exists()
            },
            "json": written
        });
        let (g, w) = (got["args"].as_array().unwrap(), want["args"].as_array().unwrap());
        for (n, (a, b)) in g.iter().zip(w).enumerate() {
            assert_eq!(a, b, "{name}: argumento {n}");
        }
        assert_eq!(g.len(), w.len(), "{name}: quantidade de argumentos");
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn macos_shape() {
    let case = read(&golden().join("casos").join("forge-1.20.1.json"));
    let r = run(&case, "osx", "23.4.0");
    let args = r.result.unwrap().args;
    let has = |s: &str| args.iter().any(|a| a == s);
    assert!(has("-XstartOnFirstThread"));
    assert!(has("-Xdock:name=Oblyvium"));
    assert!(has(&format!("-Xdock:icon={}", text(Path::new("/app/minecraft.icns")))));
    assert!(has("-Dnao.e.linux=1"), "disallow linux vale no Mac");
    assert!(!args.iter().any(|a| a.starts_with("-XX:HeapDumpPath")));
    assert!(!has("-Dos.name=Windows 10"));
    let cp = &args[args.iter().position(|a| a == "-cp").unwrap() + 1];
    assert!(cp.contains(".jar:") && !cp.contains(';'), "{cp}");
    assert!(!cp.contains("text2speech"), "disallow osx");
    assert!(args.iter().any(|a| a.contains("bootstraplauncher-1.1.2.jar:")), "separador do -p");
}
