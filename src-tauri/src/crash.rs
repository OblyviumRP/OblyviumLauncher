//! Comandos dos relatórios de queda, de falha ao abrir e de log (electron.ts 608–735 da 5.x).
use crate::commands::{self, now_ms, AppState, UserErr};
use crate::{content, play};
use launcher_core::config::{profiles::config_key, Config};
use launcher_core::crash::collect::{self, Collect, Failure};
use launcher_core::crash::net::{self, Checks, Sent};
use launcher_core::crash::text::{drop_file, ram_mb, Redactor};
use launcher_core::crash::{windows, Report, ReportFile, System};
use launcher_core::download::hash::{hash_file, Algo};
use launcher_core::{download, status, update};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, State};

const COOLDOWN_MS: i64 = 10 * 60_000;
const KEPT_HASHES: usize = 50;
const LOG_WINDOW_MS: i64 = 3 * 3_600_000;
const PENDING_BACK_MS: i64 = 60_000;
const UNKNOWN: &str = "desconhecido";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FailureText {
    pub title: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub from: String,
    pub to: String,
}

/// O `CrashDraft` da tela.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CrashDraft {
    pub server_id: String,
    pub code: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_hash: Option<String>,
    pub files: Vec<ReportFile>,
    pub system: System,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drops: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<UpdateInfo>,
    /// O servidor expulsou (`[hh:mm:ss] motivo`): a tela só avisa o motivo, sem arquivos nem envio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kick: Option<String>,
    /// O que fazer com essa expulsão, pelo `kickHelp` da distribuição (a staff muda sem release do launcher).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kick_help: Option<KickHelp>,
    /// A causa provável da queda (`memory`, `java`, `missingMod`, `driver`): a tela diz o que fazer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KickHelp {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A primeira regra do `kickHelp` (`[{match, text, label?, url?}]`) cujo `match` aparece no motivo, sem maiúsculas.
/// Link só https; regra sem `match` ou `text` é ignorada.
fn kick_help(rules: &Value, kick: &str) -> Option<KickHelp> {
    let kick = kick.to_lowercase();
    rules.as_array()?.iter().find_map(|r| {
        let needle = r["match"].as_str().filter(|m| !m.is_empty())?.to_lowercase();
        let text = r["text"].as_str()?;
        kick.contains(&needle).then(|| {
            let url = r["url"].as_str().filter(|u| u.starts_with("https://")).map(str::to_string);
            KickHelp { text: text.into(), label: url.as_ref().and(r["label"].as_str()).map(str::to_string), url }
        })
    })
}

/// `relatorios.json`: quando saiu o último relatório de log e os hashes dos logs já enviados.
#[derive(Debug, PartialEq)]
pub struct ReportState {
    pub last: i64,
    pub hashes: Vec<String>,
}

impl ReportState {
    const FILE: &'static str = "relatorios.json";

    /// Arquivo ausente ou quebrado vira o estado vazio.
    pub fn read(file: &Path) -> Self {
        let raw: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let hashes = raw["hashes"].as_array().map(|a| a.iter().filter_map(|h| h.as_str().map(str::to_string)).collect()).unwrap_or_default();
        ReportState { last: raw["last"].as_i64().unwrap_or(0), hashes }
    }

    pub fn with_sent(&self, hash: &str, now_ms: i64) -> Self {
        let mut hashes = self.hashes.clone();
        hashes.push(hash.to_string());
        hashes.drain(..hashes.len().saturating_sub(KEPT_HASHES));
        ReportState { last: now_ms, hashes }
    }

    fn write(&self, file: &Path) {
        let _ = std::fs::write(file, serde_json::json!({ "last": self.last, "hashes": self.hashes }).to_string());
    }
}

pub fn check_log_report(state: &ReportState, hash: &str, now_ms: i64) -> Result<(), UserErr> {
    if state.hashes.iter().any(|h| h == hash) {
        return Err(UserErr::new("Log já enviado", "Este log já foi enviado para a staff. Abra o jogo de novo para gerar um log novo."));
    }
    let wait = state.last + COOLDOWN_MS - now_ms;
    if wait > 0 {
        let min = (wait + 59_999) / 60_000;
        return Err(UserErr::new("Aguarde para enviar de novo", "Você enviou um relatório há pouco. Tente de novo em {min} min.").with_var("min", &min.to_string()));
    }
    Ok(())
}

/// Os tokens de todas as contas, para sair `[oculto]` nos relatórios.
pub fn secrets(c: &Config) -> Vec<String> {
    let db = c.value()["authenticationDatabase"].as_object();
    db.into_iter()
        .flat_map(|m| m.values())
        .flat_map(|a| [&a["accessToken"], &a["microsoft"]["access_token"], &a["microsoft"]["refresh_token"]])
        .filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
        .collect()
}

pub fn redactor(c: &Config) -> Redactor {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).ok();
    Redactor::new(&secrets(c), home.as_deref(), user.as_deref())
}

pub fn max_ram_mb(c: &Config, key: &str) -> u64 {
    ram_mb(c.value()["javaConfig"][key]["maxRAM"].as_str().unwrap_or_default())
}

/// `failed` da 5.x: guarda a falha para o relatório e escreve no `launcher.log`; devolve o erro como veio.
pub fn failed(state: &AppState, context: &str, server_id: &str, err: &UserErr) -> UserErr {
    let f = Failure {
        context: context.into(),
        server_id: server_id.into(),
        title: err.title().into(),
        message: err.message().into(),
        // Não há pilha do JS: o detalhe é a própria mensagem.
        detail: err.message().into(),
        at_ms: now_ms(),
    };
    collect::log_failure(&state.launcher_dir, &f);
    *play::lock(&state.play.last_failure) = Some(f);
    err.clone()
}

fn mtime_ms(file: &Path) -> Option<i64> {
    Some(std::fs::metadata(file).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// O PowerShell leva segundos: sempre fora da thread do app.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tauri::async_runtime::spawn_blocking(f).await.ok()
}

struct Job {
    game_dir: PathBuf,
    crash_report: Option<PathBuf>,
    started_at_ms: i64,
    max_ram_mb: u64,
    redactor: Redactor,
    /// Com quedas do servidor os eventos do Windows ficam de fora.
    windows_events: bool,
}

fn run_collect(j: Job) -> Report {
    let gpus = windows::gpus(&windows::powershell);
    let events = if j.windows_events { windows::events_since(Some(j.started_at_ms), now_ms(), &windows::powershell) } else { None };
    collect::collect(&Collect {
        game_dir: &j.game_dir,
        crash_report: j.crash_report.as_deref(),
        started_at_ms: Some(j.started_at_ms),
        max_ram_mb: j.max_ram_mb,
        redactor: &j.redactor,
        gpus,
        tmp_dir: &std::env::temp_dir(),
        events,
    })
}

fn draft(server_id: String, code: i32, r: Report) -> CrashDraft {
    CrashDraft { server_id, code, manual: false, log_hash: None, files: r.files, system: r.system, drops: None, failure: None, update: None, kick: None, kick_help: None, cause: None }
}

#[tauri::command]
pub async fn prepare_crash_report(app: AppHandle, state: State<'_, AppState>) -> Result<Option<CrashDraft>, ()> {
    let Some(e) = play::lock(&state.play.last_exit).clone() else { return Ok(None) };
    let Some(code) = e.code else { return Ok(None) };
    // Modpack do jogador: a staff não ajuda ali, então sem relatório; só a causa provável, quando dá para ver.
    if e.instance {
        if code == 0 {
            return Ok(None);
        }
        let (dir, report, at) = (e.game_dir.clone(), e.crash_report.clone(), e.started_at_ms);
        let Some(cause) = blocking(move || collect::session_cause(&dir, report.as_deref(), at)).await.flatten() else { return Ok(None) };
        let system = collect::system(String::new(), 0, vec![], vec![]);
        return Ok(Some(CrashDraft { cause: Some(cause.into()), ..draft(e.server_id, code, Report { files: vec![], system }) }));
    }
    let (drops, kick) = if code == 0 {
        let (dir, at) = (e.game_dir.clone(), e.started_at_ms);
        blocking(move || collect::session_drops(&dir, at)).await.unwrap_or_default()
    } else {
        (vec![], None)
    };
    if code == 0 && drops.is_empty() {
        let Some(kick) = kick else { return Ok(None) };
        let system = collect::system(String::new(), 0, vec![], vec![]);
        let help = commands::distro(&state).and_then(|d| kick_help(&d.raw["kickHelp"], &kick));
        return Ok(Some(CrashDraft { kick: Some(kick), kick_help: help, ..draft(e.server_id, code, Report { files: vec![], system }) }));
    }
    let (redactor, max_ram) = {
        let c = commands::lock(&state);
        (redactor(&c), e.config_key.as_deref().map_or(0, |k| max_ram_mb(&c, k)))
    };
    let job = Job {
        game_dir: e.game_dir.clone(),
        crash_report: e.crash_report.clone(),
        started_at_ms: e.started_at_ms,
        max_ram_mb: max_ram,
        redactor,
        windows_events: drops.is_empty(),
    };
    // A coleta roda enquanto o teste de rede espera.
    let collecting = tauri::async_runtime::spawn_blocking(move || run_collect(job));
    let address = commands::distro(&state).and_then(|d| d.server(&e.server_id).and_then(|s| s.raw["address"].as_str().and_then(status::parse_address)));
    let network = match address {
        Some((host, port)) => match download::client(&app.package_info().version.to_string()) {
            Ok(client) => Some(net::network_check(&host, port, &Checks::live(&client)).await),
            Err(_) => None,
        },
        None => None,
    };
    let Ok(mut report) = collecting.await else { return Ok(None) };
    if let Some(content) = network {
        report.files.push(ReportFile { name: "conexao.txt".into(), content });
    }
    if !drops.is_empty() {
        report.files.insert(0, ReportFile { name: "queda.txt".into(), content: drop_file(&drops) });
    }
    let (dir, crash_file, at) = (e.game_dir.clone(), e.crash_report.clone(), e.started_at_ms);
    let cause = if drops.is_empty() { blocking(move || collect::session_cause(&dir, crash_file.as_deref(), at)).await.flatten() } else { None };
    let mut d = draft(e.server_id, code, report);
    d.drops = (!drops.is_empty()).then_some(drops);
    d.cause = cause.map(str::to_string);
    Ok(Some(d))
}

#[tauri::command]
pub async fn prepare_launch_failure_report(state: State<'_, AppState>) -> Result<Option<CrashDraft>, ()> {
    let Some(f) = play::lock(&state.play.last_failure).take() else { return Ok(None) };
    let redactor = redactor(&commands::lock(&state));
    let dir = state.launcher_dir.clone();
    let Some((f, report)) = blocking(move || {
        let r = collect::launch_failure_report(&dir, &f, &redactor, windows::gpus(&windows::powershell));
        (f, r)
    })
    .await
    else {
        return Ok(None);
    };
    let mut d = draft(f.server_id, -3, report);
    d.failure = Some(FailureText { title: f.title, message: f.message });
    Ok(Some(d))
}

/// A falha de atualização primeiro, depois o `hs_err` que ficou da última vez.
#[tauri::command]
pub async fn pending_crash_report(app: AppHandle, state: State<'_, AppState>) -> Result<Option<CrashDraft>, ()> {
    let current = app.package_info().version.to_string();
    let (dir, red) = (state.launcher_dir.clone(), redactor(&commands::lock(&state)));
    let failed = blocking(move || {
        let f = update::pending_failure(&dir, &current, now_ms())?;
        let r = collect::update_failure_report(&dir, &f, &red, windows::gpus(&windows::powershell), now_ms());
        Some((f, r))
    })
    .await
    .flatten();
    if let Some((f, r)) = failed {
        let mut d = draft("launcher".into(), -2, r);
        d.update = Some(UpdateInfo { from: f.from, to: f.to });
        return Ok(Some(d));
    }
    let Ok(data) = play::data_dir(&state) else { return Ok(None) };
    let dir = state.launcher_dir.clone();
    let Some(found) = blocking(move || collect::pending_hs_err(&data.join("instances"), collect::read_seen(&dir), now_ms())).await.flatten() else {
        return Ok(None);
    };
    let (redactor, max_ram) = {
        let c = commands::lock(&state);
        (redactor(&c), max_ram_mb(&c, &found.server_id))
    };
    let job = Job { game_dir: found.game_dir, crash_report: None, started_at_ms: found.mtime_ms - PENDING_BACK_MS, max_ram_mb: max_ram, redactor, windows_events: true };
    Ok(blocking(move || run_collect(job)).await.map(|r| draft(found.server_id, -1, r)))
}

#[tauri::command(async)]
pub fn dismiss_crash_report(state: State<'_, AppState>) {
    update::clear_pending(&state.launcher_dir);
    collect::write_seen(&state.launcher_dir, now_ms());
}

#[tauri::command]
pub async fn send_crash_report(app: AppHandle, state: State<'_, AppState>, draft: CrashDraft, description: String) -> Result<(), UserErr> {
    let nick = commands::lock(&state).selected_account().and_then(|a| a["displayName"].as_str().map(str::to_string)).unwrap_or_else(|| UNKNOWN.into());
    let version = app.package_info().version.to_string();
    let not_sent = |m: String| UserErr::new("Relatório não enviado", m);
    let client = download::client(&version).map_err(not_sent)?;
    let sent = Sent { nick, server_id: draft.server_id, exit_code: draft.code, description, system: draft.system, files: draft.files };
    net::send(&client, &net::crash_url(), &version, &sent).await.map_err(not_sent)?;
    if let Some(hash) = draft.log_hash {
        let file = state.launcher_dir.join(ReportState::FILE);
        ReportState::read(&file).with_sent(&hash, now_ms()).write(&file);
    }
    Ok(())
}

#[tauri::command]
pub async fn prepare_log_report(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<CrashDraft, UserErr> {
    let dir = content::game_dir_of(&state, &server_id, &profile_id)?;
    let log = dir.join("logs").join("latest.log");
    let no_log = || UserErr::new("Sem log para enviar", "Abra o jogo uma vez com este modpack para gerar o log.");
    let (mtime, hash) = (mtime_ms(&log).ok_or_else(no_log)?, hash_file(&log, Algo::Sha1).map_err(|_| no_log())?);
    check_log_report(&ReportState::read(&state.launcher_dir.join(ReportState::FILE)), &hash, now_ms())?;
    let (redactor, max_ram) = {
        let c = commands::lock(&state);
        (redactor(&c), max_ram_mb(&c, &config_key(&server_id, &profile_id)))
    };
    let job = Job { game_dir: dir, crash_report: None, started_at_ms: mtime - LOG_WINDOW_MS, max_ram_mb: max_ram, redactor, windows_events: true };
    let report = blocking(move || run_collect(job)).await.ok_or_else(|| UserErr::new("Sem log para enviar", "Não foi possível montar o relatório."))?;
    let code = play::lock(&state.play.last_exit).as_ref().filter(|e| e.server_id == server_id).and_then(|e| e.code).unwrap_or(0);
    let mut d = draft(server_id, code, report);
    d.manual = true;
    d.log_hash = Some(hash);
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use launcher_core::auth::{MicrosoftTokens, NewAccount};
    use serde_json::json;

    #[test]
    fn secrets_cover_every_account() {
        let d = tempfile::tempdir().unwrap();
        let mut c = launcher_core::config::load(d.path(), d.path(), false).unwrap().config;
        c.add_microsoft_account(&NewAccount {
            uuid: "u1".into(),
            name: "Ana".into(),
            tokens: MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: 0, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: 0 },
        });
        c.add_offline_account("Beto");
        let s = secrets(&c);
        for want in ["MC", "MS", "RT", "anything_here"] {
            assert!(s.iter().any(|x| x == want), "falta {want}: {s:?}");
        }
    }

    #[test]
    fn log_report_hash_is_sha1_of_the_whole_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("latest.log");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(hash_file(&p, Algo::Sha1).unwrap(), launcher_core::download::hash::hex_of(Algo::Sha1, &bytes));
    }

    #[test]
    fn report_state_cooldown_and_hashes() {
        let now = 10_000_000_000;
        let st = ReportState { last: now - 4 * 60_000, hashes: vec!["abc".into()] };
        assert_eq!(check_log_report(&st, "abc", now).unwrap_err().message(), "Este log já foi enviado para a staff. Abra o jogo de novo para gerar um log novo.");
        let e = check_log_report(&st, "xyz", now).unwrap_err();
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({"title": "Aguarde para enviar de novo", "message": "Você enviou um relatório há pouco. Tente de novo em {min} min.", "vars": {"min": "6"}})
        );
        let old = ReportState { last: now - 11 * 60_000, hashes: vec![] };
        assert!(check_log_report(&old, "xyz", now).is_ok());

        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("relatorios.json");
        assert_eq!(ReportState::read(&f), ReportState { last: 0, hashes: vec![] });
        std::fs::write(&f, "{quebrado").unwrap();
        assert_eq!(ReportState::read(&f), ReportState { last: 0, hashes: vec![] });
        std::fs::write(&f, r#"{"last": 7, "hashes": ["a", 3, "b"]}"#).unwrap();
        assert_eq!(ReportState::read(&f), ReportState { last: 7, hashes: vec!["a".into(), "b".into()] });

        let many = ReportState { last: 0, hashes: (0..50).map(|i| i.to_string()).collect() };
        let next = many.with_sent("novo", 99);
        assert_eq!(next.last, 99);
        assert_eq!(next.hashes.len(), 50);
        assert_eq!(next.hashes[0], "1");
        assert_eq!(next.hashes[49], "novo");
    }

    fn draft() -> CrashDraft {
        CrashDraft {
            server_id: "rp".into(),
            code: 1,
            manual: false,
            log_hash: None,
            files: vec![],
            system: launcher_core::crash::collect::system("21".into(), 4096, vec![], vec![]),
            drops: None,
            failure: None,
            update: None,
            kick: None,
            kick_help: None,
            cause: None,
        }
    }

    #[test]
    fn kick_help_picks_the_first_rule_that_matches_and_only_https_links() {
        let rules = serde_json::json!([
            { "match": "", "text": "vazia" },
            { "match": "WHITELIST", "text": "Peça acesso no site.", "label": "Abrir o site", "url": "https://oblyvium.com.br/whitelist" },
            { "match": "banido", "text": "Abra um recurso.", "label": "Recurso", "url": "http://inseguro" },
        ]);
        let h = kick_help(&rules, "[10:00:00] You are not whitelisted").unwrap();
        assert_eq!(h, KickHelp { text: "Peça acesso no site.".into(), label: Some("Abrir o site".into()), url: Some("https://oblyvium.com.br/whitelist".into()) });
        assert_eq!(kick_help(&rules, "Você foi banido"), Some(KickHelp { text: "Abra um recurso.".into(), label: None, url: None }));
        assert_eq!(kick_help(&rules, "Servidor reiniciando"), None);
        assert_eq!(kick_help(&serde_json::Value::Null, "x"), None);
    }

    #[test]
    fn crash_draft_json_matches_the_ui() {
        let v = serde_json::to_value(draft()).unwrap();
        for k in ["drops", "failure", "manual", "logHash", "kick", "kickHelp", "cause"] {
            assert!(v.get(k).is_none(), "{k} não deveria sair: {v}");
        }
        assert_eq!(v["serverId"], "rp");
        let mut m = draft();
        m.manual = true;
        m.log_hash = Some("h".into());
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["manual"], true);
        assert_eq!(v["logHash"], "h");
        let back: CrashDraft = serde_json::from_value(v).unwrap();
        assert_eq!(back, m);
        // A tela manda de volta sem as chaves opcionais.
        let back: CrashDraft = serde_json::from_value(serde_json::to_value(draft()).unwrap()).unwrap();
        assert_eq!(back, draft());
    }

    #[test]
    fn update_failure_draft_json() {
        let mut d = draft();
        d.server_id = "launcher".into();
        d.code = -2;
        d.update = Some(UpdateInfo { from: "6.0.0-beta.1".into(), to: "6.0.0-beta.2".into() });
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["serverId"], "launcher");
        assert_eq!(v["code"], -2);
        assert_eq!(v["update"], json!({"from": "6.0.0-beta.1", "to": "6.0.0-beta.2"}));
        assert_eq!(serde_json::from_value::<CrashDraft>(v).unwrap(), d);
        assert!(serde_json::to_value(draft()).unwrap().get("update").is_none());
    }
}
