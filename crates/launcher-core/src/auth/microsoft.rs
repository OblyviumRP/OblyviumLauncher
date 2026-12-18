//! Da conta Microsoft à sessão do Minecraft (helios-core MicrosoftAuth.js e authmanager.js da 5.x).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Client;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// Id público do app no Azure, o mesmo da 5.x (ipcconstants.js).
pub const CLIENT_ID: &str = "11153cff-935f-46ae-a84c-5481276db0e7";
/// Página para onde a Microsoft leva depois do login, com `code` ou `error` na query.
pub const REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
const SCOPE: &str = "XboxLive.signin offline_access";
pub const LOGOUT_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/logout";
/// Página para onde a Microsoft leva quando terminou de sair.
pub const LOGOUT_DONE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/logoutsession";

/// Um pedido de login: o `state` tem de voltar igual, e o código só vale com o `verifier` (PKCE S256).
pub struct LoginRequest {
    pub state: String,
    pub verifier: String,
}

impl LoginRequest {
    pub fn new() -> Result<Self, AuthError> {
        let random = || {
            let mut bytes = [0u8; 32];
            SystemRandom::new().fill(&mut bytes).map_err(|_| AuthError::unknown())?;
            Ok(URL_SAFE_NO_PAD.encode(bytes))
        };
        Ok(LoginRequest { state: random()?, verifier: random()? })
    }

    /// Página que a janela de login abre (index.js da 5.x, mais `state` e PKCE).
    pub fn url(&self) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        format!(
            "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id={CLIENT_ID}&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri={REDIRECT_URI}&state={}&code_challenge={challenge}&code_challenge_method=S256",
            self.state
        )
    }
}

/// Endereços das cinco chamadas.
pub struct Endpoints {
    pub token: String,
    pub xbl: String,
    pub xsts: String,
    pub mc_login: String,
    pub profile: String,
}

impl Endpoints {
    pub fn live() -> Self {
        Self::hosts(
            "https://login.microsoftonline.com",
            "https://user.auth.xboxlive.com",
            "https://xsts.auth.xboxlive.com",
            "https://api.minecraftservices.com",
        )
    }

    /// Tudo no mesmo servidor, com os mesmos caminhos: para testes.
    pub fn at(base: &str) -> Self {
        Self::hosts(base, base, base, base)
    }

    fn hosts(login: &str, xbl: &str, xsts: &str, mc: &str) -> Self {
        Endpoints {
            token: format!("{login}/consumers/oauth2/v2.0/token"),
            xbl: format!("{xbl}/user/authenticate"),
            xsts: format!("{xsts}/xsts/authorize"),
            mc_login: format!("{mc}/authentication/login_with_xbox"),
            profile: format!("{mc}/minecraft/profile"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    Unknown,
    NoProfile,
    NoXboxAccount,
    XblBanned,
    Under18,
}

#[derive(Debug)]
pub struct AuthError {
    pub code: ErrorCode,
    /// Status da resposta de erro; `None` em falha de rede ou resposta que não deu para ler.
    pub status: Option<u16>,
}

impl AuthError {
    fn unknown() -> Self {
        AuthError { code: ErrorCode::Unknown, status: None }
    }

    /// authmanager.js microsoftFlowError: só um 4xx que não é 429 é a Microsoft recusando; rede, 5xx e 429 não.
    pub fn rejected(&self) -> bool {
        matches!(self.status, Some(s) if (400..500).contains(&s) && s != 429)
    }

    /// Como a 5.x mostra (en_US.toml [js.auth.microsoft.error] depois do stripTags do electron.ts).
    pub fn title(&self) -> &'static str {
        match self.code {
            ErrorCode::NoProfile => "Erro Durante o Login:Perfil Não Configurado",
            ErrorCode::NoXboxAccount => "Erro Durante o Login:Sem Conta Xbox",
            ErrorCode::XblBanned => "Erro Durante o Login:Xbox Live Indisponível",
            ErrorCode::Under18 => "Erro Durante o Login:Aprovação Parental Necessária",
            ErrorCode::Unknown => "Erro Desconhecido Durante o Login",
        }
    }

    pub fn description(&self) -> &'static str {
        match self.code {
            ErrorCode::NoProfile => "Sua conta Microsoft ainda não possui um perfil Minecraft configurado. Se você comprou o jogo recentemente ou o resgatou via Xbox Game Pass, configure seu perfil em Minecraft.net.",
            ErrorCode::NoXboxAccount => "Sua conta Microsoft não possui uma conta Xbox associada.",
            ErrorCode::XblBanned => "Sua conta Microsoft é de um país onde o Xbox Live não está disponível ou está banido.",
            ErrorCode::Under18 => "Contas de usuários menores de 18 anos devem ser adicionadas a uma Família por um adulto.",
            ErrorCode::Unknown => "Ocorreu um erro desconhecido. Consulte o console para mais detalhes.",
        }
    }
}

/// Cliente das chamadas de conta.
/// shortcut: a 5.x não tinha prazo; 30 s só evita esperar para sempre, e falha de rede não derruba a conta.
/// Sem as duas novas tentativas que o got fazia no GET do perfil: numa rede instável a conta só fica como está.
pub fn client() -> Result<Client, AuthError> {
    Client::builder().timeout(Duration::from_secs(30)).redirect(crate::download::redirects()).build().map_err(|_| AuthError::unknown())
}

/// authmanager.js calculateExpiryDate: dez segundos de folga.
pub fn expiry(now_ms: i64, expires_in_s: i64) -> i64 {
    now_ms + (expires_in_s - 10) * 1000
}

pub enum Grant<'a> {
    Code { code: &'a str, verifier: &'a str },
    Refresh(&'a str),
}

#[derive(Debug)]
pub struct MsToken {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

#[derive(Debug)]
pub struct McSession {
    pub access_token: String,
    pub expires_in: i64,
    pub id: String,
    pub name: String,
}

#[derive(PartialEq)]
enum Step {
    Other,
    Profile,
}

/// Manda o pedido e lê o JSON; resposta de erro vira o código da 5.x (handleGotError do helios).
async fn call(req: reqwest::RequestBuilder, step: Step) -> Result<Value, AuthError> {
    let res = req.send().await.map_err(|_| AuthError::unknown())?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return if body.is_object() { Ok(body) } else { Err(AuthError::unknown()) };
    }
    let code = if step == Step::Profile && status == 404 {
        ErrorCode::NoProfile
    } else {
        match body["XErr"].as_u64() {
            Some(2148916233) => ErrorCode::NoXboxAccount,
            Some(2148916235) => ErrorCode::XblBanned,
            Some(2148916238) => ErrorCode::Under18,
            _ => ErrorCode::Unknown,
        }
    };
    Err(AuthError { code, status: Some(status) })
}

fn text(v: &Value, key: &str) -> Result<String, AuthError> {
    v[key].as_str().map(str::to_string).ok_or_else(AuthError::unknown)
}

fn seconds(v: &Value, key: &str) -> Result<i64, AuthError> {
    v[key].as_i64().or_else(|| v[key].as_f64().map(|f| f as i64)).ok_or_else(AuthError::unknown)
}

/// Token da Microsoft, pelo código da janela de login ou pelo refresh token.
pub async fn ms_token(client: &Client, ep: &Endpoints, grant: Grant<'_>) -> Result<MsToken, AuthError> {
    let (key, value, grant_type) = match grant {
        Grant::Code { code, .. } => ("code", code, "authorization_code"),
        Grant::Refresh(r) => ("refresh_token", r, "refresh_token"),
    };
    let mut form = vec![("client_id", CLIENT_ID), ("scope", SCOPE), ("redirect_uri", REDIRECT_URI), (key, value), ("grant_type", grant_type)];
    if let Grant::Code { verifier, .. } = grant {
        form.push(("code_verifier", verifier));
    }
    let v = call(client.post(&ep.token).form(&form), Step::Other).await?;
    Ok(MsToken { access_token: text(&v, "access_token")?, refresh_token: text(&v, "refresh_token")?, expires_in: seconds(&v, "expires_in")? })
}

/// XBL, XSTS, token do Minecraft e perfil, a partir do token de acesso da Microsoft.
pub async fn minecraft(client: &Client, ep: &Endpoints, ms_access: &str) -> Result<McSession, AuthError> {
    let post = |url: &str, body: Value| client.post(url).header("Accept", "application/json").json(&body);
    let xbl = call(
        post(&ep.xbl, json!({
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_access}")},
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        })),
        Step::Other,
    )
    .await?;
    let xsts = call(
        post(&ep.xsts, json!({
            "Properties": {"SandboxId": "RETAIL", "UserTokens": [text(&xbl, "Token")?]},
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        })),
        Step::Other,
    )
    .await?;
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().ok_or_else(AuthError::unknown)?;
    let mc = call(post(&ep.mc_login, json!({"identityToken": format!("XBL3.0 x={uhs};{}", text(&xsts, "Token")?)})), Step::Other).await?;
    let access_token = text(&mc, "access_token")?;
    let profile = call(client.get(&ep.profile).bearer_auth(&access_token), Step::Profile).await?;
    Ok(McSession { expires_in: seconds(&mc, "expires_in")?, id: text(&profile, "id")?, name: text(&profile, "name")?, access_token })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testserver::{dead_base, serve};

    pub(crate) const TOKEN: &str = r#"{"access_token":"MS","refresh_token":"RT","expires_in":3600}"#;
    const XBL: &str = r#"{"Token":"XBL"}"#;
    const XSTS: &str = r#"{"Token":"XSTS","DisplayClaims":{"xui":[{"uhs":"UHS"}]}}"#;
    const MC: &str = r#"{"access_token":"MC","expires_in":86400}"#;
    const PROFILE: &str = r#"{"id":"0123abcd","name":"Jogador"}"#;

    /// Todas as etapas respondendo bem; `token` e `profile` trocáveis.
    pub(crate) fn routes(token: (u16, &'static str), profile: (u16, &'static str)) -> Vec<(&'static str, u16, &'static str)> {
        vec![
            ("/consumers/oauth2/v2.0/token", token.0, token.1),
            ("/user/authenticate", 200, XBL),
            ("/xsts/authorize", 200, XSTS),
            ("/authentication/login_with_xbox", 200, MC),
            ("/minecraft/profile", profile.0, profile.1),
        ]
    }

    #[tokio::test]
    async fn full_chain_sends_what_helios_sends() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        let ep = Endpoints::at(&srv.base);
        let client = client().unwrap();
        let ms = ms_token(&client, &ep, Grant::Code { code: "abc", verifier: "segredo" }).await.unwrap();
        assert_eq!((ms.access_token.as_str(), ms.refresh_token.as_str(), ms.expires_in), ("MS", "RT", 3600));
        let mc = minecraft(&client, &ep, &ms.access_token).await.unwrap();
        assert_eq!((mc.access_token.as_str(), mc.expires_in, mc.id.as_str(), mc.name.as_str()), ("MC", 86400, "0123abcd", "Jogador"));

        let r = srv.requests();
        assert!(r[0].body.contains("code=abc") && r[0].body.contains("grant_type=authorization_code"), "{}", r[0].body);
        assert!(r[0].body.contains(&format!("client_id={CLIENT_ID}")));
        assert!(r[0].body.contains("code_verifier=segredo"), "{}", r[0].body);
        assert!(r[0].body.contains("scope=XboxLive.signin+offline_access"), "{}", r[0].body);
        let xbl: Value = serde_json::from_str(&r[1].body).unwrap();
        assert_eq!(xbl["Properties"]["RpsTicket"], "d=MS");
        assert_eq!(xbl["RelyingParty"], "http://auth.xboxlive.com");
        let xsts: Value = serde_json::from_str(&r[2].body).unwrap();
        assert_eq!(xsts["Properties"]["UserTokens"], json!(["XBL"]));
        assert_eq!(xsts["RelyingParty"], "rp://api.minecraftservices.com/");
        let login: Value = serde_json::from_str(&r[3].body).unwrap();
        assert_eq!(login["identityToken"], "XBL3.0 x=UHS;XSTS");
        assert_eq!(r[4].headers["authorization"], "Bearer MC");
        assert_eq!(r[0].headers["content-type"], "application/x-www-form-urlencoded");
        for x in &r[1..4] {
            assert_eq!(x.headers["accept"], "application/json", "{}", x.path);
            assert_eq!(x.headers["content-type"], "application/json", "{}", x.path);
        }
    }

    #[tokio::test]
    async fn refresh_grant_sends_the_refresh_token() {
        let srv = serve(&routes((200, TOKEN), (200, PROFILE)));
        ms_token(&client().unwrap(), &Endpoints::at(&srv.base), Grant::Refresh("velho")).await.unwrap();
        let body = &srv.requests()[0].body;
        assert!(body.contains("refresh_token=velho") && body.contains("grant_type=refresh_token"), "{body}");
    }

    #[tokio::test]
    async fn missing_profile_is_no_profile() {
        let srv = serve(&routes((200, TOKEN), (404, "")));
        let e = minecraft(&client().unwrap(), &Endpoints::at(&srv.base), "MS").await.unwrap_err();
        assert_eq!((e.code, e.status), (ErrorCode::NoProfile, Some(404)));
        assert!(e.rejected());
    }

    #[tokio::test]
    async fn xerr_codes_become_the_5x_errors() {
        for (xerr, code) in [
            ("2148916233", ErrorCode::NoXboxAccount),
            ("2148916235", ErrorCode::XblBanned),
            ("2148916238", ErrorCode::Under18),
            ("1", ErrorCode::Unknown),
        ] {
            let body: &'static str = Box::leak(format!(r#"{{"XErr":{xerr}}}"#).into_boxed_str());
            let mut r = routes((200, TOKEN), (200, PROFILE));
            r[2] = ("/xsts/authorize", 401, body);
            let srv = serve(&r);
            let e = minecraft(&client().unwrap(), &Endpoints::at(&srv.base), "MS").await.unwrap_err();
            assert_eq!((e.code, e.status), (code, Some(401)), "XErr {xerr}");
        }
    }

    #[tokio::test]
    async fn network_failure_is_unknown_without_status() {
        let e = ms_token(&client().unwrap(), &Endpoints::at(&dead_base()), Grant::Code { code: "abc", verifier: "segredo" }).await.unwrap_err();
        assert_eq!((e.code, e.status), (ErrorCode::Unknown, None));
        assert!(!e.rejected());
    }

    #[test]
    fn only_a_4xx_that_is_not_429_is_a_rejection() {
        let e = |status| AuthError { code: ErrorCode::Unknown, status };
        assert!(!e(None).rejected());
        assert!(!e(Some(503)).rejected());
        assert!(!e(Some(429)).rejected());
        assert!(e(Some(400)).rejected());
        assert!(e(Some(401)).rejected());
    }

    #[test]
    fn expiry_keeps_ten_seconds_of_margin() {
        assert_eq!(expiry(1_000_000, 3600), 1_000_000 + 3_590_000);
    }

    #[test]
    fn login_url_is_the_one_from_index_js_with_state_and_pkce() {
        // Par do RFC 7636, apêndice B.
        let r = LoginRequest { state: "ST".into(), verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into() };
        assert_eq!(
            r.url(),
            "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id=11153cff-935f-46ae-a84c-5481276db0e7&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri=https://login.microsoftonline.com/common/oauth2/nativeclient&state=ST&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256"
        );
    }

    #[test]
    fn each_login_has_its_own_secrets() {
        let (a, b) = (LoginRequest::new().unwrap(), LoginRequest::new().unwrap());
        assert_eq!((a.state.len(), a.verifier.len()), (43, 43));
        assert!(a.state != b.state && a.verifier != b.verifier && a.state != a.verifier);
    }
}
