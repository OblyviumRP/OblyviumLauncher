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
                let setting = m.kind == "File" && settings::is_player_setting(a.path.as_deref().unwrap_or(""));
                // Só a configuração do jogador (servers.dat) vem sem hash; mod e biblioteca sem hash não entram.
                if a.md5.is_none() && !setting {
                    eprintln!("[distro] módulo {} sem hash; ficou de fora", m.id);
                    walk(&m.sub_modules, common, game_dir, out);
                    continue;
                }
                if setting {
                    out.settings.insert(path.clone());
                }
                out.assets.push(Asset { url: a.url.clone(), path, size: a.size, hash: a.md5.clone().map(|h| (Algo::Md5, h)) });
            }
            _ => eprintln!("[distro] módulo {} sem arquivo válido para baixar; ficou de fora", m.id),
        }
        walk(&m.sub_modules, common, game_dir, out);
    }
}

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
            { "id": "a.b:semhash:1@jar", "type": "FabricMod", "artifact": { "url": "u10" } },
            { "id": "semhash", "type": "File", "artifact": { "url": "u11", "path": "mods/semhash.jar" } },
            { "id": "sem-arquivo", "type": "File" }
        ]}]}))
        .unwrap();
        let pack = pack(d.server("srv").unwrap(), Path::new("C"), Path::new("G"));
        let md5 = |h: &str| Some((Algo::Md5, h.to_string()));
        type Row = (String, PathBuf, Option<(Algo, String)>, Option<u64>);
        let got: Vec<Row> =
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
