//! Coleta dos arquivos do relatório, hs_err pendente, marcador de visto e falhas ao abrir (`collect` e vizinhas da 5.x).
use super::text::{drops_from_log, head, kick_from_log, java_from, mods_from_log, tail_lines, Redactor};
use super::{Gpu, Report, ReportFile, System};
use crate::config::profiles::iso_utc;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SLACK_MS: i64 = 2000;
const PENDING_MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;
const LAUNCHER_LOG_MAX: u64 = 1024 * 1024;

pub struct Collect<'a> {
    pub game_dir: &'a Path,
    pub crash_report: Option<&'a Path>,
    pub started_at_ms: Option<i64>,
    pub max_ram_mb: u64,
    pub redactor: &'a Redactor,
    pub gpus: Vec<Gpu>,
    pub tmp_dir: &'a Path,
    /// Já buscado (ou `None`): a casca pula a busca quando há quedas.
    pub events: Option<String>,
}

fn mtime_ms(path: &Path) -> Option<i64> {
    let d = fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(d.as_millis() as i64)
}

/// `since` com 2 s de folga; `None` lê sempre.
fn read_if_newer(file: &Path, since: Option<i64>) -> Option<String> {
    if let Some(s) = since {
        if mtime_ms(file)? < s - SLACK_MS {
            return None;
        }
    }
    fs::read(file).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

const LOG_WHOLE_MAX: u64 = 20 * 1024 * 1024;
const LOG_HEAD: u64 = 4 * 1024 * 1024;
const LOG_TAIL: u64 = 16 * 1024 * 1024;
const LOG_CUT_LINE: &str = "[... meio cortado ...]\n";

/// Como `read_if_newer`, mas um log enorme vem só com o começo (lista de mods) e o fim (a queda).
fn read_log(path: &Path, since: Option<i64>) -> Option<String> {
    if let Some(s) = since {
        if mtime_ms(path)? < s - SLACK_MS {
            return None;
        }
    }
    read_log_limited(path, LOG_WHOLE_MAX, LOG_HEAD, LOG_TAIL)
}

fn read_log_limited(path: &Path, whole_max: u64, head: u64, tail: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let lossy = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    if len <= whole_max {
        let mut b = Vec::new();
        f.read_to_end(&mut b).ok()?;
        return Some(lossy(&b));
    }
    let mut start = Vec::new();
    Read::take(&mut f, head).read_to_end(&mut start).ok()?;
    // Corta nas bordas de linha: o começo até o último `\n`, o fim a partir do primeiro.
    start.truncate(start.iter().rposition(|&b| b == b'\n').map_or(start.len(), |i| i + 1));
    f.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut end = Vec::new();
    Read::take(f, tail).read_to_end(&mut end).ok()?;
    let from = end.iter().position(|&b| b == b'\n').map_or(end.len(), |i| i + 1);
    Some(format!("{}{LOG_CUT_LINE}{}", lossy(&start), lossy(&end[from..])))
}

/// Sem `since` não acha nada (a 5.x comparava com `NaN`).
fn newest_matching(dir: &Path, pattern: fn(&str) -> bool, since: Option<i64>) -> Option<PathBuf> {
    let since = since?;
    let mut best: Option<(PathBuf, i64)> = None;
    for e in fs::read_dir(dir).ok()?.flatten() {
        if !pattern(&e.file_name().to_string_lossy()) {
            continue;
        }
        let Some(m) = mtime_ms(&e.path()) else { continue };
        if m >= since - SLACK_MS && best.as_ref().is_none_or(|b| m > b.1) {
            best = Some((e.path(), m));
        }
    }
    best.map(|b| b.0)
}

fn is_hs_err(name: &str) -> bool {
    name.strip_prefix("hs_err_pid")
        .and_then(|n| n.strip_suffix(".log"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn is_hang(name: &str) -> bool {
    name.strip_prefix("travamento-")
        .and_then(|n| n.strip_suffix(".txt"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

fn minecraft_hs_err(dir: &Path, since: Option<i64>) -> Option<PathBuf> {
    let file = newest_matching(dir, is_hs_err, since)?;
    let text = read_if_newer(&file, since)?;
    (text.contains("KnotClient") || text.contains("net.minecraft")).then_some(file)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn collect(c: &Collect) -> Report {
    let since = c.started_at_ms;
    let mut files = Vec::new();
    let mut raw: Vec<String> = Vec::new();
    if let Some(text) = c.crash_report.and_then(|p| read_if_newer(p, None).map(|t| (p, t))).map(|(p, t)| {
        files.push(ReportFile { name: file_name(p), content: head(&c.redactor.redact(&t)) });
        t
    }) {
        raw.push(text);
    }
    let hs = newest_matching(c.game_dir, is_hs_err, since).or_else(|| minecraft_hs_err(c.tmp_dir, since));
    if let Some((f, text)) = hs.and_then(|f| read_if_newer(&f, since).map(|t| (f, t))) {
        files.push(ReportFile { name: file_name(&f), content: head(&c.redactor.redact(&text)) });
        raw.push(text);
    }
    if let Some((f, text)) = newest_matching(&c.game_dir.join("travamentos"), is_hang, since).and_then(|f| read_if_newer(&f, since).map(|t| (f, t))) {
        files.push(ReportFile { name: file_name(&f), content: head(&c.redactor.redact(&text)) });
    }
    let log = read_log(&c.game_dir.join("logs").join("latest.log"), since);
    if let Some(log) = &log {
        files.push(ReportFile { name: "latest.log".into(), content: tail_lines(&c.redactor.redact(log)) });
    }
    if let Some(ev) = &c.events {
        files.push(ReportFile { name: "eventos-windows.txt".into(), content: head(&c.redactor.redact(ev)) });
    }
    let raw: Vec<&str> = raw.iter().map(String::as_str).collect();
    let mods = log.as_deref().map(mods_from_log).unwrap_or_default();
    Report { files, system: system(java_from(&raw), c.max_ram_mb, mods, c.gpus.clone()) }
}

pub fn system(java: String, max_ram_mb: u64, mods: Vec<String>, gpus: Vec<Gpu>) -> System {
    use sysinfo::System as Sys;
    let os = format!(
        "{} {} ({})",
        Sys::long_os_version().unwrap_or_default(),
        Sys::kernel_version().unwrap_or_default(),
        crate::mojang::node_arch()
    );
    System {
        os: os.chars().take(160).collect(),
        java,
        total_ram_mb: (crate::config::ram::total_memory() as f64 / 1_048_576.0).round() as u64,
        max_ram_mb,
        mods,
        gpus,
    }
}

/// As quedas de rede da partida e a última expulsão, do `latest.log` desta sessão.
pub fn session_drops(game_dir: &Path, started_at_ms: i64) -> (Vec<String>, Option<String>) {
    read_log(&game_dir.join("logs").join("latest.log"), Some(started_at_ms)).map_or_else(Default::default, |l| (drops_from_log(&l), kick_from_log(&l)))
}

/// A causa provável da queda (`cause::probable_cause`) no `latest.log` desta sessão e no crash report.
pub fn session_cause(game_dir: &Path, crash_report: Option<&Path>, started_at_ms: i64) -> Option<&'static str> {
    let log = read_log(&game_dir.join("logs").join("latest.log"), Some(started_at_ms)).unwrap_or_default();
    let report = crash_report.and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    super::cause::probable_cause(&format!("{report}\n{log}"))
}

pub struct Pending {
    pub game_dir: PathBuf,
    pub server_id: String,
    pub mtime_ms: i64,
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect()
}

fn game_dirs(instances: &Path) -> Vec<PathBuf> {
    let profiles = instances.join(".perfis");
    let mut dirs: Vec<PathBuf> = subdirs(instances).into_iter().filter(|d| *d != profiles).collect();
    for p in subdirs(&profiles) {
        dirs.extend(subdirs(&p));
    }
    dirs
}

pub fn pending_hs_err(instances_dir: &Path, seen_ms: Option<i64>, now_ms: i64) -> Option<Pending> {
    let since = seen_ms.unwrap_or(0).max(now_ms - PENDING_MAX_AGE_MS);
    let mut best: Option<Pending> = None;
    for game_dir in game_dirs(instances_dir) {
        let Some(file) = newest_matching(&game_dir, is_hs_err, Some(since + SLACK_MS)) else { continue };
        let Some(m) = mtime_ms(&file) else { continue };
        if m > since && best.as_ref().is_none_or(|b| m > b.mtime_ms) {
            best = Some(Pending { server_id: file_name(&game_dir), game_dir, mtime_ms: m });
        }
    }
    best
}

const SEEN_FILE: &str = "crash-visto";

pub fn read_seen(launcher_dir: &Path) -> Option<i64> {
    fs::read_to_string(launcher_dir.join(SEEN_FILE)).ok()?.trim().parse().ok()
}

pub fn write_seen(launcher_dir: &Path, ms: i64) {
    let _ = fs::create_dir_all(launcher_dir);
    let _ = fs::write(launcher_dir.join(SEEN_FILE), ms.to_string());
}

pub struct Failure {
    pub context: String,
    pub server_id: String,
    pub title: String,
    pub message: String,
    pub detail: String,
    pub at_ms: i64,
}

const LAUNCHER_LOG: &str = "launcher.log";

pub(crate) fn iso(ms: i64) -> String {
    iso_utc(ms.max(0) as u64)
}

/// Anexa ao arquivo; acima de 1 MiB o antigo vira `<arquivo>.1` (o log do launcher e o da atualização).
pub(crate) fn append_rotating(file: &Path, text: &str) {
    if fs::metadata(file).is_ok_and(|m| m.len() > LAUNCHER_LOG_MAX) {
        let mut old = file.as_os_str().to_owned();
        old.push(".1");
        let _ = fs::rename(file, old);
    }
    if let Ok(mut out) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = out.write_all(text.as_bytes());
    }
}

pub fn log_failure(launcher_dir: &Path, f: &Failure) {
    let line = format!("[{}] {} ({}): {}: {}\n{}\n\n", iso(f.at_ms), f.context, f.server_id, f.title, f.message, f.detail);
    append_rotating(&launcher_dir.join(LAUNCHER_LOG), &line);
}

pub fn launch_failure_report(launcher_dir: &Path, f: &Failure, redactor: &Redactor, gpus: Vec<Gpu>) -> Report {
    let text = format!("Description: {}\n{}: {}\nEm {}\n\n{}\n", f.context, f.title, f.message, iso(f.at_ms), f.detail);
    let mut files = vec![ReportFile { name: "falha.txt".into(), content: redactor.redact(&text) }];
    if let Some(log) = read_if_newer(&launcher_dir.join(LAUNCHER_LOG), None) {
        files.push(ReportFile { name: LAUNCHER_LOG.into(), content: tail_lines(&redactor.redact(&log)) });
    }
    Report { files, system: system("desconhecido".into(), 0, vec![], gpus) }
}

pub fn update_failure_report(launcher_dir: &Path, f: &crate::update::UpdateFailure, redactor: &Redactor, gpus: Vec<Gpu>, now_ms: i64) -> Report {
    let reason = if f.current == f.to {
        format!("A versão {} foi instalada, mas o launcher só abriu de novo {} min depois do clique.", f.to, ((now_ms - f.at_ms) as f64 / 60_000.0).round())
    } else {
        format!("O launcher continua na {}; a {} não foi instalada.", f.current, f.to)
    };
    let text = format!("Description: Falha na atualização do launcher\nDe {} para {}, clique em {}. {reason}\n", f.from, f.to, iso(f.at_ms));
    let mut files = vec![ReportFile { name: "atualizacao.txt".into(), content: text }];
    for name in [format!("{}.1", crate::update::UPDATE_LOG_FILE), crate::update::UPDATE_LOG_FILE.to_string()] {
        if let Some(log) = read_if_newer(&launcher_dir.join(&name), None) {
            files.push(ReportFile { name, content: tail_lines(&redactor.redact(&log)) });
        }
    }
    Report { files, system: system("desconhecido".into(), 0, vec![], gpus) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::time::{Duration, SystemTime};

    const NOW: i64 = 1_800_000_000_000;

    fn write_at(path: &Path, text: &str, mtime_ms: i64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let f = File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(mtime_ms as u64)).unwrap();
    }

    #[test]
    fn collect_picks_files_like_the_5x() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path();
        let started = NOW - 600_000;
        write_at(&g.join("crash-reports/c.txt"), "Description: x\nJava Version: 21\ntoken segredo123\n", NOW);
        write_at(&g.join("hs_err_pid1.log"), "# JRE version: 17\nboom", NOW);
        write_at(&g.join("hs_err_pid2.log"), "old", NOW - 3 * 3_600_000);
        write_at(&g.join("travamentos/travamento-2026-12-11.txt"), "hang", NOW);
        write_at(&g.join("logs/latest.log"), "Loading 1 mods:\n\t- a 1\n", NOW);
        let redactor = Redactor::new(&["segredo123".to_string()], None, None);
        let tmp = tempfile::tempdir().unwrap();
        let crash = g.join("crash-reports/c.txt");
        let r = collect(&Collect {
            game_dir: g,
            crash_report: Some(&crash),
            started_at_ms: Some(started),
            max_ram_mb: 4096,
            redactor: &redactor,
            gpus: vec![],
            tmp_dir: tmp.path(),
            events: Some("e".into()),
        });
        let names: Vec<&str> = r.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["c.txt", "hs_err_pid1.log", "travamento-2026-12-11.txt", "latest.log", "eventos-windows.txt"]);
        assert!(r.files[0].content.contains("token [oculto]"));
        assert_eq!(r.system.java, "21");
        assert_eq!(r.system.mods, vec!["a 1".to_string()]);
        assert_eq!(r.system.max_ram_mb, 4096);

        // Sem hs_err na pasta do jogo: o mais novo do tmp que fala de Minecraft.
        let g2 = tempfile::tempdir().unwrap();
        write_at(&tmp.path().join("hs_err_pid9.log"), "x net.minecraft y", NOW);
        write_at(&tmp.path().join("hs_err_pid8.log"), "nada", NOW - 60_000);
        let r = collect(&Collect {
            game_dir: g2.path(),
            crash_report: None,
            started_at_ms: Some(started),
            max_ram_mb: 0,
            redactor: &redactor,
            gpus: vec![],
            tmp_dir: tmp.path(),
            events: None,
        });
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].name, "hs_err_pid9.log");
    }

    #[test]
    fn session_cause_reads_the_log_and_the_crash_report() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("logs")).unwrap();
        fs::write(d.path().join("logs/latest.log"), "[10:00:00] [main/INFO]: ok\n").unwrap();
        assert_eq!(session_cause(d.path(), None, 0), None);
        let report = d.path().join("crash.txt");
        fs::write(&report, "java.lang.OutOfMemoryError: Java heap space").unwrap();
        assert_eq!(session_cause(d.path(), Some(&report), 0), Some("memory"));
    }

    #[test]
    fn read_log_keeps_head_and_tail() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("latest.log");
        let mut text = String::from("Loading 1 mods:\n\t- a 1\n");
        for i in 0..200 {
            text.push_str(&format!("[10:00:00] [main/INFO]: filler line number {i}\n"));
        }
        text.push_str("ULTIMA linha distinta\n");
        fs::write(&p, &text).unwrap();
        let out = read_log_limited(&p, 256, 64, 128).unwrap();
        assert!(out.starts_with("Loading 1 mods:\n\t- a 1\n"));
        assert!(out.contains("[... meio cortado ...]\n"));
        assert!(out.ends_with("ULTIMA linha distinta\n"));
        assert!(out.len() < 64 + 128 + 40);
        for l in out.lines() {
            assert!(l.starts_with("Loading") || l.starts_with('\t') || l.starts_with("[10:00:00] [main/INFO]: filler line number ") || l.starts_with("[...") || l == "ULTIMA linha distinta", "linha cortada: {l:?}");
        }
        let small = d.path().join("small.log");
        fs::write(&small, "um\ndois\n").unwrap();
        assert_eq!(read_log_limited(&small, 256, 64, 128).unwrap(), "um\ndois\n");
    }

    #[test]
    fn pending_hs_err_scans_profiles_and_respects_seen() {
        let d = tempfile::tempdir().unwrap();
        let i = d.path();
        write_at(&i.join("rp/hs_err_pid1.log"), "a", NOW - 7_200_000);
        write_at(&i.join(".perfis/p1/rp2/hs_err_pid2.log"), "b", NOW - 3_600_000);
        let p = pending_hs_err(i, None, NOW).unwrap();
        assert_eq!(p.server_id, "rp2");
        assert_eq!(p.mtime_ms, NOW - 3_600_000);
        assert!(p.game_dir.ends_with("rp2"));
        assert!(pending_hs_err(i, Some(NOW - 1_000), NOW).is_none());
        let old = tempfile::tempdir().unwrap();
        write_at(&old.path().join("rp/hs_err_pid1.log"), "a", NOW - 25 * 3_600_000);
        assert!(pending_hs_err(old.path(), None, NOW).is_none());
    }

    #[test]
    fn seen_marker_round_trips() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_seen(d.path()), None);
        write_seen(&d.path().join("sub"), 123);
        assert_eq!(read_seen(&d.path().join("sub")), Some(123));
    }

    #[test]
    fn session_drops_reads_latest_log() {
        let d = tempfile::tempdir().unwrap();
        write_at(
            &d.path().join("logs/latest.log"),
            "[10:00:00] [Render thread/WARN]: Client disconnected with reason: Timed out\n[10:05:00] [Render thread/WARN]: Client disconnected with reason: Kicked by an operator\n",
            NOW,
        );
        assert_eq!(session_drops(d.path(), NOW - 1000), (vec!["[10:00:00] Timed out".to_string()], Some("[10:05:00] Kicked by an operator".to_string())));
        assert_eq!(session_drops(d.path(), NOW + 60_000), (vec![], None));
    }

    #[test]
    fn failure_log_rotates_and_report_has_falha_txt() {
        let d = tempfile::tempdir().unwrap();
        let f = Failure {
            context: "Falha ao abrir o jogo".into(),
            server_id: "rp".into(),
            title: "Título".into(),
            message: "Mensagem".into(),
            detail: "detalhe".into(),
            at_ms: 0,
        };
        log_failure(d.path(), &f);
        assert_eq!(
            fs::read_to_string(d.path().join("launcher.log")).unwrap(),
            "[1970-01-01T00:00:00.000Z] Falha ao abrir o jogo (rp): Título: Mensagem\ndetalhe\n\n"
        );
        fs::write(d.path().join("launcher.log"), vec![b'x'; 1024 * 1024 + 1]).unwrap();
        log_failure(d.path(), &f);
        assert!(d.path().join("launcher.log.1").exists());
        assert!(fs::read_to_string(d.path().join("launcher.log")).unwrap().starts_with("[1970"));

        let r = launch_failure_report(d.path(), &f, &Redactor::new(&[], None, None), vec![]);
        assert!(r.files[0].content.starts_with("Description: Falha ao abrir o jogo\nTítulo: Mensagem\nEm "));
        assert_eq!(r.files[0].name, "falha.txt");
        assert_eq!(r.files[1].name, "launcher.log");
        assert_eq!(r.system.java, "desconhecido");
        assert_eq!(r.system.max_ram_mb, 0);
    }
}
