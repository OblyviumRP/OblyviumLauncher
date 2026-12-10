//! O que o perfil põe por cima do modpack (`contentmanager.js`): mods, resource packs e shaders.
//!
//! - Mod desligado é renomeado para `<nome>.disabled`.
//! - Resource pack ligado fica na linha `resourcePacks` do `options.txt`.
//! - Um shader ativo por vez, gravado para OptiFine, Oculus e Iris.

pub mod describe;
pub mod error;

pub use error::{Code, ContentError, Source};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DISABLED: &str = ".disabled";
const OPTIONS_FILE: &str = "options.txt";
const PACKS_KEY: &str = "resourcePacks:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mod,
    ResourcePack,
    Shader,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Mod, Kind::ResourcePack, Kind::Shader];

    pub fn folder(self) -> &'static str {
        match self {
            Kind::Mod => "mods",
            Kind::ResourcePack => "resourcepacks",
            Kind::Shader => "shaderpacks",
        }
    }

    /// Extensão aceita (sem `.disabled`), em minúsculas.
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Mod => ".jar",
            Kind::ResourcePack | Kind::Shader => ".zip",
        }
    }

    fn matches(self, base: &str) -> bool {
        base.to_ascii_lowercase().ends_with(self.extension())
    }
}

struct ShaderConfig {
    file: &'static str,
    enabled_key: Option<&'static str>,
    off: &'static str,
}

const SHADER_CONFIGS: [ShaderConfig; 3] = [
    ShaderConfig { file: "optionsshaders.txt", enabled_key: None, off: "OFF" },
    ShaderConfig { file: "config/oculus.properties", enabled_key: Some("enableShaders"), off: "" },
    ShaderConfig { file: "config/iris.properties", enabled_key: Some("enableShaders"), off: "" },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFile {
    pub file_name: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub enabled: bool,
}

pub fn folder(game_dir: &Path, kind: Kind) -> PathBuf {
    game_dir.join(kind.folder())
}

/// Um nome de arquivo só, sem pasta: o que chega da janela não sai da pasta do tipo.
fn one_name(name: &str) -> Result<&str, ContentError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) || crate::download::safe_join(Path::new("x"), name).is_none() {
        return Err(ContentError::new(Code::Io(io::ErrorKind::NotFound), format!("Invalid file name: {name}")));
    }
    Ok(name)
}

fn read_lines(file: &Path) -> io::Result<Vec<String>> {
    let bytes = match fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    Ok(lines)
}

/// Como a 5.x: junta com `\n` e termina com `\n` (um `options.txt` com CRLF volta com LF).
fn write_lines(file: &Path, lines: &[String]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, lines.join("\n") + "\n")
}

fn get_prop<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    lines.iter().find_map(|l| l.strip_prefix(&prefix))
}

fn set_prop(lines: &mut Vec<String>, key: &str, value: &str) {
    let prefix = format!("{key}=");
    let line = format!("{prefix}{value}");
    match lines.iter().position(|l| l.starts_with(&prefix)) {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
}

fn read_packs(lines: &[String]) -> (Option<usize>, Vec<String>) {
    let Some(i) = lines.iter().position(|l| l.starts_with(PACKS_KEY)) else {
        return (None, vec!["vanilla".into()]);
    };
    let packs = match serde_json::from_str::<Value>(&lines[i][PACKS_KEY.len()..]) {
        Ok(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        _ => vec!["vanilla".into()],
    };
    (Some(i), packs)
}

/// Nomes dos resource packs ligados, na ordem de carregamento.
pub fn enabled_resource_packs(game_dir: &Path) -> io::Result<Vec<String>> {
    let (_, packs) = read_packs(&read_lines(&game_dir.join(OPTIONS_FILE))?);
    Ok(packs.into_iter().filter_map(|p| p.strip_prefix("file/").map(str::to_string)).collect())
}

fn set_enabled_resource_packs(game_dir: &Path, names: &[String]) -> io::Result<()> {
    let file = game_dir.join(OPTIONS_FILE);
    let mut lines = read_lines(&file)?;
    let (index, packs) = read_packs(&lines);
    let mut all: Vec<String> = packs.into_iter().filter(|p| !p.starts_with("file/")).collect();
    all.extend(names.iter().map(|n| format!("file/{n}")));
    let line = format!("{PACKS_KEY}{}", serde_json::to_string(&all).expect("lista de texto"));
    match index {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    write_lines(&file, &lines)
}

/// O shader ativo: o primeiro dos três arquivos com um `shaderPack` de verdade e sem `enableShaders=false`.
pub fn active_shader(game_dir: &Path) -> io::Result<Option<String>> {
    for cfg in &SHADER_CONFIGS {
        let lines = read_lines(&game_dir.join(cfg.file))?;
        let enabled = cfg.enabled_key.is_none_or(|k| get_prop(&lines, k) != Some("false"));
        if let Some(v) = get_prop(&lines, "shaderPack") {
            if !v.is_empty() && v != cfg.off && v != "(internal)" && enabled {
                return Ok(Some(v.to_string()));
            }
        }
    }
    Ok(None)
}

/// `None` desliga os shaders. Grava os três arquivos (e cria os que faltam), como a 5.x.
pub fn set_active_shader(game_dir: &Path, name: Option<&str>) -> io::Result<()> {
    for cfg in &SHADER_CONFIGS {
        let file = game_dir.join(cfg.file);
        let mut lines = read_lines(&file)?;
        set_prop(&mut lines, "shaderPack", name.unwrap_or(cfg.off));
        if let Some(k) = cfg.enabled_key {
            set_prop(&mut lines, k, if name.is_some() { "true" } else { "false" });
        }
        write_lines(&file, &lines)?;
    }
    Ok(())
}

pub fn list_files(game_dir: &Path, kind: Kind) -> io::Result<Vec<LocalFile>> {
    let dir = folder(game_dir, kind);
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect();
    // shortcut: perto do `localeCompare` (sem diferenciar maiúsculas); acentos e pontuação podem ordenar diferente.
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    let packs = if kind == Kind::ResourcePack { enabled_resource_packs(game_dir)? } else { Vec::new() };
    let shader = if kind == Kind::Shader { active_shader(game_dir)? } else { None };
    let mut files = Vec::new();
    for name in names {
        let base = match kind {
            Kind::Mod => name.strip_suffix(DISABLED).unwrap_or(&name),
            _ => &name,
        };
        let path = dir.join(&name);
        if !kind.matches(base) || !fs::metadata(&path)?.is_file() {
            continue;
        }
        let enabled = match kind {
            Kind::Mod => !name.ends_with(DISABLED),
            Kind::ResourcePack => packs.contains(&name),
            Kind::Shader => shader.as_deref() == Some(name.as_str()),
        };
        files.push(LocalFile { file_name: name, path, kind, enabled });
    }
    Ok(files)
}

/// Devolve o nome depois da mudança (mods são renomeados).
pub fn set_enabled(game_dir: &Path, kind: Kind, file_name: &str, enabled: bool) -> Result<String, ContentError> {
    let file_name = one_name(file_name)?;
    let io_err = |e: io::Error| ContentError::io(&e, &folder(game_dir, kind).join(file_name));
    match kind {
        Kind::Mod => {
            let is_enabled = !file_name.ends_with(DISABLED);
            if is_enabled == enabled {
                return Ok(file_name.to_string());
            }
            let next = if enabled { file_name[..file_name.len() - DISABLED.len()].to_string() } else { format!("{file_name}{DISABLED}") };
            let dir = folder(game_dir, kind);
            // O rename do Windows sobrescreve calado: recusa para não perder arquivo.
            if dir.join(&next).exists() {
                return Err(ContentError::new(Code::DestinationExists, format!("Destination exists: {next}")));
            }
            fs::rename(dir.join(file_name), dir.join(&next)).map_err(io_err)?;
            Ok(next)
        }
        Kind::ResourcePack => {
            let mut packs: Vec<String> = enabled_resource_packs(game_dir).map_err(io_err)?.into_iter().filter(|n| n != file_name).collect();
            if enabled {
                packs.push(file_name.to_string());
            }
            set_enabled_resource_packs(game_dir, &packs).map_err(io_err)?;
            Ok(file_name.to_string())
        }
        // Como a 5.x: desligar qualquer shader desliga o ativo.
        Kind::Shader => {
            set_active_shader(game_dir, enabled.then_some(file_name)).map_err(io_err)?;
            Ok(file_name.to_string())
        }
    }
}

/// O `removeContent` do electron.ts: pack e shader são desligados antes; o arquivo vai para a lixeira e, se ela
/// falhar, é apagado. `trash`: `instance::move_to_trash` (nos testes, um falso).
pub fn remove(game_dir: &Path, kind: Kind, file_name: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), ContentError> {
    let file_name = one_name(file_name)?;
    if kind != Kind::Mod {
        set_enabled(game_dir, kind, file_name, false)?;
    }
    let path = folder(game_dir, kind).join(file_name);
    if let Err(e) = trash(&path) {
        eprintln!("[conteudo] lixeira falhou para {}: {e}; apagando", path.display());
        let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        match gone {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(ContentError::io(&e, &path)),
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    pub(crate) fn game(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in files {
            let p = dir.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn read(dir: &Path, rel: &str) -> String {
        fs::read_to_string(dir.join(rel)).unwrap()
    }

    fn names(files: &[LocalFile]) -> Vec<(&str, bool)> {
        files.iter().map(|f| (f.file_name.as_str(), f.enabled)).collect()
    }

    fn ls(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn mods_follow_disabled_and_skip_other_files() {
        let dir = game(&[("mods/a.jar", "a"), ("mods/b.jar.disabled", "b"), ("mods/leia.txt", "x")]);
        assert_eq!(names(&list_files(dir.path(), Kind::Mod).unwrap()), [("a.jar", true), ("b.jar.disabled", false)]);
    }

    #[test]
    fn missing_folder_lists_nothing() {
        let dir = game(&[]);
        assert!(list_files(dir.path(), Kind::Shader).unwrap().is_empty());
    }

    #[test]
    fn toggling_a_mod_renames_it() {
        let dir = game(&[("mods/a.jar", "a")]);
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar", false).unwrap(), "a.jar.disabled");
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar.disabled", true).unwrap(), "a.jar");
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar", true).unwrap(), "a.jar");
        assert_eq!(ls(&dir.path().join("mods")), ["a.jar"]);
    }

    #[test]
    fn enabling_a_mod_never_overwrites() {
        let dir = game(&[("mods/a.jar", "ativo"), ("mods/a.jar.disabled", "inativo")]);
        let err = set_enabled(dir.path(), Kind::Mod, "a.jar.disabled", true).unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert!(err.detail.contains("Destination exists"));
        assert_eq!(read(dir.path(), "mods/a.jar"), "ativo");
        assert_eq!(read(dir.path(), "mods/a.jar.disabled"), "inativo");
    }

    #[test]
    fn resource_packs_live_in_options_txt_without_losing_lines() {
        let dir = game(&[
            ("resourcepacks/x.zip", "x"),
            ("resourcepacks/y.zip", "y"),
            ("options.txt", "version:3465\nresourcePacks:[\"vanilla\",\"fabric\"]\nfov:0.0\n"),
        ]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        set_enabled(dir.path(), Kind::ResourcePack, "y.zip", true).unwrap();
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", false).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "version:3465\nresourcePacks:[\"vanilla\",\"fabric\",\"file/y.zip\"]\nfov:0.0\n");
        assert_eq!(names(&list_files(dir.path(), Kind::ResourcePack).unwrap()), [("x.zip", false), ("y.zip", true)]);
    }

    #[test]
    fn resource_pack_without_options_txt_adds_the_line() {
        let dir = game(&[("resourcepacks/x.zip", "x")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "resourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
    }

    #[test]
    fn broken_resource_packs_line_counts_as_vanilla() {
        let null = game(&[("resourcepacks/x.zip", "x"), ("options.txt", "resourcePacks:null\n")]);
        assert!(enabled_resource_packs(null.path()).unwrap().is_empty());
        set_enabled(null.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(null.path(), "options.txt"), "resourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
        let obj = game(&[("options.txt", "resourcePacks:{}\n")]);
        assert!(enabled_resource_packs(obj.path()).unwrap().is_empty());
    }

    #[test]
    fn crlf_options_txt_is_rewritten_with_lf_like_5x() {
        let dir = game(&[("resourcepacks/x.zip", "x"), ("options.txt", "fov:0.0\r\nresourcePacks:[\"vanilla\"]\r\n")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "fov:0.0\nresourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
    }

    #[test]
    fn folder_packs_and_disabled_zips_are_not_listed() {
        let dir = game(&[("resourcepacks/pasta/pack.mcmeta", "{}"), ("resourcepacks/x.zip.disabled", "x"), ("resourcepacks/y.ZIP", "y")]);
        assert_eq!(names(&list_files(dir.path(), Kind::ResourcePack).unwrap()), [("y.ZIP", false)]);
    }

    #[test]
    fn one_shader_at_a_time_written_for_optifine_oculus_and_iris() {
        let dir = game(&[("shaderpacks/s1.zip", "1"), ("shaderpacks/s2.zip", "2"), ("config/oculus.properties", "maxShadowRenderDistance=32\n")]);
        set_enabled(dir.path(), Kind::Shader, "s1.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s2.zip", true).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap().as_deref(), Some("s2.zip"));
        assert_eq!(read(dir.path(), "optionsshaders.txt"), "shaderPack=s2.zip\n");
        assert_eq!(read(dir.path(), "config/oculus.properties"), "maxShadowRenderDistance=32\nshaderPack=s2.zip\nenableShaders=true\n");
        assert!(dir.path().join("config/iris.properties").exists());
        set_enabled(dir.path(), Kind::Shader, "s2.zip", false).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap(), None);
    }

    #[test]
    fn internal_or_disabled_shader_is_not_active() {
        let internal = game(&[("optionsshaders.txt", "shaderPack=(internal)\n")]);
        assert_eq!(active_shader(internal.path()).unwrap(), None);
        let off = game(&[("config/iris.properties", "shaderPack=s.zip\nenableShaders=false\n")]);
        assert_eq!(active_shader(off.path()).unwrap(), None);
        let iris = game(&[("optionsshaders.txt", "shaderPack=OFF\n"), ("config/iris.properties", "shaderPack=s.zip\n")]);
        assert_eq!(active_shader(iris.path()).unwrap().as_deref(), Some("s.zip"));
    }

    #[test]
    fn turning_off_any_shader_turns_off_the_active_one_like_5x() {
        let dir = game(&[("shaderpacks/s1.zip", "1"), ("shaderpacks/s2.zip", "2")]);
        set_enabled(dir.path(), Kind::Shader, "s1.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s2.zip", false).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap(), None);
    }

    #[test]
    fn remove_takes_the_file_and_its_activation() {
        let dir = game(&[("resourcepacks/x.zip", "x"), ("shaderpacks/s.zip", "s"), ("mods/m.jar", "m")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s.zip", true).unwrap();
        let trashed = std::sync::Mutex::new(Vec::new());
        let trash = |p: &Path| {
            trashed.lock().unwrap().push(p.file_name().unwrap().to_string_lossy().into_owned());
            fs::remove_file(p).map_err(|e| e.to_string())
        };
        remove(dir.path(), Kind::ResourcePack, "x.zip", &trash).unwrap();
        remove(dir.path(), Kind::Shader, "s.zip", &trash).unwrap();
        remove(dir.path(), Kind::Mod, "m.jar", &trash).unwrap();
        assert!(enabled_resource_packs(dir.path()).unwrap().is_empty());
        assert_eq!(active_shader(dir.path()).unwrap(), None);
        assert!(ls(&dir.path().join("resourcepacks")).is_empty());
        assert_eq!(*trashed.lock().unwrap(), ["x.zip", "s.zip", "m.jar"]);
    }

    #[test]
    fn remove_falls_back_to_delete_when_the_trash_fails() {
        let dir = game(&[("mods/m.jar", "m")]);
        remove(dir.path(), Kind::Mod, "m.jar", &|_| Err("sem lixeira".into())).unwrap();
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[test]
    fn names_from_the_window_must_be_one_file_name() {
        let dir = game(&[("mods/a.jar", "a"), ("segredo.jar", "s")]);
        for bad in ["../segredo.jar", "a/b.jar", "a\\b.jar", "..", ".", ""] {
            assert!(set_enabled(dir.path(), Kind::Mod, bad, false).is_err(), "{bad}");
            assert!(remove(dir.path(), Kind::Mod, bad, &|_| Ok(())).is_err(), "{bad}");
        }
        assert!(dir.path().join("segredo.jar").exists());
    }

    #[test]
    fn kind_names_match_the_contract() {
        assert_eq!(serde_json::to_string(&Kind::ResourcePack).unwrap(), "\"resourcepack\"");
        assert_eq!(serde_json::from_str::<Kind>("\"shader\"").unwrap(), Kind::Shader);
        assert_eq!(folder(Path::new("g"), Kind::Shader), Path::new("g").join("shaderpacks"));
    }
}
