//! Os modpacks na tela, junto dos servidores (`mapInstance`, `profiles` e `selectedServerId` do electron.ts).

use super::store;
use crate::config::profiles::{ProfileInfo, ServerProfiles};
use crate::config::Config;
use crate::distro::view::{scene_for, DistroView, ServerInfo};
use std::path::Path;

/// O único perfil de um modpack (`ProfileManager.DEFAULT_ID`).
const PROFILE: &str = "padrao";

fn loader_label(loader: &str) -> &'static str {
    match loader {
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        _ => "Vanilla",
    }
}

/// Põe os modpacks de `data` na visão, depois dos servidores. `false` quando o `selectedInstance` da config aponta
/// para um modpack que não existe mais (o `loadInstances` da 5.x limpa a escolha; quem chama grava a config).
pub fn add(v: &mut DistroView, config: &Config, data: &Path) -> bool {
    let list = store::list(data);
    for i in &list {
        v.servers.push(ServerInfo {
            id: i.id.clone(),
            name: i.name.clone(),
            description: String::new(),
            mc_version: i.mc_version.clone(),
            version: i.loader_version.clone().unwrap_or_default(),
            loader: loader_label(&i.loader).to_string(),
            // Caminho do arquivo: a tela troca por URL (`convertFileSrc`).
            icon: store::icon_path(data, i).map(|p| p.to_string_lossy().into_owned()),
            background: None,
            address: None,
            main: false,
            scene: scene_for(&i.id, false),
            pack_mod_count: 0,
            kind: "instance",
            group: "OpenGL",
        });
        let profile = ProfileInfo { id: PROFILE.into(), name: i.name.clone(), icon: "espada".into(), created: i.created.as_str().map(String::from), is_default: true };
        v.profiles.insert(i.id.clone(), ServerProfiles { selected: PROFILE.into(), list: vec![profile] });
        v.instances.insert(i.id.clone(), i.clone());
    }
    match config.selected_instance() {
        Some(id) if list.iter().any(|i| i.id == id) => {
            v.selected_server_id = Some(id.to_string());
            true
        }
        Some(_) => false,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use crate::distro::view::view;
    use crate::distro::Distribution;
    use crate::instances::store::{self, NewInstance};
    use serde_json::json;

    fn new_one(data: &Path, name: &str) -> store::Instance {
        store::create(data, NewInstance { name, mc_version: "1.20.1", loader: "fabric", loader_version: Some("0.16.0"), source: None }).unwrap()
    }

    fn distro() -> Distribution {
        Distribution::parse(json!({ "servers": [{ "id": "rp", "minecraftVersion": "26.3" }] })).unwrap()
    }

    #[test]
    fn instances_join_the_view() {
        let tmp = tempfile::tempdir().unwrap();
        let a = new_one(tmp.path(), "A");
        let b = new_one(tmp.path(), "B");
        let mut c = test_config(json!({ "selectedServer": "rp" }));
        c.set_selected_instance(Some(&b.id));
        let mut v = view(&c, &distro(), 0);
        assert!(add(&mut v, &c, tmp.path()));
        let cards: Vec<_> = v.servers.iter().filter(|s| s.kind == "instance").collect();
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|s| s.group == "OpenGL" && s.loader == "Fabric" && s.version == "0.16.0" && !s.main));
        assert_eq!(v.servers[0].id, "rp", "servidores antes dos modpacks");
        assert_eq!(v.selected_server_id.as_deref(), Some(b.id.as_str()));
        let p = &v.profiles[&a.id];
        assert_eq!((p.selected.as_str(), p.list[0].icon.as_str(), p.list[0].is_default, p.list[0].name.as_str()), ("padrao", "espada", true, "A"));
        assert_eq!(v.instances.len(), 2);
        assert_eq!(v.instances[&a.id].name, "A");
    }

    #[test]
    fn missing_choice_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        new_one(tmp.path(), "A");
        let mut c = test_config(json!({ "selectedServer": "rp" }));
        c.set_selected_instance(Some("x"));
        let mut v = view(&c, &distro(), 0);
        assert!(!add(&mut v, &c, tmp.path()));
        assert_eq!(v.selected_server_id.as_deref(), Some("rp"));
    }
}
