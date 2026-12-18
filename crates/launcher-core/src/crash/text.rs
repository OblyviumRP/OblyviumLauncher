use regex::{Regex, RegexBuilder};
use serde_json::Value;
use std::sync::LazyLock;

const MAX_FILE_CHARS: usize = 500_000;
const LOG_LINES: usize = 1500;
const HIDDEN: &str = "[oculto]";

pub struct Redactor {
    rules: Vec<(Regex, String)>,
}

impl Redactor {
    pub fn new(secrets: &[String], home: Option<&str>, user: Option<&str>) -> Self {
        let mut rules: Vec<(Regex, String)> = Vec::new();
        for s in secrets.iter().filter(|s| s.chars().count() >= 8) {
            rules.push((Regex::new(&regex::escape(s)).unwrap(), HIDDEN.into()));
        }
        rules.push((
            // O valor não começa com `-` (valor vazio não engole a flag seguinte). `[oculto]` primeiro: o valor já trocado pela regra dos segredos não pode virar `[oculto]]`.
            Regex::new(&format!(r"(--(?:accessToken|clientId|xuid)[\s=,]+)(?:{}|[^\s,\]\-][^\s,\]]*)", regex::escape(HIDDEN))).unwrap(),
            format!("${{1}}{HIDDEN}"),
        ));
        rules.push((
            RegexBuilder::new(r"^((?:USERNAME|USERPROFILE|HOMEPATH|USERDOMAIN\w*|COMPUTERNAME|LOGONSERVER|ONEDRIVE\w*)\s*=).*$")
                .case_insensitive(true).multi_line(true).crlf(true).build().unwrap(),
            format!("${{1}}{HIDDEN}"),
        ));
        // IP de jogador ou de servidor, só nas formas de conexão (`/1.2.3.4`, `1.2.3.4:25565`, `1.2.3.4, 25565`): um
        // número solto com três pontos pode ser a versão de um mod. O do próprio PC fica: ajuda a achar o erro.
        const IP4: &str = r"(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])(?:\.(?:25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])){3}";
        for (pat, to) in [
            (format!(r"(^|[^\w.])(?:{IP4})(:[0-9]|, [0-9]{{2,5}}\b)"), format!("${{1}}{HIDDEN}${{2}}")),
            (format!(r"/(?:{IP4})($|[^\w.-])"), format!("/{HIDDEN}${{1}}")),
            (r"/\[?(?:[0-9a-fA-F]{0,4}:){3,7}[0-9a-fA-F]{0,4}(?:%\w+)?\]?".to_string(), format!("/{HIDDEN}")),
        ] {
            rules.push((RegexBuilder::new(&pat).multi_line(true).crlf(true).build().unwrap(), to));
        }
        if let Some(home) = home.filter(|h| !h.is_empty()) {
            let slash = home.replace('\\', "/");
            let mut homes = vec![home.to_string()];
            if slash != home {
                homes.push(slash);
            }
            for h in homes {
                rules.push((
                    RegexBuilder::new(&regex::escape(&h)).case_insensitive(true).build().unwrap(),
                    "%USERPROFILE%".into(),
                ));
            }
        }
        if let Some(user) = user.filter(|u| !u.is_empty()) {
            // Sem lookahead no regex: o separador depois do nome é recolocado pelo replace.
            let pat = format!(r#"([\\/]Users[\\/]+){}([\\/"'\s]|$)"#, regex::escape(user));
            rules.push((
                RegexBuilder::new(&pat).case_insensitive(true).multi_line(true).crlf(true).build().unwrap(),
                format!("${{1}}{HIDDEN}${{2}}"),
            ));
        }
        Self { rules }
    }

    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (re, to) in &self.rules {
            out = re.replace_all(&out, to.as_str()).into_owned();
        }
        out
    }
}

fn tail_chars(s: &str, n: usize) -> &str {
    let total = s.chars().count();
    if total <= n {
        return s;
    }
    let (i, _) = s.char_indices().nth(total - n).unwrap();
    &s[i..]
}

pub fn head(text: &str) -> String {
    if text.chars().count() > MAX_FILE_CHARS {
        let end = text.char_indices().nth(MAX_FILE_CHARS).unwrap().0;
        format!("{}\n[... cortado ...]", &text[..end])
    } else {
        text.to_string()
    }
}

static TIME_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[[0-9]{2}:[0-9]{2}:[0-9]{2}\] ").unwrap());

pub fn fold_repeats(all: &[&str]) -> Vec<String> {
    let body = |l: &str| TIME_PREFIX.replace(l, "").into_owned();
    let note = |run: usize| format!("[... linha repetida mais {run} vezes ...]");
    let mut out = Vec::new();
    let mut run = 0;
    for i in 0..all.len() {
        if i > 0 && !all[i].is_empty() && body(all[i]) == body(all[i - 1]) {
            run += 1;
            continue;
        }
        if run > 0 {
            out.push(note(run));
        }
        run = 0;
        out.push(all[i].to_string());
    }
    if run > 0 {
        out.push(note(run));
    }
    out
}

pub fn tail_lines(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let all = fold_repeats(&lines);
    let cut = all.len() > LOG_LINES;
    let out = if cut { all[all.len() - LOG_LINES..].join("\n") } else { all.join("\n") };
    if out.chars().count() <= MAX_FILE_CHARS {
        return if cut { format!("[... início cortado ...]\n{out}") } else { out };
    }
    format!("[... início cortado ...]\n{}", tail_chars(&out, MAX_FILE_CHARS))
}

fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub fn mods_from_log(log: &str) -> Vec<String> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Loading [0-9]+ mods:\r?\n").unwrap());
    static MOD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\t- (.+)$").unwrap());
    let Some(at) = START.find(log) else { return vec![] };
    let mut mods = Vec::new();
    for line in log[at.end()..].split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        if let Some(m) = MOD.captures(line) {
            mods.push(take_chars(m[1].trim(), 200));
        } else if !(line.starts_with('\t') && line[1..].starts_with(char::is_whitespace)) {
            break;
        }
    }
    mods.truncate(500);
    mods
}

pub fn java_from(texts: &[&str]) -> String {
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*Java Version: (.+)$").unwrap());
    static B: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^# JRE version: (.+)$").unwrap());
    for t in texts {
        if let Some(m) = A.captures(t).or_else(|| B.captures(t)) {
            return take_chars(m[1].trim(), 160);
        }
    }
    "desconhecido".into()
}

pub fn ram_mb(v: &str) -> u64 {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^([0-9]+)([GM])$").unwrap());
    let Some(m) = RE.captures(v.trim()) else { return 0 };
    let n: u64 = m[1].parse().unwrap_or(0);
    if m[2].eq_ignore_ascii_case("g") { n.saturating_mul(1024) } else { n }
}

/// `[hh:mm:ss]` e o motivo de cada `Client disconnected` do log, menos o que o servidor já sabe (reinício, ban).
fn disconnects(log: &str) -> impl Iterator<Item = (String, String)> + '_ {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\[([0-9]{2}:[0-9]{2}:[0-9]{2})\] \[[^\]]*/WARN\]: Client disconnected with reason: (.*)$").unwrap()
    });
    // Reinício e desligamento do servidor, whitelist e banimento: o servidor já sabe, não é queda do jogador.
    static NOT_A_DROP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Server closed|Server is restarting|Proxy shutting down|not whitelisted|banned|banid|Entre pelo Oblyvium Launcher").unwrap()
    });
    log.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter_map(|l| LINE.captures(l))
        .filter(|m| !NOT_A_DROP.is_match(&m[2]))
        .map(|m| (m[1].to_string(), take_chars(m[2].trim(), 300)))
}

/// A rede caiu: os textos de desconexão do Minecraft 26.3 em en, pt_br e es_es (o log sai no idioma do jogo) ou uma
/// exceção do Java. O resto é o servidor expulsando, com motivo próprio.
fn is_network(reason: &str) -> bool {
    static NET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(Timed out|Tempo esgotado|Tiempo de espera agotado|End of stream|Fim da transmissão|Fin de la conexión",
            r"|Connection Lost|Conexão perdida|Conexión perdida|Network Protocol Error|Erro no protocolo de rede|Error de protocolo de red",
            r"|Failed to connect to the server|Falha ao se conectar ao servidor|Error al conectar con el servidor",
            r"|Connection failed while transferring|A conexão falhou ao transferir|Error de conexión al transferir",
            r"|Unknown host|Host desconhecido|Anfitrión desconocido|Disconnected|Desconectado)\b",
            r"|Exception|Connection reset|Connection refused|forcibly closed"
        ))
        .unwrap()
    });
    NET.is_match(reason)
}

pub fn drops_from_log(log: &str) -> Vec<String> {
    let mut drops: Vec<String> = disconnects(log).filter(|(_, r)| is_network(r)).map(|(t, r)| format!("[{t}] {r}")).collect();
    let skip = drops.len().saturating_sub(50);
    drops.drain(..skip);
    drops
}

/// A última expulsão da partida (`[hh:mm:ss] motivo`): o jogador vê um aviso com o motivo, sem relatório.
pub fn kick_from_log(log: &str) -> Option<String> {
    disconnects(log).filter(|(_, r)| !is_network(r)).last().map(|(t, r)| format!("[{t}] {r}"))
}

pub fn drop_file(drops: &[String]) -> String {
    format!("Description: Queda do servidor\n{}\n", drops.join("\n"))
}

fn js_str(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

pub fn events_text(json: &str) -> Option<String> {
    static JAVA_EXE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bjavaw?\.exe\b").unwrap());
    let list = match serde_json::from_str::<Value>(json).ok()? {
        Value::Array(a) => a,
        Value::Null => vec![],
        other => vec![other],
    };
    let lines: Vec<String> = list
        .iter()
        .filter_map(|e| {
            let texto = e.get("texto")?.as_str()?;
            JAVA_EXE.is_match(texto).then(|| {
                format!("[{}] {} ({})\n{}\n", js_str(e.get("hora")), js_str(e.get("fonte")), js_str(e.get("id")), texto.trim())
            })
        })
        .take(8)
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redactor_hides_secrets_paths_and_tokens() {
        let r = Redactor::new(&["abcdefgh".into(), "curto".into()], Some(r"C:\Users\Joao"), Some("Joao"));
        let input = "abcdefgh curto --accessToken xyz\nUSERNAME=Joao\nC:\\Users\\Joao\\a C:/Users/Joao/b D:\\Users\\Joao\\c";
        let want = "[oculto] curto --accessToken [oculto]\nUSERNAME=[oculto]\n%USERPROFILE%\\a %USERPROFILE%/b D:\\Users\\[oculto]\\c";
        assert_eq!(r.redact(input), want);
    }

    #[test]
    fn redactor_hides_xuid_and_client_id_in_the_comma_form() {
        let r = Redactor::new(&[], None, None);
        assert_eq!(
            r.redact("ModLauncher running: args [--xuid, 2535123, --clientId, abc123, --accessToken, tok, --version, 1.20.1]"),
            "ModLauncher running: args [--xuid, [oculto], --clientId, [oculto], --accessToken, [oculto], --version, 1.20.1]"
        );
        assert_eq!(r.redact("--xuid=2535123 --clientId abc123"), "--xuid=[oculto] --clientId [oculto]");
        // Valor vazio: não engole a flag seguinte.
        assert_eq!(r.redact("--clientId, , --assetIndex, 17"), "--clientId, , --assetIndex, 17");
    }

    #[test]
    fn redactor_hides_addresses_but_not_versions() {
        let r = Redactor::new(&[], None, None);
        for (input, want) in [
            ("Connecting to 203.0.113.9, 25565", "Connecting to [oculto], 25565"),
            ("jogar.x.com/203.0.113.9:25565: timed out", "jogar.x.com/[oculto]:25565: timed out"),
            ("203.0.113.9:25565", "[oculto]:25565"),
            ("Steve[/203.0.113.9] entrou", "Steve[/[oculto]] entrou"),
            ("x/[2804:14c:1:2:3:4:5:6]:25565", "x/[oculto]:25565"),
            ("/2804:14c::1", "/[oculto]"),
            // Versões, horas e caminhos continuam.
            ("fabric-api 0.116.1.0 e mod 1.2.3.4", "fabric-api 0.116.1.0 e mod 1.2.3.4"),
            ("driver 31.0.15.3623: ok", "driver 31.0.15.3623: ok"),
            ("libraries/a/1.2.3.4-beta.jar [10:20:30] 1.20.1", "libraries/a/1.2.3.4-beta.jar [10:20:30] 1.20.1"),
        ] {
            assert_eq!(r.redact(input), want, "{input}");
        }
    }

    #[test]
    fn tail_lines_folds_and_cuts() {
        assert_eq!(
            tail_lines("[10:00:00] x\n[10:00:01] x\n[10:00:02] x"),
            "[10:00:00] x\n[... linha repetida mais 2 vezes ...]"
        );
        let many: String = (0..2000).map(|i| format!("l{i}")).collect::<Vec<_>>().join("\n");
        let t = tail_lines(&many);
        assert!(t.starts_with("[... início cortado ...]\n"));
        assert_eq!(t.lines().count(), 1501);
        let long = "a".repeat(600_000);
        assert_eq!(tail_lines(&long), format!("[... início cortado ...]\n{}", "a".repeat(500_000)));
        assert!(head(&"a".repeat(500_001)).ends_with("\n[... cortado ...]"));
    }

    #[test]
    fn mods_java_ram_follow_the_5x() {
        assert_eq!(
            mods_from_log("Loading 2 mods:\n\t- fabric 1.0\n\t- sodium 0.5\n\t\t\\-- sub\n[x]"),
            vec!["fabric 1.0", "sodium 0.5"]
        );
        assert!(mods_from_log("nada").is_empty());
        assert_eq!(java_from(&["  Java Version: 21.0.3, Eclipse"]), "21.0.3, Eclipse");
        assert_eq!(java_from(&["# JRE version: OpenJDK (17)"]), "OpenJDK (17)");
        assert_eq!(java_from(&["nada"]), "desconhecido");
        assert_eq!((ram_mb("4G"), ram_mb("2048m"), ram_mb("x")), (4096, 2048, 0));
    }

    #[test]
    fn drops_skip_server_side_reasons() {
        let log = "[12:00:00] [Netty/WARN]: Client disconnected with reason: Timed out\n[12:00:01] [Netty/WARN]: Client disconnected with reason: Server closed\n[12:00:02] [Netty/WARN]: Client disconnected with reason: You are banned";
        let d = drops_from_log(log);
        assert_eq!(d, vec!["[12:00:00] Timed out"]);
        assert_eq!(drop_file(&d), "Description: Queda do servidor\n[12:00:00] Timed out\n");
    }

    #[test]
    fn a_kick_is_not_a_drop() {
        let line = |t: &str, r: &str| format!("[{t}] [Render thread/WARN]: Client disconnected with reason: {r}\n");
        let kicks = [line("00:30:55", "O Oblyvium precisa das texturas para jogar."), line("00:31:01", "O Oblyvium precisa das texturas para jogar.")].concat();
        assert!(drops_from_log(&kicks).is_empty());
        assert_eq!(kick_from_log(&kicks).as_deref(), Some("[00:31:01] O Oblyvium precisa das texturas para jogar."));
        // A rede caindo, no idioma do jogo do jogador ou como exceção do Java.
        for r in ["Tempo esgotado", "Tiempo de espera agotado", "Fim da transmissão", "Conexão perdida", "Erro no protocolo de rede", "Desconectado", "java.net.SocketException: Connection reset"] {
            assert_eq!(drops_from_log(&line("01:00:00", r)), vec![format!("[01:00:00] {r}")], "{r}");
            assert_eq!(kick_from_log(&line("01:00:00", r)), None, "{r}");
        }
        // O que o servidor já sabe não é queda nem aviso.
        assert_eq!(kick_from_log(&line("02:00:00", "Server closed")), None);
    }

    #[test]
    fn events_keep_only_java() {
        let two = r#"[{"hora":"hora","fonte":"fonte","id":1000,"texto":"  crash javaw.exe  "},{"hora":"h","fonte":"f","id":1,"texto":"outro"}]"#;
        assert_eq!(events_text(two).unwrap(), "[hora] fonte (1000)\ncrash javaw.exe\n");
        let one = r#"{"hora":"h","fonte":"f","id":2,"texto":"java.exe"}"#;
        assert_eq!(events_text(one).unwrap(), "[h] f (2)\njava.exe\n");
        assert_eq!(events_text("{quebrado"), None);
        assert_eq!(events_text(r#"[{"texto":"nada"}]"#), None);
    }
}
