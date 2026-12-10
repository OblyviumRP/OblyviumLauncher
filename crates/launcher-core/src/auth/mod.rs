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
