//! Classpath e nativos (`classpathArg`, `_resolveMojangLibraries`, `_resolveServerLibraries`, `_nativesExtractDir`).

use super::maven::mc_version_at_least;
use super::{text, Ctx};
use crate::distro::files::local_path;
use crate::distro::Module;
use crate::download::safe_join;
use crate::mojang::rules::{library_artifact, library_compatible};
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Nome das bibliotecas de nativos do 1.19+: `grupo:artefato:versão:natives-<so>[-<arch>]`.
static NATIVES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r".+:natives-([^-]+)(?:-(.+))?").expect("regex"));

/// Objeto do JS com chave repetida: o valor muda e a posição fica a da primeira vez.
pub(super) fn put(list: &mut Vec<(String, String)>, key: String, value: String) {
    match list.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key, value)),
    }
}

/// `_processClassPathList`: o que vem depois do primeiro `.jar` sai.
pub(super) fn cut_after_jar(s: &str) -> String {
    match s.find(".jar") {
        Some(i) if i + 4 != s.len() => s[..i + 4].to_string(),
        _ => s.to_string(),
    }
}

/// Extrai os nativos de um jar, sem as entradas de pasta. `flat` (1.19+): tira o caminho do nome. Erro de gravação
/// é ignorado, como o `catch` da 5.x; nome que sairia da pasta é pulado.
pub(super) fn extract(jar: &Path, dir: &Path, exclude: &[String], flat: bool) -> Result<(), String> {
    let file = fs::File::open(jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", jar.display()))?;
    for i in 0..zip.len() {
        // Entrada que não abre (compressão sem suporte) é pulada, como o `catch` por entrada da 5.x.
        let Ok(mut entry) = zip.by_index(i) else { continue };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
        if exclude.iter().any(|x| name.contains(x.as_str())) {
            continue;
        }
        let rel = if flat { name.rsplit('/').next().unwrap_or(&name) } else { name.as_str() };
        let Some(to) = safe_join(dir, rel) else { continue };
        let mut data = Vec::new();
        if entry.read_to_end(&mut data).is_ok() {
            let _ = fs::write(&to, data);
        }
    }
    Ok(())
}

fn excludes(lib: &Value, default: &[&str]) -> Vec<String> {
    match lib.get("extract").filter(|e| !e.is_null()) {
        Some(e) => e["exclude"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
        None => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn artifact_path(lib_dir: &Path, artifact: &Value, name: &str) -> Result<PathBuf, String> {
    let rel = artifact["path"].as_str().ok_or_else(|| format!("biblioteca sem caminho: {name}"))?;
    safe_join(lib_dir, rel).ok_or_else(|| format!("caminho inválido da biblioteca {name}"))
}

/// Strings de `arguments.jvm` que a 5.x vê aqui: as do JSON da versão e, no 1.13+, as do carregador (ela junta as
/// duas listas antes).
fn jvm_strings<'a>(c: &'a Ctx) -> impl Iterator<Item = &'a str> {
    let vanilla = c.i.vanilla.pointer("/arguments/jvm").and_then(Value::as_array).into_iter().flatten();
    let loader = c.i.loader.pointer("/arguments/jvm").and_then(Value::as_array).into_iter().flatten();
    let modern = mc_version_at_least("1.13", c.i.server.mc_version());
    vanilla.chain(loader.filter(move |_| modern)).filter_map(Value::as_str)
}

/// `_nativesExtractDir`: o 26+ aponta `java.library.path` para `<nativos>/java`, com `jna`, `lwjgl` e `netty` ao lado.
fn natives_dir(c: &Ctx) -> Result<PathBuf, String> {
    let mk = |p: &Path| fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()));
    if !jvm_strings(c).any(|s| s.contains("${natives_directory}/java")) {
        mk(c.i.natives)?;
        return Ok(c.i.natives.to_path_buf());
    }
    for sub in ["java", "jna", "lwjgl", "netty"] {
        mk(&c.i.natives.join(sub))?;
    }
    Ok(c.i.natives.join("java"))
}

fn mojang_libs(c: &Ctx) -> Result<Vec<(String, String)>, String> {
    let lib_dir = c.i.common.join("libraries");
    let dir = natives_dir(c)?;
    let mut libs = Vec::new();
    for lib in c.i.vanilla["libraries"].as_array().into_iter().flatten() {
        if !library_compatible(lib, c.i.os) {
            continue;
        }
        let name = lib["name"].as_str().unwrap_or_default();
        if lib.get("natives").is_some_and(|n| !n.is_null()) {
            let artifact = library_artifact(lib, c.i.os, c.i.arch).ok_or_else(|| format!("biblioteca nativa sem arquivo para este sistema: {name}"))?;
            extract(&artifact_path(&lib_dir, artifact, name)?, &dir, &excludes(lib, &["META-INF/"]), false)?;
        } else if name.contains("natives-") {
            // Fora do formato a 5.x quebra; aqui a biblioteca é pulada.
            let Some(cap) = NATIVES.captures(name) else { continue };
            if cap.get(2).map_or("x64", |m| m.as_str()) != c.i.arch {
                continue;
            }
            let jar = artifact_path(&lib_dir, &lib["downloads"]["artifact"], name)?;
            extract(&jar, &dir, &excludes(lib, &["META-INF/", ".git", ".sha1"]), true)?;
        } else {
            let path = artifact_path(&lib_dir, &lib["downloads"]["artifact"], name)?;
            let key = name.rfind(':').map_or("", |i| &name[..i]).to_string();
            put(&mut libs, key, text(&path));
        }
    }
    Ok(libs)
}

fn module_path(c: &Ctx, m: &Module) -> Result<String, String> {
    local_path(m, c.i.common, c.i.game_dir).map(|p| text(&p)).ok_or_else(|| format!("caminho inválido do módulo {}", m.id))
}

/// `_resolveModuleLibraries`: bibliotecas (com `classpath`) dos submódulos, em profundidade.
fn module_libs(c: &Ctx, m: &Module, libs: &mut Vec<(String, String)>) -> Result<(), String> {
    for sm in &m.sub_modules {
        if sm.kind == "Library" && sm.classpath {
            put(libs, sm.versionless_id.clone(), module_path(c, sm)?);
        }
        module_libs(c, sm, libs)?;
    }
    Ok(())
}

/// `_resolveServerLibraries`. A 5.x também procura `mods.sub_modules`, que nunca existe num array: as bibliotecas
/// dos mods não entram, e aqui também não.
fn server_libs(c: &Ctx) -> Result<Vec<(String, String)>, String> {
    let mut libs = Vec::new();
    for m in &c.i.server.modules {
        if matches!(m.kind.as_str(), "ForgeHosted" | "Fabric" | "Library") {
            put(&mut libs, m.versionless_id.clone(), module_path(c, m)?);
            module_libs(c, m, &mut libs)?;
        }
    }
    Ok(libs)
}

/// `classpathArg`: jar da versão (antes do 1.17 ou com Fabric), LiteLoader, bibliotecas da Mojang com as do servidor
/// por cima (mesmo id fica na posição da Mojang).
pub(super) fn classpath(c: &Ctx) -> Result<Vec<String>, String> {
    let mut cp = Vec::new();
    if !mc_version_at_least("1.17", c.i.server.mc_version()) || c.fabric {
        let id = c.i.vanilla["id"].as_str().unwrap_or("undefined");
        let jar = safe_join(c.i.common, &format!("versions/{id}/{id}.jar")).ok_or("id inválido no JSON da versão")?;
        cp.push(text(&jar));
    }
    if let Some(ll) = &c.liteloader {
        cp.push(text(ll));
    }
    let mut libs = mojang_libs(c)?;
    for (k, v) in server_libs(c)? {
        put(&mut libs, k, v);
    }
    cp.extend(libs.into_iter().map(|(_, p)| p));
    Ok(cp.iter().map(|s| cut_after_jar(s)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jar(path: &Path, entries: &[(&str, &str)]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            if name.ends_with('/') {
                w.add_directory(*name, o).unwrap();
            } else {
                w.start_file(*name, o).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
        }
        w.finish().unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn jar_suffix_is_cut_like_process_class_path_list() {
        assert_eq!(cut_after_jar("a/b.jar"), "a/b.jar");
        assert_eq!(cut_after_jar("a/b.jar.disabled"), "a/b.jar");
        assert_eq!(cut_after_jar("a/b.zip"), "a/b.zip");
    }

    #[test]
    fn put_keeps_the_first_position_and_the_last_value() {
        let mut v = vec![("a".to_string(), "1".to_string()), ("b".into(), "2".into())];
        put(&mut v, "a".into(), "3".into());
        put(&mut v, "c".into(), "4".into());
        assert_eq!(v, [("a".to_string(), "3".to_string()), ("b".into(), "2".into()), ("c".into(), "4".into())]);
    }

    #[test]
    fn old_natives_keep_folders_and_new_natives_flatten() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.jar");
        jar(&old, &[("META-INF/M", "m"), ("a.dll", "a"), ("sub/b.dll", "b"), ("c.txt", "c"), ("pasta/", ""), ("../fora.dll", "x")]);
        let out = dir.path().join("out-old");
        std::fs::create_dir_all(&out).unwrap();
        extract(&old, &out, &["META-INF/".into(), ".txt".into()], false).unwrap();
        // `sub/b.dll` não acha a pasta e fica de fora (a 5.x registra o erro e segue); a entrada de pasta é pulada;
        // `../fora.dll` não sai da pasta.
        assert_eq!(names(&out), ["a.dll"]);
        assert!(!dir.path().join("fora.dll").exists());

        let new = dir.path().join("new.jar");
        jar(&new, &[("META-INF/M", "m"), ("x/y/a.dll", "a"), ("b.dll.sha1", "h"), ("c.git", "g"), ("pasta/", "")]);
        let out = dir.path().join("out-new");
        std::fs::create_dir_all(&out).unwrap();
        extract(&new, &out, &["META-INF/".into(), ".git".into(), ".sha1".into()], true).unwrap();
        assert_eq!(names(&out), ["a.dll"]);
    }

    #[test]
    fn missing_jar_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(extract(&dir.path().join("nao.jar"), dir.path(), &[], true).is_err());
    }
}
