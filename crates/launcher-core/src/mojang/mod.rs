//! Arquivos da Mojang de uma versão (manifesto, JSON da versão, índice e objetos de assets, bibliotecas, cliente,
//! log config), como o `MojangIndexProcessor` do helios. Tudo vai para `common/`.

pub mod files;
pub mod index;
pub mod rules;

/// Nome do sistema como o helios (`getMojangOS`).
pub fn os_of(rust_os: &str) -> &str {
    match rust_os {
        "macos" => "osx",
        other => other,
    }
}

/// `process.arch` do Node.
pub fn node_arch_of(rust_arch: &str) -> &str {
    match rust_arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

pub fn os() -> &'static str {
    os_of(std::env::consts::OS)
}

pub fn node_arch() -> &'static str {
    node_arch_of(std::env::consts::ARCH)
}

use crate::download::Asset;
use std::path::Path;

pub const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const RESOURCES: &str = "https://resources.download.minecraft.net";

/// Endereços da Mojang; os testes trocam por um servidor local.
pub struct Endpoints {
    pub manifest: String,
    pub resources: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints { manifest: VERSION_MANIFEST.into(), resources: RESOURCES.into() }
    }
}

/// Manifesto → JSON da versão → índice de assets → lista de arquivos. Grava só os dois JSON em `common/`.
pub async fn assets(client: &reqwest::Client, ep: &Endpoints, common: &Path, mc: &str, os: &str, arch: &str) -> Result<Vec<Asset>, String> {
    let version = index::load_version(client, &ep.manifest, common, mc).await?;
    let idx = index::load_asset_index(client, common, &version).await?;
    Ok(files::game_assets(common, &version, &idx, os, arch, &ep.resources))
}
