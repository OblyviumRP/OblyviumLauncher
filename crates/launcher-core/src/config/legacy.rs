//! Pasta de dados antiga do NationNetwork.
use serde_json::Value;
use std::path::Path;

pub fn migrate_legacy_data_directory(_config: &mut Value, _sys_root: &Path, _data_path: &Path) -> bool {
    false
}
