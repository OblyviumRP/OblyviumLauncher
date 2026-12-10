//! Erros da aba de conteúdo, da busca e da instalação, com os códigos da 5.x (`ModrinthError`, `CurseForgeError`
//! e os `code` do Node) e o texto que o jogador vê (`modrinthMessage`, electron.ts:275-307).

use std::fmt;
use std::io;

/// De onde veio o erro: decide o texto de `BadFilename` e o padrão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Modrinth,
    CurseForge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    DestinationExists,
    BadFilename,
    Blocked { title: String, dependency: bool },
    AlreadyInstalled { title: String },
    NoCompatibleVersion { title: String },
    HashMismatch,
    RateLimited,
    UnsupportedType,
    /// O autor só deixa baixar pelo site do CurseForge; `url` é a página do projeto.
    NoDownload { title: String, url: Option<String> },
    NotFound,
    /// Rede, HTTP fora de 2xx, resposta que não se entende.
    Unavailable,
    /// Erro de arquivo do sistema (`EBUSY`, `ENOENT`...).
    Io(io::ErrorKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentError {
    pub code: Code,
    pub source: Source,
    /// Detalhe para o log (em inglês, como na 5.x); o jogador vê `user_message`.
    pub detail: String,
}

impl ContentError {
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        ContentError { code, source: Source::Modrinth, detail: detail.into() }
    }

    pub fn curseforge(code: Code, detail: impl Into<String>) -> Self {
        ContentError { code, source: Source::CurseForge, detail: detail.into() }
    }

    pub fn io(e: &io::Error, what: &std::path::Path) -> Self {
        ContentError::new(Code::Io(e.kind()), format!("{}: {e}", what.display()))
    }

    pub fn with_source(mut self, source: Source) -> Self {
        self.source = source;
        self
    }

    /// O texto do `modrinthMessage` da 5.x, sem tirar nem pôr.
    pub fn user_message(&self) -> String {
        let cf = self.source == Source::CurseForge;
        match &self.code {
            Code::Blocked { title, dependency: true } => format!("Não dá para instalar: ele precisa de {title}, que é proibido pela staff."),
            Code::Blocked { title, dependency: false } => format!("{title} é proibido pela staff."),
            Code::AlreadyInstalled { title } => format!("{title} já está instalado neste perfil."),
            Code::NoCompatibleVersion { title } => format!("{title} não tem versão para este servidor."),
            Code::HashMismatch => "O arquivo baixado veio diferente do esperado e foi descartado. Tente novamente.".into(),
            Code::RateLimited => "Muitas buscas seguidas, aguarde alguns segundos.".into(),
            Code::DestinationExists => "Já existe um arquivo com esse nome na pasta.".into(),
            Code::BadFilename if cf => "O arquivo anunciado pelo CurseForge tem um nome inválido e foi recusado.".into(),
            Code::BadFilename => "O arquivo anunciado pela Modrinth tem um nome inválido e foi recusado.".into(),
            Code::NoDownload { title, .. } => format!("O autor de {title} só permite baixar pelo site do CurseForge."),
            Code::UnsupportedType => "Esse tipo de conteúdo não é suportado pelo launcher.".into(),
            // EBUSY, EPERM e EACCES chegam no Rust como estes três.
            Code::Io(io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy | io::ErrorKind::ExecutableFileBusy) => {
                "O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.".into()
            }
            Code::Io(io::ErrorKind::NotFound | io::ErrorKind::StorageFull) => "Não foi possível ler a pasta do perfil.".into(),
            _ if cf => "Não foi possível falar com o CurseForge. Verifique a conexão e tente de novo.".into(),
            _ => "Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.".into(),
        }
    }
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for ContentError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_the_5x_texts() {
        let t = |code: Code| ContentError::new(code, "").user_message();
        assert_eq!(t(Code::Blocked { title: "Sodium".into(), dependency: true }), "Não dá para instalar: ele precisa de Sodium, que é proibido pela staff.");
        assert_eq!(t(Code::Blocked { title: "Sodium".into(), dependency: false }), "Sodium é proibido pela staff.");
        assert_eq!(t(Code::AlreadyInstalled { title: "Iris".into() }), "Iris já está instalado neste perfil.");
        assert_eq!(t(Code::NoCompatibleVersion { title: "Iris".into() }), "Iris não tem versão para este servidor.");
        assert_eq!(t(Code::Io(io::ErrorKind::PermissionDenied)), "O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.");
        assert_eq!(t(Code::Io(io::ErrorKind::NotFound)), "Não foi possível ler a pasta do perfil.");
        assert_eq!(t(Code::NotFound), "Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.");
    }

    #[test]
    fn curseforge_changes_the_source_specific_texts() {
        let cf = |code: Code| ContentError::curseforge(code, "").user_message();
        assert_eq!(cf(Code::BadFilename), "O arquivo anunciado pelo CurseForge tem um nome inválido e foi recusado.");
        assert_eq!(ContentError::new(Code::BadFilename, "").user_message(), "O arquivo anunciado pela Modrinth tem um nome inválido e foi recusado.");
        assert_eq!(cf(Code::Unavailable), "Não foi possível falar com o CurseForge. Verifique a conexão e tente de novo.");
        assert_eq!(cf(Code::NoDownload { title: "Mapa".into(), url: None }), "O autor de Mapa só permite baixar pelo site do CurseForge.");
    }
}
