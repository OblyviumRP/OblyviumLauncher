//! Tokens cifrados no `config.json`. Na memória ficam abertos; só `load` e `save` passam por aqui.
//! Windows: DPAPI, que só abre na mesma conta do mesmo PC.
//! shortcut: no macOS e no Linux o arquivo só tem permissão 0600; usar o cofre do sistema quando o app for assinado
//! (sem assinatura fixa o Keychain pede a senha de novo a cada atualização).

use serde_json::Value;

const PREFIX: &str = "dpapi:";

/// Os três tokens de cada conta Microsoft.
fn each_token(config: &mut Value, f: impl Fn(&str) -> Option<String>) -> bool {
    let mut all = true;
    let accounts = config.get_mut("authenticationDatabase").and_then(Value::as_object_mut);
    for acc in accounts.into_iter().flat_map(|db| db.values_mut()).filter(|a| a["type"] == "microsoft") {
        let mut ok = true;
        for path in ["/accessToken", "/microsoft/access_token", "/microsoft/refresh_token"] {
            let Some(v) = acc.pointer_mut(path) else { continue };
            let Some(text) = v.as_str() else { continue };
            match f(text) {
                Some(new) => *v = new.into(),
                None => ok = false,
            }
        }
        if !ok {
            all = false;
            expire(acc);
        }
    }
    all
}

/// Conta com token que não abriu: vencida, para o launcher pedir o login de novo.
fn expire(acc: &mut Value) {
    acc["expiresAt"] = 0.into();
    if acc["microsoft"].is_object() {
        acc["microsoft"]["expires_at"] = 0.into();
    }
}

/// Antes de gravar. Se o Windows não cifrar, o token vai aberto: melhor que perder o login.
pub fn seal(config: &mut Value) {
    each_token(config, |t| {
        if t.is_empty() || t.starts_with(PREFIX) {
            return Some(t.to_string());
        }
        Some(sealed(t).unwrap_or_else(|| t.to_string()))
    });
}

/// Depois de ler. Um token sem prefixo é de uma versão anterior e continua valendo.
/// Um que não abre (config de outro PC) fica como está no arquivo, e a conta conta como vencida.
pub fn open(config: &mut Value) {
    let all = each_token(config, |t| match t.strip_prefix(PREFIX) {
        Some(data) => opened(data),
        None => Some(t.to_string()),
    });
    if !all {
        eprintln!("[contas] não abriu os tokens salvos; o jogador precisa entrar de novo");
    }
}

#[cfg(windows)]
fn sealed(text: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    Some(format!("{PREFIX}{}", STANDARD.encode(dpapi(text.as_bytes(), true)?)))
}

#[cfg(windows)]
fn opened(data: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    String::from_utf8(dpapi(&STANDARD.decode(data).ok()?, false)?).ok()
}

#[cfg(not(windows))]
fn sealed(_: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn opened(_: &str) -> Option<String> {
    None
}

#[cfg(windows)]
fn dpapi(input: &[u8], protect: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

    let data = CRYPT_INTEGER_BLOB { cbData: input.len().try_into().ok()?, pbData: input.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `data` aponta para `input`, que vive até o fim da chamada e só é lido. Com sucesso, `out` é um bloco
    // de `cbData` bytes alocado pelo Windows, copiado e liberado uma vez só.
    unsafe {
        let ok = if protect {
            CryptProtectData(&data, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&data, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Value {
        json!({"authenticationDatabase": {
            "a": {"type": "microsoft", "accessToken": "MC", "expiresAt": 5, "microsoft": {"access_token": "MS", "refresh_token": "RT", "expires_at": 6}},
            "b": {"type": "offline", "accessToken": "anything_here"},
            "c": null
        }})
    }

    #[test]
    fn seal_and_open_give_the_same_config() {
        let mut v = config();
        seal(&mut v);
        if cfg!(windows) {
            let text = v["authenticationDatabase"]["a"].to_string();
            assert!(!text.contains("\"MC\"") && !text.contains("\"MS\"") && !text.contains("\"RT\""), "{text}");
        }
        assert_eq!(v["authenticationDatabase"]["b"], config()["authenticationDatabase"]["b"]);
        open(&mut v);
        assert_eq!(v, config());
    }

    #[test]
    fn plain_tokens_of_an_older_version_still_work() {
        let mut v = config();
        open(&mut v);
        assert_eq!(v, config());
    }

    #[test]
    fn a_token_that_does_not_open_expires_the_account_and_stays_in_the_file() {
        let mut v = config();
        v["authenticationDatabase"]["a"]["microsoft"]["refresh_token"] = "dpapi:AAAA".into();
        open(&mut v);
        seal(&mut v);
        let a = &v["authenticationDatabase"]["a"];
        assert_eq!((&a["expiresAt"], &a["microsoft"]["expires_at"]), (&json!(0), &json!(0)));
        assert_eq!(a["microsoft"]["refresh_token"], "dpapi:AAAA");
    }

    #[test]
    fn a_config_without_accounts_is_untouched() {
        for mut v in [json!({}), json!({"authenticationDatabase": "quebrado"})] {
            let before = v.clone();
            seal(&mut v);
            open(&mut v);
            assert_eq!(v, before);
        }
    }
}
