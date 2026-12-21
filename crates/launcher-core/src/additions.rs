//! O `.oblyvium` (`adicoes.js`): o que o perfil põe por cima do modpack, num zip para outro jogador importar.
//! Arquivos que a Modrinth conhece vão como link; o resto vai dentro do zip.

use crate::distro::js_truthy;
use crate::download::engine::{self, Progress};
use crate::download::hash::{hash_file, same, Algo};
use crate::download::Asset;
use crate::instances::mrpack::{self, MAX_INDEX};
use crate::modrinth::Modrinth;
use crate::profile_content::{Code, ContentError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const INDEX: &str = "oblyvium-adicoes.json";
pub const EMBED: &str = "arquivos/";
pub const EXTENSION: &str = ".oblyvium";
const ALLOWED_HOSTS: [&str; 1] = ["cdn.modrinth.com"];
const OPTION_FILES: [&str; 3] = ["options.txt", "optionsof.txt", "optionsshaders.txt"];
const LINKABLE: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
const FOLDERS: [&str; 4] = ["mods", "resourcepacks", "shaderpacks", "config"];

#[derive(Debug, PartialEq, Eq)]
pub enum AdditionsError {
    NotAdditions,
    Empty,
    /// O caminho do item que falta no zip.
    Missing(String),
    BadUrl(String),
    BadPath(String),
    Io(io::ErrorKind, String),
    Download(String),
    /// Arquivos demais ou grande demais: um pacote feito para encher o disco.
    TooBig,
}

impl AdditionsError {
    fn io(e: &io::Error, what: &Path) -> Self {
        AdditionsError::Io(crate::profile_content::error::io_kind(e), format!("{}: {e}", what.display()))
    }

    /// Os textos do `MRPACK_MESSAGES` da 5.x (os de `BAD_URL` e `BAD_PATH` são os do `.mrpack`, como lá).
    pub fn user_message(&self) -> String {
        match self {
            AdditionsError::NotAdditions => "O arquivo não é um pacote de adições do Oblyvium.".into(),
            AdditionsError::Empty => "Nada para compartilhar com essas opções.".into(),
            AdditionsError::Missing(_) => "O pacote está incompleto. Peça para gerarem de novo.".into(),
            AdditionsError::BadUrl(_) => "O modpack pede arquivos de sites não permitidos e foi recusado.".into(),
            AdditionsError::BadPath(_) => "O modpack tem um caminho de arquivo inválido e foi recusado.".into(),
            AdditionsError::TooBig => "O modpack tem arquivos demais ou é grande demais e foi recusado.".into(),
            // Erros de arquivo e de download caem no `modrinthMessage`, como na 5.x.
            AdditionsError::Io(kind, d) => ContentError::new(Code::Io(*kind), d.clone()).user_message(),
            AdditionsError::Download(d) => ContentError::new(Code::Unavailable, d.clone()).user_message(),
        }
    }
}

impl std::fmt::Display for AdditionsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// O que entra no pacote (`AdditionsInclude` do contrato).
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Include {
    pub mods: bool,
    pub resourcepacks: bool,
    pub shaders: bool,
    pub configs: bool,
    pub options: bool,
}

/// Quantos itens de cada categoria (`AdditionCounts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub mods: u64,
    pub resourcepacks: u64,
    pub shaders: u64,
    pub configs: u64,
    pub options: u64,
}

/// O `servidor` do índice. As chaves do JSON ficam em português: são o formato do arquivo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerTag {
    pub id: String,
    #[serde(rename = "nome", default)]
    pub name: Option<String>,
    #[serde(default)]
    pub minecraft: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub server: ServerTag,
    pub created: Option<String>,
    pub counts: Counts,
}

/// Caminhos relativos (com `/`) dos arquivos sob `rel`, entrando nas subpastas. Pasta que não existe dá vazio;
/// `.part` (download pela metade) fica de fora. Em ordem, para o índice sair sempre igual.
fn walk(root: &Path, rel: &str) -> io::Result<Vec<String>> {
    let Ok(entries) = fs::read_dir(root.join(rel)) else { return Ok(Vec::new()) };
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort();
    let mut out = Vec::new();
    for n in names {
        let r = format!("{rel}/{n}");
        if fs::metadata(root.join(&r))?.is_dir() {
            out.extend(walk(root, &r)?);
        } else if !n.ends_with(".part") {
            out.push(r);
        }
    }
    Ok(out)
}

/// O que vai no pacote: mods `.jar` da raiz de `mods` (desligados nunca vão), resource packs inteiros, shaders sem
/// os `.txt`, `config` inteira e os três arquivos de opções que existirem.
pub fn collect(game_dir: &Path, include: &Include) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    if include.mods {
        files.extend(walk(game_dir, "mods")?.into_iter().filter(|r| r.split('/').count() == 2 && r.to_lowercase().ends_with(".jar")));
    }
    if include.resourcepacks {
        files.extend(walk(game_dir, "resourcepacks")?);
    }
    if include.shaders {
        files.extend(walk(game_dir, "shaderpacks")?.into_iter().filter(|r| !r.ends_with(".txt")));
    }
    if include.configs {
        files.extend(walk(game_dir, "config")?);
    }
    if include.options {
        files.extend(OPTION_FILES.iter().filter(|f| game_dir.join(f).exists()).map(|f| f.to_string()));
    }
    Ok(files)
}

pub fn summarize<'a>(paths: impl Iterator<Item = &'a str>) -> Counts {
    let mut c = Counts::default();
    for p in paths {
        match p.split('/').next().unwrap_or("") {
            "mods" => c.mods += 1,
            "resourcepacks" => c.resourcepacks += 1,
            "shaderpacks" => c.shaders += 1,
            "config" => c.configs += 1,
            _ => c.options += 1,
        }
    }
    c
}

fn summarize_index(files: &[Value]) -> Counts {
    summarize(files.iter().map(|f| f["path"].as_str().unwrap_or("")))
}

/// O caminho de um item do índice na pasta do jogo. Só entra o que `collect` exporta (as quatro pastas e os arquivos
/// de opções): um `.oblyvium` vem de outro jogador e não pode trocar mundos, `servers.dat` e afins. Em cima disso o
/// `mrpack::join` (`safeJoin` da 5.x e `download::safe_join`).
fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, AdditionsError> {
    let bad = || AdditionsError::BadPath(format!("Caminho inválido: {rel}"));
    let clean = rel.replace('\\', "/");
    let first = clean.split('/').next().unwrap_or("");
    let multi = clean.contains('/');
    if !((multi && FOLDERS.contains(&first)) || OPTION_FILES.contains(&clean.as_str())) {
        return Err(bad());
    }
    crate::instances::mrpack::join(root, rel).map_err(|_| bad())
}

/// Confere todos os caminhos do índice (a prévia recusa o que a importação recusaria).
fn check_paths(entries: &[Value]) -> Result<(), AdditionsError> {
    entries.iter().try_for_each(|f| safe_join(Path::new("."), f["path"].as_str().unwrap_or("")).map(drop))
}

/// O `Baixador.isValid`: com sha1 confere o hash; sem ele, o tamanho (ou só não estar vazio).
pub fn is_valid(file: &Path, sha1: Option<&str>, size: Option<u64>) -> bool {
    let Ok(meta) = fs::metadata(file) else { return false };
    if !meta.is_file() {
        return false;
    }
    match (sha1.filter(|s| !s.is_empty()), size.filter(|s| *s > 0)) {
        (Some(h), _) => hash_file(file, Algo::Sha1).is_ok_and(|got| same(&got, h)),
        (None, Some(s)) => meta.len() == s,
        (None, None) => meta.len() > 0,
    }
}

fn now_iso() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Gera o `.oblyvium` em `dest` e devolve as contagens. A Modrinth fora do ar faz tudo ir embutido.
pub async fn export_file(m: &Modrinth, game_dir: &Path, server: &ServerTag, dest: &Path, include: &Include) -> Result<Counts, AdditionsError> {
    let rels = collect(game_dir, include).map_err(|e| AdditionsError::io(&e, game_dir))?;
    if rels.is_empty() {
        return Err(AdditionsError::Empty);
    }
    let linkable: Vec<PathBuf> =
        rels.iter().filter(|r| r.split('/').count() == 2 && LINKABLE.contains(&r.split('/').next().unwrap_or(""))).map(|r| game_dir.join(r)).collect();
    let known = m.identify_files(&linkable).await.unwrap_or_default();
    let mut files = Vec::new();
    let mut embed = Vec::new();
    for r in &rels {
        let base = r.rsplit('/').next().unwrap_or(r);
        let base = base.strip_suffix(".disabled").unwrap_or(base);
        let link = known.get(&game_dir.join(r)).and_then(|v| v.files.iter().find(|f| f.filename.as_deref() == Some(base)));
        match link {
            // Sem sha1 o import recusa o link: vai embutido.
            Some(f) if !r.ends_with(".disabled") && f.hashes.contains_key("sha1") => {
                let mut e = Map::new();
                e.insert("path".into(), json!(r));
                e.insert("url".into(), json!(f.url));
                if let Some(h) = f.hashes.get("sha1") {
                    e.insert("sha1".into(), json!(h));
                }
                if let Some(s) = f.size {
                    e.insert("size".into(), json!(s));
                }
                files.push(Value::Object(e));
            }
            _ => {
                embed.push(r.clone());
                files.push(json!({ "path": r }));
            }
        }
    }
    let index = json!({
        "formato": 1,
        "servidor": { "id": server.id, "nome": server.name, "minecraft": server.minecraft },
        "criado": now_iso(),
        "files": files
    });
    crate::prepare::blocking(|| write_package(game_dir, dest, &index, &embed))?;
    Ok(summarize_index(index["files"].as_array().expect("lista")))
}

/// Grava num `.part` e troca no fim: um pacote pela metade nunca fica com o nome final.
fn write_package(game_dir: &Path, dest: &Path, index: &Value, embed: &[String]) -> Result<(), AdditionsError> {
    let tmp = crate::download::engine::part_path(dest);
    let result = (|| -> Result<(), AdditionsError> {
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| AdditionsError::io(&e, dir))?;
        }
        let out = fs::File::create(&tmp).map_err(|e| AdditionsError::io(&e, &tmp))?;
        let mut w = zip::ZipWriter::new(out);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let zerr = |e: zip::result::ZipError| AdditionsError::Io(io::ErrorKind::Other, e.to_string());
        for r in embed {
            let src = game_dir.join(r);
            let mut f = fs::File::open(&src).map_err(|e| AdditionsError::io(&e, &src))?;
            w.start_file(format!("{EMBED}{r}"), o).map_err(zerr)?;
            io::copy(&mut f, &mut w).map_err(|e| AdditionsError::io(&e, &src))?;
        }
        w.start_file(INDEX, o).map_err(zerr)?;
        io::Write::write_all(&mut w, serde_json::to_string_pretty(index).expect("json").as_bytes()).map_err(|e| AdditionsError::io(&e, &tmp))?;
        w.finish().map_err(zerr)?;
        fs::rename(&tmp, dest).map_err(|e| AdditionsError::io(&e, dest))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn open(file: &Path) -> Result<zip::ZipArchive<fs::File>, AdditionsError> {
    let f = fs::File::open(file).map_err(|e| AdditionsError::io(&e, file))?;
    let z = zip::ZipArchive::new(f).map_err(|_| AdditionsError::NotAdditions)?;
    if z.len() > mrpack::MAX_ENTRIES {
        return Err(AdditionsError::TooBig);
    }
    Ok(z)
}

fn read_index(z: &mut zip::ZipArchive<fs::File>) -> Result<Value, AdditionsError> {
    let mut s = String::new();
    let entry = z.by_name(INDEX).map_err(|_| AdditionsError::NotAdditions)?;
    entry.take(MAX_INDEX + 1).read_to_string(&mut s).map_err(|_| AdditionsError::NotAdditions)?;
    if s.len() as u64 > MAX_INDEX {
        return Err(AdditionsError::NotAdditions);
    }
    let index: Value = serde_json::from_str(&s).map_err(|_| AdditionsError::NotAdditions)?;
    if index["formato"].as_f64() != Some(1.0) || !js_truthy(&index["servidor"]["id"]) || !index["files"].is_array() {
        return Err(AdditionsError::NotAdditions);
    }
    if index["files"].as_array().is_some_and(|f| f.len() > mrpack::MAX_FILES) {
        return Err(AdditionsError::TooBig);
    }
    Ok(index)
}

fn server_of(index: &Value) -> ServerTag {
    let id = match &index["servidor"]["id"] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    ServerTag {
        id,
        name: index["servidor"]["nome"].as_str().map(str::to_string),
        minecraft: index["servidor"]["minecraft"].as_str().map(str::to_string),
    }
}

/// Servidor, data e contagens, sem importar nada.
pub fn describe(file: &Path) -> Result<Description, AdditionsError> {
    let index = read_index(&mut open(file)?)?;
    check_paths(index["files"].as_array().expect("conferido"))?;
    Ok(Description {
        server: server_of(&index),
        created: index["criado"].as_str().map(str::to_string),
        counts: summarize_index(index["files"].as_array().expect("conferido")),
    })
}

/// Importa na pasta do jogo. Tudo é conferido antes de escrever (caminhos, sites, embutidos que faltam); depois os
/// links que não estão válidos no disco são baixados, e por fim os embutidos sobrescrevem o que houver.
// shortcut: lê o zip dentro do async; pacotes grandes param uma thread do runtime até acabar. Mover para blocking se pesar.
pub async fn import_file(
    client: &reqwest::Client,
    game_dir: &Path,
    file: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Counts, AdditionsError> {
    let mut z = open(file)?;
    let index = read_index(&mut z)?;
    let entries = index["files"].as_array().expect("conferido");
    let mut downloads = Vec::new();
    let mut embedded = Vec::new();
    for f in entries {
        let rel = f["path"].as_str().unwrap_or("");
        let dest = safe_join(game_dir, rel)?;
        match f["url"].as_str().filter(|u| !u.is_empty()) {
            Some(url) => {
                let allowed = url::Url::parse(url)
                    .is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h)) && u.username().is_empty());
                if !allowed {
                    return Err(AdditionsError::BadUrl(format!("Download fora dos sites permitidos: {rel}")));
                }
                let sha1 = f["sha1"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| AdditionsError::Missing(rel.to_string()))?;
                let size = f["size"].as_u64();
                if !is_valid(&dest, Some(sha1), size) {
                    downloads.push(Asset { url: url.to_string(), path: dest, size, hash: Some((Algo::Sha1, sha1.to_string())) });
                }
            }
            None => {
                let name = format!("{EMBED}{rel}");
                if z.by_name(&name).is_err() {
                    return Err(AdditionsError::Missing(rel.to_string()));
                }
                embedded.push((dest, name));
            }
        }
    }
    if !downloads.is_empty() {
        engine::download_all(client, &downloads, &engine::Options::default(), cancel, progress).await.map_err(|e| AdditionsError::Download(e.to_string()))?;
    }
    extract_embedded(&mut z, embedded, mrpack::MAX_OVERRIDES)?;
    Ok(summarize_index(entries))
}

/// Embutidos com limite por arquivo e na soma (`left`).
fn extract_embedded(z: &mut zip::ZipArchive<fs::File>, embedded: Vec<(PathBuf, String)>, mut left: u64) -> Result<(), AdditionsError> {
    for (dest, name) in embedded {
        let mut entry = z.by_name(&name).map_err(|e| AdditionsError::Io(io::ErrorKind::Other, e.to_string()))?;
        left -= copy_embedded(&mut entry, &dest, mrpack::MAX_ENTRY.min(left), &name)?;
    }
    Ok(())
}

/// Grava num `.part` e só então troca: uma entrada corrompida ou grande demais não corta o arquivo do jogador.
fn copy_embedded(entry: &mut dyn io::Read, dest: &Path, max: u64, name: &str) -> Result<u64, AdditionsError> {
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = mrpack::copy_limited(entry, &part, max, name)
        .map_err(|e| match e {
            mrpack::MrpackError::TooBig(_) => AdditionsError::TooBig,
            e => AdditionsError::Io(io::ErrorKind::Other, format!("{e:?}")),
        })
        .and_then(|n| fs::rename(&part, dest).map(|()| n).map_err(|e| AdditionsError::Io(e.kind(), e.to_string())));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_oversized_embedded_entry_leaves_the_existing_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("options.txt");
        fs::write(&dest, "keybinds").unwrap();
        let mut big: &[u8] = &[7u8; 100];
        assert!(copy_embedded(&mut big, &dest, 10, "x").is_err());
        assert_eq!(fs::read_to_string(&dest).unwrap(), "keybinds");
        assert!(!dir.path().join("options.txt.part").exists());
        let mut ok: &[u8] = b"novo";
        copy_embedded(&mut ok, &dest, 10, "x").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "novo");
    }
    use crate::download::hash::{hex_of, Algo};
    use crate::modrinth::fake;
    use crate::profile_content::tests::game;
    use serde_json::json;
    use std::io::Write;

    fn all() -> Include {
        Include { mods: true, resourcepacks: true, shaders: true, configs: true, options: true }
    }

    fn tag() -> ServerTag {
        ServerTag { id: "oblyvium".into(), name: Some("Oblyvium RP".into()), minecraft: Some("1.20.1".into()) }
    }

    fn offline() -> Modrinth {
        Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap()
    }

    fn client() -> reqwest::Client {
        reqwest::Client::new()
    }

    /// Um `.oblyvium` feito à mão: índice e arquivos embutidos.
    fn package(dir: &Path, index: &Value, embedded: &[(&str, &str)]) -> PathBuf {
        let path = dir.join("pacote.oblyvium");
        let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        w.start_file(INDEX, o).unwrap();
        w.write_all(serde_json::to_string_pretty(index).unwrap().as_bytes()).unwrap();
        for (rel, body) in embedded {
            w.start_file(format!("{EMBED}{rel}"), o).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        path
    }

    fn index_of(file: &Path) -> Value {
        let mut z = zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name(INDEX).unwrap().read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn no_progress(_: crate::download::engine::Progress) {}

    #[test]
    fn a_package_made_to_fill_the_disk_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let many: Vec<Value> = (0..=mrpack::MAX_FILES).map(|i| json!({ "path": format!("config/{i}") })).collect();
        let p = package(dir.path(), &json!({ "formato": 1, "servidor": { "id": "x" }, "files": many }), &[]);
        assert!(matches!(describe(&p), Err(AdditionsError::TooBig)));

        let p = package(dir.path(), &json!({ "formato": 1, "servidor": { "id": "x" }, "files": [] }), &[("config/a", "12345"), ("config/b", "12345")]);
        let files = || ["a", "b"].map(|n| (dir.path().join(n), format!("{EMBED}config/{n}"))).to_vec();
        let run = |left| extract_embedded(&mut open(&p).unwrap(), files(), left);
        assert!(matches!(run(9), Err(AdditionsError::TooBig)), "o limite é na soma, não por arquivo");
        assert!(run(10).is_ok());
    }

    #[test]
    fn collect_follows_the_5x_rules() {
        let dir = game(&[
            ("mods/a.jar", "a"),
            ("mods/B.JAR", "b"),
            ("mods/c.jar.disabled", "c"),
            ("mods/sub/d.jar", "d"),
            ("mods/leia.txt", "x"),
            ("resourcepacks/p.zip", "p"),
            ("resourcepacks/pasta/pack.mcmeta", "{}"),
            ("resourcepacks/baixando.zip.part", "x"),
            ("shaderpacks/s.zip", "s"),
            ("shaderpacks/s.zip.txt", "config do shader"),
            ("config/a/b.toml", "b"),
            ("options.txt", "fov:0"),
            ("optionsshaders.txt", "shaderPack=s.zip"),
        ]);
        let got = collect(dir.path(), &all()).unwrap();
        assert_eq!(got, [
            "mods/B.JAR", "mods/a.jar",
            "resourcepacks/p.zip", "resourcepacks/pasta/pack.mcmeta",
            "shaderpacks/s.zip",
            "config/a/b.toml",
            "options.txt", "optionsshaders.txt",
        ]);
        let only_mods = Include { mods: true, ..Include::default() };
        assert_eq!(collect(dir.path(), &only_mods).unwrap(), ["mods/B.JAR", "mods/a.jar"]);
        assert!(collect(game(&[]).path(), &all()).unwrap().is_empty());
    }

    #[test]
    fn summarize_counts_by_top_folder() {
        let c = summarize(["mods/a.jar", "resourcepacks/p.zip", "shaderpacks/s.zip", "config/x", "options.txt", "saves/w/level.dat"].into_iter());
        assert_eq!(c, Counts { mods: 1, resourcepacks: 1, shaders: 1, configs: 1, options: 2 });
    }

    #[tokio::test]
    async fn nothing_to_share_is_empty() {
        let dir = game(&[("mods/a.jar.disabled", "a")]);
        let dest = dir.path().join("saida.oblyvium");
        let err = export_file(&offline(), dir.path(), &tag(), &dest, &all()).await.unwrap_err();
        assert_eq!(err, AdditionsError::Empty);
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn round_trip_without_modrinth_embeds_everything() {
        let src = game(&[("mods/caseiro.jar", "feito em casa"), ("config/a/b.toml", "b = 1"), ("options.txt", "fov:0.5")]);
        let out = tempfile::tempdir().unwrap();
        let dest = out.path().join("sub/pacote.oblyvium");
        let counts = export_file(&offline(), src.path(), &tag(), &dest, &all()).await.unwrap();
        assert_eq!(counts, Counts { mods: 1, resourcepacks: 0, shaders: 0, configs: 1, options: 1 });
        let index = index_of(&dest);
        assert_eq!(index["formato"], 1);
        assert_eq!(index["servidor"], json!({ "id": "oblyvium", "nome": "Oblyvium RP", "minecraft": "1.20.1" }));
        assert!(index["criado"].as_str().unwrap().ends_with('Z'));
        assert_eq!(index["files"], json!([{ "path": "mods/caseiro.jar" }, { "path": "config/a/b.toml" }, { "path": "options.txt" }]));

        let d = describe(&dest).unwrap();
        assert_eq!((d.server.id.as_str(), d.counts.mods), ("oblyvium", 1));

        let target = game(&[("options.txt", "fov:1.0")]);
        let got = import_file(&client(), target.path(), &dest, &AtomicBool::new(false), &no_progress).await.unwrap();
        assert_eq!(got, counts);
        assert_eq!(fs::read_to_string(target.path().join("mods/caseiro.jar")).unwrap(), "feito em casa");
        assert_eq!(fs::read_to_string(target.path().join("options.txt")).unwrap(), "fov:0.5", "embutido sobrescreve");
    }

    #[tokio::test]
    async fn export_links_files_modrinth_knows_unless_disabled() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let src = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("resourcepacks/pacote-1.0.zip.disabled", "pacote 1.0"), ("mods/caseiro.jar", "c")]);
        let dest = src.path().join("p.oblyvium");
        export_file(&m, src.path(), &tag(), &dest, &all()).await.unwrap();
        let files = index_of(&dest)["files"].clone();
        let sodium = files.as_array().unwrap().iter().find(|f| f["path"] == "mods/sodium-1.0.jar").unwrap().clone();
        assert_eq!(sodium["url"], format!("{}/files/sodium-1.0.jar", fake.base()));
        assert_eq!(sodium["sha1"], hex_of(Algo::Sha1, b"sodium 1.0"));
        assert_eq!(sodium["size"], 10);
        let pack = files.as_array().unwrap().iter().find(|f| f["path"] == "resourcepacks/pacote-1.0.zip.disabled").unwrap().clone();
        assert_eq!(pack, json!({ "path": "resourcepacks/pacote-1.0.zip.disabled" }));
        let mut z = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
        assert!(z.by_name("arquivos/mods/sodium-1.0.jar").is_err());
        assert!(z.by_name("arquivos/resourcepacks/pacote-1.0.zip.disabled").is_ok());
    }

    #[test]
    fn anything_but_an_additions_package_is_not_additions() {
        let dir = tempfile::tempdir().unwrap();
        let not_zip = dir.path().join("x.oblyvium");
        fs::write(&not_zip, "não sou zip").unwrap();
        assert_eq!(describe(&not_zip).unwrap_err(), AdditionsError::NotAdditions);
        for index in [
            json!({ "formato": 2, "servidor": { "id": "a" }, "files": [] }),
            json!({ "formato": 1, "servidor": {}, "files": [] }),
            json!({ "formato": 1, "servidor": { "id": "" }, "files": [] }),
            json!({ "formato": 1, "servidor": { "id": "a" }, "files": {} }),
        ] {
            let sub = tempfile::tempdir().unwrap();
            assert_eq!(describe(&package(sub.path(), &index, &[])).unwrap_err(), AdditionsError::NotAdditions, "{index}");
        }
        let broken = dir.path().join("quebrado.oblyvium");
        let mut w = zip::ZipWriter::new(fs::File::create(&broken).unwrap());
        w.start_file(INDEX, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"{ nada").unwrap();
        w.finish().unwrap();
        assert_eq!(describe(&broken).unwrap_err(), AdditionsError::NotAdditions);
    }

    #[tokio::test]
    async fn bad_paths_and_hosts_are_refused_before_writing_anything() {
        let dir = tempfile::tempdir().unwrap();
        let target = game(&[]);
        for bad in ["../fora.txt", "/raiz.txt", "C:/x.txt", "c:x.txt", "a//b.txt", "a/./b.txt", "a/../b.txt", "a\\..\\b.txt", "", "con.txt"] {
            let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "options.txt" }, { "path": bad }] });
            let file = package(dir.path(), &index, &[("options.txt", "ok"), (bad, "x")]);
            let err = import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap_err();
            assert!(matches!(err, AdditionsError::BadPath(_)), "{bad}: {err:?}");
        }
        for url in [
            "https://evil.com/x.jar",
            "nada",
            "http://cdn.modrinth.com.evil.com/x.jar",
            "http://cdn.modrinth.com/data/A/x.jar",
            "https://usuario@cdn.modrinth.com/data/A/x.jar",
        ] {
            let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "options.txt" }, { "path": "mods/x.jar", "url": url }] });
            let file = package(dir.path(), &index, &[("options.txt", "ok")]);
            let err = import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap_err();
            assert!(matches!(err, AdditionsError::BadUrl(_)), "{url}");
        }
        assert!(fs::read_dir(target.path()).unwrap().next().is_none());
    }

    #[tokio::test]
    async fn missing_embedded_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "mods/x.jar" }] });
        let err = import_file(&client(), game(&[]).path(), &package(dir.path(), &index, &[]), &AtomicBool::new(false), &no_progress).await.unwrap_err();
        assert_eq!(err, AdditionsError::Missing("mods/x.jar".into()));
    }

    #[tokio::test]
    async fn paths_outside_what_collect_exports_are_refused_and_nothing_is_touched() {
        let dir = tempfile::tempdir().unwrap();
        let target = game(&[("saves/mundo/level.dat", "original"), ("servers.dat", "lista")]);
        for bad in ["saves/mundo/level.dat", "servers.dat", "oblyvium/em-uso.txt", "defaultconfigs/x.toml", "mods", "Optionsx.txt"] {
            let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "options.txt" }, { "path": bad }] });
            let file = package(dir.path(), &index, &[("options.txt", "novo"), (bad, "invadido")]);
            let err = describe(&file).unwrap_err();
            assert!(matches!(err, AdditionsError::BadPath(_)), "describe {bad}: {err:?}");
            let err = import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap_err();
            assert!(matches!(err, AdditionsError::BadPath(_)), "import {bad}: {err:?}");
        }
        assert_eq!(fs::read_to_string(target.path().join("saves/mundo/level.dat")).unwrap(), "original");
        assert_eq!(fs::read_to_string(target.path().join("servers.dat")).unwrap(), "lista");
        assert!(!target.path().join("options.txt").exists());
    }

    #[tokio::test]
    async fn the_folders_and_option_files_collect_exports_are_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["mods/a.jar", "resourcepacks/p.zip", "shaderpacks/s.zip", "config/a/b.toml", "options.txt", "optionsof.txt", "optionsshaders.txt"];
        let files: Vec<Value> = paths.iter().map(|p| json!({ "path": p })).collect();
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": files });
        let embedded: Vec<(&str, &str)> = paths.iter().map(|p| (*p, "x")).collect();
        let file = package(dir.path(), &index, &embedded);
        assert_eq!(describe(&file).unwrap().counts, Counts { mods: 1, resourcepacks: 1, shaders: 1, configs: 1, options: 3 });
        let target = game(&[]);
        import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap();
        assert!(target.path().join("config/a/b.toml").exists());
    }

    #[test]
    fn oversized_index_is_not_additions() {
        let dir = tempfile::tempdir().unwrap();
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [], "x": "a".repeat(crate::instances::mrpack::MAX_INDEX as usize) });
        assert_eq!(describe(&package(dir.path(), &index, &[])).unwrap_err(), AdditionsError::NotAdditions);
    }

    #[tokio::test]
    async fn links_already_valid_on_disk_are_not_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let target = game(&[("mods/sodium.jar", "sodium 1.0")]);
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [
            { "path": "mods/sodium.jar", "url": "https://cdn.modrinth.com/data/A/sodium.jar", "sha1": hex_of(Algo::Sha1, b"sodium 1.0"), "size": 10 }
        ] });
        // Nenhum pedido sai: o cliente nem tem para onde ir.
        let got = import_file(&client(), target.path(), &package(dir.path(), &index, &[]), &AtomicBool::new(false), &no_progress).await.unwrap();
        assert_eq!(got.mods, 1);
        let no_hash = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "mods/x.jar", "url": "https://cdn.modrinth.com/data/B/x.jar", "size": 4 }] });
        let e = import_file(&client(), target.path(), &package(dir.path(), &no_hash, &[]), &AtomicBool::new(false), &no_progress).await.unwrap_err();
        assert_eq!(e, AdditionsError::Missing("mods/x.jar".into()));
    }

    #[test]
    fn is_valid_matches_the_baixador() {
        let dir = game(&[("a", "abc"), ("vazio", "")]);
        let sha = hex_of(Algo::Sha1, b"abc");
        assert!(is_valid(&dir.path().join("a"), Some(sha.to_uppercase().as_str()), None));
        assert!(!is_valid(&dir.path().join("a"), Some("00"), Some(3)));
        assert!(is_valid(&dir.path().join("a"), None, Some(3)));
        assert!(!is_valid(&dir.path().join("a"), None, Some(4)));
        assert!(is_valid(&dir.path().join("a"), None, None));
        assert!(!is_valid(&dir.path().join("vazio"), None, None));
        assert!(!is_valid(&dir.path().join("nao-existe"), None, None));
        assert!(!is_valid(dir.path(), None, None));
    }
}
