//! Arquivos que o site publica para o launcher (notificações, changelog) e o RSS de notícias.

pub mod changelog;
pub mod news;
pub mod notifications;
pub mod text;

use std::time::Duration;

/// Cliente das leituras do site, como o `got.extend` de notifications.js e changelog.js: o UA identifica o launcher.
pub fn client(version: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OblyviumRP/OblyviumLauncher/{version}"))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}
