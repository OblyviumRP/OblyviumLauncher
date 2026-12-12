//! O Java do jogo (`launchservice.js`: ensureJava, fetchJava; `JavaGuard.js` do helios). Só o Java que o
//! launcher baixou, em `<dados>/runtime/<arch>`: o Java do sistema nunca é usado, como na 5.x.

pub mod install;
pub mod probe;
pub mod remote;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// O sistema da máquina: os caminhos do tempdir usam o separador dela, e `root_of` corta por ele.
    const OS: &str = std::env::consts::OS;

    /// Pasta de dados com JDKs falsos (só o executável) e a sondagem falsa que responde por eles.
    struct Fx {
        dir: tempfile::TempDir,
        props: HashMap<PathBuf, Props>,
    }

    impl Fx {
        fn new(jdks: &[(&str, &str)]) -> Fx {
            let dir = tempfile::tempdir().unwrap();
            let mut props = HashMap::new();
            for (name, version) in jdks {
                let exec = exec_from_root(&runtime_dir(dir.path(), "x64").join(name), OS);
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
            exec_from_root(&runtime_dir(self.dir.path(), "x64").join(name), OS).to_string_lossy().into_owned()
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
            let found = find(current, self.dir.path(), range, OS, "x64", &probe, &status);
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
