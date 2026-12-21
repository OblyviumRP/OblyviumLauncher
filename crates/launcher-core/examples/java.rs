//! Acha ou instala o Java de um servidor numa pasta de dados de TESTE, como o Jogar, e mede o tempo.
//! Uso: cargo run -p launcher-core --release --example java -- <pasta-de-dados> <servidor>

use launcher_core::download::{self, engine::Progress, Events};
use launcher_core::java::{self, probe, remote, Found};
use launcher_core::{distro, mojang};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const USAGE: &str = "uso: java <pasta-de-dados> <servidor>";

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
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let distro = distro::fetch::load(distro::fetch::REMOTE_URL, &data).await.ok_or(distro::fetch::LOAD_ERROR)?;
    let server = distro.server(server_id).ok_or_else(|| format!("o servidor {server_id} não está na distribuição"))?;
    let (os, arch) = (std::env::consts::OS, mojang::node_arch());
    let opts = &server.java;
    println!("faixa {}, sugerido {}, {}", opts.supported, opts.suggested_major, opts.distribution);

    let status = |s: &str| println!("· {s}");
    let t = Instant::now();
    let exec = match java::find(None, &data, &opts.supported, os, arch, &probe::probe, &status) {
        Found::Other(e) => {
            println!("achou sem baixar");
            e
        }
        Found::Current => unreachable!("sem Java na config"),
        Found::Missing => {
            let client = download::client("fase3c")?;
            let cancel = AtomicBool::new(false);
            let progress = |_: Progress| {};
            let installed = java::install::install(&client, &remote::Endpoints::default(), opts, &data, os, arch, &cancel, &Events { status: &status, progress: &progress }).await?;
            // Confere como o próximo Jogar vai conferir.
            match java::find(None, &data, &opts.supported, os, arch, &probe::probe, &status) {
                Found::Other(e) if e == installed => e,
                other => return Err(format!("instalou {installed}, mas a busca depois deu {other:?}")),
            }
        }
    };
    let p = probe::probe(Path::new(&exec)).ok_or("o Java instalado não responde")?;
    println!("{exec}");
    println!("java.version {:?}, vendor {:?}, {:.1} s", p.get("java.version"), p.get("java.vendor"), t.elapsed().as_secs_f64());
    Ok(())
}
