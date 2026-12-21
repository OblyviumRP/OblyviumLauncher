# Fase 3c (Java, migração de pastas de servidor e lixeira do perfil) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ter no `launcher-core` o resto do que a 5.x grava na pasta de dados antes de abrir o jogo: achar ou instalar o Java do servidor em `runtime/<arch>`, levar servidores com versão no id para o id fixo e mandar a pasta de um perfil apagado para a lixeira. E fechar a Fase 3: uma pasta vazia preparada pelo Rust (3a + 3b + 3c) igual à da 5.x, hash a hash.

**Architecture:** `java::probe` é a parte do `JavaGuard.js` do helios que não usa rede (ler a saída de `-XshowSettings:properties`, versão, filtro de 64 bits/arch/faixa, ordem). `java::find` faz o `ensureJava` da 5.x sem a pergunta: confere o Java da config, senão procura em `<dados>/runtime/<arch>`, e diz a quem chama o que achou. `java::remote` acha o JDK no Adoptium ou na Corretto; `java::install` baixa pelo motor da 3a e extrai. `Config::migrate_versioned_ids` é o `servermigration.js`. `instance::remove_profile` é o `profilemanager.remove` (lixeira antes da config). Nada disso é ligado no app Tauri nesta etapa; a conferência é feita por testes, pelo exemplo `java` e pela comparação final numa pasta temporária.

**Tech Stack:** Rust (semver 1, zip 9, tar 0.4, flate2 1, trash 5, regex, reqwest 0.13, tokio), Python (comparação de árvores).

Fase 3 = 3a (feita, até 0c74f22) + 3b (feita, até 7d68e88) + 3c (este plano). Levantamento: `docs/superpowers/notes/2026-12-10-fase3-brief-download-java.md` (§5, §6, "3c") e `...-fase2-brief-distro-perfis.md` §8.

Decisões do Erick (2026-12-10) que valem aqui: **pasta de dados isolada** na Fase 3 (a `.OblyviumLauncher` continua só leitura até a conferência final bater hash a hash). Por isso migração, Java e lixeira não são chamados pelo app nesta etapa: ligar a migração no carregamento renomearia pastas na pasta real.

APIs de crate conferidas em 2026-12-10 num projeto de rascunho (não no repositório):
- `semver::VersionReq::parse(">=25.x")` casa 25.0.4 e 26.0.0, recusa 24.0.9; `"8.x"` casa 8.0.452 e recusa 9.0.0.
- `zip` 9 com `default-features = false, features = ["deflate"]`: `ZipArchive::new(File)`, `name_for_index(0)` devolve `Option<Result<_, _>>` com o nome (`"jdk-25/"`), `extract(dir)`.
- `tar::Archive::new(flate2::read::GzDecoder::new(File))`, `entries()`, `entry.path()`, `entry.unpack_in(dir)`.
- `trash::delete(path)`; no Windows e no Linux, `trash::os_limited::list()` devolve `TrashItem { name, original_parent, .. }` e `trash::os_limited::purge_all(items)` apaga da lixeira.

Fora desta etapa (com o motivo):
- Ligar migração, Java e lixeira no app (carregamento, `distro::sync`, comandos Jogar e apagar perfil): depois da conferência final, junto com os comandos do Tauri.
- A pergunta "baixar o Java?" (`askDownloadJava`) e a barra de progresso da barra de tarefas: são da interface; `find` devolve `Missing` e quem chama pergunta.
- `javaForInstance` (instâncias de modpack do jogador) e lixeira de conteúdo, instância e mundo: entram com as telas de cada um.
- Java do sistema: nunca é usado, como na 5.x (só `runtime/<arch>`).

---

## Regras para quem implementa

- Worktree: `E:\Oblyvium-Projects\OblyviumLauncher-tauri`, branch `feat/tauri-fase0`. Commits locais, **sem push**, sem `git stash`, sem `--amend`.
- `cargo` no bash: `/c/Users/Erick/.cargo/bin/cargo.exe`. Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`.
- Nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`. Ler a `.OblyviumLauncher` só na Task 8. Não rodar `tauri dev`.
- `cargo test` não pode mandar nada para a lixeira do sistema: os testes usam uma lixeira falsa; o único teste com a lixeira de verdade é `#[ignore]` e limpa o que pôs lá.
- Identificadores em inglês; comentários e mensagens em pt-BR (as mensagens de erro em inglês que a 5.x já tinha ficam em inglês).
- Fonte da verdade:
  - `node_modules/helios-core/dist/java/JavaGuard.js` (getHotSpotSettings, filterApplicableJavaPaths, rankApplicableJvms, latestOpenJDK, latestAdoptium, latestCorretto, extractJdk, javaExecFromRoot, ensureJavaDirIsRoot, DirectoryBasedJavaDiscoverer, getLauncherRuntimeDir)
  - `node_modules/helios-core/dist/common/util/FileUtils.js` (extractZip, extractTarGz)
  - `app/assets/js/core/launchservice.js:184-246` (ensureJava, fetchJava, downloadJava)
  - `app/assets/js/servermigration.js`, `app/assets/js/configmanager.js:300-317`, `app/assets/js/profilemanager.js:125-151`, `app/assets/js/profiles.js:28-65`
  - textos: `app/assets/lang/en_US.toml` (`[js.landing.systemScan]`, `[js.landing.downloadJava]`, `pleaseWait`)
  - testes: `test/servermigration.test.js`
- Diferenças da 5.x que são de propósito (não "corrigir"):
  - o arquivo do JDK baixa pelo motor da 3a, com o hash conferido na chegada: arquivo ruim nunca fica no lugar (a 5.x pulava o download pelo tamanho e falhava de novo para sempre);
  - a extração vai para uma pasta temporária ao lado e a pasta do JDK é trocada no fim; o arquivo baixado é apagado sempre; extração que falha é erro (a 5.x só registrava, gravava na config um executável que não existe e deixava o arquivo);
  - a pasta do JDK é a pasta de cima do primeiro item do arquivo (a 5.x usava o nome inteiro do primeiro item; dá o mesmo nos pacotes do Adoptium e da Corretto);
  - nome do arquivo e pasta de cima vindos da rede não podem sair de `runtime/<arch>`;
  - `java::find` não grava a config: devolve `Found::Other(exec)` e quem chama grava (a 5.x gravava na hora);
  - faixa de versão pelo `semver` do Rust: uma faixa sem operador (`"25.0.1"`) vale como `^` no Rust e `=` no Node; a distribuição usa `>=N.x` e `N.x`, que dão o mesmo;
  - linha de propriedade sem `=` é ignorada (no helios derruba a busca inteira); `java.version` só com o número maior (`"25"`) continua recusado, como no helios;
  - a sondagem do Java roda sem janela de console no Windows;
  - "Java Instalado!" só aparece quando deu certo (a 5.x mostrava também depois de falhar);
  - migração: se um id falha no meio, os ids que já tinham mudado antes voltam para quem chama gravar a config (a 5.x perdia a mudança da config deles e deixava as pastas já movidas, com os perfis sumindo da lista);
  - perfil com id que não é nome de pasta seguro não vai para a lixeira (a 5.x também recusa; aqui a mensagem leva o id, não o caminho).
- Se o código do plano não compilar contra a API real, adapte o mínimo e diga cada desvio no relatório.

## Mapa de arquivos

| Arquivo | Task | Papel |
|---|---|---|
| `crates/launcher-core/Cargo.toml` | 1, 4, 6 | `semver`; `zip`, `tar`, `flate2`; `trash` |
| `crates/launcher-core/src/lib.rs` | 1 | `pub mod java;` |
| `crates/launcher-core/src/java/mod.rs` | 1, 2 | módulo, `runtime_dir`, `Found`, `find` |
| `crates/launcher-core/src/java/probe.rs` | 1 | `parse_props`, `parse_version`, `applicable`, `exec_from_root`, `root_of`, `probe` |
| `crates/launcher-core/src/config/java.rs` | 2 | `is_under_runtime`, `java_executable`, `set_java_executable` |
| `crates/launcher-core/src/java/remote.rs` | 3 | `Endpoints`, `Jdk`, `pick_adoptium`, `corretto_name`, `latest` |
| `crates/launcher-core/src/testserver.rs` | 4 | corpo binário (`Route::bytes`) |
| `crates/launcher-core/src/java/install.rs` | 4 | `install`, extração |
| `crates/launcher-core/src/config/migration.rs` | 5 | `Migration`, `Config::migrate_versioned_ids` |
| `crates/launcher-core/src/config/mod.rs` | 5 | `pub mod migration;` |
| `crates/launcher-core/src/instance.rs` | 6 | `profile_root`, `move_to_trash`, `remove_profile` |
| `crates/launcher-core/src/config/profiles.rs` | 6 | comentário do `remove_profile` |
| `crates/launcher-core/examples/java.rs` | 7 | acha ou instala o Java numa pasta de teste |
| `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` | 8 | resultados |

---

### Task 1: Conferir um Java

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/lib.rs`
- Create: `crates/launcher-core/src/java/mod.rs`
- Create: `crates/launcher-core/src/java/probe.rs`

- [ ] **Step 1: Dependência e módulo**

Em `[dependencies]` de `crates/launcher-core/Cargo.toml`, na ordem alfabética: `semver = "1"`.

`pub mod java;` em `src/lib.rs` (ordem alfabética, depois de `instance`). `crates/launcher-core/src/java/mod.rs` por enquanto:

```rust
//! O Java do jogo (`launchservice.js`: ensureJava, fetchJava; `JavaGuard.js` do helios). Só o Java que o
//! launcher baixou, em `<dados>/runtime/<arch>`: o Java do sistema nunca é usado, como na 5.x.

pub mod probe;
```

- [ ] **Step 2: Testes que falham**

`crates/launcher-core/src/java/probe.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Props {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn jvm(version: &str) -> Props {
        props(&[("java.version", version), ("sun.arch.data.model", "64"), ("os.arch", "amd64"), ("java.vendor", "Eclipse Adoptium")])
    }

    #[test]
    fn properties_are_read_from_the_settings_output() {
        let out = "Property settings:\r\n    file.encoding = UTF-8\r\n    java.library.path = C:\\a\r\n        C:\\b\r\n    java.version = 25.0.4.1\r\n    sun.arch.data.model = 64\r\n    sem.igual\r\n\r\nopenjdk version \"25.0.4.1\" 2026-10-21\r\n";
        let p = parse_props(out);
        assert_eq!(p.get("java.version").map(String::as_str), Some("25.0.4.1"));
        assert_eq!(p.get("java.library.path").map(String::as_str), Some("C:\\a"));
        assert_eq!(p.get("sun.arch.data.model").map(String::as_str), Some("64"));
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn versions_like_helios() {
        assert_eq!(parse_version("25.0.4.1"), Some((25, 0, 4)));
        assert_eq!(parse_version("21.0.5+11"), Some((21, 0, 5)));
        assert_eq!(parse_version("1.8.0_452"), Some((8, 0, 452)));
        assert_eq!(parse_version("1.8.0_452-b09"), Some((8, 0, 452)));
        assert_eq!(parse_version("25"), None);
        assert_eq!(parse_version("abc"), None);
    }

    #[test]
    fn applicable_filters_and_ranks_like_helios() {
        let c = |root: &str, p: Props| (PathBuf::from(root), p);
        let mut x32 = jvm("26.0.1");
        x32.insert("sun.arch.data.model".into(), "32".into());
        let list = vec![
            c("r/jdk-25.0.4", jvm("25.0.4.1")),
            c("r/zulu-25.0.4-jre", jvm("25.0.4")),
            c("r/jdk-25.0.5", jvm("25.0.5+11")),
            c("r/jdk-21", jvm("21.0.6")),
            c("r/jdk-26-32", x32),
            c("r/jdk-25", jvm("25")),
        ];
        let roots: Vec<PathBuf> = applicable(list.clone(), ">=25.x", false).into_iter().map(|j| j.root).collect();
        assert_eq!(roots, ["r/jdk-25.0.5", "r/zulu-25.0.4-jre", "r/jdk-25.0.4"].map(PathBuf::from));
        assert!(applicable(list.clone(), ">=25.x", true).is_empty(), "num ARM só aarch64");
        let mut arm = jvm("25.0.4");
        arm.insert("os.arch".into(), "aarch64".into());
        assert_eq!(applicable(vec![c("r/a", arm)], ">=25.x", true).len(), 1);
        assert!(applicable(list, "isto não é faixa", false).is_empty());
    }

    #[test]
    fn executable_and_root_per_system() {
        let root = Path::new("R").join("jdk");
        assert_eq!(exec_from_root(&root, "windows"), root.join("bin").join("javaw.exe"));
        assert_eq!(exec_from_root(&root, "macos"), root.join("Contents").join("Home").join("bin").join("java"));
        assert_eq!(exec_from_root(&root, "linux"), root.join("bin").join("java"));
        assert_eq!(root_of(r"C:\d\runtime\x64\jdk-25\bin\javaw.exe", "windows"), r"C:\d\runtime\x64\jdk-25");
        assert_eq!(root_of("/d/runtime/arm64/jdk-25/Contents/Home/bin/java", "macos"), "/d/runtime/arm64/jdk-25");
        assert_eq!(root_of("/d/runtime/x64/jdk-25/bin/java", "linux"), "/d/runtime/x64/jdk-25");
        assert_eq!(root_of("/d/outro", "linux"), "/d/outro");
    }

    #[test]
    fn probing_a_missing_file_gives_nothing() {
        assert_eq!(probe(Path::new("nao-existe/bin/javaw.exe")), None);
    }
}
```

- [ ] **Step 3: Ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::probe`
Expected: erro de compilação (funções não existem).

- [ ] **Step 4: Implementar**

Acima dos testes em `probe.rs`:

```rust
//! Conferir um Java sem rede (`JavaGuard.js`: getHotSpotSettings, parseJavaRuntimeVersion,
//! filterApplicableJavaPaths, rankApplicableJvms, javaExecFromRoot, ensureJavaDirIsRoot).

use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

pub type Props = HashMap<String, String>;

static LEGACY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"1.(\d+).(\d+)_(\d+)(?:-b(\d+))?").expect("regex"));
static MODERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\.(\d+).(\d+)(?:[+.](\d+))?").expect("regex"));

/// Linhas `    chave = valor` da saída de `-XshowSettings:properties`. As de continuação (8 espaços) ficam de fora:
/// nenhuma chave usada aqui tem mais de um valor. Valor é o que fica entre o 1º e o 2º `=`, como no helios.
pub fn parse_props(stderr: &str) -> Props {
    let mut out = Props::new();
    for line in stderr.split('\n') {
        if line.starts_with("        ") || !line.starts_with("    ") {
            continue;
        }
        let mut parts = line.split('=');
        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

/// `1.8.0_452` → 8.0.452; `25.0.4.1` → 25.0.4. Sem os três números, `None` (o helios também recusa `25`).
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let re = if v.starts_with("1.") { &*LEGACY } else { &*MODERN };
    let c = re.captures(v)?;
    let n = |i: usize| c[i].parse::<u64>().ok();
    Some((n(1)?, n(2)?, n(3)?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jvm {
    /// Pasta do JDK (a de cima de `bin`).
    pub root: PathBuf,
    pub version: (u64, u64, u64),
    pub vendor: Option<String>,
}

/// 64 bits, `aarch64` quando o launcher é ARM, versão que lê e cabe na faixa (`>=25.x`); da mais nova para a
/// mais velha e, na mesma versão, a que não tem `jdk` no caminho primeiro. Faixa que não lê: nenhum.
pub fn applicable(candidates: Vec<(PathBuf, Props)>, range: &str, arm: bool) -> Vec<Jvm> {
    let Ok(req) = semver::VersionReq::parse(range) else {
        eprintln!("[java] faixa de versão inválida: {range}");
        return Vec::new();
    };
    let mut out: Vec<Jvm> = candidates
        .into_iter()
        .filter(|(_, p)| p.get("sun.arch.data.model").and_then(|v| v.parse::<i64>().ok()) == Some(64))
        .filter(|(_, p)| !arm || p.get("os.arch").map(String::as_str) == Some("aarch64"))
        .filter_map(|(root, p)| {
            let version = parse_version(p.get("java.version")?)?;
            req.matches(&semver::Version::new(version.0, version.1, version.2))
                .then(|| Jvm { root, version, vendor: p.get("java.vendor").cloned() })
        })
        .collect();
    let jdk = |j: &Jvm| j.root.to_string_lossy().to_lowercase().contains("jdk");
    out.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| jdk(a).cmp(&jdk(b))));
    out
}

/// `os`: `std::env::consts::OS`.
pub fn exec_from_root(root: &Path, os: &str) -> PathBuf {
    match os {
        "windows" => root.join("bin").join("javaw.exe"),
        "macos" => root.join("Contents").join("Home").join("bin").join("java"),
        _ => root.join("bin").join("java"),
    }
}

/// A pasta do JDK de um executável gravado na config; sem o pedaço esperado, devolve igual.
pub fn root_of(exec: &str, os: &str) -> String {
    let cut = match os {
        "macos" => "/Contents/Home",
        "windows" => r"\bin\java",
        _ => "/bin/java",
    };
    exec.find(cut).map_or(exec, |i| &exec[..i]).to_string()
}

/// Roda `java -XshowSettings:properties -version` (o `java.exe` ao lado do `javaw.exe`). `None` se o arquivo
/// não existe ou o processo não roda direito.
pub fn probe(exec: &Path) -> Option<Props> {
    if !exec.exists() {
        return None;
    }
    let s = exec.to_string_lossy();
    let program = if s.contains("javaw.exe") { PathBuf::from(s.replace("javaw.exe", "java.exe")) } else { exec.to_path_buf() };
    let mut cmd = Command::new(program);
    cmd.args(["-XshowSettings:properties", "-version"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: sem janela de console piscando.
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(o) if o.status.success() => Some(parse_props(&String::from_utf8_lossy(&o.stderr))),
        Ok(o) => {
            eprintln!("[java] {} saiu com {}", exec.display(), o.status);
            None
        }
        Err(e) => {
            eprintln!("[java] não deu para rodar {}: {e}", exec.display());
            None
        }
    }
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::probe`
Expected: 5 passed.

- [ ] **Step 6: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/lib.rs crates/launcher-core/src/java
git commit -m "feat(core): conferir um Java como o helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Achar o Java do servidor

**Files:**
- Modify: `crates/launcher-core/src/config/java.rs`
- Modify: `crates/launcher-core/src/java/mod.rs`

- [ ] **Step 1: Testes que falham da config**

No `mod tests` de `crates/launcher-core/src/config/java.rs`:

```rust
    #[test]
    fn java_executable_is_read_and_written() {
        let mut c = test_config(json!({ "javaConfig": { "rp": { "minRAM": "3G", "maxRAM": "3G", "executable": null } } }));
        assert_eq!(c.java_executable("rp"), None);
        c.set_java_executable("rp", "/d/runtime/x64/jdk-25/bin/java");
        assert_eq!(c.java_executable("rp"), Some("/d/runtime/x64/jdk-25/bin/java"));
        assert_eq!(c.value()["javaConfig"]["rp"]["maxRAM"], "3G");
        c.set_java_executable("novo", "/x");
        assert_eq!(c.java_executable("novo"), Some("/x"));
    }

    #[test]
    fn under_runtime_means_inside_the_data_folder_runtime() {
        let data = Path::new("/d/dados");
        assert!(is_under_runtime(data, &data.join("runtime").join("x64").join("jdk").to_string_lossy()));
        assert!(!is_under_runtime(data, &data.join("runtime-velho").join("java").to_string_lossy()));
        assert!(!is_under_runtime(data, "/usr/bin/java"));
    }
```

(Se `test_config` ou `json!` não estiverem importados nesse `mod tests`, importe como os testes vizinhos fazem.)

- [ ] **Step 2: Ver falhar e implementar a config**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib config::java` → erro de compilação.

Em `config/java.rs`, função livre antes do `impl Config`:

```rust
/// `exec` fica dentro de `<dados>/runtime` (configmanager.js: isManagedJava).
pub fn is_under_runtime(data: &Path, exec: &str) -> bool {
    norm(Path::new(exec)).starts_with(&format!("{}{}", norm(&data.join("runtime")), std::path::MAIN_SEPARATOR))
}
```

E trocar o corpo de `is_managed_java` para usar ela:

```rust
    pub fn is_managed_java(&self, exec: &str) -> bool {
        is_under_runtime(Path::new(&self.launcher_settings().data_directory), exec)
    }
```

No `impl Config`, depois de `is_managed_java`:

```rust
    pub fn java_executable(&self, key: &str) -> Option<&str> {
        self.value["javaConfig"][key]["executable"].as_str()
    }

    /// configmanager.js: setJavaExecutable. Quem chama grava.
    pub fn set_java_executable(&mut self, key: &str, exec: &str) {
        let java = &mut self.value["javaConfig"];
        if !java.is_object() {
            *java = json!({});
        }
        let entry = &mut java[key];
        if !entry.is_object() {
            *entry = json!({});
        }
        entry["executable"] = exec.into();
    }
```

Run de novo → passa.

- [ ] **Step 3: Testes que falham do `find`**

No fim de `crates/launcher-core/src/java/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Pasta de dados com JDKs falsos (só o `javaw.exe`) e a sondagem falsa que responde por eles.
    struct Fx {
        dir: tempfile::TempDir,
        props: HashMap<PathBuf, Props>,
    }

    impl Fx {
        fn new(jdks: &[(&str, &str)]) -> Fx {
            let dir = tempfile::tempdir().unwrap();
            let mut props = HashMap::new();
            for (name, version) in jdks {
                let exec = exec_from_root(&runtime_dir(dir.path(), "x64").join(name), "windows");
                fs::create_dir_all(exec.parent().unwrap()).unwrap();
                fs::write(&exec, "").unwrap();
                let p: Props = [("java.version", *version), ("sun.arch.data.model", "64"), ("os.arch", "amd64")]
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                props.insert(exec, p);
            }
            Fx { dir, props }
        }

        fn exec(&self, name: &str) -> String {
            exec_from_root(&runtime_dir(self.dir.path(), "x64").join(name), "windows").to_string_lossy().into_owned()
        }

        /// Resultado, avisos de status e quantas vezes sondou.
        fn find(&self, current: Option<&str>, range: &str) -> (Found, Vec<String>, usize) {
            let calls = Cell::new(0);
            let probe = |p: &Path| {
                calls.set(calls.get() + 1);
                self.props.get(p).cloned()
            };
            let seen = Mutex::new(Vec::new());
            let status = |s: &str| seen.lock().unwrap().push(s.to_string());
            let found = find(current, self.dir.path(), range, "windows", "x64", &probe, &status);
            (found, seen.into_inner().unwrap(), calls.get())
        }
    }

    #[test]
    fn scan_picks_the_newest_java_in_the_runtime_folder() {
        let fx = Fx::new(&[("jdk-25.0.4", "25.0.4.1"), ("jdk-25.0.5", "25.0.5+11"), ("jdk-21", "21.0.6")]);
        let (found, statuses, _) = fx.find(None, ">=25.x");
        assert_eq!(found, Found::Other(fx.exec("jdk-25.0.5")));
        assert_eq!(statuses, ["Verificando informações do sistema.."]);
    }

    #[test]
    fn current_java_that_still_fits_is_kept_without_a_scan() {
        let fx = Fx::new(&[("jdk-25.0.4", "25.0.4.1"), ("jdk-25.0.5", "25.0.5")]);
        let (found, statuses, calls) = fx.find(Some(&fx.exec("jdk-25.0.4")), ">=25.x");
        assert_eq!(found, Found::Current);
        assert_eq!(statuses, ["Aguarde.."]);
        assert_eq!(calls, 1);
    }

    #[test]
    fn current_java_outside_the_runtime_folder_or_too_old_is_replaced() {
        let fx = Fx::new(&[("jdk-21", "21.0.6"), ("jdk-25.0.4", "25.0.4")]);
        assert_eq!(fx.find(Some("C:\\Program Files\\Java\\jdk-25\\bin\\javaw.exe"), ">=25.x").0, Found::Other(fx.exec("jdk-25.0.4")));
        let (found, statuses, _) = fx.find(Some(&fx.exec("jdk-21")), ">=25.x");
        assert_eq!(found, Found::Other(fx.exec("jdk-25.0.4")));
        assert_eq!(statuses, ["Aguarde..", "Verificando informações do sistema.."]);
    }

    #[test]
    fn nothing_that_fits_is_missing() {
        let fx = Fx::new(&[("jdk-21", "21.0.6")]);
        assert_eq!(fx.find(None, ">=25.x").0, Found::Missing);
        let empty = Fx::new(&[]);
        assert_eq!(empty.find(None, ">=25.x").0, Found::Missing);
    }

    #[test]
    fn folders_without_an_executable_are_not_probed() {
        let fx = Fx::new(&[]);
        fs::create_dir_all(runtime_dir(fx.dir.path(), "x64").join("lixo")).unwrap();
        let (found, _, calls) = fx.find(None, ">=25.x");
        assert_eq!((found, calls), (Found::Missing, 0));
    }
}
```

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::tests` → erro de compilação.

- [ ] **Step 4: Implementar o `find`**

`crates/launcher-core/src/java/mod.rs` inteiro, acima dos testes:

```rust
//! O Java do jogo (`launchservice.js`: ensureJava, fetchJava; `JavaGuard.js` do helios). Só o Java que o
//! launcher baixou, em `<dados>/runtime/<arch>`: o Java do sistema nunca é usado, como na 5.x.

pub mod probe;

use crate::config::java::is_under_runtime;
use probe::{applicable, exec_from_root, root_of, Props};
use std::fs;
use std::path::{Path, PathBuf};

/// `<dados>/runtime/<arch do Node>` (`getLauncherRuntimeDir`).
pub fn runtime_dir(data: &Path, arch: &str) -> PathBuf {
    data.join("runtime").join(arch)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// O Java da config serve: nada a gravar.
    Current,
    /// Outro Java da pasta serve: quem chama grava com `Config::set_java_executable`.
    Other(String),
    /// Nenhum serve: quem chama pergunta ao jogador e usa `install::install`.
    Missing,
}

/// `current`: `javaConfig[chave].executable`; `supported`: a faixa do servidor (`>=25.x`); `os`:
/// `std::env::consts::OS`; `arch`: `mojang::node_arch()`; `probe`: `probe::probe` (nos testes, um falso).
/// Bloqueia (roda um `java` por candidato); quem chama de código async usa `spawn_blocking`.
pub fn find(
    current: Option<&str>,
    data: &Path,
    supported: &str,
    os: &str,
    arch: &str,
    probe: &dyn Fn(&Path) -> Option<Props>,
    status: &dyn Fn(&str),
) -> Found {
    let arm = arch == "arm64";
    if let Some(cur) = current.filter(|c| is_under_runtime(data, c)) {
        status("Aguarde..");
        let root = PathBuf::from(root_of(cur, os));
        if root.exists() {
            let props = probe(&exec_from_root(&root, os));
            if !applicable(props.map(|p| (root, p)).into_iter().collect(), supported, arm).is_empty() {
                return Found::Current;
            }
        }
    }
    status("Verificando informações do sistema..");
    let mut roots: Vec<PathBuf> = fs::read_dir(runtime_dir(data, arch))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|root| exec_from_root(root, os).exists())
        .collect();
    // A ordem do disco no Windows é a alfabética; aqui fica igual em todo sistema.
    roots.sort();
    let candidates = roots.into_iter().filter_map(|root| Some((root.clone(), probe(&exec_from_root(&root, os))?))).collect();
    match applicable(candidates, supported, arm).into_iter().next() {
        Some(j) => Found::Other(exec_from_root(&j.root, os).to_string_lossy().into_owned()),
        None => Found::Missing,
    }
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java` e `... --lib config::java`
Expected: os 5 de `java::probe`, os 5 de `java::tests` e todos os de `config::java` passam.

- [ ] **Step 6: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/config/java.rs crates/launcher-core/src/java/mod.rs
git commit -m "feat(core): achar o Java do servidor na pasta runtime" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Onde baixar o JDK

**Files:**
- Create: `crates/launcher-core/src/java/remote.rs`
- Modify: `crates/launcher-core/src/java/mod.rs` (`pub mod remote;`)

- [ ] **Step 1: Testes que falham**

`pub mod remote;` em `java/mod.rs` (depois de `pub mod probe;`). `crates/launcher-core/src/java/remote.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::client;
    use crate::testserver::{serve, serve_routes, Route};
    use serde_json::json;

    fn entry(major: u64, os: &str, image: &str, arch: &str, name: &str) -> Value {
        json!({ "version": { "major": major }, "binary": { "os": os, "image_type": image, "architecture": arch,
            "package": { "link": format!("https://x/{name}"), "size": 10, "name": name, "checksum": "ab" } } })
    }

    fn list() -> Value {
        json!([
            entry(25, "windows", "jre", "x64", "jre.zip"),
            entry(25, "windows", "jdk", "aarch64", "arm.zip"),
            entry(25, "linux", "jdk", "x64", "linux.tar.gz"),
            entry(21, "windows", "jdk", "x64", "jdk21.zip"),
            entry(25, "windows", "jdk", "x64", "jdk25.zip"),
            entry(25, "mac", "jdk", "aarch64", "mac.tar.gz")
        ])
    }

    #[test]
    fn adoptium_entry_is_the_jdk_of_this_system() {
        let j = pick_adoptium(&list(), 25, "windows", "x64").unwrap();
        assert_eq!(j, Jdk { url: "https://x/jdk25.zip".into(), size: Some(10), name: "jdk25.zip".into(), hash: Some((Algo::Sha256, "ab".into())) });
        assert_eq!(pick_adoptium(&list(), 25, "windows", "arm64").unwrap().name, "arm.zip");
        assert_eq!(pick_adoptium(&list(), 25, "macos", "arm64").unwrap().name, "mac.tar.gz");
        assert_eq!(pick_adoptium(&list(), 25, "macos", "x64"), None);
        assert_eq!(pick_adoptium(&json!({}), 25, "windows", "x64"), None);
    }

    #[test]
    fn corretto_file_names() {
        assert_eq!(corretto_name(25, "windows", "x64"), "amazon-corretto-25-x64-windows-jdk.zip");
        assert_eq!(corretto_name(25, "macos", "arm64"), "amazon-corretto-25-aarch64-macos-jdk.tar.gz");
        assert_eq!(corretto_name(21, "linux", "x64"), "amazon-corretto-21-x64-linux-jdk.tar.gz");
    }

    fn ep(base: &str) -> Endpoints {
        Endpoints { adoptium: format!("{base}/"), corretto: format!("{base}/") }
    }

    #[tokio::test]
    async fn temurin_comes_from_adoptium() {
        let srv = serve(&[("/25/hotspot", 200, &list().to_string())]);
        let got = latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await.unwrap();
        assert_eq!(got.unwrap().name, "jdk25.zip");
        assert_eq!(srv.requests()[0].path, "/25/hotspot");
    }

    #[tokio::test]
    async fn adoptium_failure_or_empty_list_is_none() {
        let srv = serve(&[("/25/hotspot", 500, "")]);
        assert_eq!(latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await, Ok(None));
        let srv = serve(&[("/25/hotspot", 200, "[]")]);
        assert_eq!(latest(&client("teste").unwrap(), &ep(&srv.base), 25, "TEMURIN", "windows", "x64").await, Ok(None));
    }

    #[tokio::test]
    async fn corretto_size_comes_from_head_and_md5_from_the_checksum_url() {
        let name = "amazon-corretto-25-x64-windows-jdk.zip";
        let srv = serve_routes(vec![
            Route::new(&format!("/latest/{name}"), 200, "12345678"),
            Route::new(&format!("/latest_checksum/{name}"), 200, "abc\n"),
        ]);
        let got = latest(&client("teste").unwrap(), &ep(&srv.base), 25, "CORRETTO", "windows", "x64").await.unwrap().unwrap();
        assert_eq!(got, Jdk { url: format!("{}/latest/{name}", srv.base), size: Some(8), name: name.into(), hash: Some((Algo::Md5, "abc".into())) });
    }

    #[tokio::test]
    async fn no_distribution_means_corretto_on_mac_and_unknown_is_an_error() {
        let srv = serve(&[]);
        let c = client("teste").unwrap();
        assert_eq!(latest(&c, &ep(&srv.base), 25, "", "macos", "arm64").await, Ok(None));
        assert!(srv.requests()[0].path.starts_with("/latest/amazon-corretto-25-aarch64-macos"));
        assert_eq!(latest(&c, &ep(&srv.base), 25, "ZULU", "windows", "x64").await, Err("Unknown distribution 'ZULU'".into()));
    }
}
```

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::remote` → erro de compilação.

- [ ] **Step 2: Implementar**

Acima dos testes em `remote.rs`:

```rust
//! Onde baixar o JDK (`JavaGuard.js`: latestOpenJDK, latestAdoptium, latestCorretto).

use crate::download::hash::Algo;
use serde_json::Value;

pub struct Endpoints {
    /// Termina em `/`; o pedido é `<adoptium><major>/hotspot?vendor=eclipse`.
    pub adoptium: String,
    /// Termina em `/`; `latest/<arquivo>` e `latest_checksum/<arquivo>`.
    pub corretto: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints { adoptium: "https://api.adoptium.net/v3/assets/latest/".into(), corretto: "https://corretto.aws/downloads/".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jdk {
    pub url: String,
    pub size: Option<u64>,
    /// Nome do arquivo (`OpenJDK25U-jdk_x64_windows_hotspot_25.0.4.1_1.zip`), gravado em `runtime/<arch>`.
    pub name: String,
    /// `None`: basta existir, como no helios.
    pub hash: Option<(Algo, String)>,
}

/// Fora de ARM, x64 (o helios também baixa x64 para qualquer outra arquitetura).
fn jdk_arch(arch: &str) -> &'static str {
    if arch == "arm64" {
        "aarch64"
    } else {
        "x64"
    }
}

/// A entrada `jdk` do sistema e da arquitetura na lista do Adoptium.
pub fn pick_adoptium(list: &Value, major: u64, os: &str, arch: &str) -> Option<Jdk> {
    let os = match os {
        "windows" => "windows",
        "macos" => "mac",
        other => other,
    };
    let e = list.as_array()?.iter().find(|e| {
        e["version"]["major"].as_u64() == Some(major)
            && e["binary"]["os"] == os
            && e["binary"]["image_type"] == "jdk"
            && e["binary"]["architecture"] == jdk_arch(arch)
    })?;
    let p = &e["binary"]["package"];
    Some(Jdk {
        url: p["link"].as_str()?.to_string(),
        size: p["size"].as_u64(),
        name: p["name"].as_str()?.to_string(),
        hash: p["checksum"].as_str().filter(|h| !h.is_empty()).map(|h| (Algo::Sha256, h.to_string())),
    })
}

pub fn corretto_name(major: u64, os: &str, arch: &str) -> String {
    let (os, ext) = match os {
        "windows" => ("windows", "zip"),
        "macos" => ("macos", "tar.gz"),
        other => (other, "tar.gz"),
    };
    format!("amazon-corretto-{major}-{}-{os}-jdk.{ext}", jdk_arch(arch))
}

/// `distribution`: `TEMURIN` (Adoptium), `CORRETTO`, ou vazio (Corretto no macOS, Adoptium no resto).
/// `Ok(None)` se não achou ou a rede falhou (a 5.x mostra "Falha ao encontrar uma distribuição OpenJDK.").
pub async fn latest(client: &reqwest::Client, ep: &Endpoints, major: u64, distribution: &str, os: &str, arch: &str) -> Result<Option<Jdk>, String> {
    let corretto = match distribution {
        "" => os == "macos",
        "TEMURIN" => false,
        "CORRETTO" => true,
        other => return Err(format!("Unknown distribution '{other}'")),
    };
    let found = if corretto { latest_corretto(client, ep, major, os, arch).await } else { latest_adoptium(client, ep, major, os, arch).await };
    Ok(found.inspect_err(|e| eprintln!("[java] não achou o JDK {major}: {e}")).ok().flatten())
}

async fn latest_adoptium(client: &reqwest::Client, ep: &Endpoints, major: u64, os: &str, arch: &str) -> Result<Option<Jdk>, reqwest::Error> {
    let url = format!("{}{major}/hotspot?vendor=eclipse", ep.adoptium);
    let list: Value = client.get(url).send().await?.error_for_status()?.json().await?;
    Ok(pick_adoptium(&list, major, os, arch))
}

async fn latest_corretto(client: &reqwest::Client, ep: &Endpoints, major: u64, os: &str, arch: &str) -> Result<Option<Jdk>, reqwest::Error> {
    let name = corretto_name(major, os, arch);
    let url = format!("{}latest/{name}", ep.corretto);
    let head = client.head(&url).send().await?.error_for_status()?;
    let size = head.headers().get(reqwest::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let md5 = client.get(format!("{}latest_checksum/{name}", ep.corretto)).send().await?.error_for_status()?.text().await?;
    Ok(Some(Jdk { url, size, name, hash: Some((Algo::Md5, md5.trim().to_string())) }))
}
```

- [ ] **Step 3: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::remote`
Expected: 6 passed.

- [ ] **Step 4: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/java
git commit -m "feat(core): achar o JDK no Adoptium e na Corretto" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Baixar e extrair o JDK

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/testserver.rs`
- Create: `crates/launcher-core/src/java/install.rs`
- Modify: `crates/launcher-core/src/java/mod.rs` (`pub mod install;`)

- [ ] **Step 1: Dependências**

Em `[dependencies]`, na ordem alfabética:

```toml
flate2 = "1"
tar = "0.4"
zip = { version = "9", default-features = false, features = ["deflate"] }
```

- [ ] **Step 2: Corpo binário no servidor de teste**

Em `crates/launcher-core/src/testserver.rs`: o campo `body` de `Route` passa a ser `Vec<u8>`; `Route::new` guarda `body.as_bytes().to_vec()`; no laço, `r.body.clone()` já é o `Vec<u8>` (tirar o `.into_bytes()`). Acrescentar:

```rust
    /// Rota com corpo binário (um zip, por exemplo).
    pub fn bytes(path: &str, status: u16, body: Vec<u8>) -> Self {
        Route { body, ..Route::new(path, status, "") }
    }
```

Rodar `cargo test -p launcher-core --lib` inteiro: os testes que usam o servidor continuam passando.

- [ ] **Step 3: Testes que falham**

`pub mod install;` em `java/mod.rs` (antes de `pub mod probe;`). `crates/launcher-core/src/java/install.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::client;
    use crate::download::hash::{hex_of, Algo};
    use crate::testserver::{serve_routes, Route, Server};
    use serde_json::json;
    use std::io::Write;
    use std::sync::Mutex;

    const TOP: &str = "jdk-25.0.9+1";

    fn zip_of(top: &str) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.add_directory(format!("{top}/"), o).unwrap();
        w.start_file(format!("{top}/bin/javaw.exe"), o).unwrap();
        w.write_all(b"java").unwrap();
        w.start_file(format!("{top}/lib/modules"), o).unwrap();
        w.write_all(b"modulos").unwrap();
        w.finish().unwrap().into_inner()
    }

    fn tar_gz_of(top: &str) -> Vec<u8> {
        let enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut b = tar::Builder::new(enc);
        let mut h = tar::Header::new_gnu();
        h.set_size(4);
        h.set_mode(0o755);
        h.set_cksum();
        b.append_data(&mut h, format!("{top}/bin/java"), &b"java"[..]).unwrap();
        b.into_inner().unwrap().finish().unwrap()
    }

    /// Um servidor com o arquivo e outro com a lista do Adoptium apontando para ele (o endereço do primeiro
    /// só existe depois que ele sobe).
    fn servers(name: &str, body: Vec<u8>, checksum: &str, os: &str) -> (Server, Server) {
        let files = serve_routes(vec![Route::bytes(&format!("/{name}"), 200, body.clone())]);
        let list = json!([{ "version": { "major": 25 }, "binary": { "os": os, "image_type": "jdk", "architecture": "x64",
            "package": { "link": format!("{}/{name}", files.base), "size": body.len(), "name": name, "checksum": checksum } } }]);
        let api = serve_routes(vec![Route::new("/25/hotspot", 200, &list.to_string())]);
        (files, api)
    }

    fn java25() -> JavaOptions {
        JavaOptions { supported: ">=25.x".into(), suggested_major: 25, distribution: "TEMURIN".into() }
    }

    async fn run(api: &Server, data: &Path, os: &str) -> (Result<String, String>, Vec<String>) {
        let ep = Endpoints { adoptium: format!("{}/", api.base), corretto: format!("{}/", api.base) };
        let cancel = AtomicBool::new(false);
        let seen = Mutex::new(Vec::new());
        let status = |s: &str| seen.lock().unwrap().push(s.to_string());
        let ev = Events { status: &status, progress: &|_| {} };
        let out = install(&client("teste").unwrap(), &ep, &java25(), data, os, "x64", &cancel, &ev).await;
        (out, seen.into_inner().unwrap())
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[tokio::test]
    async fn zip_is_downloaded_extracted_and_removed() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body.clone(), &hex_of(Algo::Sha256, &body), "windows");
        let data = tempfile::tempdir().unwrap();
        let (out, statuses) = run(&api, data.path(), "windows").await;
        let runtime = runtime_dir(data.path(), "x64");
        let exec = runtime.join(TOP).join("bin").join("javaw.exe");
        assert_eq!(out, Ok(exec.to_string_lossy().into_owned()));
        assert_eq!(fs::read_to_string(&exec).unwrap(), "java");
        assert_eq!(names(&runtime), [TOP]);
        assert_eq!(statuses, ["Preparando Download do Java..", "Baixando Java 25", "Extraindo Java", "Java Instalado!"]);
    }

    #[tokio::test]
    async fn tar_gz_works_the_same() {
        let body = tar_gz_of(TOP);
        let (_files, api) = servers("jdk.tar.gz", body.clone(), &hex_of(Algo::Sha256, &body), "linux");
        let data = tempfile::tempdir().unwrap();
        let (out, _) = run(&api, data.path(), "linux").await;
        let runtime = runtime_dir(data.path(), "x64");
        assert_eq!(out, Ok(runtime.join(TOP).join("bin").join("java").to_string_lossy().into_owned()));
        assert_eq!(names(&runtime), [TOP]);
    }

    #[tokio::test]
    async fn corrupted_download_leaves_nothing_behind() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body, &"0".repeat(64), "windows");
        let data = tempfile::tempdir().unwrap();
        let (out, _) = run(&api, data.path(), "windows").await;
        assert_eq!(out, Err(CORRUPTED.into()));
        let runtime = runtime_dir(data.path(), "x64");
        assert!(!runtime.join(TOP).exists());
        assert!(!runtime.join("jdk.zip").exists());
    }

    #[tokio::test]
    async fn broken_folder_with_the_same_name_is_replaced() {
        let body = zip_of(TOP);
        let (_files, api) = servers("jdk.zip", body.clone(), &hex_of(Algo::Sha256, &body), "windows");
        let data = tempfile::tempdir().unwrap();
        let old = runtime_dir(data.path(), "x64").join(TOP);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("velho.txt"), "x").unwrap();
        assert!(run(&api, data.path(), "windows").await.0.is_ok());
        assert!(!old.join("velho.txt").exists());
        assert!(old.join("bin").join("javaw.exe").exists());
    }

    #[tokio::test]
    async fn unsafe_names_and_missing_jdk_are_errors() {
        let (files, _api) = servers("x.zip", zip_of(TOP), "", "windows");
        let data = tempfile::tempdir().unwrap();
        // O nome do arquivo vem do JSON: um que sai da pasta é recusado antes de baixar.
        let list = json!([{ "version": { "major": 25 }, "binary": { "os": "windows", "image_type": "jdk", "architecture": "x64",
            "package": { "link": format!("{}/x.zip", files.base), "size": 1, "name": "../fora.zip", "checksum": "" } } }]);
        let bad = serve_routes(vec![Route::new("/25/hotspot", 200, &list.to_string())]);
        assert!(run(&bad, data.path(), "windows").await.0.is_err());
        assert!(files.requests().is_empty());
        let empty = serve_routes(vec![Route::new("/25/hotspot", 200, "[]")]);
        assert_eq!(run(&empty, data.path(), "windows").await.0, Err(NOT_FOUND.into()));
        assert!(!data.path().join("fora.zip").exists());
    }
}
```

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java::install` → erro de compilação.

- [ ] **Step 4: Implementar**

Acima dos testes em `install.rs`:

```rust
//! Baixar e abrir o JDK (`launchservice.js`: fetchJava; `JavaGuard.js`: extractJdk).

use super::probe::exec_from_root;
use super::remote::{self, Endpoints};
use super::runtime_dir;
use crate::distro::java::JavaOptions;
use crate::download::engine::{self, DlError};
use crate::download::{safe_join, Asset, Events};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::atomic::AtomicBool;

pub const NOT_FOUND: &str = "Falha ao encontrar uma distribuição OpenJDK.";
pub const CORRUPTED: &str = "O JDK baixado possui hash inválido, o arquivo pode estar corrompido.";

/// Um nome vindo da rede como item direto de `dir`.
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    safe_join(dir, name).filter(|p| p.parent() == Some(dir))
}

/// Baixa o JDK do servidor (o maior sugerido e a distribuição da `java`) para `<dados>/runtime/<arch>` e
/// devolve o executável. Quem chama grava com `Config::set_java_executable`.
#[allow(clippy::too_many_arguments)]
pub async fn install(
    client: &reqwest::Client,
    ep: &Endpoints,
    java: &JavaOptions,
    data: &Path,
    os: &str,
    arch: &str,
    cancel: &AtomicBool,
    ev: &Events<'_>,
) -> Result<String, String> {
    let major = java.suggested_major;
    (ev.status)("Preparando Download do Java..");
    let jdk = remote::latest(client, ep, major, &java.distribution, os, arch).await?.ok_or(NOT_FOUND)?;
    let dir = runtime_dir(data, arch);
    let archive = child(&dir, &jdk.name).ok_or_else(|| format!("Nome de arquivo do JDK inválido: {}", jdk.name))?;
    let asset = Asset { url: jdk.url, path: archive.clone(), size: jdk.size, hash: jdk.hash };
    (ev.status)(&format!("Baixando Java {major}"));
    let opts = engine::Options { concurrency: 1, ..engine::Options::default() };
    match engine::download_all(client, slice::from_ref(&asset), &opts, cancel, ev.progress).await {
        Ok(()) => {}
        Err(DlError::Hash { .. }) => return Err(CORRUPTED.into()),
        Err(e) => return Err(e.to_string()),
    }
    (ev.status)("Extraindo Java");
    // shortcut: extrai na thread do runtime (~300 MB, alguns segundos); trocar por spawn_blocking quando o
    // comando do Tauri chamar isto.
    let root = extract(&archive, &dir).map_err(|e| format!("Falha ao extrair o Java: {e}"))?;
    let exec = exec_from_root(&root, os);
    if !exec.exists() {
        return Err(format!("O Java extraído não tem {}", exec.display()));
    }
    (ev.status)("Java Instalado!");
    Ok(exec.to_string_lossy().into_owned())
}

/// Abre o arquivo numa pasta temporária ao lado e põe a pasta de cima dele em `dir`, no lugar de uma de mesmo
/// nome (que não passou na conferência, senão o Java não seria baixado). Apaga o arquivo e a temporária no fim,
/// dando certo ou não. Devolve a pasta do JDK.
fn extract(archive: &Path, dir: &Path) -> io::Result<PathBuf> {
    let name = archive.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = dir.join(format!(".{name}.extraindo"));
    let _ = fs::remove_dir_all(&tmp);
    let result = unpack(archive, &tmp, name.ends_with("zip")).and_then(|top| {
        let target = child(dir, &top).ok_or_else(|| io::Error::other(format!("pasta inválida no arquivo do JDK: {top}")))?;
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
        fs::rename(tmp.join(&top), &target)?;
        Ok(target)
    });
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_file(archive);
    result
}

/// Extrai em `into` e devolve a pasta de cima do primeiro item (`jdk-25.0.4.1+1`), como o `extractJdk` da 5.x.
fn unpack(archive: &Path, into: &Path, is_zip: bool) -> io::Result<String> {
    fs::create_dir_all(into)?;
    let file = fs::File::open(archive)?;
    let first: Option<String> = if is_zip {
        let mut z = zip::ZipArchive::new(file).map_err(io::Error::other)?;
        let first = z.name_for_index(0).and_then(|r| r.ok()).map(|s| s.to_string());
        z.extract(into).map_err(io::Error::other)?;
        first
    } else {
        let mut t = tar::Archive::new(flate2::read::GzDecoder::new(file));
        let mut first = None;
        for entry in t.entries()? {
            let mut entry = entry?;
            if first.is_none() {
                first = Some(entry.path()?.to_string_lossy().into_owned());
            }
            entry.unpack_in(into)?;
        }
        first
    };
    first
        .as_deref()
        .and_then(|f| f.split(['/', '\\']).find(|c| !c.is_empty() && *c != "."))
        .map(str::to_string)
        .ok_or_else(|| io::Error::other("arquivo do JDK vazio"))
}
```

- [ ] **Step 5: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib java`
Expected: todos os de `java` passam (5 + 5 + 6 + 5). Rodar `java::install` 3 vezes seguidas: passa sempre.

- [ ] **Step 6: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/testserver.rs crates/launcher-core/src/java
git commit -m "feat(core): baixar e extrair o JDK em runtime" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Migração dos ids com versão

**Files:**
- Create: `crates/launcher-core/src/config/migration.rs`
- Modify: `crates/launcher-core/src/config/mod.rs` (`pub mod migration;`)

- [ ] **Step 1: Testes que falham (os 4 da 5.x e o da falha no meio)**

`pub mod migration;` em `config/mod.rs` (ordem alfabética). `crates/launcher-core/src/config/migration.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use serde_json::json;

    const PERFIL: &str = "a1b2c3d4";
    const NOW: &str = "2026-12-10T12:00:00.000Z";

    fn profiles(ids: &[&str]) -> Value {
        json!({ "selected": ids[ids.len() - 1],
                "list": ids.iter().map(|id| json!({ "id": id, "name": id, "icon": "espada", "created": "" })).collect::<Vec<_>>() })
    }

    /// Pasta de dados com os arquivos dados (relativos a `instances/`).
    fn setup(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for rel in files {
            let p = dir.path().join("instances").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        dir
    }

    fn inst(dir: &tempfile::TempDir, rel: &str) -> PathBuf {
        dir.path().join("instances").join(rel)
    }

    fn moved(pairs: &[(&str, &str)]) -> Vec<Moved> {
        pairs.iter().map(|(f, t)| Moved { from: f.to_string(), to: t.to_string() }).collect()
    }

    #[test]
    fn newest_version_moves_with_profiles_java_settings_and_selected_server() {
        let dir = setup(&["oblyvium-26.2/mods/velho.jar", "oblyvium-26.3/mods/meu.jar", "oblyvium-26.3/saves/mundo/level.dat", &format!(".perfis/{PERFIL}/oblyvium-26.3/options.txt")]);
        let mut c = test_config(json!({
            "selectedServer": "oblyvium-26.3",
            "profiles": { "oblyvium-26.2": profiles(&["padrao"]), "oblyvium-26.3": profiles(&["padrao", PERFIL]) },
            "javaConfig": { "oblyvium-26.3": { "maxRAM": "6G" }, format!("oblyvium-26.3@{PERFIL}"): { "maxRAM": "8G" } },
            "gameConfig": { "oblyvium-26.3": { "fullscreen": true } },
            "modConfigurations": [{ "id": "oblyvium-26.3", "mods": { "x": false } }, { "id": "oblyvium", "mods": {} }]
        }));
        let m = c.migrate_versioned_ids(&["oblyvium", "oblyviumleve"], dir.path(), NOW);
        assert!(m.error.is_none());
        assert_eq!(m.moved, moved(&[("oblyvium-26.3", "oblyvium")]));

        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "oblyvium/saves/mundo/level.dat").exists());
        assert!(inst(&dir, &format!(".perfis/{PERFIL}/oblyvium/options.txt")).exists());
        assert!(inst(&dir, "oblyvium-26.2/mods/velho.jar").exists());
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.3");

        let v = c.value();
        assert_eq!(v["selectedServer"], "oblyvium");
        let ids: Vec<&str> = v["profiles"]["oblyvium"]["list"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["padrao", PERFIL]);
        assert!(v["profiles"].get("oblyvium-26.3").is_none());
        assert_eq!(v["javaConfig"], json!({ "oblyvium": { "maxRAM": "6G" }, format!("oblyvium@{PERFIL}"): { "maxRAM": "8G" } }));
        assert_eq!(v["gameConfig"], json!({ "oblyvium": { "fullscreen": true } }));
        assert_eq!(v["modConfigurations"], json!([{ "id": "oblyvium", "mods": { "x": false } }]));

        // Segunda vez não faz nada.
        assert!(c.migrate_versioned_ids(&["oblyvium", "oblyviumleve"], dir.path(), NOW).moved.is_empty());
    }

    #[test]
    fn nothing_moves_when_the_fixed_id_has_a_folder_of_this_launcher_or_the_panel_still_uses_versions() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", &format!("oblyvium/{VERSION_FILE}")]);
        let mut c = test_config(json!({ "profiles": { "oblyvium-26.3": profiles(&["padrao"]) }, "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved.is_empty());
        assert!(c.migrate_versioned_ids(&["oblyvium-26.3"], dir.path(), NOW).moved.is_empty());
        assert!(inst(&dir, "oblyvium-26.3/mods/meu.jar").exists());
    }

    #[test]
    fn folder_made_by_an_old_launcher_is_kept_aside() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", "oblyvium/options.txt", "oblyvium.antes-da-migracao/x"]);
        let mut c = test_config(json!({ "selectedServer": "oblyvium",
            "profiles": { "oblyvium-26.3": profiles(&["padrao"]), "oblyvium": profiles(&["padrao"]) },
            "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert_eq!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved, moved(&[("oblyvium-26.3", "oblyvium")]));
        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "oblyvium.antes-da-migracao-2/options.txt").exists());
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.3");
        assert!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved.is_empty());
    }

    #[test]
    fn version_without_a_folder_is_skipped() {
        let dir = setup(&["oblyvium-26.2/mods/meu.jar"]);
        let mut c = test_config(json!({ "profiles": { "oblyvium-26.2": profiles(&["padrao"]), "oblyvium-26.3": profiles(&["padrao"]) },
            "javaConfig": {}, "gameConfig": {}, "modConfigurations": [] }));
        assert_eq!(c.migrate_versioned_ids(&["oblyvium"], dir.path(), NOW).moved, moved(&[("oblyvium-26.2", "oblyvium")]));
        assert_eq!(fs::read_to_string(inst(&dir, &format!("oblyvium/{VERSION_FILE}"))).unwrap(), "26.2");
    }

    /// No Windows uma pasta com arquivo aberto dentro não pode ser renomeada (é o "jogo ainda aberto").
    #[cfg(windows)]
    #[test]
    fn a_failed_id_is_undone_and_earlier_ids_are_kept() {
        let dir = setup(&["oblyvium-26.3/mods/meu.jar", "outro-1.0/mods/a.jar", &format!(".perfis/{PERFIL}/outro-1.0/aberto.txt")]);
        let mut c = test_config(json!({
            "profiles": { "oblyvium-26.3": profiles(&["padrao"]), "outro-1.0": profiles(&["padrao", PERFIL]) },
            "javaConfig": { "outro-1.0": { "maxRAM": "4G" } }, "gameConfig": {}, "modConfigurations": []
        }));
        let _open = fs::File::open(inst(&dir, &format!(".perfis/{PERFIL}/outro-1.0/aberto.txt"))).unwrap();
        let m = c.migrate_versioned_ids(&["oblyvium", "outro"], dir.path(), NOW);
        assert!(m.error.is_some());
        assert_eq!(m.moved, moved(&[("oblyvium-26.3", "oblyvium")]));
        assert!(inst(&dir, "oblyvium/mods/meu.jar").exists());
        assert!(inst(&dir, "outro-1.0/mods/a.jar").exists(), "o padrão de outro-1.0 voltou");
        assert!(!inst(&dir, "outro").exists());
        assert!(c.value()["profiles"].get("outro-1.0").is_some());
        assert_eq!(c.value()["javaConfig"]["outro-1.0"]["maxRAM"], "4G");
    }
}
```

Se o teste de Windows não conseguir fazer o rename falhar (o arquivo aberto não impedir), apague só esse teste e diga no relatório.

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib config::migration` → erro de compilação.

- [ ] **Step 2: Implementar**

Acima dos testes em `migration.rs`:

```rust
//! Servidores que tinham a versão do Minecraft no id (`oblyvium-26.3`) passam para o id fixo (`oblyvium`)
//! (`servermigration.js`): pastas do jogo de cada perfil, perfis, Java, janela, mods opcionais e servidor
//! escolhido. Uma vez só: depois o id fixo tem `.versao-minecraft`.

use super::profiles::{config_key, DEFAULT_ID};
use super::Config;
use crate::instance::{game_dir, VERSION_FILE};
use regex::Regex;
use serde_json::Value;
use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static VERSIONED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+)-(\d+(?:\.\d+)*)$").expect("regex"));

#[derive(Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default)]
pub struct Migration {
    /// Ids que mudaram (pastas e config). Quem chama grava a config quando não está vazio, mesmo com `error`.
    pub moved: Vec<Moved>,
    /// Um rename falhou (jogo aberto): esse id foi desfeito e os seguintes nem tentados; tenta de novo no
    /// próximo carregamento.
    pub error: Option<io::Error>,
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa: Vec<u64> = a.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    let pb: Vec<u64> = b.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    for i in 0..pa.len().max(pb.len()) {
        let d = pa.get(i).unwrap_or(&0).cmp(pb.get(i).unwrap_or(&0));
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

/// `base`, `base-2`, `base-3`… o primeiro que não existe.
fn next_free(base: &Path) -> PathBuf {
    let mut dir = base.to_path_buf();
    let mut i = 2;
    while dir.exists() {
        let mut s = OsString::from(base.as_os_str());
        s.push(format!("-{i}"));
        dir = PathBuf::from(s);
        i += 1;
    }
    dir
}

/// Renomeia uma chave de `javaConfig`/`gameConfig` sem criar a seção se ela não existe.
fn rename_key(root: &mut Value, section: &str, from: &str, to: &str) {
    if let Some(map) = root.get_mut(section).and_then(Value::as_object_mut) {
        if let Some(v) = map.shift_remove(from) {
            map.insert(to.to_string(), v);
        }
    }
}

impl Config {
    /// Para cada id fixo da distribuição, leva o `<id>-<versão>` mais novo que tem pasta no disco. `data`: a
    /// pasta de dados. Muda a config em memória e renomeia pastas em `<dados>/instances`.
    pub fn migrate_versioned_ids(&mut self, server_ids: &[&str], data: &Path, now: &str) -> Migration {
        let mut out = Migration::default();
        for &to in server_ids {
            let Some(target) = game_dir(data, DEFAULT_ID, to) else { continue };
            let own = self.value["profiles"][to]["list"].as_array().is_some_and(|l| l.iter().any(|p| p["id"] != DEFAULT_ID));
            if target.join(VERSION_FILE).exists() || own {
                continue;
            }
            let ids: Vec<String> = self.value["profiles"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            let mut candidates: Vec<(String, String)> = ids
                .into_iter()
                .filter_map(|id| {
                    let c = VERSIONED.captures(&id)?;
                    let (base, version) = (c[1].to_string(), c[2].to_string());
                    (base == to && !server_ids.contains(&id.as_str())).then_some((id, version))
                })
                .filter(|(id, _)| self.profiles(id).list.iter().any(|p| game_dir(data, &p.id, id).is_some_and(|d| d.exists())))
                .collect();
            candidates.sort_by(|a, b| compare_versions(&b.1, &a.1));
            let Some((from, version)) = candidates.into_iter().next() else { continue };
            self.ensure_profiles(&from, now);
            let profiles: Vec<String> = self.profiles(&from).list.into_iter().map(|p| p.id).collect();

            let aside = target.exists().then(|| {
                let mut s = OsString::from(target.as_os_str());
                s.push(".antes-da-migracao");
                next_free(Path::new(&s))
            });
            let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut attempt = || -> io::Result<()> {
                if let Some(a) = &aside {
                    fs::rename(&target, a)?;
                }
                for p in &profiles {
                    let (Some(src), Some(dst)) = (game_dir(data, p, &from), game_dir(data, p, to)) else { continue };
                    if src.exists() && !dst.exists() {
                        fs::rename(&src, &dst)?;
                        moved.push((src, dst));
                    }
                }
                Ok(())
            };
            if let Err(e) = attempt() {
                for (src, dst) in moved.iter().rev() {
                    let _ = fs::rename(dst, src);
                }
                if let Some(a) = aside.as_ref().filter(|a| a.exists()) {
                    let _ = fs::rename(a, &target);
                }
                out.error = Some(e);
                return out;
            }

            for p in &profiles {
                let (old, new) = (config_key(&from, p), config_key(to, p));
                rename_key(&mut self.value, "javaConfig", &old, &new);
                rename_key(&mut self.value, "gameConfig", &old, &new);
                let list = self.value["modConfigurations"].as_array().cloned().unwrap_or_default();
                let list: Vec<Value> = list
                    .into_iter()
                    .filter(|c| c["id"] != new.as_str())
                    .map(|mut c| {
                        if c["id"] == old.as_str() {
                            c["id"] = new.clone().into();
                        }
                        c
                    })
                    .collect();
                self.value["modConfigurations"] = Value::Array(list);
            }
            let entry = self.value["profiles"].as_object_mut().and_then(|m| m.shift_remove(&from));
            if let (Some(e), Some(m)) = (entry, self.value["profiles"].as_object_mut()) {
                m.insert(to.to_string(), e);
            }
            if self.selected_server() == Some(from.as_str()) {
                self.set_selected_server(to);
            }
            for (_, dst) in &moved {
                // Já existe ou não grava: os mods ficam como estão (a 5.x usa a flag `wx`).
                let _ = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(dst.join(VERSION_FILE))
                    .and_then(|mut f| f.write_all(version.as_bytes()));
            }
            out.moved.push(Moved { from, to: to.to_string() });
        }
        out
    }
}
```

- [ ] **Step 3: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib config::migration`
Expected: 5 passed.

- [ ] **Step 4: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/src/config/mod.rs crates/launcher-core/src/config/migration.rs
git commit -m "feat(core): servidores com versão no id passam para o id fixo" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Apagar perfil pela lixeira

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/instance.rs`
- Modify: `crates/launcher-core/src/config/profiles.rs` (comentário)

- [ ] **Step 1: Dependência**

`trash = "5"` em `[dependencies]` (ordem alfabética).

- [ ] **Step 2: Testes que falham**

No `mod tests` de `crates/launcher-core/src/instance.rs`:

```rust
    use crate::config::test_config;
    use serde_json::json;
    use std::sync::Mutex;

    const P: &str = "0a1b2c3d";
    const NOW: &str = "2026-12-10T12:00:00.000Z";

    fn with_profile(extra_id: &str) -> crate::config::Config {
        test_config(json!({
            "profiles": { "rp": { "selected": extra_id, "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": "" },
                { "id": extra_id, "name": "Outro", "icon": "arco", "created": "" } ] } },
            "javaConfig": { format!("rp@{extra_id}"): { "maxRAM": "4G" } }
        }))
    }

    fn ids(c: &crate::config::Config) -> Vec<String> {
        c.profiles("rp").list.into_iter().map(|p| p.id).collect()
    }

    #[test]
    fn profile_root_only_for_safe_non_default_ids() {
        let data = Path::new("D");
        assert_eq!(profile_root(data, P), Some(data.join("instances").join(".perfis").join(P)));
        for bad in ["padrao", "", "..", ".", "a/b", "a\\b"] {
            assert_eq!(profile_root(data, bad), None, "{bad}");
        }
    }

    #[test]
    fn profile_folder_goes_to_the_trash_before_the_config_changes() {
        let rel = format!("instances/.perfis/{P}/rp/options.txt");
        let data = game(&[(rel.as_str(), "x")]);
        let mut c = with_profile(P);
        let calls = Mutex::new(Vec::new());
        let trash = |p: &Path| {
            calls.lock().unwrap().push(p.to_path_buf());
            Ok(())
        };
        remove_profile(&mut c, data.path(), "rp", P, NOW, &trash).unwrap();
        assert_eq!(*calls.lock().unwrap(), [data.path().join("instances").join(".perfis").join(P)]);
        assert_eq!(ids(&c), ["padrao"]);
        assert!(c.value()["javaConfig"].get(format!("rp@{P}")).is_none());
    }

    #[test]
    fn failed_trash_leaves_the_profile_and_its_settings() {
        let rel = format!("instances/.perfis/{P}/rp/options.txt");
        let data = game(&[(rel.as_str(), "x")]);
        let mut c = with_profile(P);
        let err = remove_profile(&mut c, data.path(), "rp", P, NOW, &|_| Err("em uso".into())).unwrap_err();
        assert_eq!(err, "em uso");
        assert_eq!(ids(&c), ["padrao", P]);
        assert_eq!(c.value()["javaConfig"][format!("rp@{P}")]["maxRAM"], "4G");
    }

    #[test]
    fn missing_folder_only_changes_the_config() {
        let data = tempfile::tempdir().unwrap();
        let mut c = with_profile(P);
        let called = Mutex::new(false);
        remove_profile(&mut c, data.path(), "rp", P, NOW, &|_| {
            *called.lock().unwrap() = true;
            Ok(())
        })
        .unwrap();
        assert!(!*called.lock().unwrap());
        assert_eq!(ids(&c), ["padrao"]);
    }

    #[test]
    fn default_unknown_and_unsafe_profiles_are_refused_without_trashing() {
        let data = tempfile::tempdir().unwrap();
        let never = |_: &Path| -> Result<(), String> { panic!("não devia mandar nada para a lixeira") };
        let mut c = with_profile(P);
        assert!(remove_profile(&mut c, data.path(), "rp", "padrao", NOW, &never).is_err());
        assert!(remove_profile(&mut c, data.path(), "rp", "ffffffff", NOW, &never).is_err());
        let mut c = with_profile("..");
        assert!(remove_profile(&mut c, data.path(), "rp", "..", NOW, &never).is_err());
    }

    /// Usa a lixeira de verdade e tira de lá o que pôs. `cargo test -p launcher-core --lib -- --ignored real_trash`
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    #[ignore]
    fn real_trash_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("perfil-teste-oblyvium");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        move_to_trash(&folder).unwrap();
        assert!(!folder.exists());
        let mine = || -> Vec<trash::TrashItem> {
            trash::os_limited::list()
                .unwrap()
                .into_iter()
                .filter(|i| i.name == "perfil-teste-oblyvium" && Path::new(&i.original_parent) == dir.path())
                .collect()
        };
        assert_eq!(mine().len(), 1);
        trash::os_limited::purge_all(mine()).unwrap();
        assert!(mine().is_empty());
    }
```

(O helper `game` já existe nesses testes: cria uma pasta temporária com os arquivos dados.)

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib instance` → erro de compilação.

- [ ] **Step 3: Implementar**

Em `crates/launcher-core/src/instance.rs`, acrescentar aos `use` `crate::config::Config` e `std::ffi::OsStr`, e no fim do arquivo (antes dos testes):

```rust
/// `<dados>/instances/.perfis/<perfil>` (profiles.js: instanceRoot) de um perfil que não é o padrão.
/// `None` se o id não é um nome de pasta seguro.
pub fn profile_root(data: &Path, profile: &str) -> Option<PathBuf> {
    if profile == DEFAULT_ID || profile.is_empty() || profile.contains(['/', '\\']) {
        return None;
    }
    let perfis = data.join("instances").join(".perfis");
    safe_join(&perfis, profile).filter(|p| p.parent() == Some(perfis.as_path()) && p.file_name() == Some(OsStr::new(profile)))
}

/// Manda para a lixeira do sistema (`shell.trashItem` da 5.x).
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| format!("Não foi possível mandar {} para a lixeira: {e}", path.display()))
}

/// Apaga um perfil (profilemanager.js: remove): a pasta `.perfis/<id>` vai para a lixeira **antes** de mexer na
/// config, então uma falha deixa o perfil e as configurações dele como estavam. Quem chama grava a config.
/// `trash`: `move_to_trash` (nos testes, um falso).
pub fn remove_profile(config: &mut Config, data: &Path, server: &str, profile: &str, now: &str, trash: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if profile == DEFAULT_ID {
        return Err("The default profile cannot be removed".into());
    }
    if !config.profiles(server).list.iter().any(|p| p.id == profile) {
        return Err(format!("Unknown profile {profile} for {server}"));
    }
    let root = profile_root(data, profile).ok_or_else(|| format!("Refusing to trash {profile}: not a profile folder"))?;
    if root.exists() {
        trash(&root)?;
    }
    config.remove_profile(server, profile, now)
}
```

Em `crates/launcher-core/src/config/profiles.rs`, trocar as duas linhas de comentário `// shortcut: só tira o perfil da config; ...` acima de `remove_profile` por:

```rust
    /// Só a config. Para apagar de verdade use `instance::remove_profile`, que manda a pasta para a lixeira antes.
```

- [ ] **Step 4: Ver passar**

Run: `/c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib instance`
Expected: os de `instance` passam (o `real_trash_round_trip` aparece como ignorado).

- [ ] **Step 5: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/Cargo.toml Cargo.lock crates/launcher-core/src/instance.rs crates/launcher-core/src/config/profiles.rs
git commit -m "feat(core): apagar perfil manda a pasta para a lixeira antes da config" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Exemplo do Java

**Files:**
- Create: `crates/launcher-core/examples/java.rs`

- [ ] **Step 1: Exemplo**

```rust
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
    if data.components().any(protected) {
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
```

- [ ] **Step 2: Compilar e conferir a recusa**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe build -p launcher-core --example java
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --example java -- "C:/x/.OblyviumLauncher" oblyviumvulkan; echo "exit $?"
```
Expected: o erro de recusa, `exit 1`, e `C:/x` não foi criado.

- [ ] **Step 3: Commit**

```bash
/c/Users/Erick/.cargo/bin/cargo.exe test --workspace && /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings
git add crates/launcher-core/examples/java.rs
git commit -m "feat(core): exemplo que acha ou instala o Java numa pasta de teste" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: Verificação e fim da Fase 3

Feita pelo controlador (não por subagente). A `.OblyviumLauncher` é lida, nunca gravada. Em bash, `T=$(cygpath -m "$TEMP")/oblyvium-fase3`, `R=$(cygpath -m "$APPDATA")/.OblyviumLauncher`, `S=` a pasta de rascunho da sessão.

- [ ] **Step 1: Testes, clippy e a lixeira de verdade**

`cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings`: anotar o número de testes. Depois `cargo test -p launcher-core --lib -- --ignored real_trash`: passa, e a lixeira fica como estava.

- [ ] **Step 2: Retrato da pasta de dados (antes)**

Como na 3b (contagem, última gravação, processos da 5.x e do Java abertos).

- [ ] **Step 3: Pasta vazia preparada pelo Rust inteiro (3a + 3b + 3c)**

```bash
cd /e/Oblyvium-Projects/OblyviumLauncher-tauri
/c/Users/Erick/.cargo/bin/cargo.exe build -q -p launcher-core --release --example pack --example java
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example pack -- "$T" oblyviumvulkan
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example java -- "$T" oblyviumvulkan
/c/Users/Erick/.cargo/bin/cargo.exe run -q -p launcher-core --release --example java -- "$T" oblyviumvulkan
```
Rodar em segundo plano. Expected:
- pack: como a 1ª passada da 3b;
- java, 1ª: `Missing` → status de download e extração → `java.version` 25.x, vendor Eclipse Adoptium; anotar tempo e o nome da pasta em `runtime/x64`;
- java, 2ª: "achou sem baixar", sem status de download; anotar tempo.
- `runtime/x64` tem só a pasta do JDK (sem `.zip`, sem `.extraindo`).

- [ ] **Step 4: Comparar com a 5.x, só lendo**

`$S/fase3-diff.py`: o `fase3b-diff.py` com uma terceira árvore, `runtime/x64/<pasta do JDK>`:
- se a pasta da 5.x em `$R/runtime/x64` tem o mesmo nome, comparar sha256 arquivo a arquivo (esperado: tudo igual);
- se o nome é outro (o Adoptium publicou um JDK mais novo depois do da 5.x), comparar só a lista de caminhos relativos e anotar as duas versões.

Expected em `common/` e `instances/oblyviumvulkan/`: o mesmo da 3b (diferenças só nas configurações do jogador e no que a Mojang ou o servidor publicaram depois; cada uma explicada). Nenhum `.part`.

- [ ] **Step 5: Retrato depois, limpeza e resultado**

- Repetir o retrato do Step 2 e explicar qualquer arquivo novo da `.OblyviumLauncher` (5.x ou jogo abertos); nenhum pode ser de caminho que os exemplos gravaram.
- Apagar `%TEMP%\oblyvium-fase3`.
- Acrescentar em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` a seção `## Fase 3c (Java, migração e lixeira do perfil)` (commits, testes, tempos, versão do JDK, comparação do `runtime`, teste da lixeira, o que ficou sem teste) e a seção `## Fim da Fase 3`: a pasta vazia preparada pelo Rust bate com a da 5.x, com cada diferença explicada; o que liga no app na fase seguinte (migração no carregamento e no `distro::sync`, Jogar = `prepare::run` + `java::find`/`install` + gravar a config, apagar perfil = `instance::remove_profile` + gravar, a pergunta do Java, `spawn_blocking` nas partes que bloqueiam).
- Commit: `git commit -am "docs: resultado da Fase 3c e fim da Fase 3" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"`.
