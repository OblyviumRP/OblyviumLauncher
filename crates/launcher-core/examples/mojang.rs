//! Instala os arquivos da Mojang de uma versão numa pasta de dados de TESTE e mede o tempo.
//! Uso: cargo run -p launcher-core --release --example mojang -- <pasta-de-dados> <versão> [--full] [--list-libs]
//! `--full` refaz todos os hashes (como "Verificar arquivos"); sem ele usa o cache (como Jogar).
//! `--list-libs` só imprime os caminhos das bibliotecas escolhidas (para comparar com o helios).

use launcher_core::download::{self, cache::VerifyCache, engine, verify};
use launcher_core::mojang;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(data), Some(mc)) = (args.first(), args.get(1)) else {
        return Err("uso: mojang <pasta-de-dados> <versão> [--full] [--list-libs]".into());
    };
    let data = PathBuf::from(data);
    // Fase 3: a pasta da 5.x só recebe gravação depois da conferência hash a hash.
    if data.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".OblyviumLauncher")) {
        return Err("recusado: use uma pasta de teste, não a .OblyviumLauncher".into());
    }
    let common = data.join("common");
    let client = download::client("fase3a")?;
    let list = mojang::assets(&client, &mojang::Endpoints::default(), &common, mc, mojang::os(), mojang::node_arch()).await?;

    if args.iter().any(|a| a == "--list-libs") {
        let libs = common.join("libraries");
        for a in &list {
            if let Ok(rel) = a.path.strip_prefix(&libs) {
                println!("{}", rel.to_string_lossy().replace('\\', "/"));
            }
        }
        return Ok(());
    }

    let cache_path = data.join("verify-cache.json");
    let cache = Mutex::new(VerifyCache::load(&cache_path));
    let mode = if args.iter().any(|a| a == "--full") { verify::Mode::Full } else { verify::Mode::Quick };
    let t = Instant::now();
    let bad = verify::invalid(&list, mode, &cache, &|_, _| {});
    println!("conferidos {} arquivos em {:.2?} ({mode:?}): {} a baixar", list.len(), t.elapsed(), bad.len());

    let t = Instant::now();
    let cancel = AtomicBool::new(false);
    engine::download_all(&client, &bad, &engine::Options::default(), &cancel, &|_| {})
        .await
        .map_err(|e| e.to_string())?;
    let bytes: u64 = bad.iter().filter_map(|a| a.size).sum();
    let secs = t.elapsed().as_secs_f64().max(0.001);
    println!("baixados {} arquivos, {:.1} MB em {:.1} s ({:.1} MB/s)", bad.len(), bytes as f64 / 1e6, secs, bytes as f64 / 1e6 / secs);

    // Confere de novo o que acabou de chegar; isso também põe os arquivos no cache.
    let again = verify::invalid(&bad, verify::Mode::Full, &cache, &|_, _| {});
    if !again.is_empty() {
        return Err(format!("{} arquivos não conferem depois do download", again.len()));
    }
    cache.into_inner().map_err(|e| e.to_string())?.save(&cache_path).map_err(|e| e.to_string())
}
