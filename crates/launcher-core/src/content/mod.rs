//! Conteúdo assinado do Oblyvium (`core/conteudo.js`): o pack da rede e a loja de arquivos por hash, sempre
//! dentro de `<pasta do jogo>/oblyvium/`. Nunca apaga nada.

pub mod format;
pub mod sig;

pub use sig::Keys;

/// Endereço do conteúdo, com `/` no fim.
pub const BASE: &str = "https://launcher.oblyvium.com.br/conteudo/";

mod sync;

pub use sync::{sync_network, sync_store, Remote};
