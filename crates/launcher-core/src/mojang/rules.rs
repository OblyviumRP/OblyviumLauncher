//! Quais bibliotecas do JSON da versão valem neste sistema: cópia de `isLibraryCompatible` do helios
//! (`common/util/MojangUtils.js`) e da escolha do artefato em `MojangIndexProcessor.validateLibraries`.
//! `os.arch` e versão do sistema nas regras são ignorados, como no helios.

use serde_json::Value;

/// `null` do JSON conta como ausente (o `== null` do JS).
fn present(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !v.is_null())
}

/// `validateLibraryRules`: a primeira regra que tem `action` e `os` decide; se nenhuma tem, vale.
fn rules_allow(rules: &[Value], os: &str) -> bool {
    for r in rules {
        let (Some(action), Some(rule_os)) = (present(r.get("action")), present(r.get("os"))) else { continue };
        let matches = rule_os.get("name").and_then(Value::as_str) == Some(os);
        match action.as_str() {
            Some("allow") => return matches,
            Some("disallow") => return !matches,
            _ => {}
        }
    }
    true
}

pub fn library_compatible(lib: &Value, os: &str) -> bool {
    match present(lib.get("rules")) {
        Some(rules) => rules.as_array().is_some_and(|r| rules_allow(r, os)),
        None => present(lib.get("natives")).is_none_or(|n| n.get(os).is_some()),
    }
}

/// O artefato a baixar: `downloads.artifact`, ou o classificador de `natives[os]` com `${arch}` trocado pela
/// arquitetura do Node sem o primeiro "x" (`x64` → `64`). `arch` é o nome do Node (`node_arch`).
pub fn library_artifact<'a>(lib: &'a Value, os: &str, arch: &str) -> Option<&'a Value> {
    if !library_compatible(lib, os) {
        return None;
    }
    let downloads = lib.get("downloads")?;
    match present(lib.get("natives")) {
        None => present(downloads.get("artifact")),
        Some(natives) => {
            // `replace` do JS com texto troca só a primeira ocorrência.
            let key = natives.get(os)?.as_str()?.replacen("${arch}", &arch.replacen('x', "", 1), 1);
            present(downloads.get("classifiers")?.get(&key))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn without_rules_natives_decide() {
        assert!(library_compatible(&json!({}), "windows"));
        assert!(library_compatible(&json!({"natives": null}), "linux"));
        assert!(library_compatible(&json!({"natives": {"windows": "natives-windows"}}), "windows"));
        assert!(!library_compatible(&json!({"natives": {"windows": "natives-windows"}}), "linux"));
    }

    #[test]
    fn first_rule_with_action_and_os_decides() {
        let only_windows = json!({"rules": [{"action": "allow", "os": {"name": "windows"}}]});
        assert!(library_compatible(&only_windows, "windows"));
        assert!(!library_compatible(&only_windows, "linux"));

        // A primeira não tem `os`: pulada. A segunda decide.
        let not_osx = json!({"rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}]});
        assert!(library_compatible(&not_osx, "windows"));
        assert!(!library_compatible(&not_osx, "osx"));

        // Nenhuma regra com `action` e `os`: vale.
        assert!(library_compatible(&json!({"rules": [{"action": "allow"}]}), "linux"));
        // Regras mandam mais que `natives`.
        assert!(library_compatible(&json!({"rules": [], "natives": {"osx": "x"}}), "windows"));
        // `os` sem `name`: allow não bate.
        assert!(!library_compatible(&json!({"rules": [{"action": "allow", "os": {"arch": "x86"}}]}), "windows"));
    }

    #[test]
    fn artifact_or_native_classifier() {
        let plain = json!({"downloads": {"artifact": {"path": "a.jar"}}});
        assert_eq!(library_artifact(&plain, "windows", "x64").unwrap()["path"], "a.jar");

        let native = json!({
            "natives": {"windows": "natives-windows-${arch}"},
            "downloads": {"classifiers": {"natives-windows-64": {"path": "n64.jar"}, "natives-windows-arm64": {"path": "arm.jar"}}}
        });
        assert_eq!(library_artifact(&native, "windows", "x64").unwrap()["path"], "n64.jar");
        assert_eq!(library_artifact(&native, "windows", "arm64").unwrap()["path"], "arm.jar");
        assert_eq!(library_artifact(&native, "linux", "x64"), None);

        let no_artifact = json!({"downloads": {}});
        assert_eq!(library_artifact(&no_artifact, "windows", "x64"), None);
    }

    #[test]
    fn node_names() {
        assert_eq!(super::super::node_arch_of("x86_64"), "x64");
        assert_eq!(super::super::node_arch_of("aarch64"), "arm64");
        assert_eq!(super::super::os_of("macos"), "osx");
        assert_eq!(super::super::os_of("windows"), "windows");
    }
}
