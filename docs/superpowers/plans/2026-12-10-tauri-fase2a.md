# Fase 2a — Distribuição, servidores, perfis e mods do modpack (Tauri) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** o launcher em Tauri lê a distribuição de verdade, mostra os servidores, guarda o servidor e o perfil escolhidos, liga e desliga os mods opcionais do modpack e calcula a memória com os limites de cada servidor, tudo em Rust e no mesmo `config.json` da 5.x.

**Architecture:** o módulo novo `launcher_core::distro` traz o modelo da distribuição (o que a 5.x pega do helios-core), o Java de cada servidor, os mods opcionais, a busca (servidor, depois cópia local) e a "visão" que a interface lê. O módulo `config` ganha os perfis e as chaves por perfil (`javaConfig`, `gameConfig`, `modConfigurations`). O Tauri guarda a distribuição em memória e cada comando que muda algo devolve a visão inteira; o `tauri.ts` guarda essa visão e responde dela os métodos síncronos do contrato.

**Tech Stack:** Rust (serde_json com `preserve_order`, reqwest 0.13, tokio nos testes), Tauri 2, TypeScript (`@tauri-apps/api`).

**Fontes:** o comportamento da 5.4.2 está levantado em `docs/superpowers/notes/2026-12-10-fase2-brief-distro-perfis.md` (seções citadas como "brief §N"). Spec: `docs/superpowers/specs/2026-12-09-reescrita-tauri-design.md` §8.

---

## Escopo

A Fase 2 da spec foi dividida em três planos:

- **2a (este):** distribuição, lista de servidores, perfis, Java e memória por servidor, mods opcionais do modpack.
- **2b:** contas Microsoft e offline, renovação de token (levantamento em `docs/superpowers/notes/2026-12-10-fase2-brief-contas-feeds.md` §1).
- **2c:** status do servidor, notícias, notificações e novidades (mesmo levantamento, §2 e §3).

Regras que valem para todo o plano:

- **Nada é escrito na pasta de dados (`.OblyviumLauncher`) até a Fase 3.** Por isso ficam de fora:
  - a migração de pastas de servidor com versão no id (`servermigration.js`, brief §8): ela renomeia pastas em `instances`. Vai para a Fase 3, junto com o resto da escrita em disco;
  - mandar a pasta `.perfis/<id>` para a lixeira ao excluir um perfil: aqui a exclusão só tira o perfil da config.
- O `config.json` do Tauri fica na pasta própria dele (`OBLYVIUM_CONFIG_DIR` ou `<config>/Oblyvium Launcher Tauri`), e a cópia local da distribuição (`distribution.json`) fica nessa mesma pasta.
- Criar e duplicar perfil não estão no contrato da interface (`ui/src/backend/types.ts`) e não entram aqui.
- As travas "Jogo aberto" de `selectProfile` e `removeProfile` dependem do lançamento (Fase 4) e entram com ele.
- Instâncias (`inst-…`) são Fase 5.

## Mapa de arquivos

| Arquivo | O quê |
|---|---|
| `crates/launcher-core/src/lib.rs` | declara `pub mod distro;` |
| `crates/launcher-core/src/distro/mod.rs` (novo) | modelo: `Distribution`, `Server`, `Module`, `Required`; leitura do JSON; servidor principal |
| `crates/launcher-core/src/distro/java.rs` (novo) | Java efetivo do servidor e o padrão do Java 25 para Minecraft 26+ |
| `crates/launcher-core/src/distro/packmods.rs` (novo) | mods opcionais: varredura, mescla, árvore, contagem, mudança |
| `crates/launcher-core/src/distro/sync.rs` (novo) | o que a 5.x faz na config depois de carregar a distribuição |
| `crates/launcher-core/src/distro/view.rs` (novo) | `ServerInfo` e `DistroView`, que a interface lê |
| `crates/launcher-core/src/distro/fetch.rs` (novo) | busca no servidor com 10 s de limite, cópia local, volta à cópia |
| `crates/launcher-core/src/config/mod.rs` | `pub mod java; pub mod profiles;`, servidor selecionado, `test_config` |
| `crates/launcher-core/src/config/java.rs` (novo) | `javaConfig`, `gameConfig`, `modConfigurations` por chave; Java gerenciado |
| `crates/launcher-core/src/config/profiles.rs` (novo) | perfis em `config.profiles`; data ISO |
| `crates/launcher-core/src/config/settings.rs` | `game_settings` passa a receber a memória dos servidores |
| `crates/launcher-core/Cargo.toml` | `reqwest`, e `tokio` nos testes |
| `src-tauri/src/commands.rs` | distribuição no estado e os comandos novos |
| `src-tauri/src/main.rs` | estado novo e registro dos comandos |
| `ui/src/backend/profile-icons.ts` (novo) | ícones de perfil copiados de `app/assets/js/profileicons.js` |
| `ui/src/backend/tauri.ts` | servidores, perfis, mods e Java vindos do Rust |

**Cargo:** se `cargo` não estiver no PATH do terminal, use `& "$env:USERPROFILE\.cargo\bin\cargo.exe"` no PowerShell. Todos os comandos rodam na raiz do worktree (`E:\Oblyvium-Projects\OblyviumLauncher-tauri`).

---

### Task 1: Java de cada servidor

Porta `parseEffectiveJavaOptions` e `mcVersionAtLeast` do helios e `javadefaults.js` (brief §2 e §3). As funções recebem o JSON cru do servidor, para não depender do modelo da Task 2.

**Files:**
- Modify: `crates/launcher-core/src/lib.rs`
- Create: `crates/launcher-core/src/distro/mod.rs`
- Create: `crates/launcher-core/src/distro/java.rs`

- [ ] **Step 1: Declarar o módulo**

`crates/launcher-core/src/lib.rs` fica:

```rust
pub mod config;
pub mod distro;
pub mod vac;
```

`crates/launcher-core/src/distro/mod.rs` (a Task 2 completa este arquivo):

```rust
//! Distribuição (distribution.json) no formato do helios-core da 5.x.

pub mod java;
```

- [ ] **Step 2: Escrever os testes**

`crates/launcher-core/src/distro/java.rs`, só com os testes por enquanto:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts(supported: &str, major: u64, dist: &str) -> JavaOptions {
        JavaOptions { supported: supported.into(), suggested_major: major, distribution: dist.into() }
    }

    #[test]
    fn version_compare_like_helios() {
        assert!(mc_version_at_least("1.20.5", "1.21"));
        assert!(!mc_version_at_least("1.20.5", "1.20"));
        assert!(mc_version_at_least("1.17", "1.17"));
        assert!(mc_version_at_least("1.17", "26.1"));
        assert!(!mc_version_at_least("1.17", "1.16.5"));
    }

    #[test]
    fn default_java_follows_the_minecraft_version() {
        let e = |mc: &str| effective(&json!({ "minecraftVersion": mc }), "win32", "x64");
        assert_eq!(e("1.21.4"), opts(">=21.x", 21, "TEMURIN"));
        assert_eq!(e("1.20.5").suggested_major, 21);
        assert_eq!(e("1.20.4").suggested_major, 17);
        assert_eq!(e("1.18.2").supported, ">=17.x");
        assert_eq!(e("1.12.2"), opts("8.x", 8, "TEMURIN"));
        assert_eq!(effective(&json!({ "minecraftVersion": "1.21.4" }), "darwin", "arm64").distribution, "CORRETTO");
    }

    #[test]
    fn most_specific_platform_option_replaces_all_three_fields() {
        let s = json!({
            "minecraftVersion": "1.16.5",
            "javaOptions": {
                "supported": ">=17.x", "suggestedMajor": 17, "distribution": "ZULU",
                "platformOptions": [
                    { "platform": "win32", "supported": ">=21.x", "suggestedMajor": 21 },
                    { "platform": "win32", "architecture": "x64", "suggestedMajor": 22 }
                ]
            }
        });
        // A opção exata não traz `supported` nem `distribution`: eles caem no padrão, não no nível de cima.
        assert_eq!(effective(&s, "win32", "x64"), opts("8.x", 22, "TEMURIN"));
        // Como no helios: a opção x64 é a última da mesma plataforma e vence também no arm64.
        assert_eq!(effective(&s, "win32", "arm64"), opts("8.x", 22, "TEMURIN"));
        assert_eq!(effective(&s, "linux", "x64"), opts(">=17.x", 17, "ZULU"));
    }

    #[test]
    fn minecraft_26_and_later_need_java_25() {
        for mc in ["26.1", "26.2", "27"] {
            assert_eq!(required_java(mc), Some((">=25.x", 25)), "{mc}");
        }
        for mc in ["1.21.4", "1.20.1", "1.12.2", "1.7.10", "", "snapshot"] {
            assert_eq!(required_java(mc), None, "{mc}");
        }
    }

    #[test]
    fn java_25_default_respects_explicit_java_options() {
        let eff = opts(">=21.x", 21, "TEMURIN");
        let with = |jo: serde_json::Value| json!({ "minecraftVersion": "26.2", "javaOptions": jo });
        let mc26 = json!({ "minecraftVersion": "26.2" });
        assert_eq!(with_defaults_for_new_versions(&mc26, eff.clone()), opts(">=25.x", 25, "TEMURIN"));
        assert_eq!(with_defaults_for_new_versions(&json!({ "minecraftVersion": "1.20.1" }), eff.clone()), eff);
        assert_eq!(with_defaults_for_new_versions(&with(json!({ "supported": ">=26.x", "suggestedMajor": 26 })), eff.clone()), eff);
        let platform = with(json!({ "platformOptions": [{ "platform": "win32", "suggestedMajor": 24 }] }));
        assert_eq!(with_defaults_for_new_versions(&platform, eff.clone()), eff);
        // Só `ram` não é escolher o Java.
        assert_eq!(with_defaults_for_new_versions(&with(json!({ "ram": { "minimum": 4096 } })), eff.clone()).suggested_major, 25);
        let once = with_defaults_for_new_versions(&mc26, eff);
        assert_eq!(with_defaults_for_new_versions(&mc26, once).suggested_major, 25);
    }
}
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p launcher-core distro::java`
Expected: erro de compilação (`effective`, `JavaOptions` e o resto não existem).

- [ ] **Step 4: Implementar**

Acima do bloco de testes, em `crates/launcher-core/src/distro/java.rs`:

```rust
//! Java de cada servidor (helios-core: parseEffectiveJavaOptions e mcVersionAtLeast; javadefaults.js).

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct JavaOptions {
    /// Faixa aceita, como ">=21.x".
    pub supported: String,
    pub suggested_major: u64,
    pub distribution: String,
}

/// `process.platform` do Node, que é o que a distribuição usa.
pub fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        os => os,
    }
}

/// `process.arch` do Node.
pub fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        arch => arch,
    }
}

/// `parseInt` do JS: espaços à esquerda, sinal e os dígitos do começo. Sem dígito é NaN, aqui `None`.
fn parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let (neg, rest) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: i64 = digits.parse().ok()?;
    Some(if neg { -n } else { n })
}

/// `mcVersionAtLeast` do helios: compara pedaço a pedaço; um pedaço que não é número não decide.
pub fn mc_version_at_least(desired: &str, actual: &str) -> bool {
    let actual: Vec<&str> = actual.split('.').collect();
    for (i, d) in desired.split('.').enumerate() {
        let a = actual.get(i).copied().unwrap_or("0");
        if let (Some(d), Some(a)) = (parse_int(d), parse_int(a)) {
            if a > d {
                return true;
            }
            if a < d {
                return false;
            }
        }
    }
    true
}

/// Java do servidor para esta plataforma (helios: parseEffectiveJavaOptions).
pub fn effective(server: &Value, platform: &str, arch: &str) -> JavaOptions {
    let jo = &server["javaOptions"];
    let mut exact = None;
    let mut same_platform = None;
    for o in jo["platformOptions"].as_array().into_iter().flatten() {
        if o["platform"].as_str() == Some(platform) {
            if o["architecture"].as_str() == Some(arch) {
                exact = Some(o);
            } else {
                same_platform = Some(o);
            }
        }
    }
    // A opção mais específica substitui os três campos de uma vez, mesmo os que ela não traz.
    let chosen = exact.or(same_platform).unwrap_or(jo);
    let mc = server["minecraftVersion"].as_str().unwrap_or_default();
    let (range, major) = if mc_version_at_least("1.20.5", mc) {
        (">=21.x", 21)
    } else if mc_version_at_least("1.17", mc) {
        (">=17.x", 17)
    } else {
        ("8.x", 8)
    };
    let dist = if platform == "darwin" { "CORRETTO" } else { "TEMURIN" };
    JavaOptions {
        supported: chosen["supported"].as_str().unwrap_or(range).to_string(),
        suggested_major: chosen["suggestedMajor"].as_u64().unwrap_or(major),
        distribution: chosen["distribution"].as_str().unwrap_or(dist).to_string(),
    }
}

/// Minecraft 26 em diante pede Java 25 (javadefaults.js: requiredJava).
pub fn required_java(mc: &str) -> Option<(&'static str, u64)> {
    let major = parse_int(mc.split('.').next().unwrap_or_default())?;
    (major >= 26).then_some((">=25.x", 25))
}

/// O servidor escolheu o Java na distribuição (javadefaults.js: hasExplicitJava). Só `ram` não conta.
pub fn has_explicit_java(jo: &Value) -> bool {
    !jo.is_null()
        && (!jo["supported"].is_null()
            || !jo["suggestedMajor"].is_null()
            || jo["platformOptions"].as_array().is_some_and(|a| !a.is_empty()))
}

/// javadefaults.js: apply, para um servidor.
pub fn with_defaults_for_new_versions(server: &Value, mut eff: JavaOptions) -> JavaOptions {
    if !has_explicit_java(&server["javaOptions"]) {
        if let Some((supported, major)) = required_java(server["minecraftVersion"].as_str().unwrap_or_default()) {
            eff.supported = supported.to_string();
            eff.suggested_major = major;
        }
    }
    eff
}
```

- [ ] **Step 5: Rodar e ver passar**

Run: `cargo test -p launcher-core distro::java`
Expected: 5 passed.

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/lib.rs crates/launcher-core/src/distro
git commit -m "feat(core): Java de cada servidor da distribuição" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Modelo da distribuição

Porta o que a 5.x usa de `HeliosDistribution`, `HeliosServer` e `HeliosModule` (brief §2). O servidor guarda o JSON cru (`raw`) e as leituras usam ele, como o `rawServer` da 5.x. O endereço (host e porta) fica para a 2c, que é quem usa.

**Files:**
- Modify: `crates/launcher-core/src/distro/mod.rs`

- [ ] **Step 1: Escrever os testes**

No fim de `crates/launcher-core/src/distro/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maven_id_gives_versionless_id_and_version() {
        let m = Module::parse(&json!({ "id": "net.x:jei:15.2.0@jar", "type": "ForgeMod" }));
        assert_eq!((m.versionless_id.as_str(), m.version.as_deref()), ("net.x:jei", Some("15.2.0")));
        assert_eq!(m.required, Required { value: true, def: true });
        let c = Module::parse(&json!({ "id": "g:a:1.0:client", "type": "Library", "required": { "value": false } }));
        assert_eq!(c.versionless_id, "g:a:client");
        assert_eq!(c.required, Required { value: false, def: true });
    }

    #[test]
    fn sub_modules_are_parsed_recursively() {
        let m = Module::parse(&json!({
            "id": "a:pai:1", "type": "ForgeMod",
            "subModules": [{ "id": "a:filho:2", "type": "ForgeMod", "name": "Filho" }]
        }));
        assert_eq!(m.sub_modules.len(), 1);
        assert_eq!(m.sub_modules[0].name.as_deref(), Some("Filho"));
    }

    #[test]
    fn first_main_server_wins_and_index_zero_is_the_fallback() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "a" }, { "id": "b", "mainServer": true }, { "id": "c", "mainServer": true }
        ]}))
        .unwrap();
        assert_eq!(d.main_server().unwrap().id(), "b");
        assert!(!d.server("c").unwrap().main);
        let d = Distribution::parse(json!({ "servers": [{ "id": "a" }, { "id": "b" }] })).unwrap();
        assert_eq!(d.main_server().unwrap().id(), "a");
    }

    #[test]
    fn select_and_mobile_servers_are_not_listed() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "SELECT" }, { "id": "celular", "mobile": true }, { "id": "rp" }
        ]}))
        .unwrap();
        let listed: Vec<&str> = d.servers.iter().filter(|s| s.listed()).map(Server::id).collect();
        assert_eq!(listed, ["rp"]);
    }

    #[test]
    fn server_ram_and_java_come_from_the_raw_server() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "rp", "minecraftVersion": "1.20.1", "javaOptions": { "ram": { "minimum": 4096 } } }
        ]}))
        .unwrap();
        let s = &d.servers[0];
        assert_eq!(s.ram(), Some(&json!({ "minimum": 4096 })));
        assert_eq!(s.java.suggested_major, 17);
        assert_eq!(s.mc_version(), "1.20.1");
    }

    #[test]
    fn distribution_without_servers_or_ids_is_refused() {
        assert!(Distribution::parse(json!({})).is_err());
        assert!(Distribution::parse(json!({ "servers": [{ "name": "sem id" }] })).is_err());
    }
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core distro::tests`
Expected: erro de compilação (`Module`, `Distribution` não existem).

- [ ] **Step 3: Implementar**

`crates/launcher-core/src/distro/mod.rs`, acima dos testes:

```rust
//! Distribuição (distribution.json) no formato do helios-core da 5.x.

pub mod java;

use serde_json::Value;

pub use java::JavaOptions;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Required {
    pub value: bool,
    pub def: bool,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub id: String,
    pub name: Option<String>,
    /// `type` da distribuição: ForgeMod, Library, Fabric...
    pub kind: String,
    pub required: Required,
    /// `group:artifact` (e `:classifier`): a chave do mod em `modConfigurations`.
    pub versionless_id: String,
    pub version: Option<String>,
    pub sub_modules: Vec<Module>,
}

#[derive(Debug, Clone)]
pub struct Server {
    pub raw: Value,
    pub modules: Vec<Module>,
    pub java: JavaOptions,
    pub main: bool,
}

#[derive(Debug, Clone)]
pub struct Distribution {
    pub raw: Value,
    pub servers: Vec<Server>,
}

/// `group:artifact[:version[:classifier]][@ext]` (MavenUtil do helios). Fora desse formato, o id inteiro.
fn maven(id: &str) -> (String, Option<String>) {
    let base = id.split('@').next().unwrap_or(id);
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return (id.to_string(), None);
    }
    let mut versionless = format!("{}:{}", parts[0], parts[1]);
    if let Some(classifier) = parts.get(3) {
        versionless.push(':');
        versionless.push_str(classifier);
    }
    (versionless, parts.get(2).map(|v| v.to_string()))
}

impl Module {
    pub fn parse(v: &Value) -> Module {
        let id = v["id"].as_str().unwrap_or_default().to_string();
        let (versionless_id, version) = maven(&id);
        let req = &v["required"];
        Module {
            name: v["name"].as_str().map(str::to_string),
            kind: v["type"].as_str().unwrap_or_default().to_string(),
            // Sem `required`, o módulo é obrigatório e vem ligado (helios: resolveRequired).
            required: Required { value: req["value"].as_bool().unwrap_or(true), def: req["def"].as_bool().unwrap_or(true) },
            versionless_id,
            version,
            sub_modules: v["subModules"].as_array().map(|a| a.iter().map(Module::parse).collect()).unwrap_or_default(),
            id,
        }
    }
}

impl Server {
    pub fn id(&self) -> &str {
        self.raw["id"].as_str().unwrap_or_default()
    }

    pub fn mc_version(&self) -> &str {
        self.raw["minecraftVersion"].as_str().unwrap_or_default()
    }

    /// `javaOptions.ram` (`minimum` e `recommended` em MB), se houver.
    pub fn ram(&self) -> Option<&Value> {
        self.raw.pointer("/javaOptions/ram").filter(|v| !v.is_null())
    }

    /// Servidor que aparece na lista: a 5.x esconde o "SELECT" e os de celular.
    pub fn listed(&self) -> bool {
        self.id() != "SELECT" && self.raw["mobile"].is_null()
    }
}

impl Distribution {
    pub fn parse(raw: Value) -> Result<Distribution, String> {
        let list = raw["servers"].as_array().ok_or("a distribuição não tem lista de servidores")?;
        if list.iter().any(|s| s["id"].as_str().is_none()) {
            return Err("servidor sem id na distribuição".into());
        }
        // O primeiro com mainServer ganha; sem nenhum, o primeiro da lista (helios: resolveMainServerIndex).
        let main = list.iter().position(|s| s["mainServer"].as_bool() == Some(true)).unwrap_or(0);
        let (platform, arch) = (java::node_platform(), java::node_arch());
        let servers = list
            .iter()
            .enumerate()
            .map(|(i, s)| Server {
                modules: s["modules"].as_array().map(|a| a.iter().map(Module::parse).collect()).unwrap_or_default(),
                java: java::with_defaults_for_new_versions(s, java::effective(s, platform, arch)),
                main: i == main,
                raw: s.clone(),
            })
            .collect();
        Ok(Distribution { raw, servers })
    }

    pub fn server(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.id() == id)
    }

    pub fn main_server(&self) -> Option<&Server> {
        self.servers.iter().find(|s| s.main)
    }
}
```

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core distro::`
Expected: 11 passed (5 de java, 6 do modelo).

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/distro/mod.rs
git commit -m "feat(core): modelo da distribuição" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Mods opcionais do modpack

Porta as funções puras de `core/distrosync.js` (brief §4). O formato salvo é o da 5.x: `mods: { "<versionless_id>": bool | { "value"?: bool, "mods": {...} } }`.

**Files:**
- Modify: `crates/launcher-core/src/distro/mod.rs` (adicionar `pub mod packmods;` abaixo de `pub mod java;`)
- Create: `crates/launcher-core/src/distro/packmods.rs`

- [ ] **Step 1: Escrever os testes**

`crates/launcher-core/src/distro/packmods.rs`, só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Required;
    use serde_json::json;

    fn m(id: &str, required: bool, def: bool, kind: &str, subs: Vec<Module>) -> Module {
        Module {
            id: format!("{id}:1.0.0"),
            name: Some(id.to_string()),
            kind: kind.to_string(),
            required: Required { value: required, def },
            versionless_id: id.to_string(),
            version: Some("1.0.0".into()),
            sub_modules: subs,
        }
    }

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn resolve_lists_only_optional_mods() {
        let mdls = [
            m("a:core", true, true, "ForgeMod", vec![]),
            m("a:map", false, false, "ForgeMod", vec![]),
            m("a:lib", false, false, "Library", vec![]),
        ];
        assert_eq!(Value::Object(resolve(&mdls, None)), json!({ "a:map": false }));
    }

    #[test]
    fn resolve_keeps_the_previous_choice() {
        let mdls = [m("a:map", false, false, "ForgeMod", vec![])];
        let old = map(json!({ "a:map": true }));
        assert_eq!(Value::Object(resolve(&mdls, Some(&old))), json!({ "a:map": true }));
    }

    #[test]
    fn resolve_includes_optional_children_of_a_required_mod() {
        let mdls = [m("a:core", true, true, "ForgeMod", vec![m("a:extra", false, true, "ForgeMod", vec![])])];
        assert_eq!(Value::Object(resolve(&mdls, None)), json!({ "a:core": { "mods": { "a:extra": true } } }));
    }

    #[test]
    fn tree_shows_state_and_availability() {
        let mdls = [m("a:opt", false, true, "ForgeMod", vec![m("a:child", false, true, "ForgeMod", vec![])])];
        let conf = map(json!({ "a:opt": { "value": false, "mods": { "a:child": true } } }));
        let t = tree(&mdls, &conf, &[], true);
        assert!(!t[0].enabled);
        assert!(!t[0].required);
        assert!(!t[0].children[0].available);
        assert_eq!(t[0].children[0].path, ["a:opt", "a:child"]);
        assert_eq!(count(&t), 2);
    }

    #[test]
    fn value_of_follows_the_launch_rule() {
        assert!(value_of(&map(json!({})), "x", true));
        assert!(!value_of(&map(json!({ "x": false })), "x", true));
        assert!(value_of(&map(json!({ "x": { "mods": {} } })), "x", false));
        assert!(!value_of(&map(json!({ "x": { "value": false } })), "x", true));
    }

    #[test]
    fn set_value_creates_missing_levels() {
        let mut mods = map(json!({ "a:opt": true }));
        set_value(&mut mods, &["a:opt".into(), "a:child".into()], false);
        assert_eq!(Value::Object(mods.clone()), json!({ "a:opt": { "value": true, "mods": { "a:child": false } } }));
        set_value(&mut mods, &["a:opt".into()], false);
        assert_eq!(mods["a:opt"]["value"], false);
    }

    #[test]
    fn merge_table() {
        assert_eq!(merge(&json!(false), json!(true), false), json!(false));
        assert_eq!(merge(&json!(false), json!({ "mods": {} }), false), json!({ "mods": {}, "value": false }));
        assert_eq!(merge(&json!(false), json!({ "mods": {} }), true), json!({ "mods": {} }));
        assert_eq!(merge(&json!({ "mods": {} }), json!(false), false), json!(true));
        assert_eq!(
            merge(&json!({ "value": false, "mods": { "a": false } }), json!({ "mods": { "a": true, "b": true } }), false),
            json!({ "mods": { "a": false, "b": true }, "value": false })
        );
    }
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core distro::packmods`
Expected: erro de compilação.

- [ ] **Step 3: Implementar**

Acima dos testes, em `crates/launcher-core/src/distro/packmods.rs`:

```rust
//! Mods opcionais do modpack (core/distrosync.js: as funções puras).

use super::Module;
use serde::Serialize;
use serde_json::{json, Map, Value};

const OPTIONAL_TYPES: [&str; 4] = ["ForgeMod", "LiteMod", "LiteLoader", "FabricMod"];

/// Mesmo formato de `PackMod` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PackMod {
    pub id: String,
    pub path: Vec<String>,
    pub name: String,
    pub version: String,
    pub required: bool,
    pub enabled: bool,
    pub available: bool,
    pub children: Vec<PackMod>,
}

pub fn is_pack_mod(m: &Module) -> bool {
    OPTIONAL_TYPES.contains(&m.kind.as_str())
}

/// scanOptionalSubModules: `{ mods, value? }` se houver opcionais abaixo, senão o `def` de `origin`.
pub fn scan(mdls: &[Module], origin: &Module) -> Value {
    let mut mods = Map::new();
    for m in mdls.iter().filter(|m| is_pack_mod(m)) {
        if !m.required.value {
            mods.insert(m.versionless_id.clone(), scan(&m.sub_modules, m));
        } else if !m.sub_modules.is_empty() {
            let v = scan(&m.sub_modules, m);
            if v.is_object() {
                mods.insert(m.versionless_id.clone(), v);
            }
        }
    }
    if mods.is_empty() {
        return Value::Bool(origin.required.def);
    }
    let mut ret = Map::new();
    ret.insert("mods".into(), Value::Object(mods));
    if !origin.required.value {
        ret.insert("value".into(), Value::Bool(origin.required.def));
    }
    Value::Object(ret)
}

/// mergeModConfiguration: leva a escolha antiga `o` para a configuração nova `n`.
pub fn merge(o: &Value, n: Value, n_req: bool) -> Value {
    match (o, n) {
        (Value::Bool(o), Value::Bool(_)) => Value::Bool(*o),
        (Value::Bool(o), Value::Object(mut n)) => {
            if !n_req {
                n.insert("value".into(), Value::Bool(*o));
            }
            Value::Object(n)
        }
        (Value::Object(o), Value::Bool(_)) => o.get("value").cloned().unwrap_or(Value::Bool(true)),
        (Value::Object(o), Value::Object(mut n)) => {
            if !n_req {
                n.insert("value".into(), o.get("value").cloned().unwrap_or(Value::Bool(true)));
            }
            if let Some(Value::Object(n_mods)) = n.get_mut("mods") {
                for (k, v) in n_mods.iter_mut() {
                    if let Some(old) = o.get("mods").and_then(|m| m.get(k)).filter(|x| !x.is_null()) {
                        *v = merge(old, v.take(), false);
                    }
                }
            }
            Value::Object(n)
        }
        (_, n) => n,
    }
}

/// resolveModConfiguration: a configuração dos mods de um servidor, mantendo as escolhas de `old`.
pub fn resolve(mdls: &[Module], old: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut mods = Map::new();
    for m in mdls.iter().filter(|m| is_pack_mod(m)) {
        let id = &m.versionless_id;
        let prev = old.and_then(|o| o.get(id)).filter(|v| !v.is_null());
        if !m.required.value {
            let v = scan(&m.sub_modules, m);
            mods.insert(id.clone(), match prev {
                Some(p) => merge(p, v, false),
                None => v,
            });
        } else if !m.sub_modules.is_empty() {
            let v = scan(&m.sub_modules, m);
            if v.is_object() {
                mods.insert(id.clone(), match prev {
                    Some(p) => merge(p, v, true),
                    None => v,
                });
            }
        }
    }
    mods
}

/// `Boolean(x)` do JS para o que pode estar em `value`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// packModValue: a mesma regra do lançamento (ProcessBuilder.isModEnabled).
pub fn value_of(conf: &Map<String, Value>, id: &str, def: bool) -> bool {
    match conf.get(id) {
        None | Some(Value::Null) => def,
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").is_none_or(truthy),
        Some(_) => def,
    }
}

/// packModTree: só os mods do modpack, com o estado que o lançamento vai usar.
pub fn tree(mdls: &[Module], conf: &Map<String, Value>, ids: &[String], parent_active: bool) -> Vec<PackMod> {
    let empty = Map::new();
    mdls.iter()
        .filter(|m| is_pack_mod(m))
        .map(|m| {
            let id = m.versionless_id.clone();
            let enabled = m.required.value || value_of(conf, &id, m.required.def);
            let mut path = ids.to_vec();
            path.push(id.clone());
            let child_conf = conf.get(&id).and_then(|c| c.get("mods")).and_then(Value::as_object).unwrap_or(&empty);
            PackMod {
                children: tree(&m.sub_modules, child_conf, &path, parent_active && enabled),
                name: m.name.clone().unwrap_or_else(|| id.clone()),
                version: m.version.clone().unwrap_or_default(),
                required: m.required.value,
                enabled,
                available: parent_active,
                path,
                id,
            }
        })
        .collect()
}

pub fn count(tree: &[PackMod]) -> usize {
    tree.iter().map(|m| 1 + count(&m.children)).sum()
}

/// setPackModValue: muda um mod dentro de `mods`, criando os níveis que faltam.
pub fn set_value(mods: &mut Map<String, Value>, ids: &[String], enabled: bool) {
    let Some((last, parents)) = ids.split_last() else { return };
    let mut level = mods;
    for id in parents {
        let entry = level.entry(id.clone()).or_insert(Value::Null);
        if !entry.is_object() {
            let value = if entry.is_null() { Value::Bool(true) } else { entry.take() };
            *entry = json!({ "value": value, "mods": {} });
        }
        let obj = entry.as_object_mut().expect("nível é objeto");
        if !obj.get("mods").is_some_and(Value::is_object) {
            obj.insert("mods".into(), json!({}));
        }
        level = obj.get_mut("mods").and_then(Value::as_object_mut).expect("mods é objeto");
    }
    match level.get_mut(last) {
        Some(Value::Object(o)) => {
            o.insert("value".into(), Value::Bool(enabled));
        }
        _ => {
            level.insert(last.clone(), Value::Bool(enabled));
        }
    }
}
```

E em `crates/launcher-core/src/distro/mod.rs`, abaixo de `pub mod java;`:

```rust
pub mod packmods;
```

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core distro::packmods`
Expected: 7 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/distro
git commit -m "feat(core): mods opcionais do modpack" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Java, memória, janela e mods por perfil na config

Porta de `configmanager.js` e `core/gamesettings.js` (brief §9 e §10): `ensureJavaConfig`, `resolveSelectedRAM`, `ramString`, `parseRam`, `apply` por chave, `isManagedJava`, as `modConfigurations` e o `gameSettings` com os limites reais. Tira o `shortcut:` de `settings.rs`.

**Files:**
- Modify: `crates/launcher-core/src/config/mod.rs`
- Create: `crates/launcher-core/src/config/java.rs`
- Modify: `crates/launcher-core/src/config/settings.rs`
- Modify: `src-tauri/src/commands.rs` (só a assinatura nova de `game_settings`)

- [ ] **Step 1: Ajudantes na config**

Em `crates/launcher-core/src/config/mod.rs`:

1. Abaixo de `pub mod legacy;`, adicionar `pub mod java;` (a Task 5 adiciona `pub mod profiles;`).
2. Dentro de `impl Config`, depois de `pub fn path`:

```rust
    pub fn selected_server(&self) -> Option<&str> {
        self.value["selectedServer"].as_str()
    }

    pub fn set_selected_server(&mut self, id: &str) {
        self.value["selectedServer"] = id.into();
    }
```

3. Antes de `#[cfg(test)] mod tests`, o construtor que os testes dos outros módulos usam:

```rust
/// Config em memória com os padrões, para testes.
#[cfg(test)]
pub(crate) fn test_config(mut value: Value) -> Config {
    validate_key_set(&default_config(Path::new("/dados/.OblyviumLauncher")), &mut value);
    Config { path: "config.json".into(), value }
}
```

Em `crates/launcher-core/src/config/settings.rs`, trocar `fn global_max_ram(&self)` por `pub(crate) fn global_max_ram(&self)`.

- [ ] **Step 2: Escrever os testes**

`crates/launcher-core/src/config/java.rs`, só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use crate::config::ram::GB;
    use serde_json::json;

    #[test]
    fn ram_string_and_parse_ram() {
        assert_eq!(ram_string(4.0), "4G");
        assert_eq!(ram_string(4.5), "4608M");
        assert_eq!(parse_ram("6G"), Some(6.0));
        assert_eq!(parse_ram("4g"), Some(4.0));
        assert_eq!(parse_ram("4608M"), Some(4.5));
        for bad in ["lixo", "", ".5G", "5.G", "5", "G", "1.2.3G"] {
            assert_eq!(parse_ram(bad), None, "{bad}");
        }
    }

    #[test]
    fn new_java_config_uses_the_recommended_ram_or_the_system_rule() {
        let mut c = test_config(json!({}));
        c.ensure_java_config("rp", Some(&json!({ "recommended": 4096 })), 16 * GB);
        assert_eq!(c.value()["javaConfig"]["rp"], json!({ "minRAM": "4096M", "maxRAM": "4096M", "executable": null }));
        c.ensure_java_config("rp", Some(&json!({ "recommended": 8192 })), 16 * GB);
        assert_eq!(c.value()["javaConfig"]["rp"]["maxRAM"], "4096M", "uma chave que já existe não muda");
        for (key, total, want) in [("a", 16 * GB, "4G"), ("b", 6 * GB, "3G"), ("c", 4 * GB, "2G")] {
            c.ensure_java_config(key, None, total);
            assert_eq!(c.value()["javaConfig"][key]["maxRAM"], want);
        }
    }

    #[test]
    fn global_memory_is_raised_to_the_server_minimum_and_window_is_copied() {
        let mut c = test_config(json!({ "settings": { "game": { "maxRAM": 4, "resWidth": 1600, "resHeight": 900, "fullscreen": true } } }));
        c.apply_game_settings("a", Some(&json!({ "minimum": 2048, "recommended": 4096 })), 16 * GB);
        c.apply_game_settings("b", Some(&json!({ "minimum": 6144, "recommended": 8192 })), 16 * GB);
        let v = c.value();
        assert_eq!((v["javaConfig"]["a"]["minRAM"].as_str(), v["javaConfig"]["a"]["maxRAM"].as_str()), (Some("4G"), Some("4G")));
        assert_eq!(v["javaConfig"]["b"]["maxRAM"], "6G");
        assert_eq!(v["gameConfig"]["b"], json!({ "resWidth": 1600, "resHeight": 900, "fullscreen": true }));
    }

    #[test]
    fn without_global_memory_the_profile_keeps_its_own() {
        let mut c = test_config(json!({
            "settings": { "game": { "resWidth": 1600 } },
            "javaConfig": { "a": { "minRAM": "3G", "maxRAM": "3G", "executable": null } }
        }));
        c.apply_game_settings("a", None, 16 * GB);
        assert_eq!(c.value()["javaConfig"]["a"]["maxRAM"], "3G");
        assert_eq!(c.value()["gameConfig"]["a"]["resWidth"], 1600);
    }

    #[test]
    fn only_java_inside_the_runtime_folder_is_shown() {
        let c = test_config(json!({ "javaConfig": {
            "rp": { "executable": "/dados/.OblyviumLauncher/runtime/java-21/bin/java" },
            "outro": { "executable": "/dados/.OblyviumLauncher/runtime-velho/bin/java" }
        }}));
        assert_eq!(c.profile_settings("rp", ">=21.x").java_path.as_deref(), Some("/dados/.OblyviumLauncher/runtime/java-21/bin/java"));
        assert_eq!(c.profile_settings("outro", ">=21.x").java_path, None);
        assert_eq!(c.profile_settings("sem-chave", ">=17.x").java_supported, ">=17.x");
        if cfg!(windows) {
            assert!(c.is_managed_java("/DADOS/.OBLYVIUMLAUNCHER/RUNTIME/X/BIN/JAVA"));
        }
    }

    #[test]
    fn pack_mod_choice_is_saved_per_key_and_forgotten_with_the_profile() {
        let mut c = test_config(json!({ "javaConfig": { "rp@a1b2c3d4": {} }, "gameConfig": { "rp@a1b2c3d4": {} } }));
        c.set_pack_mod_enabled("rp", &["a:opt".into(), "a:child".into()], false);
        c.set_pack_mod_enabled("rp@a1b2c3d4", &["a:opt".into()], false);
        assert_eq!(
            c.value()["modConfigurations"],
            json!([
                { "id": "rp", "mods": { "a:opt": { "value": true, "mods": { "a:child": false } } } },
                { "id": "rp@a1b2c3d4", "mods": { "a:opt": false } }
            ])
        );
        assert!(c.mod_configuration("rp").is_some());
        c.remove_profile_config("rp@a1b2c3d4");
        assert_eq!(c.value()["modConfigurations"].as_array().unwrap().len(), 1);
        assert!(c.value()["javaConfig"].get("rp@a1b2c3d4").is_none());
        assert!(c.value()["gameConfig"].get("rp@a1b2c3d4").is_none());
    }
}
```

No bloco de testes de `crates/launcher-core/src/config/settings.rs`, trocar as quatro chamadas `game_settings(16 * ram::GB)` por `game_settings(&[], 16 * ram::GB)` e adicionar:

```rust
    #[test]
    fn without_global_memory_the_selected_server_memory_is_shown() {
        let c = config(json!({ "selectedServer": "rp", "javaConfig": { "rp": { "maxRAM": "6G" } } }));
        let g = c.game_settings(&[Some(json!({ "minimum": 2048, "recommended": 4096 }))], 16 * ram::GB);
        assert_eq!(g.max_ram_gb, 6.0);
        assert_eq!(g.ram_recommended_gb, 4.0);
    }
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p launcher-core config::`
Expected: erro de compilação (`ram_string`, `game_settings` com 2 argumentos e o resto não existem).

- [ ] **Step 4: Implementar `java.rs`**

Acima dos testes, em `crates/launcher-core/src/config/java.rs`:

```rust
//! Java, memória, janela e mods de cada perfil (configmanager.js e core/gamesettings.js).
//! A chave de um perfil é o id do servidor, ou `servidor@perfil` fora do perfil padrão.

use super::{ram, Config};
use crate::distro::packmods;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::Path;

/// Mesmo formato de `ProfileSettings` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSettings {
    pub java_path: Option<String>,
    pub java_supported: String,
}

/// `4` vira "4G" e `4.5` vira "4608M" (gamesettings.js: ramString).
pub fn ram_string(gb: f64) -> String {
    if gb.fract() == 0.0 {
        format!("{gb}G")
    } else {
        format!("{}M", (gb * 1024.0).round())
    }
}

/// "6G" vira 6 e "4608M" vira 4.5, arredondado a meio GB (gamesettings.js: parseRam).
pub fn parse_ram(v: &str) -> Option<f64> {
    let unit = v.chars().last()?;
    let num = &v[..v.len() - unit.len_utf8()];
    let well_formed = !num.starts_with('.')
        && !num.ends_with('.')
        && num.matches('.').count() <= 1
        && num.chars().all(|c| c.is_ascii_digit() || c == '.');
    if num.is_empty() || !well_formed {
        return None;
    }
    let n: f64 = num.parse().ok()?;
    match unit {
        'G' | 'g' => Some(n),
        'M' | 'm' => Some((n / 512.0).round() / 2.0),
        _ => None,
    }
}

/// Memória de um perfil novo (configmanager.js: resolveSelectedRAM).
pub fn resolve_selected_ram(server_ram: Option<&Value>, total: u64) -> String {
    match server_ram.map(|r| &r["recommended"]) {
        Some(Value::Number(mb)) => format!("{}M", mb.as_f64().unwrap_or_default()),
        Some(Value::String(mb)) => format!("{mb}M"),
        _ if total >= 8 * ram::GB => "4G".into(),
        _ if total >= 6 * ram::GB => "3G".into(),
        _ => "2G".into(),
    }
}

/// `path.resolve` da 5.x; no Windows sem diferença de maiúsculas.
fn norm(p: &Path) -> String {
    let s = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

impl Config {
    /// Cria `javaConfig[key]` se ainda não existe (configmanager.js: ensureJavaConfig).
    pub fn ensure_java_config(&mut self, key: &str, server_ram: Option<&Value>, total: u64) {
        let java = &mut self.value["javaConfig"];
        if !java.is_object() {
            *java = json!({});
        }
        if java.get(key).is_none() {
            let r = resolve_selected_ram(server_ram, total);
            java[key] = json!({ "minRAM": r, "maxRAM": r, "executable": null });
        }
    }

    /// Leva a memória global (no mínimo a do servidor) e a janela global para uma chave (gamesettings.js: apply).
    pub fn apply_game_settings(&mut self, key: &str, server_ram: Option<&Value>, total: u64) {
        self.ensure_java_config(key, server_ram, total);
        if let Some(gb) = self.global_max_ram() {
            let v = ram_string(gb.max(ram::absolute_min_ram(server_ram, total)));
            if let Some(java) = self.value["javaConfig"][key].as_object_mut() {
                java.insert("minRAM".into(), v.clone().into());
                java.insert("maxRAM".into(), v.into());
            }
        }
        let game = self.value["settings"]["game"].clone();
        if !self.value["gameConfig"].is_object() {
            self.value["gameConfig"] = json!({});
        }
        let entry = &mut self.value["gameConfig"][key];
        if !entry.is_object() {
            *entry = json!({});
        }
        for k in ["resWidth", "resHeight", "fullscreen"] {
            entry[k] = game[k].clone();
        }
    }

    /// Java baixado pelo launcher, dentro de `<dados>/runtime` (configmanager.js: isManagedJava). Só lê.
    pub fn is_managed_java(&self, exec: &str) -> bool {
        let runtime = Path::new(&self.launcher_settings().data_directory).join("runtime");
        norm(Path::new(exec)).starts_with(&format!("{}{}", norm(&runtime), std::path::MAIN_SEPARATOR))
    }

    pub fn profile_settings(&self, key: &str, java_supported: &str) -> ProfileSettings {
        let exec = self.value["javaConfig"][key]["executable"].as_str();
        ProfileSettings {
            java_path: exec.filter(|e| self.is_managed_java(e)).map(str::to_string),
            java_supported: java_supported.to_string(),
        }
    }

    /// `mods` da configuração de uma chave (configmanager.js: getModConfiguration).
    pub fn mod_configuration(&self, key: &str) -> Option<&Map<String, Value>> {
        self.value["modConfigurations"].as_array()?.iter().find(|c| c["id"] == key)?.get("mods")?.as_object()
    }

    /// Troca a lista inteira: chaves que não estão em `list` somem (distrosync.js: syncModConfigurations).
    pub fn set_mod_configurations(&mut self, list: Vec<Value>) {
        self.value["modConfigurations"] = Value::Array(list);
    }

    pub fn set_pack_mod_enabled(&mut self, key: &str, path: &[String], enabled: bool) {
        let list = &mut self.value["modConfigurations"];
        if !list.is_array() {
            *list = json!([]);
        }
        let arr = list.as_array_mut().expect("lista");
        let i = match arr.iter().position(|c| c["id"] == key) {
            Some(i) => i,
            None => {
                arr.push(json!({ "id": key, "mods": {} }));
                arr.len() - 1
            }
        };
        let mods = &mut arr[i]["mods"];
        if !mods.is_object() {
            *mods = json!({});
        }
        packmods::set_value(mods.as_object_mut().expect("mods"), path, enabled);
    }

    /// Esquece o Java, a janela e os mods de uma chave (configmanager.js: removeProfileConfig).
    pub fn remove_profile_config(&mut self, key: &str) {
        for section in ["javaConfig", "gameConfig"] {
            if let Some(o) = self.value[section].as_object_mut() {
                o.remove(key);
            }
        }
        if let Some(a) = self.value["modConfigurations"].as_array_mut() {
            a.retain(|c| c["id"] != key);
        }
    }
}
```

- [ ] **Step 5: `game_settings` com os limites reais**

Em `crates/launcher-core/src/config/settings.rs`, trocar o comentário `// shortcut: ...` e a função `game_settings` inteira por:

```rust
    /// `rams`: o `javaOptions.ram` de cada servidor da lista (vazio antes de a distribuição carregar).
    pub fn game_settings(&self, rams: &[Option<Value>], total_mem: u64) -> GameSettings {
        let b = ram::bounds(rams, total_mem);
        // Sem memória global, a do servidor selecionado (gameSettings do electron.ts).
        let fallback = self
            .selected_server()
            .and_then(|s| self.value["javaConfig"][s]["maxRAM"].as_str())
            .and_then(super::java::parse_ram)
            .unwrap_or(b.recommended);
        GameSettings {
            max_ram_gb: self.global_max_ram().unwrap_or(fallback).clamp(b.min, b.max),
            ram_min_gb: b.min,
            ram_max_gb: b.max,
            ram_recommended_gb: b.recommended,
            system_ram_gb: b.system,
            width: self.read("game", "resWidth").as_u64().unwrap_or(1280),
            height: self.read("game", "resHeight").as_u64().unwrap_or(720),
            fullscreen: self.read("game", "fullscreen").as_bool().unwrap_or(false),
        }
    }
```

Em `src-tauri/src/commands.rs`, as duas chamadas `c.game_settings(ram::total_memory())` passam a ser `c.game_settings(&[], ram::total_memory())` (a Task 8 troca o `&[]` pela memória dos servidores).

- [ ] **Step 6: Rodar e ver passar**

Run: `cargo test --workspace`
Expected: todos passam (os 34 da Fase 1, mais os 18 das Tasks 1 a 3 e os 7 desta).

- [ ] **Step 7: Commit**

```bash
git add crates/launcher-core/src/config src-tauri/src/commands.rs
git commit -m "feat(core): Java, memória, janela e mods por perfil" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Perfis

Porta `profiles.js` e a parte de `profilemanager.js` que mexe só na config (brief §5 e §6). A exclusão tira o perfil e as chaves dele da config; a pasta fica para a Fase 3.

**Files:**
- Modify: `crates/launcher-core/src/config/mod.rs` (adicionar `pub mod profiles;` abaixo de `pub mod legacy;`)
- Create: `crates/launcher-core/src/config/profiles.rs`

- [ ] **Step 1: Escrever os testes**

`crates/launcher-core/src/config/profiles.rs`, só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use serde_json::json;

    const NOW: &str = "2026-10-14T19:00:00.000Z";

    fn ids(store: &Value, server: &str) -> Vec<String> {
        store[server]["list"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect()
    }

    fn with_profile() -> Config {
        test_config(json!({
            "profiles": { "rp": { "selected": "padrao", "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
                { "id": "a1b2c3d4", "name": "Leve", "icon": "livro", "created": NOW }
            ]}},
            "javaConfig": { "rp@a1b2c3d4": { "maxRAM": "8G" } },
            "gameConfig": { "rp@a1b2c3d4": { "fullscreen": true } },
            "modConfigurations": [{ "id": "rp@a1b2c3d4", "mods": {} }, { "id": "rp", "mods": {} }]
        }))
    }

    #[test]
    fn empty_store_gets_the_default_profile() {
        let mut s = json!({});
        ensure_server(&mut s, "rp", NOW);
        assert_eq!(
            s["rp"],
            json!({ "selected": "padrao", "list": [{ "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW }] })
        );
    }

    #[test]
    fn broken_entries_are_rebuilt() {
        for entry in [json!({}), json!({ "list": null }), json!("corrompido"), json!([]), json!({ "selected": "sumiu", "list": [] })] {
            let mut s = json!({ "rp": entry.clone() });
            ensure_server(&mut s, "rp", NOW);
            assert_eq!(ids(&s, "rp"), ["padrao"], "{entry}");
            assert_eq!(s["rp"]["selected"], "padrao");
        }
    }

    #[test]
    fn invalid_ids_are_dropped() {
        let mut s = json!({ "rp": { "selected": "..", "list": [
            null, "x", { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
            { "id": "" }, { "id": ".." }, { "id": "../.." }, { "id": "ABC" }, { "id": "a1b2c3d4" }
        ]}});
        ensure_server(&mut s, "rp", NOW);
        assert_eq!(ids(&s, "rp"), ["padrao", "a1b2c3d4"]);
        assert_eq!(s["rp"]["selected"], "padrao");
    }

    #[test]
    fn ensure_is_idempotent_and_keeps_created() {
        let mut s = json!({});
        ensure_server(&mut s, "rp", NOW);
        ensure_server(&mut s, "rp", "2027-01-01T00:00:00.000Z");
        assert_eq!(ids(&s, "rp").len(), 1);
        assert_eq!(s["rp"]["list"][0]["created"], NOW);
    }

    #[test]
    fn config_key_uses_the_server_id_for_the_default_profile() {
        assert_eq!(config_key("oblyvium", "padrao"), "oblyvium");
        assert_eq!(config_key("oblyvium", "a1b2c3d4"), "oblyvium@a1b2c3d4");
    }

    #[test]
    fn validate_name_trims_and_counts_utf16() {
        assert_eq!(validate_name("  Leve  ").as_deref(), Some("Leve"));
        assert_eq!(validate_name("   "), None);
        assert_eq!(validate_name(&"x".repeat(33)), None);
        assert!(validate_name(&"x".repeat(32)).is_some());
        assert!(validate_name(&"😀".repeat(16)).is_some());
        assert_eq!(validate_name(&"😀".repeat(17)), None);
    }

    #[test]
    fn profiles_view_marks_the_default_and_lists_config_keys() {
        let c = with_profile();
        let p = c.profiles("rp");
        assert_eq!(p.selected, "padrao");
        assert!(p.list[0].is_default && !p.list[1].is_default);
        assert_eq!(p.list[1].created.as_deref(), Some(NOW));
        assert_eq!(c.config_keys("rp"), ["rp", "rp@a1b2c3d4"]);
        assert_eq!(c.config_keys("sem-entrada"), ["sem-entrada"]);
    }

    #[test]
    fn select_and_update_profile() {
        let mut c = with_profile();
        c.select_profile("rp", "a1b2c3d4", NOW).unwrap();
        assert_eq!(c.profiles("rp").selected, "a1b2c3d4");
        c.update_profile("rp", "a1b2c3d4", Some("Completo"), Some("coroa"), NOW).unwrap();
        assert_eq!((c.profiles("rp").list[1].name.as_str(), c.profiles("rp").list[1].icon.as_str()), ("Completo", "coroa"));
        assert!(c.select_profile("rp", "nao-existe", NOW).unwrap_err().contains("Unknown profile"));
    }

    #[test]
    fn update_refuses_blank_name_and_ignores_unknown_icon() {
        let mut c = with_profile();
        assert!(c.update_profile("rp", "a1b2c3d4", Some("   "), None, NOW).unwrap_err().contains("Invalid profile name"));
        c.update_profile("rp", "a1b2c3d4", None, Some("nao-existe"), NOW).unwrap();
        assert_eq!(c.profiles("rp").list[1].icon, "livro");
    }

    #[test]
    fn remove_resets_selection_and_forgets_the_profile_config() {
        let mut c = with_profile();
        c.select_profile("rp", "a1b2c3d4", NOW).unwrap();
        c.remove_profile("rp", "a1b2c3d4", NOW).unwrap();
        let v = c.value();
        assert_eq!(c.profiles("rp").selected, "padrao");
        assert_eq!(c.profiles("rp").list.len(), 1);
        assert!(v["javaConfig"].get("rp@a1b2c3d4").is_none());
        assert_eq!(v["modConfigurations"], json!([{ "id": "rp", "mods": {} }]));
        assert!(c.clone().remove_profile("rp", "padrao", NOW).unwrap_err().contains("cannot be removed"));
        assert!(c.clone().remove_profile("rp", "nao-existe", NOW).unwrap_err().contains("Unknown profile"));
    }

    #[test]
    fn iso_utc_matches_js_to_iso_string() {
        assert_eq!(iso_utc(1_792_004_400_000), NOW);
        assert_eq!(iso_utc(1_709_251_199_999), "2024-02-29T23:59:59.999Z");
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00.000Z");
    }
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test -p launcher-core config::profiles`
Expected: erro de compilação.

- [ ] **Step 3: Implementar**

Acima dos testes, em `crates/launcher-core/src/config/profiles.rs`:

```rust
//! Perfis de cada servidor em `config.profiles` (profiles.js e a parte de profilemanager.js que só mexe na
//! config). Formato: `{ "<servidor>": { "selected": id, "list": [{ id, name, icon, created }] } }`.

use super::Config;
use serde::Serialize;
use serde_json::{json, Value};

pub const DEFAULT_ID: &str = "padrao";
pub const DEFAULT_NAME: &str = "Padrão";
pub const ICONS: [&str; 8] = ["espada", "escudo", "machado", "arco", "picareta", "livro", "pocao", "coroa"];

/// Mesmo formato de `ProfileInfo` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub created: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ServerProfiles {
    pub selected: String,
    pub list: Vec<ProfileInfo>,
}

pub fn config_key(server: &str, profile: &str) -> String {
    if profile == DEFAULT_ID {
        server.to_string()
    } else {
        format!("{server}@{profile}")
    }
}

/// `padrao` ou 8 dígitos hexadecimais minúsculos: o id vira nome de pasta.
fn valid_id(id: &str) -> bool {
    id == DEFAULT_ID || (id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// Nome sem espaços nas pontas, de 1 a 32 unidades UTF-16, como o `length` do JS.
pub fn validate_name(name: &str) -> Option<String> {
    let n = name.trim();
    (1..=32).contains(&n.encode_utf16().count()).then(|| n.to_string())
}

/// Conserta a entrada do servidor (profiles.js: ensureServer). `now` em ISO, para um perfil padrão novo.
pub fn ensure_server(store: &mut Value, server: &str, now: &str) {
    if !store.is_object() {
        *store = json!({});
    }
    let entry = store.as_object_mut().expect("objeto").entry(server.to_string()).or_insert(Value::Null);
    if !entry.is_object() {
        *entry = json!({ "selected": DEFAULT_ID, "list": [] });
    }
    let mut list: Vec<Value> = entry["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["id"].as_str().is_some_and(valid_id))
        .cloned()
        .collect();
    if !list.iter().any(|p| p["id"] == DEFAULT_ID) {
        list.insert(0, json!({ "id": DEFAULT_ID, "name": DEFAULT_NAME, "icon": ICONS[0], "created": now }));
    }
    let selected_ok = entry["selected"].as_str().is_some_and(|s| list.iter().any(|p| p["id"] == s));
    entry["list"] = Value::Array(list);
    if !selected_ok {
        entry["selected"] = DEFAULT_ID.into();
    }
}

fn unknown(server: &str, profile: &str) -> String {
    format!("Unknown profile {profile} for {server}")
}

/// Data em ISO e UTC, como o `toISOString` do JS.
pub fn iso_utc(ms: u64) -> String {
    let (secs, milli) = (ms / 1000, ms % 1000);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // civil_from_days (H. Hinnant).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn now_iso() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    iso_utc(ms)
}

impl Config {
    pub fn ensure_profiles(&mut self, server: &str, now: &str) {
        ensure_server(&mut self.value["profiles"], server, now);
    }

    /// Perfis de um servidor, sem mudar a config (uma entrada que falta aparece só com o padrão).
    pub fn profiles(&self, server: &str) -> ServerProfiles {
        let mut store = json!({});
        store[server] = self.value["profiles"][server].clone();
        ensure_server(&mut store, server, "");
        let entry = &store[server];
        ServerProfiles {
            selected: entry["selected"].as_str().unwrap_or(DEFAULT_ID).to_string(),
            list: entry["list"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    let id = p["id"].as_str().unwrap_or_default().to_string();
                    ProfileInfo {
                        name: p["name"].as_str().unwrap_or_default().to_string(),
                        icon: p["icon"].as_str().unwrap_or(ICONS[0]).to_string(),
                        created: p["created"].as_str().filter(|c| !c.is_empty()).map(str::to_string),
                        is_default: id == DEFAULT_ID,
                        id,
                    }
                })
                .collect(),
        }
    }

    /// Chaves de configuração do servidor, na ordem da lista; o padrão primeiro (profilemanager.js: configKeys).
    pub fn config_keys(&self, server: &str) -> Vec<String> {
        self.profiles(server).list.iter().map(|p| config_key(server, &p.id)).collect()
    }

    fn profile_mut(&mut self, server: &str, profile: &str) -> Option<&mut Value> {
        self.value["profiles"][server]["list"].as_array_mut()?.iter_mut().find(|p| p["id"] == profile)
    }

    pub fn select_profile(&mut self, server: &str, profile: &str, now: &str) -> Result<(), String> {
        self.ensure_profiles(server, now);
        self.profile_mut(server, profile).ok_or_else(|| unknown(server, profile))?;
        self.value["profiles"][server]["selected"] = profile.into();
        Ok(())
    }

    /// Ícone desconhecido é ignorado, como na 5.x.
    pub fn update_profile(&mut self, server: &str, profile: &str, name: Option<&str>, icon: Option<&str>, now: &str) -> Result<(), String> {
        self.ensure_profiles(server, now);
        let p = self.profile_mut(server, profile).ok_or_else(|| unknown(server, profile))?;
        if let Some(name) = name {
            p["name"] = validate_name(name).ok_or("Invalid profile name")?.into();
        }
        if let Some(icon) = icon.filter(|i| ICONS.contains(i)) {
            p["icon"] = icon.into();
        }
        Ok(())
    }

    // shortcut: só tira o perfil da config; mandar a pasta `.perfis/<id>` para a lixeira (profilemanager.js:
    // remove) é escrita na pasta de dados e entra na Fase 3.
    pub fn remove_profile(&mut self, server: &str, profile: &str, now: &str) -> Result<(), String> {
        if profile == DEFAULT_ID {
            return Err("The default profile cannot be removed".into());
        }
        self.ensure_profiles(server, now);
        let entry = &mut self.value["profiles"][server];
        let list = entry["list"].as_array_mut().expect("lista");
        let i = list.iter().position(|p| p["id"] == profile).ok_or_else(|| unknown(server, profile))?;
        list.remove(i);
        if entry["selected"] == profile {
            entry["selected"] = DEFAULT_ID.into();
        }
        self.remove_profile_config(&config_key(server, profile));
        Ok(())
    }
}
```

E em `crates/launcher-core/src/config/mod.rs`, abaixo de `pub mod legacy;`: `pub mod profiles;`.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test -p launcher-core config::profiles`
Expected: 11 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/launcher-core/src/config
git commit -m "feat(core): perfis de cada servidor" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Sincronia com a distribuição e a visão da interface

`sync` faz na config o que a 5.x faz depois de carregar a distribuição: `preloader.js` (servidor padrão), `distrosync.syncDistribution` sem a migração de pastas, e `gamesettings.apply`. `view` monta o que a interface lê (electron.ts: `mapServer`, `profiles`, `packMods`, `profileSettings`, `gameSettings`; brief §11).

**Files:**
- Modify: `crates/launcher-core/src/distro/mod.rs` (adicionar `pub mod sync;` e `pub mod view;`)
- Create: `crates/launcher-core/src/distro/sync.rs`
- Create: `crates/launcher-core/src/distro/view.rs`

- [ ] **Step 1: Testes da sincronia**

`crates/launcher-core/src/distro/sync.rs`, só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ram::GB;
    use crate::config::test_config;
    use serde_json::json;

    const NOW: &str = "2026-10-14T19:00:00.000Z";

    pub(crate) fn distro() -> Distribution {
        Distribution::parse(json!({ "servers": [
            { "id": "rp", "mainServer": true, "minecraftVersion": "1.20.1",
              "javaOptions": { "ram": { "minimum": 6144, "recommended": 8192 } },
              "modules": [
                { "id": "a:opt:1.0", "type": "ForgeMod", "required": { "value": false, "def": true } },
                { "id": "a:core:1.0", "type": "ForgeMod" }
              ] },
            { "id": "leve", "minecraftVersion": "1.20.1", "modules": [] },
            { "id": "SELECT" }
        ]}))
        .unwrap()
    }

    #[test]
    fn sync_builds_profiles_mod_configs_java_and_window_for_every_key() {
        let mut c = test_config(json!({
            "selectedServer": "sumiu",
            "settings": { "game": { "maxRAM": 4, "resWidth": 1600 } },
            "profiles": { "rp": { "selected": "padrao", "list": [
                { "id": "padrao", "name": "Padrão", "icon": "espada", "created": NOW },
                { "id": "a1b2c3d4", "name": "Leve", "icon": "livro", "created": NOW }
            ]}},
            "modConfigurations": [{ "id": "rp", "mods": { "a:opt": false } }, { "id": "antigo", "mods": {} }]
        }));
        sync(&mut c, &distro(), 16 * GB, NOW);
        let v = c.value();
        assert_eq!(v["selectedServer"], "rp");
        assert_eq!(v["profiles"]["leve"]["list"][0]["id"], "padrao");
        assert_eq!(
            v["modConfigurations"],
            json!([
                { "id": "rp", "mods": { "a:opt": false } },
                { "id": "rp@a1b2c3d4", "mods": { "a:opt": true } },
                { "id": "leve", "mods": {} },
                { "id": "SELECT", "mods": {} }
            ])
        );
        assert_eq!(v["javaConfig"]["rp@a1b2c3d4"]["maxRAM"], "6G", "4 GB globais sobem para o mínimo do servidor");
        assert_eq!(v["javaConfig"]["leve"]["maxRAM"], "4G");
        assert_eq!(v["gameConfig"]["leve"], json!({ "resWidth": 1600, "resHeight": 720, "fullscreen": false }));
    }

    #[test]
    fn sync_keeps_a_selected_server_that_still_exists() {
        let mut c = test_config(json!({ "selectedServer": "leve" }));
        sync(&mut c, &distro(), 16 * GB, NOW);
        assert_eq!(c.selected_server(), Some("leve"));
    }

    #[test]
    fn rams_come_only_from_listed_servers() {
        assert_eq!(rams(&distro()), [Some(json!({ "minimum": 6144, "recommended": 8192 })), None]);
    }
}
```

- [ ] **Step 2: Implementar a sincronia**

Acima dos testes, em `crates/launcher-core/src/distro/sync.rs`:

```rust
//! O que a 5.x faz na config depois de carregar a distribuição: servidor padrão (preloader.js),
//! distrosync.syncDistribution e gamesettings.apply. A migração de pastas de servidor com versão no id
//! (servermigration.js) renomeia pastas na pasta de dados e entra na Fase 3.

use super::{packmods, Distribution};
use crate::config::Config;
use serde_json::{json, Value};

/// Memória e janela globais em todas as chaves de todos os servidores (gamesettings.js: apply).
pub fn apply_game_settings(config: &mut Config, distro: &Distribution, total: u64) {
    for s in &distro.servers {
        for key in config.config_keys(s.id()) {
            config.apply_game_settings(&key, s.ram(), total);
        }
    }
}

/// `now`: data ISO para os perfis padrão criados agora. Quem chama grava a config.
pub fn sync(config: &mut Config, distro: &Distribution, total: u64, now: &str) {
    for s in &distro.servers {
        config.ensure_profiles(s.id(), now);
    }
    let mut synced = Vec::new();
    for s in &distro.servers {
        for key in config.config_keys(s.id()) {
            let mods = packmods::resolve(&s.modules, config.mod_configuration(&key));
            synced.push(json!({ "id": key, "mods": mods }));
        }
    }
    config.set_mod_configurations(synced);
    apply_game_settings(config, distro, total);
    if !config.selected_server().is_some_and(|id| distro.server(id).is_some()) {
        if let Some(main) = distro.main_server() {
            config.set_selected_server(main.id());
        }
    }
}

/// `javaOptions.ram` dos servidores da lista, para os limites de memória (gamesettings.js: ramBounds).
pub fn rams(distro: &Distribution) -> Vec<Option<Value>> {
    distro.servers.iter().filter(|s| s.listed()).map(|s| s.ram().cloned()).collect()
}
```

Em `crates/launcher-core/src/distro/mod.rs`, abaixo de `pub mod packmods;`:

```rust
pub mod sync;
pub mod view;
```

E crie `crates/launcher-core/src/distro/view.rs` vazio por enquanto, com só a linha `//! O que a interface lê da distribuição.`, para o módulo compilar.

Run: `cargo test -p launcher-core distro::sync`
Expected: 3 passed.

- [ ] **Step 3: Testes da visão**

`crates/launcher-core/src/distro/view.rs` ganha os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ram::GB;
    use crate::config::test_config;
    use crate::distro::sync::{sync, tests::distro};
    use serde_json::json;

    fn keys(v: serde_json::Value) -> Vec<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn scene_matches_the_old_hash() {
        assert_eq!(scene_for("qualquer", true), "arcane");
        assert_eq!(scene_for("oblyviumvulkan-26.3", false), "dusk");
        assert_eq!(scene_for("oblyvium-opengl", false), "grove");
        assert_eq!(scene_for("servidor-ção", false), "dusk");
    }

    #[test]
    fn strip_tags_like_the_regex() {
        assert_eq!(strip_tags("<b>Olá</b> <i>mundo</i>"), "Olá mundo");
        assert_eq!(strip_tags("a <> b"), "a <> b");
        assert_eq!(strip_tags(" 1 < 2 "), "1 < 2");
    }

    #[test]
    fn map_server_reads_the_raw_server() {
        let d = Distribution::parse(json!({ "servers": [
            { "id": "principal" },
            { "id": "oblyviumvulkan-26.3", "description": "<p>RP</p>", "icon": "ftp://x/i.png",
              "background": "https://cdn/bg.png", "minecraftVersion": "26.3",
              "modules": [
                { "id": "net.fabricmc:fabric-loader:0.16", "type": "Fabric" },
                { "id": "a:opt:1.0", "type": "FabricMod", "required": { "value": false },
                  "subModules": [{ "id": "a:sub:1.0", "type": "FabricMod" }] }
              ] }
        ]}))
        .unwrap();
        let s = map_server(&d.servers[1]);
        assert_eq!(s.name, "oblyviumvulkan-26.3");
        assert_eq!(s.description, "RP");
        assert_eq!(s.loader, "Fabric");
        assert_eq!(s.icon, None);
        assert_eq!(s.background.as_deref(), Some("https://cdn/bg.png"));
        assert_eq!((s.main, s.scene, s.group), (false, "dusk", "Vulkan"));
        assert_eq!(s.pack_mod_count, 2);
        assert_eq!(s.address, None);
        assert_eq!(map_server(&d.servers[0]).loader, "Vanilla");
    }

    #[test]
    fn running_minecraft_description_is_hidden() {
        let d = Distribution::parse(json!({ "servers": [{ "id": "rp", "description": "Running Minecraft 1.20.1" }] })).unwrap();
        assert_eq!(map_server(&d.servers[0]).description, "");
    }

    #[test]
    fn view_lists_visible_servers_with_profiles_mods_and_java() {
        let mut c = test_config(json!({}));
        let d = distro();
        sync(&mut c, &d, 16 * GB, "2026-10-14T19:00:00.000Z");
        let v = view(&c, &d, 16 * GB);
        assert_eq!(v.servers.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["rp", "leve"]);
        assert_eq!(v.selected_server_id.as_deref(), Some("rp"));
        assert_eq!(v.profiles["rp"].list[0].id, "padrao");
        assert_eq!(v.pack_mods["rp"].len(), 2);
        assert_eq!(v.profile_settings["rp"].java_supported, ">=17.x");
        assert_eq!(v.game_settings.ram_min_gb, 6.0);
        assert!(!v.profiles.contains_key("SELECT"));
    }

    #[test]
    fn dto_keys_match_the_typescript_contract() {
        let mut c = test_config(json!({}));
        let d = distro();
        sync(&mut c, &d, 16 * GB, "2026-10-14T19:00:00.000Z");
        let v = serde_json::to_value(view(&c, &d, 16 * GB)).unwrap();
        assert_eq!(keys(v.clone()), ["servers", "selectedServerId", "profiles", "packMods", "profileSettings", "gameSettings"]);
        assert_eq!(
            keys(v["servers"][0].clone()),
            ["id", "name", "description", "mcVersion", "version", "loader", "icon", "background", "address", "main", "scene", "packModCount", "kind", "group"]
        );
        assert_eq!(keys(v["profiles"]["rp"]["list"][0].clone()), ["id", "name", "icon", "created", "isDefault"]);
        assert_eq!(keys(v["packMods"]["rp"][0].clone()), ["id", "path", "name", "version", "required", "enabled", "available", "children"]);
        assert_eq!(keys(v["profileSettings"]["rp"].clone()), ["javaPath", "javaSupported"]);
    }
}
```

Para o teste da visão usar o `distro()` da sincronia, no `sync.rs` o módulo de testes passa a ser `pub(crate) mod tests` (troque `mod tests` por `pub(crate) mod tests` na linha abaixo de `#[cfg(test)]`).

Run: `cargo test -p launcher-core distro::view`
Expected: erro de compilação (`scene_for`, `view` e o resto não existem).

- [ ] **Step 4: Implementar a visão**

Acima dos testes, em `crates/launcher-core/src/distro/view.rs` (no lugar da linha provisória):

```rust
//! O que a interface lê da distribuição (electron.ts: mapServer, profiles, packMods, profileSettings, gameSettings).

use super::packmods::{self, PackMod};
use super::{sync, Distribution, Server};
use crate::config::java::ProfileSettings;
use crate::config::profiles::{config_key, ServerProfiles};
use crate::config::settings::GameSettings;
use crate::config::Config;
use serde::Serialize;
use serde_json::Map;
use std::collections::BTreeMap;

/// Mesmo formato de `ServerInfo` em `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mc_version: String,
    pub version: String,
    pub loader: String,
    pub icon: Option<String>,
    pub background: Option<String>,
    pub address: Option<String>,
    pub main: bool,
    pub scene: &'static str,
    pub pack_mod_count: usize,
    pub kind: &'static str,
    pub group: &'static str,
}

/// Tudo que a interface lê da distribuição; os comandos que mudam servidor, perfil ou mod devolvem um novo.
/// As chaves de `pack_mods` e `profile_settings` são as chaves de configuração (`servidor` ou `servidor@perfil`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistroView {
    pub servers: Vec<ServerInfo>,
    pub selected_server_id: Option<String>,
    pub profiles: BTreeMap<String, ServerProfiles>,
    pub pack_mods: BTreeMap<String, Vec<PackMod>>,
    pub profile_settings: BTreeMap<String, ProfileSettings>,
    pub game_settings: GameSettings,
}

const SCENES: [&str; 6] = ["arcane", "ember", "tide", "grove", "dusk", "frost"];

/// Cena do card: a principal é `arcane`; as outras saem de um hash do id (electron.ts: sceneFor).
pub fn scene_for(id: &str, main: bool) -> &'static str {
    if main {
        return SCENES[0];
    }
    let h = id.encode_utf16().fold(7u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)));
    SCENES[1 + (h % 5) as usize]
}

/// Tira o que casa com `<[^>]+>` e as pontas em branco (electron.ts: stripTags).
pub fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].find('>') {
            Some(j) if j > 0 => rest = &rest[i + j + 2..],
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

pub fn map_server(s: &Server) -> ServerInfo {
    let raw = &s.raw;
    let text = |k: &str| raw[k].as_str().unwrap_or_default().to_string();
    let id = s.id().to_string();
    let description = text("description");
    // Primeiro módulo de loader, como o getServerTarget do modrinth.js.
    let loader = s
        .modules
        .iter()
        .find_map(|m| match m.kind.as_str() {
            "Forge" | "ForgeHosted" => Some("Forge"),
            "Fabric" => Some("Fabric"),
            _ => None,
        })
        .unwrap_or("Vanilla");
    let url = |k: &str, schemes: &[&str]| raw[k].as_str().filter(|u| schemes.iter().any(|p| u.starts_with(p))).map(str::to_string);
    ServerInfo {
        name: raw["name"].as_str().unwrap_or(&id).to_string(),
        // shortcut: procura "running minecraft" sem o limite de palavra (\b) do regex da 5.x; só muda algo
        // se a frase vier colada em outra palavra.
        description: if description.to_lowercase().contains("running minecraft") { String::new() } else { strip_tags(&description) },
        mc_version: text("minecraftVersion"),
        version: text("version"),
        loader: loader.to_string(),
        icon: url("icon", &["http:", "https:", "file:"]),
        background: url("background", &["http:", "https:"]),
        address: raw["address"].as_str().map(str::to_string),
        main: s.main,
        scene: scene_for(&id, s.main),
        pack_mod_count: packmods::count(&packmods::tree(&s.modules, &Map::new(), &[], true)),
        kind: "official",
        // Mesmo critério do launcher antigo: o id diz se o servidor é Vulkan.
        group: if id.to_lowercase().contains("vulkan") { "Vulkan" } else { "OpenGL" },
        id,
    }
}

pub fn view(config: &Config, distro: &Distribution, total: u64) -> DistroView {
    let empty = Map::new();
    let mut v = DistroView {
        servers: distro.servers.iter().filter(|s| s.listed()).map(map_server).collect(),
        selected_server_id: config.selected_server().map(str::to_string),
        profiles: BTreeMap::new(),
        pack_mods: BTreeMap::new(),
        profile_settings: BTreeMap::new(),
        game_settings: config.game_settings(&sync::rams(distro), total),
    };
    for s in distro.servers.iter().filter(|s| s.listed()) {
        let profiles = config.profiles(s.id());
        for p in &profiles.list {
            let key = config_key(s.id(), &p.id);
            let conf = config.mod_configuration(&key).unwrap_or(&empty);
            v.pack_mods.insert(key.clone(), packmods::tree(&s.modules, conf, &[], true));
            v.profile_settings.insert(key.clone(), config.profile_settings(&key, &s.java.supported));
        }
        v.profiles.insert(s.id().to_string(), profiles);
    }
    v
}
```

- [ ] **Step 5: Rodar e ver passar**

Run: `cargo test -p launcher-core distro::`
Expected: todos passam (11 + 7 + 3 de sync + 6 de view).

- [ ] **Step 6: Commit**

```bash
git add crates/launcher-core/src/distro
git commit -m "feat(core): sincronia da config com a distribuição e visão da interface" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Buscar a distribuição

Porta `distromanager.js` com o `DistributionAPI` do helios (brief §1): o servidor com 10 s de limite e sem nova tentativa; com sucesso, grava a cópia local; sem servidor, a cópia local. A cópia fica na pasta do launcher em Tauri.

**Files:**
- Modify: `crates/launcher-core/Cargo.toml`
- Modify: `crates/launcher-core/src/distro/mod.rs` (adicionar `pub mod fetch;`)
- Create: `crates/launcher-core/src/distro/fetch.rs`

- [ ] **Step 1: Dependências**

Run:

```bash
cargo add -p launcher-core reqwest@0.13
cargo add -p launcher-core --dev tokio@1 --features macros,rt
```

Expected: `reqwest = "0.13"` em `[dependencies]` e `tokio` em `[dev-dependencies]` de `crates/launcher-core/Cargo.toml`. O reqwest 0.13 já está no `Cargo.lock` (vem pelo Tauri); as features padrão trazem rustls com aws-lc-rs. Se a compilação falhar no `aws-lc-sys`, pare e reporte BLOCKED com a mensagem de erro: a troca de TLS é decisão do controlador.

- [ ] **Step 2: Escrever os testes**

`crates/launcher-core/src/distro/fetch.rs`, só com os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const GOOD: &str = r#"{"servers":[{"id":"rp"}]}"#;
    const CACHED: &str = r#"{"servers":[{"id":"cache"}]}"#;

    /// Servidor HTTP de uma resposta só, em 127.0.0.1.
    fn serve(status: u16, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/distribution.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                // Lê o pedido até a linha em branco que fecha os cabeçalhos.
                let mut reader = BufReader::new(&s);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    line.clear();
                }
                drop(reader);
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        url
    }

    /// Porta que ninguém escuta.
    fn dead_url() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/distribution.json", listener.local_addr().unwrap())
    }

    fn with_cache() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("distribution.json"), CACHED).unwrap();
        dir
    }

    #[tokio::test]
    async fn remote_distribution_is_used_and_cached() {
        let dir = tempfile::tempdir().unwrap();
        let d = load(&serve(200, GOOD), dir.path()).await.unwrap();
        assert_eq!(d.servers[0].id(), "rp");
        let saved: Value = serde_json::from_slice(&std::fs::read(dir.path().join("distribution.json")).unwrap()).unwrap();
        assert_eq!(saved, serde_json::from_str::<Value>(GOOD).unwrap());
    }

    #[tokio::test]
    async fn http_error_falls_back_to_the_cached_copy() {
        let dir = with_cache();
        assert_eq!(load(&serve(500, "erro"), dir.path()).await.unwrap().servers[0].id(), "cache");
    }

    #[tokio::test]
    async fn broken_json_falls_back_to_the_cached_copy() {
        let dir = with_cache();
        assert_eq!(load(&serve(200, "{ quebrado"), dir.path()).await.unwrap().servers[0].id(), "cache");
        assert_eq!(std::fs::read_to_string(dir.path().join("distribution.json")).unwrap(), CACHED, "a cópia boa fica");
    }

    #[tokio::test]
    async fn no_server_and_no_copy_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(&dead_url(), dir.path()).await.is_none());
    }
}
```

- [ ] **Step 3: Rodar e ver falhar**

Run: `cargo test -p launcher-core distro::fetch`
Expected: erro de compilação (`load` não existe).

- [ ] **Step 4: Implementar**

Acima dos testes, em `crates/launcher-core/src/distro/fetch.rs`:

```rust
//! Busca a distribuição (distromanager.js com o DistributionAPI do helios): o servidor primeiro e, se ele
//! falhar, a última cópia boa. A cópia fica na pasta do launcher em Tauri, nunca na pasta de dados.

use super::Distribution;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub const REMOTE_URL: &str = "https://launcher.oblyvium.com.br/distribution.json";
/// Mensagem do boot da 5.x quando não há distribuição nenhuma.
pub const LOAD_ERROR: &str = "Não foi possível carregar a lista de servidores. Verifique a conexão e abra o launcher de novo.";
const FILE: &str = "distribution.json";

async fn pull_remote(url: &str) -> Result<Value, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string())?;
    let res = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn pull_local(dir: &Path) -> Option<Distribution> {
    let bytes = std::fs::read(dir.join(FILE)).ok()?;
    Distribution::parse(serde_json::from_slice(&bytes).ok()?).ok()
}

/// `.tmp` e troca, para uma queda no meio não estragar a cópia boa.
fn write_local(dir: &Path, raw: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("distribution.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(raw)?)?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// A distribuição do servidor (gravando a cópia em `dir`) ou, sem ele, a cópia; `None` sem nenhuma das duas.
pub async fn load(url: &str, dir: &Path) -> Option<Distribution> {
    match pull_remote(url).await.and_then(Distribution::parse) {
        Ok(d) => {
            if let Err(e) = write_local(dir, &d.raw) {
                eprintln!("[distro] não gravou a cópia local: {e}");
            }
            Some(d)
        }
        Err(e) => {
            eprintln!("[distro] servidor falhou, usando a cópia local: {e}");
            pull_local(dir)
        }
    }
}
```

Em `crates/launcher-core/src/distro/mod.rs`, abaixo de `pub mod java;`: `pub mod fetch;`.

- [ ] **Step 5: Rodar e ver passar**

Run: `cargo test -p launcher-core distro::fetch`
Expected: 4 passed.

- [ ] **Step 6: Commit**

```bash
git add Cargo.lock crates/launcher-core
git commit -m "feat(core): busca da distribuição com cópia local" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: Comandos do Tauri

A distribuição fica no estado do app. `load_distribution` serve para o boot e para "atualizar lista": baixa, e sem servidor usa a cópia local e depois a que já está aberta. Cada comando que muda servidor, perfil ou mod grava a config e devolve a `DistroView`.

**Files:**
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/main.rs`

- [ ] **Step 1: Estado e comandos**

Em `src-tauri/src/commands.rs`:

1. Imports no topo ficam:

```rust
use launcher_core::config::settings::{GameSettings, LauncherSettings};
use launcher_core::config::{profiles, ram, Config};
use launcher_core::distro::view::{self, DistroView};
use launcher_core::distro::{fetch, sync, Distribution};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
```

2. `AppState` fica:

```rust
pub struct AppState {
    pub config: Mutex<Config>,
    pub first_launch: bool,
    /// Pasta do config.json; a cópia local da distribuição fica nela também.
    pub launcher_dir: PathBuf,
    /// Última distribuição carregada; `None` até o boot.
    pub distro: Mutex<Option<Arc<Distribution>>>,
}
```

3. Abaixo de `fn update(...)`, os ajudantes:

```rust
fn distro(state: &AppState) -> Option<Arc<Distribution>> {
    state.distro.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Muda a config com a distribuição aberta, grava e devolve o que a tela mostra.
fn change_view(
    state: &AppState,
    change: impl FnOnce(&mut Config, &Distribution) -> Result<(), String>,
) -> Result<DistroView, String> {
    let d = distro(state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?;
    let c = update(state, |c| change(c, d.as_ref()))?;
    Ok(view::view(&c, &d, ram::total_memory()))
}
```

4. Trocar o `set_game_setting` inteiro por:

```rust
#[tauri::command(async)]
pub fn set_game_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<GameSettings, String> {
    let d = distro(&state);
    let total = ram::total_memory();
    let c = update(&state, |c| {
        c.set_game_setting(&key, &value).map_err(|e| e.to_string())?;
        // Como na 5.x: memória e janela globais valem para todos os perfis.
        if let Some(d) = &d {
            sync::apply_game_settings(c, d, total);
        }
        Ok(())
    })?;
    let rams = d.as_deref().map(sync::rams).unwrap_or_default();
    Ok(c.game_settings(&rams, total))
}
```

5. No fim do arquivo, os comandos novos:

```rust
/// Boot e "atualizar lista". Sem servidor e sem cópia local, fica a distribuição já aberta; sem nenhuma, erro.
#[tauri::command]
pub async fn load_distribution(state: State<'_, AppState>) -> Result<DistroView, String> {
    let fresh = fetch::load(fetch::REMOTE_URL, &state.launcher_dir).await.map(Arc::new);
    let d = match fresh {
        Some(d) => {
            *state.distro.lock().unwrap_or_else(PoisonError::into_inner) = Some(d.clone());
            d
        }
        None => distro(&state).ok_or_else(|| fetch::LOAD_ERROR.to_string())?,
    };
    let total = ram::total_memory();
    let c = update(&state, |c| {
        sync::sync(c, &d, total, &profiles::now_iso());
        Ok(())
    })?;
    Ok(view::view(&c, &d, total))
}

#[tauri::command(async)]
pub fn select_server(state: State<'_, AppState>, id: String) -> Result<DistroView, String> {
    change_view(&state, |c, d| {
        if d.server(&id).is_none() {
            return Err("Este servidor não está mais na distribuição.".into());
        }
        c.set_selected_server(&id);
        Ok(())
    })
}

#[tauri::command(async)]
pub fn select_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    change_view(&state, |c, _| c.select_profile(&server_id, &profile_id, &profiles::now_iso()))
}

#[tauri::command(async)]
pub fn update_profile(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    name: Option<String>,
    icon: Option<String>,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.update_profile(&server_id, &profile_id, name.as_deref(), icon.as_deref(), &profiles::now_iso())
    })
}

#[tauri::command(async)]
pub fn remove_profile(state: State<'_, AppState>, server_id: String, profile_id: String) -> Result<DistroView, String> {
    change_view(&state, |c, _| c.remove_profile(&server_id, &profile_id, &profiles::now_iso()))
}

#[tauri::command(async)]
pub fn set_pack_mod_enabled(
    state: State<'_, AppState>,
    server_id: String,
    profile_id: String,
    path: Vec<String>,
    enabled: bool,
) -> Result<DistroView, String> {
    change_view(&state, |c, _| {
        c.set_pack_mod_enabled(&profiles::config_key(&server_id, &profile_id), &path, enabled);
        Ok(())
    })
}
```

O `boot_snapshot` continua com `c.game_settings(&[], ram::total_memory())`: ele roda antes de a distribuição carregar, e o boot troca esses números pelos da `DistroView`.

- [ ] **Step 2: Estado e registro no `main.rs`**

Em `src-tauri/src/main.rs`, dentro de `.setup(|app| { ... })`:

1. Trocar a linha do `load` por:

```rust
            let dir = launcher_dir();
            // Até a Fase 7 o launcher em Tauri não é o launcher do jogador e não pode levar a config da 5.x.
            let loaded = launcher_core::config::load(&dir, &launcher_core::config::sys_root(), false)?;
```

(o comentário que já existe acima do `load` some, porque está nesta nova versão).

2. Trocar `app.manage(...)` por:

```rust
            app.manage(commands::AppState {
                config: Mutex::new(loaded.config),
                first_launch: loaded.first_launch,
                launcher_dir: dir,
                distro: Mutex::new(None),
            });
```

3. Em `tauri::generate_handler![...]`, depois de `commands::open_data_folder,`:

```rust
            commands::load_distribution,
            commands::select_server,
            commands::select_profile,
            commands::update_profile,
            commands::remove_profile,
            commands::set_pack_mod_enabled,
```

- [ ] **Step 3: Compilar e conferir**

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: sem avisos.

Run: `cargo test --workspace`
Expected: todos passam.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src
git commit -m "feat(tauri): comandos da distribuição, servidores, perfis e mods" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 9: Interface em Tauri

O `tauri.ts` guarda a `DistroView` e responde dela os métodos síncronos do contrato. Cada mudança é aplicada na visão na hora e o retorno do Rust substitui a visão. Os ícones de perfil saem de um arquivo próprio da interface, copiado de `app/assets/js/profileicons.js`.

**Files:**
- Create: `ui/src/backend/profile-icons.ts`
- Modify: `ui/src/backend/tauri.ts`

- [ ] **Step 1: Ícones de perfil**

`ui/src/backend/profile-icons.ts`:

```ts
// Ícones de linha dos perfis (grade 24x24), copiados de app/assets/js/profileicons.js. Nomes = ICONS do Rust.
const PATHS: Record<string, string> = {
  espada: 'M20 4 9 15M6.5 12.5l5 5M4 20l4-4M16 4h4v4',
  escudo: 'M12 3l7 3v5c0 4.5-3 8-7 10-4-2-7-5.5-7-10V6l7-3z',
  machado: 'M5 20 15 10M13 6c2-3 6-3 7-2s1 5-2 7l-5-5z',
  arco: 'M6 3c8 3 12 7 15 15M6 3l15 15M3 21l9-9M3 21h4M3 21v-4',
  picareta: 'M3 9c5-5 13-5 18 0M12 6 6 21',
  livro: 'M5 4.5A1.5 1.5 0 0 1 6.5 3H19v15H6.5A1.5 1.5 0 0 0 5 19.5zM5 19.5A1.5 1.5 0 0 0 6.5 21H19',
  pocao: 'M10 3h4M10 3v5l-5 9a3 3 0 0 0 2.6 4h8.8a3 3 0 0 0 2.6-4l-5-9V3M7.5 14h9',
  coroa: 'M3 18h18M4 18 3 7l5 4 4-6 4 6 5-4-1 11',
}

const LABELS: Record<string, string> = {
  espada: 'Espada',
  escudo: 'Escudo',
  machado: 'Machado',
  arco: 'Arco',
  picareta: 'Picareta',
  livro: 'Livro',
  pocao: 'Poção',
  coroa: 'Coroa',
}

export const PROFILE_ICONS = Object.keys(PATHS).map((name) => ({
  name,
  label: LABELS[name],
  svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${PATHS[name]}"/></svg>`,
}))
```

- [ ] **Step 2: `tauri.ts`**

`ui/src/backend/tauri.ts` inteiro:

```ts
// Backend do launcher em Tauri. Fase 2a: janela, configurações, servidores, perfis e mods do modpack vêm do
// Rust; o resto ainda é a simulação (mock.ts) e é trocado método a método nas fases seguintes.
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createMockBackend } from './mock'
import { PROFILE_ICONS } from './profile-icons'
import { UserError } from './types'
import type { Backend, GameSettings, LauncherSettings, PackMod, ProfileInfo, ProfileSettings, ServerInfo } from './types'

type Snapshot = {
  appVersion: string
  firstLaunch: boolean
  launcherSettings: LauncherSettings
  gameSettings: GameSettings
  language: string | null
  maximized: boolean
}

/** O que a tela lê da distribuição (DistroView do Rust); chaves de packMods e profileSettings por configKey. */
type DistroView = {
  servers: ServerInfo[]
  selectedServerId: string | null
  profiles: Record<string, { selected: string; list: ProfileInfo[] }>
  packMods: Record<string, PackMod[]>
  profileSettings: Record<string, ProfileSettings>
  gameSettings: GameSettings
}

const DEFAULT_PROFILE = 'padrao'
const configKey = (serverId: string, profileId: string) => (profileId === DEFAULT_PROFILE ? serverId : `${serverId}@${profileId}`)

export async function createTauriBackend(): Promise<Backend> {
  // As leituras do contrato são síncronas: saem deste retrato, e cada alteração atualiza o retrato e manda o comando.
  const snap = await invoke<Snapshot>('boot_snapshot')
  const mock = createMockBackend()
  const win = getCurrentWindow()
  const fail = (cmd: string) => (e: unknown) => console.error(`[tauri] ${cmd}`, e)
  let view: DistroView | null = null
  const show = (v: DistroView) => {
    view = v
    snap.gameSettings = v.gameSettings
  }
  const send = (cmd: string, args: Record<string, unknown>) => invoke<DistroView>(cmd, args).then(show)

  return {
    ...mock,
    kind: 'tauri',
    appVersion: snap.appVersion,
    isDev: import.meta.env.DEV,

    async boot() {
      try {
        show(await invoke<DistroView>('load_distribution'))
      } catch (e) {
        return { ok: false, message: String(e) }
      }
      if (snap.maximized) await win.maximize()
      return { ok: true, firstLaunch: snap.firstLaunch }
    },
    async refreshDistribution() {
      show(await invoke<DistroView>('load_distribution'))
    },

    servers: () => view?.servers ?? [],
    selectedServerId: () => view?.selectedServerId ?? null,
    selectServer(id) {
      if (view) view.selectedServerId = id
      send('select_server', { id }).catch(fail('select_server'))
    },
    profiles: (serverId) => view?.profiles[serverId]?.list ?? [],
    selectedProfileId: (serverId) => view?.profiles[serverId]?.selected ?? DEFAULT_PROFILE,
    selectProfile(serverId, profileId) {
      const entry = view?.profiles[serverId]
      if (entry) entry.selected = profileId
      send('select_profile', { serverId, profileId }).catch(fail('select_profile'))
    },
    updateProfile(serverId, profileId, o) {
      const p = view?.profiles[serverId]?.list.find((x) => x.id === profileId)
      if (p && o.name !== undefined) p.name = o.name.trim()
      if (p && o.icon !== undefined && PROFILE_ICONS.some((i) => i.name === o.icon)) p.icon = o.icon
      send('update_profile', { serverId, profileId, name: o.name ?? null, icon: o.icon ?? null }).catch(fail('update_profile'))
    },
    async removeProfile(serverId, profileId) {
      try {
        await send('remove_profile', { serverId, profileId })
      } catch (e) {
        throw new UserError('Não foi possível excluir o perfil', String(e))
      }
    },
    profileIcons: () => PROFILE_ICONS,
    validateProfileName(name) {
      const n = name.trim().length
      return n >= 1 && n <= 32 ? null : 'Use de 1 a 32 caracteres.'
    },
    packMods: (serverId, profileId) => view?.packMods[configKey(serverId, profileId)] ?? [],
    setPackModEnabled(serverId, profileId, path, enabled) {
      let list = view?.packMods[configKey(serverId, profileId)]
      for (const id of path.slice(0, -1)) list = list?.find((m) => m.id === id)?.children
      const mod = list?.find((m) => m.id === path[path.length - 1])
      if (mod) mod.enabled = enabled
      send('set_pack_mod_enabled', { serverId, profileId, path, enabled }).catch(fail('set_pack_mod_enabled'))
    },
    profileSettings: (serverId, profileId) =>
      view?.profileSettings[configKey(serverId, profileId)] ?? { javaPath: null, javaSupported: '' },

    launcherSettings: () => ({ ...snap.launcherSettings }),
    setLauncherSetting(key, value) {
      snap.launcherSettings = { ...snap.launcherSettings, [key]: value }
      invoke<LauncherSettings>('set_launcher_setting', { key, value })
        .then((s) => { snap.launcherSettings = s })
        .catch(fail('set_launcher_setting'))
    },
    gameSettings: () => ({ ...snap.gameSettings }),
    setGameSetting(key, value) {
      snap.gameSettings = { ...snap.gameSettings, [key]: value }
      invoke<GameSettings>('set_game_setting', { key, value })
        .then((s) => { snap.gameSettings = s })
        .catch(fail('set_game_setting'))
    },
    language: () => snap.language,
    setLanguage(lang) {
      snap.language = lang
      invoke('set_language', { lang }).catch(fail('set_language'))
    },
    openDataFolder() {
      invoke('open_data_folder').catch(fail('open_data_folder'))
    },

    toggleMaximize() {
      void win.toggleMaximize()
    },
    onWindowMaximized(cb) {
      let last: boolean | null = null
      const emit = async () => {
        const maximized = await win.isMaximized()
        if (maximized === last) return
        // A primeira leitura só informa; as seguintes também guardam para a próxima abertura.
        if (last !== null) invoke('set_maximized', { maximized }).catch(fail('set_maximized'))
        last = maximized
        cb(maximized)
      }
      void emit()
      void win.onResized(() => void emit())
    },
    windowMinimize() {
      void win.minimize()
    },
    windowClose() {
      void win.close()
    },
  }
}
```

- [ ] **Step 3: Compilar a interface**

Run: `npm --prefix ui run build`
Expected: termina sem erro de tipo.

- [ ] **Step 4: Commit**

```bash
git add ui/src/backend/profile-icons.ts ui/src/backend/tauri.ts
git commit -m "feat(ui): servidores, perfis e mods do modpack vindos do Rust no Tauri" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10: Verificação

- [ ] **Step 1: Testes e lint**

Run: `cargo test --workspace`, depois `cargo clippy --workspace --all-targets -- -D warnings`, depois `npm --prefix ui run build`.
Expected: tudo passa, sem avisos.

- [ ] **Step 2: Retrato da pasta de dados antes**

Com a 5.x fechada, no PowerShell:

```powershell
Get-ChildItem "$env:APPDATA\.OblyviumLauncher" -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTime -Maximum | Select-Object Count, Maximum
```

Anote `Count` e `Maximum`.

- [ ] **Step 3: Conferência na janela (pelo jogador, como na Fase 1)**

Com uma pasta de config temporária:

```powershell
$env:OBLYVIUM_CONFIG_DIR = "$env:TEMP\oblyvium-tauri-2a"; npx tauri dev
```

Lista para o jogador conferir:

1. A lista mostra os servidores da distribuição de verdade (os mesmos da 5.4.2), com os grupos Vulkan e OpenGL.
2. Trocar de servidor, fechar e abrir de novo: o servidor escolhido continua.
3. A tela de mods do modpack mostra os mods opcionais; desligar um, fechar e abrir: continua desligado.
4. Nas Configurações, o mínimo e o recomendado da memória seguem os servidores (não mais 3 GB fixos).
5. A tela do perfil mostra o Java pedido pelo servidor.
6. `distribution.json` aparece em `%TEMP%\oblyvium-tauri-2a`.
7. Status, notícias, contas e o resto ainda são a simulação: isso é esperado até a 2b e a 2c.

- [ ] **Step 4: Retrato da pasta de dados depois**

Rode o mesmo comando do Step 2. Expected: `Count` e `Maximum` iguais aos anotados. Se mudaram, pare e reporte: a regra da Fase 3 foi quebrada.

Apague a pasta temporária: `Remove-Item -Recurse -Force "$env:TEMP\oblyvium-tauri-2a"`.

- [ ] **Step 5: Registrar o resultado**

Em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md`, adicionar no fim:

```markdown
## Fase 2a (distribuição, servidores, perfis e mods)

- `cargo test --workspace`: <N> passaram; clippy sem avisos; build da interface sem erro.
- Conferência na janela: <resultado de cada item da lista da Task 10>.
- Pasta de dados: mesma contagem e mesma data de alteração antes e depois.
- Ficou para a Fase 3: migração de pastas de servidor com versão no id; lixeira da pasta do perfil excluído.
- Ficou para a Fase 4: travas "Jogo aberto" ao trocar e excluir perfil.
```

```bash
git add docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md
git commit -m "docs: resultado da Fase 2a" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
