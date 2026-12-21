//! PowerShell no Windows: eventos de queda do Java e placas de vídeo (`rodarPowerShell`, `eventosWindows`).
use super::text::events_text;
use super::Gpu;
use serde_json::Value;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Run<'a> = &'a (dyn Fn(&str) -> Option<String> + Sync);

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

/// `-NoProfile -NonInteractive`, sem janela, 20 s, saída até 4 MiB; qualquer erro vira `None`.
pub fn powershell(script: &str) -> Option<String> {
    powershell_within(script, TIMEOUT)
}

/// O mesmo com outro prazo.
pub fn powershell_within(script: &str, timeout: Duration) -> Option<String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let overflow = Arc::new(AtomicBool::new(false));
    let flag = overflow.clone();
    let reader = std::thread::spawn(move || {
        let (mut buf, mut chunk) = (Vec::new(), [0u8; 8192]);
        while let Ok(n) = out.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if buf.len() + n > MAX_OUTPUT {
                flag.store(true, Ordering::SeqCst);
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if started.elapsed() < timeout && !overflow.load(Ordering::SeqCst) => std::thread::sleep(Duration::from_millis(25)),
            _ => break None,
        }
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let buf = reader.join().ok()?;
    (status?.success() && !overflow.load(Ordering::SeqCst)).then(|| String::from_utf8_lossy(&buf).into_owned())
}

/// `None` fora do Windows; o script é o da 5.x, letra por letra.
pub fn events_since(started_at_ms: Option<i64>, now_ms: i64, run: Run) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let ms = now_ms - started_at_ms.unwrap_or(now_ms - 3_600_000);
    let minutes = (ms.div_euclid(60_000) + i64::from(ms.rem_euclid(60_000) != 0) + 2).min(24 * 60);
    let script = [
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8".to_string(),
        format!("$ev = Get-WinEvent -FilterHashtable @{{LogName='Application'; Id=1000,1001,1002; StartTime=(Get-Date).AddMinutes(-{minutes})}} -ErrorAction SilentlyContinue"),
        "@($ev | Select-Object @{n='hora';e={$_.TimeCreated.ToString('o')}}, @{n='id';e={$_.Id}}, @{n='fonte';e={$_.ProviderName}}, @{n='texto';e={$_.Message}}) | ConvertTo-Json -Compress".to_string(),
    ]
    .join("; ");
    let out = run(&script)?;
    let out = out.trim();
    if out.is_empty() { None } else { events_text(out) }
}

fn cut(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).unwrap_or("").chars().take(max).collect()
}

/// Placas de vídeo pelo WMI; o adaptador básico da Microsoft fica de fora.
pub fn gpus(run: Run) -> Vec<Gpu> {
    let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; @(Get-CimInstance Win32_VideoController | Select-Object Name, AdapterCompatibility, DriverVersion) | ConvertTo-Json -Compress";
    let Some(json) = run(script).and_then(|o| serde_json::from_str::<Value>(o.trim()).ok()) else { return vec![] };
    let list = match json {
        Value::Array(a) => a,
        obj @ Value::Object(_) => vec![obj],
        _ => vec![],
    };
    list.iter()
        .filter(|d| !d.get("AdapterCompatibility").and_then(Value::as_str).is_some_and(|v| v.trim().eq_ignore_ascii_case("Microsoft")))
        .take(8)
        .map(|d| {
            let vendor = match cut(d.get("AdapterCompatibility"), usize::MAX).as_str() {
                "Advanced Micro Devices, Inc." => "AMD".to_string(),
                "Intel Corporation" => "Intel".to_string(),
                v => v.chars().take(120).collect(),
            };
            Gpu { name: cut(d.get("Name"), 200), vendor, driver: cut(d.get("DriverVersion"), 120) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn events_and_gpus_parse_the_powershell_output() {
        let now = 1_800_000_000_000_i64;
        let script = Mutex::new(String::new());
        let events = r#"[{"hora":"2026-12-11T10:00:00Z","id":1000,"fonte":"Application Error","texto":" Faulting application javaw.exe, version 21 "},{"hora":"h","id":1,"fonte":"f","texto":"outro"}]"#;
        let run = |s: &str| {
            *script.lock().unwrap() = s.to_string();
            Some(events.to_string())
        };
        if cfg!(windows) {
            let out = events_since(Some(now - 600_000), now, &run).unwrap();
            assert!(script.lock().unwrap().contains("AddMinutes(-12)"));
            assert_eq!(out, "[2026-12-11T10:00:00Z] Application Error (1000)\nFaulting application javaw.exe, version 21\n");
            assert_eq!(events_since(Some(now - 600_000), now, &|_: &str| Some("  ".to_string())), None);
            assert_eq!(events_since(None, now, &run), events_since(Some(now - 3_600_000), now, &run));
            assert!(script.lock().unwrap().contains("AddMinutes(-62)"));
            events_since(Some(0), now, &run);
            assert!(script.lock().unwrap().contains("AddMinutes(-1440)"));
        } else {
            assert_eq!(events_since(Some(now - 600_000), now, &run), None);
        }

        let two = r#"[{"Name":"RTX 3060","AdapterCompatibility":"NVIDIA","DriverVersion":"32.0"},{"Name":"Microsoft Basic Display Adapter","AdapterCompatibility":"Microsoft","DriverVersion":"10"}]"#;
        let got = gpus(&|_: &str| Some(two.to_string()));
        assert_eq!(got, vec![Gpu { name: "RTX 3060".into(), vendor: "NVIDIA".into(), driver: "32.0".into() }]);
        let one = r#"{"Name":"Radeon","AdapterCompatibility":"Advanced Micro Devices, Inc.","DriverVersion":"1"}"#;
        assert_eq!(gpus(&|_: &str| Some(one.to_string()))[0].vendor, "AMD");
        let intel = r#"{"Name":"UHD","AdapterCompatibility":"Intel Corporation","DriverVersion":"2"}"#;
        assert_eq!(gpus(&|_: &str| Some(intel.to_string()))[0].vendor, "Intel");
        assert!(gpus(&|_: &str| None).is_empty());
    }
}
