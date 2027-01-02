//! Processo do jogo: o `spawn` do `ProcessBuilder.build()` e o `watchGame` do launchservice da 5.x. Sem janela nem
//! Discord: os eventos dizem o que aconteceu e a casca (4c) esconde o launcher, mostra de novo e atualiza o Discord.

use super::Command;
use regex::Regex;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

/// `GAME_LAUNCH_REGEX`: a linha que diz que o jogo abriu.
static LAUNCHED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[.+\]: (?:MinecraftForge .+ Initialized|ModLauncher .+ starting: .+|Loading Minecraft .+ with Fabric Loader .+)$").expect("regex")
});
/// `INSTANCE_LAUNCH_REGEX`: a linha que diz que o jogo de um modpack abriu (sem o `[..]: ` na frente).
static MODPACK_LAUNCHED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:MinecraftForge .+ Initialized|ModLauncher .+ starting: .+|Loading Minecraft .+ with Fabric Loader .+|Setting user: .+|Backend library: .+|LWJGL Version: .+|Forge Mod Loader version .+ loading)").expect("regex")
});
static LOG4J_EVENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<log4j:Event [^>]*timestamp="(\d+)" level="(\w+)" thread="([^"]*)""#).expect("regex"));
static LOG4J_CDATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<log4j:(?:Message|Throwable)><!\[CDATA\[(.*)$").expect("regex"));
static LOG4J_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*</?log4j:").expect("regex"));
/// `GAME_JOINED_REGEX`: o som liga quando o jogador está entrando no servidor.
static JOINING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[.+\]: Sound engine started").expect("regex"));

/// Tempo mínimo entre o Jogar e o `Started` (a tela de carregamento não pisca).
pub const MIN_LINGER: Duration = Duration::from_secs(5);

/// O que acontece com o jogo, na ordem em que acontece.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Uma linha do jogo, sem a quebra de linha (`stderr` falso = stdout).
    Log { stderr: bool, line: String },
    /// O jogo abriu: hora de esconder ou minimizar o launcher (`launcherOnPlay`).
    Detected,
    /// `MIN_LINGER` depois do Jogar (ou na hora, se já passou): o `onStarted` e o Discord em "carregando".
    /// Pode chegar depois do `Exit`, como na 5.x.
    Started,
    /// Discord: entrando no servidor.
    Joining,
    /// Discord: entrou no servidor.
    Joined,
    /// O jogo fechou; é o último evento do processo (fora o `Started`, acima).
    Exit(Exit),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Exit {
    /// `None` quando o processo morreu por sinal (o `null` do Node).
    pub code: Option<i32>,
    /// A linha de início apareceu.
    pub started: bool,
    pub stopped_by_player: bool,
    /// O relatório de queda mais novo desde o Jogar, quando o código não é 0.
    pub crash_report: Option<PathBuf>,
}

/// Para onde vão os eventos (chamado das threads de leitura e de espera).
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// O que o `spawn` precisa além do comando.
pub struct Spawn<'a> {
    pub command: &'a Command,
    /// `ticket::stdin`: o jogo lê o ticket do stdin, que fecha logo depois.
    pub stdin: &'a str,
    /// Vai em `OBLYVIUM_CONTEUDO_CHAVE`; sem ela a variável não existe no jogo.
    pub content_key: Option<&'a str>,
    /// Pasta dos nativos desta abertura: apagada quando o jogo fecha.
    pub natives: Option<&'a Path>,
    /// `displayName` da conta, para o "entrou no servidor".
    pub player: &'a str,
    /// Marcado antes do `build` (a 5.x marca antes de extrair os nativos): conta para o `MIN_LINGER` e para o relatório.
    pub started_at: SystemTime,
    /// Jogo de um modpack dos jogadores: outra linha de início e log em XML (`launchInstance` da 5.x).
    pub modpack: bool,
}

/// `log4jXmlReader` da 5.x: o log em XML dos modpacks vira linhas comuns, uma saída por leitor.
#[derive(Default)]
struct Log4j {
    /// Hora (ms), nível e thread do último evento.
    meta: Option<(i64, String, String)>,
    /// Mensagem em várias linhas, até o `]]>`.
    buffer: Option<Vec<String>>,
}

impl Log4j {
    fn prefix(&self, msg: &str) -> String {
        match &self.meta {
            Some((ts, level, thread)) => {
                // `toLocaleTimeString('pt-BR', { hour12: false })`.
                let time = chrono::DateTime::from_timestamp_millis(*ts).map(|t| t.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default();
                format!("[{time}] [{thread}/{level}]: {msg}")
            }
            None => msg.to_string(),
        }
    }

    fn line(&mut self, line: &str) -> Vec<String> {
        if let Some(buf) = &mut self.buffer {
            let Some(end) = line.find("]]>") else {
                buf.push(line.to_string());
                return Vec::new();
            };
            buf.push(line[..end].to_string());
            let mut out = self.buffer.take().unwrap_or_default();
            out[0] = self.prefix(&out[0]);
            return out;
        }
        if let Some(c) = LOG4J_EVENT.captures(line) {
            self.meta = Some((c[1].parse().unwrap_or(0), c[2].to_string(), c[3].to_string()));
            return Vec::new();
        }
        if let Some(c) = LOG4J_CDATA.captures(line) {
            let rest = &c[1];
            return match rest.find("]]>") {
                Some(end) => vec![self.prefix(&rest[..end])],
                None => {
                    self.buffer = Some(vec![rest.to_string()]);
                    Vec::new()
                }
            };
        }
        if LOG4J_TAG.is_match(line) {
            return Vec::new();
        }
        vec![line.to_string()]
    }
}

/// O que o `emitLines` da 5.x decide linha a linha.
struct Watch {
    started: bool,
    joined: Regex,
    modpack: bool,
}

impl Watch {
    fn new(player: &str, modpack: bool) -> Watch {
        let joined = Regex::new(&format!(r"\[.+\]: \[CHAT\] {} joined the game", regex::escape(player))).expect("regex");
        Watch { started: false, joined, modpack }
    }

    /// Eventos de uma linha: nada para linha em branco; o log; depois o início (só no stdout, uma vez) ou, já
    /// aberto, entrou/entrando (nas duas saídas).
    fn line(&mut self, stderr: bool, line: &str) -> Vec<Event> {
        if line.trim().is_empty() {
            return Vec::new();
        }
        let mut out = vec![Event::Log { stderr, line: line.to_string() }];
        let launched = if self.modpack { &MODPACK_LAUNCHED } else { &LAUNCHED };
        if !self.started && !stderr && launched.is_match(line.trim()) {
            self.started = true;
            out.push(Event::Detected);
        } else if self.started {
            if self.joined.is_match(line) {
                out.push(Event::Joined);
            } else if JOINING.is_match(line) {
                out.push(Event::Joining);
            }
        }
        out
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Argumentos para o log, com a primeira cópia do token trocada por `**********` (o `findIndex` da 5.x).
pub fn loggable(args: &[String], token: Option<&str>) -> Vec<String> {
    let mut out = args.to_vec();
    if let Some(i) = token.and_then(|t| args.iter().position(|a| a == t)) {
        out[i] = "**********".into();
    }
    out
}

/// `newestCrashReport`: o arquivo de `crash-reports` mais novo desde `since`; qualquer erro de leitura é `None`.
pub fn newest_crash_report(game_dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(game_dir.join("crash-reports")).ok()? {
        let path = entry.ok()?.path();
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        if modified >= since && best.as_ref().is_none_or(|(b, _)| modified > *b) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Lê uma saída em linhas inteiras e manda os eventos; no início, agenda o `Started` para depois do `MIN_LINGER`.
fn pump(stream: impl Read, stderr: bool, watch: Arc<Mutex<Watch>>, on: Sink, started_at: SystemTime, xml: bool) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    let mut log4j = xml.then(Log4j::default);
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&buf);
        let text = text.trim_end_matches(['\n', '\r']);
        let lines = match &mut log4j {
            Some(r) => r.line(text),
            None => vec![text.to_string()],
        };
        // A trava fica durante o envio: a outra saída não passa um `Joining` na frente do `Detected`.
        let mut w = lock(&watch);
        for e in lines.iter().flat_map(|l| w.line(stderr, l)) {
            let detected = e == Event::Detected;
            on(e);
            if detected {
                let on = on.clone();
                let wait = MIN_LINGER.saturating_sub(started_at.elapsed().unwrap_or_default());
                thread::spawn(move || {
                    thread::sleep(wait);
                    on(Event::Started);
                });
            }
        }
    }
}

/// `detached: true` do Node: no Windows, sem console e em grupo próprio; fora dele, sessão própria (`setsid`).
#[cfg(windows)]
fn detach(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
fn detach(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: só chama setsid entre o fork e o exec; a libuv também ignora o resultado.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

/// Espera o processo sem segurar a trava, para o `stop` poder matar enquanto isso.
fn wait(child: &Mutex<Child>) -> Option<i32> {
    loop {
        let polled = lock(child).try_wait();
        match polled {
            Ok(Some(status)) => return status.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// O jogo aberto.
pub struct Game {
    pid: u32,
    child: Arc<Mutex<Child>>,
    stopped: Arc<AtomicBool>,
}

impl Game {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// `proc.kill()` da 5.x: `SIGTERM` fora do Windows, `TerminateProcess` no Windows. A saída fica marcada como
    /// pedida pelo jogador.
    pub fn stop(&self) {
        // Com a trava, ninguém espera o processo no meio: se ainda não saiu, o pid continua sendo dele.
        let mut child = lock(&self.child);
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        self.stopped.store(true, SeqCst);
        #[cfg(unix)]
        {
            // SAFETY: kill só manda o sinal; o processo não foi esperado (trava acima), então o pid é dele.
            unsafe { libc::kill(self.pid as libc::pid_t, libc::SIGTERM) };
        }
        #[cfg(not(unix))]
        {
            let _ = child.kill();
        }
    }
}

/// Abre o jogo fora das variáveis de onde a JVM lê opções extras (`launchEnv`), na pasta do jogo, desanexado,
/// com `stdin` escrito e fechado. Quando os dois pipes fecham e o processo sai: apaga os nativos, procura o relatório
/// de queda (código diferente de 0) e manda o `Exit`.
pub fn spawn(s: &Spawn, on: Sink) -> io::Result<Game> {
    let c = s.command;
    let mut cmd = std::process::Command::new(&c.program);
    cmd.args(&c.args).current_dir(&c.cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, value) in std::env::vars_os() {
        if super::blocked_env(&key.to_string_lossy()) {
            cmd.env_remove(&key);
        } else if key == "LD_PRELOAD" {
            match super::filtered_preload(&value.to_string_lossy()) {
                Some(kept) => cmd.env(&key, kept),
                None => cmd.env_remove(&key),
            };
        }
    }
    if let Some(key) = s.content_key {
        cmd.env(super::CONTENT_KEY_ENV, key);
    }
    detach(&mut cmd);
    let mut child = cmd.spawn()?;
    // Escrever e fechar, como o `stdin.end` da 5.x; um jogo que já saiu não é erro.
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(s.stdin.as_bytes());
    }
    let out = child.stdout.take().expect("stdout com pipe");
    let err = child.stderr.take().expect("stderr com pipe");
    let watch = Arc::new(Mutex::new(Watch::new(s.player, s.modpack)));
    let xml = s.modpack;
    let started_at = s.started_at;
    let streams: [(Box<dyn Read + Send>, bool); 2] = [(Box::new(out), false), (Box::new(err), true)];
    let readers = streams.map(|(stream, stderr)| {
        let (watch, on) = (watch.clone(), on.clone());
        thread::spawn(move || pump(stream, stderr, watch, on, started_at, xml))
    });

    let pid = child.id();
    let child = Arc::new(Mutex::new(child));
    let stopped = Arc::new(AtomicBool::new(false));
    {
        let (child, stopped) = (child.clone(), stopped.clone());
        let natives = s.natives.map(Path::to_path_buf);
        let game_dir = c.cwd.clone();
        thread::spawn(move || {
            for r in readers {
                let _ = r.join();
            }
            let code = wait(&child);
            if let Some(n) = natives {
                let _ = std::fs::remove_dir_all(n);
            }
            let crash_report = if code == Some(0) { None } else { newest_crash_report(&game_dir, started_at) };
            let started = lock(&watch).started;
            on(Event::Exit(Exit { code, started, stopped_by_player: stopped.load(SeqCst), crash_report }));
        });
    }
    Ok(Game { pid, child, stopped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Instant, UNIX_EPOCH};

    const FABRIC: &str = "[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2";

    #[test]
    fn log4j_xml_lines_become_plain_lines() {
        let mut r = Log4j::default();
        let stamp = Regex::new(r"^\[\d\d:\d\d:\d\d\] \[main/INFO\]: ").unwrap();
        assert!(r.line(r#"<log4j:Event logger="x" timestamp="1700000000000" level="INFO" thread="main">"#).is_empty());
        let one = r.line("<log4j:Message><![CDATA[Olá]]></log4j:Message>");
        assert_eq!(one.len(), 1);
        assert!(stamp.is_match(&one[0]) && one[0].ends_with("]: Olá"), "{one:?}");
        assert!(r.line("</log4j:Event>").is_empty());
        assert!(r.line(r#"<log4j:Event logger="x" timestamp="1700000000000" level="INFO" thread="main">"#).is_empty());
        assert!(r.line("<log4j:Message><![CDATA[linha 1").is_empty());
        assert!(r.line("linha 2").is_empty());
        let many = r.line("linha 3]]></log4j:Message>");
        assert_eq!(many.len(), 3);
        assert!(stamp.is_match(&many[0]) && many[0].ends_with("linha 1"));
        assert_eq!(&many[1..], ["linha 2", "linha 3"]);
        assert!(r.line("  <log4j:Throwable>").is_empty());
        assert_eq!(r.line("linha comum"), ["linha comum"]);
        let mut fresh = Log4j::default();
        assert_eq!(fresh.line("<log4j:Message><![CDATA[sem cabeçalho]]>"), ["sem cabeçalho"]);
    }

    #[test]
    fn modpack_launch_line_has_no_prefix_rule() {
        let line = "LWJGL Version: 3.3.1";
        assert!(Watch::new("Steve", true).line(false, line).contains(&Event::Detected));
        assert!(!Watch::new("Steve", false).line(false, line).contains(&Event::Detected));
        assert!(Watch::new("Steve", true).line(false, "[12:00] [main/INFO]: Setting user: Steve").contains(&Event::Detected));
    }

    #[test]
    fn launch_line_counts_on_stdout_only_and_once() {
        let mut w = Watch::new("Steve", false);
        assert_eq!(w.line(true, FABRIC), [Event::Log { stderr: true, line: FABRIC.into() }]);
        let padded = format!("  {FABRIC}  ");
        assert_eq!(w.line(false, &padded), [Event::Log { stderr: false, line: padded.clone() }, Event::Detected]);
        assert!(w.started);
        assert_eq!(w.line(false, FABRIC).len(), 1, "só a primeira");
    }

    #[test]
    fn forge_launch_lines_count_too() {
        for l in [
            "[12:00:00] [main/INFO]: MinecraftForge v14.23.5.2860 Initialized",
            "[12:00:00] [main/INFO]: ModLauncher 10.0.9+10.0.9+main.dcd20f30 starting: java version 17.0.8",
        ] {
            assert!(Watch::new("Steve", false).line(false, l).contains(&Event::Detected), "{l}");
        }
        let bare = "Loading Minecraft 26.3 with Fabric Loader 0.17.2";
        assert!(!Watch::new("Steve", false).line(false, bare).contains(&Event::Detected), "sem o `[..]: ` não conta");
    }

    #[test]
    fn blank_lines_are_dropped() {
        assert!(Watch::new("Steve", false).line(false, "  \t ").is_empty());
    }

    #[test]
    fn joining_and_joined_only_after_the_start_and_with_the_player_name() {
        let mut w = Watch::new("Ste.ve", false);
        let sound = "[12:00:05] [Render thread/INFO]: Sound engine started";
        let joined = "[12:00:09] [Render thread/INFO]: [CHAT] Ste.ve joined the game";
        assert_eq!(w.line(false, sound).len(), 1, "antes de abrir não conta");
        w.line(false, FABRIC);
        assert_eq!(w.line(true, sound).last(), Some(&Event::Joining), "vale no stderr também");
        assert_eq!(w.line(false, joined).last(), Some(&Event::Joined));
        assert_eq!(w.line(false, "[x]: [CHAT] SteXve joined the game").len(), 1, "o ponto do nome não é curinga");
    }

    #[test]
    fn loggable_hides_the_first_copy_of_the_token() {
        let args: Vec<String> = ["--accessToken", "TOK", "x", "TOK"].map(String::from).to_vec();
        assert_eq!(loggable(&args, Some("TOK")), ["--accessToken", "**********", "x", "TOK"]);
        assert_eq!(loggable(&args, Some("outro")), args);
        assert_eq!(loggable(&args, None), args);
    }

    #[test]
    fn newest_crash_report_since_the_start() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH), None, "sem pasta");
        let dir = tmp.path().join("crash-reports");
        fs::create_dir_all(&dir).unwrap();
        let at = |name: &str, secs: u64| {
            let p = dir.join(name);
            fs::write(&p, "x").unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
            p
        };
        at("velho.txt", 1_000);
        let newest = at("a.txt", 2_000);
        at("b.txt", 1_500);
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(1_200)), Some(newest.clone()));
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(2_000)), Some(newest), "o próprio instante conta");
        assert_eq!(newest_crash_report(tmp.path(), UNIX_EPOCH + Duration::from_secs(3_000)), None);
    }

    /// Jogo falso: um .bat no Windows, um sh fora dele.
    #[cfg(windows)]
    fn script(dir: &Path, body: &str) -> String {
        let p = dir.join("jogo.bat");
        fs::write(&p, format!("@echo off\r\n{}\r\n", body.replace('\n', "\r\n"))).unwrap();
        p.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("jogo.sh");
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    }

    /// Lê o stdin até o fim (o segundo `set /p`/`cat` trava se o stdin não fechar), devolve a primeira linha, diz que abriu, escreve no stderr, mostra a pasta e sai com 3. Só comandos
    /// internos: sem console (`DETACHED_PROCESS`), um `more` ou `findstr` aberto pelo cmd espera um console e trava.
    #[cfg(windows)]
    const RUNS: &str = "set /p A=\nset /p B=\necho %A%\necho [12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2\necho erro 1>&2\ncd\necho %OBLYVIUM_CONTEUDO_CHAVE%\nexit /b 3";
    #[cfg(unix)]
    const RUNS: &str = "read A\ncat >/dev/null\necho \"$A\"\necho '[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2'\necho erro >&2\npwd\necho \"$OBLYVIUM_CONTEUDO_CHAVE\"\nexit 3";
    /// Diz que abriu e fica rodando (sem processo filho, para o pipe fechar quando ele morre).
    #[cfg(windows)]
    const WAITS: &str = "echo [12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2\n:loop\ngoto loop";
    #[cfg(unix)]
    const WAITS: &str = "echo '[12:00:00] [main/INFO]: Loading Minecraft 26.3 with Fabric Loader 0.17.2'\nexec sleep 30";

    /// Abre e junta os eventos até o fim (e o `Started`). Com `stop`, para o jogo quando ele abre.
    fn run(command: &Command, stdin: &str, natives: Option<&Path>, stop: bool) -> Vec<Event> {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: Sink = Arc::new(move |e| {
            let _ = tx.send(e);
        });
        // Dez segundos atrás: o `MIN_LINGER` já passou e o `Started` sai logo.
        let started_at = SystemTime::now() - Duration::from_secs(10);
        let game = spawn(&Spawn { command, stdin, content_key: Some("CHAVE"), natives, player: "Steve", started_at, modpack: false }, sink).unwrap();
        assert!(game.pid() > 0);
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut events = Vec::new();
        while !(events.iter().any(|e| matches!(e, Event::Exit(_))) && events.contains(&Event::Started)) {
            let e = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("o jogo falso não terminou: {events:?}"));
            if stop && e == Event::Detected {
                game.stop();
            }
            events.push(e);
        }
        events
    }

    fn exit_of(events: &[Event]) -> &Exit {
        events.iter().find_map(|e| if let Event::Exit(x) = e { Some(x) } else { None }).unwrap()
    }

    #[test]
    fn spawn_feeds_the_ticket_reads_the_logs_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("jogo");
        let crash = game_dir.join("crash-reports").join("crash.txt");
        fs::create_dir_all(crash.parent().unwrap()).unwrap();
        fs::write(&crash, "x").unwrap();
        let natives = tmp.path().join("natives");
        fs::create_dir_all(&natives).unwrap();
        let command = Command { program: script(tmp.path(), RUNS), args: Vec::new(), cwd: game_dir.clone() };
        let events = run(&command, "TICKET\nKEY\n", Some(&natives), false);

        let lines = |stderr: bool| -> Vec<String> {
            events.iter().filter_map(|e| match e { Event::Log { stderr: s, line } if *s == stderr => Some(line.trim().to_string()), _ => None }).collect()
        };
        let out = lines(false);
        assert_eq!(out[..2], ["TICKET", FABRIC]);
        assert!(out[2].ends_with("jogo"), "roda na pasta do jogo: {}", out[2]);
        assert_eq!(out[3], "CHAVE");
        assert_eq!(lines(true), ["erro"]);
        let pos = |x: &Event| events.iter().position(|e| e == x).unwrap();
        assert!(pos(&Event::Detected) < pos(&Event::Started));
        let exit = exit_of(&events);
        assert_eq!(exit.code, Some(3));
        assert!(exit.started && !exit.stopped_by_player);
        assert_eq!(exit.crash_report.as_deref(), Some(crash.as_path()));
        assert!(!natives.exists(), "pasta dos nativos apagada no fim");
    }

    #[test]
    fn stop_ends_the_game_and_marks_it() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("jogo");
        fs::create_dir_all(&game_dir).unwrap();
        let command = Command { program: script(tmp.path(), WAITS), args: Vec::new(), cwd: game_dir };
        let exit = exit_of(&run(&command, "", None, true)).clone();
        assert!(exit.stopped_by_player && exit.started);
        assert_ne!(exit.code, Some(0));
        assert_eq!(exit.crash_report, None, "sem pasta de relatórios");
    }

    #[test]
    fn missing_java_is_an_error_right_away() {
        let tmp = tempfile::tempdir().unwrap();
        let command = Command { program: tmp.path().join("falta.exe").to_string_lossy().into_owned(), args: Vec::new(), cwd: tmp.path().to_path_buf() };
        let sink: Sink = Arc::new(|_| {});
        let spawn_at = Spawn { command: &command, stdin: "", content_key: None, natives: None, player: "Steve", started_at: SystemTime::now(), modpack: false };
        assert!(spawn(&spawn_at, sink).is_err());
    }
}
