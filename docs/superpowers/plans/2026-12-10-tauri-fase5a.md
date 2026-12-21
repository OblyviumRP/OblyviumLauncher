# Fase 5a — conteúdo do perfil, Modrinth e CurseForge — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a aba de conteúdo do perfil, a busca e a instalação pela Modrinth e pelo CurseForge, a lista de bloqueio da staff no Jogar, o arquivo `.oblyvium`, as capturas e o log saem do Rust, e os 19 métodos do contrato que ainda caem no `mock.ts` nessa área passam a ser de verdade.

**Architecture:** quatro módulos novos no `launcher-core` (`profile_content` para os arquivos do perfil, `modrinth`, `curseforge` e `additions`), sem Tauri, testados com o servidor de teste local; o passo da lista de bloqueio entra em `prepare::run`; a casca ganha `src-tauri/src/content.rs` com os comandos e o plugin de diálogo; `tauri.ts` troca os métodos do mock e renderiza a descrição dos projetos com `marked` + `DOMPurify`, as mesmas regras do `richtext.js` da 5.x.

**Tech Stack:** Rust 2021 (`reqwest` 0.13, `serde_json`, `zip` 9, `sha1`/`sha2`/`md-5`, `tokio`), Tauri 2 (`tauri-plugin-dialog` novo, protocolo `asset`), React/TypeScript (`marked` 15, `dompurify` 3, as versões da 5.x).

---

## Contexto

- Raiz: `E:\Oblyvium-Projects\OblyviumLauncher-tauri` (worktree, branch `feat/tauri-fase0`). Commits locais, nunca push, nunca `--amend`, nunca `git stash` sem nome.
- Fonte da verdade: `origin/main` (5.4.2). Ler arquivos da 5.x com `git show origin/main:<caminho>`. Antes de começar, `git fetch` e `git log --oneline 07dd68e..origin/main -- app/assets/js/contentmanager.js app/assets/js/modrinth.js app/assets/js/curseforge.js app/assets/js/adicoes.js ui/src/backend/electron.ts`: se houver commit novo, portar junto.
- Levantamento completo (com linhas da 5.x): `docs/superpowers/notes/2026-12-10-fase5-brief-conteudo-modrinth.md`. As seções citadas como "brief §N" são desse arquivo.
- cargo: `/c/Users/Erick/.cargo/bin/cargo.exe` (Git Bash) ou `cargo` (PowerShell). Pacotes: `launcher-core` e `oblyvium-launcher`. `cargo test` aceita um filtro só.
- Interface: `npm --prefix ui run build` (roda `tsc` e o i18n:check).
- Identificadores em inglês; texto para o jogador em pt-BR, copiado da 5.x sem mudar uma letra.
- Testes nunca falam com a Modrinth, o CurseForge ou o site de verdade: tudo passa pelo `testserver`.
- O app só se testa à mão fora do app do Claude (PowerShell aberto pelo Win+R): dentro dele o `%APPDATA%` é redirecionado e o Fabric quebra (achado da 4c).

## Decisões (Erick, 2026-12-10)

- Fase 5 dividida em 5a (este plano), 5b (instâncias dos jogadores) e 5c (skins e relatórios de falha).
- A descrição dos projetos é limpa na interface, com `marked` + `DOMPurify` e as regras do `richtext.js`, em vez de Rust (desvio consciente da spec §4).

## Regras da 5.x mantidas de propósito (regra "replicar tudo")

- Lista de bloqueio no Jogar: se a Modrinth não responde, a conferência é pulada (a 5.x faz assim, `launchservice.js:265-270`). Instâncias de jogadores usam lista vazia (isso chega na 5b).
- Desligar qualquer shader desliga o shader ativo (`contentmanager.js:192`); `removeContent` de shader passa por aí.
- `updateContent` usa a versão guardada pela última `listContent` e ignora o `versionId` que recebe; sem versão guardada não faz nada.
- `.oblyvium`: qualquer caminho dentro da pasta do jogo é aceito (não só as cinco pastas), e link sem `sha1` é conferido só pelo tamanho.
- `x.jar.disabled` existente não impede instalar `x.jar`.

## Desvios conscientes

- Nome de arquivo que chega da interface (`setContentEnabled`, `removeContent`, `updateContent`) tem de ser um nome só, sem `/`, `\`, `..`: a 5.x não confere. A janela é uma fronteira de confiança.
- `openGameFolder(sub)`: `sub` passa por `safe_join` (a 5.x junta direto).
- `listContent` com erro chega com o título "Não foi possível carregar o conteúdo", e `uploadContent` com "Não foi possível adicionar os arquivos" (a 5.x jogava os dois sem título).
- `describeAdditions` vira `Promise` no contrato (`types.ts`), com um `await` em `ui/src/store/launcher.ts`; o `electron.ts` continua funcionando, porque `await` num valor comum devolve o valor.
- Falha de rede no download de um arquivo do CurseForge mostra "Não foi possível falar com o CurseForge". Na 5.x o download passa pelo `Modrinth.downloadChecked` e o texto dizia "Modrinth".
- `update` sempre recebe o tipo do arquivo: a 5.x adivinha pela extensão antiga quando o tipo falta, mas todo chamador da 5.x já passa o tipo.
- `.oblyvium` que não é zip, ou com o índice em JSON quebrado, mostra "O arquivo não é um pacote de adições do Oblyvium." Na 5.x o jogador via a mensagem crua do AdmZip ou do `JSON.parse`, em inglês.
- A lista de bloqueio do Jogar chega à interface pelo `Report` do `prepare` (um evento `blocked` depois da preparação), não no meio dela. O aviso aparece no mesmo Jogar, alguns instantes depois.

## Mapa de arquivos

| Arquivo | O que faz |
|---|---|
| `crates/launcher-core/src/profile_content/mod.rs` | `Kind`, pastas, listar, ligar/desligar, `options.txt`, shaders, remover (Task 1) |
| `crates/launcher-core/src/profile_content/error.rs` | `ContentError` com os códigos da 5.x e as mensagens em pt-BR (Task 1) |
| `crates/launcher-core/src/profile_content/describe.rs` | `describe`, `list_with_updates`, `installed_projects`, `update_file`, `modpack_projects` (Task 4), `find_blocked` (Task 5) |
| `crates/launcher-core/src/modrinth/mod.rs` | cliente, caches, alvo do servidor, lista de bloqueio, nome seguro, download conferido (Task 2); busca e versão de modpack (Task 8) |
| `crates/launcher-core/src/modrinth/install.rs` | `resolve_install`, `install`, `update` (Task 4) |
| `crates/launcher-core/src/curseforge/mod.rs` | cliente pelo site, impressão digital, busca, arquivo compatível (Task 3) |
| `crates/launcher-core/src/curseforge/install.rs` | `resolve_install`, `install` (Task 4) |
| `crates/launcher-core/src/additions.rs` | `.oblyvium`: exportar, ler, importar (Task 6) |
| `crates/launcher-core/src/download/hash.rs` | `Algo::Sha512` (Task 2) |
| `crates/launcher-core/src/testserver.rs` | guarda query e método; rota com resposta montada por função (Task 2) |
| `crates/launcher-core/src/prepare.rs` | passo da lista de bloqueio (Task 5) |
| `src-tauri/src/content.rs` | aba de conteúdo, capturas, log e pastas (Task 7); descobrir, instalar e `.oblyvium` (Task 8) |
| `src-tauri/src/main.rs`, `Cargo.toml`, `tauri.conf.json` | plugin de diálogo, protocolo `asset`, comandos (Tasks 7 e 8) |
| `src-tauri/src/play.rs` | `PlayEvent::Blocked` (Task 5), `data_dir` e `is_busy` para a casca (Tasks 7 e 8) |
| `ui/src/backend/richtext.ts` | `render` com `marked` + `DOMPurify` (Task 9) |
| `ui/src/backend/tauri.ts`, `types.ts`, `ui/src/store/launcher.ts`, `ui/src/components/layout/app-shell.tsx`, `electron.ts`, `mock.ts` | contrato ligado, `describeAdditions` assíncrono, soltar arquivos (Task 9) |

### Task 1: `profile_content` — arquivos do perfil sem rede

Porta a parte local do `contentmanager.js` (linhas 1-204) e as mensagens de erro do `electron.ts:275-307`. Testes: `contentmanager.test.js` 1 a 8, mais os casos que a 5.x não testa.

**Files:**
- Create: `crates/launcher-core/src/profile_content/mod.rs`
- Create: `crates/launcher-core/src/profile_content/error.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod profile_content;`)

- [ ] **Step 1: Escrever `error.rs` (códigos e mensagens, com testes)**

```rust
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
```

- [ ] **Step 2: Escrever os testes de `mod.rs` (portados de `contentmanager.test.js` 1-8)**

No fim de `crates/launcher-core/src/profile_content/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    pub(crate) fn game(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in files {
            let p = dir.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn read(dir: &Path, rel: &str) -> String {
        fs::read_to_string(dir.join(rel)).unwrap()
    }

    fn names(files: &[LocalFile]) -> Vec<(&str, bool)> {
        files.iter().map(|f| (f.file_name.as_str(), f.enabled)).collect()
    }

    fn ls(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn mods_follow_disabled_and_skip_other_files() {
        let dir = game(&[("mods/a.jar", "a"), ("mods/b.jar.disabled", "b"), ("mods/leia.txt", "x")]);
        assert_eq!(names(&list_files(dir.path(), Kind::Mod).unwrap()), [("a.jar", true), ("b.jar.disabled", false)]);
    }

    #[test]
    fn missing_folder_lists_nothing() {
        let dir = game(&[]);
        assert!(list_files(dir.path(), Kind::Shader).unwrap().is_empty());
    }

    #[test]
    fn toggling_a_mod_renames_it() {
        let dir = game(&[("mods/a.jar", "a")]);
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar", false).unwrap(), "a.jar.disabled");
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar.disabled", true).unwrap(), "a.jar");
        assert_eq!(set_enabled(dir.path(), Kind::Mod, "a.jar", true).unwrap(), "a.jar");
        assert_eq!(ls(&dir.path().join("mods")), ["a.jar"]);
    }

    #[test]
    fn enabling_a_mod_never_overwrites() {
        let dir = game(&[("mods/a.jar", "ativo"), ("mods/a.jar.disabled", "inativo")]);
        let err = set_enabled(dir.path(), Kind::Mod, "a.jar.disabled", true).unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert!(err.detail.contains("Destination exists"));
        assert_eq!(read(dir.path(), "mods/a.jar"), "ativo");
        assert_eq!(read(dir.path(), "mods/a.jar.disabled"), "inativo");
    }

    #[test]
    fn resource_packs_live_in_options_txt_without_losing_lines() {
        let dir = game(&[
            ("resourcepacks/x.zip", "x"),
            ("resourcepacks/y.zip", "y"),
            ("options.txt", "version:3465\nresourcePacks:[\"vanilla\",\"fabric\"]\nfov:0.0\n"),
        ]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        set_enabled(dir.path(), Kind::ResourcePack, "y.zip", true).unwrap();
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", false).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "version:3465\nresourcePacks:[\"vanilla\",\"fabric\",\"file/y.zip\"]\nfov:0.0\n");
        assert_eq!(names(&list_files(dir.path(), Kind::ResourcePack).unwrap()), [("x.zip", false), ("y.zip", true)]);
    }

    #[test]
    fn resource_pack_without_options_txt_adds_the_line() {
        let dir = game(&[("resourcepacks/x.zip", "x")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "resourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
    }

    #[test]
    fn broken_resource_packs_line_counts_as_vanilla() {
        let null = game(&[("resourcepacks/x.zip", "x"), ("options.txt", "resourcePacks:null\n")]);
        assert!(enabled_resource_packs(null.path()).unwrap().is_empty());
        set_enabled(null.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(null.path(), "options.txt"), "resourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
        let obj = game(&[("options.txt", "resourcePacks:{}\n")]);
        assert!(enabled_resource_packs(obj.path()).unwrap().is_empty());
    }

    #[test]
    fn crlf_options_txt_is_rewritten_with_lf_like_5x() {
        let dir = game(&[("resourcepacks/x.zip", "x"), ("options.txt", "fov:0.0\r\nresourcePacks:[\"vanilla\"]\r\n")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        assert_eq!(read(dir.path(), "options.txt"), "fov:0.0\nresourcePacks:[\"vanilla\",\"file/x.zip\"]\n");
    }

    #[test]
    fn folder_packs_and_disabled_zips_are_not_listed() {
        let dir = game(&[("resourcepacks/pasta/pack.mcmeta", "{}"), ("resourcepacks/x.zip.disabled", "x"), ("resourcepacks/y.ZIP", "y")]);
        assert_eq!(names(&list_files(dir.path(), Kind::ResourcePack).unwrap()), [("y.ZIP", false)]);
    }

    #[test]
    fn one_shader_at_a_time_written_for_optifine_oculus_and_iris() {
        let dir = game(&[("shaderpacks/s1.zip", "1"), ("shaderpacks/s2.zip", "2"), ("config/oculus.properties", "maxShadowRenderDistance=32\n")]);
        set_enabled(dir.path(), Kind::Shader, "s1.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s2.zip", true).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap().as_deref(), Some("s2.zip"));
        assert_eq!(read(dir.path(), "optionsshaders.txt"), "shaderPack=s2.zip\n");
        assert_eq!(read(dir.path(), "config/oculus.properties"), "maxShadowRenderDistance=32\nshaderPack=s2.zip\nenableShaders=true\n");
        assert!(dir.path().join("config/iris.properties").exists());
        set_enabled(dir.path(), Kind::Shader, "s2.zip", false).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap(), None);
    }

    #[test]
    fn internal_or_disabled_shader_is_not_active() {
        let internal = game(&[("optionsshaders.txt", "shaderPack=(internal)\n")]);
        assert_eq!(active_shader(internal.path()).unwrap(), None);
        let off = game(&[("config/iris.properties", "shaderPack=s.zip\nenableShaders=false\n")]);
        assert_eq!(active_shader(off.path()).unwrap(), None);
        let iris = game(&[("optionsshaders.txt", "shaderPack=OFF\n"), ("config/iris.properties", "shaderPack=s.zip\n")]);
        assert_eq!(active_shader(iris.path()).unwrap().as_deref(), Some("s.zip"));
    }

    #[test]
    fn turning_off_any_shader_turns_off_the_active_one_like_5x() {
        let dir = game(&[("shaderpacks/s1.zip", "1"), ("shaderpacks/s2.zip", "2")]);
        set_enabled(dir.path(), Kind::Shader, "s1.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s2.zip", false).unwrap();
        assert_eq!(active_shader(dir.path()).unwrap(), None);
    }

    #[test]
    fn remove_takes_the_file_and_its_activation() {
        let dir = game(&[("resourcepacks/x.zip", "x"), ("shaderpacks/s.zip", "s"), ("mods/m.jar", "m")]);
        set_enabled(dir.path(), Kind::ResourcePack, "x.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "s.zip", true).unwrap();
        let trashed = std::sync::Mutex::new(Vec::new());
        let trash = |p: &Path| {
            trashed.lock().unwrap().push(p.file_name().unwrap().to_string_lossy().into_owned());
            fs::remove_file(p).map_err(|e| e.to_string())
        };
        remove(dir.path(), Kind::ResourcePack, "x.zip", &trash).unwrap();
        remove(dir.path(), Kind::Shader, "s.zip", &trash).unwrap();
        remove(dir.path(), Kind::Mod, "m.jar", &trash).unwrap();
        assert!(enabled_resource_packs(dir.path()).unwrap().is_empty());
        assert_eq!(active_shader(dir.path()).unwrap(), None);
        assert!(ls(&dir.path().join("resourcepacks")).is_empty());
        assert_eq!(*trashed.lock().unwrap(), ["x.zip", "s.zip", "m.jar"]);
    }

    #[test]
    fn remove_falls_back_to_delete_when_the_trash_fails() {
        let dir = game(&[("mods/m.jar", "m")]);
        remove(dir.path(), Kind::Mod, "m.jar", &|_| Err("sem lixeira".into())).unwrap();
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[test]
    fn names_from_the_window_must_be_one_file_name() {
        let dir = game(&[("mods/a.jar", "a"), ("segredo.jar", "s")]);
        for bad in ["../segredo.jar", "a/b.jar", "a\\b.jar", "..", ".", ""] {
            assert!(set_enabled(dir.path(), Kind::Mod, bad, false).is_err(), "{bad}");
            assert!(remove(dir.path(), Kind::Mod, bad, &|_| Ok(())).is_err(), "{bad}");
        }
        assert!(dir.path().join("segredo.jar").exists());
    }

    #[test]
    fn kind_names_match_the_contract() {
        assert_eq!(serde_json::to_string(&Kind::ResourcePack).unwrap(), "\"resourcepack\"");
        assert_eq!(serde_json::from_str::<Kind>("\"shader\"").unwrap(), Kind::Shader);
        assert_eq!(folder(Path::new("g"), Kind::Shader), Path::new("g").join("shaderpacks"));
    }
}
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p launcher-core --lib profile_content`
Expected: erro de compilação (`list_files`, `Kind`... não existem).

- [ ] **Step 4: Implementar `mod.rs`**

No começo de `crates/launcher-core/src/profile_content/mod.rs`, antes dos testes:

```rust
//! O que o perfil põe por cima do modpack (`contentmanager.js`): mods, resource packs e shaders.
//!
//! - Mod desligado é renomeado para `<nome>.disabled`.
//! - Resource pack ligado fica na linha `resourcePacks` do `options.txt`.
//! - Um shader ativo por vez, gravado para OptiFine, Oculus e Iris.

pub mod error;

pub use error::{Code, ContentError, Source};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DISABLED: &str = ".disabled";
const OPTIONS_FILE: &str = "options.txt";
const PACKS_KEY: &str = "resourcePacks:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mod,
    ResourcePack,
    Shader,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Mod, Kind::ResourcePack, Kind::Shader];

    pub fn folder(self) -> &'static str {
        match self {
            Kind::Mod => "mods",
            Kind::ResourcePack => "resourcepacks",
            Kind::Shader => "shaderpacks",
        }
    }

    /// Extensão aceita (sem `.disabled`), em minúsculas.
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Mod => ".jar",
            Kind::ResourcePack | Kind::Shader => ".zip",
        }
    }

    fn matches(self, base: &str) -> bool {
        base.to_ascii_lowercase().ends_with(self.extension())
    }
}

struct ShaderConfig {
    file: &'static str,
    enabled_key: Option<&'static str>,
    off: &'static str,
}

const SHADER_CONFIGS: [ShaderConfig; 3] = [
    ShaderConfig { file: "optionsshaders.txt", enabled_key: None, off: "OFF" },
    ShaderConfig { file: "config/oculus.properties", enabled_key: Some("enableShaders"), off: "" },
    ShaderConfig { file: "config/iris.properties", enabled_key: Some("enableShaders"), off: "" },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFile {
    pub file_name: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub enabled: bool,
}

pub fn folder(game_dir: &Path, kind: Kind) -> PathBuf {
    game_dir.join(kind.folder())
}

/// Um nome de arquivo só, sem pasta: o que chega da janela não sai da pasta do tipo.
fn one_name(name: &str) -> Result<&str, ContentError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) || crate::download::safe_join(Path::new("x"), name).is_none() {
        return Err(ContentError::new(Code::Io(io::ErrorKind::NotFound), format!("Invalid file name: {name}")));
    }
    Ok(name)
}

fn read_lines(file: &Path) -> io::Result<Vec<String>> {
    let bytes = match fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    Ok(lines)
}

/// Como a 5.x: junta com `\n` e termina com `\n` (um `options.txt` com CRLF volta com LF).
fn write_lines(file: &Path, lines: &[String]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, lines.join("\n") + "\n")
}

fn get_prop<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    lines.iter().find_map(|l| l.strip_prefix(&prefix))
}

fn set_prop(lines: &mut Vec<String>, key: &str, value: &str) {
    let prefix = format!("{key}=");
    let line = format!("{prefix}{value}");
    match lines.iter().position(|l| l.starts_with(&prefix)) {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
}

fn read_packs(lines: &[String]) -> (Option<usize>, Vec<String>) {
    let Some(i) = lines.iter().position(|l| l.starts_with(PACKS_KEY)) else {
        return (None, vec!["vanilla".into()]);
    };
    let packs = match serde_json::from_str::<Value>(&lines[i][PACKS_KEY.len()..]) {
        Ok(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        _ => vec!["vanilla".into()],
    };
    (Some(i), packs)
}

/// Nomes dos resource packs ligados, na ordem de carregamento.
pub fn enabled_resource_packs(game_dir: &Path) -> io::Result<Vec<String>> {
    let (_, packs) = read_packs(&read_lines(&game_dir.join(OPTIONS_FILE))?);
    Ok(packs.into_iter().filter_map(|p| p.strip_prefix("file/").map(str::to_string)).collect())
}

fn set_enabled_resource_packs(game_dir: &Path, names: &[String]) -> io::Result<()> {
    let file = game_dir.join(OPTIONS_FILE);
    let mut lines = read_lines(&file)?;
    let (index, packs) = read_packs(&lines);
    let mut all: Vec<String> = packs.into_iter().filter(|p| !p.starts_with("file/")).collect();
    all.extend(names.iter().map(|n| format!("file/{n}")));
    let line = format!("{PACKS_KEY}{}", serde_json::to_string(&all).expect("lista de texto"));
    match index {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    write_lines(&file, &lines)
}

/// O shader ativo: o primeiro dos três arquivos com um `shaderPack` de verdade e sem `enableShaders=false`.
pub fn active_shader(game_dir: &Path) -> io::Result<Option<String>> {
    for cfg in &SHADER_CONFIGS {
        let lines = read_lines(&game_dir.join(cfg.file))?;
        let enabled = cfg.enabled_key.is_none_or(|k| get_prop(&lines, k) != Some("false"));
        if let Some(v) = get_prop(&lines, "shaderPack") {
            if !v.is_empty() && v != cfg.off && v != "(internal)" && enabled {
                return Ok(Some(v.to_string()));
            }
        }
    }
    Ok(None)
}

/// `None` desliga os shaders. Grava os três arquivos (e cria os que faltam), como a 5.x.
pub fn set_active_shader(game_dir: &Path, name: Option<&str>) -> io::Result<()> {
    for cfg in &SHADER_CONFIGS {
        let file = game_dir.join(cfg.file);
        let mut lines = read_lines(&file)?;
        set_prop(&mut lines, "shaderPack", name.unwrap_or(cfg.off));
        if let Some(k) = cfg.enabled_key {
            set_prop(&mut lines, k, if name.is_some() { "true" } else { "false" });
        }
        write_lines(&file, &lines)?;
    }
    Ok(())
}

pub fn list_files(game_dir: &Path, kind: Kind) -> io::Result<Vec<LocalFile>> {
    let dir = folder(game_dir, kind);
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect();
    // shortcut: perto do `localeCompare` (sem diferenciar maiúsculas); acentos e pontuação podem ordenar diferente.
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    let packs = if kind == Kind::ResourcePack { enabled_resource_packs(game_dir)? } else { Vec::new() };
    let shader = if kind == Kind::Shader { active_shader(game_dir)? } else { None };
    let mut files = Vec::new();
    for name in names {
        let base = match kind {
            Kind::Mod => name.strip_suffix(DISABLED).unwrap_or(&name),
            _ => &name,
        };
        let path = dir.join(&name);
        if !kind.matches(base) || !fs::metadata(&path)?.is_file() {
            continue;
        }
        let enabled = match kind {
            Kind::Mod => !name.ends_with(DISABLED),
            Kind::ResourcePack => packs.contains(&name),
            Kind::Shader => shader.as_deref() == Some(name.as_str()),
        };
        files.push(LocalFile { file_name: name, path, kind, enabled });
    }
    Ok(files)
}

/// Devolve o nome depois da mudança (mods são renomeados).
pub fn set_enabled(game_dir: &Path, kind: Kind, file_name: &str, enabled: bool) -> Result<String, ContentError> {
    let file_name = one_name(file_name)?;
    let io_err = |e: io::Error| ContentError::io(&e, &folder(game_dir, kind).join(file_name));
    match kind {
        Kind::Mod => {
            let is_enabled = !file_name.ends_with(DISABLED);
            if is_enabled == enabled {
                return Ok(file_name.to_string());
            }
            let next = if enabled { file_name[..file_name.len() - DISABLED.len()].to_string() } else { format!("{file_name}{DISABLED}") };
            let dir = folder(game_dir, kind);
            // O rename do Windows sobrescreve calado: recusa para não perder arquivo.
            if dir.join(&next).exists() {
                return Err(ContentError::new(Code::DestinationExists, format!("Destination exists: {next}")));
            }
            fs::rename(dir.join(file_name), dir.join(&next)).map_err(io_err)?;
            Ok(next)
        }
        Kind::ResourcePack => {
            let mut packs: Vec<String> = enabled_resource_packs(game_dir).map_err(io_err)?.into_iter().filter(|n| n != file_name).collect();
            if enabled {
                packs.push(file_name.to_string());
            }
            set_enabled_resource_packs(game_dir, &packs).map_err(io_err)?;
            Ok(file_name.to_string())
        }
        // Como a 5.x: desligar qualquer shader desliga o ativo.
        Kind::Shader => {
            set_active_shader(game_dir, enabled.then_some(file_name)).map_err(io_err)?;
            Ok(file_name.to_string())
        }
    }
}

/// O `removeContent` do electron.ts: pack e shader são desligados antes; o arquivo vai para a lixeira e, se ela
/// falhar, é apagado. `trash`: `instance::move_to_trash` (nos testes, um falso).
pub fn remove(game_dir: &Path, kind: Kind, file_name: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), ContentError> {
    let file_name = one_name(file_name)?;
    if kind != Kind::Mod {
        set_enabled(game_dir, kind, file_name, false)?;
    }
    let path = folder(game_dir, kind).join(file_name);
    if let Err(e) = trash(&path) {
        eprintln!("[conteudo] lixeira falhou para {}: {e}; apagando", path.display());
        let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        match gone {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(ContentError::io(&e, &path)),
        }
    }
    Ok(())
}
```

Em `crates/launcher-core/src/lib.rs`, depois de `pub mod prepare;`: `pub mod profile_content;`

- [ ] **Step 5: Rodar e ver passar**

Run: `cargo test -p launcher-core --lib profile_content`
Expected: 18 passed.

Run: `cargo clippy -p launcher-core --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/profile_content crates/launcher-core/src/lib.rs
git commit -m "feat(core): arquivos do perfil (mods, resource packs e shaders) sem rede" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 2: cliente da Modrinth (sem instalar)

Porta `modrinth.js:1-439` menos a instalação (Task 4). Entra:
- cliente com UA, prazo de 15 s e uma nova tentativa só no GET; `429` vira `RateLimited`;
- caches de 10 min;
- alvo do servidor, lista de bloqueio, nome de arquivo seguro;
- busca, categorias, projeto, versão compatível;
- identificação por sha1, atualizações e download conferido.

O servidor falso da Modrinth (`test/helpers/fakeModrinth.js`) é portado para Rust. Para isso o `testserver` passa a guardar método e query, e ganha `serve_fn`, que monta a resposta numa função.

**Files:**
- Modify: `crates/launcher-core/src/testserver.rs`
- Modify: `crates/launcher-core/src/download/hash.rs` (`Algo::Sha512`)
- Create: `crates/launcher-core/src/modrinth/mod.rs`
- Create: `crates/launcher-core/src/modrinth/fake.rs` (só em teste)
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod modrinth;`)

- [ ] **Step 1: `Algo::Sha512`, com o vetor conhecido**

Em `download/hash.rs`:
- `use sha2::{Digest, Sha256, Sha512};`
- variante `Sha512` em `Algo` e em `Hasher` (`Hasher::Sha512(Sha512::new())`, `h.update(bytes)`, `to_hex(&h.finalize())`), seguindo as outras três.
- no teste `known_vectors`, acrescentar:

```rust
        assert_eq!(
            hex_of(Algo::Sha512, b"abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
```

Run: `cargo test -p launcher-core --lib hash`
Expected: passa. Se o compilador apontar `match` de `Algo` em outros arquivos, eles recebem o braço novo do mesmo jeito.

- [ ] **Step 2: `testserver` com método, query e `serve_fn`**

Substituir `crates/launcher-core/src/testserver.rs` inteiro por:

```rust
//! Servidor HTTP de teste em 127.0.0.1: responde por caminho (ou por uma função) e guarda os pedidos.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// Sem a query.
    pub path: String,
    /// O que vem depois do `?`, sem decodificar.
    pub query: String,
    /// Nomes em minúsculas.
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Request {
    /// Valor decodificado de um parâmetro da query.
    pub fn param(&self, name: &str) -> Option<String> {
        url::form_urlencoded::parse(self.query.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned())
    }
}

pub struct Server {
    pub base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

/// Uma rota do servidor de teste, com cabeçalhos extras.
pub struct Route {
    path: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    ranges: bool,
    cut_first: Option<usize>,
}

impl Route {
    pub fn new(path: &str, status: u16, body: &str) -> Self {
        Route { path: path.into(), status, headers: Vec::new(), body: body.as_bytes().to_vec(), ranges: false, cut_first: None }
    }

    /// Rota com corpo binário (um zip, por exemplo).
    pub fn bytes(path: &str, status: u16, body: Vec<u8>) -> Self {
        Route { body, ..Route::new(path, status, "") }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Responde `Range: bytes=N-` com 206 (ou 416 se N passa do fim).
    pub fn ranges(mut self) -> Self {
        self.ranges = true;
        self
    }

    /// No primeiro pedido, manda só `n` bytes do corpo (com o Content-Length inteiro) e fecha a conexão.
    pub fn cut_first(mut self, n: usize) -> Self {
        self.cut_first = Some(n);
        self
    }
}

/// Resposta montada por `serve_fn`.
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Manda só estes bytes (com o Content-Length inteiro) e fecha: download cortado no meio.
    pub cut: Option<usize>,
}

impl Reply {
    pub fn json(status: u16, v: &serde_json::Value) -> Self {
        Reply { status, headers: Vec::new(), body: v.to_string().into_bytes(), cut: None }
    }

    pub fn bytes(status: u16, body: Vec<u8>) -> Self {
        Reply { status, headers: Vec::new(), body, cut: None }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn cut(mut self, n: usize) -> Self {
        self.cut = Some(n);
        self
    }
}

fn read_request(s: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(s);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) <= 2 {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0; len];
    let _ = reader.read_exact(&mut body);
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Some(Request { method, path, query, headers, body: String::from_utf8_lossy(&body).into() })
}

fn write_reply(s: &mut TcpStream, r: &Reply) {
    let mut head = format!("HTTP/1.1 {} X\r\nContent-Type: application/json\r\nConnection: close\r\n", r.status);
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if r.status == 304 {
        let _ = write!(s, "{head}\r\n");
        return;
    }
    let _ = write!(s, "{head}Content-Length: {}\r\n\r\n", r.body.len());
    let _ = s.write_all(&r.body[..r.cut.unwrap_or(r.body.len()).min(r.body.len())]);
}

/// `routes`: caminho sem query → (status, corpo JSON). Caminho sem rota responde 404 com corpo vazio.
pub fn serve(routes: &[(&str, u16, &str)]) -> Server {
    serve_routes(routes.iter().map(|(p, s, b)| Route::new(p, *s, b)).collect())
}

/// Como `serve`, com cabeçalhos por rota. Nenhuma resposta leva `Date`; 304 vai sem corpo.
pub fn serve_routes(routes: Vec<Route>) -> Server {
    let routes: HashMap<String, Route> = routes.into_iter().map(|r| (r.path.clone(), r)).collect();
    let hits = Mutex::new(HashMap::<String, usize>::new());
    serve_fn(move |req| {
        let first = {
            let mut hits = hits.lock().unwrap();
            let hit = hits.entry(req.path.clone()).or_insert(0);
            *hit += 1;
            *hit == 1
        };
        let Some(r) = routes.get(&req.path) else { return Reply::bytes(404, Vec::new()) };
        let mut reply = Reply { status: r.status, headers: r.headers.clone(), body: r.body.clone(), cut: r.cut_first.filter(|_| first) };
        let from = req
            .headers
            .get("range")
            .and_then(|v| v.strip_prefix("bytes="))
            .and_then(|v| v.strip_suffix('-'))
            .and_then(|v| v.parse::<usize>().ok());
        if let (true, 200, Some(from)) = (r.ranges, r.status, from) {
            if from < reply.body.len() {
                reply.headers.push(("Content-Range".into(), format!("bytes {from}-{}/{}", reply.body.len() - 1, reply.body.len())));
                reply.body = reply.body[from..].to_vec();
                reply.status = 206;
            } else {
                reply.body = Vec::new();
                reply.status = 416;
            }
        }
        reply
    })
}

/// Cada pedido vira a resposta que a função montar (servidores falsos com lógica, como os de `test/helpers` da 5.x).
pub fn serve_fn(f: impl Fn(&Request) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let Some(req) = read_request(&s) else { continue };
            log.lock().unwrap().push(req.clone());
            write_reply(&mut s, &f(&req));
        }
    });
    Server { base, requests }
}

/// Endereço onde ninguém escuta.
pub fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
```

Antes de substituir, conferir no arquivo atual o que `Route`, `serve`, `serve_routes` e `dead_base` fazem hoje (304 sem corpo, `ranges`, `cut_first`, sem `Date`). O arquivo novo mantém o mesmo comportamento. Se algum detalhe for diferente do descrito aqui, vale o arquivo atual.

Run: `cargo test -p launcher-core --lib`
Expected: todos os testes que já existiam passam.

- [ ] **Step 3: Portar o servidor falso da Modrinth**

Criar `crates/launcher-core/src/modrinth/fake.rs`, espelho de `test/helpers/fakeModrinth.js` com os mesmos projetos, arquivos e respostas:

```rust
//! A Modrinth falsa dos testes da 5.x (`test/helpers/fakeModrinth.js`), com os mesmos projetos e arquivos.

use crate::download::hash::{hex_of, Algo};
use crate::testserver::{serve_fn, Reply, Request, Server};
use serde_json::{json, Value};

pub struct Fake {
    pub server: Server,
}

impl Fake {
    pub fn api(&self) -> String {
        format!("{}/v2", self.server.base)
    }

    pub fn base(&self) -> &str {
        &self.server.base
    }

    pub fn requests(&self) -> Vec<Request> {
        self.server.requests()
    }

    /// Pedidos de download (`/files/...`) feitos até agora.
    pub fn file_requests(&self) -> usize {
        self.requests().iter().filter(|r| r.path.starts_with("/files/")).count()
    }
}

/// (nome anunciado, conteúdo)
pub const FILES: [(&str, &str); 10] = [
    ("sodium-1.0.jar", "sodium 1.0"),
    ("iris-1.0.jar", "iris 1.0"),
    ("iris-2.0.jar", "iris 2.0"),
    ("mapa-1.0.jar", "mapa 1.0"),
    ("pacote-1.0.zip", "pacote 1.0"),
    ("sombra-1.0.zip", "sombra 1.0"),
    ("corrompido-1.0.jar", "conteudo real"),
    ("../evil.jar", "conteudo hostil"),
    ("..", "conteudo invalido"),
    ("quebrado-1.0.jar", "quebrado 1.0"),
];

pub fn content(name: &str) -> Option<&'static str> {
    FILES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

pub fn sha1_of(name: &str) -> String {
    hex_of(Algo::Sha1, content(name).unwrap().as_bytes())
}

fn project(id: &str, slug: &str, title: &str, kind: &str, extra: Value) -> Value {
    let mut p = json!({
        "id": id, "slug": slug, "title": title, "project_type": kind,
        "description": format!("{title} de teste"),
        "body": format!("# {title}\n\nDescrição de **{title}**."),
        "icon_url": null, "gallery": [], "categories": []
    });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn projects() -> Vec<Value> {
    vec![
        project("AAAAAAAA", "sodium", "Sodium", "mod", json!({})),
        project("BBBBBBBB", "iris", "Iris", "mod", json!({
            "body": "Texto <script>window.__xss = 1</script><img src=\"x\" onerror=\"window.__xss = 2\"> [site](https://example.com) [local](file:///C:/x)",
            "gallery": [{ "url": "https://cdn.example.com/a.png", "title": "Tela", "ordering": 0 }]
        })),
        project("CCCCCCCC", "mapa", "Mapa", "mod", json!({ "categories": ["utility"] })),
        project("DDDDDDDD", "pacote", "Pacote", "resourcepack", json!({})),
        project("EEEEEEEE", "sombra", "Sombra", "shader", json!({})),
        project("FFFFFFFF", "corrompido", "Corrompido", "mod", json!({})),
        project("GGGGGGGG", "hostil", "Hostil", "mod", json!({})),
        project("HHHHHHHH", "extra", "Extra", "plugin", json!({})),
        project("IIIIIIII", "invalido", "Invalido", "mod", json!({})),
        project("JJJJJJJJ", "quebrado", "Quebrado", "mod", json!({})),
    ]
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn file_ref(base: &str, name: &str) -> Value {
    // O corrompido anuncia o hash de outro conteúdo.
    let body = if name == "corrompido-1.0.jar" { "outro conteudo" } else { content(name).unwrap() };
    json!({
        "url": format!("{base}/files/{}", urlencode(name)),
        "filename": name,
        "primary": true,
        "size": body.len(),
        "hashes": { "sha1": hex_of(Algo::Sha1, body.as_bytes()), "sha512": hex_of(Algo::Sha512, body.as_bytes()) }
    })
}

fn version(base: &str, id: &str, project: &str, number: &str, loaders: &[&str], file: &str, deps: &[&str]) -> Value {
    json!({
        "id": id, "project_id": project, "version_number": number, "version_type": "release",
        "loaders": loaders, "game_versions": ["1.20.1"],
        "dependencies": deps.iter().map(|d| json!({ "project_id": d, "dependency_type": "required" })).collect::<Vec<_>>(),
        "files": [file_ref(base, file)],
        "date_published": "2026-01-01T00:00:00Z"
    })
}

/// Versões por projeto, a mais nova primeiro.
pub fn versions(base: &str) -> Vec<(&'static str, Vec<Value>)> {
    vec![
        ("AAAAAAAA", vec![version(base, "va1", "AAAAAAAA", "1.0", &["forge"], "sodium-1.0.jar", &[])]),
        ("BBBBBBBB", vec![
            version(base, "vb2", "BBBBBBBB", "2.0", &["forge"], "iris-2.0.jar", &["AAAAAAAA"]),
            version(base, "vb1", "BBBBBBBB", "1.0", &["forge"], "iris-1.0.jar", &["AAAAAAAA"]),
        ]),
        ("CCCCCCCC", vec![version(base, "vc1", "CCCCCCCC", "1.0", &["forge"], "mapa-1.0.jar", &[])]),
        ("DDDDDDDD", vec![version(base, "vd1", "DDDDDDDD", "1.0", &["minecraft"], "pacote-1.0.zip", &[])]),
        ("EEEEEEEE", vec![version(base, "ve1", "EEEEEEEE", "1.0", &["iris"], "sombra-1.0.zip", &[])]),
        ("FFFFFFFF", vec![version(base, "vf1", "FFFFFFFF", "1.0", &["forge"], "corrompido-1.0.jar", &[])]),
        ("GGGGGGGG", vec![version(base, "vg1", "GGGGGGGG", "1.0", &["forge"], "../evil.jar", &[])]),
        ("IIIIIIII", vec![version(base, "vi1", "IIIIIIII", "1.0", &["forge"], "..", &["AAAAAAAA"])]),
        ("JJJJJJJJ", vec![version(base, "vj1", "JJJJJJJJ", "1.0", &["forge"], "quebrado-1.0.jar", &["AAAAAAAA"])]),
    ]
}

fn find_project(id_or_slug: &str) -> Option<Value> {
    projects().into_iter().find(|p| p["id"] == id_or_slug || p["slug"] == id_or_slug)
}

/// `decodeURIComponent` de um trecho do caminho.
fn decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

pub fn start() -> Fake {
    let server = serve_fn(move |req: &Request| {
        // A porta só existe depois do bind: os links de download saem do Host do pedido.
        let base = format!("http://{}", req.headers.get("host").cloned().unwrap_or_default());
        let p = req.path.as_str();
        if let Some(name) = p.strip_prefix("/files/") {
            let name = decode(name);
            if name == "sumiu.jar" || name == "quebrado-1.0.jar" {
                return Reply::json(404, &json!({}));
            }
            if name == "corte.jar" {
                return Reply::bytes(200, b"parte de um arquivo e mais um pouco que nunca chega".to_vec()).cut(19);
            }
            return match content(&name) {
                Some(c) => Reply::bytes(200, c.as_bytes().to_vec()),
                None => Reply::json(404, &json!({})),
            };
        }
        match p {
            "/v2/search" => {
                if req.param("query").as_deref() == Some("limite") {
                    return Reply::json(429, &json!({ "error": "ratelimited" })).header("retry-after", "0");
                }
                let facets: Value = serde_json::from_str(&req.param("facets").unwrap_or_default()).unwrap_or(Value::Null);
                let kind = facets[0][0].as_str().unwrap_or("").split(':').nth(1).unwrap_or("").to_string();
                let hits: Vec<Value> = projects()
                    .into_iter()
                    .filter(|pr| pr["project_type"] == kind.as_str())
                    .map(|pr| json!({
                        "project_id": pr["id"], "slug": pr["slug"], "title": pr["title"], "description": pr["description"],
                        "author": "autor", "downloads": 1000, "icon_url": pr["icon_url"], "categories": pr["categories"]
                    }))
                    .collect();
                let offset: u64 = req.param("offset").and_then(|o| o.parse().ok()).unwrap_or(0);
                Reply::json(200, &json!({ "hits": hits, "offset": offset, "limit": 20, "total_hits": hits.len() }))
            }
            "/v2/tag/category" => Reply::json(200, &json!([
                { "name": "utility", "project_type": "mod", "header": "categories", "icon": "" },
                { "name": "optimization", "project_type": "mod", "header": "categories", "icon": "" },
                { "name": "decoration", "project_type": "resourcepack", "header": "categories", "icon": "" },
                { "name": "64x", "project_type": "resourcepack", "header": "resolutions", "icon": "" }
            ])),
            "/v2/projects" => {
                let ids: Vec<String> = serde_json::from_str(&req.param("ids").unwrap_or_default()).unwrap_or_default();
                Reply::json(200, &Value::Array(ids.iter().filter_map(|i| find_project(i)).collect()))
            }
            "/v2/version_files" | "/v2/version_files/update" => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let hashes: Vec<&str> = body["hashes"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                let mut out = serde_json::Map::new();
                for (_, list) in versions(&base) {
                    for v in &list {
                        for f in v["files"].as_array().unwrap() {
                            let sha1 = f["hashes"]["sha1"].as_str().unwrap();
                            if hashes.contains(&sha1) {
                                out.insert(sha1.into(), if p.ends_with("/update") { list[0].clone() } else { v.clone() });
                            }
                        }
                    }
                }
                Reply::json(200, &Value::Object(out))
            }
            _ => {
                if let Some(rest) = p.strip_prefix("/v2/project/") {
                    if let Some(id) = rest.strip_suffix("/version") {
                        let list = find_project(&decode(id))
                            .and_then(|pr| versions(&base).into_iter().find(|(k, _)| pr["id"] == *k).map(|(_, l)| l))
                            .unwrap_or_default();
                        return Reply::json(200, &Value::Array(list));
                    }
                    if !rest.contains('/') {
                        return match find_project(&decode(rest)) {
                            Some(pr) => Reply::json(200, &pr),
                            None => Reply::json(404, &json!({})),
                        };
                    }
                }
                Reply::json(404, &json!({}))
            }
        }
    });
    Fake { server }
}
```

- [ ] **Step 4: Escrever os testes do cliente**

No fim de `crates/launcher-core/src/modrinth/mod.rs` (portados de `test/modrinth.test.js`; os de instalação ficam na Task 4):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use crate::download::hash::hex_of;
    use crate::profile_content::Kind;
    use serde_json::json;
    use std::fs;

    pub(crate) fn target() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    pub(crate) fn vanilla() -> Target {
        Target { game_version: "1.20.1".into(), loader: None }
    }

    pub(crate) fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn search<'a>(query: &'a str, kind: Kind, categories: &'a [String], sort: &'a str) -> Search<'a> {
        Search { query, kind, categories, sort, offset: 0 }
    }

    fn facets(fake: &fake::Fake) -> Value {
        serde_json::from_str(&fake.requests().last().unwrap().param("facets").unwrap()).unwrap()
    }

    #[tokio::test]
    async fn mod_search_sends_version_loader_and_client_side_and_filters_blocked_and_pack() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let cats = vec!["utility".to_string()];
        let res = m.search(&search("", Kind::Mod, &cats, "relevance"), &target(), &set(&["sodium"]), &set(&["CCCCCCCC"])).await.unwrap();
        let titles: Vec<&str> = res.hits.iter().map(|h| h["title"].as_str().unwrap()).collect();
        assert!(!titles.contains(&"Sodium") && !titles.contains(&"Mapa") && titles.contains(&"Iris"));
        assert_eq!(facets(&fake), json!([["project_type:mod"], ["versions:1.20.1"], ["categories:forge"], ["client_side:required", "client_side:optional"], ["categories:utility"]]));
        let last = fake.requests().last().unwrap().clone();
        assert_eq!(last.param("index").as_deref(), Some("downloads"));
        assert_eq!(last.headers["user-agent"], "OblyviumRP/OblyviumLauncher/test");
    }

    #[tokio::test]
    async fn shader_and_resource_pack_searches_use_their_loaders() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        m.search(&search("", Kind::Shader, &[], "newest"), &target(), &set(&[]), &set(&[])).await.unwrap();
        assert_eq!(facets(&fake), json!([["project_type:shader"], ["versions:1.20.1"], ["categories:iris", "categories:optifine"]]));
        assert_eq!(fake.requests().last().unwrap().param("index").as_deref(), Some("newest"));
        m.search(&search("", Kind::ResourcePack, &[], "relevance"), &target(), &set(&[]), &set(&[])).await.unwrap();
        assert_eq!(facets(&fake), json!([["project_type:resourcepack"], ["versions:1.20.1"]]));
    }

    #[tokio::test]
    async fn vanilla_never_asks_for_mods() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let res = m.search(&search("", Kind::Mod, &[], "relevance"), &vanilla(), &set(&[]), &set(&[])).await.unwrap();
        assert!(res.hits.is_empty());
        assert_eq!((res.total, res.offset), (0, 0));
        assert!(m.compatible_version("AAAAAAAA", "mod", &vanilla()).await.unwrap().is_none());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn categories_only_take_the_categories_header_of_the_type() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        assert_eq!(m.categories("mod").await.unwrap(), ["optimization", "utility"]);
        assert_eq!(m.categories("resourcepack").await.unwrap(), ["decoration"]);
        assert_eq!(fake.requests().len(), 1, "categorias numa chamada só por sessão");
    }

    #[tokio::test]
    async fn rate_limit_becomes_rate_limited_after_one_retry() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let err = m.search(&search("limite", Kind::Mod, &[], "relevance"), &target(), &set(&[]), &set(&[])).await.unwrap_err();
        assert_eq!(err.code, Code::RateLimited);
        assert_eq!(fake.requests().len(), 2);
    }

    #[test]
    fn server_target_and_blocklist() {
        let d = Distribution::parse(json!({ "servers": [{
            "id": "rp", "minecraftVersion": "1.20.1",
            "modrinth": { "blocked": ["Sodium", "AANobbMI"] },
            "curseforge": { "blocked": [123, "Cf-Slug"] },
            "modules": [{ "id": "net.minecraftforge:forge:1", "type": "ForgeHosted" }]
        }, { "id": "vanilla", "minecraftVersion": "26.3", "modules": [] }] }))
        .unwrap();
        let rp = d.server("rp").unwrap();
        assert_eq!(server_target(rp), target());
        assert_eq!(server_target(d.server("vanilla").unwrap()).loader, None);
        let list = blocklist(rp);
        assert_eq!(list, set(&["sodium", "aanobbmi", "cf:123", "cf-slug"]));
        assert!(is_blocked(&list, Some("AAAAAAAA"), Some("sodium")));
        assert!(is_blocked(&list, Some("AANOBBMI"), None));
        assert!(!is_blocked(&list, Some("BBBBBBBB"), Some("iris")));
    }

    #[test]
    fn safe_file_name_vectors() {
        for ok in ["sodium-1.0.jar", "controller.jar", "nullable.jar", "A.JAR"] {
            assert_eq!(safe_file_name(Some(ok), Kind::Mod).unwrap(), ok);
        }
        assert_eq!(safe_file_name(Some("pacote-1.0.zip"), Kind::ResourcePack).unwrap(), "pacote-1.0.zip");
        for bad in ["..", ".", "", "a/../b.jar", "x.jar:ads", "a\\b.jar", "a/b.jar", "sodium-1.0.zip", ".jar", "a\u{1}.jar",
            "con.jar", "CON.zip", "prn.jar", "aux.zip", "nul.jar", "com1.jar", "COM9.zip", "lpt1.jar", "lpt9.zip", "nul"]
        {
            assert_eq!(safe_file_name(Some(bad), Kind::Mod).unwrap_err().code, Code::BadFilename, "{bad}");
        }
        assert_eq!(safe_file_name(None, Kind::Mod).unwrap_err().code, Code::BadFilename);
    }

    #[tokio::test]
    async fn identify_files_maps_every_copy_with_the_same_hash() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (dir.path().join("a.jar"), dir.path().join("b.jar"), dir.path().join("c.jar"));
        fs::write(&a, "sodium 1.0").unwrap();
        fs::write(&b, "sodium 1.0").unwrap();
        fs::write(&c, "feito em casa").unwrap();
        let ids = m.identify_files(&[a.clone(), b.clone(), c.clone()]).await.unwrap();
        assert_eq!(ids[&a].project_id, "AAAAAAAA");
        assert_eq!(ids[&b].project_id, "AAAAAAAA");
        assert!(!ids.contains_key(&c));
        let body: Value = serde_json::from_str(&fake.requests()[0].body).unwrap();
        assert_eq!(body["algorithm"], "sha1");
        assert_eq!(body["hashes"].as_array().unwrap().len(), 2);
        m.identify_files(&[a]).await.unwrap();
        assert_eq!(fake.requests().len(), 1, "o hash conhecido fica 10 minutos no cache");
    }

    #[tokio::test]
    async fn check_updates_covers_every_duplicate_and_skips_mods_on_vanilla() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.jar.disabled"), dir.path().join("b.jar.disabled"));
        fs::write(&a, "iris 1.0").unwrap();
        fs::write(&b, "iris 1.0").unwrap();
        let files = [(a.clone(), Kind::Mod), (b.clone(), Kind::Mod)];
        let up = m.check_updates(&files, &target()).await.unwrap();
        assert_eq!(up[&a].version_number, "2.0");
        assert_eq!(up[&b].version_number, "2.0");
        let body: Value = serde_json::from_str(&fake.requests()[0].body).unwrap();
        assert_eq!(body["loaders"], json!(["forge"]));
        assert_eq!(body["game_versions"], json!(["1.20.1"]));
        assert!(m.check_updates(&files, &vanilla()).await.unwrap().is_empty());
        assert_eq!(fake.requests().len(), 1);
    }

    #[tokio::test]
    async fn checked_download_writes_only_a_matching_file() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("mods").join("alvo.jar");
        let good = hex_of(Algo::Sha512, b"sodium 1.0");
        m.download_checked(&format!("{}/files/sodium-1.0.jar", fake.base()), &dest, Algo::Sha512, &good.to_uppercase(), "alvo.jar").await.unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "sodium 1.0");
        for (name, code) in [("sodium-1.0.jar", Code::HashMismatch), ("sumiu.jar", Code::Unavailable), ("corte.jar", Code::Unavailable)] {
            fs::write(&dest, "original").unwrap();
            let err = m.download_checked(&format!("{}/files/{name}", fake.base()), &dest, Algo::Sha512, "x", "alvo.jar").await.unwrap_err();
            assert_eq!(err.code, code, "{name}");
            assert_eq!(fs::read_to_string(&dest).unwrap(), "original", "{name}");
            assert!(!crate::download::engine::part_path(&dest).exists(), "{name}");
        }
    }

    #[tokio::test]
    async fn project_projects_and_compatible_version() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let iris = m.project("iris").await.unwrap();
        assert_eq!((iris.id.as_str(), iris.project_type.as_str()), ("BBBBBBBB", "mod"));
        assert_eq!(iris.rest["gallery"][0]["title"], "Tela");
        let v = m.compatible_version("BBBBBBBB", "mod", &target()).await.unwrap().unwrap();
        assert_eq!(v.version_number, "2.0");
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("loaders").as_deref(), Some("[\"forge\"]"));
        assert_eq!(q.param("game_versions").as_deref(), Some("[\"1.20.1\"]"));
        assert_eq!(m.project("nao-existe").await.unwrap_err().code, Code::Unavailable);
        let got = m.projects(&["CCCCCCCC".into(), "AAAAAAAA".into(), "CCCCCCCC".into()]).await.unwrap();
        assert_eq!(got.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(), ["mapa", "sodium", "mapa"]);
    }
}
```

- [ ] **Step 5: Rodar e ver falhar**

Run: `cargo test -p launcher-core --lib modrinth`
Expected: erro de compilação (`Modrinth`, `Search`... não existem).

- [ ] **Step 6: Implementar `modrinth/mod.rs`**

No começo de `crates/launcher-core/src/modrinth/mod.rs`, antes dos testes:

```rust
//! Modrinth (`modrinth.js`): busca, página do projeto, identificação e atualização dos arquivos do perfil.
//!
//! A staff bloqueia projetos por servidor na distribuição: `"modrinth": { "blocked": ["xaeros-minimap", "AANobbMI"] }`
//! (slug ou id do projeto).

#[cfg(test)]
pub(crate) mod fake;

use crate::distro::Server;
use crate::download::hash::{same, Algo, Hasher};
use crate::profile_content::{Code, ContentError, Kind, Source};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub const API: &str = "https://api.modrinth.com/v2";
pub const PAGE_SIZE: u64 = 20;
const LOOKUP_TTL: Duration = Duration::from_secs(10 * 60);
/// Os status que o got 11 tenta de novo.
const RETRY_STATUS: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];

/// Versão do Minecraft e loader de um servidor (`None` no vanilla).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub game_version: String,
    pub loader: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub project_type: String,
    /// O resto do JSON (corpo, galeria, contadores...), lido pela casca.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Dependency {
    pub project_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct VersionFile {
    pub url: String,
    /// `None` quando a Modrinth manda outra coisa que não texto (vira `BadFilename`).
    #[serde(default, deserialize_with = "string_or_none")]
    pub filename: Option<String>,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
    /// Tamanho em bytes (vai no `.oblyvium` dos arquivos linkados).
    #[serde(default)]
    pub size: Option<u64>,
}

fn string_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?.as_str().map(str::to_string))
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub version_number: String,
    #[serde(default)]
    pub version_type: String,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    pub files: Vec<VersionFile>,
    #[serde(default)]
    pub date_published: Option<String>,
}

impl Version {
    /// O arquivo principal, ou o primeiro.
    pub fn primary_file(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

pub struct Search<'a> {
    pub query: &'a str,
    pub kind: Kind,
    pub categories: &'a [String],
    pub sort: &'a str,
    pub offset: u64,
}

pub struct SearchPage {
    /// Os acertos como a Modrinth mandou (a casca monta o `SearchHit`).
    pub hits: Vec<Value>,
    pub total: u64,
    pub offset: u64,
}

/// `"mod"`, `"resourcepack"` ou `"shader"`.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Mod => "mod",
        Kind::ResourcePack => "resourcepack",
        Kind::Shader => "shader",
    }
}

pub fn server_target(server: &Server) -> Target {
    let loader = server.modules.iter().find_map(|m| match m.kind.as_str() {
        "ForgeHosted" | "Forge" => Some("forge"),
        "Fabric" => Some("fabric"),
        _ => None,
    });
    Target { game_version: server.mc_version().to_string(), loader: loader.map(str::to_string) }
}

/// Slugs e ids proibidos pela staff, em minúsculas, num conjunto só (Modrinth e CurseForge, como a 5.x).
/// No CurseForge, um id só de dígitos vira `cf:<id>`.
pub fn blocklist(server: &Server) -> HashSet<String> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut set = HashSet::new();
    for b in server.raw["modrinth"]["blocked"].as_array().into_iter().flatten() {
        set.insert(text(b).to_lowercase());
    }
    for b in server.raw["curseforge"]["blocked"].as_array().into_iter().flatten() {
        let s = text(b);
        set.insert(if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) { format!("cf:{s}") } else { s.to_lowercase() });
    }
    set
}

pub fn is_blocked(list: &HashSet<String>, id: Option<&str>, slug: Option<&str>) -> bool {
    [id, slug].into_iter().flatten().any(|v| list.contains(&v.to_lowercase()))
}

/// Loaders que um tipo de conteúdo aceita no servidor.
pub fn loaders_for(kind: &str, target: &Target) -> Vec<String> {
    match kind {
        "mod" => vec![target.loader.clone().unwrap_or_default()],
        "shader" => vec!["iris".into(), "optifine".into()],
        _ => vec!["minecraft".into()],
    }
}

/// O nome que a Modrinth (ou o CurseForge) anuncia, conferido antes de virar caminho: sem separador, sem `.`/`..`,
/// sem caractere proibido no Windows nem nome de dispositivo, e com a extensão do tipo.
pub fn safe_file_name(name: Option<&str>, kind: Kind) -> Result<&str, ContentError> {
    let bad = |n: &str| ContentError::new(Code::BadFilename, format!("Invalid file name: {n:?}"));
    let Some(name) = name else { return Err(bad("null")) };
    if name.is_empty() || name == "." || name == ".." || name.chars().any(|c| "<>:\"/\\|?*".contains(c) || (c as u32) < 0x20) {
        return Err(bad(name));
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or("");
    let device = ["con", "prn", "aux", "nul"].contains(&stem)
        || ((stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    // `path.extname`: do último ponto em diante, e nada se o único ponto é o primeiro caractere.
    let ext = match lower.rfind('.') {
        Some(i) if i > 0 => &lower[i..],
        _ => "",
    };
    if device || ext != kind.extension() {
        return Err(bad(name));
    }
    Ok(name)
}

/// `encodeURIComponent`.
pub(crate) fn encode_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Default)]
struct Caches {
    /// caminho + tamanho + data → sha1 (a 5.x não expira).
    sha1: HashMap<(PathBuf, u64, Option<SystemTime>), String>,
    versions: HashMap<String, (Instant, Option<Version>)>,
    projects: HashMap<String, (Instant, Project)>,
    categories: Option<Vec<Value>>,
}

pub struct Modrinth {
    api: String,
    http: reqwest::Client,
    files: reqwest::Client,
    cache: Mutex<Caches>,
}

fn unavailable(detail: impl Into<String>) -> ContentError {
    ContentError::new(Code::Unavailable, detail)
}

/// GET/POST com o comportamento do got 11 da 5.x: uma nova tentativa só no GET (o got não repete POST), esperando o
/// `Retry-After` (ou 1 s); `429` no fim vira `RateLimited`; o resto vira `Unavailable`. Usado também pelo CurseForge.
pub(crate) async fn request_json(build: impl Fn() -> reqwest::RequestBuilder, retry: bool, source: Source) -> Result<Value, ContentError> {
    let fail = |code: Code, detail: String| ContentError::new(code, detail).with_source(source);
    let mut tries = if retry { 2 } else { 1 };
    loop {
        tries -= 1;
        match build().send().await {
            Ok(r) if r.status().is_success() => return r.json::<Value>().await.map_err(|e| fail(Code::Unavailable, e.to_string())),
            Ok(r) => {
                let status = r.status().as_u16();
                if tries > 0 && RETRY_STATUS.contains(&status) {
                    let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok()).unwrap_or(1);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    continue;
                }
                if status == 429 {
                    return Err(fail(Code::RateLimited, "rate limit reached".into()));
                }
                return Err(fail(Code::Unavailable, format!("HTTP {status} from {}", r.url())));
            }
            Err(e) if tries > 0 && (e.is_timeout() || e.is_connect() || e.is_request()) => tokio::time::sleep(Duration::from_secs(1)).await,
            Err(e) => return Err(fail(Code::Unavailable, e.to_string())),
        }
    }
}

impl Modrinth {
    pub fn new(version: &str) -> Result<Self, String> {
        Self::with_api(version, API)
    }

    /// `api` muda só nos testes (a 5.x usa `OBLYVIUM_MODRINTH_API`).
    pub fn with_api(version: &str, api: &str) -> Result<Self, String> {
        let ua = format!("OblyviumRP/OblyviumLauncher/{version}");
        let http = reqwest::Client::builder().user_agent(&ua).timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
        // Sem prazo total, como o `got.stream` da 5.x: prazo para conectar e para o socket parado.
        let files = reqwest::Client::builder()
            .user_agent(&ua)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Modrinth { api: api.trim_end_matches('/').to_string(), http, files, cache: Mutex::new(Caches::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn call(&self, build: impl Fn() -> reqwest::RequestBuilder, retry: bool) -> Result<Value, ContentError> {
        request_json(build, retry, Source::Modrinth).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T, ContentError> {
        let url = format!("{}/{path}", self.api);
        let v = self.call(|| self.http.get(&url).query(query), true).await?;
        serde_json::from_value(v).map_err(|e| unavailable(format!("{path}: {e}")))
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        self.call(|| self.http.post(&url).json(body), false).await
    }

    /// sha1 do arquivo, guardado por caminho + tamanho + data.
    // shortcut: lê o arquivo dentro do async (arquivos de mod são pequenos); mover para spawn_blocking se pesar.
    pub(crate) fn sha1(&self, file: &Path) -> Result<String, ContentError> {
        let meta = std::fs::metadata(file).map_err(|e| ContentError::io(&e, file))?;
        let key = (file.to_path_buf(), meta.len(), meta.modified().ok());
        if let Some(h) = self.lock().sha1.get(&key) {
            return Ok(h.clone());
        }
        let h = crate::download::hash::hash_file(file, Algo::Sha1).map_err(|e| ContentError::io(&e, file))?;
        self.lock().sha1.insert(key, h.clone());
        Ok(h)
    }

    /// Hash → caminhos, na ordem em que apareceram.
    fn group_by_hash<'a>(&self, files: impl Iterator<Item = &'a Path>) -> Result<Vec<(String, Vec<PathBuf>)>, ContentError> {
        let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
        for f in files {
            let h = self.sha1(f)?;
            match groups.iter_mut().find(|(k, _)| *k == h) {
                Some((_, v)) => v.push(f.to_path_buf()),
                None => groups.push((h, vec![f.to_path_buf()])),
            }
        }
        Ok(groups)
    }

    /// Caminho → versão da Modrinth, só dos reconhecidos; cópias com o mesmo conteúdo entram todas.
    pub async fn identify_files(&self, files: &[PathBuf]) -> Result<HashMap<PathBuf, Version>, ContentError> {
        let groups = self.group_by_hash(files.iter().map(PathBuf::as_path))?;
        let now = Instant::now();
        let missing: Vec<String> = {
            let c = self.lock();
            groups.iter().map(|(h, _)| h.clone()).filter(|h| c.versions.get(h).is_none_or(|(until, _)| *until <= now)).collect()
        };
        if !missing.is_empty() {
            let found = self.post("version_files", &json!({ "hashes": missing, "algorithm": "sha1" })).await?;
            let mut c = self.lock();
            for h in &missing {
                let v = found.get(h).and_then(|v| serde_json::from_value(v.clone()).ok());
                c.versions.insert(h.clone(), (now + LOOKUP_TTL, v));
            }
        }
        let c = self.lock();
        let mut out = HashMap::new();
        for (h, paths) in groups {
            if let Some((_, Some(v))) = c.versions.get(&h) {
                for p in paths {
                    out.insert(p, v.clone());
                }
            }
        }
        Ok(out)
    }

    /// Os projetos pedidos, na ordem pedida (repetidos voltam repetidos), 10 minutos no cache.
    pub async fn projects(&self, ids: &[String]) -> Result<Vec<Project>, ContentError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let now = Instant::now();
        let missing: Vec<String> = {
            let c = self.lock();
            let mut seen = HashSet::new();
            ids.iter().filter(|i| seen.insert(i.as_str())).filter(|i| c.projects.get(*i).is_none_or(|(until, _)| *until <= now)).cloned().collect()
        };
        if !missing.is_empty() {
            let list: Vec<Project> = self.get("projects", &[("ids", serde_json::to_string(&missing).expect("lista"))]).await?;
            let mut c = self.lock();
            for p in list {
                c.projects.insert(p.id.clone(), (now + LOOKUP_TTL, p));
            }
        }
        let c = self.lock();
        Ok(ids.iter().filter_map(|i| c.projects.get(i).map(|(_, p)| p.clone())).collect())
    }

    pub async fn project(&self, id_or_slug: &str) -> Result<Project, ContentError> {
        self.get(&format!("project/{}", encode_component(id_or_slug)), &[]).await
    }

    /// Nomes das categorias do tipo (cabeçalho `categories`), em ordem. Uma chamada por sessão; falha não fica guardada.
    pub async fn categories(&self, kind: &str) -> Result<Vec<String>, ContentError> {
        let cached = self.lock().categories.clone();
        let all = match cached {
            Some(a) => a,
            None => {
                let a: Vec<Value> = self.get("tag/category", &[]).await?;
                self.lock().categories = Some(a.clone());
                a
            }
        };
        let mut names: Vec<String> = all
            .iter()
            .filter(|c| c["project_type"] == kind && c["header"] == "categories")
            .filter_map(|c| c["name"].as_str().map(str::to_string))
            .collect();
        names.sort();
        Ok(names)
    }

    /// Busca conteúdo compatível com o servidor. Mods nunca são buscados no vanilla. Proibidos e os do modpack saem
    /// depois da página (a página pode vir menor), e `total` é o da Modrinth, como na 5.x.
    pub async fn search(&self, o: &Search<'_>, target: &Target, blocked: &HashSet<String>, pack: &HashSet<String>) -> Result<SearchPage, ContentError> {
        if o.kind == Kind::Mod && target.loader.is_none() {
            return Ok(SearchPage { hits: Vec::new(), total: 0, offset: o.offset });
        }
        let kind = kind_name(o.kind);
        let mut facets = vec![vec![format!("project_type:{kind}")], vec![format!("versions:{}", target.game_version)]];
        if o.kind != Kind::ResourcePack {
            facets.push(loaders_for(kind, target).into_iter().map(|l| format!("categories:{l}")).collect());
        }
        if o.kind == Kind::Mod {
            facets.push(vec!["client_side:required".into(), "client_side:optional".into()]);
        }
        for c in o.categories {
            facets.push(vec![format!("categories:{c}")]);
        }
        let index = if o.sort == "relevance" && o.query.is_empty() { "downloads" } else { o.sort };
        let res: Value = self
            .get(
                "search",
                &[
                    ("query", o.query.to_string()),
                    ("facets", serde_json::to_string(&facets).expect("facets")),
                    ("index", index.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                    ("offset", o.offset.to_string()),
                ],
            )
            .await?;
        let hits = res["hits"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|h| {
                let id = h["project_id"].as_str().or(h["id"].as_str());
                !is_blocked(blocked, id, h["slug"].as_str()) && !id.is_some_and(|i| pack.contains(i))
            })
            .collect();
        Ok(SearchPage { hits, total: res["total_hits"].as_u64().unwrap_or(0), offset: res["offset"].as_u64().unwrap_or(o.offset) })
    }

    /// A primeira `release` compatível, senão a primeira da lista. Mod no vanilla não tem.
    pub async fn compatible_version(&self, project_id: &str, kind: &str, target: &Target) -> Result<Option<Version>, ContentError> {
        if kind == "mod" && target.loader.is_none() {
            return Ok(None);
        }
        let versions: Vec<Version> = self
            .get(
                &format!("project/{}/version", encode_component(project_id)),
                &[
                    ("loaders", serde_json::to_string(&loaders_for(kind, target)).expect("loaders")),
                    ("game_versions", serde_json::to_string(&[&target.game_version]).expect("versões")),
                ],
            )
            .await?;
        Ok(versions.iter().find(|v| v.version_type == "release").or(versions.first()).cloned())
    }

    /// Caminho → versão mais nova, só dos que têm uma. Um POST por tipo; mods ficam de fora no vanilla.
    pub async fn check_updates(&self, files: &[(PathBuf, Kind)], target: &Target) -> Result<HashMap<PathBuf, Version>, ContentError> {
        let mut out = HashMap::new();
        for kind in Kind::ALL {
            if kind == Kind::Mod && target.loader.is_none() {
                continue;
            }
            let groups = self.group_by_hash(files.iter().filter(|(_, k)| *k == kind).map(|(p, _)| p.as_path()))?;
            if groups.is_empty() {
                continue;
            }
            let latest = self
                .post(
                    "version_files/update",
                    &json!({
                        "hashes": groups.iter().map(|(h, _)| h).collect::<Vec<_>>(),
                        "algorithm": "sha1",
                        "loaders": loaders_for(kind_name(kind), target),
                        "game_versions": [target.game_version]
                    }),
                )
                .await?;
            for (h, v) in latest.as_object().into_iter().flatten() {
                let Ok(v) = serde_json::from_value::<Version>(v.clone()) else { continue };
                if v.files.iter().any(|f| f.hashes.get("sha1") == Some(h)) {
                    continue;
                }
                for (_, paths) in groups.iter().filter(|(k, _)| k == h) {
                    for p in paths {
                        out.insert(p.clone(), v.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Baixa para `<dest>.part` conferindo o hash enquanto chega e só então troca pelo final (sobrescrevendo).
    /// Qualquer falha apaga o `.part`; hash diferente vira `HashMismatch`.
    pub async fn download_checked(&self, url: &str, dest: &Path, algo: Algo, expected: &str, label: &str) -> Result<(), ContentError> {
        let tmp = crate::download::engine::part_path(dest);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(|e| ContentError::io(&e, dir))?;
        }
        let hex = match self.stream_to(url, &tmp, algo).await {
            Ok(h) => h,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        if !same(&hex, expected) {
            let _ = std::fs::remove_file(&tmp);
            return Err(ContentError::new(Code::HashMismatch, format!("Hash mismatch for {label}")));
        }
        std::fs::rename(&tmp, dest).map_err(|e| ContentError::io(&e, dest))
    }

    async fn stream_to(&self, url: &str, tmp: &Path, algo: Algo) -> Result<String, ContentError> {
        let mut res = self.files.get(url).send().await.map_err(|e| unavailable(e.to_string()))?;
        if !res.status().is_success() {
            return Err(unavailable(format!("HTTP {} for {url}", res.status().as_u16())));
        }
        let mut file = std::fs::File::create(tmp).map_err(|e| ContentError::io(&e, tmp))?;
        let mut h = Hasher::new(algo);
        while let Some(chunk) = res.chunk().await.map_err(|e| unavailable(e.to_string()))? {
            h.update(&chunk);
            file.write_all(&chunk).map_err(|e| ContentError::io(&e, tmp))?;
        }
        file.flush().map_err(|e| ContentError::io(&e, tmp))?;
        Ok(h.hex())
    }
}
```

Em `crates/launcher-core/src/lib.rs`, em ordem alfabética entre os `pub mod`: `pub mod modrinth;`

- [ ] **Step 7: Rodar e ver passar**

Run: `cargo test -p launcher-core --lib modrinth`
Expected: 11 passed. O de `rate_limit` não espera: o falso manda `retry-after: 0`.

Run: `cargo clippy -p launcher-core --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 8: Commit**

```bash
git add crates/launcher-core/src/testserver.rs crates/launcher-core/src/download/hash.rs crates/launcher-core/src/modrinth crates/launcher-core/src/lib.rs
git commit -m "feat(core): cliente da Modrinth (busca, identificação, atualizações e download conferido)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 3: cliente do CurseForge (sem instalar)

Porta `curseforge.js:1-330` menos a instalação (Task 4). O launcher não fala com o CurseForge direto: passa pelo site (`https://api.oblyvium.com.br/api/launcher/curseforge`), que guarda a chave. Nenhuma chave nova no launcher.

Entra:
- impressão digital (murmur2 sem espaços, igual ao CurseForge);
- ids `cf:<número>`;
- busca, categorias, projeto, descrição, arquivo compatível;
- identificação pela impressão;
- conferência do link de download (só `https` em `*.forgecdn.net`) e do hash anunciado.

Os vetores da impressão saíram da função da 5.x rodada no Node, no dia em que este plano foi escrito.

**Files:**
- Create: `crates/launcher-core/src/curseforge/mod.rs`
- Create: `crates/launcher-core/src/curseforge/fake.rs` (só em teste)
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod curseforge;`)

- [ ] **Step 1: Portar o servidor falso do CurseForge**

Criar `crates/launcher-core/src/curseforge/fake.rs`, espelho de `test/helpers/fakeCurseForge.js`:

```rust
//! O CurseForge falso dos testes da 5.x (`test/helpers/fakeCurseForge.js`): os mesmos mods, arquivos e respostas.

use super::fingerprint;
use crate::download::hash::{hex_of, Algo};
use crate::testserver::{serve_fn, Reply, Request, Server};
use serde_json::{json, Value};

pub struct Fake {
    pub server: Server,
}

impl Fake {
    pub fn api(&self) -> String {
        format!("{}/api", self.server.base)
    }

    pub fn base(&self) -> &str {
        &self.server.base
    }

    pub fn requests(&self) -> Vec<Request> {
        self.server.requests()
    }
}

struct File {
    id: u64,
    mod_id: u64,
    name: &'static str,
    content: &'static str,
    extra: Value,
    no_download: bool,
}

fn files() -> Vec<File> {
    let f = |id, mod_id, name, content, extra: Value| File { id, mod_id, name, content, extra, no_download: false };
    vec![
        f(1000, 100, "mapa-cf-1.0.jar", "mapa cf 1.0", json!({ "dependencies": [{ "modId": 101, "relationType": 3 }, { "modId": 104, "relationType": 2 }] })),
        f(1010, 101, "lib-cf-1.0.jar", "lib cf 1.0", json!({})),
        f(1011, 101, "lib-cf-0.9.jar", "lib cf 0.9", json!({ "fileDate": "2026-12-01T00:00:00Z", "releaseType": 2 })),
        File { no_download: true, ..f(1020, 102, "fechado-1.0.jar", "fechado 1.0", json!({})) },
        f(1030, 103, "sodium-cf-1.0.jar", "sodium cf 1.0", json!({})),
        f(1040, 104, "pacote-cf-1.0.zip", "pacote cf 1.0", json!({ "gameVersions": ["26.3"] })),
        f(1050, 105, "velho-1.0.jar", "velho 1.0", json!({ "gameVersions": ["1.20.1", "Fabric"] })),
    ]
}

fn public_file(base: &str, f: &File) -> Value {
    let mut v = json!({
        "id": f.id, "modId": f.mod_id, "fileName": f.name, "displayName": f.name,
        "isAvailable": true, "releaseType": 1, "fileDate": "2026-11-01T00:00:00Z",
        "gameVersions": ["26.3", "Fabric", "Client"],
        "hashes": [{ "value": hex_of(Algo::Sha1, f.content.as_bytes()), "algo": 1 }],
        "fileFingerprint": fingerprint(f.content.as_bytes()),
        "dependencies": [],
        "downloadUrl": if f.no_download { Value::Null } else { json!(format!("{base}/files/{}", f.name)) }
    });
    for (k, x) in f.extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn mod_json(id: u64, slug: &str, name: &str, class_id: u64) -> Value {
    json!({
        "id": id, "slug": slug, "name": name, "classId": class_id,
        "summary": format!("{name} de teste"),
        "authors": [{ "name": "autor" }],
        "logo": { "thumbnailUrl": format!("https://media.forgecdn.net/{slug}.png") },
        "downloadCount": 10, "categories": [], "screenshots": [],
        "links": { "websiteUrl": format!("https://www.curseforge.com/minecraft/mc-mods/{slug}") }
    })
}

pub fn mods() -> Vec<Value> {
    vec![
        mod_json(100, "cf-mapa", "Mapa CF", 6),
        mod_json(101, "cf-lib", "Lib CF", 6),
        mod_json(102, "cf-fechado", "Fechado CF", 6),
        mod_json(103, "sodium", "Sodium CF", 6),
        mod_json(104, "cf-pacote", "Pacote CF", 12),
        mod_json(105, "cf-velho", "Velho CF", 6),
    ]
}

pub fn start() -> Fake {
    let server = serve_fn(|req: &Request| {
        let base = format!("http://{}", req.headers.get("host").cloned().unwrap_or_default());
        let p = req.path.as_str();
        let data = |v: Value| Reply::json(200, &json!({ "data": v }));
        if let Some(name) = p.strip_prefix("/files/") {
            return match files().into_iter().find(|f| f.name == name) {
                Some(f) => Reply::bytes(200, f.content.as_bytes().to_vec()),
                None => Reply::json(404, &json!({})),
            };
        }
        match (req.method.as_str(), p) {
            (_, "/api/v1/categories") => data(json!([
                { "id": 423, "name": "Map and Information", "classId": 6, "parentCategoryId": 6 },
                { "id": 407, "name": "Biomes", "classId": 6, "parentCategoryId": 406 },
                { "id": 6814, "name": "Performance", "classId": 6, "parentCategoryId": 6 }
            ])),
            (_, "/api/v1/mods/search") => {
                let class: u64 = req.param("classId").and_then(|c| c.parse().ok()).unwrap_or(0);
                let list: Vec<Value> = mods().into_iter().filter(|m| m["classId"] == class).collect();
                let n = list.len();
                Reply::json(200, &json!({ "data": list, "pagination": { "index": 0, "pageSize": 20, "resultCount": n, "totalCount": n } }))
            }
            ("POST", "/api/v1/mods") => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let ids: Vec<u64> = body["modIds"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                data(Value::Array(mods().into_iter().filter(|m| ids.contains(&m["id"].as_u64().unwrap())).collect()))
            }
            ("POST", "/api/v1/fingerprints/432") => {
                let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                let prints: Vec<u64> = body["fingerprints"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                let exact: Vec<Value> = files()
                    .iter()
                    .filter(|f| prints.contains(&u64::from(fingerprint(f.content.as_bytes()))))
                    .map(|f| json!({ "id": f.mod_id, "file": public_file(&base, f) }))
                    .collect();
                data(json!({ "exactMatches": exact }))
            }
            _ => {
                let Some(rest) = p.strip_prefix("/api/v1/mods/") else { return Reply::json(404, &json!({})) };
                let (id, tail) = rest.split_once('/').unwrap_or((rest, ""));
                let Ok(id) = id.parse::<u64>() else { return Reply::json(404, &json!({})) };
                match tail {
                    "files" => data(Value::Array(files().iter().filter(|f| f.mod_id == id).map(|f| public_file(&base, f)).collect())),
                    "description" => data(json!("<p>Descrição</p>")),
                    "" => match mods().into_iter().find(|m| m["id"] == id) {
                        Some(m) => data(m),
                        None => Reply::json(404, &json!({})),
                    },
                    _ => Reply::json(404, &json!({})),
                }
            }
        }
    });
    Fake { server }
}
```

- [ ] **Step 2: Escrever os testes do cliente**

No fim de `crates/launcher-core/src/curseforge/mod.rs` (portados de `test/curseforge.test.js`; os de instalação ficam na Task 4):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::modrinth::Search;
    use std::fs;

    pub(crate) fn target() -> Target {
        Target { game_version: "26.3".into(), loader: Some("fabric".into()) }
    }

    pub(crate) fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    pub(crate) fn client(fake: &fake::Fake) -> CurseForge {
        CurseForge::with_api("test", &fake.api(), Some(fake.base())).unwrap()
    }

    #[test]
    fn fingerprint_skips_whitespace_like_curseforge() {
        assert_eq!(fingerprint(b"a b\r\n\tc"), fingerprint(b"abc"));
        assert_ne!(fingerprint(b"abc"), fingerprint(b"abd"));
        // Vetores da função da 5.x (Node).
        assert_eq!(fingerprint(b""), 1540447798);
        assert_eq!(fingerprint(b"lib cf 1.0"), 3595935923);
        assert_eq!(fingerprint(&[0xff, 0xfe, 0x80, 0x81, 0x41, 0x20, 0xc3]), 2656545934);
    }

    #[test]
    fn ids_and_blocklist() {
        assert!(is_id("cf:12") && !is_id("AAAAAAAA"));
        assert_eq!(to_id(12), "cf:12");
        assert_eq!(mod_id_of("cf:4294967296").unwrap(), 4294967296);
        for bad in ["cf:../x", "cf:", "cf:12345678901", "12", "cf:1a"] {
            let err = mod_id_of(bad).unwrap_err();
            assert_eq!((err.code, err.source), (Code::NotFound, Source::CurseForge), "{bad}");
        }
        let m = json!({ "id": 102, "slug": "CF-Fechado", "classId": 6 });
        assert!(is_blocked(&set(&["cf:102"]), &m));
        assert!(is_blocked(&set(&["cf-fechado"]), &m));
        assert!(is_known(&set(&["slug:cf-fechado"]), &m));
        assert!(!is_known(&set(&["cf-fechado"]), &m));
        assert_eq!(kind_of(&m), Some(Kind::Mod));
        assert_eq!(kind_of(&json!({ "classId": 12 })), Some(Kind::ResourcePack));
        assert_eq!(kind_of(&json!({ "classId": 6552 })), Some(Kind::Shader));
        assert_eq!(kind_of(&json!({ "classId": 17 })), None);
    }

    #[tokio::test]
    async fn search_sends_class_version_and_loader_and_drops_blocked_and_pack() {
        let fake = fake::start();
        let cf = client(&fake);
        let res = cf
            .search(&Search { query: "mapa", kind: Kind::Mod, categories: &[], sort: "downloads", offset: 0 }, &target(), &set(&["cf:102"]), &set(&["slug:sodium"]))
            .await
            .unwrap();
        assert_eq!(res.hits.iter().map(|h| h["slug"].as_str().unwrap()).collect::<Vec<_>>(), ["cf-mapa", "cf-lib", "cf-velho"]);
        assert_eq!(res.total, 5);
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("classId").as_deref(), Some("6"));
        assert_eq!(q.param("gameVersion").as_deref(), Some("26.3"));
        assert_eq!(q.param("modLoaderType").as_deref(), Some("4"));
        assert_eq!(q.param("sortField").as_deref(), Some("6"));
        assert_eq!(q.param("sortOrder").as_deref(), Some("desc"));
        assert_eq!(q.param("searchFilter").as_deref(), Some("mapa"));
    }

    #[tokio::test]
    async fn categories_are_top_level_and_become_category_ids() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.categories(Kind::Mod).await.unwrap(), ["Map and Information", "Performance"]);
        let cats = vec!["Performance".to_string(), "Inexistente".to_string()];
        cf.search(&Search { query: "", kind: Kind::Mod, categories: &cats, sort: "relevance", offset: 0 }, &target(), &set(&[]), &set(&[])).await.unwrap();
        let q = fake.requests().last().unwrap().clone();
        assert_eq!(q.param("categoryIds").as_deref(), Some("[6814]"));
        assert_eq!(q.param("searchFilter"), None);
        assert_eq!(fake.requests().iter().filter(|r| r.path == "/api/v1/categories").count(), 1);
    }

    #[tokio::test]
    async fn no_request_without_loader_or_past_ten_thousand() {
        let fake = fake::start();
        let cf = client(&fake);
        let vanilla = Target { game_version: "26.3".into(), loader: None };
        let s = |offset| Search { query: "", kind: Kind::Mod, categories: &[], sort: "relevance", offset };
        assert!(cf.search(&s(0), &vanilla, &set(&[]), &set(&[])).await.unwrap().hits.is_empty());
        assert!(cf.search(&s(9990), &target(), &set(&[]), &set(&[])).await.unwrap().hits.is_empty());
        assert!(cf.compatible_file("cf:100", Kind::Mod, &vanilla).await.unwrap().is_none());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn project_description_and_invalid_id() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.project("cf:100").await.unwrap()["slug"], "cf-mapa");
        assert_eq!(cf.description("cf:100").await.unwrap(), "<p>Descrição</p>");
        assert_eq!(cf.project("cf:../x").await.unwrap_err().code, Code::NotFound);
        let err = cf.project("cf:999").await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::Unavailable, Source::CurseForge));
        assert!(fake.requests().iter().all(|r| !r.path.contains("..")));
    }

    #[tokio::test]
    async fn compatible_file_prefers_release_then_newest_and_checks_versions() {
        let fake = fake::start();
        let cf = client(&fake);
        assert_eq!(cf.compatible_file("cf:101", Kind::Mod, &target()).await.unwrap().unwrap().id, 1010);
        let q = fake.requests().last().unwrap().clone();
        assert_eq!((q.param("gameVersion").as_deref(), q.param("pageSize").as_deref(), q.param("modLoaderType").as_deref()), (Some("26.3"), Some("50"), Some("4")));
        assert!(cf.compatible_file("cf:105", Kind::Mod, &target()).await.unwrap().is_none());
        assert_eq!(cf.compatible_file("cf:104", Kind::ResourcePack, &target()).await.unwrap().unwrap().id, 1040);
        assert_eq!(fake.requests().last().unwrap().param("modLoaderType"), None);
    }

    #[tokio::test]
    async fn identify_files_by_fingerprint() {
        let fake = fake::start();
        let cf = client(&fake);
        let dir = tempfile::tempdir().unwrap();
        let (known, unknown) = (dir.path().join("qualquer-nome.jar"), dir.path().join("desconhecido.jar"));
        fs::write(&known, "lib cf 1.0").unwrap();
        fs::write(&unknown, "nada").unwrap();
        let found = cf.identify_files(&[known.clone(), unknown.clone()]).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[&known].project["slug"], "cf-lib");
        assert_eq!(found[&known].file.id, 1010);
        assert_eq!(cf.project_ids(std::slice::from_ref(&known)).await.unwrap(), ["cf:101"]);
        assert_eq!(fake.requests().iter().filter(|r| r.path == "/api/v1/fingerprints/432").count(), 1, "impressões ficam 10 minutos no cache");
    }

    #[test]
    fn download_link_must_be_https_forgecdn_unless_it_is_the_test_origin() {
        let m = json!({ "name": "Mapa", "links": { "websiteUrl": "https://www.curseforge.com/minecraft/mc-mods/cf-mapa" } });
        let file = |url: Value| serde_json::from_value::<CfFile>(json!({ "id": 1, "fileName": "a.jar", "downloadUrl": url })).unwrap();
        let cf = CurseForge::with_api("test", "http://127.0.0.1:1/api", None).unwrap();
        assert_eq!(cf.checked_url(&file(json!("https://edge.forgecdn.net/files/1/a.jar")), &m).unwrap(), "https://edge.forgecdn.net/files/1/a.jar");
        assert!(cf.checked_url(&file(json!("https://forgecdn.net/a.jar")), &m).is_ok());
        for bad in [json!(null), json!("nada"), json!("http://edge.forgecdn.net/a.jar"), json!("https://forgecdn.net.evil.com/a.jar"), json!("http://127.0.0.1:1/files/a.jar")] {
            let err = cf.checked_url(&file(bad.clone()), &m).unwrap_err();
            assert_eq!(err.code, Code::NoDownload { title: "Mapa".into(), url: Some("https://www.curseforge.com/minecraft/mc-mods/cf-mapa".into()) }, "{bad}");
            assert_eq!(err.source, Source::CurseForge);
        }
        let test = CurseForge::with_api("test", "http://127.0.0.1:1/api", Some("http://127.0.0.1:1")).unwrap();
        assert!(test.checked_url(&file(json!("http://127.0.0.1:1/files/a.jar")), &m).is_ok());
    }

    #[test]
    fn expected_hash_prefers_sha1_then_md5() {
        let file = |hashes: Value| serde_json::from_value::<CfFile>(json!({ "id": 1, "fileName": "a.jar", "hashes": hashes })).unwrap();
        assert_eq!(expected_hash(&file(json!([{ "value": "m", "algo": 2 }, { "value": "s", "algo": 1 }]))).unwrap(), (Algo::Sha1, "s".to_string()));
        assert_eq!(expected_hash(&file(json!([{ "value": "", "algo": 1 }, { "value": "m", "algo": 2 }]))).unwrap(), (Algo::Md5, "m".to_string()));
        let err = expected_hash(&file(json!([]))).unwrap_err();
        assert_eq!((err.code, err.source), (Code::HashMismatch, Source::CurseForge));
    }
}
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p launcher-core --lib curseforge`
Expected: erro de compilação (`CurseForge`, `fingerprint`... não existem).

- [ ] **Step 4: Implementar `curseforge/mod.rs`**

No começo de `crates/launcher-core/src/curseforge/mod.rs`, antes dos testes:

```rust
//! CurseForge (`curseforge.js`) pelo site da Oblyvium, que guarda a chave. Ids do launcher: `cf:<número>`.

#[cfg(test)]
pub(crate) mod fake;

use crate::download::hash::Algo;
use crate::modrinth::{request_json, Search, SearchPage, Target, PAGE_SIZE};
use crate::profile_content::{Code, ContentError, Kind, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub const API: &str = "https://api.oblyvium.com.br/api/launcher/curseforge";
const MAX_RESULTS: u64 = 10_000;
const PREFIX: &str = "cf:";
const MATCH_TTL: Duration = Duration::from_secs(10 * 60);
const REQUIRED_DEPENDENCY: u64 = 3;
const RELEASE: u64 = 1;

fn class_of(kind: Kind) -> u64 {
    match kind {
        Kind::Mod => 6,
        Kind::ResourcePack => 12,
        Kind::Shader => 6552,
    }
}

pub fn kind_of(project: &Value) -> Option<Kind> {
    Kind::ALL.into_iter().find(|k| project["classId"].as_u64() == Some(class_of(*k)))
}

fn loader_type(loader: &str) -> Option<u64> {
    match loader {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

fn loader_name(loader: &str) -> Option<&'static str> {
    match loader {
        "forge" => Some("Forge"),
        "fabric" => Some("Fabric"),
        "quilt" => Some("Quilt"),
        "neoforge" => Some("NeoForge"),
        _ => None,
    }
}

fn sort_field(sort: &str) -> u64 {
    match sort {
        "downloads" => 6,
        "updated" => 3,
        "newest" => 11,
        _ => 2,
    }
}

fn err(code: Code, detail: impl Into<String>) -> ContentError {
    ContentError::curseforge(code, detail)
}

pub fn is_id(id: &str) -> bool {
    id.starts_with(PREFIX)
}

pub fn to_id(mod_id: u64) -> String {
    format!("{PREFIX}{mod_id}")
}

/// `cf:` e de 1 a 10 dígitos; o resto é `NotFound` (nada de `..` chega na URL).
pub fn mod_id_of(id: &str) -> Result<u64, ContentError> {
    id.strip_prefix(PREFIX)
        .filter(|d| (1..=10).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|d| d.parse().ok())
        .ok_or_else(|| err(Code::NotFound, format!("Invalid CurseForge id: {id}")))
}

fn slug_of(project: &Value) -> String {
    project["slug"].as_str().unwrap_or_default().to_lowercase()
}

fn cf_id_of(project: &Value) -> String {
    to_id(project["id"].as_u64().unwrap_or_default())
}

/// Proibido pela staff: `cf:<id>` ou o slug na lista.
pub fn is_blocked(list: &HashSet<String>, project: &Value) -> bool {
    list.contains(&cf_id_of(project)) || list.contains(&slug_of(project))
}

/// Já no pack ou no perfil: `cf:<id>` ou `slug:<slug>`.
pub fn is_known(set: &HashSet<String>, project: &Value) -> bool {
    set.contains(&cf_id_of(project)) || set.contains(&format!("slug:{}", slug_of(project)))
}

/// MurmurHash2 com semente 1 sobre os bytes que não são espaço, tab, CR ou LF: a impressão do CurseForge.
pub fn fingerprint(buf: &[u8]) -> u32 {
    const M: u32 = 0x5bd1e995;
    let kept = || buf.iter().copied().filter(|b| !matches!(b, 9 | 10 | 13 | 32));
    let mut h: u32 = 1 ^ kept().count() as u32;
    let (mut k, mut shift) = (0u32, 0);
    for x in kept() {
        k |= u32::from(x) << shift;
        shift += 8;
        if shift == 32 {
            k = k.wrapping_mul(M);
            k ^= k >> 24;
            k = k.wrapping_mul(M);
            h = h.wrapping_mul(M) ^ k;
            k = 0;
            shift = 0;
        }
    }
    if shift > 0 {
        h ^= k;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CfHash {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub algo: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CfDependency {
    pub mod_id: u64,
    #[serde(default)]
    pub relation_type: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CfFile {
    pub id: u64,
    pub mod_id: u64,
    /// `None` quando não vem texto (vira `BadFilename` no `safe_file_name`).
    #[serde(deserialize_with = "string_or_none")]
    pub file_name: Option<String>,
    pub display_name: String,
    pub is_available: bool,
    pub release_type: u64,
    pub file_date: String,
    pub game_versions: Vec<String>,
    pub hashes: Vec<CfHash>,
    pub file_fingerprint: u64,
    pub dependencies: Vec<CfDependency>,
    #[serde(deserialize_with = "string_or_none")]
    pub download_url: Option<String>,
}

fn string_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?.as_str().map(str::to_string))
}

impl CfFile {
    fn fits(&self, kind: Kind, target: &Target) -> bool {
        if !self.is_available || !self.game_versions.contains(&target.game_version) {
            return false;
        }
        kind != Kind::Mod || target.loader.as_deref().and_then(loader_name).is_some_and(|n| self.game_versions.iter().any(|v| v == n))
    }

    fn time(&self) -> Option<i64> {
        chrono::DateTime::parse_from_rfc3339(&self.file_date).ok().map(|d| d.timestamp_millis())
    }
}

/// O hash anunciado: sha1, senão md5. Sem nenhum, `HashMismatch` (a 5.x não baixa sem conferir).
pub fn expected_hash(file: &CfFile) -> Result<(Algo, String), ContentError> {
    let find = |algo| file.hashes.iter().find(|h| h.algo == algo).map(|h| h.value.clone()).filter(|v| !v.is_empty());
    if let Some(v) = find(1) {
        return Ok((Algo::Sha1, v));
    }
    if let Some(v) = find(2) {
        return Ok((Algo::Md5, v));
    }
    Err(err(Code::HashMismatch, format!("No hash announced for {}", file.file_name.as_deref().unwrap_or("?"))))
}

/// Um arquivo reconhecido pela impressão.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub project: Value,
    pub file: CfFile,
}

#[derive(Default)]
struct Caches {
    prints: HashMap<(PathBuf, u64, Option<SystemTime>), u32>,
    matches: HashMap<u32, (Instant, Option<Match>)>,
    categories: HashMap<u64, Vec<Value>>,
}

pub struct CurseForge {
    api: String,
    http: reqwest::Client,
    /// Só nos testes: a origem do servidor falso, aceita como link de download (`OBLYVIUM_CURSEFORGE_DOWNLOAD_ORIGIN`).
    test_origin: Option<String>,
    cache: Mutex<Caches>,
}

impl CurseForge {
    pub fn new(version: &str) -> Result<Self, String> {
        Self::with_api(version, API, None)
    }

    pub fn with_api(version: &str, api: &str, test_origin: Option<&str>) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(CurseForge { api: api.trim_end_matches('/').to_string(), http, test_origin: test_origin.map(str::to_string), cache: Mutex::new(Caches::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn get_raw(&self, path: &str, query: &[(&str, String)]) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        request_json(|| self.http.get(&url).query(query), true, Source::CurseForge).await
    }

    /// O `data` da resposta.
    async fn get_data(&self, path: &str, query: &[(&str, String)]) -> Result<Value, ContentError> {
        let mut v = self.get_raw(path, query).await?;
        Ok(v["data"].take())
    }

    async fn post_data(&self, path: &str, body: &Value) -> Result<Value, ContentError> {
        let url = format!("{}/{path}", self.api);
        let mut v = request_json(|| self.http.post(&url).json(body), false, Source::CurseForge).await?;
        Ok(v["data"].take())
    }

    fn array(v: Value, what: &str) -> Result<Vec<Value>, ContentError> {
        match v {
            Value::Array(a) => Ok(a),
            _ => Err(err(Code::Unavailable, format!("{what}: expected a list"))),
        }
    }

    /// Os mods pedidos, de 500 em 500 (sem repetidos).
    pub async fn mods(&self, mod_ids: &[u64]) -> Result<Vec<Value>, ContentError> {
        let mut seen = HashSet::new();
        let ids: Vec<u64> = mod_ids.iter().copied().filter(|i| seen.insert(*i)).collect();
        let mut out = Vec::new();
        for chunk in ids.chunks(500) {
            out.extend(Self::array(self.post_data("v1/mods", &json!({ "modIds": chunk })).await?, "v1/mods")?);
        }
        Ok(out)
    }

    // shortcut: lê o arquivo inteiro dentro do async (arquivos de mod são pequenos); mover para spawn_blocking se pesar.
    fn print_of(&self, file: &Path) -> Result<u32, ContentError> {
        let meta = std::fs::metadata(file).map_err(|e| ContentError::io(&e, file).with_source(Source::CurseForge))?;
        let key = (file.to_path_buf(), meta.len(), meta.modified().ok());
        if let Some(p) = self.lock().prints.get(&key) {
            return Ok(*p);
        }
        let p = fingerprint(&std::fs::read(file).map_err(|e| ContentError::io(&e, file).with_source(Source::CurseForge))?);
        self.lock().prints.insert(key, p);
        Ok(p)
    }

    /// Caminho → mod e arquivo do CurseForge, só dos reconhecidos; cópias iguais entram todas.
    pub async fn identify_files(&self, files: &[PathBuf]) -> Result<HashMap<PathBuf, Match>, ContentError> {
        let mut groups: Vec<(u32, Vec<PathBuf>)> = Vec::new();
        for f in files {
            let p = self.print_of(f)?;
            match groups.iter_mut().find(|(k, _)| *k == p) {
                Some((_, v)) => v.push(f.clone()),
                None => groups.push((p, vec![f.clone()])),
            }
        }
        let now = Instant::now();
        let missing: Vec<u32> = {
            let c = self.lock();
            groups.iter().map(|(p, _)| *p).filter(|p| c.matches.get(p).is_none_or(|(until, _)| *until <= now)).collect()
        };
        if !missing.is_empty() {
            let mut exact = Vec::new();
            for chunk in missing.chunks(1000) {
                let mut res = self.post_data("v1/fingerprints/432", &json!({ "fingerprints": chunk })).await?;
                exact.extend(Self::array(res["exactMatches"].take(), "exactMatches").unwrap_or_default());
            }
            let ids: Vec<u64> = exact.iter().filter_map(|m| m["id"].as_u64()).collect();
            let projects: HashMap<u64, Value> = self.mods(&ids).await?.into_iter().filter_map(|m| Some((m["id"].as_u64()?, m))).collect();
            let mut c = self.lock();
            for p in &missing {
                c.matches.insert(*p, (now + MATCH_TTL, None));
            }
            for m in exact {
                let (Some(project), Ok(file)) = (m["id"].as_u64().and_then(|i| projects.get(&i)), serde_json::from_value::<CfFile>(m["file"].clone())) else {
                    continue;
                };
                let print = u32::try_from(file.file_fingerprint).unwrap_or_default();
                c.matches.insert(print, (now + MATCH_TTL, Some(Match { project: project.clone(), file })));
            }
        }
        let c = self.lock();
        let mut out = HashMap::new();
        for (p, paths) in groups {
            if let Some((_, Some(m))) = c.matches.get(&p) {
                for path in paths {
                    out.insert(path, m.clone());
                }
            }
        }
        Ok(out)
    }

    /// `cf:<id>` de cada arquivo reconhecido, na ordem dos arquivos.
    pub async fn project_ids(&self, files: &[PathBuf]) -> Result<Vec<String>, ContentError> {
        let found = self.identify_files(files).await?;
        Ok(files.iter().filter_map(|f| found.get(f)).map(|m| cf_id_of(&m.project)).collect())
    }

    /// Categorias de primeiro nível do tipo. Uma chamada por tipo; falha não fica guardada.
    async fn categories_of(&self, kind: Kind) -> Result<Vec<Value>, ContentError> {
        let class = class_of(kind);
        if let Some(c) = self.lock().categories.get(&class) {
            return Ok(c.clone());
        }
        let all = Self::array(self.get_data("v1/categories", &[("classId", class.to_string())]).await?, "v1/categories")?;
        let top: Vec<Value> = all.into_iter().filter(|c| c["parentCategoryId"].as_u64() == Some(class)).collect();
        self.lock().categories.insert(class, top.clone());
        Ok(top)
    }

    /// Nomes em ordem.
    // shortcut: ordena sem diferenciar maiúsculas, perto do `localeCompare`; acentos podem ordenar diferente.
    pub async fn categories(&self, kind: Kind) -> Result<Vec<String>, ContentError> {
        let mut names: Vec<String> = self.categories_of(kind).await?.iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect();
        names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
        Ok(names)
    }

    /// Como a busca da Modrinth: mod sem loader não busca; o CurseForge não passa de 10.000 resultados.
    pub async fn search(&self, o: &Search<'_>, target: &Target, blocked: &HashSet<String>, pack: &HashSet<String>) -> Result<SearchPage, ContentError> {
        let empty = SearchPage { hits: Vec::new(), total: 0, offset: o.offset };
        if (o.kind == Kind::Mod && target.loader.is_none()) || o.offset + PAGE_SIZE > MAX_RESULTS {
            return Ok(empty);
        }
        let mut q: Vec<(&str, String)> = vec![
            ("classId", class_of(o.kind).to_string()),
            ("gameVersion", target.game_version.clone()),
            ("sortField", sort_field(o.sort).to_string()),
            ("sortOrder", "desc".into()),
            ("index", o.offset.to_string()),
            ("pageSize", PAGE_SIZE.to_string()),
        ];
        if !o.query.is_empty() {
            q.push(("searchFilter", o.query.to_string()));
        }
        if let Some(t) = target.loader.as_deref().and_then(loader_type).filter(|_| o.kind == Kind::Mod) {
            q.push(("modLoaderType", t.to_string()));
        }
        if !o.categories.is_empty() {
            let all = self.categories_of(o.kind).await?;
            let ids: Vec<u64> = o
                .categories
                .iter()
                .filter_map(|name| all.iter().find(|c| c["name"] == name.as_str()).and_then(|c| c["id"].as_u64()))
                .take(10)
                .collect();
            if !ids.is_empty() {
                q.push(("categoryIds", serde_json::to_string(&ids).expect("ids")));
            }
        }
        let res = self.get_raw("v1/mods/search", &q).await?;
        let hits = res["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| !is_blocked(blocked, m) && !is_known(pack, m))
            .collect();
        Ok(SearchPage { hits, total: res["pagination"]["totalCount"].as_u64().unwrap_or(0).min(MAX_RESULTS), offset: o.offset })
    }

    pub async fn project(&self, id: &str) -> Result<Value, ContentError> {
        let id = mod_id_of(id)?;
        self.get_data(&format!("v1/mods/{id}"), &[]).await
    }

    /// O HTML da descrição.
    pub async fn description(&self, id: &str) -> Result<String, ContentError> {
        let id = mod_id_of(id)?;
        Ok(self.get_data(&format!("v1/mods/{id}/description"), &[]).await?.as_str().unwrap_or_default().to_string())
    }

    /// O arquivo para o servidor: disponível, da versão do jogo e (mod) do loader; release antes, depois o mais novo.
    pub async fn compatible_file(&self, id: &str, kind: Kind, target: &Target) -> Result<Option<CfFile>, ContentError> {
        if kind == Kind::Mod && target.loader.is_none() {
            return Ok(None);
        }
        let id = mod_id_of(id)?;
        let mut q = vec![("gameVersion", target.game_version.clone()), ("pageSize", "50".to_string())];
        if let Some(t) = target.loader.as_deref().and_then(loader_type).filter(|_| kind == Kind::Mod) {
            q.push(("modLoaderType", t.to_string()));
        }
        let list = Self::array(self.get_data(&format!("v1/mods/{id}/files"), &q).await?, "files")?;
        let mut files: Vec<CfFile> = list.into_iter().filter_map(|f| serde_json::from_value(f).ok()).filter(|f: &CfFile| f.fits(kind, target)).collect();
        // Data que não se lê empata, como o NaN do `Date.parse` na 5.x.
        files.sort_by(|a, b| {
            (a.release_type != RELEASE).cmp(&(b.release_type != RELEASE)).then_with(|| match (a.time(), b.time()) {
                (Some(x), Some(y)) => y.cmp(&x),
                _ => std::cmp::Ordering::Equal,
            })
        });
        Ok(files.into_iter().next())
    }

    /// O link de download, só se for `https` em `*.forgecdn.net` (ou a origem do servidor falso nos testes).
    /// Sem link, o autor não libera para launchers: `NoDownload` com a página do projeto.
    pub fn checked_url(&self, file: &CfFile, project: &Value) -> Result<String, ContentError> {
        let no_download = |detail: String| {
            err(
                Code::NoDownload {
                    title: project["name"].as_str().unwrap_or_default().to_string(),
                    url: project["links"]["websiteUrl"].as_str().map(str::to_string),
                },
                detail,
            )
        };
        let name = project["name"].as_str().unwrap_or_default();
        let url = file
            .download_url
            .as_deref()
            .and_then(|u| url::Url::parse(u).ok())
            .ok_or_else(|| no_download(format!("{name} only downloads from CurseForge")))?;
        let test = self.test_origin.as_deref().is_some_and(|o| url.origin().ascii_serialization() == o);
        let host = url.host_str().unwrap_or_default();
        let forgecdn = host == "forgecdn.net" || host.ends_with(".forgecdn.net");
        if !test && (url.scheme() != "https" || !forgecdn) {
            return Err(no_download(format!("Unexpected download host for {name}")));
        }
        Ok(url.to_string())
    }
}

/// Dependências obrigatórias de um arquivo.
pub fn required_dependencies(file: &CfFile) -> impl Iterator<Item = u64> + '_ {
    file.dependencies.iter().filter(|d| d.relation_type == REQUIRED_DEPENDENCY).map(|d| d.mod_id)
}
```

Em `crates/launcher-core/src/lib.rs`, em ordem alfabética entre os `pub mod`: `pub mod curseforge;`

- [ ] **Step 5: Rodar e ver passar**

Run: `cargo test -p launcher-core --lib curseforge`
Expected: 10 passed.

Run: `cargo clippy -p launcher-core --all-targets -- -D warnings`
Expected: sem avisos. Se reclamar de `required_dependencies` sem uso, ele passa a ser usado na Task 4: deixar `#[allow(dead_code)] // usado na Task 4` e tirar na Task 4.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/curseforge crates/launcher-core/src/lib.rs
git commit -m "feat(core): cliente do CurseForge pelo site (busca, impressão, arquivo compatível)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 4: instalar, atualizar e reconhecer o conteúdo do perfil

Porta:
- a instalação e a atualização da Modrinth (`modrinth.js:441-618`) e do CurseForge (`curseforge.js:322-388`);
- a parte de rede do `contentmanager.js` (`describe`, `updateFile`, `installedProjects`, `205-325`);
- o `getModpackProjects` (`modrinth.js:195-266`);
- o miolo do `listContent` (`electron.ts:736-766`).

O `findBlocked` fica para a Task 5.

O cache dos projetos do modpack (`PackCache`) fica fora dos clientes: a casca guarda um por processo.

**Files:**
- Create: `crates/launcher-core/src/modrinth/install.rs`
- Create: `crates/launcher-core/src/curseforge/install.rs`
- Create: `crates/launcher-core/src/profile_content/describe.rs`
- Modify: `crates/launcher-core/src/modrinth/mod.rs` (`pub mod install;`)
- Modify: `crates/launcher-core/src/curseforge/mod.rs` (`pub mod install;`)
- Modify: `crates/launcher-core/src/profile_content/mod.rs` (`pub mod describe;`)

- [ ] **Step 1: Testes da instalação pela Modrinth**

Criar `crates/launcher-core/src/modrinth/install.rs` só com os testes (portados de `test/modrinth.test.js`):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::modrinth::fake;
    use serde_json::json;
    use std::fs;

    fn target() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn mr(fake: &fake::Fake) -> Modrinth {
        Modrinth::with_api("test", &fake.api()).unwrap()
    }

    fn ls(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    /// Uma versão com um arquivo só, como os `fakeVersion` dos testes da 5.x.
    fn one_file(fake: &fake::Fake, filename: &str, served: &str) -> Version {
        serde_json::from_value(json!({
            "id": "x", "project_id": "X", "version_number": "9",
            "files": [{ "url": format!("{}/files/{served}", fake.base()), "filename": filename, "primary": true, "hashes": { "sha512": "x" } }]
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn install_puts_dependencies_first_in_the_type_folder() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let written = m.install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(written, ["sodium-1.0.jar", "iris-2.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/iris-2.0.jar")).unwrap(), "iris 2.0");
        m.install("pacote", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        m.install("sombra", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert!(dir.path().join("resourcepacks/pacote-1.0.zip").is_file());
        assert!(dir.path().join("shaderpacks/sombra-1.0.zip").is_file());
    }

    #[tokio::test]
    async fn resolve_install_describes_the_plan() {
        let fake = fake::start();
        let plan = mr(&fake).resolve_install("iris", &target(), &none(), &none(), &none()).await.unwrap();
        let got: Vec<(&str, &str, Kind)> = plan.iter().map(|s| (s.project.slug.as_str(), s.version.version_number.as_str(), s.kind)).collect();
        assert_eq!(got, [("sodium", "1.0", Kind::Mod), ("iris", "2.0", Kind::Mod)]);
    }

    #[tokio::test]
    async fn blocked_dependency_blocks_everything_and_writes_nothing() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = mr(&fake).install("iris", &target(), dir.path(), &none(), &set(&["sodium"]), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::Blocked { title: "Sodium".into(), dependency: true });
        assert!(!dir.path().join("mods").exists());
    }

    #[tokio::test]
    async fn installed_root_fails_and_pack_dependency_is_skipped() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let err = m.install("mapa", &target(), dir.path(), &set(&["CCCCCCCC"]), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::AlreadyInstalled { title: "Mapa".into() });
        let written = m.install("iris", &target(), dir.path(), &none(), &none(), &set(&["AAAAAAAA"])).await.unwrap();
        assert_eq!(written, ["iris-2.0.jar"]);
    }

    #[tokio::test]
    async fn unsupported_type_is_refused() {
        let fake = fake::start();
        let err = mr(&fake).resolve_install("extra", &target(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::UnsupportedType);
    }

    #[tokio::test]
    async fn hash_mismatch_leaves_no_file() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = mr(&fake).install("corrompido", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::HashMismatch);
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[tokio::test]
    async fn bad_names_anywhere_in_the_plan_stop_before_any_download() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        for project in ["hostil", "invalido"] {
            let err = m.install(project, &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
            assert_eq!(err.code, Code::BadFilename, "{project}");
        }
        assert!(!dir.path().join("mods").exists());
        assert_eq!(fake.file_requests(), 0);
    }

    #[tokio::test]
    async fn failure_midway_removes_what_this_install_wrote() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        assert!(mr(&fake).install("quebrado", &target(), dir.path(), &none(), &none(), &none()).await.is_err());
        assert!(ls(&dir.path().join("mods")).is_empty());
    }

    #[tokio::test]
    async fn existing_destination_is_refused_before_any_download() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/iris-2.0.jar"), "ja existe").unwrap();
        let err = mr(&fake).install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(fake.file_requests(), 0);
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/iris-2.0.jar")).unwrap(), "ja existe");
    }

    #[tokio::test]
    async fn a_disabled_copy_does_not_block_installing_like_5x() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/iris-2.0.jar.disabled"), "velho").unwrap();
        mr(&fake).install("iris", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar", "iris-2.0.jar.disabled", "sodium-1.0.jar"]);
    }

    #[tokio::test]
    async fn update_keeps_the_disabled_suffix_and_removes_the_old_file() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("mods/iris-1.0.jar.disabled");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "iris 1.0").unwrap();
        let ups = m.check_updates(&[(old.clone(), Kind::Mod)], &target()).await.unwrap();
        assert_eq!(m.update(&old, &ups[&old], Kind::Mod).await.unwrap(), "iris-2.0.jar.disabled");
        assert_eq!(ls(&dir.path().join("mods")), ["iris-2.0.jar.disabled"]);
    }

    #[tokio::test]
    async fn update_refuses_bad_names_and_the_wrong_extension() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("mods/alvo.jar");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, "original").unwrap();
        for bad in ["..", "", "a/../b.jar", "x.jar:ads", "novo.zip"] {
            let err = m.update(&original, &one_file(&fake, bad, "sumiu.jar"), Kind::Mod).await.unwrap_err();
            assert_eq!(err.code, Code::BadFilename, "{bad}");
        }
        assert_eq!(ls(&dir.path().join("mods")), ["alvo.jar"]);
    }

    #[tokio::test]
    async fn failed_update_keeps_the_original_and_no_part_file() {
        let fake = fake::start();
        let m = mr(&fake);
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("mods/alvo.jar");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, "original").unwrap();
        for served in ["sumiu.jar", "corte.jar"] {
            assert!(m.update(&original, &one_file(&fake, "alvo.jar", served), Kind::Mod).await.is_err(), "{served}");
            assert_eq!(ls(&dir.path().join("mods")), ["alvo.jar"], "{served}");
            assert_eq!(fs::read_to_string(&original).unwrap(), "original");
        }
    }

    #[tokio::test]
    async fn update_refuses_an_existing_destination() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("mods/antigo.jar");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "conteudo antigo").unwrap();
        fs::write(dir.path().join("mods/novo.jar"), "ja existe").unwrap();
        let err = mr(&fake).update(&old, &one_file(&fake, "novo.jar", "sumiu.jar"), Kind::Mod).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(fs::read_to_string(&old).unwrap(), "conteudo antigo");
        assert_eq!(fs::read_to_string(dir.path().join("mods/novo.jar")).unwrap(), "ja existe");
    }
}
```

- [ ] **Step 2: Implementar a instalação pela Modrinth**

No começo de `crates/launcher-core/src/modrinth/install.rs`, antes dos testes:

```rust
//! Instalar e atualizar pela Modrinth (`modrinth.js:441-618`).

use super::{is_blocked, kind_name, safe_file_name, Modrinth, Project, Target, Version, VersionFile};
use crate::download::hash::Algo;
use crate::profile_content::{folder, Code, ContentError, Kind, DISABLED};
use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// Um passo do plano: o projeto, a versão, o arquivo e a pasta (pelo tipo).
#[derive(Clone, Debug)]
pub struct Step {
    pub project: Project,
    pub version: Version,
    pub file: VersionFile,
    pub kind: Kind,
}

/// O `project_type` da Modrinth que o launcher instala.
pub fn kind_of_type(project_type: &str) -> Option<Kind> {
    match project_type {
        "mod" => Some(Kind::Mod),
        "resourcepack" => Some(Kind::ResourcePack),
        "shader" => Some(Kind::Shader),
        _ => None,
    }
}

struct Walk<'a> {
    target: &'a Target,
    installed: &'a HashSet<String>,
    blocked: &'a HashSet<String>,
    pack: &'a HashSet<String>,
    seen: HashSet<String>,
    plan: Vec<Step>,
}

type Boxed<'a> = Pin<Box<dyn Future<Output = Result<(), ContentError>> + Send + 'a>>;

fn sha512_of(file: &VersionFile) -> &str {
    // Sem sha512 anunciado, a conferência falha depois do download, como na 5.x.
    file.hashes.get("sha512").map(String::as_str).unwrap_or("")
}

impl Modrinth {
    /// O que instalar um projeto baixa, sem baixar nada: dependências primeiro, o pedido por último.
    /// `installed` e `pack` comparam só o id do projeto (a 5.x não olha o `slug:` aqui).
    pub async fn resolve_install(
        &self,
        project_id: &str,
        target: &Target,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<Step>, ContentError> {
        let mut w = Walk { target, installed, blocked, pack, seen: HashSet::new(), plan: Vec::new() };
        self.walk(project_id.to_string(), false, &mut w).await?;
        Ok(w.plan)
    }

    fn walk<'a, 'b: 'a>(&'a self, id: String, dependency: bool, w: &'a mut Walk<'b>) -> Boxed<'a> {
        Box::pin(async move {
            let project = self.project(&id).await?;
            if !w.seen.insert(project.id.clone()) {
                return Ok(());
            }
            let title = project.title.clone();
            if is_blocked(w.blocked, Some(project.id.as_str()), Some(project.slug.as_str())) {
                return Err(ContentError::new(Code::Blocked { title: title.clone(), dependency }, format!("{title} is blocked")));
            }
            if w.pack.contains(&project.id) || w.installed.contains(&project.id) {
                if dependency {
                    return Ok(());
                }
                return Err(ContentError::new(Code::AlreadyInstalled { title: title.clone() }, format!("{title} is already installed")));
            }
            let Some(kind) = kind_of_type(&project.project_type) else {
                return Err(ContentError::new(Code::UnsupportedType, format!("{title} has an unsupported content type")));
            };
            let Some(version) = self.compatible_version(&project.id, kind_name(kind), w.target).await? else {
                return Err(ContentError::new(Code::NoCompatibleVersion { title: title.clone() }, format!("{title} has no compatible version")));
            };
            let deps: Vec<String> = version.dependencies.iter().filter(|d| d.dependency_type == "required").filter_map(|d| d.project_id.clone()).collect();
            for dep in deps {
                self.walk(dep, true, w).await?;
            }
            let file = version.primary_file().cloned().ok_or_else(|| ContentError::new(Code::BadFilename, format!("{title} has no file")))?;
            w.plan.push(Step { project, version, file, kind });
            Ok(())
        })
    }

    /// Instala o projeto e as dependências obrigatórias. Tudo é resolvido e todo nome e destino é conferido antes de
    /// baixar; se um download falha no meio, os arquivos que esta instalação já escreveu são apagados.
    /// Devolve os nomes escritos, dependências primeiro.
    pub async fn install(
        &self,
        project_id: &str,
        target: &Target,
        game_dir: &Path,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<String>, ContentError> {
        let plan = self.resolve_install(project_id, target, installed, blocked, pack).await?;
        let mut steps = Vec::new();
        for s in &plan {
            let name = safe_file_name(s.file.filename.as_deref(), s.kind)?.to_string();
            steps.push((s, folder(game_dir, s.kind).join(&name), name));
        }
        if let Some((_, _, name)) = steps.iter().find(|(_, dest, _)| dest.exists()) {
            return Err(ContentError::new(Code::DestinationExists, format!("Destination already exists: {name}")));
        }
        let mut written = Vec::new();
        for (s, dest, name) in &steps {
            if let Err(e) = self.download_checked(&s.file.url, dest, Algo::Sha512, sha512_of(&s.file), name).await {
                for w in &written {
                    let _ = std::fs::remove_file(w);
                }
                return Err(e);
            }
            written.push(dest.clone());
            eprintln!("[modrinth] instalado {} {} ({name})", s.project.slug, s.version.version_number);
        }
        Ok(steps.into_iter().map(|(_, _, name)| name).collect())
    }

    /// Troca o arquivo pela versão nova, mantendo o `.disabled`. Nunca sobrescreve outro arquivo que já esteja no
    /// destino. Devolve o nome novo.
    pub async fn update(&self, file_path: &Path, version: &Version, kind: Kind) -> Result<String, ContentError> {
        let file = version.primary_file().ok_or_else(|| ContentError::new(Code::BadFilename, "version without files"))?;
        let old = file_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let suffix = if old.ends_with(DISABLED) { DISABLED } else { "" };
        let name = safe_file_name(file.filename.as_deref(), kind)?;
        let dest = file_path.with_file_name(format!("{name}{suffix}"));
        if dest != file_path && dest.exists() {
            return Err(ContentError::new(Code::DestinationExists, format!("Destination already exists: {name}{suffix}")));
        }
        self.download_checked(&file.url, &dest, Algo::Sha512, sha512_of(file), name).await?;
        if dest != file_path {
            match std::fs::remove_file(file_path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(ContentError::io(&e, file_path)),
            }
        }
        eprintln!("[modrinth] atualizado {old} para {name}{suffix}");
        Ok(format!("{name}{suffix}"))
    }
}
```

Em `crates/launcher-core/src/modrinth/mod.rs`, logo abaixo de `pub(crate) mod fake;`: `pub mod install;`

Run: `cargo test -p launcher-core --lib modrinth::install`
Expected: 14 passed.

- [ ] **Step 3: Testes da instalação pelo CurseForge**

Criar `crates/launcher-core/src/curseforge/install.rs` só com os testes (portados de `test/curseforge.test.js`):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::curseforge::fake;
    use std::fs;

    fn target() -> Target {
        Target { game_version: "26.3".into(), loader: Some("fabric".into()) }
    }

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn cf(fake: &fake::Fake) -> CurseForge {
        CurseForge::with_api("test", &fake.api(), Some(fake.base())).unwrap()
    }

    /// O download vai direto ao link do arquivo: a API da Modrinth não é chamada.
    fn downloader() -> Modrinth {
        Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap()
    }

    #[tokio::test]
    async fn install_downloads_the_required_dependency_then_the_mod() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let written = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert_eq!(written, ["lib-cf-1.0.jar", "mapa-cf-1.0.jar"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/mapa-cf-1.0.jar")).unwrap(), "mapa cf 1.0");
        assert!(!dir.path().join("resourcepacks").exists(), "dependência opcional não entra");
    }

    #[tokio::test]
    async fn a_dependency_the_pack_has_by_slug_is_not_downloaded() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let written = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &set(&["slug:cf-lib"])).await.unwrap();
        assert_eq!(written, ["mapa-cf-1.0.jar"]);
    }

    #[tokio::test]
    async fn blocked_dependency_blocks_everything() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &set(&["cf-lib"]), &none()).await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::Blocked { title: "Lib CF".into(), dependency: true }, Source::CurseForge));
        assert!(!dir.path().join("mods").exists());
    }

    #[tokio::test]
    async fn author_only_download_gives_the_project_page() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:102", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::NoDownload { title: "Fechado CF".into(), url: Some("https://www.curseforge.com/minecraft/mc-mods/cf-fechado".into()) });
    }

    #[tokio::test]
    async fn no_file_for_the_server_version() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        let err = cf(&fake).install(&downloader(), "cf:105", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!(err.code, Code::NoCompatibleVersion { title: "Velho CF".into() });
    }

    #[tokio::test]
    async fn resource_pack_goes_to_its_folder() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        cf(&fake).install(&downloader(), "cf:104", &target(), dir.path(), &none(), &none(), &none()).await.unwrap();
        assert!(dir.path().join("resourcepacks/pacote-cf-1.0.zip").is_file());
    }

    #[tokio::test]
    async fn existing_destination_is_refused_before_any_download() {
        let fake = fake::start();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("mods")).unwrap();
        fs::write(dir.path().join("mods/mapa-cf-1.0.jar"), "ja existe").unwrap();
        let err = cf(&fake).install(&downloader(), "cf:100", &target(), dir.path(), &none(), &none(), &none()).await.unwrap_err();
        assert_eq!((err.code, err.source), (Code::DestinationExists, Source::CurseForge));
        assert!(fake.requests().iter().all(|r| !r.path.starts_with("/files/")));
    }
}
```

- [ ] **Step 4: Implementar a instalação pelo CurseForge**

No começo de `crates/launcher-core/src/curseforge/install.rs`, antes dos testes:

```rust
//! Instalar pelo CurseForge (`curseforge.js:322-388`). O download usa o `download_checked` da Modrinth, como na 5.x.

use super::{cf_id_of, err, expected_hash, is_blocked, is_known, kind_of, mod_id_of, required_dependencies, to_id, CfFile, CurseForge};
use crate::modrinth::{safe_file_name, Modrinth, Target};
use crate::profile_content::{folder, Code, ContentError, Kind, Source};
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

#[derive(Clone, Debug)]
pub struct CfStep {
    pub project: Value,
    pub file: CfFile,
    pub url: String,
    pub kind: Kind,
}

struct Walk<'a> {
    target: &'a Target,
    installed: &'a HashSet<String>,
    blocked: &'a HashSet<String>,
    pack: &'a HashSet<String>,
    seen: HashSet<u64>,
    plan: Vec<CfStep>,
}

type Boxed<'a> = Pin<Box<dyn Future<Output = Result<(), ContentError>> + Send + 'a>>;

impl CurseForge {
    /// Como a Modrinth, com duas diferenças da 5.x: o repetido sai pelo id antes de buscar, e `installed`/`pack`
    /// também comparam o `slug:` (vale entre as duas fontes). O link é conferido antes das dependências.
    pub async fn resolve_install(
        &self,
        project_id: &str,
        target: &Target,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<CfStep>, ContentError> {
        let root = mod_id_of(project_id)?;
        let mut w = Walk { target, installed, blocked, pack, seen: HashSet::new(), plan: Vec::new() };
        self.walk(root, false, &mut w).await?;
        Ok(w.plan)
    }

    fn walk<'a, 'b: 'a>(&'a self, mod_id: u64, dependency: bool, w: &'a mut Walk<'b>) -> Boxed<'a> {
        Box::pin(async move {
            if !w.seen.insert(mod_id) {
                return Ok(());
            }
            let project = self.project(&to_id(mod_id)).await?;
            let title = project["name"].as_str().unwrap_or_default().to_string();
            if is_blocked(w.blocked, &project) {
                return Err(err(Code::Blocked { title: title.clone(), dependency }, format!("{title} is blocked")));
            }
            if is_known(w.pack, &project) || is_known(w.installed, &project) {
                if dependency {
                    return Ok(());
                }
                return Err(err(Code::AlreadyInstalled { title: title.clone() }, format!("{title} is already installed")));
            }
            let Some(kind) = kind_of(&project) else {
                return Err(err(Code::UnsupportedType, format!("{title} has an unsupported content type")));
            };
            let Some(file) = self.compatible_file(&cf_id_of(&project), kind, w.target).await? else {
                return Err(err(Code::NoCompatibleVersion { title: title.clone() }, format!("{title} has no compatible version")));
            };
            let url = self.checked_url(&file, &project)?;
            let deps: Vec<u64> = required_dependencies(&file).collect();
            for dep in deps {
                self.walk(dep, true, w).await?;
            }
            w.plan.push(CfStep { project, file, url, kind });
            Ok(())
        })
    }

    /// Igual à Modrinth: nomes, hashes e destinos conferidos antes de baixar; falha no meio apaga o que foi escrito.
    #[allow(clippy::too_many_arguments)]
    pub async fn install(
        &self,
        downloader: &Modrinth,
        project_id: &str,
        target: &Target,
        game_dir: &Path,
        installed: &HashSet<String>,
        blocked: &HashSet<String>,
        pack: &HashSet<String>,
    ) -> Result<Vec<String>, ContentError> {
        let cf = |e: ContentError| e.with_source(Source::CurseForge);
        let plan = self.resolve_install(project_id, target, installed, blocked, pack).await?;
        let mut steps = Vec::new();
        for s in &plan {
            let name = safe_file_name(s.file.file_name.as_deref(), s.kind).map_err(cf)?.to_string();
            let (algo, hash) = expected_hash(&s.file)?;
            steps.push((s, folder(game_dir, s.kind).join(&name), name, algo, hash));
        }
        if let Some((_, _, name, _, _)) = steps.iter().find(|(_, dest, ..)| dest.exists()) {
            return Err(err(Code::DestinationExists, format!("Destination already exists: {name}")));
        }
        let mut written = Vec::new();
        for (s, dest, name, algo, hash) in &steps {
            if let Err(e) = downloader.download_checked(&s.url, dest, *algo, hash, name).await {
                for w in &written {
                    let _ = std::fs::remove_file(w);
                }
                return Err(cf(e));
            }
            written.push(dest.clone());
            eprintln!("[curseforge] instalado {} {} ({name})", s.project["slug"].as_str().unwrap_or_default(), s.file.display_name);
        }
        Ok(steps.into_iter().map(|(_, _, name, _, _)| name).collect())
    }
}
```

Tudo do `use` vem do `mod.rs` da Task 3. `cf_id_of` e `err` são privados lá, e um módulo filho enxerga os itens privados do pai.

Em `crates/launcher-core/src/curseforge/mod.rs`, logo abaixo de `pub(crate) mod fake;`: `pub mod install;`. Se a Task 3 deixou `#[allow(dead_code)]` em `required_dependencies`, tirar agora.

Run: `cargo test -p launcher-core --lib curseforge::install`
Expected: 7 passed.

- [ ] **Step 5: Testes de `describe.rs`**

Criar `crates/launcher-core/src/profile_content/describe.rs` só com os testes (portados de `contentmanager.test.js` 9 a 12 e de `modrinth.test.js`, `getModpackProjects`):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::curseforge::fake as cf_fake;
    use crate::distro::Distribution;
    use crate::download::hash::hex_of;
    use crate::modrinth::fake as mr_fake;
    use crate::profile_content::tests::game;
    use serde_json::json;
    use std::fs;

    fn mr(fake: &mr_fake::Fake) -> Modrinth {
        Modrinth::with_api("test", &fake.api()).unwrap()
    }

    /// CurseForge fora do ar: o que depende dele é engolido.
    fn cf_down() -> CurseForge {
        CurseForge::with_api("test", &crate::testserver::dead_base(), None).unwrap()
    }

    fn forge() -> Target {
        Target { game_version: "1.20.1".into(), loader: Some("forge".into()) }
    }

    /// A versão da Modrinth falsa que serve `name` com o sha512 certo.
    fn serving(fake: &mr_fake::Fake, name: &str) -> Version {
        serde_json::from_value(json!({
            "id": "v", "project_id": "P", "version_number": "1.0",
            "files": [{ "url": format!("{}/files/{name}", fake.base()), "filename": name, "primary": true,
                        "hashes": { "sha512": hex_of(Algo::Sha512, mr_fake::content(name).unwrap().as_bytes()) } }]
        }))
        .unwrap()
    }

    fn sorted(set: HashSet<String>) -> Vec<String> {
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    }

    #[tokio::test]
    async fn describe_joins_modrinth_data_and_keeps_unknown_files() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0"), ("mods/caseiro.jar.disabled", "feito em casa")]);
        let files = describe(&mr(&fake), &cf_down(), dir.path(), Kind::Mod).await.unwrap();
        let iris = files.iter().find(|f| f.file.file_name == "iris-1.0.jar").unwrap();
        assert_eq!(iris.project.as_ref().unwrap().title, "Iris");
        assert_eq!(iris.version.as_ref().unwrap().number, "1.0");
        let home = files.iter().find(|f| f.file.file_name == "caseiro.jar.disabled").unwrap();
        assert_eq!((home.project.as_ref(), home.title()), (None, "caseiro".to_string()));
    }

    #[tokio::test]
    async fn describe_asks_curseforge_for_what_modrinth_does_not_know() {
        let (mf, cf) = (mr_fake::start(), cf_fake::start());
        let dir = game(&[("mods/lib.jar", "lib cf 1.0")]);
        let curse = CurseForge::with_api("test", &cf.api(), None).unwrap();
        let files = describe(&mr(&mf), &curse, dir.path(), Kind::Mod).await.unwrap();
        let p = files[0].project.clone().unwrap();
        assert_eq!((p.id.as_str(), p.title.as_str(), p.icon_url.as_deref()), ("cf:101", "Lib CF", Some("https://media.forgecdn.net/cf-lib.png")));
        assert_eq!(files[0].version, Some(VersionRef { id: "1010".into(), number: "lib-cf-1.0.jar".into() }));
    }

    #[tokio::test]
    async fn describe_without_any_network_still_lists() {
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let files = describe(&down, &cf_down(), dir.path(), Kind::Mod).await.unwrap();
        assert_eq!((files.len(), files[0].project.as_ref()), (1, None));
    }

    #[tokio::test]
    async fn list_with_updates_attaches_newer_modrinth_versions_only_with_a_loader() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/iris-1.0.jar", "iris 1.0")]);
        let listed = list_with_updates(&mr(&fake), &cf_down(), dir.path(), Kind::Mod, &forge()).await.unwrap();
        assert_eq!(listed[0].update.as_ref().unwrap().version_number, "2.0");
        let vanilla = Target { game_version: "1.20.1".into(), loader: None };
        let listed = list_with_updates(&mr(&fake), &cf_down(), dir.path(), Kind::Mod, &vanilla).await.unwrap();
        assert!(listed[0].update.is_none());
    }

    #[tokio::test]
    async fn update_file_keeps_the_pack_enabled_and_the_shader_active_with_the_new_name() {
        let fake = mr_fake::start();
        let m = mr(&fake);
        let dir = game(&[("resourcepacks/pacote-0.9.zip", "antigo"), ("shaderpacks/sombra-0.9.zip", "antigo")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-0.9.zip", true).unwrap();
        set_enabled(dir.path(), Kind::Shader, "sombra-0.9.zip", true).unwrap();
        assert_eq!(update_file(&m, dir.path(), Kind::ResourcePack, "pacote-0.9.zip", &serving(&fake, "pacote-1.0.zip")).await.unwrap(), "pacote-1.0.zip");
        assert_eq!(enabled_resource_packs(dir.path()).unwrap(), ["pacote-1.0.zip"]);
        assert_eq!(update_file(&m, dir.path(), Kind::Shader, "sombra-0.9.zip", &serving(&fake, "sombra-1.0.zip")).await.unwrap(), "sombra-1.0.zip");
        assert_eq!(active_shader(dir.path()).unwrap().as_deref(), Some("sombra-1.0.zip"));
    }

    #[tokio::test]
    async fn update_file_destination_exists_keeps_the_enabled_state() {
        let fake = mr_fake::start();
        let dir = game(&[("resourcepacks/pacote-0.9.zip", "antigo"), ("resourcepacks/pacote-1.0.zip", "ja existe")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-0.9.zip", true).unwrap();
        let err = update_file(&mr(&fake), dir.path(), Kind::ResourcePack, "pacote-0.9.zip", &serving(&fake, "pacote-1.0.zip")).await.unwrap_err();
        assert_eq!(err.code, Code::DestinationExists);
        assert_eq!(enabled_resource_packs(dir.path()).unwrap(), ["pacote-0.9.zip"]);
        assert_eq!(fs::read_to_string(dir.path().join("resourcepacks/pacote-1.0.zip")).unwrap(), "ja existe");
    }

    #[tokio::test]
    async fn installed_projects_look_at_every_type_enabled_or_not() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/mapa-1.0.jar.disabled", "mapa 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0")]);
        let got = installed_projects(&mr(&fake), &cf_down(), dir.path()).await.unwrap();
        assert_eq!(sorted(got), ["AAAAAAAA", "CCCCCCCC", "DDDDDDDD", "slug:mapa", "slug:pacote", "slug:sodium"]);
    }

    #[tokio::test]
    async fn installed_projects_fail_without_modrinth_like_5x() {
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        assert!(installed_projects(&down, &cf_down(), dir.path()).await.is_err());
    }

    fn pack_server(fake: &mr_fake::Fake, id: &str, md5: &str) -> Distribution {
        Distribution::parse(json!({ "servers": [{
            "id": id, "version": "1", "minecraftVersion": "1.20.1",
            "modules": [
                { "id": "x:sodium:1", "type": "FabricMod", "artifact": { "url": format!("{}/files/sodium-1.0.jar", fake.base()), "MD5": md5, "path": "sodium.jar" } },
                { "id": "x:caixa:1", "type": "Fabric", "artifact": { "url": "x", "path": "caixa.jar" }, "subModules": [
                    { "id": "x:iris:1", "type": "FabricMod", "artifact": { "url": format!("{}/files/iris-1.0.jar", fake.base()), "MD5": md5, "path": "iris.jar" } }
                ] }
            ]
        }] }))
        .unwrap()
    }

    #[tokio::test]
    async fn modpack_projects_are_not_cached_while_a_pack_mod_is_missing() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let d = pack_server(&fake, "teste-cache", "");
        let fabric = common.path().join("mods/fabric");
        fs::create_dir_all(&fabric).unwrap();
        fs::write(fabric.join("sodium.jar"), "sodium 1.0").unwrap();
        let cache = PackCache::default();
        let s = d.server("teste-cache").unwrap();
        let first = modpack_projects(&mr(&fake), &cf_down(), s, common.path(), game_dir.path(), false, &cache).await.unwrap();
        assert_eq!(sorted(first), ["AAAAAAAA", "slug:sodium"]);
        fs::write(fabric.join("iris.jar"), "iris 1.0").unwrap();
        let second = modpack_projects(&mr(&fake), &cf_down(), s, common.path(), game_dir.path(), false, &cache).await.unwrap();
        assert_eq!(sorted(second), ["AAAAAAAA", "BBBBBBBB", "slug:iris", "slug:sodium"]);
    }

    #[tokio::test]
    async fn modpack_projects_with_download_fetch_missing_pack_mods_checked_by_md5() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let fabric = common.path().join("mods/fabric");
        fs::create_dir_all(&fabric).unwrap();
        fs::write(fabric.join("iris.jar"), "iris 1.0").unwrap();
        let md5 = hex_of(Algo::Md5, b"sodium 1.0");
        let d = pack_server(&fake, "teste-download", &md5);
        let got = modpack_projects(&mr(&fake), &cf_down(), d.server("teste-download").unwrap(), common.path(), game_dir.path(), true, &PackCache::default()).await.unwrap();
        assert_eq!(sorted(got), ["AAAAAAAA", "BBBBBBBB", "slug:iris", "slug:sodium"]);
        assert_eq!(fs::read_to_string(fabric.join("sodium.jar")).unwrap(), "sodium 1.0");
    }

    #[tokio::test]
    async fn modpack_projects_refuse_a_pack_mod_with_the_wrong_md5() {
        let fake = mr_fake::start();
        let common = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let d = pack_server(&fake, "teste-md5", &"0".repeat(32));
        let err = modpack_projects(&mr(&fake), &cf_down(), d.server("teste-md5").unwrap(), common.path(), game_dir.path(), true, &PackCache::default()).await.unwrap_err();
        assert_eq!(err.code, Code::HashMismatch);
        assert!(!common.path().join("mods/fabric/sodium.jar").exists());
    }
}
```

Para `game` ser visto daqui, o `mod tests` da Task 1 passa a ser `pub(crate) mod tests` em `profile_content/mod.rs` (`game` já é `pub(crate)`).

- [ ] **Step 6: Rodar e ver falhar**

Run: `cargo test -p launcher-core --lib profile_content::describe`
Expected: erro de compilação (`describe`, `PackCache`... não existem).

- [ ] **Step 7: Implementar `describe.rs`**

No começo de `crates/launcher-core/src/profile_content/describe.rs`, antes dos testes:

```rust
//! A parte com rede da aba de conteúdo (`contentmanager.js:205-325`): reconhecer os arquivos na Modrinth e no
//! CurseForge, achar atualizações, e saber o que o perfil e o modpack já têm.

use super::{active_shader, enabled_resource_packs, folder, list_files, one_name, set_active_shader, set_enabled_resource_packs, Code, ContentError, Kind, LocalFile};
use crate::curseforge::{self, CurseForge};
use crate::distro::files::local_path;
use crate::distro::{Module, Server};
use crate::download::hash::Algo;
use crate::modrinth::{Modrinth, Project, Target, Version};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRef {
    /// Id da Modrinth ou `cf:<id>`.
    pub id: String,
    pub slug: String,
    pub title: String,
    pub icon_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionRef {
    pub id: String,
    pub number: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Described {
    pub file: LocalFile,
    pub project: Option<ProjectRef>,
    pub version: Option<VersionRef>,
}

impl Described {
    /// O título da 5.x: o do projeto, senão o nome sem `.disabled` e sem `.jar`/`.zip`.
    pub fn title(&self) -> String {
        if let Some(p) = &self.project {
            return p.title.clone();
        }
        let n = self.file.file_name.strip_suffix(super::DISABLED).unwrap_or(&self.file.file_name);
        n.strip_suffix(".jar").or_else(|| n.strip_suffix(".zip")).unwrap_or(n).to_string()
    }
}

fn io_err(e: io::Error, what: &Path) -> ContentError {
    ContentError::io(&e, what)
}

/// Todos os arquivos dos três tipos, ligados ou não.
pub fn list_all(game_dir: &Path) -> Result<Vec<LocalFile>, ContentError> {
    let mut all = Vec::new();
    for kind in Kind::ALL {
        all.extend(list_files(game_dir, kind).map_err(|e| io_err(e, &folder(game_dir, kind)))?);
    }
    Ok(all)
}

/// Versões reconhecidas pela Modrinth e os projetos delas, por id.
pub(crate) async fn modrinth_projects(m: &Modrinth, paths: &[PathBuf]) -> Result<(HashMap<PathBuf, Version>, HashMap<String, Project>), ContentError> {
    let versions = m.identify_files(paths).await?;
    let mut ids: Vec<String> = Vec::new();
    for v in versions.values() {
        if !ids.contains(&v.project_id) {
            ids.push(v.project_id.clone());
        }
    }
    let by_id = m.projects(&ids).await?.into_iter().map(|p| (p.id.clone(), p)).collect();
    Ok((versions, by_id))
}

/// `list_files` com os dados da Modrinth e, para o que ela não conhece, do CurseForge. Funciona sem rede: cada fonte
/// que falha só deixa os arquivos sem projeto.
pub async fn describe(m: &Modrinth, cf: &CurseForge, game_dir: &Path, kind: Kind) -> Result<Vec<Described>, ContentError> {
    let files = list_files(game_dir, kind).map_err(|e| io_err(e, &folder(game_dir, kind)))?;
    let mut out: Vec<Described> = files.into_iter().map(|file| Described { file, project: None, version: None }).collect();
    if out.is_empty() {
        return Ok(out);
    }
    let paths: Vec<PathBuf> = out.iter().map(|d| d.file.path.clone()).collect();
    match modrinth_projects(m, &paths).await {
        Ok((versions, by_id)) => {
            for d in &mut out {
                let Some(v) = versions.get(&d.file.path) else { continue };
                let Some(p) = by_id.get(&v.project_id) else { continue };
                d.project = Some(ProjectRef {
                    id: p.id.clone(),
                    slug: p.slug.clone(),
                    title: p.title.clone(),
                    icon_url: p.rest.get("icon_url").and_then(|i| i.as_str()).map(str::to_string),
                });
                d.version = Some(VersionRef { id: v.id.clone(), number: v.version_number.clone() });
            }
        }
        Err(e) => eprintln!("[conteudo] a Modrinth não descreveu o conteúdo: {e}"),
    }
    let rest: Vec<PathBuf> = out.iter().filter(|d| d.project.is_none()).map(|d| d.file.path.clone()).collect();
    if !rest.is_empty() {
        match cf.identify_files(&rest).await {
            Ok(found) => {
                for d in out.iter_mut().filter(|d| d.project.is_none()) {
                    let Some(x) = found.get(&d.file.path) else { continue };
                    d.project = Some(ProjectRef {
                        id: curseforge::to_id(x.project["id"].as_u64().unwrap_or_default()),
                        slug: x.project["slug"].as_str().unwrap_or_default().to_string(),
                        title: x.project["name"].as_str().unwrap_or_default().to_string(),
                        icon_url: x.project["logo"]["thumbnailUrl"].as_str().map(str::to_string),
                    });
                    d.version = Some(VersionRef { id: x.file.id.to_string(), number: x.file.display_name.clone() });
                }
            }
            Err(e) => eprintln!("[conteudo] o CurseForge não descreveu o conteúdo: {e}"),
        }
    }
    Ok(out)
}

/// Um item da aba de conteúdo, com a versão nova da Modrinth quando há.
#[derive(Clone, Debug)]
pub struct Listed {
    pub described: Described,
    pub update: Option<Version>,
}

/// O `listContent` da 5.x: `describe` e as atualizações dos arquivos que a Modrinth reconheceu (mod no vanilla não
/// procura). Sem Modrinth, a lista vem sem atualizações.
pub async fn list_with_updates(m: &Modrinth, cf: &CurseForge, game_dir: &Path, kind: Kind, target: &Target) -> Result<Vec<Listed>, ContentError> {
    let files = describe(m, cf, game_dir, kind).await?;
    let recognised: Vec<(PathBuf, Kind)> =
        files.iter().filter(|d| d.project.as_ref().is_some_and(|p| !curseforge::is_id(&p.id))).map(|d| (d.file.path.clone(), kind)).collect();
    let mut updates = HashMap::new();
    if !recognised.is_empty() && !(kind == Kind::Mod && target.loader.is_none()) {
        updates = m.check_updates(&recognised, target).await.unwrap_or_default();
    }
    Ok(files.into_iter().map(|d| Listed { update: updates.remove(&d.file.path), described: d }).collect())
}

/// Ids de projeto de tudo que está no perfil, ligado ou não: ids da Modrinth, `slug:<slug>` de cada um e `cf:<id>`
/// do que só o CurseForge conhece. Como na 5.x, a Modrinth fora do ar faz falhar; o resto é engolido.
pub async fn installed_projects(m: &Modrinth, cf: &CurseForge, game_dir: &Path) -> Result<HashSet<String>, ContentError> {
    let files: Vec<PathBuf> = list_all(game_dir)?.into_iter().map(|f| f.path).collect();
    let versions = m.identify_files(&files).await?;
    let mut ids: HashSet<String> = versions.values().map(|v| v.project_id.clone()).collect();
    let list: Vec<String> = ids.iter().cloned().collect();
    match m.projects(&list).await {
        Ok(projects) => {
            ids.extend(projects.iter().map(|p| format!("slug:{}", p.slug.to_lowercase())));
            let rest: Vec<PathBuf> = files.iter().filter(|f| !versions.contains_key(*f)).cloned().collect();
            match cf.project_ids(&rest).await {
                Ok(more) => ids.extend(more),
                Err(e) => eprintln!("[conteudo] o CurseForge não identificou o conteúdo: {e}"),
            }
        }
        Err(e) => eprintln!("[conteudo] o CurseForge não identificou o conteúdo: {e}"),
    }
    Ok(ids)
}

/// Atualiza um arquivo pela Modrinth e mantém o pack ligado e o shader ativo com o nome novo. Devolve o nome novo.
pub async fn update_file(m: &Modrinth, game_dir: &Path, kind: Kind, file_name: &str, version: &Version) -> Result<String, ContentError> {
    let file_name = one_name(file_name)?;
    let packs = if kind == Kind::ResourcePack { enabled_resource_packs(game_dir).map_err(|e| io_err(e, game_dir))? } else { Vec::new() };
    let was_active = kind == Kind::Shader && active_shader(game_dir).map_err(|e| io_err(e, game_dir))?.as_deref() == Some(file_name);
    let next = m.update(&folder(game_dir, kind).join(file_name), version, kind).await?;
    if packs.iter().any(|n| n == file_name) {
        let renamed: Vec<String> = packs.iter().map(|n| if n == file_name { next.clone() } else { n.clone() }).collect();
        set_enabled_resource_packs(game_dir, &renamed).map_err(|e| io_err(e, game_dir))?;
    }
    if was_active {
        set_active_shader(game_dir, Some(&next)).map_err(|e| io_err(e, game_dir))?;
    }
    Ok(next)
}

/// Os projetos dos mods do modpack, por `servidor@versão da distribuição`. Uma por processo, na casca.
#[derive(Default)]
pub struct PackCache(Mutex<HashMap<String, HashSet<String>>>);

fn pack_mods<'a>(modules: &'a [Module], out: &mut Vec<&'a Module>) {
    for m in modules {
        if m.kind == "ForgeMod" || m.kind == "FabricMod" {
            out.push(m);
        }
        pack_mods(&m.sub_modules, out);
    }
}

/// O `getModpackProjects` da 5.x: ids da Modrinth, `slug:` e `cf:` dos mods que o modpack já traz (instalar de novo
/// carregaria o mesmo mod duas vezes). Com `download`, os mods do pack que faltam no disco são baixados antes
/// (conferidos pelo MD5 da distribuição). Só fica no cache quando nenhum faltava.
pub async fn modpack_projects(
    m: &Modrinth,
    cf: &CurseForge,
    server: &Server,
    common: &Path,
    game_dir: &Path,
    download: bool,
    cache: &PackCache,
) -> Result<HashSet<String>, ContentError> {
    let key = format!("{}@{}", server.id(), server.raw["version"].as_str().unwrap_or_default());
    if let Some(hit) = cache.0.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return Ok(hit.clone());
    }
    let mut mods = Vec::new();
    pack_mods(&server.modules, &mut mods);
    let (mut files, mut missing) = (Vec::new(), Vec::new());
    for md in mods {
        let Some(p) = local_path(md, common, game_dir) else { continue };
        if p.exists() {
            files.push(p);
        } else {
            missing.push((md, p));
        }
    }
    if download {
        for (md, p) in missing.drain(..) {
            let Some(a) = &md.artifact else {
                return Err(ContentError::new(Code::Unavailable, format!("{}: no artifact url", md.id)));
            };
            let label = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            m.download_checked(&a.url, &p, Algo::Md5, a.md5.as_deref().unwrap_or(""), &label).await?;
            files.push(p);
        }
    }
    let (versions, by_id) = modrinth_projects(m, &files).await?;
    let mut set: HashSet<String> = versions.values().map(|v| v.project_id.clone()).collect();
    set.extend(by_id.values().map(|p| format!("slug:{}", p.slug.to_lowercase())));
    let unknown: Vec<PathBuf> = files.iter().filter(|f| !versions.contains_key(*f)).cloned().collect();
    match cf.project_ids(&unknown).await {
        Ok(more) => set.extend(more),
        Err(e) => eprintln!("[conteudo] o modpack não foi identificado fora da Modrinth: {e}"),
    }
    if missing.is_empty() {
        cache.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key, set.clone());
    }
    Ok(set)
}
```

Em `profile_content/mod.rs`:
- `pub mod describe;` abaixo de `pub mod error;`;
- `fn one_name` e `fn set_enabled_resource_packs` continuam privados (o filho enxerga);
- `#[cfg(test)] mod tests` vira `#[cfg(test)] pub(crate) mod tests`.

No `installed_projects`, a primeira mensagem de erro diz "CurseForge" mesmo quando quem falhou foi o `projects` da Modrinth: é o texto do log da 5.x, que cobre os dois no mesmo `try`.

- [ ] **Step 8: Rodar e ver passar**

Run: `cargo test -p launcher-core --lib profile_content`
Expected: 29 passed (18 da Task 1 e 11 de `describe`).

Run: `cargo test -p launcher-core --lib`
Expected: tudo passa.

Run: `cargo clippy -p launcher-core --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 9: Commit**

```bash
git add crates/launcher-core/src/modrinth crates/launcher-core/src/curseforge crates/launcher-core/src/profile_content
git commit -m "feat(core): instalar, atualizar e reconhecer o conteúdo do perfil (Modrinth e CurseForge)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 5: lista de bloqueio da staff no Jogar e no Verificar

Porta o `findBlocked` (`contentmanager.js:333-369`) e o `disableBlockedContent` (`launchservice.js:263-283`). A 5.x chama esse passo dentro do `prepareFiles` (`launchservice.js:366`): roda no Jogar e no Verificar, depois do `disableModsOnVersionChange` e antes do conteúdo assinado.

Regras da 5.x mantidas:
- Só arquivos ligados. A Modrinth reconhece primeiro; o que sobrar vai para o CurseForge.
- Cópias com o mesmo conteúdo aparecem todas.
- Se a Modrinth falhar, a conferência inteira é pulada (fail-open). Falha do CurseForge é engolida.
- Cada item é desligado com `set_enabled(false)`. Falha num item vai para o log e o resto continua.
- O jogador só recebe o aviso quando algo foi desligado (`onBlocked`).

**Files:**
- Modify: `crates/launcher-core/src/profile_content/describe.rs` (`BlockedItem`, `find_blocked`, `disable_blocked`)
- Modify: `crates/launcher-core/src/prepare.rs` (`Sources`, `Job.sources`, `Report.blocked`, o passo)
- Modify: `src-tauri/src/commands.rs` (`AppState.modrinth`, `AppState.curseforge`)
- Modify: `src-tauri/src/main.rs` (criar os dois clientes)
- Modify: `src-tauri/src/play.rs` (`PlayEvent::Blocked`, `Job.sources`)
- Modify: `ui/src/backend/tauri.ts` (evento `blocked` → `onBlocked`)

- [ ] **Step 1: Testes de `find_blocked` e `disable_blocked`**

Dentro do `mod tests` de `crates/launcher-core/src/profile_content/describe.rs`, acrescentar (portados de `contentmanager.test.js` 12 e 13):

```rust
    fn kinds(items: &[BlockedItem]) -> Vec<(Kind, String, String)> {
        let mut v: Vec<(Kind, String, String)> = items.iter().map(|b| (b.kind, b.file_name.clone(), b.title.clone())).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        v
    }

    #[tokio::test]
    async fn find_blocked_looks_at_every_type_but_only_enabled_files() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/mapa-1.0.jar.disabled", "mapa 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-1.0.zip", true).unwrap();
        let list: HashSet<String> = ["sodium", "mapa", "pacote"].iter().map(|s| s.to_string()).collect();
        let found = find_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await.unwrap();
        assert_eq!(kinds(&found), [
            (Kind::ResourcePack, "pacote-1.0.zip".to_string(), "Pacote".to_string()),
            (Kind::Mod, "sodium-1.0.jar".to_string(), "Sodium".to_string()),
        ]);
    }

    #[tokio::test]
    async fn two_identical_blocked_files_are_both_reported() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("mods/sodium-copia.jar", "sodium 1.0")]);
        let list: HashSet<String> = ["sodium".to_string()].into();
        let found = find_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await.unwrap();
        let mut names: Vec<String> = found.into_iter().map(|b| b.file_name).collect();
        names.sort();
        assert_eq!(names, ["sodium-1.0.jar", "sodium-copia.jar"]);
    }

    #[tokio::test]
    async fn empty_list_asks_nobody() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        assert!(find_blocked(&mr(&fake), &cf_down(), dir.path(), &HashSet::new()).await.unwrap().is_empty());
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn curseforge_files_are_checked_by_id_or_slug() {
        let (mf, cf) = (mr_fake::start(), cf_fake::start());
        let dir = game(&[("mods/lib.jar", "lib cf 1.0")]);
        let curse = CurseForge::with_api("test", &cf.api(), None).unwrap();
        for entry in ["cf:101", "cf-lib"] {
            let list: HashSet<String> = [entry.to_string()].into();
            let found = find_blocked(&mr(&mf), &curse, dir.path(), &list).await.unwrap();
            assert_eq!(kinds(&found), [(Kind::Mod, "lib.jar".to_string(), "Lib CF".to_string())], "{entry}");
        }
    }

    #[tokio::test]
    async fn disable_blocked_turns_them_off_and_reports_them() {
        let fake = mr_fake::start();
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("resourcepacks/pacote-1.0.zip", "pacote 1.0"), ("mods/iris-1.0.jar", "iris 1.0")]);
        set_enabled(dir.path(), Kind::ResourcePack, "pacote-1.0.zip", true).unwrap();
        let list: HashSet<String> = ["sodium".to_string(), "pacote".to_string()].into();
        let off = disable_blocked(&mr(&fake), &cf_down(), dir.path(), &list).await;
        assert_eq!(off.len(), 2);
        assert!(dir.path().join("mods/sodium-1.0.jar.disabled").exists());
        assert!(dir.path().join("mods/iris-1.0.jar").exists());
        assert!(enabled_resource_packs(dir.path()).unwrap().is_empty());
    }

    #[tokio::test]
    async fn disable_blocked_skips_everything_when_modrinth_is_down_like_5x() {
        let dir = game(&[("mods/sodium-1.0.jar", "sodium 1.0")]);
        let down = Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap();
        let list: HashSet<String> = ["sodium".to_string()].into();
        assert!(disable_blocked(&down, &cf_down(), dir.path(), &list).await.is_empty());
        assert!(dir.path().join("mods/sodium-1.0.jar").exists());
    }
```

Run: `cargo test -p launcher-core --lib profile_content::describe`
Expected: erro de compilação (`find_blocked`, `BlockedItem`... não existem).

- [ ] **Step 2: Implementar `find_blocked` e `disable_blocked`**

Em `describe.rs`, antes do `mod tests`:
- trocar o `use super::{...}` do topo para incluir `set_enabled`;
- acrescentar `use serde::Serialize;`;
- acrescentar:

```rust
/// Um arquivo ligado cujo projeto a staff proibiu.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BlockedItem {
    pub file_name: String,
    pub kind: Kind,
    pub title: String,
}

/// Arquivos ligados de projetos proibidos. O que nenhuma das fontes reconhece não tem como ser conferido e fica.
/// A Modrinth fora do ar faz falhar (quem chama decide); o CurseForge fora do ar só deixa os dele sem conferir.
pub async fn find_blocked(m: &Modrinth, cf: &CurseForge, game_dir: &Path, blocklist: &HashSet<String>) -> Result<Vec<BlockedItem>, ContentError> {
    if blocklist.is_empty() {
        return Ok(Vec::new());
    }
    let files: Vec<LocalFile> = list_all(game_dir)?.into_iter().filter(|f| f.enabled).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let paths: Vec<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
    let (versions, by_id) = modrinth_projects(m, &paths).await?;
    let mut found = Vec::new();
    for f in &files {
        let Some(p) = versions.get(&f.path).and_then(|v| by_id.get(&v.project_id)) else { continue };
        if crate::modrinth::is_blocked(blocklist, Some(p.id.as_str()), Some(p.slug.as_str())) {
            found.push(BlockedItem { file_name: f.file_name.clone(), kind: f.kind, title: p.title.clone() });
        }
    }
    let rest: Vec<&LocalFile> = files.iter().filter(|f| !versions.contains_key(&f.path)).collect();
    if !rest.is_empty() {
        let paths: Vec<PathBuf> = rest.iter().map(|f| f.path.clone()).collect();
        match cf.identify_files(&paths).await {
            Ok(cf_found) => {
                for f in rest {
                    let Some(x) = cf_found.get(&f.path) else { continue };
                    if curseforge::is_blocked(blocklist, &x.project) {
                        found.push(BlockedItem { file_name: f.file_name.clone(), kind: f.kind, title: x.project["name"].as_str().unwrap_or_default().to_string() });
                    }
                }
            }
            Err(e) => eprintln!("[conteudo] o CurseForge não conferiu o conteúdo: {e}"),
        }
    }
    Ok(found)
}

/// O `disableBlockedContent` da 5.x: desliga o que `find_blocked` achar e devolve o que conseguiu desligar.
/// Sem Modrinth, a conferência é pulada inteira (fail-open, como a 5.x).
pub async fn disable_blocked(m: &Modrinth, cf: &CurseForge, game_dir: &Path, blocklist: &HashSet<String>) -> Vec<BlockedItem> {
    let found = match find_blocked(m, cf, game_dir, blocklist).await {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[conteudo] não deu para conferir o conteúdo contra a lista de bloqueio: {e}");
            return Vec::new();
        }
    };
    let mut disabled = Vec::new();
    for item in found {
        match set_enabled(game_dir, item.kind, &item.file_name, false) {
            Ok(_) => disabled.push(item),
            Err(e) => eprintln!("[conteudo] não desligou {} proibido: {e}", item.file_name),
        }
    }
    disabled
}
```

Uma diferença de forma, sem mudar o resultado: a 5.x só chama `getProjects` quando a Modrinth reconheceu algum arquivo. O `projects` do Rust já não faz pedido com a lista vazia.

Run: `cargo test -p launcher-core --lib profile_content::describe`
Expected: 17 passed.

- [ ] **Step 3: O passo no `prepare`**

Em `crates/launcher-core/src/prepare.rs`:

1. `use`s novos:

```rust
use crate::curseforge::CurseForge;
use crate::modrinth::{self, Modrinth};
use crate::profile_content::describe::{self, BlockedItem};
```

2. Antes de `pub struct Job`:

```rust
/// Os clientes que conferem a lista de bloqueio da staff. A casca guarda um de cada por processo.
pub struct Sources<'a> {
    pub modrinth: &'a Modrinth,
    pub curseforge: &'a CurseForge,
}
```

3. Campo novo em `Job`, depois de `content`:

```rust
    /// `Some` no Jogar e no Verificar de servidor (a 5.x confere nos dois); `None` desliga o passo.
    pub sources: Option<Sources<'a>>,
```

4. Campo novo em `Report`, depois de `mods_disabled`:

```rust
    /// Arquivos proibidos pela staff que este preparo desligou.
    pub blocked: Vec<BlockedItem>,
```

5. Em `run_steps`, entre o `match instance::disable_mods_on_version_change(...)` e o `if let Some(remote) = &job.content`:

```rust
    if let Some(s) = &job.sources {
        report.blocked = describe::disable_blocked(s.modrinth, s.curseforge, game_dir, &modrinth::blocklist(job.server)).await;
    }
```

O teste `_run_is_send` que já existe confere que o futuro continua `Send` (o `Modrinth` e o `CurseForge` guardam `std::sync::Mutex`, e nenhum guard atravessa um `await`).

Run: `cargo test -p launcher-core --lib`
Expected: tudo passa.

- [ ] **Step 4: A casca guarda os clientes e manda o evento**

Em `src-tauri/src/commands.rs`, campos novos no fim de `AppState`:

```rust
    /// Clientes da Modrinth e do CurseForge, com os caches da sessão (hashes, projetos, categorias).
    pub modrinth: launcher_core::modrinth::Modrinth,
    pub curseforge: launcher_core::curseforge::CurseForge,
```

Em `src-tauri/src/main.rs`, no `setup`, antes do `app.manage(commands::AppState {`:

```rust
            let version = app.package_info().version.to_string();
            let modrinth = launcher_core::modrinth::Modrinth::new(&version).map_err(std::io::Error::other)?;
            let curseforge = launcher_core::curseforge::CurseForge::new(&version).map_err(std::io::Error::other)?;
```

E no literal do `AppState`, depois de `discord: ...`: `modrinth,` e `curseforge,`.

Em `src-tauri/src/play.rs`:

1. Variante nova em `PlayEvent`, depois de `ModsDisabled`:

```rust
    /// Itens proibidos pela staff que foram desligados (`onBlocked`).
    Blocked { items: Vec<BlockedView> },
```

2. Antes de `pub enum PlayEvent`:

```rust
/// O que a tela mostra de cada item desligado: `{ title, type }`.
#[derive(Serialize, Clone)]
pub struct BlockedView {
    title: String,
    #[serde(rename = "type")]
    kind: launcher_core::profile_content::Kind,
}
```

3. No literal do `prepare::Job` em `prepare_files`, depois de `content: ...`:

```rust
        sources: Some(prepare::Sources { modrinth: &state.modrinth, curseforge: &state.curseforge }),
```

4. Depois do `if !report.mods_disabled.is_empty() { ... }`:

```rust
    if !report.blocked.is_empty() {
        let items = report.blocked.into_iter().map(|b| BlockedView { title: b.title, kind: b.kind }).collect();
        send(ev, PlayEvent::Blocked { items });
    }
```

No Verificar o evento também vai, e a tela ignora: o `verifyFiles` não tem `onBlocked`, como na 5.x.

- [ ] **Step 5: A interface recebe o evento**

Em `ui/src/backend/tauri.ts`, no tipo `PlayEvent`, depois da linha do `modsDisabled`:

```ts
  | { kind: 'blocked'; items: { title: string; type: ContentType }[] }
```

E no `switch` de `playChannel`, depois do `case 'modsDisabled'`:

```ts
      case 'blocked': h.onBlocked?.(e.items); break
```

Se `ContentType` ainda não for importado em `tauri.ts`, acrescentar no `import type { ... } from './types'` que já existe.

- [ ] **Step 6: Rodar tudo**

Run: `cargo test -p launcher-core --lib`
Expected: tudo passa.

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: sem avisos.

Run: `npm --prefix ui run build`
Expected: build sem erro.

- [ ] **Step 7: Commit**

```bash
git add crates/launcher-core/src/profile_content/describe.rs crates/launcher-core/src/prepare.rs src-tauri/src/commands.rs src-tauri/src/main.rs src-tauri/src/play.rs ui/src/backend/tauri.ts
git commit -m "feat: lista de bloqueio da staff no Jogar e no Verificar" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 6: `.oblyvium` (compartilhar as adições do perfil)

Porta o `adicoes.js` inteiro (192 linhas). A 5.x não tem testes desse arquivo, então os testes daqui são novos:
- ida e volta;
- regras do que entra;
- caminhos e endereços recusados;
- pacote quebrado;
- link já válido no disco, que não é baixado.

O formato fica igual ao da 5.x, para os pacotes passarem de um launcher para o outro:
- um zip com `oblyvium-adicoes.json` (JSON com 2 espaços): `{formato: 1, servidor: {id, nome, minecraft}, criado, files}`;
- os arquivos embutidos ficam em `arquivos/<caminho>`;
- cada item de `files` é `{path}` (embutido) ou `{path, url, sha1, size}` (link da Modrinth).

Regras da 5.x mantidas:
- qualquer caminho dentro da pasta do jogo é aceito na importação, não só as cinco pastas;
- link sem `sha1` é conferido só pelo tamanho;
- os embutidos sobrescrevem o que existe;
- a importação não confere a lista de bloqueio (ela roda no próximo Jogar).

Desvio consciente (também na lista do topo): um arquivo que não é zip, ou um índice com JSON quebrado, vira `NOT_ADDITIONS`. Na 5.x o jogador via a mensagem crua do AdmZip ou do `JSON.parse`, em inglês.

**Files:**
- Create: `crates/launcher-core/src/additions.rs`
- Modify: `crates/launcher-core/src/lib.rs` (`pub mod additions;`)
- Modify: `crates/launcher-core/src/prepare.rs` (`fn blocking` vira `pub(crate)`)

- [ ] **Step 1: Escrever os testes**

Em `crates/launcher-core/src/additions.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::{hex_of, Algo};
    use crate::modrinth::fake;
    use crate::profile_content::tests::game;
    use serde_json::json;
    use std::io::Write;

    fn all() -> Include {
        Include { mods: true, resourcepacks: true, shaders: true, configs: true, options: true }
    }

    fn tag() -> ServerTag {
        ServerTag { id: "oblyvium".into(), name: Some("Oblyvium RP".into()), minecraft: Some("1.20.1".into()) }
    }

    fn offline() -> Modrinth {
        Modrinth::with_api("test", &crate::testserver::dead_base()).unwrap()
    }

    fn client() -> reqwest::Client {
        reqwest::Client::new()
    }

    /// Um `.oblyvium` feito à mão: índice e arquivos embutidos.
    fn package(dir: &Path, index: &Value, embedded: &[(&str, &str)]) -> PathBuf {
        let path = dir.join("pacote.oblyvium");
        let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        w.start_file(INDEX, o).unwrap();
        w.write_all(serde_json::to_string_pretty(index).unwrap().as_bytes()).unwrap();
        for (rel, body) in embedded {
            w.start_file(format!("{EMBED}{rel}"), o).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        path
    }

    fn index_of(file: &Path) -> Value {
        let mut z = zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name(INDEX).unwrap().read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn no_progress(_: crate::download::engine::Progress) {}

    #[test]
    fn collect_follows_the_5x_rules() {
        let dir = game(&[
            ("mods/a.jar", "a"),
            ("mods/B.JAR", "b"),
            ("mods/c.jar.disabled", "c"),
            ("mods/sub/d.jar", "d"),
            ("mods/leia.txt", "x"),
            ("resourcepacks/p.zip", "p"),
            ("resourcepacks/pasta/pack.mcmeta", "{}"),
            ("resourcepacks/baixando.zip.part", "x"),
            ("shaderpacks/s.zip", "s"),
            ("shaderpacks/s.zip.txt", "config do shader"),
            ("config/a/b.toml", "b"),
            ("options.txt", "fov:0"),
            ("optionsshaders.txt", "shaderPack=s.zip"),
        ]);
        let got = collect(dir.path(), &all()).unwrap();
        assert_eq!(got, [
            "mods/B.JAR", "mods/a.jar",
            "resourcepacks/p.zip", "resourcepacks/pasta/pack.mcmeta",
            "shaderpacks/s.zip",
            "config/a/b.toml",
            "options.txt", "optionsshaders.txt",
        ]);
        let only_mods = Include { mods: true, ..Include::default() };
        assert_eq!(collect(dir.path(), &only_mods).unwrap(), ["mods/B.JAR", "mods/a.jar"]);
        assert!(collect(game(&[]).path(), &all()).unwrap().is_empty());
    }

    #[test]
    fn summarize_counts_by_top_folder() {
        let c = summarize(["mods/a.jar", "resourcepacks/p.zip", "shaderpacks/s.zip", "config/x", "options.txt", "saves/w/level.dat"].into_iter());
        assert_eq!(c, Counts { mods: 1, resourcepacks: 1, shaders: 1, configs: 1, options: 2 });
    }

    #[tokio::test]
    async fn nothing_to_share_is_empty() {
        let dir = game(&[("mods/a.jar.disabled", "a")]);
        let dest = dir.path().join("saida.oblyvium");
        let err = export_file(&offline(), dir.path(), &tag(), &dest, &all()).await.unwrap_err();
        assert_eq!(err, AdditionsError::Empty);
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn round_trip_without_modrinth_embeds_everything() {
        let src = game(&[("mods/caseiro.jar", "feito em casa"), ("config/a/b.toml", "b = 1"), ("options.txt", "fov:0.5")]);
        let out = tempfile::tempdir().unwrap();
        let dest = out.path().join("sub/pacote.oblyvium");
        let counts = export_file(&offline(), src.path(), &tag(), &dest, &all()).await.unwrap();
        assert_eq!(counts, Counts { mods: 1, resourcepacks: 0, shaders: 0, configs: 1, options: 1 });
        let index = index_of(&dest);
        assert_eq!(index["formato"], 1);
        assert_eq!(index["servidor"], json!({ "id": "oblyvium", "nome": "Oblyvium RP", "minecraft": "1.20.1" }));
        assert!(index["criado"].as_str().unwrap().ends_with('Z'));
        assert_eq!(index["files"], json!([{ "path": "mods/caseiro.jar" }, { "path": "config/a/b.toml" }, { "path": "options.txt" }]));

        let d = describe(&dest).unwrap();
        assert_eq!((d.server.id.as_str(), d.counts.mods), ("oblyvium", 1));

        let target = game(&[("options.txt", "fov:1.0")]);
        let got = import_file(&client(), target.path(), &dest, &AtomicBool::new(false), &no_progress).await.unwrap();
        assert_eq!(got, counts);
        assert_eq!(fs::read_to_string(target.path().join("mods/caseiro.jar")).unwrap(), "feito em casa");
        assert_eq!(fs::read_to_string(target.path().join("options.txt")).unwrap(), "fov:0.5", "embutido sobrescreve");
    }

    #[tokio::test]
    async fn export_links_files_modrinth_knows_unless_disabled() {
        let fake = fake::start();
        let m = Modrinth::with_api("test", &fake.api()).unwrap();
        let src = game(&[("mods/sodium-1.0.jar", "sodium 1.0"), ("resourcepacks/pacote-1.0.zip.disabled", "pacote 1.0"), ("mods/caseiro.jar", "c")]);
        let dest = src.path().join("p.oblyvium");
        export_file(&m, src.path(), &tag(), &dest, &all()).await.unwrap();
        let files = index_of(&dest)["files"].clone();
        let sodium = files.as_array().unwrap().iter().find(|f| f["path"] == "mods/sodium-1.0.jar").unwrap().clone();
        assert_eq!(sodium["url"], format!("{}/files/sodium-1.0.jar", fake.base()));
        assert_eq!(sodium["sha1"], hex_of(Algo::Sha1, b"sodium 1.0"));
        assert_eq!(sodium["size"], 10);
        let pack = files.as_array().unwrap().iter().find(|f| f["path"] == "resourcepacks/pacote-1.0.zip.disabled").unwrap().clone();
        assert_eq!(pack, json!({ "path": "resourcepacks/pacote-1.0.zip.disabled" }));
        let mut z = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
        assert!(z.by_name("arquivos/mods/sodium-1.0.jar").is_err());
        assert!(z.by_name("arquivos/resourcepacks/pacote-1.0.zip.disabled").is_ok());
    }

    #[test]
    fn anything_but_an_additions_package_is_not_additions() {
        let dir = tempfile::tempdir().unwrap();
        let not_zip = dir.path().join("x.oblyvium");
        fs::write(&not_zip, "não sou zip").unwrap();
        assert_eq!(describe(&not_zip).unwrap_err(), AdditionsError::NotAdditions);
        for index in [
            json!({ "formato": 2, "servidor": { "id": "a" }, "files": [] }),
            json!({ "formato": 1, "servidor": {}, "files": [] }),
            json!({ "formato": 1, "servidor": { "id": "" }, "files": [] }),
            json!({ "formato": 1, "servidor": { "id": "a" }, "files": {} }),
        ] {
            let sub = tempfile::tempdir().unwrap();
            assert_eq!(describe(&package(sub.path(), &index, &[])).unwrap_err(), AdditionsError::NotAdditions, "{index}");
        }
        let broken = dir.path().join("quebrado.oblyvium");
        let mut w = zip::ZipWriter::new(fs::File::create(&broken).unwrap());
        w.start_file(INDEX, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"{ nada").unwrap();
        w.finish().unwrap();
        assert_eq!(describe(&broken).unwrap_err(), AdditionsError::NotAdditions);
    }

    #[tokio::test]
    async fn bad_paths_and_hosts_are_refused_before_writing_anything() {
        let dir = tempfile::tempdir().unwrap();
        let target = game(&[]);
        for bad in ["../fora.txt", "/raiz.txt", "C:/x.txt", "c:x.txt", "a//b.txt", "a/./b.txt", "a/../b.txt", "a\\..\\b.txt", "", "con.txt"] {
            let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "ok.txt" }, { "path": bad }] });
            let file = package(dir.path(), &index, &[("ok.txt", "ok"), (bad, "x")]);
            let err = import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap_err();
            assert!(matches!(err, AdditionsError::BadPath(_)), "{bad}: {err:?}");
        }
        for url in ["https://evil.com/x.jar", "nada", "http://cdn.modrinth.com.evil.com/x.jar"] {
            let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "ok.txt" }, { "path": "mods/x.jar", "url": url }] });
            let file = package(dir.path(), &index, &[("ok.txt", "ok")]);
            let err = import_file(&client(), target.path(), &file, &AtomicBool::new(false), &no_progress).await.unwrap_err();
            assert!(matches!(err, AdditionsError::BadUrl(_)), "{url}");
        }
        assert!(fs::read_dir(target.path()).unwrap().next().is_none());
    }

    #[tokio::test]
    async fn missing_embedded_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "mods/x.jar" }] });
        let err = import_file(&client(), game(&[]).path(), &package(dir.path(), &index, &[]), &AtomicBool::new(false), &no_progress).await.unwrap_err();
        assert_eq!(err, AdditionsError::Missing("mods/x.jar".into()));
    }

    #[tokio::test]
    async fn any_path_inside_the_game_folder_is_accepted_like_5x() {
        let dir = tempfile::tempdir().unwrap();
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [{ "path": "saves/mundo/level.dat" }] });
        let target = game(&[]);
        import_file(&client(), target.path(), &package(dir.path(), &index, &[("saves/mundo/level.dat", "dados")]), &AtomicBool::new(false), &no_progress).await.unwrap();
        assert_eq!(fs::read_to_string(target.path().join("saves/mundo/level.dat")).unwrap(), "dados");
    }

    #[tokio::test]
    async fn links_already_valid_on_disk_are_not_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let target = game(&[("mods/sodium.jar", "sodium 1.0"), ("mods/sem-sha1.jar", "1234")]);
        let index = json!({ "formato": 1, "servidor": { "id": "a" }, "files": [
            { "path": "mods/sodium.jar", "url": "https://cdn.modrinth.com/data/A/sodium.jar", "sha1": hex_of(Algo::Sha1, b"sodium 1.0"), "size": 10 },
            { "path": "mods/sem-sha1.jar", "url": "https://cdn.modrinth.com/data/B/x.jar", "size": 4 }
        ] });
        // Nenhum pedido sai: o cliente nem tem para onde ir.
        let got = import_file(&client(), target.path(), &package(dir.path(), &index, &[]), &AtomicBool::new(false), &no_progress).await.unwrap();
        assert_eq!(got.mods, 2);
    }

    #[test]
    fn is_valid_matches_the_baixador() {
        let dir = game(&[("a", "abc"), ("vazio", "")]);
        let sha = hex_of(Algo::Sha1, b"abc");
        assert!(is_valid(&dir.path().join("a"), Some(sha.to_uppercase().as_str()), None));
        assert!(!is_valid(&dir.path().join("a"), Some("00"), Some(3)));
        assert!(is_valid(&dir.path().join("a"), None, Some(3)));
        assert!(!is_valid(&dir.path().join("a"), None, Some(4)));
        assert!(is_valid(&dir.path().join("a"), None, None));
        assert!(!is_valid(&dir.path().join("vazio"), None, None));
        assert!(!is_valid(&dir.path().join("nao-existe"), None, None));
        assert!(!is_valid(dir.path(), None, None));
    }
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core --lib additions`
Expected: erro de compilação (`collect`, `export_file`... não existem).

- [ ] **Step 3: Implementar `additions.rs`**

No começo de `crates/launcher-core/src/additions.rs`, antes dos testes:

```rust
//! O `.oblyvium` (`adicoes.js`): o que o perfil põe por cima do modpack, num zip para outro jogador importar.
//! Arquivos que a Modrinth conhece vão como link; o resto vai dentro do zip.

use crate::distro::js_truthy;
use crate::download::engine::{self, Progress};
use crate::download::hash::{hash_file, same, Algo};
use crate::download::Asset;
use crate::modrinth::Modrinth;
use crate::profile_content::{Code, ContentError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const INDEX: &str = "oblyvium-adicoes.json";
pub const EMBED: &str = "arquivos/";
pub const EXTENSION: &str = ".oblyvium";
const ALLOWED_HOSTS: [&str; 1] = ["cdn.modrinth.com"];
const OPTION_FILES: [&str; 3] = ["options.txt", "optionsof.txt", "optionsshaders.txt"];
const LINKABLE: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];

#[derive(Debug, PartialEq, Eq)]
pub enum AdditionsError {
    NotAdditions,
    Empty,
    /// O caminho do item que falta no zip.
    Missing(String),
    BadUrl(String),
    BadPath(String),
    Io(io::ErrorKind, String),
    Download(String),
}

impl AdditionsError {
    fn io(e: &io::Error, what: &Path) -> Self {
        AdditionsError::Io(e.kind(), format!("{}: {e}", what.display()))
    }

    /// Os textos do `MRPACK_MESSAGES` da 5.x (os de `BAD_URL` e `BAD_PATH` são os do `.mrpack`, como lá).
    pub fn user_message(&self) -> String {
        match self {
            AdditionsError::NotAdditions => "O arquivo não é um pacote de adições do Oblyvium.".into(),
            AdditionsError::Empty => "Nada para compartilhar com essas opções.".into(),
            AdditionsError::Missing(_) => "O pacote está incompleto. Peça para gerarem de novo.".into(),
            AdditionsError::BadUrl(_) => "O modpack pede arquivos de sites não permitidos e foi recusado.".into(),
            AdditionsError::BadPath(_) => "O modpack tem um caminho de arquivo inválido e foi recusado.".into(),
            // Erros de arquivo e de download caem no `modrinthMessage`, como na 5.x.
            AdditionsError::Io(kind, d) => ContentError::new(Code::Io(*kind), d.clone()).user_message(),
            AdditionsError::Download(d) => ContentError::new(Code::Unavailable, d.clone()).user_message(),
        }
    }
}

impl std::fmt::Display for AdditionsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// O que entra no pacote (`AdditionsInclude` do contrato).
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Include {
    pub mods: bool,
    pub resourcepacks: bool,
    pub shaders: bool,
    pub configs: bool,
    pub options: bool,
}

/// Quantos itens de cada categoria (`AdditionCounts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub mods: u64,
    pub resourcepacks: u64,
    pub shaders: u64,
    pub configs: u64,
    pub options: u64,
}

/// O `servidor` do índice. As chaves do JSON ficam em português: são o formato do arquivo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerTag {
    pub id: String,
    #[serde(rename = "nome", default)]
    pub name: Option<String>,
    #[serde(default)]
    pub minecraft: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub server: ServerTag,
    pub created: Option<String>,
    pub counts: Counts,
}

/// Caminhos relativos (com `/`) dos arquivos sob `rel`, entrando nas subpastas. Pasta que não existe dá vazio;
/// `.part` (download pela metade) fica de fora. Em ordem, para o índice sair sempre igual.
fn walk(root: &Path, rel: &str) -> io::Result<Vec<String>> {
    let Ok(entries) = fs::read_dir(root.join(rel)) else { return Ok(Vec::new()) };
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort();
    let mut out = Vec::new();
    for n in names {
        let r = format!("{rel}/{n}");
        if fs::metadata(root.join(&r))?.is_dir() {
            out.extend(walk(root, &r)?);
        } else if !n.ends_with(".part") {
            out.push(r);
        }
    }
    Ok(out)
}

/// O que vai no pacote: mods `.jar` da raiz de `mods` (desligados nunca vão), resource packs inteiros, shaders sem
/// os `.txt`, `config` inteira e os três arquivos de opções que existirem.
pub fn collect(game_dir: &Path, include: &Include) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    if include.mods {
        files.extend(walk(game_dir, "mods")?.into_iter().filter(|r| r.split('/').count() == 2 && r.to_lowercase().ends_with(".jar")));
    }
    if include.resourcepacks {
        files.extend(walk(game_dir, "resourcepacks")?);
    }
    if include.shaders {
        files.extend(walk(game_dir, "shaderpacks")?.into_iter().filter(|r| !r.ends_with(".txt")));
    }
    if include.configs {
        files.extend(walk(game_dir, "config")?);
    }
    if include.options {
        files.extend(OPTION_FILES.iter().filter(|f| game_dir.join(f).exists()).map(|f| f.to_string()));
    }
    Ok(files)
}

pub fn summarize<'a>(paths: impl Iterator<Item = &'a str>) -> Counts {
    let mut c = Counts::default();
    for p in paths {
        match p.split('/').next().unwrap_or("") {
            "mods" => c.mods += 1,
            "resourcepacks" => c.resourcepacks += 1,
            "shaderpacks" => c.shaders += 1,
            "config" => c.configs += 1,
            _ => c.options += 1,
        }
    }
    c
}

fn summarize_index(files: &[Value]) -> Counts {
    summarize(files.iter().map(|f| f["path"].as_str().unwrap_or("")))
}

/// O `safeJoin` da 5.x e, por cima, o `download::safe_join` (que também recusa nome de dispositivo e ponto no fim).
fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, AdditionsError> {
    let bad = || AdditionsError::BadPath(format!("Caminho inválido: {rel}"));
    let clean = rel.replace('\\', "/");
    let drive = clean.len() >= 2 && clean.as_bytes()[0].is_ascii_alphabetic() && clean.as_bytes()[1] == b':';
    if clean.is_empty() || clean.starts_with('/') || drive || clean.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(bad());
    }
    crate::download::safe_join(root, &clean).ok_or_else(bad)
}

/// O `Baixador.isValid`: com sha1 confere o hash; sem ele, o tamanho (ou só não estar vazio).
pub fn is_valid(file: &Path, sha1: Option<&str>, size: Option<u64>) -> bool {
    let Ok(meta) = fs::metadata(file) else { return false };
    if !meta.is_file() {
        return false;
    }
    match (sha1.filter(|s| !s.is_empty()), size.filter(|s| *s > 0)) {
        (Some(h), _) => hash_file(file, Algo::Sha1).is_ok_and(|got| same(&got, h)),
        (None, Some(s)) => meta.len() == s,
        (None, None) => meta.len() > 0,
    }
}

fn now_iso() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Gera o `.oblyvium` em `dest` e devolve as contagens. A Modrinth fora do ar faz tudo ir embutido.
pub async fn export_file(m: &Modrinth, game_dir: &Path, server: &ServerTag, dest: &Path, include: &Include) -> Result<Counts, AdditionsError> {
    let rels = collect(game_dir, include).map_err(|e| AdditionsError::io(&e, game_dir))?;
    if rels.is_empty() {
        return Err(AdditionsError::Empty);
    }
    let linkable: Vec<PathBuf> =
        rels.iter().filter(|r| r.split('/').count() == 2 && LINKABLE.contains(&r.split('/').next().unwrap_or(""))).map(|r| game_dir.join(r)).collect();
    let known = m.identify_files(&linkable).await.unwrap_or_default();
    let mut files = Vec::new();
    let mut embed = Vec::new();
    for r in &rels {
        let base = r.rsplit('/').next().unwrap_or(r);
        let base = base.strip_suffix(".disabled").unwrap_or(base);
        let link = known.get(&game_dir.join(r)).and_then(|v| v.files.iter().find(|f| f.filename.as_deref() == Some(base)));
        match link {
            Some(f) if !r.ends_with(".disabled") => {
                let mut e = Map::new();
                e.insert("path".into(), json!(r));
                e.insert("url".into(), json!(f.url));
                if let Some(h) = f.hashes.get("sha1") {
                    e.insert("sha1".into(), json!(h));
                }
                if let Some(s) = f.size {
                    e.insert("size".into(), json!(s));
                }
                files.push(Value::Object(e));
            }
            _ => {
                embed.push(r.clone());
                files.push(json!({ "path": r }));
            }
        }
    }
    let index = json!({
        "formato": 1,
        "servidor": { "id": server.id, "nome": server.name, "minecraft": server.minecraft },
        "criado": now_iso(),
        "files": files
    });
    crate::prepare::blocking(|| write_package(game_dir, dest, &index, &embed))?;
    Ok(summarize_index(index["files"].as_array().expect("lista")))
}

/// Grava num `.part` e troca no fim: um pacote pela metade nunca fica com o nome final.
fn write_package(game_dir: &Path, dest: &Path, index: &Value, embed: &[String]) -> Result<(), AdditionsError> {
    let tmp = crate::download::engine::part_path(dest);
    let result = (|| -> Result<(), AdditionsError> {
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| AdditionsError::io(&e, dir))?;
        }
        let out = fs::File::create(&tmp).map_err(|e| AdditionsError::io(&e, &tmp))?;
        let mut w = zip::ZipWriter::new(out);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let zerr = |e: zip::result::ZipError| AdditionsError::Io(io::ErrorKind::Other, e.to_string());
        for r in embed {
            let src = game_dir.join(r);
            let mut f = fs::File::open(&src).map_err(|e| AdditionsError::io(&e, &src))?;
            w.start_file(format!("{EMBED}{r}"), o).map_err(zerr)?;
            io::copy(&mut f, &mut w).map_err(|e| AdditionsError::io(&e, &src))?;
        }
        w.start_file(INDEX, o).map_err(zerr)?;
        io::Write::write_all(&mut w, serde_json::to_string_pretty(index).expect("json").as_bytes()).map_err(|e| AdditionsError::io(&e, &tmp))?;
        w.finish().map_err(zerr)?;
        fs::rename(&tmp, dest).map_err(|e| AdditionsError::io(&e, dest))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn open(file: &Path) -> Result<zip::ZipArchive<fs::File>, AdditionsError> {
    let f = fs::File::open(file).map_err(|e| AdditionsError::io(&e, file))?;
    zip::ZipArchive::new(f).map_err(|_| AdditionsError::NotAdditions)
}

fn read_index(z: &mut zip::ZipArchive<fs::File>) -> Result<Value, AdditionsError> {
    let mut s = String::new();
    z.by_name(INDEX).map_err(|_| AdditionsError::NotAdditions)?.read_to_string(&mut s).map_err(|_| AdditionsError::NotAdditions)?;
    let index: Value = serde_json::from_str(&s).map_err(|_| AdditionsError::NotAdditions)?;
    if index["formato"].as_f64() != Some(1.0) || !js_truthy(&index["servidor"]["id"]) || !index["files"].is_array() {
        return Err(AdditionsError::NotAdditions);
    }
    Ok(index)
}

fn server_of(index: &Value) -> ServerTag {
    let id = match &index["servidor"]["id"] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    ServerTag {
        id,
        name: index["servidor"]["nome"].as_str().map(str::to_string),
        minecraft: index["servidor"]["minecraft"].as_str().map(str::to_string),
    }
}

/// Servidor, data e contagens, sem importar nada.
pub fn describe(file: &Path) -> Result<Description, AdditionsError> {
    let index = read_index(&mut open(file)?)?;
    Ok(Description {
        server: server_of(&index),
        created: index["criado"].as_str().map(str::to_string),
        counts: summarize_index(index["files"].as_array().expect("conferido")),
    })
}

/// Importa na pasta do jogo. Tudo é conferido antes de escrever (caminhos, sites, embutidos que faltam); depois os
/// links que não estão válidos no disco são baixados, e por fim os embutidos sobrescrevem o que houver.
// shortcut: lê o zip dentro do async; pacotes grandes param uma thread do runtime até acabar. Mover para blocking se pesar.
pub async fn import_file(
    client: &reqwest::Client,
    game_dir: &Path,
    file: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Counts, AdditionsError> {
    let mut z = open(file)?;
    let index = read_index(&mut z)?;
    let entries = index["files"].as_array().expect("conferido");
    let mut downloads = Vec::new();
    let mut embedded = Vec::new();
    for f in entries {
        let rel = f["path"].as_str().unwrap_or("");
        let dest = safe_join(game_dir, rel)?;
        match f["url"].as_str().filter(|u| !u.is_empty()) {
            Some(url) => {
                let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
                if !ALLOWED_HOSTS.contains(&host.as_str()) {
                    return Err(AdditionsError::BadUrl(format!("Download fora dos sites permitidos: {rel}")));
                }
                let sha1 = f["sha1"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
                let size = f["size"].as_u64();
                if !is_valid(&dest, sha1.as_deref(), size) {
                    downloads.push(Asset { url: url.to_string(), path: dest, size, hash: sha1.map(|h| (Algo::Sha1, h)) });
                }
            }
            None => {
                let name = format!("{EMBED}{rel}");
                if z.by_name(&name).is_err() {
                    return Err(AdditionsError::Missing(rel.to_string()));
                }
                embedded.push((dest, name));
            }
        }
    }
    if !downloads.is_empty() {
        engine::download_all(client, &downloads, &engine::Options::default(), cancel, progress).await.map_err(|e| AdditionsError::Download(e.to_string()))?;
    }
    for (dest, name) in embedded {
        let mut bytes = Vec::new();
        z.by_name(&name).and_then(|mut e| e.read_to_end(&mut bytes).map_err(Into::into)).map_err(|e| AdditionsError::Io(io::ErrorKind::Other, e.to_string()))?;
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| AdditionsError::io(&e, dir))?;
        }
        fs::write(&dest, bytes).map_err(|e| AdditionsError::io(&e, &dest))?;
    }
    Ok(summarize_index(entries))
}
```

Mais duas mudanças pequenas:
- Em `crates/launcher-core/src/prepare.rs`, `fn blocking<T>` vira `pub(crate) fn blocking<T>`. O comentário dele já explica o porquê.
- Em `crates/launcher-core/src/lib.rs`, em ordem alfabética entre os `pub mod`: `pub mod additions;`.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core --lib additions`
Expected: 11 passed.

Se `export_links_files_modrinth_knows_unless_disabled` falhar no `size`, conferir o `"size"` no `file_ref` do servidor falso da Modrinth (Task 2, Step 3) e o campo `size` de `VersionFile` (Task 2, Step 6).

Run: `cargo clippy -p launcher-core --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/additions.rs crates/launcher-core/src/lib.rs crates/launcher-core/src/prepare.rs
git commit -m "feat(core): .oblyvium (exportar, ler e importar as adições do perfil)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 7: casca, parte 1 — aba de conteúdo, capturas, log e pastas

Liga no app o que a aba de conteúdo do perfil usa:
- `listContent`, `setContentEnabled`, `removeContent`, `updateContent`, `openContentFolder`, `uploadContent`;
- `screenshots`, `latestLog`, `openGameFolder`, `showFile`.

Os textos e títulos são os do `electron.ts:736-832`, `1257-1269` e `1567-1569`. A Task 8 põe nesta mesma `content.rs` a busca, a instalação e o `.oblyvium`.

Por enquanto só servidores. As instâncias dos jogadores são da Fase 5b, e lá `game_dir_of` ganha o outro ramo.

Regras da 5.x mantidas:
- **`updateContent`:** usa a versão guardada pelo último `listContent` (`pendingUpdates`), ignora o `versionId` que a tela manda, e não faz nada se não houver versão guardada.
- **`uploadContent`:** copia por cima de arquivo com o mesmo nome.
- **`screenshots`:** só `.png`, `.jpg` e `.jpeg`, as 60 mais novas; qualquer erro dá lista vazia.
- **`latestLog`:** as últimas 400 linhas; erro dá `null`.

Os desvios desta task (o `sub` do `openGameFolder` conferido, e os títulos de erro de `listContent` e `uploadContent`) já estão na lista do topo.

**Files:**
- Create: `src-tauri/src/content.rs`
- Modify: `src-tauri/src/main.rs` (`mod content;`, plugin de diálogo, `ContentState`, comandos)
- Modify: `src-tauri/src/play.rs` (`fn data_dir` vira `pub(crate)`)
- Modify: `src-tauri/Cargo.toml` (`tauri-plugin-dialog`, feature `protocol-asset`)
- Modify: `src-tauri/tauri.conf.json` (`assetProtocol`)

- [ ] **Step 1: Dependências e configuração**

```bash
cd src-tauri && cargo add tauri-plugin-dialog@2 && cargo add tauri@2 --features tray-icon,protocol-asset && cd ..
```

Conferir em `src-tauri/Cargo.toml`: `tauri = { version = "2", features = ["tray-icon", "protocol-asset"] }` e `tauri-plugin-dialog = "2.x.y"`.

Em `src-tauri/tauri.conf.json`, trocar `"security": { "csp": null }` por:

```json
    "security": {
      "csp": null,
      "assetProtocol": { "enable": true, "scope": [] }
    }
```

O escopo fica vazio de propósito. Cada chamada de `screenshots` libera só a pasta `screenshots` daquele perfil, em tempo de execução, porque a pasta de dados muda nas configurações.

Em `src-tauri/src/play.rs`, `fn data_dir(state: &AppState)` vira `pub(crate) fn data_dir(state: &AppState)`.

- [ ] **Step 2: Escrever os testes**

No fim de `src-tauri/src/content.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn log_tail_keeps_the_last_400_lines() {
        let text: String = (1..=450).map(|i| format!("linha {i}\r\n")).collect();
        let tail = log_tail(&text);
        let lines: Vec<&str> = tail.split('\n').collect();
        assert_eq!(lines.len(), 400);
        assert_eq!(lines[0], "linha 52");
        assert_eq!(lines[398], "linha 450");
        assert_eq!(lines[399], "", "a quebra do fim conta como linha, como no split da 5.x");
        assert_eq!(log_tail("a\nb"), "a\nb");
    }

    #[test]
    fn screenshots_are_images_newest_first_at_most_60() {
        let dir = tempfile::tempdir().unwrap();
        let base = SystemTime::now() - Duration::from_secs(10_000);
        for i in 0..65u64 {
            let p = dir.path().join(format!("{i:02}.png"));
            fs::write(&p, "x").unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(base + Duration::from_secs(i)).unwrap();
        }
        fs::write(dir.path().join("foto.JPEG"), "x").unwrap();
        fs::write(dir.path().join("nota.txt"), "x").unwrap();
        fs::create_dir(dir.path().join("pasta.png")).unwrap();
        let got = pick_screenshots(dir.path());
        assert_eq!(got.len(), 60);
        assert_eq!(got[0].0, "foto.JPEG");
        assert_eq!(got[1].0, "64.png");
        assert!(got.iter().all(|(n, _)| n != "nota.txt" && n != "pasta.png"));
        assert!(pick_screenshots(&dir.path().join("nao-existe")).is_empty());
    }

    #[test]
    fn pending_key_separates_profile_kind_and_file() {
        let a = pending_key(Path::new("C:/x"), Kind::Mod, "a.jar");
        assert_ne!(a, pending_key(Path::new("C:/x"), Kind::ResourcePack, "a.jar"));
        assert_ne!(a, pending_key(Path::new("C:/y"), Kind::Mod, "a.jar"));
        assert_eq!(a, pending_key(Path::new("C:/x"), Kind::Mod, "a.jar"));
    }

    #[test]
    fn content_file_view_matches_the_contract() {
        let v = ContentFileView {
            file_name: "a.jar".into(),
            kind: Kind::ResourcePack,
            enabled: true,
            title: "A".into(),
            project_id: None,
            icon_url: None,
            version: Some("1.0".into()),
            update: Some(UpdateRef { id: "v2".into(), number: "2.0".into() }),
        };
        assert_eq!(
            serde_json::to_value(&v).unwrap(),
            serde_json::json!({ "fileName": "a.jar", "type": "resourcepack", "enabled": true, "title": "A", "projectId": null,
                "iconUrl": null, "version": "1.0", "update": { "id": "v2", "number": "2.0" } })
        );
    }
}
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p oblyvium-launcher content`
Expected: erro de compilação (`log_tail`, `pick_screenshots`... não existem).

- [ ] **Step 4: Implementar `content.rs` (parte 1)**

No começo de `src-tauri/src/content.rs`, antes dos testes:

```rust
//! A aba de conteúdo do perfil, as capturas e o log (`electron.ts:736-832`). Busca, instalação e `.oblyvium`
//! ficam mais abaixo (Task 8).

use crate::commands::{self, AppState, UserErr};
use crate::play;
use launcher_core::modrinth::{self, Target, Version};
use launcher_core::profile_content::{self as pc, describe, ContentError, Kind};
use launcher_core::{download, instance};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const NOT_FOUND: &str = "Servidor não encontrado";
const GONE: &str = "Este servidor não está mais na distribuição.";
const MAX_SCREENSHOTS: usize = 60;
const LOG_LINES: usize = 400;

/// O que a aba de conteúdo guarda entre chamadas.
#[derive(Default)]
pub struct ContentState {
    /// `pendingUpdates` da 5.x: a versão nova de cada arquivo, achada no último `listContent`.
    pending: Mutex<HashMap<String, Version>>,
    /// `installQueue`: uma instalação por vez (Task 8).
    pub(crate) install: tokio::sync::Mutex<()>,
    /// Projetos dos mods do modpack (Task 8).
    pub(crate) packs: describe::PackCache,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct UpdateRef {
    id: String,
    number: String,
}

/// `ContentFile` do contrato.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContentFileView {
    file_name: String,
    #[serde(rename = "type")]
    kind: Kind,
    enabled: bool,
    title: String,
    project_id: Option<String>,
    icon_url: Option<String>,
    version: Option<String>,
    update: Option<UpdateRef>,
}

#[derive(Serialize)]
pub struct Screenshot {
    name: String,
    /// A tela troca por URL com `convertFileSrc`.
    path: PathBuf,
}

pub(crate) fn err(title: &str, e: ContentError) -> UserErr {
    UserErr::new(title, e.user_message())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A pasta do jogo de um servidor e perfil (o `gameDir` da 5.x, só o ramo dos servidores).
pub(crate) fn game_dir_of(state: &AppState, server_id: &str, profile_id: &str) -> Result<PathBuf, UserErr> {
    let data = play::data_dir(state)?;
    instance::game_dir(&data, profile_id, server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))
}

/// Versão do Minecraft e loader do servidor (`getServerTarget`).
pub(crate) fn target_of(state: &AppState, server_id: &str) -> Result<Target, UserErr> {
    let d = commands::distro(state).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let s = d.server(server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    Ok(modrinth::server_target(s))
}

fn pending_key(dir: &Path, kind: Kind, file_name: &str) -> String {
    format!("{}|{}|{file_name}", dir.display(), kind.folder())
}

/// O `split(/\r?\n/).slice(-400).join('\n')` da 5.x.
fn log_tail(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    lines[lines.len().saturating_sub(LOG_LINES)..].join("\n")
}

/// Imagens da pasta, mais novas primeiro, até 60. Erro de leitura dá vazio, como na 5.x.
fn pick_screenshots(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(SystemTime, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let lower = name.to_lowercase();
            if !(lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name, e.path()))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().take(MAX_SCREENSHOTS).map(|(_, n, p)| (n, p)).collect()
}

fn open_dir(app: &AppHandle, dir: &Path) {
    if let Err(e) = fs::create_dir_all(dir).map_err(|e| e.to_string()).and_then(|_| app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())) {
        eprintln!("[conteudo] não abriu {}: {e}", dir.display());
    }
}

#[tauri::command]
pub async fn list_content(
    state: State<'_, AppState>,
    content: State<'_, ContentState>,
    server_id: String,
    profile_id: String,
    kind: Kind,
) -> Result<Vec<ContentFileView>, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let target = target_of(&state, &server_id)?;
    let listed = describe::list_with_updates(&state.modrinth, &state.curseforge, &dir, kind, &target)
        .await
        .map_err(|e| err("Não foi possível carregar o conteúdo", e))?;
    let mut pending = lock(&content.pending);
    Ok(listed
        .into_iter()
        .map(|l| {
            let title = l.described.title();
            let d = l.described;
            let update = l.update.map(|v| {
                let r = UpdateRef { id: v.id.clone(), number: v.version_number.clone() };
                pending.insert(pending_key(&dir, kind, &d.file.file_name), v);
                r
            });
            ContentFileView {
                file_name: d.file.file_name,
                kind,
                enabled: d.file.enabled,
                title,
                project_id: d.project.as_ref().map(|p| p.id.clone()),
                icon_url: d.project.and_then(|p| p.icon_url),
                version: d.version.map(|v| v.number),
                update,
            }
        })
        .collect())
}

#[tauri::command(async)]
pub fn set_content_enabled(state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, file_name: String, enabled: bool) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    pc::set_enabled(&dir, kind, &file_name, enabled).map(|_| ()).map_err(|e| err("Não foi possível alterar o item", e))
}

#[tauri::command(async)]
pub fn remove_content(state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, file_name: String) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    pc::remove(&dir, kind, &file_name, &instance::move_to_trash).map_err(|e| err("Não foi possível remover o item", e))
}

/// O `versionId` da tela é ignorado, como na 5.x: vale a versão achada no último `listContent`.
#[tauri::command]
pub async fn update_content(
    state: State<'_, AppState>,
    content: State<'_, ContentState>,
    server_id: String,
    profile_id: String,
    kind: Kind,
    file_name: String,
) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let key = pending_key(&dir, kind, &file_name);
    let Some(version) = lock(&content.pending).get(&key).cloned() else { return Ok(()) };
    describe::update_file(&state.modrinth, &dir, kind, &file_name, &version).await.map_err(|e| err("Não foi possível atualizar", e))?;
    lock(&content.pending).remove(&key);
    Ok(())
}

#[tauri::command(async)]
pub fn open_content_folder(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    open_dir(&app, &pc::folder(&dir, kind));
    Ok(())
}

#[tauri::command(async)]
pub fn open_game_folder(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, sub: Option<String>) -> Result<(), UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let dir = match sub.filter(|s| !s.is_empty()) {
        Some(s) => download::safe_join(&dir, &s).ok_or_else(|| UserErr::new("Pasta inválida", s))?,
        None => dir,
    };
    open_dir(&app, &dir);
    Ok(())
}

#[tauri::command(async)]
pub fn screenshots(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Vec<Screenshot>, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?.join("screenshots");
    let found = pick_screenshots(&dir);
    if !found.is_empty() {
        if let Err(e) = app.asset_protocol_scope().allow_directory(&dir, false) {
            eprintln!("[conteudo] capturas sem acesso: {e}");
            return Ok(Vec::new());
        }
    }
    Ok(found.into_iter().map(|(name, path)| Screenshot { name, path }).collect())
}

#[tauri::command(async)]
pub fn latest_log(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<Option<String>, UserErr> {
    let file = game_dir_of(&state, &server_id, &profile_id)?.join("logs").join("latest.log");
    Ok(fs::read(file).ok().map(|b| log_tail(&String::from_utf8_lossy(&b))))
}

/// Escolher arquivos e copiar para a pasta do tipo, por cima do que tiver o mesmo nome. `title` vem traduzido da tela.
#[tauri::command(async)]
pub fn upload_content(app: AppHandle, state: State<'_, AppState>, server_id: String, profile_id: String, kind: Kind, title: String) -> Result<usize, UserErr> {
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let (filter, ext) = match kind {
        Kind::Mod => ("Mods", "jar"),
        Kind::Shader => ("Shaders", "zip"),
        Kind::ResourcePack => ("Resource packs", "zip"),
    };
    let window = app.get_webview_window("main");
    let mut dialog = app.dialog().file().set_title(title).add_filter(filter, &[ext]);
    if let Some(w) = &window {
        dialog = dialog.set_parent(w);
    }
    let Some(picked) = dialog.blocking_pick_files() else { return Ok(0) };
    let dest = pc::folder(&dir, kind);
    let fail = |e: std::io::Error, p: &Path| err("Não foi possível adicionar os arquivos", ContentError::io(&e, p));
    fs::create_dir_all(&dest).map_err(|e| fail(e, &dest))?;
    let mut count = 0;
    for f in picked {
        let src = f.into_path().map_err(|e| UserErr::new("Não foi possível adicionar os arquivos", e.to_string()))?;
        let Some(name) = src.file_name() else { continue };
        fs::copy(&src, dest.join(name)).map_err(|e| fail(e, &src))?;
        count += 1;
    }
    Ok(count)
}

#[tauri::command(async)]
pub fn show_file(app: AppHandle, path: String) {
    if let Err(e) = app.opener().reveal_item_in_dir(&path) {
        eprintln!("[conteudo] não mostrou {path}: {e}");
    }
}
```

Erro de cópia no `uploadContent`: na 5.x ele subia sem título. Aqui ganha o título "Não foi possível adicionar os arquivos". O texto é o de `ContentError::io`, que para arquivo em uso já diz para fechar o jogo.

- [ ] **Step 5: Registrar no `main.rs`**

Em `src-tauri/src/main.rs`:
- `mod content;` junto dos outros `mod`.
- `.plugin(tauri_plugin_dialog::init())` depois de `.plugin(tauri_plugin_opener::init())`.
- `app.manage(content::ContentState::default());` no `setup`, logo depois do `app.manage(commands::AppState { … })`.
- No `generate_handler!`, depois de `play::vulkan_problem,`:

```rust
            content::list_content,
            content::set_content_enabled,
            content::remove_content,
            content::update_content,
            content::open_content_folder,
            content::open_game_folder,
            content::screenshots,
            content::latest_log,
            content::upload_content,
            content::show_file,
```

- [ ] **Step 6: Rodar e ver passar**

Run: `cargo test -p oblyvium-launcher content`
Expected: 4 passed.

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 7: Commit**

```bash
git add src-tauri
git commit -m "feat(app): aba de conteúdo, capturas, log e pastas do perfil" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 8: casca, parte 2 — descobrir, instalar e `.oblyvium`

Liga os comandos da página Descobrir e do `.oblyvium`:
- `categories`, `search`, `project`, `install`;
- `exportAdditions`, `pickAdditions`, `describeAdditions`, `importAdditions`.

A fonte é o `electron.ts:834-1076`. A conversão dos acertos e da página do projeto para o contrato fica em funções puras com teste. O corpo do projeto vai cru para a tela, que monta o HTML (`richtext.ts`, Task 9).

Modpacks na Descobrir:
- A busca e a página já vêm da Modrinth, com `searchModpacks` e `modpackVersion` portados aqui.
- `installed` dos modpacks fica `false` até a Fase 5b, que traz as instâncias.
- `installModpack` continua no mock até a 5b.

Regras da 5.x mantidas:
- **`install`:** uma por vez (`installQueue`). Antes de instalar, baixa os mods do modpack que faltam (modo estrito). `installedProjects` não é engolido: Modrinth fora do ar faz falhar até instalação do CurseForge.
- **`search`:** a lista do modpack, no modo leniente, e `installedProjects` (aqui o erro é engolido).
- **`categories`:** qualquer erro dá lista vazia.
- **`project`:** a galeria só aceita `https:`. O CurseForge vem sem licença. Descrição ou versão que falham não derrubam a página.
- **`describeAdditions`:** `available` exige servidor na distribuição e que não seja de celular.
- **`importAdditions`:**
  - entra no perfil selecionado do servidor do pacote;
  - recusa com o jogo aberto ou abrindo ("Jogo aberto");
  - devolve o id do servidor.

Desvio de contrato: `describeAdditions` passa a devolver `Promise`. Ler o zip no Rust é assíncrono pela ponte. A Task 9 ajusta `types.ts`, `electron.ts`, `mock.ts` e o `await` no store.

**Files:**
- Modify: `crates/launcher-core/src/modrinth/mod.rs` (`loaders` e `game_versions` em `Version`, `search_modpacks`, `modpack_version`)
- Modify: `src-tauri/src/content.rs`
- Modify: `src-tauri/src/play.rs` (`is_busy`)
- Modify: `src-tauri/src/main.rs` (comandos)

- [ ] **Step 1: Testes do núcleo (modpacks na Modrinth)**

No módulo de testes de `crates/launcher-core/src/modrinth/mod.rs`:

```rust
    #[tokio::test]
    async fn modpacks_search_without_target_and_pick_a_supported_version() {
        use crate::testserver::{serve_fn, Reply};
        let s = serve_fn(|r| match r.path.as_str() {
            "/search" => Reply::json(200, &json!({ "hits": [{ "project_id": "P1" }], "total_hits": 1, "offset": 20 })),
            "/project/P1/version" => Reply::json(200, &json!([
                { "id": "q", "project_id": "P1", "version_number": "3", "version_type": "release", "loaders": ["quilt"], "game_versions": ["1.20.1"], "files": [] },
                { "id": "b", "project_id": "P1", "version_number": "2", "version_type": "beta", "loaders": ["fabric"], "game_versions": ["1.20.1"], "files": [] },
                { "id": "r", "project_id": "P1", "version_number": "1", "version_type": "release", "loaders": ["forge"], "game_versions": ["1.19.2"], "files": [] }
            ])),
            "/project/P2/version" => Reply::json(200, &json!([
                { "id": "x", "project_id": "P2", "version_number": "1", "version_type": "beta", "loaders": ["minecraft"], "files": [] }
            ])),
            _ => Reply::json(200, &json!([])),
        });
        let m = Modrinth::with_api("test", &s.base).unwrap();
        let page = m.search_modpacks("", &["adventure".to_string()], "relevance", 20).await.unwrap();
        assert_eq!((page.hits.len(), page.total, page.offset), (1, 1, 20));
        let req = s.requests().into_iter().find(|r| r.path == "/search").unwrap();
        assert_eq!(req.param("index").as_deref(), Some("downloads"));
        assert_eq!(req.param("limit").as_deref(), Some("20"));
        let facets: Value = serde_json::from_str(&req.param("facets").unwrap()).unwrap();
        assert_eq!(facets, json!([["project_type:modpack"], ["categories:fabric", "categories:forge"], ["categories:adventure"]]));

        let v = m.modpack_version("P1").await.unwrap().unwrap();
        assert_eq!((v.id.as_str(), v.loaders.as_slice(), v.game_versions.as_slice()), ("r", ["forge".to_string()].as_slice(), ["1.19.2".to_string()].as_slice()));
        assert_eq!(m.modpack_version("P2").await.unwrap().unwrap().id, "x", "sem release, a primeira aceita");
        assert!(m.modpack_version("P3").await.unwrap().is_none());
    }
```

Run: `cargo test -p launcher-core --lib modrinth::tests::modpacks`
Expected: erro de compilação (`search_modpacks` não existe).

- [ ] **Step 2: Implementar no núcleo**

Em `Version` (`crates/launcher-core/src/modrinth/mod.rs`), depois de `date_published`:

```rust
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
```

No `impl Modrinth`, depois de `search`:

```rust
    /// `searchModpacks`: modpacks de Fabric ou Forge, sem filtro de servidor.
    pub async fn search_modpacks(&self, query: &str, categories: &[String], sort: &str, offset: u64) -> Result<SearchPage, ContentError> {
        let mut facets = vec![vec!["project_type:modpack".to_string()], vec!["categories:fabric".to_string(), "categories:forge".to_string()]];
        facets.extend(categories.iter().map(|c| vec![format!("categories:{c}")]));
        let index = if sort == "relevance" && query.is_empty() { "downloads" } else { sort };
        let res: Value = self
            .get(
                "search",
                &[
                    ("query", query.to_string()),
                    ("facets", serde_json::to_string(&facets).expect("facets")),
                    ("index", index.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                    ("offset", offset.to_string()),
                ],
            )
            .await?;
        Ok(SearchPage {
            hits: res["hits"].as_array().cloned().unwrap_or_default(),
            total: res["total_hits"].as_u64().unwrap_or(0),
            offset: res["offset"].as_u64().unwrap_or(offset),
        })
    }

    /// `modpackVersion` do mrpack.js: a primeira release de Fabric, Forge ou vanilla, senão a primeira dessas.
    pub async fn modpack_version(&self, project_id: &str) -> Result<Option<Version>, ContentError> {
        let versions: Vec<Version> = self.get(&format!("project/{}/version", encode_component(project_id)), &[]).await?;
        let ok: Vec<Version> = versions.into_iter().filter(|v| v.loaders.iter().any(|l| l == "fabric" || l == "forge" || l == "minecraft")).collect();
        Ok(ok.iter().find(|v| v.version_type == "release").or(ok.first()).cloned())
    }
```

Run: `cargo test -p launcher-core --lib modrinth`
Expected: todos passam (os 11 da Task 2, mais este).

- [ ] **Step 3: Testes da casca (conversão para o contrato)**

No `mod tests` de `src-tauri/src/content.rs`, acrescentar:

```rust
    use serde_json::json;
    use std::collections::HashSet;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn modrinth_hit_matches_electron() {
        let h = json!({ "project_id": "AAA", "slug": "sodium", "title": "Sodium", "author": "jelly", "description": "rápido",
            "icon_url": "", "downloads": 10, "follows": 2, "date_modified": "2026-01-01T00:00:00Z", "categories": ["fabric", "optimization"] });
        let v = serde_json::to_value(modrinth_hit(&h, &set(&["AAA"]), false)).unwrap();
        assert_eq!(v, json!({ "id": "AAA", "slug": "sodium", "title": "Sodium", "author": "jelly", "description": "rápido", "iconUrl": null,
            "downloads": 10, "follows": 2, "updated": "2026-01-01T00:00:00Z", "categories": ["fabric", "optimization"], "installed": true }));
        let pack = modrinth_hit(&h, &set(&[]), true);
        assert_eq!(pack.categories, ["optimization"], "modpack esconde os loaders");
        assert!(!pack.installed);
    }

    #[test]
    fn curseforge_hit_matches_electron() {
        let m = json!({ "id": 101, "slug": "JEI", "name": "JEI", "authors": [{ "name": "mezz" }], "summary": "itens",
            "logo": { "thumbnailUrl": "https://media.forgecdn.net/x.png" }, "downloadCount": 5, "thumbsUpCount": 1,
            "dateModified": "2026-02-02T00:00:00Z", "categories": [{ "name": "Utilidade" }] });
        let v = serde_json::to_value(curseforge_hit(&m, &set(&["slug:jei"]))).unwrap();
        assert_eq!(v, json!({ "id": "cf:101", "slug": "JEI", "title": "JEI", "author": "mezz", "description": "itens",
            "iconUrl": "https://media.forgecdn.net/x.png", "downloads": 5, "follows": 1, "updated": "2026-02-02T00:00:00Z",
            "categories": ["Utilidade"], "installed": true }));
        let bare = curseforge_hit(&json!({ "id": 7, "slug": "x", "name": "X" }), &set(&[]));
        assert_eq!((bare.author.as_str(), bare.description.as_str(), bare.downloads, bare.icon_url.clone()), ("", "", 0, None));
    }

    #[test]
    fn modrinth_project_page() {
        let p: modrinth::Project = serde_json::from_value(json!({ "id": "AAA", "slug": "iris", "title": "Iris", "project_type": "shader",
            "description": "d", "body": "# Iris", "icon_url": null, "downloads": 3, "followers": 4, "updated": "2026-03-03",
            "categories": ["fabric"], "license": { "id": "LGPL-3.0", "name": "" }, "source_url": "https://github.com/x",
            "gallery": [{ "url": "https://cdn.modrinth.com/a.png", "title": "A" }, { "url": "http://inseguro/b.png" }] })).unwrap();
        let ver: Version = serde_json::from_value(json!({ "id": "v1", "project_id": "AAA", "version_number": "1.7", "files": [], "date_published": "2026-03-01" })).unwrap();
        let page = modrinth_page(&p, "shader", false, Some(&ver));
        let v = serde_json::to_value(&page).unwrap();
        assert_eq!(v["type"], "shader");
        assert_eq!(v["body"], "# Iris");
        assert_eq!(v["follows"], 4);
        assert_eq!(v["license"], "", "nome vazio fica vazio: o ?? da 5.x só pula null");
        assert_eq!(v["gallery"], json!([{ "url": "https://cdn.modrinth.com/a.png", "title": "A" }]));
        assert_eq!(v["pageUrl"], "https://modrinth.com/project/iris");
        assert_eq!(v["source"], "modrinth");
        assert_eq!(v["compatibleVersion"], json!({ "id": "v1", "number": "1.7", "date": "2026-03-01" }));
    }

    #[test]
    fn modpack_page_number_lists_game_and_loaders() {
        let p: modrinth::Project = serde_json::from_value(json!({ "id": "P", "slug": "pack", "title": "Pack", "project_type": "modpack",
            "categories": ["forge", "adventure"] })).unwrap();
        let ver: Version = serde_json::from_value(json!({ "id": "v", "project_id": "P", "version_number": "2.0", "files": [],
            "game_versions": ["1.20.1"], "loaders": ["forge", "fabric"] })).unwrap();
        let v = serde_json::to_value(modrinth_page(&p, "modpack", false, Some(&ver))).unwrap();
        assert_eq!(v["compatibleVersion"]["number"], "2.0 · 1.20.1 · forge, fabric");
        assert_eq!(v["categories"], json!(["adventure"]));
        assert_eq!(v["pageUrl"], "https://modrinth.com/modpack/pack");
        assert_eq!(v["license"], Value::Null);
    }

    #[test]
    fn curseforge_project_page() {
        let m = json!({ "id": 101, "slug": "jei", "name": "JEI", "summary": "s", "classId": 6,
            "links": { "websiteUrl": "", "sourceUrl": "https://github.com/jei" },
            "screenshots": [{ "url": "https://media.forgecdn.net/s.png", "title": "S" }, { "url": "ftp://x" }] });
        let file: launcher_core::curseforge::CfFile = serde_json::from_value(json!({ "id": 1000, "modId": 101, "displayName": "JEI 1.0",
            "fileName": "jei.jar", "isAvailable": true, "releaseType": 1, "fileDate": "2026-04-04T00:00:00Z" })).unwrap();
        let v = serde_json::to_value(curseforge_page(&m, Kind::Mod, "<p>oi</p>".into(), true, Some(&file))).unwrap();
        assert_eq!(v["id"], "cf:101");
        assert_eq!(v["license"], Value::Null);
        assert_eq!(v["pageUrl"], "https://www.curseforge.com/minecraft/mc-mods/jei");
        assert_eq!(v["sourceUrl"], "https://github.com/jei");
        assert_eq!(v["gallery"], json!([{ "url": "https://media.forgecdn.net/s.png", "title": "S" }]));
        assert_eq!(v["compatibleVersion"], json!({ "id": "1000", "number": "JEI 1.0", "date": "2026-04-04T00:00:00Z" }));
        assert_eq!((v["body"].as_str(), v["type"].as_str(), v["installed"].as_bool()), (Some("<p>oi</p>"), Some("mod"), Some(true)));
    }

    #[test]
    fn export_name_strips_forbidden_characters() {
        assert_eq!(export_name("Oblyvium: RP <2>?"), "Oblyvium RP 2-adicoes.oblyvium");
    }
```

Run: `cargo test -p oblyvium-launcher content`
Expected: erro de compilação (`modrinth_hit`... não existem).

- [ ] **Step 4: Implementar na casca**

Em `src-tauri/src/play.rs`, perto de `fn begin`:

```rust
/// Uma abertura em andamento ou um jogo rodando (`isBusy() || isRunning()` da 5.x).
pub(crate) fn is_busy(state: &AppState) -> bool {
    lock(&state.play.game).is_some() || state.play.busy.load(SeqCst)
}
```

Em `src-tauri/src/content.rs`, juntar aos `use` do topo:

```rust
use launcher_core::additions::{self, Counts, Include, ServerTag};
use launcher_core::curseforge::{self, CfFile};
use launcher_core::distro::{Distribution, Server};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::ipc::Channel;
```

E acrescentar, antes do `mod tests`:

```rust
const LOADERS: [&str; 4] = ["fabric", "forge", "neoforge", "quilt"];

/// `SearchHit` do contrato.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HitView {
    id: String,
    slug: String,
    title: String,
    author: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
    follows: u64,
    updated: Option<String>,
    categories: Vec<String>,
    installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    hits: Vec<HitView>,
    total: u64,
    page_size: u64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct GalleryItem {
    url: String,
    title: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct CompatibleRef {
    id: String,
    number: String,
    date: Option<String>,
}

/// `ProjectDetails` do contrato, com o corpo cru: a tela monta o `bodyHtml` (`richtext.ts`).
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    id: String,
    slug: String,
    title: String,
    description: String,
    body: String,
    icon_url: Option<String>,
    downloads: u64,
    follows: u64,
    updated: Option<String>,
    categories: Vec<String>,
    gallery: Vec<GalleryItem>,
    license: Option<String>,
    source_url: Option<String>,
    source: &'static str,
    page_url: String,
    #[serde(rename = "type")]
    kind: String,
    installed: bool,
    compatible_version: Option<CompatibleRef>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchArgs {
    query: String,
    #[serde(rename = "type")]
    kind: String,
    source: String,
    categories: Vec<String>,
    sort: String,
    offset: u64,
}

#[derive(Serialize)]
pub struct ExportView {
    file: String,
    counts: Counts,
}

/// `AdditionsInfo` do contrato.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdditionsInfoView {
    server_id: String,
    server_name: String,
    available: bool,
    minecraft: Option<String>,
    mc_mismatch: bool,
    counts: Counts,
}

/// O `x || null` da 5.x: texto vazio também vira `null`.
fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn without_loaders(c: Vec<String>) -> Vec<String> {
    c.into_iter().filter(|c| !LOADERS.contains(&c.as_str())).collect()
}

fn https_gallery(list: &Value) -> Vec<GalleryItem> {
    list.as_array()
        .map(|a| a.iter().filter(|g| g["url"].as_str().is_some_and(|u| u.starts_with("https:"))).map(|g| GalleryItem { url: s(&g["url"]), title: g["title"].as_str().map(str::to_string) }).collect())
        .unwrap_or_default()
}

fn modrinth_hit(h: &Value, installed: &HashSet<String>, modpack: bool) -> HitView {
    let id = s(&h["project_id"]);
    let categories = strings(&h["categories"]);
    HitView {
        installed: installed.contains(&id),
        id,
        slug: s(&h["slug"]),
        title: s(&h["title"]),
        author: s(&h["author"]),
        description: s(&h["description"]),
        icon_url: text(&h["icon_url"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        follows: h["follows"].as_u64().unwrap_or(0),
        updated: h["date_modified"].as_str().map(str::to_string),
        categories: if modpack { without_loaders(categories) } else { categories },
    }
}

fn cf_installed(m: &Value, installed: &HashSet<String>) -> bool {
    let id = curseforge::to_id(m["id"].as_u64().unwrap_or(0));
    installed.contains(&id) || installed.contains(&format!("slug:{}", s(&m["slug"]).to_lowercase()))
}

fn curseforge_hit(m: &Value, installed: &HashSet<String>) -> HitView {
    HitView {
        id: curseforge::to_id(m["id"].as_u64().unwrap_or(0)),
        slug: s(&m["slug"]),
        title: s(&m["name"]),
        author: s(&m["authors"][0]["name"]),
        description: s(&m["summary"]),
        icon_url: text(&m["logo"]["thumbnailUrl"]),
        downloads: m["downloadCount"].as_u64().unwrap_or(0),
        follows: m["thumbsUpCount"].as_u64().unwrap_or(0),
        updated: m["dateModified"].as_str().map(str::to_string),
        categories: m["categories"].as_array().map(|a| a.iter().map(|c| s(&c["name"])).collect()).unwrap_or_default(),
        installed: cf_installed(m, installed),
    }
}

/// A página de um projeto da Modrinth. `kind` é o tipo do contrato (`mod`, `resourcepack`, `shader` ou `modpack`).
fn modrinth_page(p: &modrinth::Project, kind: &str, installed: bool, version: Option<&Version>) -> ProjectView {
    let r = &p.rest;
    let get = |k: &str| r.get(k).unwrap_or(&Value::Null);
    let modpack = kind == "modpack";
    let categories = strings(get("categories"));
    let license = get("license");
    ProjectView {
        id: p.id.clone(),
        slug: p.slug.clone(),
        title: p.title.clone(),
        description: s(get("description")),
        body: s(get("body")),
        icon_url: text(get("icon_url")),
        downloads: get("downloads").as_u64().unwrap_or(0),
        follows: get("followers").as_u64().unwrap_or(0),
        updated: get("updated").as_str().map(str::to_string),
        categories: if modpack { without_loaders(categories) } else { categories },
        gallery: https_gallery(get("gallery")),
        license: license["name"].as_str().or(license["id"].as_str()).map(str::to_string),
        source_url: get("source_url").as_str().map(str::to_string),
        source: "modrinth",
        page_url: format!("https://modrinth.com/{}/{}", if modpack { "modpack" } else { "project" }, p.slug),
        kind: kind.to_string(),
        installed,
        compatible_version: version.map(|v| CompatibleRef {
            id: v.id.clone(),
            number: if modpack {
                format!("{} · {} · {}", v.version_number, v.game_versions.first().map_or("", String::as_str), v.loaders.join(", "))
            } else {
                v.version_number.clone()
            },
            date: v.date_published.clone(),
        }),
    }
}

fn curseforge_page(m: &Value, kind: Kind, body: String, installed: bool, file: Option<&CfFile>) -> ProjectView {
    let slug = s(&m["slug"]);
    ProjectView {
        id: curseforge::to_id(m["id"].as_u64().unwrap_or(0)),
        title: s(&m["name"]),
        description: s(&m["summary"]),
        body,
        icon_url: text(&m["logo"]["thumbnailUrl"]),
        downloads: m["downloadCount"].as_u64().unwrap_or(0),
        follows: m["thumbsUpCount"].as_u64().unwrap_or(0),
        updated: m["dateModified"].as_str().map(str::to_string),
        categories: m["categories"].as_array().map(|a| a.iter().map(|c| s(&c["name"])).collect()).unwrap_or_default(),
        gallery: https_gallery(&m["screenshots"]),
        license: None,
        source_url: text(&m["links"]["sourceUrl"]),
        source: "curseforge",
        page_url: text(&m["links"]["websiteUrl"]).unwrap_or_else(|| format!("https://www.curseforge.com/minecraft/mc-mods/{slug}")),
        kind: modrinth::kind_name(kind).to_string(),
        installed,
        compatible_version: file.map(|f| CompatibleRef { id: f.id.to_string(), number: f.display_name.clone(), date: Some(f.file_date.clone()).filter(|d| !d.is_empty()) }),
        slug,
    }
}

fn export_name(server_name: &str) -> String {
    let clean: String = server_name.chars().filter(|c| !"<>:\"/\\|?*".contains(*c)).collect();
    format!("{clean}-adicoes{}", additions::EXTENSION)
}

/// O tipo do contrato a partir do `project_type` da Modrinth (a 5.x cai em `mod` no que não conhece).
fn contract_kind(project_type: &str) -> Kind {
    match project_type {
        "shader" => Kind::Shader,
        "resourcepack" => Kind::ResourcePack,
        _ => Kind::Mod,
    }
}

fn parse_kind(kind: &str) -> Option<Kind> {
    serde_json::from_value(Value::String(kind.to_string())).ok()
}

/// O `selectedTarget` da 5.x (só o ramo dos servidores até a 5b): servidor e perfil selecionados.
struct Selected {
    distro: Arc<Distribution>,
    server_id: String,
    data: PathBuf,
    dir: PathBuf,
}

impl Selected {
    fn server(&self) -> &Server {
        self.distro.server(&self.server_id).expect("conferido em selected")
    }
}

fn selected(state: &AppState) -> Result<Selected, UserErr> {
    let gone = || UserErr::new(NOT_FOUND, GONE);
    let distro = commands::distro(state).ok_or_else(gone)?;
    let server_id = commands::lock(state).selected_server().map(str::to_string).ok_or_else(gone)?;
    distro.server(&server_id).ok_or_else(gone)?;
    let profile = commands::lock(state).profiles(&server_id).selected;
    let data = play::data_dir(state)?;
    let dir = instance::game_dir(&data, &profile, &server_id).ok_or_else(gone)?;
    Ok(Selected { distro, server_id, data, dir })
}

#[tauri::command]
pub async fn content_categories(state: State<'_, AppState>, kind: String, source: String) -> Result<Vec<String>, String> {
    let got = if source == "curseforge" {
        match parse_kind(&kind) {
            Some(k) => state.curseforge.categories(k).await,
            None => return Ok(Vec::new()),
        }
    } else {
        state.modrinth.categories(&kind).await
    };
    Ok(got.unwrap_or_default())
}

#[tauri::command]
pub async fn content_search(state: State<'_, AppState>, content: State<'_, ContentState>, o: SearchArgs) -> Result<SearchView, UserErr> {
    const TITLE: &str = "Busca indisponível";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    if o.kind == "modpack" {
        let res = m.search_modpacks(&o.query, &o.categories, &o.sort, o.offset).await.map_err(|e| err(TITLE, e))?;
        // shortcut: `installed` dos modpacks vem das instâncias, que chegam na Fase 5b; até lá é sempre false.
        let hits = res.hits.iter().map(|h| modrinth_hit(h, &HashSet::new(), true)).collect();
        return Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE });
    }
    let kind = parse_kind(&o.kind).ok_or_else(|| UserErr::new(TITLE, format!("tipo desconhecido: {}", o.kind)))?;
    let sel = selected(&state)?;
    let server = sel.server();
    let target = modrinth::server_target(server);
    let blocklist = modrinth::blocklist(server);
    let common = sel.data.join("common");
    let (pack, installed) = tokio::join!(
        describe::modpack_projects(m, cf, server, &common, &sel.dir, false, &content.packs),
        describe::installed_projects(m, cf, &sel.dir)
    );
    let pack = pack.map_err(|e| err(TITLE, e))?;
    let installed = installed.unwrap_or_default();
    let search = modrinth::Search { query: &o.query, kind, categories: &o.categories, sort: &o.sort, offset: o.offset };
    if o.source == "curseforge" {
        let res = cf.search(&search, &target, &blocklist, &pack).await.map_err(|e| err(TITLE, e))?;
        let hits = res.hits.iter().map(|h| curseforge_hit(h, &installed)).collect();
        return Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE });
    }
    let res = m.search(&search, &target, &blocklist, &pack).await.map_err(|e| err(TITLE, e))?;
    let hits = res.hits.iter().map(|h| modrinth_hit(h, &installed, false)).collect();
    Ok(SearchView { hits, total: res.total, page_size: modrinth::PAGE_SIZE })
}

#[tauri::command]
pub async fn content_project(state: State<'_, AppState>, id_or_slug: String) -> Result<ProjectView, UserErr> {
    const TITLE: &str = "Projeto indisponível";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    let sel = selected(&state)?;
    let target = modrinth::server_target(sel.server());
    if curseforge::is_id(&id_or_slug) {
        let project = cf.project(&id_or_slug).await.map_err(|e| err(TITLE, e))?;
        let kind = curseforge::kind_of(&project).unwrap_or(Kind::Mod);
        let (installed, body, file) = tokio::join!(
            describe::installed_projects(m, cf, &sel.dir),
            cf.description(&id_or_slug),
            cf.compatible_file(&id_or_slug, kind, &target)
        );
        let installed = cf_installed(&project, &installed.unwrap_or_default());
        return Ok(curseforge_page(&project, kind, body.unwrap_or_default(), installed, file.ok().flatten().as_ref()));
    }
    let p = m.project(&id_or_slug).await.map_err(|e| err(TITLE, e))?;
    if p.project_type == "modpack" {
        let ver = m.modpack_version(&p.id).await.ok().flatten();
        // shortcut: `installed` dos modpacks vem das instâncias (Fase 5b); até lá é false.
        return Ok(modrinth_page(&p, "modpack", false, ver.as_ref()));
    }
    let kind = contract_kind(&p.project_type);
    let (installed, ver) = tokio::join!(describe::installed_projects(m, cf, &sel.dir), m.compatible_version(&p.id, modrinth::kind_name(kind), &target));
    let installed = installed.unwrap_or_default().contains(&p.id);
    Ok(modrinth_page(&p, modrinth::kind_name(kind), installed, ver.ok().flatten().as_ref()))
}

#[tauri::command]
pub async fn content_install(state: State<'_, AppState>, content: State<'_, ContentState>, project_id: String) -> Result<(), UserErr> {
    const TITLE: &str = "Não foi possível instalar";
    let (m, cf) = (&state.modrinth, &state.curseforge);
    let sel = selected(&state)?;
    let server = sel.server();
    let target = modrinth::server_target(server);
    let blocklist = modrinth::blocklist(server);
    let _turn = content.install.lock().await;
    let pack = describe::modpack_projects(m, cf, server, &sel.data.join("common"), &sel.dir, true, &content.packs).await.map_err(|e| err(TITLE, e))?;
    let installed = describe::installed_projects(m, cf, &sel.dir).await.map_err(|e| err(TITLE, e))?;
    let done = if curseforge::is_id(&project_id) {
        cf.install(m, &project_id, &target, &sel.dir, &installed, &blocklist, &pack).await
    } else {
        m.install(&project_id, &target, &sel.dir, &installed, &blocklist, &pack).await
    };
    done.map(|_| ()).map_err(|e| err(TITLE, e))
}

fn additions_err(title: &str, e: additions::AdditionsError) -> UserErr {
    UserErr::new(title, e.user_message())
}

#[tauri::command]
pub async fn export_additions(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    include: Include,
    title: String,
) -> Result<Option<ExportView>, UserErr> {
    let d = commands::distro(&state).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let server = d.server(&server_id).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    let name = server.raw["name"].as_str().unwrap_or(&server_id).to_string();
    let tag = ServerTag { id: server_id.clone(), name: Some(name.clone()), minecraft: Some(server.mc_version().to_string()) };
    let dir = game_dir_of(&state, &server_id, &profile_id)?;
    let mut dialog = app.dialog().file().set_title(title).set_file_name(export_name(&name)).add_filter("Oblyvium", &["oblyvium"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let Some(dest) = dialog.blocking_save_file() else { return Ok(None) };
    let dest = dest.into_path().map_err(|e| UserErr::new("Não foi possível exportar as adições", e.to_string()))?;
    let counts = additions::export_file(&state.modrinth, &dir, &tag, &dest, &include).await.map_err(|e| additions_err("Não foi possível exportar as adições", e))?;
    Ok(Some(ExportView { file: dest.to_string_lossy().into_owned(), counts }))
}

#[tauri::command(async)]
pub fn pick_additions(app: AppHandle, title: String) -> Option<String> {
    let mut dialog = app.dialog().file().set_title(title).add_filter("Oblyvium", &["oblyvium"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    dialog.blocking_pick_file().and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn describe_additions(state: State<'_, AppState>, file: String) -> Result<AdditionsInfoView, UserErr> {
    let d = additions::describe(Path::new(&file)).map_err(|e| additions_err("Pacote inválido", e))?;
    let distro = commands::distro(&state);
    let target = distro.as_ref().and_then(|x| x.server(&d.server.id));
    Ok(AdditionsInfoView {
        server_name: target.and_then(|t| t.raw["name"].as_str().map(str::to_string)).or(d.server.name.clone()).unwrap_or_else(|| d.server.id.clone()),
        available: target.is_some_and(|t| t.raw["mobile"].is_null()),
        mc_mismatch: match (target, &d.server.minecraft) {
            (Some(t), Some(mc)) => t.mc_version() != mc,
            _ => false,
        },
        minecraft: d.server.minecraft,
        counts: d.counts,
        server_id: d.server.id,
    })
}

#[tauri::command]
pub async fn import_additions(app: AppHandle, state: State<'_, AppState>, file: String, events: Channel<u32>) -> Result<String, UserErr> {
    const TITLE: &str = "Não foi possível importar as adições";
    let path = PathBuf::from(&file);
    let d = additions::describe(&path).map_err(|e| additions_err(TITLE, e))?;
    let server_id = d.server.id;
    commands::distro(&state).and_then(|x| x.server(&server_id).map(|_| ())).ok_or_else(|| UserErr::new(NOT_FOUND, GONE))?;
    if play::is_busy(&state) {
        return Err(UserErr::new("Jogo aberto", "Feche o jogo antes de importar as adições."));
    }
    let profile = commands::lock(&state).profiles(&server_id).selected;
    let dir = game_dir_of(&state, &server_id, &profile)?;
    let client = download::client(&app.package_info().version.to_string()).map_err(|e| UserErr::new(TITLE, e))?;
    let progress = |p: download::engine::Progress| {
        let pct = if p.total == 0 { 0 } else { (p.done.saturating_mul(100) / p.total).min(100) as u32 };
        let _ = events.send(pct);
    };
    additions::import_file(&client, &dir, &path, &AtomicBool::new(false), &progress).await.map_err(|e| additions_err(TITLE, e))?;
    Ok(server_id)
}
```

`GONE` é a constante que a Task 7 põe ao lado de `NOT_FOUND` (o texto do `server()` do electron.ts:212-216).

- [ ] **Step 5: Registrar os comandos**

No `generate_handler!` de `src-tauri/src/main.rs`, depois de `content::show_file,`:

```rust
            content::content_categories,
            content::content_search,
            content::content_project,
            content::content_install,
            content::export_additions,
            content::pick_additions,
            content::describe_additions,
            content::import_additions,
```

- [ ] **Step 6: Rodar e ver passar**

Run: `cargo test -p oblyvium-launcher content`
Expected: 10 passed (4 da Task 7, 6 daqui).

Run: `cargo test --workspace`
Expected: tudo passa.

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: sem avisos.

- [ ] **Step 7: Commit**

```bash
git add crates/launcher-core/src/modrinth/mod.rs src-tauri
git commit -m "feat(app): descobrir, instalar e .oblyvium ligados no Rust" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 9: interface — texto rico, contrato ligado e arrastar arquivos

Faz quatro coisas:
- Põe o `richtext.js` da 5.x em TypeScript (`marked` + `DOMPurify`, as mesmas regras), com testes.
- Liga no `tauri.ts` os métodos das Tasks 7 e 8.
- Faz `describeAdditions` virar `Promise`.
- Troca o soltar arquivos do `app-shell.tsx`. No Tauri, o drop do HTML não traz o caminho do arquivo, então quem avisa é o `onDragDropEvent` da janela.

O texto rico é fronteira de segurança: a página do projeto põe o HTML com `dangerouslySetInnerHTML`, numa janela que fala com o Rust. Por isso entra um teste de verdade, com `vitest` e `jsdom` como dependências de desenvolvimento.

**Files:**
- Create: `ui/src/backend/richtext.ts`
- Create: `ui/src/backend/richtext.test.ts`
- Modify: `ui/package.json` (dependências e script `test`)
- Modify: `ui/src/backend/types.ts` (`describeAdditions` com `Promise`, `watchFileDrops?`)
- Modify: `ui/src/backend/electron.ts`, `ui/src/backend/mock.ts` (`describeAdditions` assíncrono)
- Modify: `ui/src/store/launcher.ts:255` (`await`)
- Modify: `ui/src/backend/tauri.ts`
- Modify: `ui/src/components/layout/app-shell.tsx` (`useMrpackDrop`)
- Modify: `ui/src/pages/project.tsx:96` (comentário)

- [ ] **Step 1: Dependências**

```bash
npm --prefix ui install marked@^15.0.12 dompurify@^3.4.17
npm --prefix ui install -D vitest jsdom
```

Em `ui/package.json`, nos `scripts`, depois de `"typecheck"`: `"test": "vitest run",`.

As versões de `marked` e `dompurify` são as da 5.x (`package.json` da origin/main).

- [ ] **Step 2: Escrever o teste**

`ui/src/backend/richtext.test.ts`:

```ts
// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { render } from './richtext'

describe('render', () => {
  it('markdown vira HTML', () => {
    expect(render('# Oi\n\n**forte**')).toBe('<h1>Oi</h1>\n<p><strong>forte</strong></p>\n')
  })

  it('tira script, evento, estilo e frame', () => {
    const out = render('<script>alert(1)</script><img src="https://a.com/x.png" onerror="alert(1)"><p style="color:red">t</p><iframe src="https://a.com"></iframe>')
    expect(out).not.toMatch(/script|onerror|style|iframe/i)
    expect(out).toContain('src="https://a.com/x.png"')
    expect(out).toContain('loading="lazy"')
  })

  it('só https sobrevive em href e src, normalizado', () => {
    const out = render('[a](javascript:alert(1)) [b](http://x.com) [c](HTTPS://x.com/p) <img src="data:image/png;base64,AA">')
    expect(out).not.toMatch(/javascript:|http:\/\/|data:/i)
    expect(out).toContain('href="https://x.com/p"')
    expect(out).toContain('rel="noopener noreferrer"')
  })

  it('esquema com tab não engana', () => {
    expect(render('<a href="java\tscript:alert(1)">x</a>')).toBe('<a rel="noopener noreferrer">x</a>')
  })

  it('vazio e nulo dão texto vazio', () => {
    expect(render(undefined)).toBe('')
    expect(render(null)).toBe('')
  })
})
```

Run: `npm --prefix ui test`
Expected: falha, porque `./richtext` não existe.

- [ ] **Step 3: `richtext.ts`**

`ui/src/backend/richtext.ts`:

```ts
// O richtext.js da 5.x: a descrição do projeto (Markdown que pode ter HTML) vira HTML seguro. A janela fala com o
// Rust, então nada executável pode sobrar: sem script, frame, estilo, evento ou endereço que não seja https.
import DOMPurify from 'dompurify'
import { marked } from 'marked'

const ALLOWED_TAGS = [
  'a', 'b', 'blockquote', 'br', 'center', 'code', 'del', 'details', 'div', 'em',
  'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'i', 'img', 'li', 'ol', 'p', 'pre',
  's', 'span', 'strong', 'sub', 'summary', 'sup', 'table', 'tbody', 'td', 'th',
  'thead', 'tr', 'u', 'ul',
]
const ALLOWED_ATTR = ['href', 'src', 'alt', 'title', 'width', 'height', 'align']

// O DOMPurify testa o ALLOWED_URI_REGEXP sem caixa e sem espaços, mas guarda o valor original. Relê como o
// navegador vai ler e guarda só o https normalizado (esquema minúsculo, sem tab).
function safeHttps(value: string | null): string | null {
  try {
    const url = new URL(value ?? '')
    return url.protocol === 'https:' ? url.href : null
  } catch {
    return null
  }
}

DOMPurify.addHook('afterSanitizeAttributes', (node) => {
  for (const attr of ['href', 'src']) {
    if (node.hasAttribute(attr)) {
      const safe = safeHttps(node.getAttribute(attr))
      if (safe) node.setAttribute(attr, safe)
      else node.removeAttribute(attr)
    }
  }
  if (node.tagName === 'IMG') node.setAttribute('loading', 'lazy')
  if (node.tagName === 'A') node.setAttribute('rel', 'noopener noreferrer')
})

/** Markdown (ou HTML) de fora vira HTML seguro para `innerHTML`. */
export function render(markdown: unknown): string {
  const html = marked.parse(String(markdown ?? ''), { gfm: true, async: false }) as string
  return DOMPurify.sanitize(html, { ALLOWED_TAGS, ALLOWED_ATTR, ALLOWED_URI_REGEXP: /^https:\/\//i })
}
```

Run: `npm --prefix ui test`
Expected: 5 passed.

Se `markdown vira HTML` falhar só por espaço ou quebra de linha, conferir a saída real do `marked` 15 e ajustar o texto esperado. As regras de segurança não mudam.

- [ ] **Step 4: `describeAdditions` assíncrono e `watchFileDrops`**

Em `ui/src/backend/types.ts`:

```ts
  describeAdditions(file: string): Promise<AdditionsInfo>
```

E, logo depois de `pathForFile(file: File): string`:

```ts
  /** Só no Tauri: o drop do HTML não traz o caminho, então a janela avisa. Devolve como parar de ouvir. */
  watchFileDrops?(h: { over: (on: boolean) => void; drop: (paths: string[]) => void }): () => void
```

Em `ui/src/backend/electron.ts`, `describeAdditions(file) {` vira `async describeAdditions(file) {`. O corpo não muda.

Em `ui/src/backend/mock.ts`, `describeAdditions: () => ({` vira `describeAdditions: async () => ({`.

Em `ui/src/store/launcher.ts:255`, `info = b.describeAdditions(chosen)` vira `info = await b.describeAdditions(chosen)`.

- [ ] **Step 5: `tauri.ts`**

Em `ui/src/backend/tauri.ts`:
- `import { Channel, invoke } from '@tauri-apps/api/core'` vira `import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core'`.
- Juntar estes imports:

```ts
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { t } from '@/i18n'
import { render } from './richtext'
```

- No `import type { … } from './types'`, acrescentar `AdditionCounts`, `AdditionsInfo`, `ContentFile`, `ContentType` (se a Task 5 ainda não pôs), `ProjectDetails` e `SearchHit`.

Antes de `export async function createTauriBackend`:

```ts
/** ProjectView do Rust: o corpo vem cru e vira `bodyHtml` aqui. */
type ProjectRaw = Omit<ProjectDetails, 'bodyHtml'> & { body: string }

const rethrow = (title: string) => (e: unknown): never => {
  throw toUserError(e, title)
}
```

No objeto devolvido por `createTauriBackend`, depois dos métodos do Jogar:

```ts
    listContent: (serverId, profileId, type) =>
      invoke<ContentFile[]>('list_content', { serverId, profileId, kind: type }).catch(rethrow('Não foi possível carregar o conteúdo')),
    setContentEnabled: (serverId, profileId, type, fileName, enabled) =>
      invoke<void>('set_content_enabled', { serverId, profileId, kind: type, fileName, enabled }).catch(rethrow('Não foi possível alterar o item')),
    removeContent: (serverId, profileId, type, fileName) =>
      invoke<void>('remove_content', { serverId, profileId, kind: type, fileName }).catch(rethrow('Não foi possível remover o item')),
    // O versionId é ignorado, como na 5.x: o Rust usa a versão achada no último listContent.
    updateContent: (serverId, profileId, type, fileName) =>
      invoke<void>('update_content', { serverId, profileId, kind: type, fileName }).catch(rethrow('Não foi possível atualizar')),
    openContentFolder(serverId, profileId, type) {
      invoke('open_content_folder', { serverId, profileId, kind: type }).catch(fail('open_content_folder'))
    },
    async screenshots(serverId, profileId) {
      const list = await invoke<{ name: string; path: string }[]>('screenshots', { serverId, profileId }).catch(() => [])
      return list.map((s) => ({ name: s.name, url: convertFileSrc(s.path) }))
    },
    latestLog: (serverId, profileId) => invoke<string | null>('latest_log', { serverId, profileId }).catch(() => null),
    openGameFolder(serverId, profileId, sub) {
      invoke('open_game_folder', { serverId, profileId, sub: sub ?? null }).catch(fail('open_game_folder'))
    },
    uploadContent: (serverId, profileId, type) =>
      invoke<number>('upload_content', { serverId, profileId, kind: type, title: t('Escolha os arquivos') }).catch(rethrow('Não foi possível adicionar os arquivos')),
    showFile(path) {
      invoke('show_file', { path }).catch(fail('show_file'))
    },

    categories: (type, source) => invoke<string[]>('content_categories', { kind: type, source }).catch(() => []),
    search: (o) => invoke<{ hits: SearchHit[]; total: number; pageSize: number }>('content_search', { o }).catch(rethrow('Busca indisponível')),
    async project(idOrSlug) {
      const { body, ...rest } = await invoke<ProjectRaw>('content_project', { idOrSlug }).catch(rethrow('Projeto indisponível'))
      return { ...rest, bodyHtml: render(body) }
    },
    install: (projectId) => invoke<void>('content_install', { projectId }).catch(rethrow('Não foi possível instalar')),

    exportAdditions: (serverId, profileId, include) =>
      invoke<{ file: string; counts: AdditionCounts } | null>('export_additions', { serverId, profileId, include, title: t('Compartilhar adições') }).catch(
        rethrow('Não foi possível exportar as adições'),
      ),
    pickAdditions: () => invoke<string | null>('pick_additions', { title: t('Escolha um pacote de adições (.oblyvium)') }),
    describeAdditions: (file) => invoke<AdditionsInfo>('describe_additions', { file }).catch(rethrow('Pacote inválido')),
    importAdditions(file, h) {
      const events = new Channel<number>()
      events.onmessage = (percent) => h.onProgress(percent)
      return invoke<string>('import_additions', { file, events }).catch(rethrow('Não foi possível importar as adições'))
    },
    pathForFile: () => '',
    watchFileDrops(h) {
      const stop = getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload
        if (p.type === 'drop') {
          h.over(false)
          h.drop(p.paths)
        } else {
          h.over(p.type !== 'leave')
        }
      })
      return () => void stop.then((f) => f())
    },
```

Atualizar o comentário do topo do arquivo: "A Fase 5a trouxe a aba de conteúdo, a Descobrir (Modrinth e CurseForge), o `.oblyvium`, as capturas e o log."

Em `ui/src/pages/project.tsx:96`, o comentário `{/* bodyHtml já vem higienizado por app/assets/js/richtext.js */}` vira `{/* bodyHtml já vem higienizado pelo render do backend (richtext.js na 5.x, richtext.ts no Tauri) */}`.

- [ ] **Step 6: soltar arquivos no `app-shell.tsx`**

Em `ui/src/components/layout/app-shell.tsx`, trocar a função `useMrpackDrop` inteira por:

```tsx
type Dropped = { name: string; path: string }

function useMrpackDrop() {
  const [over, setOver] = useState(false)
  const importMrpack = useLauncher((s) => s.importMrpack)
  const importAdditions = useLauncher((s) => s.importAdditions)
  const selectServer = useLauncher((s) => s.selectServer)
  const navigate = useNavigate()
  useEffect(() => {
    const handle = async (all: Dropped[]) => {
      const additions = all.filter((f) => f.name.toLowerCase().endsWith('.oblyvium'))
      for (const f of additions) {
        const id = await importAdditions(f.path)
        if (id) navigate('/perfil?aba=conteudo')
      }
      const files = all.filter((f) => f.name.toLowerCase().endsWith('.mrpack'))
      if (files.length === 0 && additions.length === 0) {
        toast.warning(t('Solte um arquivo .mrpack ou .oblyvium'))
        return
      }
      for (const f of files) {
        const id = await importMrpack(f.path)
        if (id) {
          selectServer(id)
          navigate('/perfil')
        }
      }
    }
    const b = backend()
    if (b.watchFileDrops) {
      return b.watchFileDrops({
        over: setOver,
        drop: (paths) => void handle(paths.map((path) => ({ name: path.split(/[\\/]/).pop() ?? path, path }))),
      })
    }
    let depth = 0
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth++
      setOver(true)
    }
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return
      depth = Math.max(0, depth - 1)
      if (depth === 0) setOver(false)
    }
    const overFn = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
    }
    const drop = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth = 0
      setOver(false)
      void handle(Array.from(e.dataTransfer?.files ?? []).map((f) => ({ name: f.name, path: b.pathForFile(f) })))
    }
    window.addEventListener('dragenter', enter)
    window.addEventListener('dragleave', leave)
    window.addEventListener('dragover', overFn)
    window.addEventListener('drop', drop)
    return () => {
      window.removeEventListener('dragenter', enter)
      window.removeEventListener('dragleave', leave)
      window.removeEventListener('dragover', overFn)
      window.removeEventListener('drop', drop)
    }
  }, [importMrpack, importAdditions, selectServer, navigate])
  return over
}
```

O `.mrpack` solto no Tauri ainda cai no mock até a Fase 5b.

- [ ] **Step 7: Conferir**

Run: `npm --prefix ui test`
Expected: 5 passed.

Run: `npm --prefix ui run build`
Expected: `tsc`, `i18n:check` e `vite build` sem erro. Se o `i18n:check` reclamar de um texto novo dentro de `t()`, a chave já existe na 5.x: conferir a grafia contra o `electron.ts`.

- [ ] **Step 8: Commit**

```bash
git add ui/package.json ui/package-lock.json ui/src
git commit -m "feat(ui): conteúdo, Descobrir e .oblyvium ligados no Rust; texto rico com DOMPurify" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10 (com o Erick): teste no app

Sem código. O controlador abre o launcher e confere o que dá pela janela e pelo disco. O Erick faz o que precisa dele: escolher arquivos nos diálogos, arrastar e abrir o jogo.

O jogo roda fora do app do Claude (Win+R, PowerShell), porque o app redireciona o `%APPDATA%`.

- [ ] **Step 1: pasta da 5.x antes.**
  - Guardar a data da última mudança em `%APPDATA%\.OblyviumLauncher` e em `%APPDATA%\Oblyvium Launcher`, só leitura: `(Get-ChildItem -Recurse -File <pasta> | Measure-Object LastWriteTime -Maximum).Maximum`.

- [ ] **Step 2: abrir.** `npx tauri dev` em `src-tauri`, em segundo plano, com a saída num arquivo. A pasta de dados é a de teste da Fase 4c.

- [ ] **Step 3: Descobrir.** No servidor principal (Fabric):
  - a busca de mods mostra resultados da Modrinth e do CurseForge;
  - a página de um projeto mostra a descrição formatada, a galeria e a versão compatível;
  - um link da descrição abre no navegador, e a janela do launcher não sai da página;
  - instalar um mod com dependência (ex.: um que pede Fabric API) grava os dois em `mods`;
  - instalar de novo dá "já está instalado neste perfil";
  - um mod do CurseForge instala pelo site, sem chave no launcher.

- [ ] **Step 4: aba de conteúdo.**
  - a lista mostra título, ícone e versão;
  - desligar o mod cria `.jar.disabled`, e religar volta;
  - um resource pack ligado entra no `options.txt`;
  - remover manda para a Lixeira;
  - atualizar, se algum tiver versão nova, troca o arquivo;
  - "Adicionar arquivos" copia um `.jar` escolhido pelo Erick.

- [ ] **Step 5: capturas e log.** Depois de abrir o jogo uma vez (Win+R) e tirar uma captura (F2):
  - a aba mostra a imagem;
  - o log mostra as últimas linhas do `latest.log`;
  - "Abrir pasta" abre `screenshots`.

- [ ] **Step 6: `.oblyvium`.**
  - Exportar as adições do perfil, conferir as contagens e abrir o zip: o índice está em `oblyvium-adicoes.json`.
  - Criar outro perfil e importar arrastando o arquivo para a janela. A confirmação mostra o servidor e as contagens, e os arquivos aparecem no perfil.
  - Um `.oblyvium` exportado pela 5.x também importa.

- [ ] **Step 7: lista de bloqueio.** Pôr num perfil um `.jar` de mod que a distribuição bloqueia (se houver algum na lista do servidor) e clicar Jogar: o aviso de bloqueado aparece e o arquivo vira `.disabled`.
  - Se a lista do servidor estiver vazia, anotar como não conferido. O teste automático da Task 5 cobre o caminho.

- [ ] **Step 8: pasta da 5.x depois.** As duas datas do Step 1 não mudaram.

- [ ] **Step 9:** fechar o launcher de teste (só o processo que o controlador abriu) e anotar no relatório o que passou, o que não passou e o que não deu para conferir.

---

### Task 11 (controlador): revisão, resultado e memória

- [ ] **Step 1: revisão independente** (`superpowers:code-reviewer`) dos commits desta fase. Pontos a pedir:
  - comparar com `contentmanager.js`, `modrinth.js`, `curseforge.js`, `adicoes.js`, `richtext.js` e o `electron.ts` (linhas 182-198, 265-400, 736-1076, 1257-1269);
  - caminhos que vêm de fora (nome de arquivo da Modrinth e do CurseForge, `path` do `.oblyvium`, `sub` do `openGameFolder`);
  - o `render` do texto rico;
  - nenhum teste fala com a Modrinth, o CurseForge ou o site de verdade.

  Corrigir o que for real e fazer commit `fix: correções da revisão da Fase 5a`.

- [ ] **Step 2: resultado.** Acrescentar "## Fase 5a" em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`, com:
  - os commits;
  - os testes (Rust e `vitest`);
  - o resultado da Task 10, passo a passo;
  - a revisão;
  - o que ficou para depois: instâncias, `.mrpack` e `installed` dos modpacks (5b); skins e relatórios de falha (5c).

  Commit `docs: resultado da Fase 5a`.

- [ ] **Step 3: memória.** Atualizar a linha do launcher em `MEMORY.md` e acrescentar uma linha datada em `project_launcher_tauri.md`, com a 5a feita (ou o que faltar).
