# Fase 3b (pack da distribuição, configurações do jogador e conteúdo assinado) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ter no `launcher-core` tudo o que o Jogar da 5.x faz com os arquivos de um servidor antes do Java: Mojang (3a) + pack da distribuição com as configurações do jogador protegidas + mods do perfil na troca de versão + pack da rede e loja assinados, instalando numa pasta de teste exatamente o que a 5.x instala.

**Architecture:** `distro::files` calcula onde cada módulo da distribuição fica (regra do `resolveLocalPath` + `MavenUtil` do helios) e monta a lista de `Asset` com MD5; `distro::settings` é o `repairreceiver.js` (configuração do jogador só volta do pack quando falta ou está estragada). `instance` dá a pasta do jogo de um perfil e desliga os mods do perfil quando o Minecraft muda. `content` é o `core/conteudo.js`: formatos, assinatura Ed25519 (`ring`) e a sincronização da rede e da loja, que baixa pelo motor da 3a. `prepare::run` junta tudo na ordem da 5.x. Sem Tauri e sem interface: a conferência é o exemplo `cargo run --example pack` numa pasta temporária, comparada **só lendo** com a `.OblyviumLauncher`.

**Tech Stack:** Rust (reqwest 0.13, tokio, ring 0.17, base64 0.22, serde_json), Python (comparação de árvores).

Fase 3 = 3a (feita, até 0c74f22) + 3b (este plano) + 3c (Java, migração de pastas de servidor, lixeira do perfil). Levantamento: `docs/superpowers/notes/2026-12-10-fase3-brief-download-java.md` (§1, §3, §7, "3b") e `...-fase3-brief-conteudo.md` (todo).

Decisões do Erick (2026-12-10) que valem aqui: cache de verificação adotado; **pasta de dados isolada** na Fase 3 (a `.OblyviumLauncher` continua só leitura até a conferência final bater hash a hash). Por isso nada desta etapa é ligado no app Tauri: o comando de Jogar/Verificar entra depois da conferência da 3c.

Quem lê `oblyvium/` (loja, manifestos, `cobre.txt`) é o jogo, e o leitor não está em nenhum repositório local. Esta etapa grava esse layout **igual byte a byte** ao da 5.x, então isso não bloqueia; só bloqueia quem um dia quiser mudar o layout.

Fora desta etapa (com o motivo):
- `disableBlockedContent` (lista de bloqueio do Modrinth, `onBlocked`): é do gerenciador de conteúdo do perfil, entra com as telas de mods.
- Extrair `version.json` de Forge antigo (< 1.13): os 3 servidores da distribuição são Fabric 26.3 (conferido em 2026-12-10).
- `conteudo.log`: a 5.x escreve num arquivo que nunca gira; aqui as mensagens vão para o stderr até o log do launcher existir (Fase 4).
- Progresso de verificação em porcentagem e ligação com a interface: entram junto com o comando Tauri.

---

## Regras para quem implementa

- Worktree: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`, branch `feat/tauri-fase0`. Commits locais, **sem push**, sem `git stash`.
- `cargo` no bash: `/c/Users/Erick/.cargo/bin/cargo.exe`. Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`.
- Nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. Ler a `.OblyviumLauncher` só na Task 7. Não rodar `tauri dev`.
- Identificadores em inglês; comentários e mensagens em pt-BR.
- Fonte da verdade:
  - `node_modules/helios-core/dist/common/distribution/DistributionFactory.js` (`resolveLocalPath`)
  - `node_modules/helios-core/dist/common/util/MavenUtil.js`
  - `node_modules/helios-core/dist/dl/distribution/DistributionIndexProcessor.js`
  - `app/assets/js/repairreceiver.js`, `app/assets/js/contentmanager.js` (`disableModsOnVersionChange`), `app/assets/js/core/conteudo.js`
  - testes `test/repairreceiver.test.js`, `test/conteudo.test.js`, `test/contentmanager.test.js:165-178`
- Diferenças da 5.x que são de propósito (não "corrigir"):
  - caminho de módulo que sairia da pasta (`..`, absoluto, letra de disco, nome reservado do Windows) é ignorado com aviso (a 5.x grava onde o caminho mandar);
  - módulo sem `artifact.url`, ou com id Maven fora do formato estrito `g:a:v[:c][@ext]`, fica de fora com aviso (o helios quebra, grava com `undefined` ou pega o primeiro pedaço que casar com a regex);
  - `MD5` vazio na distribuição vale como "sem hash" (basta existir); na 5.x o arquivo seria baixado em todo Jogar;
  - arquivos da loja e o `principal.zip` são conferidos pelo sha256 com o cache de verificação (a 5.x só vê se o arquivo da loja existe e relê o zip inteiro todo Jogar): arquivo da loja estragado volta;
  - loja e `principal.zip` baixam pelo motor da 3a (`.part`, hash antes do rename, retomada); erro HTTP 5xx nesses arquivos não é repetido (o `got` da 5.x repetia 2 vezes); os arquivos de texto pequenos (listas, manifestos, assinaturas) mantêm as 2 tentativas a mais do `got`;
  - manifesto local que não confere é baixado de novo (a 5.x o ignora para sempre); manifesto e `.sig` só são gravados quando vieram do servidor, conferiram e foram lidos sem erro (a 5.x regrava todo Jogar, mesmo malformado);
  - cancelar interrompe também o download do conteúdo no meio (a 5.x só olhava antes e depois de cada pedido).
- Se o código do plano não compilar contra a API real, adapte o mínimo e diga cada desvio no relatório.

## Mapa de arquivos

| Arquivo | Task | Papel |
|---|---|---|
| `crates/launcher-core/Cargo.toml` | 1 | `ring` e `base64` nas dependências |
| `crates/launcher-core/src/lib.rs` | 1, 4, 6 | `pub mod instance; pub mod content; pub mod prepare;` |
| `crates/launcher-core/src/instance.rs` | 1 | `game_dir`, `disable_mods_on_version_change` |
| `crates/launcher-core/src/distro/settings.rs` | 2 | `is_player_setting`, `is_healthy_setting`, `keep_player_settings` |
| `crates/launcher-core/src/distro/mod.rs` | 2, 3 | `pub mod settings; pub mod files;`, `Artifact` em `Module` |
| `crates/launcher-core/src/distro/packmods.rs` | 3 | `artifact: None` no `Module` dos testes |
| `crates/launcher-core/src/distro/files.rs` | 3 | `maven_path`, `local_path`, `pack` |
| `crates/launcher-core/src/content/mod.rs` | 4, 5 | módulo do conteúdo, `BASE` |
| `crates/launcher-core/src/content/format.rs` | 4 | `parse_manifest`, `parse_network` |
| `crates/launcher-core/src/content/sig.rs` | 4 | `Keys`, `raw_key`, `verify_any` |
| `crates/launcher-core/src/download/mod.rs` | 5 | `Events`, `write_atomic` (vindo do `mojang/index.rs`) |
| `crates/launcher-core/src/mojang/index.rs` | 5 | usa `download::write_atomic` |
| `crates/launcher-core/src/download/verify.rs` | 5 | `remember` |
| `crates/launcher-core/src/content/sync.rs` | 5 | `Remote`, `sync_network`, `sync_store` |
| `crates/launcher-core/src/prepare.rs` | 6 | `Job`, `Report`, `run` |
| `crates/launcher-core/examples/pack.rs` | 6 | instala um servidor numa pasta de teste |
| `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` | 7 | resultados |

---

### Task 1: Pasta do jogo e mods do perfil na troca de versão

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/lib.rs`
- Create: `crates/launcher-core/src/instance.rs`

- [ ] **Step 1: Dependências**

Em `crates/launcher-core/Cargo.toml`, tirar `base64 = "0.22"` de `[dev-dependencies]` e pôr em `[dependencies]`, junto com `ring` (os dois já estão no `Cargo.lock`), mantendo a ordem alfabética:

```toml
base64 = "0.22"
```

```toml
ring = "0.17"
```

- [ ] **Step 2: Testes que falham**

Criar `crates/launcher-core/src/instance.rs` só com os testes, e `pub mod instance;` em `src/lib.rs` (ordem alfabética, depois de `feeds`):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in files {
            let p = dir.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn mods(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir.join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn game_dir_of_default_and_other_profiles() {
        let data = Path::new("D");
        assert_eq!(game_dir(data, "padrao", "rp"), Some(data.join("instances").join("rp")));
        assert_eq!(game_dir(data, "0a1b2c3d", "rp"), Some(data.join("instances").join(".perfis").join("0a1b2c3d").join("rp")));
        for (profile, server) in [("padrao", ""), ("padrao", ".."), ("padrao", "a/b"), ("padrao", "a\\b"), ("..", "rp"), ("", "rp")] {
            assert_eq!(game_dir(data, profile, server), None, "{profile} {server}");
        }
    }

    #[test]
    fn version_change_disables_profile_mods_once() {
        let dir = game(&[("mods/a.jar", "a"), ("mods/b.jar.disabled", "b"), (VERSION_FILE, "26.2")]);
        assert_eq!(disable_mods_on_version_change(dir.path(), "26.3").unwrap(), ["a.jar"]);
        assert_eq!(mods(dir.path()), ["a.jar.disabled", "b.jar.disabled"]);
        fs::rename(dir.path().join("mods/a.jar.disabled"), dir.path().join("mods/a.jar")).unwrap();
        assert!(disable_mods_on_version_change(dir.path(), "26.3").unwrap().is_empty());
        assert!(dir.path().join("mods/a.jar").exists());
    }

    #[test]
    fn first_time_only_writes_the_version() {
        let dir = game(&[("mods/a.jar", "a")]);
        assert!(disable_mods_on_version_change(dir.path(), "26.3").unwrap().is_empty());
        assert_eq!(fs::read_to_string(dir.path().join(VERSION_FILE)).unwrap(), "26.3");
        assert_eq!(mods(dir.path()), ["a.jar"]);
    }

    #[test]
    fn mod_whose_disabled_name_exists_is_left_alone() {
        let dir = game(&[("mods/a.jar", "novo"), ("mods/a.jar.disabled", "velho"), ("mods/B.JAR", "b"), ("mods/leia.txt", "x"), (VERSION_FILE, "26.2\n")]);
        assert_eq!(disable_mods_on_version_change(dir.path(), "26.3").unwrap(), ["B.JAR"]);
        assert_eq!(fs::read_to_string(dir.path().join("mods/a.jar.disabled")).unwrap(), "velho");
        assert_eq!(mods(dir.path()), ["B.JAR.disabled", "a.jar", "a.jar.disabled", "leia.txt"]);
    }
}
```

- [ ] **Step 3: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib instance`
Expected: erro de compilação (`game_dir`, `disable_mods_on_version_change`, `VERSION_FILE` não existem).

- [ ] **Step 4: Implementar**

Acima dos testes em `crates/launcher-core/src/instance.rs`:

```rust
//! A pasta do jogo de um servidor num perfil (`profiles.js`) e a troca de versão do Minecraft
//! (`ContentManager.disableModsOnVersionChange`).

use crate::config::profiles::DEFAULT_ID;
use crate::download::safe_join;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Versão do Minecraft da última vez que o servidor foi preparado.
pub const VERSION_FILE: &str = ".versao-minecraft";
const DISABLED: &str = ".disabled";

/// `<dados>/instances/<servidor>` no perfil padrão; `<dados>/instances/.perfis/<perfil>/<servidor>` nos outros.
/// `None` se o perfil ou o servidor (o id vem da distribuição) não forem um nome de pasta seguro.
pub fn game_dir(data: &Path, profile: &str, server: &str) -> Option<PathBuf> {
    let one = |s: &str| !s.is_empty() && !s.contains(['/', '\\']);
    if !one(profile) || !one(server) {
        return None;
    }
    let instances = data.join("instances");
    let root = if profile == DEFAULT_ID { instances } else { safe_join(&instances.join(".perfis"), profile)? };
    safe_join(&root, server)
}

/// Se o Minecraft mudou desde a última vez, desliga os mods que o jogador pôs no perfil (`mods/*.jar` vira
/// `*.jar.disabled`) e anota a versão nova. Na primeira vez (sem anotação) só anota. Devolve os desligados.
/// Um mod que não deu para renomear fica como está, como na 5.x.
pub fn disable_mods_on_version_change(game_dir: &Path, mc: &str) -> io::Result<Vec<String>> {
    let file = game_dir.join(VERSION_FILE);
    let previous = match fs::read_to_string(&file) {
        Ok(s) => Some(s.trim().to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut disabled = Vec::new();
    if previous.as_deref().is_some_and(|p| p != mc) {
        let dir = game_dir.join("mods");
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        names.sort();
        for name in names {
            // `.jar.disabled` termina em `.disabled`, então só os ligados passam aqui.
            if !name.to_ascii_lowercase().ends_with(".jar") {
                continue;
            }
            let target = dir.join(format!("{name}{DISABLED}"));
            // O rename do Windows sobrescreve calado; a 5.x recusa para não perder arquivo.
            if target.exists() {
                eprintln!("[mods] {name} não foi desligado: já existe {name}{DISABLED}");
                continue;
            }
            match fs::rename(dir.join(&name), &target) {
                Ok(()) => disabled.push(name),
                Err(e) => eprintln!("[mods] {name} não foi desligado depois da troca de versão: {e}"),
            }
        }
    }
    fs::create_dir_all(game_dir)?;
    fs::write(&file, mc)?;
    Ok(disabled)
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib instance`
Expected: 4 passed.

- [ ] **Step 6: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/lib.rs crates/launcher-core/src/instance.rs
git commit -m "feat(core): pasta do jogo por perfil e mods desligados na troca de versão" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Configurações do jogador

**Files:**
- Create: `crates/launcher-core/src/distro/settings.rs`
- Modify: `crates/launcher-core/src/distro/mod.rs` (lista de módulos)

- [ ] **Step 1: Testes que falham**

Em `crates/launcher-core/src/distro/mod.rs`, acrescentar `pub mod settings;` na lista de `pub mod` (ordem alfabética). Criar `crates/launcher-core/src/distro/settings.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::hash::Algo;

    #[test]
    fn player_settings_cover_configs_but_not_pack_art() {
        for yes in ["options.txt", "servers.dat", "config/bettercombat/client.json5", "config/sodium-options.json", "config\\iris.properties"] {
            assert!(is_player_setting(yes), "{yes}");
        }
        for no in ["config/fancymenu/assets/oblyvium/fundo_menu.png", "config/drippyloadingscreen/options.txt", "resourcepacks/options.txt"] {
            assert!(!is_player_setting(no), "{no}");
        }
    }

    #[test]
    fn empty_zeroed_or_broken_settings_are_not_healthy() {
        let dir = tempfile::tempdir().unwrap();
        let check = |name: &str, body: &[u8]| {
            let p = dir.path().join(name);
            fs::write(&p, body).unwrap();
            is_healthy_setting(&p)
        };
        assert!(check("ok.json", "\u{feff}{\"a\":1}".as_bytes()));
        assert!(check("ok.properties", b"a=1\n"));
        assert!(check("servers.dat", &[10, 0, 0, 9]));
        assert!(!check("vazio.json", b""));
        assert!(!check("zerado.json", &[0; 64]));
        assert!(!check("zerado.properties", &[0; 64]));
        assert!(!check("NCR-Common.json", b"{\"a\":"));
        assert!(!is_healthy_setting(&dir.path().join("nao-existe.json")));
    }

    #[test]
    fn repair_keeps_existing_player_settings_but_fetches_missing_ones_and_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let write = |rel: &str, body: &str| {
            let p = game.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
            p
        };
        let options = write("options.txt", "lang:pt_br\n");
        let sodium = write("config/sodium-options.json", "{}");
        let combat = write("config/bettercombat/client.json5", "{}");
        let menu = write("config/fancymenu/fundo.png", "velho");
        let pack = write("resourcepacks/pack.zip", "velho");
        let iris = game.join("config/iris.properties");
        let asset = |p: &PathBuf| Asset { url: String::new(), path: p.clone(), size: Some(1), hash: Some((Algo::Md5, "0".repeat(32))) };
        // Todos inválidos pelo MD5 (o pack mudou); só os quatro primeiros são configuração do jogador.
        let invalid: Vec<Asset> = [&options, &sodium, &iris, &combat, &menu, &pack].into_iter().map(asset).collect();
        let settings: HashSet<PathBuf> = [&options, &sodium, &iris, &combat].into_iter().cloned().collect();
        let left: Vec<PathBuf> = keep_player_settings(invalid, &settings).into_iter().map(|a| a.path).collect();
        assert_eq!(left, [iris, menu, pack]);
    }
}
```

- [ ] **Step 2: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib distro::settings`
Expected: erro de compilação (funções não existem).

- [ ] **Step 3: Implementar**

Acima dos testes em `crates/launcher-core/src/distro/settings.rs`:

```rust
//! "Preservar as configurações do jogador" (`repairreceiver.js`): opções do jogo, lista de servidores e
//! configs de mods só voltam do pack quando faltam ou estão estragadas, nunca porque o hash mudou.

use crate::download::Asset;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Caminhos exatos na raiz da pasta do jogo, como escritos na distribuição.
const PLAYER_SETTINGS: [&str; 4] = ["options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat"];
/// Arte e layout do menu e da tela de carregamento ficam como o pack manda.
const PACK_BRANDING: [&str; 2] = ["config/fancymenu/", "config/drippyloadingscreen/"];

/// `artifact.path` de um módulo `File` que é configuração do jogador.
pub fn is_player_setting(rel: &str) -> bool {
    let p = rel.replace('\\', "/");
    PLAYER_SETTINGS.contains(&p.as_str()) || (p.starts_with("config/") && !PACK_BRANDING.iter().any(|d| p.starts_with(d)))
}

/// Inteira: lê, não está vazia, sem byte zero (disco cheio deixa o arquivo zerado) e, se `.json`, é JSON
/// válido (com ou sem BOM). `.dat` é binário (NBT): basta ter conteúdo.
pub fn is_healthy_setting(file: &Path) -> bool {
    let Ok(data) = fs::read(file) else { return false };
    if data.is_empty() {
        return false;
    }
    let name = file.to_string_lossy();
    if name.ends_with(".dat") {
        return true;
    }
    if data.contains(&0) {
        return false;
    }
    if name.ends_with(".json") {
        let text = String::from_utf8_lossy(&data);
        return serde_json::from_str::<serde_json::Value>(text.strip_prefix('\u{feff}').unwrap_or(&text)).is_ok();
    }
    true
}

/// Tira dos inválidos as configurações do jogador que estão inteiras.
pub fn keep_player_settings(invalid: Vec<Asset>, settings: &HashSet<PathBuf>) -> Vec<Asset> {
    invalid.into_iter().filter(|a| !(settings.contains(&a.path) && is_healthy_setting(&a.path))).collect()
}
```

- [ ] **Step 4: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib distro::settings`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/distro/mod.rs crates/launcher-core/src/distro/settings.rs
git commit -m "feat(core): configurações do jogador só voltam do pack quando faltam ou estão estragadas" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Arquivos do pack da distribuição

**Files:**
- Modify: `crates/launcher-core/src/distro/mod.rs` (`Artifact`, campo em `Module`, `pub mod files;`, testes)
- Modify: `crates/launcher-core/src/distro/packmods.rs` (helper `m` dos testes)
- Create: `crates/launcher-core/src/distro/files.rs`

- [ ] **Step 1: Testes que falham do `Artifact`**

No `mod tests` de `crates/launcher-core/src/distro/mod.rs`:

```rust
    #[test]
    fn artifact_is_parsed_and_empty_md5_means_no_hash() {
        let m = Module::parse(&json!({ "id": "a:b:1", "type": "Library",
            "artifact": { "url": "https://x/b.jar", "MD5": "AB", "size": 3, "path": "x/b.jar" } }));
        assert_eq!(m.artifact, Some(Artifact { url: "https://x/b.jar".into(), md5: Some("AB".into()), size: Some(3), path: Some("x/b.jar".into()) }));
        let m = Module::parse(&json!({ "id": "s", "type": "File", "artifact": { "url": "u", "MD5": "" } }));
        assert_eq!(m.artifact.unwrap().md5, None);
        assert_eq!(Module::parse(&json!({ "id": "s", "type": "File", "artifact": { "MD5": "aa" } })).artifact, None);
        assert_eq!(Module::parse(&json!({ "id": "s", "type": "File" })).artifact, None);
    }
```

- [ ] **Step 2: Testes que falham do `files`**

Acrescentar `pub mod files;` na lista de `pub mod` de `distro/mod.rs` (ordem alfabética) e criar `crates/launcher-core/src/distro/files.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;

    fn p(base: &str, rel: &str) -> PathBuf {
        rel.split('/').fold(PathBuf::from(base), |acc, c| acc.join(c))
    }

    #[test]
    fn maven_ids_become_paths() {
        assert_eq!(maven_path("net.fabricmc:fabric-loader:0.20.1").as_deref(), Some("net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"));
        assert_eq!(maven_path("g.h:lib:1.0:natives@zip").as_deref(), Some("g/h/lib/1.0/lib-1.0-natives.zip"));
        assert_eq!(maven_path("a.b:mod:2.0+mc26.3@jar").as_deref(), Some("a/b/mod/2.0+mc26.3/mod-2.0+mc26.3.jar"));
        for bad in ["a:b", "a::1", "semdoispontos", "a:b:1@", "a:b:1:c:d"] {
            assert_eq!(maven_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn pack_lists_every_module_where_helios_puts_it() {
        let d = Distribution::parse(json!({ "servers": [{ "id": "srv", "minecraftVersion": "26.3", "modules": [
            { "id": "net.fabricmc:fabric-loader:0.20.1", "type": "Fabric", "artifact": { "url": "u1", "MD5": "AA", "size": 5 },
              "subModules": [{ "id": "26.3-fabric-0.20.1", "type": "VersionManifest", "artifact": { "url": "u2", "MD5": "bb", "size": 2 } }] },
            { "id": "g.h:lib:1.0:natives@zip", "type": "Library", "artifact": { "url": "u3", "MD5": "cc" } },
            { "id": "a.b:mod:2.0@jar", "type": "FabricMod", "required": { "value": false, "def": false }, "artifact": { "url": "u4", "MD5": "dd", "size": 3 } },
            { "id": "x:forge:1", "type": "ForgeMod", "artifact": { "url": "u5", "MD5": "ee" } },
            { "id": "servers.dat", "type": "File", "artifact": { "url": "u6", "path": "servers.dat", "size": 93 } },
            { "id": "opt", "type": "File", "artifact": { "url": "u7", "MD5": "ff", "path": "options.txt" } },
            { "id": "menu", "type": "File", "artifact": { "url": "u8", "MD5": "11", "path": "config/fancymenu/a.png" } },
            { "id": "fora", "type": "File", "artifact": { "url": "u9", "MD5": "22", "path": "../fora.txt" } },
            { "id": "sem-arquivo", "type": "File" }
        ]}]}))
        .unwrap();
        let pack = pack(d.server("srv").unwrap(), Path::new("C"), Path::new("G"));
        let md5 = |h: &str| Some((Algo::Md5, h.to_string()));
        let got: Vec<(String, PathBuf, Option<(Algo, String)>, Option<u64>)> =
            pack.assets.iter().map(|a| (a.url.clone(), a.path.clone(), a.hash.clone(), a.size)).collect();
        assert_eq!(got, vec![
            ("u1".into(), p("C", "libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"), md5("AA"), Some(5)),
            ("u2".into(), p("C", "versions/26.3-fabric-0.20.1/26.3-fabric-0.20.1.json"), md5("bb"), Some(2)),
            ("u3".into(), p("C", "libraries/g/h/lib/1.0/lib-1.0-natives.zip"), md5("cc"), None),
            ("u4".into(), p("C", "mods/fabric/a/b/mod/2.0/mod-2.0.jar"), md5("dd"), Some(3)),
            ("u5".into(), p("C", "modstore/x/forge/1/forge-1.jar"), md5("ee"), None),
            ("u6".into(), p("G", "servers.dat"), None, Some(93)),
            ("u7".into(), p("G", "options.txt"), md5("ff"), None),
            ("u8".into(), p("G", "config/fancymenu/a.png"), md5("11"), None),
        ]);
        assert_eq!(pack.settings, HashSet::from([p("G", "servers.dat"), p("G", "options.txt")]));
    }
}
```

- [ ] **Step 3: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib distro`
Expected: erro de compilação (`Artifact`, `maven_path`, `pack` não existem).

- [ ] **Step 4: `Artifact` no `Module`**

Em `crates/launcher-core/src/distro/mod.rs`, depois de `struct Required`:

```rust
/// `artifact` de um módulo: de onde baixar e como conferir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub url: String,
    /// MD5 em hex. `None` (ausente ou vazio): basta o arquivo existir, como o `servers.dat`.
    pub md5: Option<String>,
    pub size: Option<u64>,
    /// Caminho relativo; sem ele, o caminho sai do id Maven.
    pub path: Option<String>,
}

impl Artifact {
    fn parse(v: &Value) -> Option<Artifact> {
        Some(Artifact {
            url: v["url"].as_str()?.to_string(),
            md5: v["MD5"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            size: v["size"].as_u64(),
            path: v["path"].as_str().map(str::to_string),
        })
    }
}
```

No `struct Module`, depois de `sub_modules`:

```rust
    /// `None` sem `artifact.url`: o módulo não tem o que baixar.
    pub artifact: Option<Artifact>,
```

Em `Module::parse`, depois da linha de `sub_modules`:

```rust
            artifact: Artifact::parse(&v["artifact"]),
```

Em `crates/launcher-core/src/distro/packmods.rs`, no `Module { ... }` do helper `m` dos testes, acrescentar `artifact: None,`.

- [ ] **Step 5: `files.rs`**

Acima dos testes em `crates/launcher-core/src/distro/files.rs`:

```rust
//! Onde cada módulo da distribuição fica no disco (`DistributionFactory.resolveLocalPath` + `MavenUtil` do
//! helios) e a lista do pack de um servidor (`DistributionIndexProcessor.validateModules`).

use super::{settings, Module, Server};
use crate::download::hash::Algo;
use crate::download::{safe_join, Asset};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `grupo:artefato:versão[:classificador][@extensão]` → `grupo/em/pastas/artefato/versão/artefato-versão[-classificador].ext`
/// (extensão padrão `jar`). `None` fora desse formato.
pub fn maven_path(id: &str) -> Option<String> {
    let (coords, ext) = id.split_once('@').unwrap_or((id, "jar"));
    let p: Vec<&str> = coords.split(':').collect();
    if !(3..=4).contains(&p.len()) || p.iter().any(|s| s.is_empty()) || ext.is_empty() || ext.contains(['@', ':']) {
        return None;
    }
    let classifier = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{}/{}/{}/{}-{}{classifier}.{ext}", p[0].replace('.', "/"), p[1], p[2], p[1], p[2]))
}

/// `VersionManifest` em `versions/<id>/<id>.json`; bibliotecas e loaders em `libraries/`; mods Forge/Lite em
/// `modstore/`; mods Fabric em `mods/fabric/`; `File` e o resto na pasta do jogo.
/// `None` se o caminho (vem de JSON remoto) sairia da pasta ou se não há caminho nem id Maven.
pub fn local_path(m: &Module, common: &Path, game_dir: &Path) -> Option<PathBuf> {
    if m.kind == "VersionManifest" {
        return safe_join(common, &format!("versions/{0}/{0}.json", m.id));
    }
    let rel = match m.artifact.as_ref().and_then(|a| a.path.clone()) {
        Some(p) => p,
        None => maven_path(&m.id)?,
    };
    let base = match m.kind.as_str() {
        "Library" | "Forge" | "ForgeHosted" | "Fabric" | "LiteLoader" => common.join("libraries"),
        "ForgeMod" | "LiteMod" => common.join("modstore"),
        "FabricMod" => common.join("mods").join("fabric"),
        _ => game_dir.to_path_buf(),
    };
    safe_join(&base, &rel)
}

pub struct Pack {
    pub assets: Vec<Asset>,
    /// Arquivos `File` que são configuração do jogador (`settings::is_player_setting`).
    pub settings: HashSet<PathBuf>,
}

/// Todos os módulos e submódulos, opcionais e desligados incluídos: o helios confere e baixa todos.
pub fn pack(server: &Server, common: &Path, game_dir: &Path) -> Pack {
    let mut out = Pack { assets: Vec::new(), settings: HashSet::new() };
    walk(&server.modules, common, game_dir, &mut out);
    out
}

fn walk(modules: &[Module], common: &Path, game_dir: &Path, out: &mut Pack) {
    for m in modules {
        match (&m.artifact, local_path(m, common, game_dir)) {
            (Some(a), Some(path)) => {
                if m.kind == "File" && settings::is_player_setting(a.path.as_deref().unwrap_or("")) {
                    out.settings.insert(path.clone());
                }
                out.assets.push(Asset { url: a.url.clone(), path, size: a.size, hash: a.md5.clone().map(|h| (Algo::Md5, h)) });
            }
            _ => eprintln!("[distro] módulo {} sem arquivo válido para baixar; ficou de fora", m.id),
        }
        walk(&m.sub_modules, common, game_dir, out);
    }
}
```

- [ ] **Step 6: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib distro`
Expected: todos os testes de `distro` passam, incluindo os 3 novos.

- [ ] **Step 7: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/distro/mod.rs crates/launcher-core/src/distro/packmods.rs crates/launcher-core/src/distro/files.rs
git commit -m "feat(core): lista dos arquivos do pack da distribuição igual ao helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Formatos e assinatura do conteúdo

**Files:**
- Create: `crates/launcher-core/src/content/mod.rs`
- Create: `crates/launcher-core/src/content/format.rs`
- Create: `crates/launcher-core/src/content/sig.rs`
- Modify: `crates/launcher-core/src/lib.rs`

- [ ] **Step 1: Módulo**

`crates/launcher-core/src/content/mod.rs`:

```rust
//! Conteúdo assinado do Oblyvium (`core/conteudo.js`): o pack da rede e a loja de arquivos por hash, sempre
//! dentro de `<pasta do jogo>/oblyvium/`. Nunca apaga nada.

pub mod format;
pub mod sig;

pub use sig::Keys;

/// Endereço do conteúdo, com `/` no fim.
pub const BASE: &str = "https://launcher.oblyvium.com.br/conteudo/";
```

E `pub mod content;` em `src/lib.rs` (ordem alfabética, depois de `config`).

- [ ] **Step 2: Testes que falham do formato**

`crates/launcher-core/src/content/format.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_reads_paths_and_hashes() {
        let a = "a".repeat(64);
        let text = format!("oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\narquivo {a} 3 modelos/x.obm\n");
        assert_eq!(parse_manifest(&text).unwrap(), vec![StoreFile { sha256: a.clone(), size: Some(3), path: "modelos/x.obm".into() }]);
        assert!(parse_manifest("outra coisa").is_err());
    }

    #[test]
    fn manifest_details_match_5x() {
        let a = "a".repeat(64);
        // Linhas 1–3 não são conferidas; linha vazia é pulada; caminho com espaço; tamanho inválido vira None.
        let text = format!("oblyvium-manifesto 1\nqualquer\ncoisa\naqui\n\narquivo {a} x pasta/com espaço.obm\n");
        assert_eq!(parse_manifest(&text).unwrap(), vec![StoreFile { sha256: a.clone(), size: None, path: "pasta/com espaço.obm".into() }]);
        // Com CRLF a primeira linha não bate.
        assert!(parse_manifest(&format!("oblyvium-manifesto 1\r\na\nb\nc\narquivo {a} 1 x\n")).is_err());
        for bad in [format!("arquivo {} 1 x", a.to_uppercase()), format!("arquivo {a} 1"), format!("outro {a} 1 x")] {
            assert!(parse_manifest(&format!("oblyvium-manifesto 1\na\nb\nc\n{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn network_list_reads_pack_and_covers() {
        let (b, c, d) = ("b".repeat(64), "c".repeat(40), "d".repeat(40));
        let text = format!("oblyvium-rede 1\npack {b} 10\ncobre {c}\ncobre {d}\n");
        assert_eq!(parse_network(&text).unwrap(), NetworkList { sha256: b.clone(), size: Some(10), covers: vec![c.clone(), d] });
        assert!(parse_network(&format!("oblyvium-rede 1\ncobre {c}\n")).is_err());
        assert!(parse_network(&format!("oblyvium-manifesto 1\npack {b} 10\n")).is_err());
    }

    #[test]
    fn network_list_accepts_crlf_and_the_last_pack_wins() {
        let (b, e) = ("b".repeat(64), "e".repeat(64));
        let text = format!("oblyvium-rede 1\r\npack {b} 1\r\n\r\npack {e} 2\r\n");
        assert_eq!(parse_network(&text).unwrap(), NetworkList { sha256: e, size: Some(2), covers: vec![] });
        assert!(parse_network(&format!("oblyvium-rede 1\npack {b} 1\ncobre {}\n", "C".repeat(40))).is_err());
    }
}
```

- [ ] **Step 3: Testes que falham da assinatura**

`crates/launcher-core/src/content/sig.rs`, só os testes (o `test_keys` é usado também pela Task 5):

```rust
#[cfg(test)]
pub(crate) mod test_keys {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    /// Par novo a cada teste: nenhuma chave privada fica no repositório.
    pub fn pair() -> (Ed25519KeyPair, [u8; 32]) {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let raw: [u8; 32] = kp.public_key().as_ref().try_into().unwrap();
        (kp, raw)
    }

    pub fn sign(kp: &Ed25519KeyPair, data: &[u8]) -> String {
        STANDARD.encode(kp.sign(data).as_ref())
    }

    pub fn spki(raw: &[u8; 32]) -> String {
        let mut der = super::SPKI_HEADER.to_vec();
        der.extend_from_slice(raw);
        STANDARD.encode(der)
    }
}

#[cfg(test)]
mod tests {
    use super::test_keys::{pair, sign, spki};
    use super::*;

    #[test]
    fn production_keys_parse() {
        let k = Keys::production();
        assert_eq!((k.store.len(), k.network.len()), (2, 1));
    }

    #[test]
    fn foreign_key_does_not_verify() {
        let (kp, _) = pair();
        assert!(!verify_any(b"conteudo", &sign(&kp, b"conteudo"), &Keys::production().store));
    }

    #[test]
    fn network_list_verifies_only_with_its_key() {
        let (kp, raw) = pair();
        let key = raw_key(&spki(&raw)).unwrap();
        assert_eq!(key, raw);
        let s = sign(&kp, b"oblyvium-rede 1");
        assert!(verify_any(b"oblyvium-rede 1", &s, &[key]));
        assert!(!verify_any(b"oblyvium-rede 1", &s, &Keys::production().store));
        assert!(!verify_any(b"oblyvium-rede 2", &s, &[key]));
    }

    #[test]
    fn signature_base64_is_lenient_and_junk_does_not_verify() {
        let (kp, raw) = pair();
        let bytes = STANDARD.decode(sign(&kp, b"x")).unwrap();
        assert!(verify_any(b"x", &format!(" {}\n", URL_SAFE_NO_PAD.encode(&bytes)), &[raw]));
        assert!(verify_any(b"x", &STANDARD_NO_PAD.encode(&bytes), &[raw]));
        assert!(!verify_any(b"x", "não é base64", &[raw]));
        assert!(!verify_any(b"x", "", &[raw]));
    }

    #[test]
    fn spki_with_wrong_header_or_length_is_refused() {
        assert_eq!(raw_key("AAAA"), None);
        assert_eq!(raw_key(&STANDARD.encode([0u8; 44])), None);
    }
}
```

- [ ] **Step 4: Ver falhar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib content`
Expected: erro de compilação.

- [ ] **Step 5: Implementar o formato**

Acima dos testes em `format.rs`:

```rust
//! Formatos de texto do conteúdo: manifesto da loja (`lerManifesto`) e lista do pack da rede (`lerRede`).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFile {
    pub sha256: String,
    /// `None` se o número não vale (a 5.x guarda `NaN`).
    pub size: Option<u64>,
    /// Lido e guardado, mas o launcher nunca usa: quem lê a loja é o jogo.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkList {
    pub sha256: String,
    pub size: Option<u64>,
    /// sha1 que o pack "cobre", gravados em `cobre.txt` para o jogo.
    pub covers: Vec<String>,
}

fn lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_sha256(s: &str) -> bool {
    lower_hex(s, 64)
}

pub fn is_sha1(s: &str) -> bool {
    lower_hex(s, 40)
}

/// `oblyvium-manifesto 1`; linhas 1–3 ignoradas; depois `arquivo <sha256> <tamanho> <caminho com espaços>`.
/// Separa só por `\n`: com CRLF a primeira linha não bate e o manifesto é recusado, como na 5.x.
pub fn parse_manifest(text: &str) -> Result<Vec<StoreFile>, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines[0] != "oblyvium-manifesto 1" {
        return Err("manifesto inválido".into());
    }
    let mut out = Vec::new();
    for line in lines.iter().skip(4) {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() < 4 || parts[0] != "arquivo" || !is_sha256(parts[1]) {
            return Err(format!("linha inválida no manifesto: {line}"));
        }
        out.push(StoreFile { sha256: parts[1].into(), size: parts[2].parse().ok(), path: parts[3..].join(" ") });
    }
    Ok(out)
}

/// `oblyvium-rede 1`, depois `pack <sha256> <tamanho>` (o último vale) e `cobre <sha1>`. Linhas aparadas
/// (CRLF serve) e vazias puladas.
pub fn parse_network(text: &str) -> Result<NetworkList, String> {
    let lines: Vec<&str> = text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.first() != Some(&"oblyvium-rede 1") {
        return Err("lista do pack da rede inválida".into());
    }
    let mut pack = None;
    let mut covers = Vec::new();
    for line in &lines[1..] {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            ["pack", h, size] if is_sha256(h) => pack = Some((h.to_string(), size.parse().ok())),
            ["cobre", h] if is_sha1(h) => covers.push(h.to_string()),
            _ => return Err(format!("linha inválida na lista do pack da rede: {line}")),
        }
    }
    let (sha256, size) = pack.ok_or("lista do pack da rede sem pack")?;
    Ok(NetworkList { sha256, size, covers })
}
```

- [ ] **Step 6: Implementar a assinatura**

Acima dos testes em `sig.rs`:

```rust
//! Assinaturas Ed25519 do conteúdo (`assinaturaConfere`): sobre os bytes crus do arquivo, sem prehash;
//! uma chave que confira basta.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::signature::{UnparsedPublicKey, ED25519};

/// Chaves públicas dos manifestos da loja (base64 de SPKI DER), as mesmas da 5.4.2 (`conteudo.js:10-13`).
const STORE_KEYS: [&str; 2] = [
    "MCowBQYDK2VwAyEAAM3cikwPnorZmBSPZJgucGPI3hutH7zpg2fmw5SSmHM=",
    "MCowBQYDK2VwAyEAKdewBz5AHOuwJ9ImHCOlCQ5xgV8IXAr0JgLCObKQ5AA=",
];
/// Chave do pack da rede (`conteudo.js:14-16`): não confere manifesto, e as da loja não conferem o pack.
const NETWORK_KEYS: [&str; 1] = ["MCowBQYDK2VwAyEADRvqKApqa6Bs050Je1rm3Pdfm7AQnWG3Q9nAo5avaEY="];
/// Cabeçalho fixo do SPKI de uma chave Ed25519; os 32 bytes seguintes são a chave.
const SPKI_HEADER: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

pub struct Keys {
    pub store: Vec<[u8; 32]>,
    pub network: Vec<[u8; 32]>,
}

impl Keys {
    pub fn production() -> Keys {
        Keys {
            store: STORE_KEYS.into_iter().filter_map(raw_key).collect(),
            network: NETWORK_KEYS.into_iter().filter_map(raw_key).collect(),
        }
    }
}

/// Os 32 bytes da chave dentro do SPKI em base64.
pub fn raw_key(spki_b64: &str) -> Option<[u8; 32]> {
    let der = STANDARD.decode(spki_b64.trim()).ok()?;
    if der.len() != 44 || der[..12] != SPKI_HEADER[..] {
        return None;
    }
    der[12..].try_into().ok()
}

/// Como o `Buffer.from(…, 'base64')` do Node: aceita sem `=` e o alfabeto de URL.
fn decode(signature: &str) -> Option<Vec<u8>> {
    let s = signature.trim();
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD].iter().find_map(|e| e.decode(s).ok())
}

/// Assinatura que não decodifica conta como "não confere", nunca como erro.
pub fn verify_any(data: &[u8], signature_b64: &str, keys: &[[u8; 32]]) -> bool {
    let Some(sig) = decode(signature_b64) else { return false };
    keys.iter().any(|k| UnparsedPublicKey::new(&ED25519, k).verify(data, &sig).is_ok())
}
```

- [ ] **Step 7: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib content`
Expected: 9 passed.

- [ ] **Step 8: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/lib.rs crates/launcher-core/src/content
git commit -m "feat(core): formatos e assinatura Ed25519 do conteúdo do Oblyvium" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Sincronizar a rede e a loja

**Files:**
- Modify: `crates/launcher-core/src/download/mod.rs` (`Events`, `write_atomic`)
- Modify: `crates/launcher-core/src/mojang/index.rs` (usa `download::write_atomic`)
- Modify: `crates/launcher-core/src/download/verify.rs` (`remember`)
- Create: `crates/launcher-core/src/content/sync.rs`
- Modify: `crates/launcher-core/src/content/mod.rs`

- [ ] **Step 1: `Events` e `write_atomic` no `download`**

Em `crates/launcher-core/src/download/mod.rs`, depois de `struct Asset`:

```rust
/// Avisos para a interface enquanto um servidor é preparado.
pub struct Events<'a> {
    /// Frase curta em pt-BR ("Baixando arquivos..").
    pub status: &'a (dyn Fn(&str) + Sync),
    pub progress: &'a (dyn Fn(engine::Progress) + Sync),
}

/// Grava inteiro num `.part` ao lado e troca pelo final (quem lê nunca vê o arquivo pela metade).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Não foi possível gravar {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    std::fs::write(&tmp, bytes).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(fail)
}
```

Em `crates/launcher-core/src/mojang/index.rs`, apagar a função privada `write_atomic` (é a mesma) e trocar `use crate::download::safe_join;` por `use crate::download::{safe_join, write_atomic};`. Se `std::fs` ou `Path` ficarem sem uso lá, o compilador avisa: tire só o que ficar sem uso.

- [ ] **Step 2: `remember` no `verify`**

Teste no `mod tests` de `crates/launcher-core/src/download/verify.rs`:

```rust
    #[test]
    fn remembered_files_pass_the_quick_check_without_being_read() {
        use crate::download::hash::Algo;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.bin");
        std::fs::write(&f, b"abc").unwrap();
        // Hash errado de propósito: a conferência rápida confia no cache e não lê o arquivo; a completa lê.
        let a = Asset { url: String::new(), path: f, size: None, hash: Some((Algo::Sha1, "0".repeat(40))) };
        let cache = Mutex::new(VerifyCache::load(&dir.path().join("c.json")));
        remember(&cache, std::slice::from_ref(&a));
        assert!(invalid(std::slice::from_ref(&a), Mode::Quick, &cache, &|_, _| {}).is_empty());
        assert_eq!(invalid(std::slice::from_ref(&a), Mode::Full, &cache, &|_, _| {}).len(), 1);
    }
```

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib download::verify` → erro de compilação (`remember` não existe).

Implementar em `verify.rs`, depois de `invalid`:

```rust
/// Põe no cache arquivos que acabaram de chegar pelo motor, que já conferiu o hash: não lê de novo.
pub fn remember(cache: &Mutex<VerifyCache>, assets: &[Asset]) {
    let mut c = cache.lock().unwrap_or_else(PoisonError::into_inner);
    for a in assets {
        if let (Some((_, want)), Ok(meta)) = (&a.hash, fs::metadata(&a.path)) {
            c.record(&a.path, &meta, want);
        }
    }
}
```

Run de novo → passa.

- [ ] **Step 3: Testes que falham da sincronização**

Em `crates/launcher-core/src/content/mod.rs`, acrescentar:

```rust
mod sync;

pub use sync::{sync_network, sync_store, Remote};
```

Criar `crates/launcher-core/src/content/sync.rs` só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::sig::test_keys::{pair, sign};
    use crate::download::client;
    use crate::testserver::{serve_routes, Route};
    use ring::signature::Ed25519KeyPair;

    fn sha(s: &str) -> String {
        hex_of(Algo::Sha256, s.as_bytes())
    }

    struct Fx {
        keys: Keys,
        store: Ed25519KeyPair,
        net: Ed25519KeyPair,
    }

    fn fx() -> Fx {
        let (store, s) = pair();
        let (net, n) = pair();
        Fx { keys: Keys { store: vec![s], network: vec![n] }, store, net }
    }

    #[derive(Clone, Copy)]
    enum Which {
        Network,
        Store,
    }

    /// Roda a sincronização e devolve o resultado e os avisos de status.
    async fn run(which: Which, base: &str, keys: &Keys, game: &Path) -> (Result<bool, String>, Vec<String>) {
        let client = client("teste").unwrap();
        let cancel = AtomicBool::new(false);
        let r = Remote { client: &client, base, keys, retry_delay: Duration::from_millis(10), cancel: &cancel };
        let cache = Mutex::new(VerifyCache::load(&game.join("nada.json")));
        let seen = Mutex::new(Vec::new());
        let status = |s: &str| seen.lock().unwrap().push(s.to_string());
        let ev = Events { status: &status, progress: &|_| {} };
        let out = match which {
            Which::Network => sync_network(&r, game, &cache, &ev).await,
            Which::Store => sync_store(&r, game, &cache, &ev).await,
        };
        (out, seen.into_inner().unwrap())
    }

    fn net_routes(f: &Fx, list: &str, zip: &str) -> Vec<Route> {
        vec![
            Route::new("/rede/atual.txt", 200, list),
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.net, list.as_bytes())),
            Route::new(&format!("/rede/{}.zip", sha(zip)), 200, zip),
        ]
    }

    fn net_list(zip: &str, covers: &str) -> String {
        format!("oblyvium-rede 1\npack {} {}\ncobre {covers}\n", sha(zip), zip.len())
    }

    #[tokio::test]
    async fn network_pack_is_downloaded_and_covers_written() {
        let f = fx();
        let c = "c".repeat(40);
        let srv = serve_routes(net_routes(&f, &net_list("zip", &c), "zip"));
        let game = tempfile::tempdir().unwrap();
        let (out, statuses) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        let dir = game.path().join("oblyvium/conteudo/rede");
        assert_eq!(fs::read_to_string(dir.join("principal.zip")).unwrap(), "zip");
        assert_eq!(fs::read_to_string(dir.join("cobre.txt")).unwrap(), format!("{c}\n"));
        assert_eq!(statuses, ["Baixando as texturas do Oblyvium"]);
    }

    #[tokio::test]
    async fn unchanged_network_pack_is_not_downloaded_again() {
        let f = fx();
        let srv = serve_routes(net_routes(&f, &net_list("zip", &"c".repeat(40)), "zip"));
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/conteudo/rede");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("principal.zip"), "zip").unwrap();
        let (out, statuses) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        assert!(statuses.is_empty());
        assert!(!srv.requests().iter().any(|q| q.path.ends_with(".zip")));
    }

    #[tokio::test]
    async fn bad_network_signature_keeps_the_old_pack() {
        let f = fx();
        let list = net_list("zip", &"c".repeat(40));
        let srv = serve_routes(vec![
            Route::new("/rede/atual.txt", 200, &list),
            // Assinada com a chave da loja: não vale para a rede.
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.store, list.as_bytes())),
        ]);
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/conteudo/rede");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("principal.zip"), "velho").unwrap();
        let (out, _) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(false));
        assert_eq!(fs::read_to_string(dir.join("principal.zip")).unwrap(), "velho");
        assert!(!dir.join("cobre.txt").exists());
    }

    #[tokio::test]
    async fn missing_lists_are_not_an_error_and_write_nothing() {
        let f = fx();
        let srv = serve_routes(vec![]);
        let game = tempfile::tempdir().unwrap();
        for which in [Which::Network, Which::Store] {
            let (out, _) = run(which, &format!("{}/", srv.base), &f.keys, game.path()).await;
            assert_eq!(out, Ok(false));
        }
        assert!(!game.path().join("oblyvium").exists());
    }

    #[tokio::test]
    async fn network_pack_with_wrong_bytes_fails() {
        let f = fx();
        let list = net_list("zip", &"c".repeat(40));
        let srv = serve_routes(vec![
            Route::new("/rede/atual.txt", 200, &list),
            Route::new("/rede/atual.txt.sig", 200, &sign(&f.net, list.as_bytes())),
            Route::new(&format!("/rede/{}.zip", sha("zip")), 200, "zap"),
        ]);
        let game = tempfile::tempdir().unwrap();
        let (out, _) = run(Which::Network, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert!(out.is_err());
    }

    fn manifest_text(files: &[(&str, &str)]) -> String {
        let mut t = String::from("oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\n");
        for (body, path) in files {
            t.push_str(&format!("arquivo {} {} {path}\n", sha(body), body.len()));
        }
        t
    }

    /// Hash do manifesto e as rotas dele e da assinatura.
    fn manifest_routes(kp: &Ed25519KeyPair, text: &str) -> (String, Vec<Route>) {
        let h = sha(text);
        let routes = vec![
            Route::new(&format!("/manifestos/{h}.manifesto"), 200, text),
            Route::new(&format!("/manifestos/{h}.manifesto.sig"), 200, &sign(kp, text.as_bytes())),
        ];
        (h, routes)
    }

    fn store_route(body: &str) -> Route {
        let h = sha(body);
        Route::new(&format!("/loja/{}/{h}", &h[..2]), 200, body)
    }

    fn in_store(game: &Path, body: &str) -> PathBuf {
        let h = sha(body);
        game.join("oblyvium/loja").join(&h[..2]).join(&h)
    }

    #[tokio::test]
    async fn store_takes_signed_manifests_and_their_files() {
        let f = fx();
        let (a, ra) = manifest_routes(&f.store, &manifest_text(&[("x", "modelos/x.obm"), ("y", "pasta com espaço/y.obm")]));
        let (b, rb) = manifest_routes(&f.store, &manifest_text(&[("x", "outro/x.obm")]));
        let (other, _) = pair();
        let (c, rc) = manifest_routes(&other, &manifest_text(&[("z", "z.obm")]));
        let mut routes = vec![
            Route::new("/em-uso.txt", 200, &format!("{a}\n{c}\nnão é hash\n{b}\n")),
            store_route("x"),
            store_route("y"),
            store_route("z"),
        ];
        routes.extend(ra);
        routes.extend(rb);
        routes.extend(rc);
        let srv = serve_routes(routes);
        let game = tempfile::tempdir().unwrap();
        let (out, statuses) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        let root = game.path().join("oblyvium");
        assert_eq!(fs::read_to_string(root.join("em-uso.txt")).unwrap(), format!("{a}\n{b}\n"));
        assert_eq!(fs::read_to_string(in_store(game.path(), "x")).unwrap(), "x");
        assert_eq!(fs::read_to_string(in_store(game.path(), "y")).unwrap(), "y");
        assert!(!in_store(game.path(), "z").exists());
        assert!(root.join(format!("manifestos/{a}.manifesto.sig")).exists());
        assert!(!root.join(format!("manifestos/{c}.manifesto")).exists());
        let x = sha("x");
        assert_eq!(srv.requests().iter().filter(|q| q.path.ends_with(&x)).count(), 1);
        assert_eq!(statuses, ["Baixando o conteúdo do Oblyvium"]);
    }

    #[tokio::test]
    async fn local_manifest_that_still_verifies_is_not_downloaded() {
        let f = fx();
        let text = manifest_text(&[("x", "x.obm")]);
        let a = sha(&text);
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("oblyvium/manifestos");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{a}.manifesto")), &text).unwrap();
        fs::write(dir.join(format!("{a}.manifesto.sig")), sign(&f.store, text.as_bytes())).unwrap();
        let srv = serve_routes(vec![Route::new("/em-uso.txt", 200, &format!("{a}\n")), store_route("x")]);
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert_eq!(out, Ok(true));
        assert!(!srv.requests().iter().any(|q| q.path.starts_with("/manifestos/")));
        assert_eq!(fs::read_to_string(in_store(game.path(), "x")).unwrap(), "x");
    }

    #[tokio::test]
    async fn store_file_with_wrong_bytes_fails() {
        let f = fx();
        let (a, ra) = manifest_routes(&f.store, &manifest_text(&[("x", "x.obm")]));
        let x = sha("x");
        let mut routes = vec![Route::new("/em-uso.txt", 200, &format!("{a}\n")), Route::new(&format!("/loja/{}/{x}", &x[..2]), 200, "w")];
        routes.extend(ra);
        let srv = serve_routes(routes);
        let game = tempfile::tempdir().unwrap();
        let (out, _) = run(Which::Store, &format!("{}/", srv.base), &f.keys, game.path()).await;
        assert!(out.is_err());
        assert!(!game.path().join("oblyvium/em-uso.txt").exists());
    }
}
```

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib content::sync` → erro de compilação.

- [ ] **Step 4: Implementar**

Acima dos testes em `sync.rs`:

```rust
//! Pack da rede (`sincronizarRede`) e loja (`sincronizar`). Falha da lista ou da assinatura não impede o jogo
//! de abrir (fica o que já está na pasta); arquivo que chega diferente impede.

use super::format::{is_sha256, parse_manifest, parse_network, StoreFile};
use super::sig::{verify_any, Keys};
use crate::download::cache::VerifyCache;
use crate::download::engine::{self, DlError};
use crate::download::hash::{hex_of, Algo};
use crate::download::{verify, write_atomic, Asset, Events};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// Status que o `got` da 5.x repete.
const RETRY_STATUS: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];
/// Arquivos da loja ao mesmo tempo, como a 5.x.
const STORE_CONCURRENCY: usize = 12;

pub struct Remote<'a> {
    pub client: &'a reqwest::Client,
    /// Termina em `/` (`content::BASE`).
    pub base: &'a str,
    pub keys: &'a Keys,
    /// Espera antes da 2ª tentativa; a da 3ª é o dobro (a 5.x: 1 s e 2 s).
    pub retry_delay: Duration,
    pub cancel: &'a AtomicBool,
}

impl Remote<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    /// Arquivo pequeno, com as regras do `got` da 5.x: sem cache, 120 s no total, até 2 tentativas a mais
    /// em erro de rede ou nos status que ele repete.
    async fn fetch(&self, rel: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}{rel}", self.base);
        let mut wait = self.retry_delay;
        let mut attempt = 0;
        loop {
            if self.cancelled() {
                return Err(DlError::Cancelled.to_string());
            }
            let sent = self.client.get(&url).header("cache-control", "no-cache").timeout(Duration::from_secs(120)).send().await;
            let err = match sent {
                Ok(res) if res.status().is_success() => match res.bytes().await {
                    Ok(b) => return Ok(b.to_vec()),
                    Err(e) => DlError::Network { url: url.clone(), message: e.to_string() }.to_string(),
                },
                Ok(res) => {
                    let status = res.status().as_u16();
                    let msg = DlError::Http { url: url.clone(), status }.to_string();
                    if !RETRY_STATUS.contains(&status) {
                        return Err(msg);
                    }
                    msg
                }
                Err(e) if e.is_builder() => return Err(DlError::Network { url, message: e.to_string() }.to_string()),
                Err(e) => DlError::Network { url: url.clone(), message: e.to_string() }.to_string(),
            };
            if attempt == 2 {
                return Err(err);
            }
            attempt += 1;
            tokio::time::sleep(wait).await;
            wait *= 2;
        }
    }

    /// O jogo abre com o que já está na pasta; cancelar, não.
    fn skipped(&self, what: &str, e: &str) -> Result<bool, String> {
        if self.cancelled() {
            return Err(DlError::Cancelled.to_string());
        }
        eprintln!("[conteúdo] {what}: {e}; o jogo abre com o que já está na instância.");
        Ok(false)
    }
}

/// Um por linha, com `\n` no fim (lista vazia vira só `\n`), como a 5.x grava.
fn lines<S: AsRef<str>>(items: &[S]) -> String {
    let mut s = items.iter().map(AsRef::as_ref).collect::<Vec<_>>().join("\n");
    s.push('\n');
    s
}

async fn download(r: &Remote<'_>, files: &[Asset], concurrency: usize, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<(), String> {
    let opts = engine::Options { concurrency, ..engine::Options::default() };
    engine::download_all(r.client, files, &opts, r.cancel, ev.progress).await.map_err(|e| e.to_string())?;
    verify::remember(cache, files);
    Ok(())
}

/// `<jogo>/oblyvium/conteudo/rede/principal.zip` (o pack assinado da rede) e `cobre.txt`.
/// `Ok(false)` se a lista não veio ou não confere.
pub async fn sync_network(r: &Remote<'_>, game_dir: &Path, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<bool, String> {
    let dir = game_dir.join("oblyvium").join("conteudo").join("rede");
    let fetched = async { Ok::<_, String>((r.fetch("rede/atual.txt").await?, r.fetch("rede/atual.txt.sig").await?)) }.await;
    let (list, signature) = match fetched {
        Ok(x) => x,
        Err(e) => return r.skipped("pack da rede: lista indisponível", &e),
    };
    if !verify_any(&list, &String::from_utf8_lossy(&signature), &r.keys.network) {
        return r.skipped("pack da rede", "assinatura inválida");
    }
    let net = match parse_network(&String::from_utf8_lossy(&list)) {
        Ok(n) => n,
        Err(e) => return r.skipped("pack da rede", &e),
    };
    let zip = Asset {
        url: format!("{}rede/{}.zip", r.base, net.sha256),
        path: dir.join("principal.zip"),
        size: net.size,
        hash: Some((Algo::Sha256, net.sha256.clone())),
    };
    let zip = slice::from_ref(&zip);
    if !verify::invalid(zip, verify::Mode::Quick, cache, &|_, _| {}).is_empty() {
        (ev.status)("Baixando as texturas do Oblyvium");
        download(r, zip, 1, cache, ev).await?;
    }
    write_atomic(&dir.join("cobre.txt"), lines(&net.covers).as_bytes())?;
    Ok(true)
}

/// `loja/<2 primeiros>/<sha256>`, sem extensão (`caminhoNaLoja`).
fn store_asset(base: &str, root: &Path, f: &StoreFile) -> Asset {
    let (dir, h) = (&f.sha256[..2], &f.sha256);
    Asset {
        url: format!("{base}loja/{dir}/{h}"),
        path: root.join("loja").join(dir).join(h),
        size: f.size,
        hash: Some((Algo::Sha256, h.clone())),
    }
}

fn manifest_ok(data: &[u8], signature: &str, hash: &str, keys: &Keys) -> bool {
    hex_of(Algo::Sha256, data) == hash && verify_any(data, signature, &keys.store)
}

/// O manifesto `hash`: a cópia local se ainda confere, senão a do servidor. `None` se a do servidor não confere.
/// Só grava o que veio do servidor, conferiu e foi lido sem erro.
async fn manifest(r: &Remote<'_>, root: &Path, hash: &str) -> Result<Option<Vec<StoreFile>>, String> {
    let dir = root.join("manifestos");
    let (file, sig_file): (PathBuf, PathBuf) = (dir.join(format!("{hash}.manifesto")), dir.join(format!("{hash}.manifesto.sig")));
    if let (Ok(data), Ok(signature)) = (fs::read(&file), fs::read_to_string(&sig_file)) {
        if manifest_ok(&data, &signature, hash, r.keys) {
            return parse_manifest(&String::from_utf8_lossy(&data)).map(Some);
        }
    }
    let data = r.fetch(&format!("manifestos/{hash}.manifesto")).await?;
    let signature = String::from_utf8_lossy(&r.fetch(&format!("manifestos/{hash}.manifesto.sig")).await?).into_owned();
    if !manifest_ok(&data, &signature, hash, r.keys) {
        return Ok(None);
    }
    let files = parse_manifest(&String::from_utf8_lossy(&data))?;
    write_atomic(&file, &data)?;
    write_atomic(&sig_file, signature.as_bytes())?;
    Ok(Some(files))
}

/// Manifestos em uso (`em-uso.txt` do servidor, cada um conferido pelo hash do nome e pela assinatura) e os
/// arquivos deles na loja. Grava `em-uso.txt` local com os aceitos. `Ok(false)` se a lista não veio.
pub async fn sync_store(r: &Remote<'_>, game_dir: &Path, cache: &Mutex<VerifyCache>, ev: &Events<'_>) -> Result<bool, String> {
    let root = game_dir.join("oblyvium");
    let wanted: Vec<String> = match r.fetch("em-uso.txt").await {
        Ok(b) => String::from_utf8_lossy(&b).split('\n').map(str::trim).filter(|l| is_sha256(l)).map(str::to_string).collect(),
        Err(e) => return r.skipped("loja: lista de manifestos indisponível", &e),
    };
    let mut accepted: Vec<(String, Vec<StoreFile>)> = Vec::new();
    for hash in wanted {
        match manifest(r, &root, &hash).await {
            Ok(Some(files)) => accepted.push((hash, files)),
            Ok(None) => eprintln!("[conteúdo] manifesto {hash} com assinatura ou hash inválido; ignorado."),
            Err(_) if r.cancelled() => return Err(DlError::Cancelled.to_string()),
            Err(e) => eprintln!("[conteúdo] manifesto {hash} não baixado: {e}"),
        }
    }
    let mut seen = HashSet::new();
    let files: Vec<Asset> = accepted
        .iter()
        .flat_map(|(_, f)| f)
        .filter(|f| seen.insert(f.sha256.as_str()))
        .map(|f| store_asset(r.base, &root, f))
        .collect();
    let missing = verify::invalid(&files, verify::Mode::Quick, cache, &|_, _| {});
    if !missing.is_empty() {
        (ev.status)("Baixando o conteúdo do Oblyvium");
        download(r, &missing, STORE_CONCURRENCY, cache, ev).await?;
    }
    let hashes: Vec<&str> = accepted.iter().map(|(h, _)| h.as_str()).collect();
    write_atomic(&root.join("em-uso.txt"), lines(&hashes).as_bytes())?;
    Ok(true)
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib content`
Expected: 9 de formato/assinatura + 8 de sincronização passam. Rodar 3 vezes seguidas: precisa passar sempre.

- [ ] **Step 6: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/download crates/launcher-core/src/mojang/index.rs crates/launcher-core/src/content
git commit -m "feat(core): pack da rede e loja assinados pelo motor de download" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Preparar um servidor e o exemplo

**Files:**
- Create: `crates/launcher-core/src/prepare.rs`
- Modify: `crates/launcher-core/src/lib.rs`
- Create: `crates/launcher-core/examples/pack.rs`

Sem teste unitário: é a costura do que as Tasks 1–5 e a 3a já testam. A Task 7 roda de verdade contra a distribuição e o conteúdo reais.

- [ ] **Step 1: `prepare.rs`**

`pub mod prepare;` em `src/lib.rs` (ordem alfabética). `crates/launcher-core/src/prepare.rs`:

```rust
//! Preparar um servidor: o `prepareFiles` da 5.x (arquivos da Mojang, pack da distribuição com as configurações
//! do jogador protegidas, mods do perfil na troca de versão) e, no Jogar, o conteúdo assinado (rede e loja),
//! nessa ordem.

use crate::content;
use crate::distro::{files, settings, Server};
use crate::download::cache::VerifyCache;
use crate::download::{engine, verify, Events};
use crate::{instance, mojang};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};

pub struct Job<'a> {
    pub client: &'a reqwest::Client,
    /// Pasta de dados (`settings.launcher.dataDirectory`).
    pub data: &'a Path,
    pub server: &'a Server,
    pub profile: &'a str,
    pub mojang: &'a mojang::Endpoints,
    /// `Some` no Jogar; `None` no "Verificar arquivos", que na 5.x não mexe no conteúdo.
    pub content: Option<content::Remote<'a>>,
    pub mode: verify::Mode,
    /// Arquivo do cache de verificação.
    pub cache: &'a Path,
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Arquivos conferidos (Mojang + pack).
    pub checked: usize,
    pub pack_files: usize,
    pub downloaded: usize,
    /// Soma dos tamanhos conhecidos dos baixados (Mojang + pack).
    pub bytes: u64,
    pub mods_disabled: Vec<String>,
    /// `None` quando o conteúdo não roda (Verificar arquivos); `Some(false)` quando a lista não veio.
    pub network: Option<bool>,
    pub store: Option<bool>,
}

pub async fn run(job: &Job<'_>, ev: &Events<'_>) -> Result<Report, String> {
    let common = job.data.join("common");
    let game_dir = instance::game_dir(job.data, job.profile, job.server.id())
        .ok_or_else(|| format!("Pasta inválida para o servidor {} no perfil {}.", job.server.id(), job.profile))?;
    (ev.status)("Carregando informações do servidor..");
    let mojang_files = mojang::assets(job.client, job.mojang, &common, job.server.mc_version(), mojang::os(), mojang::node_arch()).await?;
    let pack = files::pack(job.server, &common, &game_dir);

    (ev.status)("Validando integridade dos arquivos..");
    let cache = Mutex::new(VerifyCache::load(job.cache));
    // shortcut: a verificação bloqueia a thread do runtime (~0,1 s com cache numa SSD); trocar por
    // spawn_blocking quando o comando do Tauri chamar isto.
    let mut bad = verify::invalid(&mojang_files, job.mode, &cache, &|_, _| {});
    bad.extend(settings::keep_player_settings(verify::invalid(&pack.assets, job.mode, &cache, &|_, _| {}), &pack.settings));
    let mut report = Report {
        checked: mojang_files.len() + pack.assets.len(),
        pack_files: pack.assets.len(),
        downloaded: bad.len(),
        bytes: bad.iter().filter_map(|a| a.size).sum(),
        ..Report::default()
    };
    if !bad.is_empty() {
        (ev.status)("Baixando arquivos..");
        engine::download_all(job.client, &bad, &engine::Options::default(), job.cancel, ev.progress)
            .await
            .map_err(|e| e.to_string())?;
        verify::remember(&cache, &bad);
    }

    match instance::disable_mods_on_version_change(&game_dir, job.server.mc_version()) {
        Ok(d) => report.mods_disabled = d,
        Err(e) => eprintln!("[prepare] não deu para conferir os mods do perfil contra a versão do Minecraft: {e}"),
    }
    if let Some(remote) = &job.content {
        report.network = Some(content::sync_network(remote, &game_dir, &cache, ev).await?);
        report.store = Some(content::sync_store(remote, &game_dir, &cache, ev).await?);
    }
    if let Err(e) = cache.into_inner().unwrap_or_else(PoisonError::into_inner).save(job.cache) {
        eprintln!("[prepare] não gravou o cache de verificação: {e}");
    }
    Ok(report)
}
```

- [ ] **Step 2: Exemplo**

`crates/launcher-core/examples/pack.rs`:

```rust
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
    if data.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".OblyviumLauncher")) {
        return Err("recusado: use uma pasta de teste, não a .OblyviumLauncher".into());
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
```

- [ ] **Step 3: Compilar e conferir a recusa**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe build -p launcher-core --example pack
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --example pack -- "C:/x/.OblyviumLauncher" oblyviumvulkan; echo "exit $?"
```
Expected: `Error: "recusado: use uma pasta de teste, não a .OblyviumLauncher"`, `exit 1`, e `C:/x` não foi criado.

- [ ] **Step 4: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/lib.rs crates/launcher-core/src/prepare.rs crates/launcher-core/examples/pack.rs
git commit -m "feat(core): preparar um servidor na ordem da 5.x e exemplo numa pasta de teste" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Verificação

Feita pelo controlador (não por subagente). A `.OblyviumLauncher` é lida, nunca gravada. Em bash, `T=$(cygpath -m "$TEMP")/oblyvium-fase3b`, `R=$(cygpath -m "$APPDATA")/.OblyviumLauncher`, `S=` a pasta de rascunho da sessão.

- [ ] **Step 1: Testes e clippy**

`cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`: anotar o número de testes.

- [ ] **Step 2: Retrato da pasta de dados (antes)**

```powershell
Get-ChildItem "$env:APPDATA\.OblyviumLauncher" -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTime -Maximum | Select-Object Count, Maximum
Get-Process | Where-Object { $_.ProcessName -match 'Oblyvium Launcher|java' } | Select-Object ProcessName, Id, StartTime
```
Se a 5.x ou o jogo estiverem abertos, a pasta pode mudar sozinha durante o teste: no fim, listar o que mudou e explicar cada item.

- [ ] **Step 3: Instalação limpa do servidor principal, 3 vezes**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe build -q -p launcher-core --release --example pack
for i in 1 2; do /c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example pack -- "$T" oblyviumvulkan; done
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example pack -- "$T" oblyviumvulkan --full
```
Rodar em segundo plano. Expected:
- 1ª: baixa Mojang + pack + rede + loja; `rede: Some(true); loja: Some(true)`; anotar tempo e MB.
- 2ª: `0 baixados`, nenhum status "Baixando…"; anotar o tempo.
- 3ª (`--full`): `0 baixados`, `rede: None; loja: None`; anotar o tempo.

- [ ] **Step 4: O pack tem todos os módulos**

```bash
python -I -c "
import json,sys
d=json.load(open(sys.argv[1]))
s=[x for x in d['servers'] if x['id']=='oblyviumvulkan'][0]
def n(ms): return sum((1 if m.get('artifact',{}).get('url') else 0) + n(m.get('subModules',[])) for m in ms)
print(n(s['modules']))" "$T/distribution.json"
```
Expected: o mesmo número que o exemplo mostrou em "do pack" (e nenhum aviso `[distro] módulo … ficou de fora` na saída).

- [ ] **Step 5: Comparar com a 5.x, só lendo**

`$S/fase3b-diff.py`:

```python
import hashlib, os, sys
test, real, server = sys.argv[1:4]
SETTINGS = {'options.txt', 'optionsof.txt', 'optionsshaders.txt', 'servers.dat'}
BRANDING = ('config/fancymenu/', 'config/drippyloadingscreen/')
def setting(rel):
    return rel in SETTINGS or (rel.startswith('config/') and not rel.startswith(BRANDING))
def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()
def walk(sub, player):
    same = 0
    base_t, base_r = os.path.join(test, sub), os.path.join(real, sub)
    for root, _, files in os.walk(base_t):
        for name in files:
            p = os.path.join(root, name)
            rel = os.path.relpath(p, base_t).replace('\\', '/')
            q = os.path.join(base_r, rel)
            if rel.endswith('.part'):
                print('sobrou .part:', sub, rel)
            elif not os.path.exists(q):
                print('falta na 5.x:', sub, rel)
            elif sha(p) != sha(q):
                print('config do jogador (esperado):' if player and setting(rel) else 'diferente:', sub, rel)
            else:
                same += 1
    print(sub, 'iguais', same)
walk('common', False)
walk('instances/' + server, True)
```

```bash
python -I "$S/fase3b-diff.py" "$T" "$R" oblyviumvulkan
```
Expected:
- `common`: tudo igual, menos o que a 3a já explicou (o JSON do 26.3 e o índice 34, e objetos de assets que a Mojang trocou e a 5.x ainda não baixou). Cada linha "diferente"/"falta na 5.x" precisa de explicação no resultado; sem explicação = defeito.
- `instances/oblyviumvulkan`: os arquivos do pack iguais, `oblyvium/` igual (manifestos, `.sig`, loja, `em-uso.txt`, `conteudo/rede/principal.zip`, `cobre.txt`; se o servidor publicou conteúdo novo depois do último Jogar da 5.x, explicar pela data), `.versao-minecraft` igual; diferenças só em "config do jogador (esperado)".
- Nenhum `sobrou .part`.

- [ ] **Step 6: Configurações do jogador, arquivo estragado e troca de versão**

```bash
G="$T/instances/oblyviumvulkan"
printf 'teste:1\n' >> "$G/options.txt"
printf '{"teste":true}' > "$G/config/sodium-options.json"
head -c 64 /dev/zero > "$G/config/modmenu.json"
rm "$G/servers.dat"
L=$(find "$T/common/mods/fabric" -name 'lithium-*.jar' | head -1); printf 'x' >> "$L"
F=$(find "$G/oblyvium/loja" -type f | head -1); [ -n "$F" ] && rm "$F"
mkdir -p "$G/mods" && printf 'a' > "$G/mods/teste.jar" && printf '26.2' > "$G/.versao-minecraft"
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example pack -- "$T" oblyviumvulkan
tail -1 "$G/options.txt"; cat "$G/config/sodium-options.json"; echo
python -I -c "import sys;print(open(sys.argv[1],'rb').read().count(0))" "$G/config/modmenu.json"
ls "$G/servers.dat" "$G/mods" ; cat "$G/.versao-minecraft"; echo
[ -n "$F" ] && ls "$F"
```
Expected:
- `options.txt` termina em `teste:1` e `sodium-options.json` é `{"teste":true}` (mantidos);
- `modmenu.json` sem byte zero (voltou do pack), `servers.dat` de volta, o jar do lithium baixado de novo (o exemplo mostra pelo menos 3 baixados) e o arquivo da loja de volta;
- `mods desligados: ["teste.jar"]`, `mods/teste.jar.disabled`, `.versao-minecraft` = `26.3`.

Rodar a conferência de novo (Step 5) depois disso: `lithium`, `modmenu.json` e o arquivo da loja voltam a bater com a 5.x.

- [ ] **Step 7: Retrato depois, limpeza e resultado**

- Repetir o retrato do Step 2. Listar os arquivos da `.OblyviumLauncher` com data depois do início da Task 7 e explicar cada um (5.x ou jogo abertos); nenhum pode ser de caminho que o exemplo gravou.
- Apagar `%TEMP%\oblyvium-fase3b`.
- Acrescentar em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` a seção `## Fase 3b (pack da distribuição, configurações do jogador e conteúdo)`: commits, número de testes, tempos e MB das 3 passadas, contagem do pack, resultado da comparação com cada diferença explicada, resultado do Step 6, retrato da pasta de dados, o que ficou sem teste e o que fica para depois.
- Commit: `git commit -am "docs: resultado da Fase 3b" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"` (o arquivo já existe no git).
