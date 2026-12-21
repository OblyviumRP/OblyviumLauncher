//! Atualização do launcher: endereço do feed, marca de clique, log e porcentagem (`index.js` e `crashreport.js` da 5.x).
use serde::Serialize;
use std::io;
use std::path::Path;

pub const STABLE_FEED: &str = "https://launcher.oblyvium.com.br/updates/latest-tauri.json";
pub const BETA_FEED: &str = "https://launcher.oblyvium.com.br/updates/latest-tauri-beta.json";
const PENDING_FILE: &str = "atualizacao-pendente.json";
pub const UPDATE_LOG_FILE: &str = "atualizacao.log";
const UPDATE_REOPEN_MS: i64 = 5 * 60 * 1000;

/// A 5.x escreve este arquivo e a 6.0 lê: as chaves ficam em português.
#[derive(Serialize)]
pub struct Pending {
    #[serde(rename = "de")]
    pub from: String,
    #[serde(rename = "para")]
    pub to: String,
    #[serde(rename = "em")]
    pub at_ms: i64,
}

pub struct UpdateFailure {
    pub from: String,
    pub to: String,
    pub at_ms: i64,
    pub current: String,
}

pub fn feed_url(current: &str, allow_prerelease: bool, override_url: Option<&str>) -> String {
    if let Some(u) = override_url.map(str::trim).filter(|u| !u.is_empty()) {
        return u.to_string();
    }
    let prerelease = semver::Version::parse(current).is_ok_and(|v| !v.pre.is_empty());
    (if allow_prerelease || prerelease { BETA_FEED } else { STABLE_FEED }).to_string()
}

pub fn write_pending(launcher_dir: &Path, p: &Pending) -> io::Result<()> {
    std::fs::create_dir_all(launcher_dir)?;
    std::fs::write(launcher_dir.join(PENDING_FILE), serde_json::to_string(p).map_err(io::Error::other)?)
}

/// Reabriu na versão `para` dentro da janela: apaga a marca e não há falha.
pub fn pending_failure(launcher_dir: &Path, current: &str, now_ms: i64) -> Option<UpdateFailure> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(launcher_dir.join(PENDING_FILE)).ok()?).ok()?;
    let at_ms = v.get("em")?.as_f64()? as i64;
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("?").to_string();
    let (from, to) = (text("de"), text("para"));
    if current == to && now_ms - at_ms < UPDATE_REOPEN_MS {
        clear_pending(launcher_dir);
        return None;
    }
    Some(UpdateFailure { from, to, at_ms, current: current.to_string() })
}

pub fn clear_pending(launcher_dir: &Path) {
    let _ = std::fs::remove_file(launcher_dir.join(PENDING_FILE));
}

pub fn log(launcher_dir: &Path, level: &str, text: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let line = format!("[{}] [{level}] {text}\n", crate::crash::collect::iso(now));
    crate::crash::collect::append_rotating(&launcher_dir.join(UPDATE_LOG_FILE), &line);
}

pub fn percent(done: u64, total: Option<u64>) -> u8 {
    match total {
        Some(t) if t > 0 => ((done as f64 / t as f64 * 100.0).round() as u64).min(100) as u8,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crash::collect::update_failure_report;
    use crate::crash::text::Redactor;
    use std::fs;

    const MIN: i64 = 60_000;

    #[test]
    fn feed_follows_the_channel() {
        assert_eq!(feed_url("6.0.0", false, None), STABLE_FEED);
        assert_eq!(feed_url("6.0.0", true, None), BETA_FEED);
        assert_eq!(feed_url("6.0.0-beta.1", false, None), BETA_FEED);
        assert_eq!(feed_url("6.0.0", false, Some("http://127.0.0.1:8123/f.json")), "http://127.0.0.1:8123/f.json");
        assert_eq!(feed_url("6.0.0", false, Some("  ")), STABLE_FEED);
    }

    #[test]
    fn pending_marker_round_trip_and_window() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let marker = Pending { from: "6.0.0-beta.1".into(), to: "6.0.0-beta.2".into(), at_ms: 1_000 };
        write_pending(dir, &marker).unwrap();
        let raw = fs::read_to_string(dir.join("atualizacao-pendente.json")).unwrap();
        assert_eq!(raw, r#"{"de":"6.0.0-beta.1","para":"6.0.0-beta.2","em":1000}"#);
        assert!(pending_failure(dir, "6.0.0-beta.2", 1_000 + 4 * MIN).is_none());
        assert!(!dir.join("atualizacao-pendente.json").exists());

        write_pending(dir, &marker).unwrap();
        let f = pending_failure(dir, "6.0.0-beta.1", 1_000 + MIN).unwrap();
        assert_eq!((f.from.as_str(), f.to.as_str(), f.at_ms, f.current.as_str()), ("6.0.0-beta.1", "6.0.0-beta.2", 1_000, "6.0.0-beta.1"));
        assert!(dir.join("atualizacao-pendente.json").exists());
        assert!(pending_failure(dir, "6.0.0-beta.2", 1_000 + 6 * MIN).is_some());

        fs::write(dir.join("atualizacao-pendente.json"), "{quebrado").unwrap();
        assert!(pending_failure(dir, "6.0.0", 0).is_none());
        fs::write(dir.join("atualizacao-pendente.json"), r#"{"de":"a","para":"b","em":"x"}"#).unwrap();
        assert!(pending_failure(dir, "6.0.0", 0).is_none());

        clear_pending(dir);
        assert!(!dir.join("atualizacao-pendente.json").exists());
        clear_pending(dir);
    }

    #[test]
    fn update_log_rotates_over_one_mib() {
        let d = tempfile::tempdir().unwrap();
        log(d.path(), "INFO", "a");
        let text = fs::read_to_string(d.path().join("atualizacao.log")).unwrap();
        assert!(text.starts_with('[') && text.ends_with("] [INFO] a\n"), "{text:?}");
        fs::write(d.path().join("atualizacao.log"), vec![b'x'; 1024 * 1024 + 1]).unwrap();
        log(d.path(), "ERRO", "b");
        assert_eq!(fs::metadata(d.path().join("atualizacao.log.1")).unwrap().len(), 1024 * 1024 + 1);
        let text = fs::read_to_string(d.path().join("atualizacao.log")).unwrap();
        assert!(text.starts_with('[') && text.ends_with("[ERRO] b\n"));
    }

    #[test]
    fn percent_rounds_like_the_5x() {
        assert_eq!(percent(0, Some(200)), 0);
        assert_eq!(percent(1, Some(200)), 1);
        assert_eq!(percent(199, Some(200)), 100);
        assert_eq!(percent(50, None), 0);
        assert_eq!(percent(300, Some(200)), 100);
    }

    #[test]
    fn update_failure_report_matches_the_5x() {
        let d = tempfile::tempdir().unwrap();
        let t = 1_800_000_000_000;
        fs::write(d.path().join("atualizacao.log.1"), "velho segredo123\n").unwrap();
        fs::write(d.path().join("atualizacao.log"), "novo segredo123\n").unwrap();
        let redactor = Redactor::new(&["segredo123".to_string()], None, None);
        let mut f = UpdateFailure { from: "6.0.0-beta.1".into(), to: "6.0.0-beta.2".into(), at_ms: t, current: "6.0.0-beta.1".into() };
        let r = update_failure_report(d.path(), &f, &redactor, vec![], t + MIN);
        assert_eq!(r.files[0].name, "atualizacao.txt");
        let c = &r.files[0].content;
        assert!(c.starts_with("Description: Falha na atualização do launcher\nDe 6.0.0-beta.1 para 6.0.0-beta.2, clique em "), "{c}");
        assert!(c.ends_with("O launcher continua na 6.0.0-beta.1; a 6.0.0-beta.2 não foi instalada.\n"), "{c}");
        assert_eq!(r.files[1].name, "atualizacao.log.1");
        assert_eq!(r.files[2].name, "atualizacao.log");
        assert!(r.files[1].content.contains("velho [oculto]") && r.files[2].content.contains("novo [oculto]"));
        assert!(!r.files[2].content.contains("segredo123"));
        assert_eq!(r.system.java, "desconhecido");
        assert_eq!(r.system.max_ram_mb, 0);
        assert!(r.system.mods.is_empty());

        f.current = "6.0.0-beta.2".into();
        let r = update_failure_report(d.path(), &f, &redactor, vec![], t + 7 * MIN);
        assert!(r.files[0].content.ends_with("A versão 6.0.0-beta.2 foi instalada, mas o launcher só abriu de novo 7 min depois do clique.\n"));
    }
}
