//! Argumentos do jogo de um modpack: `buildArgs` da 5.x, com a extração dos nativos.

use super::install::{
    allowed, client_jar, io_err, is_new_style_native, join, legacy_assets_dir, lib_dir, library_artifact, native_artifact,
    InstallError, Platform,
};
use super::{js_name, text, text_or_empty};
use crate::distro::js_truthy;
use crate::download::safe_join;
use crate::launch::maven::js_string;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{([A-Za-z0-9_]+)\}").expect("regex"));
static NATIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(dll|so|dylib|jnilib)$").expect("regex"));

pub struct ArgsInput<'a> {
    pub common: &'a Path,
    pub game_dir: &'a Path,
    pub version: &'a Value,
    /// Índice de assets que o `install` devolveu.
    pub index: &'a Value,
    /// `<temp>/WCNatives/<32 hex>` (`launch::natives_dir`).
    pub natives: &'a Path,
    /// Conta da config (`displayName`, `uuid`, `accessToken`, `type`, `xuid`).
    pub account: &'a Value,
    pub ram_mb: u64,
    pub jvm_args: &'a str,
    pub width: u64,
    pub height: u64,
    pub fullscreen: bool,
    pub launcher_version: &'a str,
    pub client_token: Option<&'a str>,
    pub platform: &'a Platform,
}

/// `splitArgs` como num shell: aspas duplas ou simples em qualquer ponto juntam um trecho com espaços e saem do
/// argumento. Diferença pedida pelo Erick: na 5.x elas só valiam no começo, e `-Da="b c"` virava dois argumentos.
pub fn split_args(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut started, mut quote) = (Vec::new(), String::new(), false, None);
    for ch in text.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                started = true;
            }
            None if ch.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            None => {
                cur.push(ch);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// Nativo novo (`natives-windows-arm64`) de outra arquitetura: fica de fora. Sem sufixo é x64. Diferença pedida
/// pelo Erick: a 5.x extraía os três no Windows x64.
fn other_arch(lib: &Value, arch: &str) -> bool {
    let name = js_name(&lib["name"]);
    let Some(classifier) = name.split(':').nth(3) else { return false };
    let want = match classifier.rsplit('-').next() {
        Some("arm64") => "arm64",
        Some("x86") => "ia32",
        Some("arm32") => "arm",
        _ => "x64",
    };
    want != arch
}

/// `expand`: texto entra; objeto entra se as regras deixarem (`value` lista ou um só).
fn expand(list: &Value, features: &[(&str, bool)], p: &Platform) -> Vec<String> {
    let mut out = Vec::new();
    for item in list.as_array().into_iter().flatten() {
        if let Some(s) = item.as_str() {
            out.push(s.to_string());
        } else if js_truthy(item) && allowed(&item["rules"], features, p) {
            match item.get("value") {
                Some(Value::Array(v)) => out.extend(v.iter().map(js_string)),
                Some(v) => out.push(js_string(v)),
                None => out.push("undefined".into()),
            }
        }
    }
    out
}

/// `nativesTarget`: com `${natives_directory}/java` nos argumentos, as quatro subpastas e os nativos em `java`.
fn natives_target(version: &Value, natives: &Path) -> std::io::Result<PathBuf> {
    let subdirs = version["arguments"]["jvm"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|a| a.as_str().is_some_and(|s| s.contains("${natives_directory}/java")));
    if !subdirs {
        fs::create_dir_all(natives)?;
        return Ok(natives.to_path_buf());
    }
    for sub in ["java", "jna", "lwjgl", "netty"] {
        fs::create_dir_all(natives.join(sub))?;
    }
    Ok(natives.join("java"))
}

/// `extractNatives`: as bibliotecas nativas de cada jar de nativo, achatadas em `target`.
fn extract_natives(common: &Path, version: &Value, target: &Path, p: &Platform) -> Result<(), InstallError> {
    let libs = lib_dir(common);
    for lib in version["libraries"].as_array().into_iter().flatten() {
        if !allowed(&lib["rules"], &[], p) {
            continue;
        }
        let (jar, exclude) = if let Some(n) = native_artifact(lib, p) {
            (join(&libs, &n.file.rel)?, n.exclude)
        } else if is_new_style_native(lib) {
            if other_arch(lib, &p.arch) {
                continue;
            }
            (join(&libs, &library_artifact(lib).rel)?, vec!["META-INF/".to_string()])
        } else {
            continue;
        };
        if !jar.exists() {
            continue;
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(&jar).map_err(io_err)?).map_err(|e| io_err(format!("{}: {e}", jar.display())))?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).map_err(io_err)?;
            // Nome que o zip não consegue ler: pula, como no classpath da 4a.
            let Ok(name) = e.name().map(|n| n.into_owned()) else { continue };
            let skip = e.is_dir()
                || exclude.iter().any(|x| name.contains(x.as_str()))
                || name.ends_with(".git")
                || name.ends_with(".sha1")
                || !NATIVE.is_match(&name);
            if skip {
                continue;
            }
            let Some(to) = safe_join(target, name.rsplit(['/', '\\']).next().unwrap_or("")) else { continue };
            let mut bytes = Vec::new();
            e.read_to_end(&mut bytes).map_err(io_err)?;
            fs::write(&to, bytes).map_err(io_err)?;
        }
    }
    Ok(())
}

/// `classpath`: bibliotecas permitidas (sem as só de nativo e as fora do classpath), sem repetir, e o cliente.
fn classpath(common: &Path, version: &Value, p: &Platform) -> Result<Vec<String>, InstallError> {
    let libs = lib_dir(common);
    let mut out: Vec<String> = Vec::new();
    for lib in version["libraries"].as_array().into_iter().flatten() {
        let natives_only = js_truthy(&lib["natives"]) && !js_truthy(&lib["downloads"]["artifact"]);
        if !allowed(&lib["rules"], &[], p) || lib["include_in_classpath"] == Value::Bool(false) || natives_only {
            continue;
        }
        let path = text(&join(&libs, &library_artifact(lib).rel)?);
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out.push(text(&client_jar(common, version)?));
    Ok(out)
}

fn defined(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| js_string(v))
}

/// `buildArgs`: extrai os nativos e devolve os argumentos do Java, na ordem da 5.x.
pub fn build_args(i: &ArgsInput) -> Result<Vec<String>, InstallError> {
    let target = natives_target(i.version, i.natives).map_err(io_err)?;
    extract_natives(i.common, i.version, &target, i.platform)?;
    let features = [("has_custom_resolution", !i.fullscreen)];
    let sep = i.platform.separator();
    let acc = |k: &str| i.account.get(k).and_then(defined);
    let assets = i.common.join("assets");
    let legacy = legacy_assets_dir(i.common, i.version, i.game_dir, i.index)?;
    let vars: HashMap<&str, Option<String>> = HashMap::from([
        ("auth_player_name", acc("displayName")),
        ("version_name", defined(&i.version["id"])),
        ("game_directory", Some(text(i.game_dir))),
        ("assets_root", Some(text(&assets))),
        ("game_assets", Some(text(legacy.as_deref().unwrap_or(&assets)))),
        ("assets_index_name", defined(&i.version["assetIndex"]["id"]).or_else(|| defined(&i.version["assets"]))),
        ("auth_uuid", acc("uuid")),
        ("auth_access_token", acc("accessToken")),
        ("auth_session", acc("accessToken")),
        ("user_type", Some(if i.account["type"] == "microsoft" { "msa" } else { "legacy" }.to_string())),
        ("version_type", Some(defined(&i.version["type"]).unwrap_or_else(|| "release".into()))),
        ("user_properties", Some("{}".to_string())),
        ("clientid", Some(i.client_token.unwrap_or("").to_string())),
        ("auth_xuid", Some(acc("xuid").unwrap_or_else(|| "0".into()))),
        ("resolution_width", Some(i.width.to_string())),
        ("resolution_height", Some(i.height.to_string())),
        ("natives_directory", Some(text(i.natives))),
        ("launcher_name", Some("oblyvium-launcher".to_string())),
        ("launcher_version", Some(i.launcher_version.to_string())),
        ("classpath", Some(classpath(i.common, i.version, i.platform)?.join(sep))),
        ("classpath_separator", Some(sep.to_string())),
        ("library_directory", Some(text(&lib_dir(i.common)))),
    ]);
    let sub = |s: &str| {
        VAR.replace_all(s, |c: &regex::Captures| vars.get(&c[1]).cloned().flatten().unwrap_or_else(|| c[0].to_string())).into_owned()
    };
    let arguments = &i.version["arguments"];
    let jvm = if js_truthy(&arguments["jvm"]) {
        expand(&arguments["jvm"], &features, i.platform)
    } else {
        vec!["-Djava.library.path=${natives_directory}".into(), "-cp".into(), "${classpath}".into()]
    };
    let has_game = js_truthy(&arguments["game"]);
    let mut game = if has_game {
        expand(&arguments["game"], &features, i.platform)
    } else {
        split_args(&text_or_empty(&i.version["minecraftArguments"]))
    };
    if !has_game && !i.fullscreen {
        game.extend(["--width", "${resolution_width}", "--height", "${resolution_height}"].map(String::from));
    }
    if i.fullscreen {
        game.push("--fullscreen".into());
    }
    let log = &i.version["logging"]["client"];
    let mut log_arg = Vec::new();
    if js_truthy(&log["argument"]) && js_truthy(&log["file"]) {
        let path = join(&i.common.join("assets").join("log_configs"), &js_name(&log["file"]["id"]))?;
        log_arg.push(js_string(&log["argument"]).replacen("${path}", &text(&path), 1));
    }
    let mut out = vec![format!("-Xmx{}M", i.ram_mb), format!("-Xms{}M", i.ram_mb.min(1024))];
    out.extend(split_args(i.jvm_args));
    out.extend(jvm.iter().map(|a| sub(a)));
    out.extend(log_arg);
    out.push(js_string(&i.version["mainClass"]));
    out.extend(game.iter().map(|a| sub(a)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn win() -> Platform {
        Platform { os: "windows".into(), arch: "x64".into(), release: "10.0.26300".into() }
    }

    fn jar(path: &Path, entries: &[&str]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for e in entries {
            if e.ends_with('/') {
                w.add_directory(*e, zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                w.start_file(*e, zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(e.as_bytes()).unwrap();
            }
        }
        w.finish().unwrap();
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn split_args_keeps_quoted_values_together() {
        // Diferença pedida pelo Erick: na 5.x `-Da="b c"` virava dois argumentos.
        assert_eq!(split_args(r#"-Xss2M -Da="b c" -Dd='e f' "" x"y""#), vec!["-Xss2M", "-Da=b c", "-Dd=e f", "", "xy"]);
        assert_eq!(split_args(r#"-Dq="it's" '-Dw="x"'"#), vec!["-Dq=it's", "-Dw=\"x\""]);
        assert_eq!(split_args(r#""a b" 'c'"#), vec!["a b", "c"]);
        assert_eq!(split_args("   "), Vec::<String>::new());
    }

    #[test]
    fn expand_follows_rules_and_features() {
        let list = json!([
            "--a",
            { "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }], "value": ["--width", "${resolution_width}"] },
            { "rules": [{ "action": "allow", "os": { "name": "osx" } }], "value": "-XstartOnFirstThread" },
            { "value": 5 },
            null
        ]);
        assert_eq!(expand(&list, &[("has_custom_resolution", true)], &win()), vec!["--a", "--width", "${resolution_width}", "5"]);
        assert_eq!(expand(&list, &[("has_custom_resolution", false)], &win()), vec!["--a", "5"]);
    }

    fn base() -> Value {
        json!({
            "id": "1.20.1",
            "type": "release",
            "mainClass": "net.minecraft.client.main.Main",
            "assetIndex": { "id": "5" },
            "arguments": {
                "jvm": ["-Djava.library.path=${natives_directory}", "-cp", "${classpath}", "-Dsem=${nada}"],
                "game": ["--username", "${auth_player_name}", "--uuid", "${auth_uuid}", "--userType", "${user_type}", "--xuid", "${auth_xuid}",
                         "--clientId", "${clientid}", "--assetIndex", "${assets_index_name}", "--versionType", "${version_type}",
                         { "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }], "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"] }]
            },
            "logging": { "client": { "argument": "-Dlog4j.configurationFile=${path}", "file": { "id": "client-1.12.xml" } } },
            "libraries": [
                { "name": "a:lib:1" },
                { "name": "a:lib:1" },
                { "name": "a:tool:1", "include_in_classpath": false },
                { "name": "a:mac:1", "rules": [{ "action": "allow", "os": { "name": "osx" } }] },
                { "name": "org.lwjgl:lwjgl:3:natives-windows" },
                { "name": "old:plat:2", "natives": { "windows": "natives-windows" } },
                { "name": "old:skip:2", "natives": { "windows": "natives-windows" }, "extract": { "exclude": ["META-INF/", "skip/"] } }
            ]
        })
    }

    struct Fixture {
        _tmp: tempfile::TempDir,
        common: PathBuf,
        game: PathBuf,
        natives: PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let common = tmp.path().join("common");
        let libs = common.join("libraries");
        jar(&libs.join("org/lwjgl/lwjgl/3/lwjgl-3-natives-windows.jar"), &["META-INF/MANIFEST.MF", "META-INF/x.dll", "org/lwjgl/lwjgl.dll", "pasta/", "lwjgl.dll.sha1", "lwjgl.txt", "Linux/LIB.SO"]);
        jar(&libs.join("old/plat/2/plat-2-natives-windows.jar"), &["jinput.dll", "README.git"]);
        jar(&libs.join("old/skip/2/skip-2-natives-windows.jar"), &["skip/fora.dll", "dentro.dll"]);
        let game = tmp.path().join("jogo");
        let natives = tmp.path().join("WCNatives").join("0".repeat(32));
        Fixture { common, game, natives, _tmp: tmp }
    }

    fn input<'a>(f: &'a Fixture, version: &'a Value, account: &'a Value, p: &'a Platform, fullscreen: bool) -> ArgsInput<'a> {
        ArgsInput {
            common: &f.common,
            game_dir: &f.game,
            version,
            index: &Value::Null,
            natives: &f.natives,
            account,
            ram_mb: 3072,
            jvm_args: r#"-XX:+UseG1GC "-Dmeu=a b""#,
            width: 1280,
            height: 720,
            fullscreen,
            launcher_version: "6.0.0",
            client_token: Some("cli"),
            platform: p,
        }
    }

    #[test]
    fn only_this_machines_natives_are_extracted() {
        let tmp = tempfile::tempdir().unwrap();
        let libs = tmp.path().join("libraries");
        for (c, dll) in [("natives-windows", "x64.dll"), ("natives-windows-arm64", "arm.dll"), ("natives-windows-x86", "x86.dll")] {
            jar(&libs.join(format!("org/lwjgl/lwjgl/3/lwjgl-3-{c}.jar")), &[dll]);
        }
        let v = json!({ "libraries": [
            { "name": "org.lwjgl:lwjgl:3:natives-windows" },
            { "name": "org.lwjgl:lwjgl:3:natives-windows-arm64" },
            { "name": "org.lwjgl:lwjgl:3:natives-windows-x86" }
        ] });
        let names = |p: &Platform| {
            let out = tmp.path().join(format!("n-{}", p.arch));
            fs::create_dir_all(&out).unwrap();
            extract_natives(tmp.path(), &v, &out, p).unwrap();
            let mut n: Vec<String> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            n.sort();
            n
        };
        assert_eq!(names(&win()), ["x64.dll"]);
        assert_eq!(names(&Platform { arch: "arm64".into(), ..win() }), ["arm.dll"]);
        assert_eq!(names(&Platform { arch: "ia32".into(), ..win() }), ["x86.dll"]);
    }

    #[test]
    fn modern_arguments() {
        let f = fixture();
        let v = base();
        let account = json!({ "type": "microsoft", "displayName": "Jogador", "uuid": "u-1", "accessToken": "tok" });
        let p = win();
        let args = build_args(&input(&f, &v, &account, &p, false)).unwrap();
        let t = |p: &Path| text(p);
        let libs = f.common.join("libraries");
        let cp = [
            t(&libs.join("a").join("lib").join("1").join("lib-1.jar")),
            t(&libs.join("org").join("lwjgl").join("lwjgl").join("3").join("lwjgl-3-natives-windows.jar")),
            t(&f.common.join("versions").join("1.20.1").join("1.20.1.jar")),
        ]
        .join(";");
        assert_eq!(
            args,
            vec![
                "-Xmx3072M".to_string(),
                "-Xms1024M".into(),
                "-XX:+UseG1GC".into(),
                "-Dmeu=a b".into(),
                format!("-Djava.library.path={}", t(&f.natives)),
                "-cp".into(),
                cp,
                "-Dsem=${nada}".into(),
                format!("-Dlog4j.configurationFile={}", t(&f.common.join("assets").join("log_configs").join("client-1.12.xml"))),
                "net.minecraft.client.main.Main".into(),
                "--username".into(), "Jogador".into(),
                "--uuid".into(), "u-1".into(),
                "--userType".into(), "msa".into(),
                "--xuid".into(), "0".into(),
                "--clientId".into(), "cli".into(),
                "--assetIndex".into(), "5".into(),
                "--versionType".into(), "release".into(),
                "--width".into(), "1280".into(),
                "--height".into(), "720".into(),
            ]
        );
        assert_eq!(listing(&f.natives), vec!["LIB.SO", "dentro.dll", "jinput.dll", "lwjgl.dll"], "sem META-INF, pasta, .sha1, .txt e o exclude");
    }

    #[test]
    fn fullscreen_offline_and_small_ram() {
        let f = fixture();
        let v = base();
        let account = json!({ "type": "offline", "uuid": "u" });
        let p = win();
        let mut i = input(&f, &v, &account, &p, true);
        i.ram_mb = 512;
        let args = build_args(&i).unwrap();
        assert_eq!(&args[..2], ["-Xmx512M", "-Xms512M"]);
        assert_eq!(args.last().unwrap(), "--fullscreen");
        assert!(!args.contains(&"--width".to_string()), "a regra de resolução não vale em tela cheia");
        assert!(args.contains(&"${auth_player_name}".to_string()), "sem nome a variável fica escrita");
        assert!(args.contains(&"legacy".to_string()));
    }

    #[test]
    fn legacy_arguments_and_subdirs() {
        let f = fixture();
        let mut v = base();
        v["arguments"] = Value::Null;
        v["minecraftArguments"] = json!("${auth_player_name} ${auth_session} --gameDir ${game_directory} --assetsDir ${game_assets}");
        v["logging"] = Value::Null;
        let account = json!({ "type": "offline", "displayName": "P", "accessToken": "t" });
        let p = win();
        let index = json!({ "map_to_resources": true });
        let mut i = input(&f, &v, &account, &p, false);
        i.index = &index;
        i.jvm_args = "";
        let args = build_args(&i).unwrap();
        let t = |p: &Path| text(p);
        assert_eq!(args[2], format!("-Djava.library.path={}", t(&f.natives)));
        assert_eq!(args[3], "-cp");
        let main = args.iter().position(|a| a == "net.minecraft.client.main.Main").unwrap();
        assert_eq!(
            args[main + 1..].to_vec(),
            vec!["P".to_string(), "t".into(), "--gameDir".into(), t(&f.game), "--assetsDir".into(), t(&f.game.join("resources")), "--width".into(), "1280".into(), "--height".into(), "720".into()]
        );

        let mut sub = base();
        sub["arguments"]["jvm"] = json!(["-Djava.library.path=${natives_directory}/java", "-cp", "${classpath}"]);
        let f2 = fixture();
        let args = build_args(&input(&f2, &sub, &account, &p, false)).unwrap();
        assert_eq!(args[2..4].to_vec(), vec!["-XX:+UseG1GC".to_string(), "-Dmeu=a b".into()]);
        assert_eq!(listing(&f2.natives), vec!["java", "jna", "lwjgl", "netty"]);
        assert_eq!(listing(&f2.natives.join("java")), vec!["LIB.SO", "dentro.dll", "jinput.dll", "lwjgl.dll"]);
    }

    #[test]
    fn empty_jvm_list_is_kept_empty() {
        let f = fixture();
        let mut v = base();
        v["arguments"]["jvm"] = json!([]);
        let account = json!({});
        let p = win();
        let args = build_args(&input(&f, &v, &account, &p, false)).unwrap();
        assert!(!args.contains(&"-cp".to_string()), "[] é verdadeiro no JS: sem os padrões");
    }
}
