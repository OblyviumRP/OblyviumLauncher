//! Prepara um servidor numa pasta de dados de TESTE como o Jogar (ou como o "Verificar arquivos" com `--full`,
//! que refaz todos os hashes e não mexe no conteúdo) e mede o tempo.
//! Uso: cargo run -p launcher-core --release --example pack -- <pasta-de-dados> <servidor> [--perfil <id>] [--full]

use launcher_core::download::{self, engine::Progress, verify, Events};
use launcher_core::{content, distro, mojang, prepare};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const USAGE: &str = "uso: pack <pasta-de-dados> <servidor> [--perfil <id>] [--full]";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(data), Some(server_id)) = (args.first(), args.get(1)) else { return Err(USAGE.into()) };
    let data = PathBuf::from(data);
    // Fase 3: a pasta da 5.x só recebe gravação depois da conferência hash a hash.
    // O Windows ignora '.' e espaço no fim do nome de pasta.
    let protected = |c: std::path::Component| {
        let n = c.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).to_lowercase();
        n == ".oblyviumlauncher" || n == "oblyvium launcher"
    };
    // Caminho absoluto: um relativo rodado de dentro da pasta do launcher também é recusado.
    if std::path::absolute(&data).map_err(|e| e.to_string())?.components().any(protected) {
        return Err("recusado: use uma pasta de teste, não a do launcher (.OblyviumLauncher ou Oblyvium Launcher)".into());
    }
    let profile = args.iter().position(|a| a == "--perfil").and_then(|i| args.get(i + 1)).map_or("padrao", String::as_str);
    let full = args.iter().any(|a| a == "--full");
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;

    // Grava a cópia da distribuição na pasta de teste, não na do launcher.
    let distro = distro::fetch::load(distro::fetch::REMOTE_URL, &data).await.ok_or(distro::fetch::LOAD_ERROR)?;
    let server = distro.server(server_id).ok_or_else(|| format!("o servidor {server_id} não está na distribuição"))?;
    let client = download::client("fase3b")?;
    let cancel = AtomicBool::new(false);
    let keys = content::Keys::production();
    let remote = content::Remote { client: &client, base: content::BASE, keys: &keys, retry_delay: Duration::from_secs(1), cancel: &cancel };
    let cache = data.join("verify-cache.json");
    let endpoints = mojang::Endpoints::default();
    let job = prepare::Job {
        client: &client,
        data: &data,
        server,
        profile,
        mojang: &endpoints,
        content: (!full).then_some(remote),
        sources: None,
        mode: if full { verify::Mode::Full } else { verify::Mode::Quick },
        cache: &cache,
        cancel: &cancel,
    };
    let status = |s: &str| println!("· {s}");
    let progress = |_: Progress| {};
    let t = Instant::now();
    let r = prepare::run(&job, &Events { status: &status, progress: &progress }).await?;
    let secs = t.elapsed().as_secs_f64().max(0.001);
    println!(
        "{} conferidos ({} do pack), {} baixados, {:.1} MB, {:.1} s no total",
        r.checked, r.pack_files, r.downloaded, r.bytes as f64 / 1e6, secs
    );
    println!("mods desligados: {:?}; rede: {:?}; loja: {:?}", r.mods_disabled, r.network, r.store);
    Ok(())
}
