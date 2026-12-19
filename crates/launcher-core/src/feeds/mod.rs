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
        .redirect(crate::download::redirects())
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "rede: lê os arquivos que o site publica"]
    async fn live_feeds_parse_without_drops() {
        let c = super::client("test").unwrap();
        match super::notifications::fetch_feed(&c, super::notifications::FEED_URL, None).await.unwrap() {
            super::notifications::Fetched::Changed { feed, .. } => assert_eq!(feed.dropped, 0),
            other => panic!("{other:?}"),
        }
        let log = super::changelog::Cache::new().get(&c, super::changelog::CHANGELOG_URL).await.unwrap();
        assert!(!log.releases.is_empty());
        assert_eq!(log.dropped, 0);
    }
}
