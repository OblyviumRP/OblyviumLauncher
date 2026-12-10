//! Aviso de memória antes de abrir o jogo (`memory.js` da 5.x): o que ainda dá para alocar (o commit livre) mais o
//! quanto os arquivos de paginação ainda crescem tem que cobrir a memória do jogo mais 2 GB.

use crate::distro::js_truthy;
use crate::launch::maven::{js_string, number};
use serde_json::Value;
use std::collections::HashMap;

const MARGIN_MB: f64 = 2048.0;
const MB: f64 = 1_048_576.0;

/// Um arquivo de paginação: alocado, máximo manual (0 = gerenciado pelo Windows) e o disco onde ele fica.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PageFile {
    pub alloc_mb: f64,
    pub max_mb: f64,
    pub volume_mb: f64,
    pub volume_free_mb: f64,
}

/// Falta memória: o que sobra e o que o jogo precisa, em MB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Low {
    pub free_mb: f64,
    pub need_mb: f64,
}

/// `growthMb`: quanto o arquivo ainda cresce. Gerenciado vai até 3x a RAM (no mínimo 4 GB) ou 1/8 do disco.
pub fn growth_mb(f: &PageFile, total_ram_mb: f64) -> f64 {
    let system_cap = (3.0 * total_ram_mb).max(4096.0).min(f.volume_mb / 8.0);
    let cap = if f.max_mb > 0.0 { f.max_mb } else { system_cap };
    (cap - f.alloc_mb).min(f.volume_free_mb).max(0.0)
}

/// `lowMemory`: `None` quando dá (ou quando não dá para medir).
pub fn low_memory(commit_free_mb: f64, total_ram_mb: f64, page_files: &[PageFile], max_ram_mb: f64) -> Option<Low> {
    if !commit_free_mb.is_finite() || max_ram_mb.is_nan() || max_ram_mb <= 0.0 {
        return None;
    }
    let free_mb = (commit_free_mb + page_files.iter().map(|f| growth_mb(f, total_ram_mb)).sum::<f64>()).floor();
    let need_mb = max_ram_mb + MARGIN_MB;
    (free_mb < need_mb).then_some(Low { free_mb, need_mb })
}

/// `Number(x) || 0`.
fn num(v: &Value) -> f64 {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => number(s),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    if n.is_nan() { 0.0 } else { n }
}

/// O `list` do memory.js: nada, um item solto ou uma lista (o `ConvertTo-Json` não faz lista de um item só).
fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Null => Vec::new(),
        Value::Array(a) => a.iter().collect(),
        other => vec![other],
    }
}

/// `pageFilesFrom`: a saída do PowerShell (`auto`, `usage`, `settings`). `volume` dá o tamanho e o livre do disco
/// de um arquivo, em MB.
pub fn page_files_from(json: &Value, volume: &dyn Fn(&str) -> (f64, f64)) -> Vec<PageFile> {
    let settings: HashMap<String, f64> = list(&json["settings"]).into_iter().map(|s| (js_string(&s["name"]).to_lowercase(), num(&s["max"]))).collect();
    let auto = js_truthy(&json["auto"]);
    list(&json["usage"])
        .into_iter()
        .map(|u| {
            let name = js_string(&u["name"]);
            let (volume_mb, volume_free_mb) = volume(&name);
            PageFile {
                alloc_mb: num(&u["alloc"]),
                max_mb: if auto { 0.0 } else { settings.get(&name.to_lowercase()).copied().unwrap_or(0.0) },
                volume_mb,
                volume_free_mb,
            }
        })
        .collect()
}

/// `ramMb` do crashreport.js: `4G` → 4096, `512M` → 512, outra coisa → 0. A 4c passa o `maxRAM` do perfil.
pub fn ram_mb(value: &str) -> f64 {
    let t = value.trim();
    let Some(unit) = t.chars().last() else { return 0.0 };
    let digits = &t[..t.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0.0;
    }
    let n: f64 = digits.parse().unwrap_or(0.0);
    match unit {
        'G' | 'g' => n * 1024.0,
        'M' | 'm' => n,
        _ => 0.0,
    }
}

/// `memoryWarning`: primeiro sem os arquivos de paginação; só se faltar, lê os arquivos (PowerShell) e confere de novo.
pub fn warning(max_ram_mb: f64) -> Option<Low> {
    let commit_free_mb = commit_free_kb()? / 1024.0;
    let total_ram_mb = crate::config::ram::total_memory() as f64 / MB;
    low_memory(commit_free_mb, total_ram_mb, &[], max_ram_mb)?;
    low_memory(commit_free_mb, total_ram_mb, &read_page_files(), max_ram_mb)
}

/// O `swapFree` do Electron no Windows: o commit livre (`ullAvailPageFile`), em KB.
#[cfg(windows)]
fn commit_free_kb() -> Option<f64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    }
    let mut m = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: m tem o tamanho declarado em `length`; a função só preenche a estrutura.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Some((m.avail_page_file / 1024) as f64)
}

/// Fora do Windows, o que o Electron dá: `swapFree` no Linux, `free` no macOS. Não conferido contra a 5.x.
#[cfg(not(windows))]
fn commit_free_kb() -> Option<f64> {
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_memory();
    let bytes = if cfg!(target_os = "linux") { sys.free_swap() } else { sys.free_memory() };
    Some((bytes / 1024) as f64)
}

#[cfg(windows)]
const PAGEFILES_PS: &str = concat!(
    "$c=Get-CimInstance Win32_ComputerSystem;",
    "$u=@(Get-CimInstance Win32_PageFileUsage | % { @{ name=$_.Name; alloc=$_.AllocatedBaseSize } });",
    "$s=@(Get-CimInstance Win32_PageFileSetting | % { @{ name=$_.Name; max=$_.MaximumSize } });",
    "@{ auto=$c.AutomaticManagedPagefile; usage=$u; settings=$s } | ConvertTo-Json -Compress -Depth 4"
);

/// `readPageFiles`: PowerShell escondido, 10 s no máximo; qualquer falha é lista vazia.
#[cfg(windows)]
fn read_page_files() -> Vec<PageFile> {
    let Some(out) = powershell(PAGEFILES_PS, std::time::Duration::from_secs(10)) else { return Vec::new() };
    serde_json::from_str::<Value>(&out).map(|j| page_files_from(&j, &volume_of)).unwrap_or_default()
}

#[cfg(not(windows))]
fn read_page_files() -> Vec<PageFile> {
    Vec::new()
}

/// Saída de um PowerShell sem janela, como o `execFile` da 5.x: `None` se não abriu, saiu com erro ou passou do tempo.
#[cfg(windows)]
fn powershell(script: &str, timeout: std::time::Duration) -> Option<String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    // Sem UTF-8 válido (página de código OEM) a saída vem trocada, não vazia, como no `execFile`.
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    });
    let deadline = std::time::Instant::now() + timeout;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = reader.join().ok()?;
    ok.then_some(out)
}

/// `volumeOf`: tamanho e livre do disco do arquivo (raiz como o `path.parse(file).root`), em MB; erro é (0, 0).
#[cfg(windows)]
fn volume_of(file: &str) -> (f64, f64) {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path, PathBuf};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let mut root = PathBuf::new();
    for c in Path::new(file).components() {
        match c {
            Component::Prefix(_) | Component::RootDir => root.push(c),
            _ => break,
        }
    }
    if root.as_os_str().is_empty() {
        return (0.0, 0.0);
    }
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: caminho terminado em zero; os três ponteiros são de u64 locais.
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) } == 0 {
        return (0.0, 0.0);
    }
    (total as f64 / MB, avail as f64 / MB)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(alloc_mb: f64, max_mb: f64, volume_mb: f64, volume_free_mb: f64) -> PageFile {
        PageFile { alloc_mb, max_mb, volume_mb, volume_free_mb }
    }

    #[test]
    fn managed_paging_grows_up_to_3x_ram_or_an_eighth_of_the_disk_limited_by_free_space() {
        assert_eq!(growth_mb(&file(1280.0, 0.0, 476000.0, 200000.0), 8192.0), 24576.0 - 1280.0);
        assert_eq!(growth_mb(&file(1280.0, 0.0, 476000.0, 3000.0), 8192.0), 3000.0);
        assert_eq!(growth_mb(&file(30483.0, 0.0, 243864.0, 67300.0), 32692.0), 0.0);
        assert_eq!(growth_mb(&file(2048.0, 4096.0, 476000.0, 200000.0), 8192.0), 2048.0);
    }

    #[test]
    fn an_8_gb_pc_with_managed_paging_gets_no_false_warning() {
        let paging = [file(1280.0, 0.0, 476000.0, 100000.0)];
        assert_eq!(low_memory(2500.0, 8192.0, &paging, 4096.0), None);
        assert_eq!(low_memory(2500.0, 8192.0, &[], 4096.0), Some(Low { free_mb: 2500.0, need_mb: 6144.0 }));
    }

    #[test]
    fn paging_at_the_ceiling_warns_like_the_2026_11_02_crash() {
        let full = [file(30483.0, 0.0, 243864.0, 67300.0)];
        assert_eq!(low_memory(5900.0, 32692.0, &full, 4096.0), Some(Low { free_mb: 5900.0, need_mb: 6144.0 }));
        assert_eq!(low_memory(7000.0, 32692.0, &full, 4096.0), None);
        assert_eq!(low_memory(f64::NAN, 0.0, &[], 4096.0), None);
        assert_eq!(low_memory(100.0, 0.0, &[], 0.0), None);
        assert_eq!(low_memory(100.4 + 0.5, 0.0, &[], 4096.0).unwrap().free_mb, 100.0, "arredonda para baixo");
    }

    #[test]
    fn reads_the_powershell_output_managed_ignores_the_max_manual_uses_it() {
        let names = std::cell::RefCell::new(Vec::new());
        let volume = |n: &str| {
            names.borrow_mut().push(n.to_string());
            (476000.0, 200000.0)
        };
        let auto = page_files_from(&json!({"auto": true, "usage": {"name": "C:/pagefile.sys", "alloc": 1280}, "settings": []}), &volume);
        assert_eq!(auto, [file(1280.0, 0.0, 476000.0, 200000.0)]);
        assert_eq!(*names.borrow(), ["C:/pagefile.sys"]);
        let manual = page_files_from(
            &json!({"auto": false, "usage": [{"name": "C:/pagefile.sys", "alloc": 2048}], "settings": [{"name": "c:/pagefile.sys", "max": 4096}]}),
            &volume,
        );
        assert_eq!(manual[0].max_mb, 4096.0);
        assert!(page_files_from(&json!({"auto": true}), &volume).is_empty());
        assert_eq!(page_files_from(&json!({"usage": [{"name": "D:/p.sys", "alloc": "x"}]}), &volume)[0].alloc_mb, 0.0, "`Number(x) || 0`");
    }

    #[test]
    fn ram_mb_reads_the_config_value() {
        assert_eq!(ram_mb("4G"), 4096.0);
        assert_eq!(ram_mb(" 512m "), 512.0);
        assert_eq!(ram_mb("4"), 0.0);
        assert_eq!(ram_mb("4.5G"), 0.0);
        assert_eq!(ram_mb(""), 0.0);
        assert_eq!(ram_mb("G"), 0.0);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_commit_limit_of_this_machine() {
        assert!(commit_free_kb().is_some_and(|kb| kb > 0.0));
    }

    /// Mostra os arquivos de paginação desta máquina (PowerShell, alguns segundos).
    #[cfg(windows)]
    #[test]
    #[ignore = "roda o PowerShell; rodar com --ignored"]
    fn reads_the_page_files_of_this_machine() {
        let files = read_page_files();
        println!("{files:?}");
        assert!(files.iter().all(|f| f.volume_mb > 0.0), "disco de cada arquivo lido");
    }
}
