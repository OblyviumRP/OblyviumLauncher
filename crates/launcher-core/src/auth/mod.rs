//! Contas da Microsoft: login e renovação da sessão (authmanager.js da 5.x).

pub mod microsoft;

/// Tokens de uma conta Microsoft; datas em milissegundos desde 1970, como a 5.x grava.
#[derive(Debug, Clone, PartialEq)]
pub struct MicrosoftTokens {
    pub mc_access: String,
    pub mc_expires_at: i64,
    pub ms_access: String,
    pub ms_refresh: String,
    pub ms_expires_at: i64,
}

/// Conta que acabou de entrar: id e nome do perfil do Minecraft mais os tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAccount {
    pub uuid: String,
    pub name: String,
    pub tokens: MicrosoftTokens,
}

use microsoft::{expiry, AuthError, Endpoints, Grant};
use reqwest::Client;
use serde_json::Value;

/// addMicrosoftAccount: o código da janela de login vira uma conta nova.
pub async fn login(client: &Client, ep: &Endpoints, code: &str, verifier: &str, now_ms: i64) -> Result<NewAccount, AuthError> {
    let ms = microsoft::ms_token(client, ep, Grant::Code { code, verifier }).await?;
    let mc = microsoft::minecraft(client, ep, &ms.access_token).await?;
    Ok(NewAccount {
        uuid: mc.id,
        name: mc.name,
        tokens: MicrosoftTokens {
            mc_access: mc.access_token,
            mc_expires_at: expiry(now_ms, mc.expires_in),
            ms_access: ms.access_token,
            ms_refresh: ms.refresh_token,
            ms_expires_at: expiry(now_ms, ms.expires_in),
        },
    })
}

#[derive(Debug, PartialEq)]
pub enum Validation {
    Valid,
    /// Sessão renovada: gravar com `Config::update_microsoft_account`.
    Refreshed(MicrosoftTokens),
    /// A Microsoft recusou: o jogador precisa entrar de novo. A conta não é apagada.
    Expired,
}

/// authmanager.js validateSelected. Só a Microsoft recusando derruba a sessão; sem rede a conta continua valendo.
pub async fn validate(client: &Client, ep: &Endpoints, account: &Value, now_ms: i64) -> Validation {
    // shortcut: conta Mojang (legado morto da 5.x) conta como válida; o servidor da Mojang não existe mais.
    if account["type"] != "microsoft" {
        return Validation::Valid;
    }
    // Comparações com data ausente são falsas no JS: sem `expiresAt` a sessão não venceu.
    let now = now_ms as f64;
    if !account["expiresAt"].as_f64().is_some_and(|e| now >= e) {
        return Validation::Valid;
    }
    let ms = &account["microsoft"];
    let ms_expired = ms["expires_at"].as_f64().is_some_and(|e| now >= e);
    let result: Result<MicrosoftTokens, AuthError> = async {
        let (ms_access, ms_refresh, ms_expires_at) = if ms_expired {
            let t = microsoft::ms_token(client, ep, Grant::Refresh(ms["refresh_token"].as_str().unwrap_or_default())).await?;
            (t.access_token, t.refresh_token, expiry(now_ms, t.expires_in))
        } else {
            let s = |k: &str| ms[k].as_str().unwrap_or_default().to_string();
            (s("access_token"), s("refresh_token"), ms["expires_at"].as_i64().unwrap_or_default())
        };
        let mc = microsoft::minecraft(client, ep, &ms_access).await?;
        Ok(MicrosoftTokens { mc_access: mc.access_token, mc_expires_at: expiry(now_ms, mc.expires_in), ms_access, ms_refresh, ms_expires_at })
    }
    .await;
    match result {
        Ok(t) => Validation::Refreshed(t),
        Err(e) if e.rejected() => Validation::Expired,
        Err(_) => Validation::Valid,
    }
}

#[cfg(test)]
mod tests {
    use super::microsoft::tests::{routes, TOKEN};
    use super::*;
    use crate::testserver::{dead_base, serve};
    use serde_json::json;

    const NOW: i64 = 1_792_004_400_000;
    const PROFILE: &str = r#"{"id":"0123abcd","name":"Jogador"}"#;

    /// Conta com os dois tokens vencidos, como o expiredAccount() do authmanager.test.js.
    fn expired() -> Value {
        json!({"type": "microsoft", "accessToken": "mc", "username": "Jogador", "uuid": "uuid", "displayName": "Jogador",
               "expiresAt": 0, "microsoft": {"access_token": "ms", "refresh_token": "refresh", "expires_at": 0}})
    }

    async fn run(account: &Value, base: &str) -> Validation {
        validate(&microsoft::client().unwrap(), &Endpoints::at(base), account, NOW).await
    }

    #[tokio::test]
    async fn network_failure_keeps_the_account_valid() {
        assert_eq!(run(&expired(), &dead_base()).await, Validation::Valid);
    }

    #[tokio::test]
    async fn server_error_or_429_keeps_the_account_valid() {
        for status in [503, 429] {
            let srv = serve(&routes((status, "{}"), (200, PROFILE)));
            assert_eq!(run(&expired(), &srv.base).await, Validation::Valid, "status {status}");
        }
    }

    #[tokio::test]
    async fn token_refused_by_microsoft_expires_the_account() {
        let srv = serve(&routes((400, r#"{"error":"invalid_grant"}"#), (200, PROFILE)));
        assert_eq!(run(&expired(), &srv.base).await, Validation::Expired);
    }

    #[tokio::test]
    async fn token_still_valid_makes_no_call() {
        let srv = serve(&[]);
        let mut a = expired();
        a["expiresAt"] = (NOW + 1).into();
        assert_eq!(run(&a, &srv.base).await, Validation::Valid);
        assert!(srv.requests().is_empty());
    }

    #[tokio::test]
    async fn only_minecraft_expired_keeps_the_microsoft_tokens() {
        let srv = serve(&routes((500, "{}"), (200, PROFILE)));
        let mut a = expired();
        a["microsoft"]["expires_at"] = (NOW + 1).into();
        let t = MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "ms".into(), ms_refresh: "refresh".into(), ms_expires_at: NOW + 1 };
        assert_eq!(run(&a, &srv.base).await, Validation::Refreshed(t));
        assert!(srv.requests().iter().all(|r| r.path != "/consumers/oauth2/v2.0/token"));
        assert!(srv.requests()[0].body.contains("d=ms"));
    }

    #[tokio::test]
    async fn microsoft_expired_refreshes_everything() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let t = MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: NOW + 3_590_000 };
        assert_eq!(run(&expired(), &srv.base).await, Validation::Refreshed(t));
        assert!(srv.requests()[0].body.contains("refresh_token=refresh"));
    }

    #[tokio::test]
    async fn offline_and_missing_dates_are_valid() {
        assert_eq!(run(&json!({"type": "offline"}), &dead_base()).await, Validation::Valid);
        // Como no JS: `now >= undefined` é falso, então sem data a sessão não venceu.
        assert_eq!(run(&json!({"type": "microsoft"}), &dead_base()).await, Validation::Valid);
    }

    #[tokio::test]
    async fn login_builds_the_new_account() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let a = login(&microsoft::client().unwrap(), &Endpoints::at(&srv.base), "abc", "segredo", NOW).await.unwrap();
        assert_eq!(a.uuid, "0123abcd");
        assert_eq!(a.name, "Jogador");
        assert_eq!(a.tokens, MicrosoftTokens { mc_access: "MC".into(), mc_expires_at: NOW + 86_390_000, ms_access: "MS".into(), ms_refresh: "RT".into(), ms_expires_at: NOW + 3_590_000 });
    }
}
