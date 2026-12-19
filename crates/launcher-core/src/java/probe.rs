//! Conferir um Java sem rede (`JavaGuard.js`: getHotSpotSettings, parseJavaRuntimeVersion,
//! filterApplicableJavaPaths, rankApplicableJvms, javaExecFromRoot, ensureJavaDirIsRoot).

use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

pub type Props = HashMap<String, String>;

static LEGACY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"1.(\d+).(\d+)_(\d+)(?:-b(\d+))?").expect("regex"));
static MODERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)(?:\.(\d+))?(?:\.(\d+))?").expect("regex"));

/// Linhas `    chave = valor` da saída de `-XshowSettings:properties`. As de continuação (8 espaços) ficam de fora:
/// nenhuma chave usada aqui tem mais de um valor. Valor é o que fica entre o 1º e o 2º `=`, como no helios.
pub fn parse_props(stderr: &str) -> Props {
    let mut out = Props::new();
    for line in stderr.split('\n') {
        if line.starts_with("        ") || !line.starts_with("    ") {
            continue;
        }
        let mut parts = line.split('=');
        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

/// `1.8.0_452` → 8.0.452; `25.0.4.1` → 25.0.4. Faltando minor ou patch (`25`, `25+36`), vale 0: é o GA sem atualização (o helios recusava).
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let re = if v.starts_with("1.") { &*LEGACY } else { &*MODERN };
    let c = re.captures(v)?;
    let n = |i: usize| c.get(i).map_or(Some(0), |m| m.as_str().parse::<u64>().ok());
    Some((n(1)?, n(2)?, n(3)?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jvm {
    /// Pasta do JDK (a de cima de `bin`).
    pub root: PathBuf,
    pub version: (u64, u64, u64),
    pub vendor: Option<String>,
}

/// 64 bits, `aarch64` quando o launcher é ARM, versão que lê e cabe na faixa (`>=25.x`); da mais nova para a
/// mais velha e, na mesma versão, a que não tem `jdk` no caminho primeiro. Faixa que não lê: nenhum.
pub fn applicable(candidates: Vec<(PathBuf, Props)>, range: &str, arm: bool) -> Vec<Jvm> {
    let Ok(req) = semver::VersionReq::parse(range) else {
        eprintln!("[java] faixa de versão inválida: {range}");
        return Vec::new();
    };
    let mut out: Vec<Jvm> = candidates
        .into_iter()
        .filter(|(_, p)| p.get("sun.arch.data.model").and_then(|v| v.parse::<i64>().ok()) == Some(64))
        .filter(|(_, p)| !arm || p.get("os.arch").map(String::as_str) == Some("aarch64"))
        .filter_map(|(root, p)| {
            let version = parse_version(p.get("java.version")?)?;
            req.matches(&semver::Version::new(version.0, version.1, version.2))
                .then(|| Jvm { root, version, vendor: p.get("java.vendor").cloned() })
        })
        .collect();
    let jdk = |j: &Jvm| j.root.to_string_lossy().to_lowercase().contains("jdk");
    out.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| jdk(a).cmp(&jdk(b))));
    out
}

/// `os`: `std::env::consts::OS`.
pub fn exec_from_root(root: &Path, os: &str) -> PathBuf {
    match os {
        "windows" => root.join("bin").join("javaw.exe"),
        "macos" => root.join("Contents").join("Home").join("bin").join("java"),
        _ => root.join("bin").join("java"),
    }
}

/// A pasta do JDK de um executável gravado na config; sem o pedaço esperado, devolve igual.
pub fn root_of(exec: &str, os: &str) -> String {
    let cut = match os {
        "macos" => "/Contents/Home",
        "windows" => r"\bin\java",
        _ => "/bin/java",
    };
    exec.find(cut).map_or(exec, |i| &exec[..i]).to_string()
}

/// Roda `java -XshowSettings:properties -version` (o `java.exe` ao lado do `javaw.exe`). `None` se o arquivo
/// não existe ou o processo não roda direito.
pub fn probe(exec: &Path) -> Option<Props> {
    if !exec.exists() {
        return None;
    }
    let s = exec.to_string_lossy();
    let program = if s.contains("javaw.exe") { PathBuf::from(s.replacen("javaw.exe", "java.exe", 1)) } else { exec.to_path_buf() };
    let mut cmd = Command::new(program);
    cmd.args(["-XshowSettings:properties", "-version"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: sem janela de console piscando.
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(o) if o.status.success() => Some(parse_props(&String::from_utf8_lossy(&o.stderr))),
        Ok(o) => {
            eprintln!("[java] {} saiu com {}", exec.display(), o.status);
            None
        }
        Err(e) => {
            eprintln!("[java] não deu para rodar {}: {e}", exec.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Props {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn jvm(version: &str) -> Props {
        props(&[("java.version", version), ("sun.arch.data.model", "64"), ("os.arch", "amd64"), ("java.vendor", "Eclipse Adoptium")])
    }

    #[test]
    fn properties_are_read_from_the_settings_output() {
        let out = "Property settings:\r\n    file.encoding = UTF-8\r\n    java.library.path = C:\\a\r\n        C:\\b\r\n    java.version = 25.0.4.1\r\n    sun.arch.data.model = 64\r\n    sem.igual\r\n\r\nopenjdk version \"25.0.4.1\" 2026-10-21\r\n";
        let p = parse_props(out);
        assert_eq!(p.get("java.version").map(String::as_str), Some("25.0.4.1"));
        assert_eq!(p.get("java.library.path").map(String::as_str), Some("C:\\a"));
        assert_eq!(p.get("sun.arch.data.model").map(String::as_str), Some("64"));
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn versions_like_helios() {
        assert_eq!(parse_version("25.0.4.1"), Some((25, 0, 4)));
        assert_eq!(parse_version("21.0.5+11"), Some((21, 0, 5)));
        assert_eq!(parse_version("1.8.0_452"), Some((8, 0, 452)));
        assert_eq!(parse_version("1.8.0_452-b09"), Some((8, 0, 452)));
        assert_eq!(parse_version("25"), Some((25, 0, 0)));
        assert_eq!(parse_version("25+36"), Some((25, 0, 0)));
        assert_eq!(parse_version("abc"), None);
    }

    #[test]
    fn applicable_filters_and_ranks_like_helios() {
        let c = |root: &str, p: Props| (PathBuf::from(root), p);
        let mut x32 = jvm("26.0.1");
        x32.insert("sun.arch.data.model".into(), "32".into());
        let list = vec![
            c("r/jdk-25.0.4", jvm("25.0.4.1")),
            c("r/zulu-25.0.4-jre", jvm("25.0.4")),
            c("r/jdk-25.0.5", jvm("25.0.5+11")),
            c("r/jdk-21", jvm("21.0.6")),
            c("r/jdk-26-32", x32),
            c("r/jdk-25", jvm("25")),
        ];
        let roots: Vec<PathBuf> = applicable(list.clone(), ">=25.x", false).into_iter().map(|j| j.root).collect();
        assert_eq!(roots, ["r/jdk-25.0.5", "r/zulu-25.0.4-jre", "r/jdk-25.0.4", "r/jdk-25"].map(PathBuf::from));
        assert!(applicable(list.clone(), ">=25.x", true).is_empty(), "num ARM só aarch64");
        let mut arm = jvm("25.0.4");
        arm.insert("os.arch".into(), "aarch64".into());
        assert_eq!(applicable(vec![c("r/a", arm)], ">=25.x", true).len(), 1);
        assert!(applicable(list, "isto não é faixa", false).is_empty());
    }

    #[test]
    fn executable_and_root_per_system() {
        let root = Path::new("R").join("jdk");
        assert_eq!(exec_from_root(&root, "windows"), root.join("bin").join("javaw.exe"));
        assert_eq!(exec_from_root(&root, "macos"), root.join("Contents").join("Home").join("bin").join("java"));
        assert_eq!(exec_from_root(&root, "linux"), root.join("bin").join("java"));
        assert_eq!(root_of(r"C:\d\runtime\x64\jdk-25\bin\javaw.exe", "windows"), r"C:\d\runtime\x64\jdk-25");
        assert_eq!(root_of("/d/runtime/arm64/jdk-25/Contents/Home/bin/java", "macos"), "/d/runtime/arm64/jdk-25");
        assert_eq!(root_of("/d/runtime/x64/jdk-25/bin/java", "linux"), "/d/runtime/x64/jdk-25");
        assert_eq!(root_of("/d/outro", "linux"), "/d/outro");
    }

    #[test]
    fn probing_a_missing_file_gives_nothing() {
        assert_eq!(probe(Path::new("nao-existe/bin/javaw.exe")), None);
    }
}
