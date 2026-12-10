//! Arquivos da Mojang de uma versão (manifesto, JSON da versão, índice e objetos de assets, bibliotecas, cliente,
//! log config), como o `MojangIndexProcessor` do helios. Tudo vai para `common/`.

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
