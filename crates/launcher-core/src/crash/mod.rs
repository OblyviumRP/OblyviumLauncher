//! Texto do relatório de falha (porta de `app/assets/js/crashreport.js`).
use serde::{Deserialize, Serialize};

pub mod cause;
pub mod collect;
pub mod net;
pub mod text;
pub mod windows;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReportFile {
    pub name: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vendor: String,
    pub driver: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct System {
    pub os: String,
    pub java: String,
    #[serde(rename = "totalRamMb")]
    pub total_ram_mb: u64,
    #[serde(rename = "maxRamMb")]
    pub max_ram_mb: u64,
    pub mods: Vec<String>,
    pub gpus: Vec<Gpu>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Report {
    pub files: Vec<ReportFile>,
    pub system: System,
}
