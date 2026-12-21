//! Modpacks dos jogadores: `instancias.js` da 5.x. Cada um em `<dados>/instancias/inst-xxxxxxxx/`, com o
//! `instancia.json` e a pasta `jogo`. Sem rede.

use super::{js_number, text_or_empty};
use crate::config::profiles::now_iso;
use crate::distro::js_truthy;
use crate::download::write_atomic;
use crate::launch::maven::js_string;
use serde::{Serialize, Serializer};
use serde_json::{json, Value};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const LOADERS: [&str; 4] = ["vanilla", "fabric", "forge", "neoforge"];
pub const ICON_EXT: [&str; 5] = [".png", ".jpg", ".jpeg", ".webp", ".gif"];
pub const ICON_MAX: u64 = 5 * 1024 * 1024;
pub(crate) const META: &str = "instancia.json";
/// Marca de modpack ainda sendo importado: fora da lista até ficar pronto (não dá para jogar nem apagar no meio).
pub(crate) const IMPORTING: &str = ".importando";
const EDITABLE: [&str; 14] = [
    "name", "mcVersion", "loader", "loaderVersion", "ramMb", "jvmArgs", "javaPath", "width", "height", "fullscreen",
    "lastPlayed", "playTimeMs", "source", "preset",
];

/// Um modpack, na forma do `normalize` da 5.x (as chaves do arquivo são estas, em camelCase).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    /// Nome do arquivo dentro da pasta do modpack.
    pub icon: Option<String>,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    /// Como veio do arquivo (a 5.x guarda o que estiver lá); num modpack novo, a data em ISO.
    pub created: Value,
    pub last_played: Value,
    #[serde(serialize_with = "whole_number")]
    pub play_time_ms: f64,
    pub ram_mb: Option<u64>,
    pub jvm_args: String,
    pub java_path: Option<String>,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub fullscreen: bool,
    pub source: Option<Value>,
    /// Predefinição de desempenho escolhida (`light`, `balanced`, `high`); sem ela, Personalizado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// O JS grava `1500`, não `1500.0`.
fn whole_number<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        s.serialize_i64(*n as i64)
    } else {
        s.serialize_f64(*n)
    }
}

#[derive(Debug, PartialEq)]
pub enum StoreError {
    BadId(String),
    BadName,
    BadVersion,
    NotFound(String),
    IconFormat,
    IconSize,
    Io(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::BadId(id) => write!(f, "Instância inválida: {id}"),
            StoreError::BadName => write!(f, "Nome inválido"),
            StoreError::BadVersion => write!(f, "Versão inválida"),
            StoreError::NotFound(id) => write!(f, "Instância não encontrada: {id}"),
            StoreError::IconFormat => write!(f, "Formato de imagem não aceito"),
            StoreError::IconSize => write!(f, "Imagem grande demais"),
            StoreError::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for StoreError {}

fn io_err(e: impl ToString) -> StoreError {
    StoreError::Io(e.to_string())
}

pub fn is_id(id: &str) -> bool {
    id.len() == 13 && id.starts_with("inst-") && id.as_bytes()[5..].iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn root(data: &Path) -> PathBuf {
    data.join("instancias")
}

pub fn dir(data: &Path, id: &str) -> Result<PathBuf, StoreError> {
    if !is_id(id) {
        return Err(StoreError::BadId(id.into()));
    }
    Ok(root(data).join(id))
}

pub fn game_dir(data: &Path, id: &str) -> Result<PathBuf, StoreError> {
    Ok(dir(data, id)?.join("jogo"))
}

pub fn icon_path(data: &Path, inst: &Instance) -> Option<PathBuf> {
    let icon = inst.icon.as_ref()?;
    Some(dir(data, &inst.id).ok()?.join(icon))
}

/// `trim()` do JS: espaços do Unicode e o BOM.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// 1 a 40 caracteres depois do `trim`, contados como o JS (UTF-16).
pub fn validate_name(name: &str) -> Option<String> {
    let t = js_trim(name);
    (1..=40).contains(&t.encode_utf16().count()).then(|| t.to_string())
}

/// `path.extname` em minúsculas: o ponto e o que vem depois, sem contar o ponto do começo do nome.
fn ext_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    match base.rfind('.') {
        Some(i) if i > 0 => base[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// Nome de ícone: extensão aceita e nome de uma peça só (`:` também fica de fora: no Windows seria disco ou fluxo).
fn icon_name_ok(name: &str) -> bool {
    ICON_EXT.contains(&ext_of(name).as_str()) && !name.contains(['/', '\\', ':'])
}

fn positive_round(v: &Value) -> Option<u64> {
    let n = js_number(v);
    // `Math.round` de 1e400 dá Infinity, que o JSON grava como null.
    (n > 0.0 && n.is_finite()).then(|| (n + 0.5).floor() as u64)
}

/// `normalize` da 5.x: corrige o que vier do arquivo. `None` se não for objeto.
pub fn normalize(raw: &Value, id: &str) -> Option<Instance> {
    if !(raw.is_object() || raw.is_array()) {
        return None;
    }
    let g = |k: &str| raw.get(k).unwrap_or(&Value::Null);
    let loader = g("loader").as_str().filter(|l| LOADERS.contains(l)).unwrap_or("vanilla").to_string();
    let loader_version = (loader != "vanilla" && js_truthy(g("loaderVersion"))).then(|| js_string(g("loaderVersion")));
    let play = js_number(g("playTimeMs"));
    Some(Instance {
        id: id.into(),
        name: validate_name(&text_or_empty(g("name"))).unwrap_or_else(|| "Modpack".into()),
        icon: g("icon").as_str().filter(|s| icon_name_ok(s)).map(String::from),
        mc_version: text_or_empty(g("mcVersion")),
        loader,
        loader_version,
        created: if g("created").is_null() { Value::String(now_iso()) } else { g("created").clone() },
        last_played: g("lastPlayed").clone(),
        play_time_ms: if play > 0.0 { play } else { 0.0 },
        ram_mb: positive_round(g("ramMb")),
        jvm_args: g("jvmArgs").as_str().unwrap_or("").into(),
        java_path: g("javaPath").as_str().filter(|s| !s.is_empty()).map(String::from),
        width: positive_round(g("width")),
        height: positive_round(g("height")),
        fullscreen: g("fullscreen") == &Value::Bool(true),
        source: Some(g("source")).filter(|s| s.is_object() || s.is_array()).cloned(),
        preset: g("preset").as_str().filter(|p| crate::config::preset::spec(p).is_some()).map(String::from),
    })
}

/// O que um patch do modpack grava de fato: um preset traz a memória e os argumentos dele; memória ou
/// argumentos diferentes dos atuais (sem preset no mesmo patch) voltam para Personalizado.
pub fn with_preset(patch: &Value, current: &Instance, total_mem: u64) -> Value {
    let mut out = patch.clone();
    let Some(obj) = out.as_object_mut() else { return out };
    match patch.get("preset").and_then(Value::as_str) {
        Some(id) => match (crate::config::preset::spec(id), crate::config::preset::ram_gb(id, total_mem)) {
            (Some(spec), Some(gb)) => {
                obj.insert("ramMb".into(), ((gb * 1024.0).round() as u64).into());
                obj.insert("jvmArgs".into(), spec.jvm_args.into());
            }
            _ => {
                obj.insert("preset".into(), Value::Null);
            }
        },
        None if patch.get("ramMb").is_some_and(|v| v.as_u64() != current.ram_mb)
            || patch.get("jvmArgs").is_some_and(|v| v.as_str().unwrap_or("") != current.jvm_args) =>
        {
            obj.insert("preset".into(), Value::Null);
        }
        None => {}
    }
    out
}

fn write_meta(data: &Path, inst: &Instance) -> Result<(), StoreError> {
    let file = dir(data, &inst.id)?.join(META);
    let body = serde_json::to_vec_pretty(inst).map_err(io_err)?;
    write_atomic(&file, &body).map_err(StoreError::Io)
}

/// `None` para id inválido, arquivo que falta ou JSON quebrado.
pub fn get(data: &Path, id: &str) -> Option<Instance> {
    let bytes = fs::read(dir(data, id).ok()?.join(META)).ok()?;
    let raw: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()?;
    normalize(&raw, id)
}

/// Jogado por último (ou criado, se nunca jogou) primeiro.
pub fn list(data: &Path) -> Vec<Instance> {
    let Ok(rd) = fs::read_dir(root(data)) else { return Vec::new() };
    let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_id(n)).collect();
    names.retain(|n| !root(data).join(n).join(IMPORTING).exists());
    names.sort();
    let mut out: Vec<Instance> = names.iter().filter_map(|n| get(data, n)).collect();
    let key = |i: &Instance| js_string(if i.last_played.is_null() { &i.created } else { &i.last_played });
    out.sort_by_key(|i| std::cmp::Reverse(key(i)));
    out
}

pub fn new_id() -> Result<String, StoreError> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 4];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| io_err("sem fonte de aleatório"))?;
    Ok(format!("inst-{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>()))
}

pub struct NewInstance<'a> {
    pub name: &'a str,
    pub mc_version: &'a str,
    pub loader: &'a str,
    pub loader_version: Option<&'a str>,
    pub source: Option<Value>,
}

pub fn create(data: &Path, n: NewInstance) -> Result<Instance, StoreError> {
    let name = validate_name(n.name).ok_or(StoreError::BadName)?;
    if n.mc_version.is_empty() {
        return Err(StoreError::BadVersion);
    }
    let mut id = new_id()?;
    while dir(data, &id)?.exists() {
        id = new_id()?;
    }
    let raw = json!({
        "name": name, "mcVersion": n.mc_version, "loader": n.loader, "loaderVersion": n.loader_version,
        "source": n.source, "created": now_iso()
    });
    let inst = normalize(&raw, &id).ok_or_else(|| io_err("modpack novo inválido"))?;
    fs::create_dir_all(game_dir(data, &id)?).map_err(io_err)?;
    write_meta(data, &inst)?;
    Ok(inst)
}

/// Só as chaves de `EDITABLE`; `null` apaga.
pub fn update(data: &Path, id: &str, patch: &Value) -> Result<Instance, StoreError> {
    let inst = get(data, id).ok_or_else(|| StoreError::NotFound(id.into()))?;
    let mut next = serde_json::to_value(&inst).map_err(io_err)?;
    for key in EDITABLE {
        if let Some(v) = patch.get(key) {
            next[key] = v.clone();
        }
    }
    if patch.get("name").is_some_and(|n| validate_name(&text_or_empty(n)).is_none()) {
        return Err(StoreError::BadName);
    }
    let out = normalize(&next, id).ok_or_else(|| io_err("modpack inválido"))?;
    write_meta(data, &out)?;
    Ok(out)
}

fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub fn set_icon(data: &Path, id: &str, src: &Path) -> Result<Instance, StoreError> {
    let mut inst = get(data, id).ok_or_else(|| StoreError::NotFound(id.into()))?;
    let ext = ext_of(&src.to_string_lossy());
    if !ICON_EXT.contains(&ext.as_str()) {
        return Err(StoreError::IconFormat);
    }
    if fs::metadata(src).map_err(io_err)?.len() > ICON_MAX {
        return Err(StoreError::IconSize);
    }
    let name = format!("icone-{}{ext}", now_ms());
    let d = dir(data, id)?;
    fs::copy(src, d.join(&name)).map_err(io_err)?;
    if let Some(old) = inst.icon.as_ref().filter(|old| **old != name) {
        let _ = fs::remove_file(d.join(old));
    }
    inst.icon = Some(name);
    write_meta(data, &inst)?;
    Ok(inst)
}

/// Ícone que chegou em bytes (`.mrpack`, Modrinth). A extensão é conferida antes de virar nome de arquivo.
pub fn set_icon_bytes(data: &Path, id: &str, bytes: &[u8], ext: &str) -> Result<Instance, StoreError> {
    if !ICON_EXT.contains(&ext.to_lowercase().as_str()) {
        return Err(StoreError::IconFormat);
    }
    let tmp = dir(data, id)?.join(format!(".icone-tmp{ext}"));
    fs::write(&tmp, bytes).map_err(io_err)?;
    let out = set_icon(data, id, &tmp);
    let _ = fs::remove_file(&tmp);
    out
}

pub fn clear_icon(data: &Path, id: &str) -> Result<Option<Instance>, StoreError> {
    let Some(mut inst) = get(data, id) else { return Ok(None) };
    if let Some(old) = inst.icon.take() {
        let _ = fs::remove_file(dir(data, id)?.join(old));
        write_meta(data, &inst)?;
    }
    Ok(Some(inst))
}

/// `slice(0, max)` do JS (UTF-16), sem partir um caractere.
pub(crate) fn utf16_prefix(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

/// Copia a pasta; `skip_top` vale só para o primeiro nível. Atalho é copiado como arquivo.
pub(crate) fn copy_tree(from: &Path, to: &Path, skip_top: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if skip_top.iter().any(|s| name == *s) {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        // `is_dir` do caminho segue o link: pasta ligada (junção) é copiada pelo conteúdo.
        if src.is_dir() {
            copy_tree(&src, &dst, &[])?;
        } else {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

pub fn duplicate(data: &Path, id: &str) -> Result<Instance, StoreError> {
    let src = get(data, id).ok_or_else(|| StoreError::NotFound(id.into()))?;
    let copy = create(
        data,
        NewInstance {
            name: &utf16_prefix(&format!("{} (cópia)", src.name), 40),
            mc_version: &src.mc_version,
            loader: &src.loader,
            loader_version: src.loader_version.as_deref(),
            source: src.source.clone(),
        },
    )?;
    let filled = fill_copy(data, &src, &copy.id);
    if filled.is_err() {
        // Disco cheio, arquivo preso: a cópia pela metade não fica na lista.
        let _ = fs::remove_dir_all(dir(data, &copy.id)?);
    }
    filled
}

fn fill_copy(data: &Path, src: &Instance, copy: &str) -> Result<Instance, StoreError> {
    copy_tree(&game_dir(data, &src.id)?, &game_dir(data, copy)?, &["logs", "crash-reports"]).map_err(io_err)?;
    if let Some(icon) = &src.icon {
        fs::copy(dir(data, &src.id)?.join(icon), dir(data, copy)?.join(icon)).map_err(io_err)?;
    }
    let patch = json!({
        "ramMb": src.ram_mb, "jvmArgs": src.jvm_args, "javaPath": src.java_path, "width": src.width,
        "height": src.height, "fullscreen": src.fullscreen
    });
    let mut inst = update(data, copy, &patch)?;
    if src.icon.is_some() {
        inst.icon = src.icon.clone();
        write_meta(data, &inst)?;
    }
    Ok(inst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn new_one(data: &Path, name: &str) -> Instance {
        create(data, NewInstance { name, mc_version: "1.20.1", loader: "fabric", loader_version: Some("0.16.0"), source: None }).unwrap()
    }

    #[test]
    fn ids_and_dirs() {
        assert!(is_id("inst-0123abcd"));
        for bad in ["inst-0123ABCD", "inst-0123abc", "inst-0123abcde", "../inst-0123abcd", "x-0123abcd", ""] {
            assert!(!is_id(bad), "{bad}");
        }
        let data = Path::new("dados");
        assert_eq!(dir(data, "inst-0123abcd").unwrap(), data.join("instancias").join("inst-0123abcd"));
        assert_eq!(game_dir(data, "inst-0123abcd").unwrap(), data.join("instancias").join("inst-0123abcd").join("jogo"));
        assert_eq!(dir(data, "../x"), Err(StoreError::BadId("../x".into())));
        assert_eq!(StoreError::BadId("x".into()).to_string(), "Instância inválida: x");
        let id = new_id().unwrap();
        assert!(is_id(&id), "{id}");
    }

    #[test]
    fn names_like_the_5x() {
        assert_eq!(validate_name("  Meu pack  "), Some("Meu pack".into()));
        assert_eq!(validate_name("   "), None);
        assert_eq!(validate_name(&"a".repeat(40)), Some("a".repeat(40)));
        assert_eq!(validate_name(&"a".repeat(41)), None);
        assert_eq!(validate_name(&"😀".repeat(20)), Some("😀".repeat(20)), "emoji conta 2, como no JS");
        assert_eq!(validate_name(&"😀".repeat(21)), None);
        assert_eq!(validate_name("\u{feff}x\u{feff}"), Some("x".into()), "trim do JS tira o BOM");
    }

    #[test]
    fn preset_brings_its_memory_and_args_and_manual_edits_make_it_custom() {
        let gb = crate::config::ram::GB;
        let cur = normalize(&json!({ "preset": "high", "ramMb": 6144, "jvmArgs": "-Xss2m" }), "x").unwrap();
        let with_preset = |p: &Value, total| with_preset(p, &cur, total);
        let p = with_preset(&json!({ "preset": "balanced" }), 16 * gb);
        assert_eq!(p["ramMb"], 4096);
        assert_eq!(p["jvmArgs"], crate::config::preset::spec("balanced").unwrap().jvm_args);
        assert_eq!(with_preset(&json!({ "preset": "custom" }), 16 * gb), json!({ "preset": null }));
        assert_eq!(with_preset(&json!({ "ramMb": 5000 }), 16 * gb), json!({ "ramMb": 5000, "preset": null }));
        assert_eq!(with_preset(&json!({ "fullscreen": true }), 16 * gb), json!({ "fullscreen": true }), "outra chave não mexe no preset");
        let same = json!({ "ramMb": 6144, "jvmArgs": "-Xss2m", "width": 800 });
        assert_eq!(with_preset(&same, 16 * gb), same, "Salvar com a mesma memória e argumentos não tira o preset");
        assert_eq!(normalize(&json!({ "preset": "turbo" }), "x").unwrap().preset, None);
        assert_eq!(normalize(&json!({ "preset": "high" }), "x").unwrap().preset.as_deref(), Some("high"));
    }

    #[test]
    fn normalize_fixes_whatever_is_on_disk() {
        assert_eq!(normalize(&json!({ "ramMb": "1e400" }), "x").unwrap().ram_mb, None, "Infinity vira null no JSON");
        assert_eq!(normalize(&json!("texto"), "inst-00000000"), None);
        assert_eq!(normalize(&Value::Null, "inst-00000000"), None);
        let i = normalize(
            &json!({
                "name": "  ", "loader": "quilt", "loaderVersion": "1", "icon": "../x.png", "mcVersion": 1.2,
                "playTimeMs": "1500", "ramMb": "2048.5", "jvmArgs": 5, "javaPath": "", "width": -1, "height": "abc",
                "fullscreen": "true", "source": "modrinth", "created": "2026-01-01T00:00:00.000Z"
            }),
            "inst-00000000",
        )
        .unwrap();
        assert_eq!(i.name, "Modpack");
        assert_eq!(i.loader, "vanilla");
        assert_eq!(i.loader_version, None, "vanilla nunca tem versão do carregador");
        assert_eq!(i.icon, None);
        assert_eq!(i.mc_version, "1.2");
        assert_eq!(i.play_time_ms, 1500.0);
        assert_eq!(i.ram_mb, Some(2049), "Math.round");
        assert_eq!(i.jvm_args, "");
        assert_eq!(i.java_path, None);
        assert_eq!((i.width, i.height), (None, None));
        assert!(!i.fullscreen, "só true liga");
        assert_eq!(i.source, None);
        assert_eq!(i.created, json!("2026-01-01T00:00:00.000Z"));
        assert_eq!(i.last_played, Value::Null);

        assert_eq!(normalize(&json!({ "loader": "neoforge", "loaderVersion": "21.1.77" }), "inst-00000001").unwrap().loader, "neoforge");
        let j = normalize(&json!({ "loader": "forge", "loaderVersion": "", "icon": "icone-1.PNG", "fullscreen": true, "source": { "a": 1 } }), "inst-00000000").unwrap();
        assert_eq!(j.loader_version, None, "texto vazio é falso no JS");
        assert_eq!(j.icon, Some("icone-1.PNG".into()));
        assert!(j.fullscreen);
        assert_eq!(j.source, Some(json!({ "a": 1 })));
        assert!(j.created.as_str().unwrap().ends_with('Z'), "sem created: agora, em ISO");
        for bad in ["a/b.png", "a\\b.png", "c:x.png", "x.bmp", ".png"] {
            assert_eq!(normalize(&json!({ "icon": bad }), "inst-00000000").unwrap().icon, None, "{bad}");
        }
    }

    #[test]
    fn create_get_and_list() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        assert_eq!(list(data), vec![], "sem pasta");
        assert_eq!(create(data, NewInstance { name: " ", mc_version: "1.20.1", loader: "vanilla", loader_version: None, source: None }), Err(StoreError::BadName));
        assert_eq!(create(data, NewInstance { name: "a", mc_version: "", loader: "vanilla", loader_version: None, source: None }), Err(StoreError::BadVersion));
        let a = new_one(data, "  A  ");
        assert_eq!(a.name, "A");
        assert_eq!(a.loader_version, Some("0.16.0".into()));
        assert!(game_dir(data, &a.id).unwrap().is_dir());
        assert_eq!(get(data, &a.id), Some(a.clone()));
        let text = fs::read_to_string(dir(data, &a.id).unwrap().join("instancia.json")).unwrap();
        assert!(text.contains("\n  \"name\": \"A\""), "JSON com 2 espaços: {text}");
        assert!(text.contains("\"playTimeMs\": 0,"), "número inteiro como no JS: {text}");

        let b = new_one(data, "B");
        update(data, &b.id, &json!({ "lastPlayed": "2999-01-01T00:00:00.000Z" })).unwrap();
        fs::create_dir_all(root(data).join("inst-ffffffff")).unwrap();
        fs::write(root(data).join("inst-eeeeeeee"), "não é pasta").unwrap();
        fs::create_dir_all(root(data).join("outra")).unwrap();
        let ids: Vec<String> = list(data).into_iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![b.id.clone(), a.id.clone()], "jogado por último primeiro; lixo fica de fora");
    }

    #[test]
    fn get_reads_a_bom_and_skips_broken_files() {
        let tmp = tempfile::tempdir().unwrap();
        let d = dir(tmp.path(), "inst-0000000a").unwrap();
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("instancia.json"), "\u{feff}{\"name\":\"X\"}").unwrap();
        assert_eq!(get(tmp.path(), "inst-0000000a").unwrap().name, "X");
        fs::write(d.join("instancia.json"), "{quebrado").unwrap();
        assert_eq!(get(tmp.path(), "inst-0000000a"), None);
        assert_eq!(get(tmp.path(), "../x"), None);
    }

    #[test]
    fn update_only_touches_editable_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let a = new_one(data, "A");
        let out = update(data, &a.id, &json!({ "id": "inst-99999999", "icon": "x.png", "created": "ontem", "ramMb": 3000, "fullscreen": true, "loader": "forge" })).unwrap();
        assert_eq!(out.id, a.id);
        assert_eq!(out.icon, None);
        assert_eq!(out.created, a.created);
        assert_eq!(out.ram_mb, Some(3000));
        assert!(out.fullscreen);
        assert_eq!((out.loader.as_str(), out.loader_version.as_deref()), ("forge", Some("0.16.0")));
        assert_eq!(get(data, &a.id), Some(out.clone()));
        assert_eq!(update(data, &a.id, &json!({ "ramMb": null })).unwrap().ram_mb, None, "null apaga");
        assert_eq!(update(data, &a.id, &json!({ "name": "  " })), Err(StoreError::BadName));
        assert_eq!(update(data, "inst-12345678", &json!({})), Err(StoreError::NotFound("inst-12345678".into())));
    }

    #[test]
    fn icons() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let a = new_one(data, "A");
        let src = tmp.path().join("foto.PNG");
        fs::write(&src, b"png").unwrap();
        let bmp = tmp.path().join("foto.bmp");
        fs::write(&bmp, b"bmp").unwrap();
        assert_eq!(set_icon(data, &a.id, &bmp), Err(StoreError::IconFormat));
        let big = tmp.path().join("grande.png");
        fs::File::create(&big).unwrap().set_len(ICON_MAX + 1).unwrap();
        assert_eq!(set_icon(data, &a.id, &big), Err(StoreError::IconSize));

        let first = set_icon(data, &a.id, &src).unwrap();
        let name = first.icon.clone().unwrap();
        assert!(name.starts_with("icone-") && name.ends_with(".png"), "{name}");
        let file = icon_path(data, &first).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"png");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = set_icon_bytes(data, &a.id, b"gif", ".gif").unwrap();
        assert!(!file.exists(), "o ícone velho some");
        assert_eq!(fs::read(icon_path(data, &second).unwrap()).unwrap(), b"gif");
        assert!(!dir(data, &a.id).unwrap().join(".icone-tmp.gif").exists());
        assert_eq!(set_icon_bytes(data, &a.id, b"x", "/../../x.png"), Err(StoreError::IconFormat), "extensão de fora não vira caminho");

        let cleared = clear_icon(data, &a.id).unwrap().unwrap();
        assert_eq!(cleared.icon, None);
        assert!(!icon_path(data, &second).unwrap().exists());
        assert_eq!(get(data, &a.id).unwrap().icon, None);
        assert_eq!(clear_icon(data, "inst-12345678").unwrap(), None);
    }

    #[test]
    fn a_failed_duplicate_leaves_nothing_in_the_list() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let a = new_one(data, "a");
        let png = tmp.path().join("i.png");
        fs::write(&png, b"png").unwrap();
        let icon = set_icon(data, &a.id, &png).unwrap().icon.unwrap();
        fs::remove_file(dir(data, &a.id).unwrap().join(icon)).unwrap();
        assert!(duplicate(data, &a.id).is_err());
        assert_eq!(list(data).len(), 1);
    }

    #[test]
    fn duplicate_copies_game_icon_and_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let a = new_one(data, &"a".repeat(38));
        let g = game_dir(data, &a.id).unwrap();
        for rel in ["mods/x.jar", "logs/latest.log", "crash-reports/c.txt", "config/logs/fica.txt", "options.txt"] {
            let p = g.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, rel).unwrap();
        }
        let src = tmp.path().join("i.png");
        fs::write(&src, b"png").unwrap();
        set_icon(data, &a.id, &src).unwrap();
        update(data, &a.id, &json!({ "ramMb": 4096, "jvmArgs": "-Dx=1", "javaPath": "C:/java", "width": 800, "height": 600, "fullscreen": true, "playTimeMs": 99 })).unwrap();

        let c = duplicate(data, &a.id).unwrap();
        assert_ne!(c.id, a.id);
        assert_eq!(c.name, format!("{} (", "a".repeat(38)), "corta em 40");
        assert_eq!((c.ram_mb, c.jvm_args.as_str(), c.java_path.as_deref(), c.width, c.height, c.fullscreen), (Some(4096), "-Dx=1", Some("C:/java"), Some(800), Some(600), true));
        assert_eq!(c.play_time_ms, 0.0, "tempo de jogo não vai junto");
        assert_eq!(c.loader_version, Some("0.16.0".into()));
        let cg = game_dir(data, &c.id).unwrap();
        assert!(cg.join("mods/x.jar").exists() && cg.join("options.txt").exists() && cg.join("config/logs/fica.txt").exists());
        assert!(!cg.join("logs").exists() && !cg.join("crash-reports").exists());
        let icon = icon_path(data, &c).unwrap();
        assert_eq!(fs::read(icon).unwrap(), b"png");
        assert_eq!(get(data, &c.id), Some(c));
        assert_eq!(duplicate(data, "inst-12345678"), Err(StoreError::NotFound("inst-12345678".into())));
    }
}
