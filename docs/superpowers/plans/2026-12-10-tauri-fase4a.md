# Fase 4a: argumentos do jogo — plano de implementação

> **Para agentes:** SUB-SKILL OBRIGATÓRIA: use superpowers:subagent-driven-development (recomendado) ou superpowers:executing-plans para executar este plano task a task. Os passos usam checkbox (`- [ ]`).

**Objetivo:** o `launcher-core` monta o comando do jogo (Java, argumentos, pasta) de um servidor da distribuição exatamente como o `ProcessBuilder` da 5.x, provado por um teste dourado que compara com a saída do próprio `ProcessBuilder` da 5.x em quatro casos.

**Arquitetura:** módulo novo `launch` no `launcher-core`. `launch::build(&Inputs)` faz o que o `ProcessBuilder.build()` da 5.x faz antes do `spawn`: lista de mods ligados, LiteLoader, listas de mods em arquivo, extração dos nativos, VAC na pasta dos nativos, remoção do `sentinel`, argumentos da JVM e do jogo, conferência do Java. Não abre processo: isso é a 4b. O JSON do carregador (Fabric, Forge novo pelo manifesto da distribuição, Forge antigo pelo `version.json` de dentro do jar) sai de `launch::loader::load`.

**Tecnologia:** Rust 2021, `serde_json` (com `preserve_order`), `regex`, `zip` 9, `sysinfo` (versão do kernel fora do Windows), FFI para `RtlGetVersion` no Windows. Nenhuma dependência nova.

**Fonte da 5.x (ler antes de cada task, dentro do worktree):**
- `app/assets/js/processbuilder.js` (inteiro; é a especificação)
- `app/assets/js/vac.js` (`unpackVac`)
- `node_modules/helios-core/dist/common/distribution/DistributionFactory.js` (`HeliosServer.parseAddress`, `HeliosModule.resolveRequired`, ids Maven)
- `node_modules/helios-core/dist/common/util/MavenUtil.js`, `node_modules/helios-core/dist/common/util/MojangUtils.js` (`mcVersionAtLeast`, `isLibraryCompatible`)
- `node_modules/helios-core/dist/dl/distribution/DistributionIndexProcessor.js` (`loadModLoaderVersionJson`, `isForgeGradle3`)

**Teste dourado (já no repositório, commitado junto com este plano):** `crates/launcher-core/tests/golden/`
- `gerar.cjs`: roda o `ProcessBuilder` verdadeiro da 5.x com `configmanager` e `vac` falsos e grava `esperado/<caso>.json`. Uso, da raiz: `node crates/launcher-core/tests/golden/gerar.cjs` (só no Windows).
- `sinteticos.py`: gera os casos `forge-1.7.10` e `forge-1.20.1` e os manifestos deles (já rodado).
- `casos/*.json`: servidor da distribuição, arquivos a criar (manifestos copiados de `manifestos/`, jars montados de `modelos`, arquivos soltos), conta, perfil, config e VAC ligado ou não.
- `esperado/*.json`: `osRelease` (versão do sistema onde a 5.x rodou), `program`, `cwd`, `args`, `nativos` (lista da pasta dos nativos), `arquivos` (`forgeMods.list`, `forgeModList.json`, `liteloaderModList.json`, se o `sentinel` ainda existe), `json` (JSON que o launcher gravou em `common/versions`). A pasta temporária aparece como `<RAIZ>`.

Os quatro casos:
- `fabric-26.3-microsoft`: o `oblyviumvulkan` real (26.3 Fabric, Java 25), conta Microsoft, conectar ao entrar, VAC, um mod opcional desligado.
- `fabric-26.3-offline-perfil`: o mesmo servidor, conta offline, perfil `1a2b3c4d`, tela cheia, sem conectar, sem VAC.
- `forge-1.7.10`: Forge antigo (`version.json` dentro do jar), LiteLoader com LiteMods, mods com submódulos, opcionais, Java 8.
- `forge-1.20.1`: Forge novo (manifesto na distribuição), conta offline, perfil, tela cheia, `quickPlayMultiplayer`, regra com `os.version`.

**Fora do escopo (4b e 4c):** abrir o processo, log, detectar que o jogo abriu, parar, apagar a pasta dos nativos no fim, ticket, memória, Vulkan, Discord, ligar no app. As instâncias dos jogadores (`launchInstance`, modpacks) são da Fase 5.

**Regras (iguais às da 3c):**
- TDD: teste primeiro, ver falhar, implementar, ver passar. Commit no fim de cada task com a mensagem do plano e a linha `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Nunca `--amend`, nunca push, nunca `git stash` sem nome.
- Antes de cada commit: `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings` limpos (cargo em `/c/Users/Erick/.cargo/bin/cargo.exe`). O `feeds::changelog::tests::cache_reads_once_and_never_keeps_a_failure` falha às vezes sozinho: se só ele falhar, rode de novo.
- Nunca gravar em `%APPDATA%\.OblyviumLauncher` nem em `%APPDATA%\Oblyvium Launcher`.
- Identificadores em inglês; comentários e mensagens ao jogador em português; mensagens de erro em inglês que vêm da 5.x continuam em inglês.
- Se o código do plano não compilar ou um teste estiver errado, faça a menor correção que mantém a intenção e anote no relatório.
- Não mexa em `tests/golden/esperado`: ele é a saída da 5.x. Se o Rust não bate, o Rust está errado (ou a diferença entra na lista abaixo com a aprovação de quem revisa).

**Diferenças da 5.x que são de propósito:**
1. Onde a 5.x quebra com `TypeError`, aqui sai um erro com texto: config de mods ausente para a chave, `javaConfig`/`maxRAM` ausente (a 5.x passaria `-Xmxundefined`), biblioteca nativa sem arquivo para o sistema, JSON da versão sem `arguments.jvm` no caminho 1.13+, `minecraftArguments` ausente no caminho antigo.
2. Mod ligado com submódulos e sem `mods` na config: os submódulos ficam no padrão (a 5.x quebra).
3. Caminhos que vêm de JSON remoto ficam presos na pasta (`safe_join`): `artifact.path` das bibliotecas, id do `version.json` do Forge antigo e nomes de arquivo dentro dos jars de nativos. Entrada de nativo que sairia da pasta é pulada; biblioteca com caminho que sairia é erro.
4. Biblioteca com `natives-` no nome fora do formato `x:natives-<so>[-<arch>]`: é pulada (a 5.x quebra).
5. Regra de argumento casada com `value` que não é texto nem lista: o argumento some (a 5.x entra em laço infinito ou quebra). `os.version` com expressão regular inválida: a regra não casa (a 5.x quebra).
6. `gameConfig` da chave ausente: lê de `settings.game` sem gravar (a 5.x grava o padrão na config em memória). A sincronização da distribuição já cria a entrada.
7. Porta do endereço do servidor que não é inteira: erro ao montar o comando (a 5.x recusa a distribuição inteira).
8. Texto de troca com `$` (pasta temporária, versão do launcher) entra literal; no `String.replace` do JS, `$&` e parecidos seriam interpretados.
9. `vac.bin` decifrado menor que o tamanho que ele declara: erro (a 5.x grava os pedaços que houver).
10. `parseInt` do JS aceita `0x`; aqui não (versões nunca têm).
11. Entrada de pasta (`pasta/`) num jar de nativos antigo: é pulada (a 5.x grava um arquivo vazio com o nome da pasta). Por isso o modelo de nativos do caso `forge-1.7.10` não tem pasta.

---

## Mapa dos arquivos

- Criar `crates/launcher-core/src/launch/mod.rs`: `Inputs`, `Command`, `Ctx` (o que o `build` lê da config e da conta), `build`, `address`, `os_release`, `blocked_env`.
- Criar `crates/launcher-core/src/launch/maven.rs`: ids Maven do helios, `mc_version_at_least`, `parse_int`, `number`, `js_string`.
- Criar `crates/launcher-core/src/launch/mods.rs`: `is_mod_enabled`, `resolve`, `liteloader`.
- Criar `crates/launcher-core/src/launch/loader.rs`: `is_forge_gradle3`, `load`.
- Criar `crates/launcher-core/src/launch/classpath.rs`: classpath, bibliotecas da Mojang e do servidor, nativos.
- Criar `crates/launcher-core/src/launch/args.rs`: argumentos 1.13+, argumentos antigos, listas de mods, opções fixas.
- Criar `crates/launcher-core/src/launch/golden.rs` (só teste): o teste dourado e o teste do macOS.
- Modificar `crates/launcher-core/src/lib.rs`: `pub mod launch;`.
- Modificar `crates/launcher-core/src/distro/mod.rs`: `Module.classpath` e `js_truthy`.
- Modificar `crates/launcher-core/src/distro/packmods.rs`: `classpath: true` no literal de teste.
- Modificar `crates/launcher-core/src/vac.rs`: `unpack`.

---

### Task 1: ids Maven, versões e conversões do JS

**Files:**
- Create: `crates/launcher-core/src/launch/mod.rs`, `crates/launcher-core/src/launch/maven.rs`
- Modify: `crates/launcher-core/src/lib.rs`, `crates/launcher-core/src/distro/mod.rs`, `crates/launcher-core/src/distro/packmods.rs`

- [ ] **Step 1: módulo e testes**

`crates/launcher-core/src/lib.rs`: acrescente `pub mod launch;` depois de `pub mod java;`.

`crates/launcher-core/src/launch/mod.rs` (por enquanto só isto; as tasks seguintes completam):

```rust
//! Comando do jogo para um servidor da distribuição: `ProcessBuilder.build()` da 5.x até antes do `spawn`.

pub mod maven;
```

`crates/launcher-core/src/launch/maven.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maven_ids_like_helios() {
        let f = "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal";
        assert_eq!(extensionless(f), f);
        assert_eq!(full(f), format!("{f}@jar"));
        assert_eq!(full("com.exemplo:minimapa:1.0@litemod"), "com.exemplo:minimapa:1.0@litemod");
        assert_eq!(extensionless("com.exemplo:minimapa:1.0@litemod"), "com.exemplo:minimapa:1.0");
        assert_eq!(extensionless("com.exemplo:c:1.0:client@zip"), "com.exemplo:c:1.0:client");
        assert_eq!(extensionless("g:a"), "g:a:undefined", "sem versão o JS escreve undefined");
        let p = parts("g:a:1:c@zip").unwrap();
        assert_eq!((p.group, p.artifact, p.version, p.classifier, p.extension), ("g", "a", Some("1"), Some("c"), "zip"));
        assert!(parts("sem-dois-pontos").is_none());
    }

    #[test]
    fn version_at_least_like_mojang_utils() {
        assert!(mc_version_at_least("1.13", "26.3"));
        assert!(mc_version_at_least("1.13", "1.13"));
        assert!(mc_version_at_least("1.17", "1.20.1"));
        assert!(!mc_version_at_least("1.13", "1.7.10"));
        assert!(!mc_version_at_least("1.20", "1.19.4"));
        assert!(mc_version_at_least("1.20", "1.20"), "a parte que falta conta como 0");
        assert!(mc_version_at_least("1.13", "x.y"), "NaN não decide e no fim vale");
    }

    #[test]
    fn js_number_parsing() {
        assert_eq!(parse_int("10abc"), Some(10.0));
        assert_eq!(parse_int("  -3"), Some(-3.0));
        assert_eq!(parse_int("abc"), None);
        assert_eq!(number(""), 0.0);
        assert_eq!(number(" 25570 "), 25570.0);
        assert!(number("1614a").is_nan());
    }

    #[test]
    fn js_string_of_values() {
        assert_eq!(js_string(&json!("a")), "a");
        assert_eq!(js_string(&json!(1280)), "1280");
        assert_eq!(js_string(&json!(true)), "true");
        assert_eq!(js_string(&json!(null)), "null");
        assert_eq!(js_string(&json!(["a", 1, null])), "a,1,");
        assert_eq!(js_string(&json!({"a": 1})), "[object Object]");
    }
}
```

`crates/launcher-core/src/distro/mod.rs`: no fim do `mod tests` que já existe (ou num `mod tests` novo, se não houver), acrescente:

```rust
    #[test]
    fn classpath_flag_follows_js_truthiness() {
        let m = |v: serde_json::Value| Module::parse(&serde_json::json!({ "id": "g:a:1", "type": "Library", "classpath": v })).classpath;
        assert!(m(serde_json::Value::Null));
        assert!(Module::parse(&serde_json::json!({ "id": "g:a:1", "type": "Library" })).classpath);
        assert!(!m(serde_json::json!(false)));
        assert!(!m(serde_json::json!(0)));
        assert!(!m(serde_json::json!("")));
        assert!(m(serde_json::json!("não")));
    }
```

- [ ] **Step 2: ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::maven distro::tests 2>&1 | tail -5`
Expected: erro de compilação (`extensionless`, `classpath` não existem).

- [ ] **Step 3: implementar**

Em cima dos testes de `launch/maven.rs`:

```rust
//! Ids Maven do helios (`MavenUtil`), comparação de versão do Minecraft (`mcVersionAtLeast`) e as conversões do
//! JS que os argumentos do jogo usam.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// `MavenUtil.ID_REGEX`, sem âncora como no helios.
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([^@:]+):([^@:]+):?([^@:]+)?:?(?:([^@:]+))?:?(?:@{1}([^@:]+))?").expect("regex"));

pub struct Maven<'a> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub version: Option<&'a str>,
    pub classifier: Option<&'a str>,
    /// `jar` quando o id não tem `@extensão`.
    pub extension: &'a str,
}

pub fn parts(id: &str) -> Option<Maven<'_>> {
    let c = ID.captures(id)?;
    Some(Maven {
        group: c.get(1)?.as_str(),
        artifact: c.get(2)?.as_str(),
        version: c.get(3).map(|m| m.as_str()),
        classifier: c.get(4).map(|m| m.as_str()),
        extension: c.get(5).map_or("jar", |m| m.as_str()),
    })
}

/// `getExtensionlessMavenIdentifier`: `grupo:artefato:versão[:classificador]`. Sem versão o JS escreve "undefined".
pub fn extensionless(id: &str) -> String {
    match parts(id) {
        Some(m) => format!(
            "{}:{}:{}{}",
            m.group,
            m.artifact,
            m.version.unwrap_or("undefined"),
            m.classifier.map(|c| format!(":{c}")).unwrap_or_default()
        ),
        None => id.to_string(),
    }
}

/// `getMavenIdentifier`: o de cima com `@extensão`.
pub fn full(id: &str) -> String {
    match parts(id) {
        Some(m) => format!("{}@{}", extensionless(id), m.extension),
        None => id.to_string(),
    }
}

/// `parseInt` do JS na base 10: espaços, sinal e os dígitos do começo. Sem dígito é NaN (`None`).
pub fn parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let v: f64 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `Number(texto)` do JS: vazio é 0; o que não é número é NaN.
pub fn number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse().unwrap_or(f64::NAN)
}

/// `mcVersionAtLeast(desired, actual)` do helios. Comparação com NaN não decide; no fim vale.
pub fn mc_version_at_least(desired: &str, actual: &str) -> bool {
    let act: Vec<&str> = actual.split('.').collect();
    for (i, d) in desired.split('.').enumerate() {
        let a = act.get(i).copied().unwrap_or("0");
        if let (Some(a), Some(d)) = (parse_int(a), parse_int(d)) {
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

/// `String(valor)` do JS, que é o que o `spawn` faz com cada argumento.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}
```

Em `distro/mod.rs`:
- Acrescente o campo em `Module`, depois de `artifact`:

```rust
    /// `classpath` da distribuição (`?? true` e verdade do JS): biblioteca que entra no classpath.
    pub classpath: bool,
```

- Em `Module::parse`, depois de `artifact: Artifact::parse(&v["artifact"]),`:

```rust
            classpath: v.get("classpath").filter(|c| !c.is_null()).is_none_or(js_truthy),
```

- Depois de `impl Module { ... }`:

```rust
/// Verdade do JS: `false`, `0`, `NaN`, texto vazio e `null` são falsos.
pub(crate) fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
```

Em `distro/packmods.rs`, no literal `Module { ... }` do teste, acrescente `classpath: true,` depois de `artifact: None,`. Confira que não há outro literal: `grep -rn "Module {" crates/launcher-core/src --include=*.rs`.

- [ ] **Step 4: ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::maven distro 2>&1 | tail -3`
Expected: todos passam.

- [ ] **Step 5: commit**

```bash
git add crates/launcher-core/src/lib.rs crates/launcher-core/src/launch crates/launcher-core/src/distro/mod.rs crates/launcher-core/src/distro/packmods.rs
git commit -m "feat(core): ids Maven e versões do Minecraft como o helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: mods ligados e LiteLoader

**Files:**
- Create: `crates/launcher-core/src/launch/mods.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: testes**

Em `launch/mod.rs`, acrescente `pub mod mods;`.

`crates/launcher-core/src/launch/mods.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;

    fn server(modules: Value) -> crate::distro::Server {
        let d = Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": "1.7.10", "address": "a", "modules": modules }] })).unwrap();
        d.servers[0].clone()
    }

    fn m(kind: &str, id: &str, req: Value, subs: Value) -> Value {
        json!({ "id": id, "type": kind, "required": req, "subModules": subs, "artifact": { "url": "https://x.invalid/a" } })
    }

    #[test]
    fn enabled_like_is_mod_enabled() {
        let opt = Required { value: false, def: false };
        let on_by_default = Required { value: false, def: true };
        assert!(!is_mod_enabled(None, &opt));
        assert!(is_mod_enabled(None, &on_by_default));
        assert!(is_mod_enabled(Some(&json!(null)), &on_by_default));
        assert!(is_mod_enabled(Some(&json!(true)), &opt));
        assert!(!is_mod_enabled(Some(&json!(false)), &on_by_default));
        assert!(is_mod_enabled(Some(&json!({})), &opt), "objeto sem value vale ligado");
        assert!(!is_mod_enabled(Some(&json!({ "value": false })), &on_by_default));
        assert!(!is_mod_enabled(Some(&json!({ "value": null })), &on_by_default));
        assert!(!is_mod_enabled(Some(&json!("sim")), &on_by_default), "texto não é booleano nem objeto");
    }

    #[test]
    fn submodules_come_before_their_mod_and_liteloader_only_passes_them() {
        let s = server(json!([
            m("LiteLoader", "com.mumfrey:liteloader:1.7.10", json!(null), json!([
                m("LiteMod", "c:mini:1.0@litemod", json!({ "value": false }), json!([])),
                m("LiteMod", "c:off:1.0@litemod", json!({ "value": false, "def": false }), json!([]))])),
            m("ForgeMod", "c:req:1.0", json!(null), json!([m("ForgeMod", "c:sub:2.0:client", json!(null), json!([]))])),
            m("ForgeMod", "c:opt:1.0", json!({ "value": false, "def": false }), json!([])),
            m("ForgeMod", "c:on:1.0", json!({ "value": false, "def": false }), json!([])),
            m("Library", "c:lib:1.0", json!(null), json!([])),
        ]));
        let cfg = json!({ "com.mumfrey:liteloader": { "mods": {} }, "c:req": { "mods": {} }, "c:on": true });
        let mut out = Enabled::default();
        resolve(cfg.as_object().unwrap(), &s.modules, &mut out);
        let ids = |v: &[&Module]| v.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&out.forge), ["c:sub:2.0:client", "c:req:1.0", "c:on:1.0"]);
        assert_eq!(ids(&out.lite), ["c:mini:1.0@litemod"]);
    }

    #[test]
    fn mod_with_submodules_and_no_config_uses_the_defaults() {
        let s = server(json!([m("ForgeMod", "c:req:1.0", json!(null), json!([m("ForgeMod", "c:sub:1.0", json!(null), json!([]))]))]));
        let mut out = Enabled::default();
        resolve(&Map::new(), &s.modules, &mut out);
        assert_eq!(out.forge.len(), 2);
    }

    #[test]
    fn liteloader_only_when_on_and_present() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let s = server(json!([m("LiteLoader", "com.mumfrey:liteloader:1.7.10", json!({ "value": false, "def": true }), json!([]))]));
        let empty = Map::new();
        assert_eq!(liteloader(&s, &empty, &common, dir.path()), None, "não existe no disco");
        let jar = common.join("libraries/com/mumfrey/liteloader/1.7.10/liteloader-1.7.10.jar");
        std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
        std::fs::write(&jar, "x").unwrap();
        assert!(liteloader(&s, &empty, &common, dir.path()).is_some());
        let off = json!({ "com.mumfrey:liteloader": false });
        assert_eq!(liteloader(&s, off.as_object().unwrap(), &common, dir.path()), None);
    }
}
```

- [ ] **Step 2: ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::mods 2>&1 | tail -5`
Expected: erro de compilação.

- [ ] **Step 3: implementar**

Em cima dos testes de `launch/mods.rs`:

```rust
//! Quais mods do servidor entram no jogo (`isModEnabled`, `resolveModConfiguration`, `setupLiteLoader`).

use crate::distro::files::local_path;
use crate::distro::{js_truthy, Module, Required, Server};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// `isModEnabled`: sem config vale o `def`; booleano vale ele; objeto vale o `value` (sem ele, ligado).
pub fn is_mod_enabled(cfg: Option<&Value>, required: &Required) -> bool {
    match cfg {
        None | Some(Value::Null) => required.def,
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").is_none_or(js_truthy),
        Some(_) => false,
    }
}

/// Mods Forge/Fabric e LiteMods ligados, na ordem da 5.x.
#[derive(Default)]
pub struct Enabled<'a> {
    pub forge: Vec<&'a Module>,
    pub lite: Vec<&'a Module>,
}

const MOD_KINDS: [&str; 4] = ["ForgeMod", "LiteMod", "LiteLoader", "FabricMod"];

/// `resolveModConfiguration`: obrigatório ou ligado entra; os submódulos vêm antes do mod; o LiteLoader só passa
/// os submódulos dele.
pub fn resolve<'a>(cfg: &Map<String, Value>, modules: &'a [Module], out: &mut Enabled<'a>) {
    for m in modules.iter().filter(|m| MOD_KINDS.contains(&m.kind.as_str())) {
        let own = cfg.get(&m.versionless_id);
        if !(m.required.value || is_mod_enabled(own, &m.required)) {
            continue;
        }
        if !m.sub_modules.is_empty() {
            // A 5.x quebra se a config do mod não tem `mods`; aqui os submódulos ficam no padrão.
            let empty = Map::new();
            let sub = own.and_then(|v| v.get("mods")).and_then(Value::as_object).unwrap_or(&empty);
            resolve(sub, &m.sub_modules, out);
            if m.kind == "LiteLoader" {
                continue;
            }
        }
        if m.kind == "ForgeMod" || m.kind == "FabricMod" {
            out.forge.push(m);
        } else {
            out.lite.push(m);
        }
    }
}

/// `setupLiteLoader`: o último LiteLoader de cima que está ligado e existe no disco.
pub fn liteloader(server: &Server, cfg: &Map<String, Value>, common: &Path, game_dir: &Path) -> Option<PathBuf> {
    let mut found = None;
    for m in server.modules.iter().filter(|m| m.kind == "LiteLoader") {
        let on = m.required.value || is_mod_enabled(cfg.get(&m.versionless_id), &m.required);
        if let Some(p) = local_path(m, common, game_dir).filter(|p| on && p.exists()) {
            found = Some(p);
        }
    }
    found
}
```

- [ ] **Step 4: ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::mods 2>&1 | tail -3`
Expected: 4 passam.

- [ ] **Step 5: commit**

```bash
git add crates/launcher-core/src/launch
git commit -m "feat(core): mods ligados e LiteLoader como o ProcessBuilder" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: JSON do carregador de mods

**Files:**
- Create: `crates/launcher-core/src/launch/loader.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: testes**

Em `launch/mod.rs`, acrescente `pub mod loader;`.

`crates/launcher-core/src/launch/loader.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;
    use std::io::Write;

    fn server(mc: &str, modules: Value) -> Server {
        Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": mc, "address": "a", "modules": modules }] })).unwrap().servers[0].clone()
    }

    const ART: &str = "https://x.invalid/a";

    #[test]
    fn forge_gradle3_like_helios() {
        assert_eq!(is_forge_gradle3("1.20.1", "x"), Ok(true));
        assert_eq!(is_forge_gradle3("1.7.10", "1.7.10-10.13.4.1614-1.7.10"), Ok(false));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5.2847"), Ok(false));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5.2848"), Ok(true));
        assert_eq!(is_forge_gradle3("1.12.2", "1.12.2-14.23.5"), Ok(false), "parte que falta não decide");
        assert_eq!(is_forge_gradle3("1.12.2", "sem-traco-depois").is_ok(), true);
        assert_eq!(is_forge_gradle3("1.12.2", "semtraco"), Err(COMPLEX.to_string()));
    }

    #[test]
    fn fabric_reads_the_version_manifest_module() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let path = common.join("versions/fab/fab.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "\u{feff}{\"id\":\"fab\"}").unwrap();
        let s = server("26.3", json!([{ "id": "net.fabricmc:fabric-loader:0.20.1", "type": "Fabric", "artifact": { "url": ART },
            "subModules": [{ "id": "fab", "type": "VersionManifest", "artifact": { "url": ART } }] }]));
        assert_eq!(load(&s, &common, dir.path()).unwrap()["id"], "fab");
    }

    #[test]
    fn old_forge_reads_version_json_from_the_jar_and_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("common");
        let jar = common.join("libraries/net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-universal.jar");
        std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(&jar).unwrap());
        w.start_file("version.json", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(br#"{ "id": "1.7.10-Forge", "mainClass": "x", "n": 13 }"#).unwrap();
        w.finish().unwrap();
        let s = server("1.7.10", json!([{ "id": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal", "type": "ForgeHosted", "artifact": { "url": ART } }]));
        let v = load(&s, &common, dir.path()).unwrap();
        assert_eq!(v["mainClass"], "x");
        let saved = std::fs::read_to_string(common.join("versions/1.7.10-Forge/1.7.10-Forge.json")).unwrap();
        assert_eq!(saved, "{\"id\":\"1.7.10-Forge\",\"mainClass\":\"x\",\"n\":13}\n");
    }

    #[test]
    fn errors_like_helios() {
        let dir = tempfile::tempdir().unwrap();
        let none = server("26.3", json!([{ "id": "g:a:1", "type": "Library", "artifact": { "url": ART } }]));
        assert_eq!(load(&none, dir.path(), dir.path()).unwrap_err(), "No mod loader found!");
        let no_manifest = server("26.3", json!([{ "id": "net.fabricmc:fabric-loader:0.20.1", "type": "Fabric", "artifact": { "url": ART } }]));
        assert_eq!(load(&no_manifest, dir.path(), dir.path()).unwrap_err(), "No mod loader version manifest module found!");
    }
}
```

- [ ] **Step 2: ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::loader 2>&1 | tail -5`
Expected: erro de compilação.

- [ ] **Step 3: implementar**

Em cima dos testes de `launch/loader.rs`:

```rust
//! JSON do carregador de mods (`DistributionIndexProcessor.loadModLoaderVersionJson` do helios): Fabric e Forge
//! novo leem o manifesto que a distribuição baixou; Forge antigo tira o `version.json` de dentro do jar e grava
//! uma cópia em `versions/<id>/<id>.json`.

use super::maven::{self, mc_version_at_least};
use crate::distro::files::local_path;
use crate::distro::Server;
use crate::download::safe_join;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;

pub(crate) const COMPLEX: &str = "Forge version is complex (changed).. launcher requires a patch.";

/// `isForgeGradle3`: 1.13+ sempre; antes, Forge depois de 14.23.5.2847.
pub fn is_forge_gradle3(mc: &str, forge_version: &str) -> Result<bool, String> {
    if mc_version_at_least("1.13", mc) {
        return Ok(true);
    }
    let Some(v) = forge_version.split('-').nth(1) else { return Err(COMPLEX.into()) };
    let parts: Vec<f64> = v.split('.').map(maven::number).collect();
    for (i, max) in [14.0, 23.0, 5.0, 2847.0].iter().enumerate() {
        // Parte que falta é `undefined` no JS: as duas comparações dão falso.
        let p = parts.get(i).copied().unwrap_or(f64::NAN);
        if p > *max {
            return Ok(true);
        }
        if p < *max {
            return Ok(false);
        }
    }
    Ok(false)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(server: &Server, common: &Path, game_dir: &Path) -> Result<Value, String> {
    let loader = server
        .modules
        .iter()
        .find(|m| matches!(m.kind.as_str(), "ForgeHosted" | "Forge" | "Fabric"))
        .ok_or("No mod loader found!")?;
    let version = maven::parts(&loader.id).and_then(|p| p.version).unwrap_or("");
    if loader.kind == "Fabric" || is_forge_gradle3(server.mc_version(), version)? {
        let manifest = loader
            .sub_modules
            .iter()
            .find(|m| m.kind == "VersionManifest")
            .ok_or("No mod loader version manifest module found!")?;
        let path = local_path(manifest, common, game_dir).ok_or("caminho inválido do manifesto do carregador")?;
        return read_json(&path);
    }
    let jar = local_path(loader, common, game_dir).ok_or("caminho inválido do Forge")?;
    let file = fs::File::open(&jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut text = String::new();
    zip.by_name("version.json")
        .map_err(|e| format!("{}: {e}", jar.display()))?
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", jar.display()))?;
    let data: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("version.json: {e}"))?;
    let id = data["id"].as_str().ok_or("version.json sem id")?;
    let out = safe_join(common, &format!("versions/{id}/{id}.json")).ok_or("id inválido no version.json do Forge")?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    // `writeJson` do fs-extra: JSON numa linha e uma quebra no fim.
    let body = serde_json::to_string(&data).map_err(|e| e.to_string())? + "\n";
    fs::write(&out, body).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(data)
}
```

- [ ] **Step 4: ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::loader 2>&1 | tail -3`
Expected: 4 passam.

- [ ] **Step 5: commit**

```bash
git add crates/launcher-core/src/launch
git commit -m "feat(core): JSON do carregador de mods como o helios" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: entradas, classpath e nativos

**Files:**
- Create: `crates/launcher-core/src/launch/classpath.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

O `Ctx` é o que todas as partes leem; ele nasce aqui com a função que o monta, e o `build` (Task 5) usa os dois.

- [ ] **Step 1: tipos e testes**

`launch/mod.rs` passa a ser (mantém o `pub mod` das tasks anteriores):

```rust
//! Comando do jogo para um servidor da distribuição: `ProcessBuilder.build()` da 5.x até antes do `spawn`.

pub mod classpath;
pub mod loader;
pub mod maven;
pub mod mods;

use crate::config::Config;
use crate::distro::{js_truthy, Server};
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};

/// O que o `build` precisa. `vac` grava o agente e o mod do VAC em `natives` e devolve os dois caminhos
/// (`vac::unpack` no app; falso nos testes).
pub struct Inputs<'a> {
    pub server: &'a Server,
    /// JSON da versão do Minecraft (`common/versions/<mc>/<mc>.json`).
    pub vanilla: &'a Value,
    /// JSON do carregador (`loader::load`).
    pub loader: &'a Value,
    /// Conta da config (`displayName`, `uuid`, `accessToken`, `type`).
    pub account: &'a Value,
    pub config: &'a Config,
    /// Chave do perfil (`config_key`).
    pub config_key: &'a str,
    pub common: &'a Path,
    pub game_dir: &'a Path,
    /// Pasta dos nativos desta abertura (`<temp>/WCNatives/<32 hex>`).
    pub natives: &'a Path,
    pub launcher_version: &'a str,
    /// `minecraft.icns` do app, só no macOS.
    pub dock_icon: &'a Path,
    /// Nome da Mojang (`windows`, `osx`, `linux`), arquitetura do Node (`x64`, `arm64`) e `os.release()`.
    pub os: &'a str,
    pub arch: &'a str,
    pub os_release: &'a str,
    pub vac: &'a dyn Fn(&Path) -> io::Result<Option<(PathBuf, PathBuf)>>,
}

/// O que a 4b passa ao processo.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

/// O que as partes leem da config e da conta, já resolvido.
struct Ctx<'a> {
    i: &'a Inputs<'a>,
    fabric: bool,
    liteloader: Option<PathBuf>,
    max_ram: String,
    width: Value,
    height: Value,
    fullscreen: bool,
    auto_connect: bool,
    name: String,
    uuid: String,
    token: Value,
    offline: bool,
    microsoft: bool,
    host: String,
    port: String,
}

/// `HeliosServer.parseAddress`: `host:porta` (porta inteira) ou só `host` com 25565.
fn address(server: &Server) -> Result<(String, String), String> {
    let a = server.raw["address"].as_str().unwrap_or_default();
    if !a.contains(':') {
        return Ok((a.to_string(), "25565".into()));
    }
    let pieces: Vec<&str> = a.split(':').collect();
    let port = maven::number(pieces[1]);
    if !port.is_finite() || port.fract() != 0.0 {
        return Err(format!("Malformed server address for {}. Port must be an integer!", server.id()));
    }
    Ok((pieces[0].to_string(), format!("{}", port as i64)))
}

/// Texto de um caminho como o Node escreve (no Windows os caminhos daqui já saem com `\`).
fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn separator(os: &str) -> &'static str {
    if os == "windows" { ";" } else { ":" }
}

impl<'a> Ctx<'a> {
    fn new(i: &'a Inputs<'a>, fabric: bool, liteloader: Option<PathBuf>) -> Result<Ctx<'a>, String> {
        let key = i.config_key;
        let v = i.config.value();
        let max_ram = v["javaConfig"][key]["maxRAM"]
            .as_str()
            .ok_or_else(|| format!("Sem memória configurada para {key}."))?
            .to_string();
        // `gameConfigFor`: sem a entrada da chave vale `settings.game` (a 5.x grava o padrão; aqui só lê).
        let game = v["gameConfig"].get(key).filter(|g| !g.is_null()).unwrap_or(&v["settings"]["game"]);
        let (host, port) = address(i.server)?;
        let kind = i.account["type"].as_str().unwrap_or_default();
        Ok(Ctx {
            i,
            fabric,
            liteloader,
            max_ram,
            width: game["resWidth"].clone(),
            height: game["resHeight"].clone(),
            fullscreen: js_truthy(&game["fullscreen"]),
            auto_connect: js_truthy(&v["settings"]["game"]["autoConnectServer"]),
            name: i.account["displayName"].as_str().unwrap_or_default().trim().to_string(),
            uuid: i.account["uuid"].as_str().unwrap_or_default().trim().to_string(),
            token: i.account["accessToken"].clone(),
            offline: kind == "offline",
            microsoft: kind == "microsoft",
            host,
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Distribution;
    use serde_json::json;

    fn server(address: &str) -> Server {
        Distribution::parse(json!({ "servers": [{ "id": "s", "minecraftVersion": "26.3", "address": address, "modules": [] }] })).unwrap().servers[0].clone()
    }

    #[test]
    fn address_like_helios() {
        assert_eq!(address(&server("a.b")).unwrap(), ("a.b".into(), "25565".into()));
        assert_eq!(address(&server("a.b:25570")).unwrap(), ("a.b".into(), "25570".into()));
        assert_eq!(address(&server("a.b:025570")).unwrap(), ("a.b".into(), "25570".into()), "Number() tira o zero");
        assert!(address(&server("a.b:x")).is_err());
        assert!(address(&server("a.b:1.5")).is_err());
    }
}
```

`crates/launcher-core/src/launch/classpath.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jar(path: &Path, entries: &[(&str, &str)]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            if name.ends_with('/') {
                w.add_directory(*name, o).unwrap();
            } else {
                w.start_file(*name, o).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
        }
        w.finish().unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn jar_suffix_is_cut_like_process_class_path_list() {
        assert_eq!(cut_after_jar("a/b.jar"), "a/b.jar");
        assert_eq!(cut_after_jar("a/b.jar.disabled"), "a/b.jar");
        assert_eq!(cut_after_jar("a/b.zip"), "a/b.zip");
    }

    #[test]
    fn put_keeps_the_first_position_and_the_last_value() {
        let mut v = vec![("a".to_string(), "1".to_string()), ("b".into(), "2".into())];
        put(&mut v, "a".into(), "3".into());
        put(&mut v, "c".into(), "4".into());
        assert_eq!(v, [("a".to_string(), "3".to_string()), ("b".into(), "2".into()), ("c".into(), "4".into())]);
    }

    #[test]
    fn old_natives_keep_folders_and_new_natives_flatten() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.jar");
        jar(&old, &[("META-INF/M", "m"), ("a.dll", "a"), ("sub/b.dll", "b"), ("c.txt", "c"), ("pasta/", ""), ("../fora.dll", "x")]);
        let out = dir.path().join("out-old");
        std::fs::create_dir_all(&out).unwrap();
        extract(&old, &out, &["META-INF/".into(), ".txt".into()], false).unwrap();
        // `sub/b.dll` não acha a pasta e fica de fora (a 5.x registra o erro e segue); a entrada de pasta é pulada;
        // `../fora.dll` não sai da pasta.
        assert_eq!(names(&out), ["a.dll"]);
        assert!(!dir.path().join("fora.dll").exists());

        let new = dir.path().join("new.jar");
        jar(&new, &[("META-INF/M", "m"), ("x/y/a.dll", "a"), ("b.dll.sha1", "h"), ("c.git", "g"), ("pasta/", "")]);
        let out = dir.path().join("out-new");
        std::fs::create_dir_all(&out).unwrap();
        extract(&new, &out, &["META-INF/".into(), ".git".into(), ".sha1".into()], true).unwrap();
        assert_eq!(names(&out), ["a.dll"]);
    }

    #[test]
    fn missing_jar_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(extract(&dir.path().join("nao.jar"), dir.path(), &[], true).is_err());
    }
}
```

- [ ] **Step 2: ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch 2>&1 | tail -5`
Expected: erro de compilação (`cut_after_jar`, `put`, `extract`). Avisos de `Ctx`/`text`/`separator` sem uso somem na Task 5; se o clippy reclamar de código morto antes disso, ponha `#[allow(dead_code)]` só em `Ctx`, `text` e `separator` nesta task e tire na Task 5.

- [ ] **Step 3: implementar**

Em cima dos testes de `launch/classpath.rs`:

```rust
//! Classpath e nativos (`classpathArg`, `_resolveMojangLibraries`, `_resolveServerLibraries`, `_nativesExtractDir`).

use super::maven::mc_version_at_least;
use super::{text, Ctx};
use crate::distro::files::local_path;
use crate::distro::Module;
use crate::download::safe_join;
use crate::mojang::rules::{library_artifact, library_compatible};
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Nome das bibliotecas de nativos do 1.19+: `grupo:artefato:versão:natives-<so>[-<arch>]`.
static NATIVES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r".+:natives-([^-]+)(?:-(.+))?").expect("regex"));

/// Objeto do JS com chave repetida: o valor muda e a posição fica a da primeira vez.
pub(super) fn put(list: &mut Vec<(String, String)>, key: String, value: String) {
    match list.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key, value)),
    }
}

/// `_processClassPathList`: o que vem depois do primeiro `.jar` sai.
pub(super) fn cut_after_jar(s: &str) -> String {
    match s.find(".jar") {
        Some(i) if i + 4 != s.len() => s[..i + 4].to_string(),
        _ => s.to_string(),
    }
}

/// Extrai os nativos de um jar, sem as entradas de pasta. `flat` (1.19+): tira o caminho do nome. Erro de gravação
/// é ignorado, como o `catch` da 5.x; nome que sairia da pasta é pulado.
pub(super) fn extract(jar: &Path, dir: &Path, exclude: &[String], flat: bool) -> Result<(), String> {
    let file = fs::File::open(jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", jar.display()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("{}: {e}", jar.display()))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
        if exclude.iter().any(|x| name.contains(x.as_str())) {
            continue;
        }
        let rel = if flat { name.rsplit('/').next().unwrap_or(&name) } else { name.as_str() };
        let Some(to) = safe_join(dir, rel) else { continue };
        let mut data = Vec::new();
        if entry.read_to_end(&mut data).is_ok() {
            let _ = fs::write(&to, data);
        }
    }
    Ok(())
}

fn excludes(lib: &Value, default: &[&str]) -> Vec<String> {
    match lib.get("extract").filter(|e| !e.is_null()) {
        Some(e) => e["exclude"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
        None => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn artifact_path(lib_dir: &Path, artifact: &Value, name: &str) -> Result<PathBuf, String> {
    let rel = artifact["path"].as_str().ok_or_else(|| format!("biblioteca sem caminho: {name}"))?;
    safe_join(lib_dir, rel).ok_or_else(|| format!("caminho inválido da biblioteca {name}"))
}

/// Strings de `arguments.jvm` que a 5.x vê aqui: as do JSON da versão e, no 1.13+, as do carregador (ela junta as
/// duas listas antes).
fn jvm_strings<'a>(c: &'a Ctx) -> impl Iterator<Item = &'a str> {
    let vanilla = c.i.vanilla.pointer("/arguments/jvm").and_then(Value::as_array).into_iter().flatten();
    let loader = c.i.loader.pointer("/arguments/jvm").and_then(Value::as_array).into_iter().flatten();
    let modern = mc_version_at_least("1.13", c.i.server.mc_version());
    vanilla.chain(loader.filter(move |_| modern)).filter_map(Value::as_str)
}

/// `_nativesExtractDir`: o 26+ aponta `java.library.path` para `<nativos>/java`, com `jna`, `lwjgl` e `netty` ao lado.
fn natives_dir(c: &Ctx) -> Result<PathBuf, String> {
    let mk = |p: &Path| fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()));
    if !jvm_strings(c).any(|s| s.contains("${natives_directory}/java")) {
        mk(c.i.natives)?;
        return Ok(c.i.natives.to_path_buf());
    }
    for sub in ["java", "jna", "lwjgl", "netty"] {
        mk(&c.i.natives.join(sub))?;
    }
    Ok(c.i.natives.join("java"))
}

fn mojang_libs(c: &Ctx) -> Result<Vec<(String, String)>, String> {
    let lib_dir = c.i.common.join("libraries");
    let dir = natives_dir(c)?;
    let mut libs = Vec::new();
    for lib in c.i.vanilla["libraries"].as_array().into_iter().flatten() {
        if !library_compatible(lib, c.i.os) {
            continue;
        }
        let name = lib["name"].as_str().unwrap_or_default();
        if lib.get("natives").is_some_and(|n| !n.is_null()) {
            let artifact = library_artifact(lib, c.i.os, c.i.arch).ok_or_else(|| format!("biblioteca nativa sem arquivo para este sistema: {name}"))?;
            extract(&artifact_path(&lib_dir, artifact, name)?, &dir, &excludes(lib, &["META-INF/"]), false)?;
        } else if name.contains("natives-") {
            // Fora do formato a 5.x quebra; aqui a biblioteca é pulada.
            let Some(cap) = NATIVES.captures(name) else { continue };
            if cap.get(2).map_or("x64", |m| m.as_str()) != c.i.arch {
                continue;
            }
            let jar = artifact_path(&lib_dir, &lib["downloads"]["artifact"], name)?;
            extract(&jar, &dir, &excludes(lib, &["META-INF/", ".git", ".sha1"]), true)?;
        } else {
            let path = artifact_path(&lib_dir, &lib["downloads"]["artifact"], name)?;
            let key = name.rfind(':').map_or("", |i| &name[..i]).to_string();
            put(&mut libs, key, text(&path));
        }
    }
    Ok(libs)
}

fn module_path(c: &Ctx, m: &Module) -> Result<String, String> {
    local_path(m, c.i.common, c.i.game_dir).map(|p| text(&p)).ok_or_else(|| format!("caminho inválido do módulo {}", m.id))
}

/// `_resolveModuleLibraries`: bibliotecas (com `classpath`) dos submódulos, em profundidade.
fn module_libs(c: &Ctx, m: &Module, libs: &mut Vec<(String, String)>) -> Result<(), String> {
    for sm in &m.sub_modules {
        if sm.kind == "Library" && sm.classpath {
            put(libs, sm.versionless_id.clone(), module_path(c, sm)?);
        }
        module_libs(c, sm, libs)?;
    }
    Ok(())
}

/// `_resolveServerLibraries`. A 5.x também procura `mods.sub_modules`, que nunca existe num array: as bibliotecas
/// dos mods não entram, e aqui também não.
fn server_libs(c: &Ctx) -> Result<Vec<(String, String)>, String> {
    let mut libs = Vec::new();
    for m in &c.i.server.modules {
        if matches!(m.kind.as_str(), "ForgeHosted" | "Fabric" | "Library") {
            put(&mut libs, m.versionless_id.clone(), module_path(c, m)?);
            module_libs(c, m, &mut libs)?;
        }
    }
    Ok(libs)
}

/// `classpathArg`: jar da versão (antes do 1.17 ou com Fabric), LiteLoader, bibliotecas da Mojang com as do servidor
/// por cima (mesmo id fica na posição da Mojang).
pub(super) fn classpath(c: &Ctx) -> Result<Vec<String>, String> {
    let mut cp = Vec::new();
    if !mc_version_at_least("1.17", c.i.server.mc_version()) || c.fabric {
        let id = c.i.vanilla["id"].as_str().unwrap_or("undefined");
        let jar = safe_join(c.i.common, &format!("versions/{id}/{id}.jar")).ok_or("id inválido no JSON da versão")?;
        cp.push(text(&jar));
    }
    if let Some(ll) = &c.liteloader {
        cp.push(text(ll));
    }
    let mut libs = mojang_libs(c)?;
    for (k, v) in server_libs(c)? {
        put(&mut libs, k, v);
    }
    cp.extend(libs.into_iter().map(|(_, p)| p));
    Ok(cp.iter().map(|s| cut_after_jar(s)).collect())
}
```

- [ ] **Step 4: ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch 2>&1 | tail -3`
Expected: todos os de `launch` passam.

- [ ] **Step 5: commit**

```bash
git add crates/launcher-core/src/launch
git commit -m "feat(core): classpath e nativos do jogo como o ProcessBuilder" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: argumentos, VAC e `build`

**Files:**
- Create: `crates/launcher-core/src/launch/args.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`, `crates/launcher-core/src/vac.rs`

- [ ] **Step 1: testes**

Em `launch/mod.rs`, acrescente `pub mod args;` (em ordem alfabética com os outros).

`crates/launcher-core/src/launch/args.rs`, só os testes:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rules_like_construct_jvm_arguments_113() {
        let r = |rules: Value, fullscreen: bool| apply_rules(rules.as_array().unwrap(), json!("v"), "windows", "10.0.26300", fullscreen);
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows" } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "osx" } }]), false), None);
        assert_eq!(r(json!([{ "action": "disallow", "os": { "name": "linux" } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "^10\\." } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "^6\\." } }]), false), None);
        assert_eq!(r(json!([{ "action": "allow", "os": { "name": "windows", "version": "(" } }]), false), None, "regex inválida não casa");
        assert_eq!(r(json!([{ "action": "allow", "os": { "arch": "x86" } }]), false), None, "sem nome o allow não conta");
        assert_eq!(r(json!([{ "action": "allow", "features": { "is_demo_user": true } }]), false), None);
        assert_eq!(r(json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), false), Some(json!("v")));
        assert_eq!(r(json!([{ "action": "allow", "features": { "has_custom_resolution": true } }]), true), Some(json!(["--fullscreen", "true"])));
        assert_eq!(r(json!([{ "action": "allow" }]), false), None, "regra sem os nem features não conta");
    }

    #[test]
    fn requires_absolute_like_forge() {
        assert!(!requires_absolute("1.7.10-Forge10.13.4.1614-1.7.10"), "1.9 ou antes");
        assert!(requires_absolute("1.12.2-forge-14.23.3.2655"));
        assert!(!requires_absolute("1.12.2-forge-14.23.3.2654"));
        assert!(requires_absolute("1.12.2-forge-14.23.5.2847"));
        assert!(requires_absolute("1.12.2-forge"), "sem versão: o catch da 5.x vale como verdade");
        assert!(lte_minor("1.7.10-x", 9.0));
        assert!(!lte_minor("1.12.2-x", 9.0));
        assert!(!lte_minor("semponto", 9.0), "NaN <= 9 é falso");
    }

    #[test]
    fn env_vars_with_jvm_options_are_blocked() {
        assert!(crate::launch::blocked_env("JAVA_TOOL_OPTIONS"));
        assert!(crate::launch::blocked_env("_java_options"));
        assert!(crate::launch::blocked_env("JDK_JAVA_OPTIONS"));
        assert!(!crate::launch::blocked_env("JAVA_HOME"));
    }

    #[test]
    fn os_release_has_three_parts_on_windows() {
        let r = crate::launch::os_release();
        if cfg!(windows) {
            assert_eq!(r.split('.').count(), 3, "{r}");
        }
    }
}
```

Em `vac.rs`, no `mod tests` que já existe, acrescente:

```rust
    #[test]
    fn split_writes_agent_and_mod() {
        let dir = tempfile::tempdir().unwrap();
        let mut plain = vec![0, 0, 0, 2];
        plain.extend_from_slice(b"AGmod");
        let n = std::cell::Cell::new(0);
        let name = || {
            n.set(n.get() + 1);
            format!("n{}", n.get())
        };
        let (agent, m) = split(&plain, &dir.path().join("x"), &name).unwrap();
        assert_eq!(std::fs::read(&agent).unwrap(), b"AG");
        assert_eq!(std::fs::read(&m).unwrap(), b"mod");
        assert_eq!(agent.file_name().unwrap(), "n1.jar");
        assert!(split(&[0, 0, 0, 9, 1], dir.path(), &name).is_err(), "menor que o tamanho declarado");
        assert!(split(&[0, 0], dir.path(), &name).is_err());
    }

    #[test]
    fn unpack_without_bundle_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unpack(&dir.path().join("vac.bin"), dir.path()).unwrap(), None);
    }
```

- [ ] **Step 2: ver falhar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch vac 2>&1 | tail -5`
Expected: erro de compilação.

- [ ] **Step 3: implementar**

Em cima dos testes de `launch/args.rs`:

```rust
//! Argumentos da JVM e do jogo (`_constructJVMArguments113`, `_constructJVMArguments112`, `_resolveForgeArgs`,
//! `constructModList`, `constructJSONModList`, `fixedJvmOptions`).

use super::classpath::classpath;
use super::maven::{self, js_string, mc_version_at_least};
use super::{separator, text, Ctx};
use crate::distro::files::local_path;
use crate::distro::Module;
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// `argDiscovery` da 5.x: `$`, chaves opcionais e tudo até a última `}`.
static DISCOVERY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{*(.*)\}").expect("regex"));

/// Flags do Java 25 em diante, fixas no launcher.
const JAVA_25: [&str; 3] = ["-XX:+UseCompactObjectHeaders", "-XX:+DisableAttachMechanism", "-XX:-EnableDynamicAgentLoading"];

fn io(p: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", p.display())
}

/// Regras de um argumento do JSON da versão. `Some(valor)` se todas contam; o valor muda para `--fullscreen true`
/// quando a regra é de resolução e o perfil está em tela cheia. `os.version` é conferido contra `os.release()`.
pub(super) fn apply_rules(rules: &[Value], mut value: Value, os: &str, release: &str, fullscreen: bool) -> Option<Value> {
    let mut checksum = 0;
    for rule in rules {
        let action = rule["action"].as_str();
        if let Some(o) = rule.get("os").filter(|o| !o.is_null()) {
            let version_ok = match o.get("version").filter(|v| !v.is_null()) {
                None => true,
                Some(v) => v.as_str().and_then(|p| Regex::new(p).ok()).is_some_and(|r| r.is_match(release)),
            };
            if o["name"].as_str() == Some(os) && version_ok {
                if action == Some("allow") {
                    checksum += 1;
                }
            } else if action == Some("disallow") {
                checksum += 1;
            }
        } else if let Some(f) = rule.get("features").filter(|f| !f.is_null()) {
            if f["has_custom_resolution"] == json!(true) {
                if fullscreen {
                    value = json!(["--fullscreen", "true"]);
                }
                checksum += 1;
            }
        }
    }
    (checksum == rules.len()).then_some(value)
}

/// `Number(id.split('-')[0].split('.')[1]) <= v`.
pub(super) fn lte_minor(id: &str, v: f64) -> bool {
    let minor = id.split('-').next().unwrap_or_default().split('.').nth(1);
    minor.map_or(f64::NAN, maven::number) <= v
}

/// `_requiresAbsolute`: Forge que pede `absolute:` no `repositoryRoot` da lista de mods.
pub(super) fn requires_absolute(id: &str) -> bool {
    if lte_minor(id, 9.0) {
        return false;
    }
    let Some(ver) = id.split('-').nth(2) else { return true };
    let min = [14.0, 23.0, 3.0, 2655.0];
    for (i, p) in ver.split('.').enumerate() {
        let parsed = maven::parse_int(p).unwrap_or(f64::NAN);
        let m = min.get(i).copied().unwrap_or(f64::NAN);
        if parsed < m {
            return false;
        }
        if parsed > m {
            return true;
        }
    }
    true
}

/// `fixedJvmOptions`: flags do Java 25, apaga o `sentinel` da pasta do jogo e põe o VAC na pasta dos nativos.
fn fixed(c: &Ctx) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = if c.i.server.java.suggested_major >= 25 { JAVA_25.map(String::from).to_vec() } else { Vec::new() };
    let sentinel = c.i.game_dir.join("sentinel");
    match fs::symlink_metadata(&sentinel) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&sentinel).map_err(io(&sentinel))?,
        Ok(_) => fs::remove_file(&sentinel).map_err(io(&sentinel))?,
        Err(_) => {}
    }
    if let Some((agent, m)) = (c.i.vac)(c.i.natives).map_err(|e| format!("VAC: {e}"))? {
        out.push(format!("-javaagent:{}", text(&agent)));
        out.push(format!("-Dfabric.addMods={}", text(&m)));
    }
    Ok(out)
}

fn memory_and_dock(c: &Ctx, out: &mut Vec<String>) {
    if c.i.os == "osx" {
        out.push("-Xdock:name=Oblyvium".into());
        out.push(format!("-Xdock:icon={}", text(c.i.dock_icon)));
    }
    out.push(format!("-Xmx{}", c.max_ram));
    out.push(format!("-Xms{}", c.max_ram));
}

/// `_processAutoConnectArg`.
fn auto_connect(c: &Ctx, out: &mut Vec<Value>) {
    if !c.auto_connect {
        return;
    }
    if mc_version_at_least("1.20", c.i.server.mc_version()) {
        out.push(json!("--quickPlayMultiplayer"));
        out.push(json!(format!("{}:{}", c.host, c.port)));
    } else {
        out.push(json!("--server"));
        out.push(json!(c.host));
        out.push(json!("--port"));
        out.push(json!(c.port));
    }
}

/// Valor de um `${...}` do 1.13+. `None` deixa o argumento como está.
fn modern_value(c: &Ctx, arg: &str, start: usize, end: usize, id: &str) -> Result<Option<Value>, String> {
    let replace = |with: &str| Some(json!(format!("{}{}{}", &arg[..start], with, &arg[end..])));
    let v = match id {
        "auth_player_name" => Some(json!(c.name)),
        "version_name" => Some(json!(c.i.server.id())),
        "game_directory" => Some(json!(text(c.i.game_dir))),
        "assets_root" => Some(json!(text(&c.i.common.join("assets")))),
        "assets_index_name" => Some(c.i.vanilla["assets"].clone()),
        "auth_uuid" => Some(json!(c.uuid)),
        "auth_access_token" => Some(c.token.clone()),
        "user_type" => Some(json!(if c.microsoft { "msa" } else { "mojang" })),
        "version_type" => Some(c.i.vanilla["type"].clone()),
        "resolution_width" => Some(c.width.clone()),
        "resolution_height" => Some(c.height.clone()),
        "natives_directory" => replace(&text(c.i.natives)),
        "launcher_name" => replace("Oblyvium-Launcher"),
        "launcher_version" => replace(c.i.launcher_version),
        "classpath" => Some(json!(classpath(c)?.join(separator(c.i.os)))),
        _ => None,
    };
    // `val != null`: valor ausente (`undefined`) deixa o argumento como está.
    Ok(v.filter(|v| !v.is_null()))
}

/// `_constructJVMArguments113`.
pub(super) fn modern(c: &Ctx) -> Result<Vec<String>, String> {
    let mut args: Vec<Value> = c.i.vanilla.pointer("/arguments/jvm").and_then(Value::as_array).cloned().ok_or("o JSON da versão não tem arguments.jvm")?;
    if let Some(jvm) = c.i.loader.pointer("/arguments/jvm").and_then(Value::as_array) {
        let lib = text(&c.i.common.join("libraries"));
        let id = c.i.loader["id"].as_str().unwrap_or("undefined");
        for a in jvm {
            let s = a.as_str().ok_or("argumento da JVM do carregador fora do formato")?;
            args.push(json!(s.replace("${library_directory}", &lib).replace("${classpath_separator}", separator(c.i.os)).replace("${version_name}", id)));
        }
    }
    let mut head = Vec::new();
    memory_and_dock(c, &mut head);
    head.extend(fixed(c)?);
    args.extend(head.into_iter().map(Value::String));
    args.push(c.i.loader.get("mainClass").cloned().unwrap_or(Value::Null));
    args.extend(c.i.vanilla.pointer("/arguments/game").and_then(Value::as_array).cloned().unwrap_or_default());

    let mut i = 0;
    while i < args.len() {
        let rules = match &args[i] {
            Value::Object(o) => o.get("rules").filter(|r| !r.is_null()).map(|r| r.as_array().cloned().unwrap_or_default()),
            _ => None,
        };
        if let Some(rules) = rules {
            let value = args[i]["value"].clone();
            match apply_rules(&rules, value, c.i.os, c.i.os_release, c.fullscreen) {
                Some(Value::String(s)) => args[i] = Value::String(s),
                Some(Value::Array(list)) => {
                    args.splice(i..=i, list);
                }
                // A 5.x entra em laço ou quebra com outro tipo; aqui o argumento some.
                Some(_) | None => {
                    args[i] = Value::Null;
                    i += 1;
                }
            }
            // Casou: o valor novo é conferido de novo na mesma posição (o `i--` da 5.x).
            continue;
        }
        if let Value::String(s) = &args[i] {
            if let Some(cap) = DISCOVERY.captures(s) {
                let m = cap.get(0).expect("match");
                let id = cap[1].to_string();
                let (s, start, end) = (s.clone(), m.start(), m.end());
                if let Some(v) = modern_value(c, &s, start, end, &id)? {
                    args[i] = v;
                }
            }
        }
        i += 1;
    }

    auto_connect(c, &mut args);
    match c.i.loader.pointer("/arguments/game") {
        Some(Value::Array(list)) => args.extend(list.iter().cloned()),
        Some(other) => args.push(other.clone()),
        None => {}
    }
    Ok(args.iter().filter(|a| !a.is_null()).map(js_string).collect())
}

/// `_resolveForgeArgs`.
fn forge_args(c: &Ctx) -> Result<Vec<String>, String> {
    let line = c.i.loader["minecraftArguments"].as_str().ok_or("o JSON do Forge não tem minecraftArguments")?;
    let mut out: Vec<Value> = Vec::new();
    for a in line.split(' ') {
        let v = DISCOVERY.captures(a).and_then(|cap| match &cap[1] {
            "auth_player_name" => Some(json!(c.name)),
            "version_name" => Some(json!(c.i.server.id())),
            "game_directory" => Some(json!(text(c.i.game_dir))),
            "assets_root" => Some(json!(text(&c.i.common.join("assets")))),
            "assets_index_name" => Some(c.i.vanilla["assets"].clone()),
            "auth_uuid" => Some(json!(if c.offline { "N/A".to_string() } else { c.uuid.clone() })),
            "auth_access_token" => Some(c.token.clone()),
            "user_type" => Some(json!(if c.microsoft { "msa" } else { "mojang" })),
            "user_properties" => Some(json!("{}")),
            "version_type" => Some(c.i.vanilla["type"].clone()),
            _ => None,
        });
        out.push(v.filter(|v| !v.is_null()).unwrap_or_else(|| json!(a)));
    }
    auto_connect(c, &mut out);
    if c.fullscreen {
        out.push(json!("--fullscreen"));
        out.push(json!(true));
    } else {
        out.push(json!("--width"));
        out.push(c.width.clone());
        out.push(json!("--height"));
        out.push(c.height.clone());
    }
    out.push(json!("--modListFile"));
    let id = c.i.loader["id"].as_str().unwrap_or_default();
    out.push(json!(if lte_minor(id, 9.0) { "forgeModList.json".to_string() } else { format!("absolute:{}", text(&c.i.game_dir.join("forgeModList.json"))) }));
    let mut out: Vec<String> = out.iter().map(js_string).collect();
    if c.liteloader.is_some() {
        out.push("--modRepo".into());
        out.push(text(&c.i.game_dir.join("liteloaderModList.json")));
        out.insert(0, "com.mumfrey.liteloader.launch.LiteLoaderTweaker".into());
        out.insert(0, "--tweakClass".into());
    }
    Ok(out)
}

/// `_constructJVMArguments112`.
pub(super) fn legacy(c: &Ctx) -> Result<Vec<String>, String> {
    let mut args = vec!["-cp".to_string(), classpath(c)?.join(separator(c.i.os))];
    memory_and_dock(c, &mut args);
    args.extend(fixed(c)?);
    args.push(format!("-Djava.library.path={}", text(c.i.natives)));
    args.push(c.i.loader["mainClass"].as_str().unwrap_or("undefined").to_string());
    args.extend(forge_args(c)?);
    Ok(args)
}

/// `constructJSONModList` (antes do 1.13): `forgeModList.json` ou `liteloaderModList.json` na pasta do jogo.
pub(super) fn json_mod_list(c: &Ctx, forge: bool, mods: &[&Module]) -> Result<(), String> {
    let id = c.i.loader["id"].as_str().unwrap_or_default();
    let prefix = if forge && requires_absolute(id) { "absolute:" } else { "" };
    let ids: Vec<String> = mods.iter().map(|m| if forge { maven::extensionless(&m.id) } else { maven::full(&m.id) }).collect();
    let list = json!({ "repositoryRoot": format!("{prefix}{}", text(&c.i.common.join("modstore"))), "modRef": ids });
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b"    "));
    serde::Serialize::serialize(&list, &mut ser).map_err(|e| e.to_string())?;
    let file = c.i.game_dir.join(if forge { "forgeModList.json" } else { "liteloaderModList.json" });
    fs::write(&file, buf).map_err(io(&file))
}

/// `constructModList` (1.13+): `forgeMods.list` com os caminhos (Fabric) ou os ids (Forge).
pub(super) fn mod_list(c: &Ctx, mods: &[&Module]) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for m in mods {
        lines.push(if c.fabric {
            text(&local_path(m, c.i.common, c.i.game_dir).ok_or_else(|| format!("caminho inválido do mod {}", m.id))?)
        } else {
            maven::extensionless(&m.id)
        });
    }
    let buf = lines.join("\n");
    if buf.is_empty() {
        return Ok(Vec::new());
    }
    let file = c.i.game_dir.join("forgeMods.list");
    fs::write(&file, buf).map_err(io(&file))?;
    Ok(if c.fabric {
        vec!["--fabric.addMods".into(), format!("@{}", text(&file))]
    } else {
        vec!["--fml.mavenRoots".into(), text(&Path::new("..").join("..").join("common").join("modstore")), "--fml.modLists".into(), text(&file)]
    })
}
```

Em `launch/mod.rs`, depois do `impl<'a> Ctx<'a>` (tire os `#[allow(dead_code)]` da Task 4, se pôs):

```rust
/// Variáveis de onde a JVM lê opções extras: a 4b tira do ambiente do jogo (`launchEnv` da 5.x).
pub fn blocked_env(key: &str) -> bool {
    ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"].iter().any(|k| k.eq_ignore_ascii_case(key))
}

/// `os.release()` do Node: no Windows `maior.menor.build` (RtlGetVersion, como a libuv); fora dele o `uname -r`.
#[cfg(windows)]
pub fn os_release() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut v = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
    // SAFETY: v tem o tamanho declarado em `size`; RtlGetVersion só preenche a estrutura.
    if unsafe { RtlGetVersion(&mut v) } != 0 {
        return String::new();
    }
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

#[cfg(not(windows))]
pub fn os_release() -> String {
    sysinfo::System::kernel_version().unwrap_or_default()
}

/// `ProcessBuilder.build()` até antes do `spawn`: grava as listas de mods, extrai os nativos, põe o VAC, apaga o
/// `sentinel` e devolve o comando. O Java tem que estar dentro de `runtime` da pasta de dados.
pub fn build(i: &Inputs) -> Result<Command, String> {
    std::fs::create_dir_all(i.game_dir).map_err(|e| format!("{}: {e}", i.game_dir.display()))?;
    let key = i.config_key;
    let cfg = i.config.mod_configuration(key).ok_or_else(|| format!("Sem configuração de mods para {key}."))?;
    let liteloader = mods::liteloader(i.server, cfg, i.common, i.game_dir);
    let fabric = i.server.modules.iter().any(|m| m.kind == "Fabric");
    let mut enabled = mods::Enabled::default();
    mods::resolve(cfg, &i.server.modules, &mut enabled);
    let c = Ctx::new(i, fabric, liteloader)?;

    let modern = maven::mc_version_at_least("1.13", i.server.mc_version());
    if !modern {
        args::json_mod_list(&c, true, &enabled.forge)?;
        if c.liteloader.is_some() {
            args::json_mod_list(&c, false, &enabled.lite)?;
        }
    }
    let mut list = if modern { args::modern(&c)? } else { args::legacy(&c)? };
    if modern {
        list.extend(args::mod_list(&c, &enabled.forge)?);
    }
    let java = i.config.java_executable(key).filter(|j| i.config.is_managed_java(j)).ok_or("Java fora do runtime do launcher.")?;
    Ok(Command { program: java.to_string(), args: list, cwd: i.game_dir.to_path_buf() })
}
```

O `uberModArr` da 5.x (mods Forge mais LiteMods) só serve para o classpath, que não usa a lista (ver `server_libs`); por isso `modern` e `legacy` não recebem os mods.

Em `vac.rs`, depois de `open_bundle` (as duas versões), acrescente:

```rust
/// Grava o agente (`u32` grande-endian com o tamanho, depois os bytes) e o mod (o resto) em `dir`.
fn split(plain: &[u8], dir: &std::path::Path, name: &dyn Fn() -> String) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let bad = || std::io::Error::other("vac.bin menor que o tamanho que declara");
    let len = u32::from_be_bytes(plain.get(..4).ok_or_else(bad)?.try_into().map_err(|_| bad())?) as usize;
    let agent_bytes = plain.get(4..4 + len).ok_or_else(bad)?;
    std::fs::create_dir_all(dir)?;
    let agent = dir.join(format!("{}.jar", name()));
    let module = dir.join(format!("{}.jar", name()));
    std::fs::write(&agent, agent_bytes)?;
    std::fs::write(&module, &plain[4 + len..])?;
    Ok((agent, module))
}

fn random_name() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 8];
    // Sem fonte de aleatório o nome repete, e o arquivo só é sobrescrito na mesma pasta temporária.
    let _ = ring::rand::SystemRandom::new().fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `unpackVac` da 5.x: agente e mod do `vac.bin` em `dir` com nomes aleatórios. `None` sem o módulo ou sem o
/// arquivo (o jogo abre sem o VAC, como na 5.x).
pub fn unpack(bundle: &std::path::Path, dir: &std::path::Path) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    if !available() || !bundle.exists() {
        return Ok(None);
    }
    let mut plain = open_bundle(&std::fs::read(bundle)?).ok_or_else(|| std::io::Error::other("vac.bin inválido"))?;
    let out = split(&plain, dir, &random_name);
    plain.fill(0);
    out.map(Some)
}
```

Se o clippy reclamar que `split` e `random_name` não são usados quando o build não tem o VAC (`cfg(not(vac_native))`), deixe como está: `unpack` usa os dois nos dois casos.

- [ ] **Step 4: ver passar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch vac 2>&1 | tail -3`
Expected: todos passam.

- [ ] **Step 5: commit**

```bash
git add crates/launcher-core/src/launch crates/launcher-core/src/vac.rs
git commit -m "feat(core): argumentos do jogo, VAC na pasta dos nativos e build do comando" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: teste dourado contra a 5.x

**Files:**
- Create: `crates/launcher-core/src/launch/golden.rs`
- Modify: `crates/launcher-core/src/launch/mod.rs`

- [ ] **Step 1: o teste**

Em `launch/mod.rs`, acrescente:

```rust
#[cfg(test)]
mod golden;
```

`crates/launcher-core/src/launch/golden.rs`:

```rust
//! Teste dourado: o `build` tem que dar o mesmo que o `ProcessBuilder` da 5.x deu em `tests/golden/esperado`
//! (gerado por `tests/golden/gerar.cjs`). Mais o formato do macOS, que a 5.x só roda no Mac.

use super::*;
use crate::config::profiles::config_key;
use crate::config::test_config;
use crate::distro::Distribution;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

fn read(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

/// Monta os arquivos do caso em `data`, como o `montar` do gerar.cjs.
fn layout(data: &Path, case: &Value) {
    for (rel, name) in case["manifestos"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(golden().join("manifestos").join(name.as_str().unwrap()), &to).unwrap();
    }
    for (rel, model) in case["zips"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        let stem = to.file_stem().unwrap().to_string_lossy().into_owned();
        let mut w = zip::ZipWriter::new(fs::File::create(&to).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (entry, body) in case["modelos"][model.as_str().unwrap()].as_object().unwrap() {
            let entry = entry.replace("{jar}", &stem);
            if entry.ends_with('/') {
                w.add_directory(entry, o).unwrap();
            } else {
                w.start_file(entry, o).unwrap();
                w.write_all(body.as_str().unwrap().replace("{jar}", &stem).as_bytes()).unwrap();
            }
        }
        w.finish().unwrap();
    }
    for (rel, body) in case["arquivos"].as_object().into_iter().flatten() {
        let to = data.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, body.as_str().unwrap()).unwrap();
    }
}

/// Lista recursiva como o `listar` do gerar.cjs: pasta termina em `\`, tudo em ordem.
fn listing(dir: &Path, base: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
        if e.file_type().unwrap().is_dir() {
            out.push(format!("{rel}\\"));
            out.extend(listing(&p, base));
        } else {
            out.push(rel);
        }
    }
    out.sort();
    out
}

struct Run {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    game_dir: PathBuf,
    natives: PathBuf,
    result: Result<Command, String>,
}

/// Roda o `build` de um caso. `os`/`release` mudam só no teste do macOS.
fn run(case: &Value, os: &str, release: &str) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let data = root.join("dados");
    let common = data.join("common");
    layout(&data, case);
    let id = case["servidor"]["id"].as_str().unwrap().to_string();
    let distro = Distribution::parse(json!({ "version": "1.0.0", "servers": [case["servidor"]] })).unwrap();
    let server = distro.server(&id).unwrap();
    let profile = case["perfil"].as_str().unwrap_or("padrao");
    let key = config_key(&id, profile);
    let game_dir = crate::instance::game_dir(&data, profile, &id).unwrap();
    let java = data.join("runtime").join("x64").join("jdk").join("bin").join("javaw.exe");
    let cfg = &case["config"];
    let mut value = json!({
        "settings": { "game": { "autoConnectServer": cfg["autoConnect"] }, "launcher": { "dataDirectory": text(&data) } },
        "javaConfig": {}, "gameConfig": {},
        "modConfigurations": [{ "id": key, "mods": cfg["mods"] }]
    });
    value["javaConfig"][&key] = json!({ "maxRAM": cfg["maxRAM"], "executable": text(&java) });
    value["gameConfig"][&key] = cfg["game"].clone();
    let config = test_config(value);
    let mc = server.mc_version().to_string();
    let vanilla = read(&common.join("versions").join(&mc).join(format!("{mc}.json")));
    let loader = loader::load(server, &common, &game_dir).unwrap();
    let natives = root.join("WCNatives").join("0".repeat(32));
    let vac_on = case["vac"].as_bool().unwrap();
    let vac = move |d: &Path| -> io::Result<Option<(PathBuf, PathBuf)>> {
        if !vac_on {
            return Ok(None);
        }
        fs::create_dir_all(d)?;
        let (a, m) = (d.join("vac-agente.jar"), d.join("vac-mod.jar"));
        fs::write(&a, "a")?;
        fs::write(&m, "m")?;
        Ok(Some((a, m)))
    };
    let inputs = Inputs {
        server,
        vanilla: &vanilla,
        loader: &loader,
        account: &case["conta"],
        config: &config,
        config_key: &key,
        common: &common,
        game_dir: &game_dir,
        natives: &natives,
        launcher_version: case["launcherVersion"].as_str().unwrap(),
        dock_icon: Path::new("/app/minecraft.icns"),
        os,
        arch: "x64",
        os_release: release,
        vac: &vac,
    };
    let result = build(&inputs);
    Run { _tmp: tmp, root, data, game_dir, natives, result }
}

#[cfg(windows)]
#[test]
fn golden_arguments_match_the_5x() {
    let mut names: Vec<String> = fs::read_dir(golden().join("casos"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 4, "{names:?}");
    for name in names {
        let case = read(&golden().join("casos").join(&name));
        let want = read(&golden().join("esperado").join(&name));
        let r = run(&case, "windows", want["osRelease"].as_str().unwrap());
        let cmd = r.result.as_ref().unwrap_or_else(|e| panic!("{name}: {e}"));
        let raiz = text(&r.root);
        let escaped = serde_json::to_string(&raiz).unwrap();
        let escaped = &escaped[1..escaped.len() - 1];
        let swap = |s: &str| s.replace(&raiz, "<RAIZ>").replace(escaped, "<RAIZ>");
        let file = |p: PathBuf| fs::read_to_string(p).ok().map(|s| swap(&s));
        let versions = r.data.join("common").join("versions");
        let from_case: Vec<String> = case["manifestos"].as_object().unwrap().keys().map(|k| k.replace('/', "\\")).collect();
        let mut written = serde_json::Map::new();
        for rel in listing(&versions, &versions) {
            if rel.ends_with(".json") && !from_case.contains(&format!("common\\versions\\{rel}")) {
                written.insert(rel.clone(), json!(file(versions.join(&rel))));
            }
        }
        let got = json!({
            "osRelease": want["osRelease"],
            "program": swap(&cmd.program),
            "cwd": swap(&text(&cmd.cwd)),
            "args": cmd.args.iter().map(|a| swap(a)).collect::<Vec<_>>(),
            "nativos": listing(&r.natives, &r.natives),
            "arquivos": {
                "forgeMods.list": file(r.game_dir.join("forgeMods.list")),
                "forgeModList.json": file(r.game_dir.join("forgeModList.json")),
                "liteloaderModList.json": file(r.game_dir.join("liteloaderModList.json")),
                "sentinel": r.game_dir.join("sentinel").exists()
            },
            "json": written
        });
        let (g, w) = (got["args"].as_array().unwrap(), want["args"].as_array().unwrap());
        for (n, (a, b)) in g.iter().zip(w).enumerate() {
            assert_eq!(a, b, "{name}: argumento {n}");
        }
        assert_eq!(g.len(), w.len(), "{name}: quantidade de argumentos");
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn macos_shape() {
    let case = read(&golden().join("casos").join("forge-1.20.1.json"));
    let r = run(&case, "osx", "23.4.0");
    let args = r.result.unwrap().args;
    let has = |s: &str| args.iter().any(|a| a == s);
    assert!(has("-XstartOnFirstThread"));
    assert!(has("-Xdock:name=Oblyvium"));
    assert!(has(&format!("-Xdock:icon={}", text(Path::new("/app/minecraft.icns")))));
    assert!(has("-Dnao.e.linux=1"), "disallow linux vale no Mac");
    assert!(!args.iter().any(|a| a.starts_with("-XX:HeapDumpPath")));
    assert!(!has("-Dos.name=Windows 10"));
    let cp = &args[args.iter().position(|a| a == "-cp").unwrap() + 1];
    assert!(cp.contains(':') && !cp.contains(';'), "{cp}");
    assert!(!cp.contains("text2speech"), "disallow osx");
    assert!(args.iter().any(|a| a.contains("bootstraplauncher-1.1.2.jar:")), "separador do -p");
}
```

- [ ] **Step 2: rodar**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test -p launcher-core --lib launch::golden 2>&1 | tail -30`
Expected: os 2 passam. Se o dourado falhar, a mensagem diz o caso e o primeiro argumento diferente: corrija o Rust (Tasks 1–5), nunca o `esperado`. Diferença que não dá para resolver sem fugir da 5.x: pare e relate com o argumento esperado e o obtido.

- [ ] **Step 3: tudo**

Run: `cd /e/Oblyvium-Projects/OblyviumLauncher-tauri && /c/Users/Erick/.cargo/bin/cargo.exe test --workspace 2>&1 | grep -E "test result|FAILED|panicked" ; /c/Users/Erick/.cargo/bin/cargo.exe clippy --workspace --all-targets -- -D warnings 2>&1 | tail -3`
Expected: tudo passa, clippy limpo.

- [ ] **Step 4: commit**

```bash
git add crates/launcher-core/src/launch
git commit -m "test(core): argumentos do jogo iguais aos da 5.x nos quatro casos dourados" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7 (controlador): revisão e resultado

- [ ] **Step 1:** revisão de código das Tasks 1–6 contra este plano e contra o `processbuilder.js` (paridade de cada regra, a lista de diferenças de propósito, segurança dos caminhos que vêm de rede).
- [ ] **Step 2:** rodar de novo `node crates/launcher-core/tests/golden/gerar.cjs` e conferir que `git status` não mostra mudança em `tests/golden/esperado` (a saída da 5.x é estável).
- [ ] **Step 3:** acrescentar "## Fase 4a" em `docs/superpowers/specs/2026-12-10-tauri-fase0-resultados.md` com os commits, os testes, o resultado do dourado e da revisão, e o que fica para a 4b (abrir o processo com `blocked_env`, log com o token escondido, apagar a pasta dos nativos quando o jogo fecha, `vac::unpack` com o `vac.bin` dos recursos do app).
- [ ] **Step 4:** commit `docs: resultado da Fase 4a`.
