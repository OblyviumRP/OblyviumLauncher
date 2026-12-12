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

/// O std não classifica ERROR_SHARING_VIOLATION (32) e ERROR_LOCK_VIOLATION (33); o Node chama os dois de EBUSY.
pub(crate) fn io_kind(e: &io::Error) -> io::ErrorKind {
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) { io::ErrorKind::ResourceBusy } else { e.kind() }
}

impl ContentError {
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        ContentError { code, source: Source::Modrinth, detail: detail.into() }
    }

    pub fn curseforge(code: Code, detail: impl Into<String>) -> Self {
        ContentError { code, source: Source::CurseForge, detail: detail.into() }
    }

    pub fn io(e: &io::Error, what: &std::path::Path) -> Self {
        ContentError::new(Code::Io(io_kind(e)), format!("{}: {e}", what.display()))
    }

    pub fn with_source(mut self, source: Source) -> Self {
        self.source = source;
        self
    }

    /// O texto do `modrinthMessage` da 5.x, sem tirar nem pôr.
    pub fn user_message(&self) -> String {
        let (text, title) = self.user_template();
        match title {
            Some(t) => text.replace("{title}", t),
            None => text,
        }
    }

    /// O texto com `{title}` ainda por preencher e o título: a tela traduz o modelo e depois preenche, como o `t(..., { title })` da 5.x.
    pub fn user_template(&self) -> (String, Option<&str>) {
        let cf = self.source == Source::CurseForge;
        let text = match &self.code {
            Code::Blocked { title, dependency: true } => return ("Não dá para instalar: ele precisa de {title}, que é proibido pela staff.".into(), Some(title)),
            Code::Blocked { title, dependency: false } => return ("{title} é proibido pela staff.".into(), Some(title)),
            Code::AlreadyInstalled { title } => return ("{title} já está instalado neste perfil.".into(), Some(title)),
            Code::NoCompatibleVersion { title } => return ("{title} não tem versão para este servidor.".into(), Some(title)),
            Code::HashMismatch => "O arquivo baixado veio diferente do esperado e foi descartado. Tente novamente.".into(),
            Code::RateLimited => "Muitas buscas seguidas, aguarde alguns segundos.".into(),
            Code::DestinationExists => "Já existe um arquivo com esse nome na pasta.".into(),
            Code::BadFilename if cf => "O arquivo anunciado pelo CurseForge tem um nome inválido e foi recusado.".into(),
            Code::BadFilename => "O arquivo anunciado pela Modrinth tem um nome inválido e foi recusado.".into(),
            Code::NoDownload { title, .. } => return ("O autor de {title} só permite baixar pelo site do CurseForge.".into(), Some(title)),
            Code::UnsupportedType => "Esse tipo de conteúdo não é suportado pelo launcher.".into(),
            // EBUSY, EPERM e EACCES chegam no Rust como estes três.
            Code::Io(io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy | io::ErrorKind::ExecutableFileBusy) => {
                "O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.".into()
            }
            Code::Io(io::ErrorKind::NotFound | io::ErrorKind::StorageFull) => "Não foi possível ler a pasta do perfil.".into(),
            _ if cf => "Não foi possível falar com o CurseForge. Verifique a conexão e tente de novo.".into(),
            _ => "Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.".into(),
        };
        (text, None)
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

    #[cfg(windows)]
    #[test]
    fn a_file_held_by_the_game_says_so_on_windows() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("sodium.jar");
        std::fs::write(&jar, "x").unwrap();
        // O Java abre o jar sem compartilhar a exclusão: renomear e apagar falham com ERROR_SHARING_VIOLATION.
        let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&jar).unwrap();
        let e = std::fs::rename(&jar, dir.path().join("sodium.jar.disabled")).unwrap_err();
        assert_eq!(ContentError::io(&e, &jar).user_message(), "O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.");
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
