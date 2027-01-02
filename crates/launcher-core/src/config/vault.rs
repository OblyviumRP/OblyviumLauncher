//! Tokens cifrados no `config.json`. Na memória ficam abertos; só `load` e `save` passam por aqui.
//! Windows: DPAPI, que só abre na mesma conta do mesmo PC.
//! macOS e Linux: AES-256-GCM com uma chave sorteada que fica no cofre do sistema (Keychain, Secret Service).
//! Sem cofre (Linux sem chaveiro, acesso negado), o token vai aberto num arquivo que só o dono lê.

use serde_json::Value;

const PREFIX: &str = if cfg!(windows) { "dpapi:" } else { "cofre:" };

/// Um segredo solto cifrado pelo sistema. `None` quando o sistema não cifra: quem chama não grava aberto.
pub fn seal_secret(text: &str) -> Option<String> {
    sealed(text)
}

pub fn open_secret(text: &str) -> Option<String> {
    opened(text.strip_prefix(PREFIX)?)
}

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

/// Antes de gravar. Se o sistema não cifrar, o token vai aberto: melhor que perder o login.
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
fn sealed(text: &str) -> Option<String> {
    Some(format!("{PREFIX}{}", aes_seal(&key()?, text)?))
}

#[cfg(not(windows))]
fn opened(data: &str) -> Option<String> {
    aes_open(&key()?, data)
}

#[cfg(any(not(windows), test))]
type Key = [u8; 32];

/// `nonce + texto cifrado + etiqueta`, em base64.
#[cfg(any(not(windows), test))]
fn aes_seal(key: &Key, text: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
    let nonce: [u8; NONCE_LEN] = random()?;
    let mut data = text.as_bytes().to_vec();
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
        .ok()?;
    Some(STANDARD.encode([&nonce[..], &data].concat()))
}

#[cfg(any(not(windows), test))]
fn aes_open(key: &Key, data: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
    let raw = STANDARD.decode(data).ok()?;
    let (nonce, data) = raw.split_at_checked(NONCE_LEN)?;
    let mut data = data.to_vec();
    let text = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?)
        .open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::empty(), &mut data)
        .ok()?;
    String::from_utf8(text.to_vec()).ok()
}

#[cfg(any(not(windows), test))]
fn random<const N: usize>() -> Option<[u8; N]> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(bytes)
}

/// Testes nunca tocam no cofre de quem os roda.
#[cfg(all(not(windows), test))]
fn key() -> Option<Key> {
    Some([7; 32])
}

/// A chave do cofre, pedida uma vez por execução e só quando há token: o sistema pode abrir um aviso.
#[cfg(all(not(windows), not(test)))]
fn key() -> Option<Key> {
    use std::sync::{mpsc, OnceLock};
    use std::time::Duration;
    static KEY: OnceLock<Option<Key>> = OnceLock::new();
    *KEY.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(stored_key());
        });
        // O aviso do sistema segura a abertura do launcher; sem resposta, segue sem cofre.
        let key = rx.recv_timeout(Duration::from_secs(60)).map_err(|e| e.to_string()).and_then(|k| k);
        key.map_err(|e| eprintln!("[contas] sem o cofre do sistema: {e}")).ok()
    })
}

/// Lê a chave; só a ausência dela sorteia outra. Um cofre trancado é erro, para não trocar uma chave boa.
#[cfg(all(not(windows), not(test)))]
fn stored_key() -> Result<Key, String> {
    let entry = keyring::Entry::new("br.com.oblyvium.launcher", "config-key").map_err(|e| e.to_string())?;
    match entry.get_secret() {
        Ok(k) => k.try_into().map_err(|_| "chave com tamanho errado".to_string()),
        Err(keyring::Error::NoEntry) => {
            let k: Key = random().ok_or("sem números aleatórios")?;
            entry.set_secret(&k).map_err(|e| e.to_string())?;
            Ok(k)
        }
        Err(e) => Err(e.to_string()),
    }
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
        let text = v["authenticationDatabase"]["a"].to_string();
        assert!(!text.contains("\"MC\"") && !text.contains("\"MS\"") && !text.contains("\"RT\""), "{text}");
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
        v["authenticationDatabase"]["a"]["microsoft"]["refresh_token"] = format!("{PREFIX}AAAA").into();
        open(&mut v);
        seal(&mut v);
        let a = &v["authenticationDatabase"]["a"];
        assert_eq!((&a["expiresAt"], &a["microsoft"]["expires_at"]), (&json!(0), &json!(0)));
        assert_eq!(a["microsoft"]["refresh_token"], format!("{PREFIX}AAAA"));
    }

    #[test]
    fn aes_only_opens_with_the_same_key_and_untouched_data() {
        let a = aes_seal(&[1; 32], "token").unwrap();
        assert_ne!(a, aes_seal(&[1; 32], "token").unwrap(), "o nonce muda a cada vez");
        assert_eq!(aes_open(&[1; 32], &a).as_deref(), Some("token"));
        assert_eq!(aes_open(&[2; 32], &a), None);
        for bad in ["", "AAAA", "não é base64", &a[4..]] {
            assert_eq!(aes_open(&[1; 32], bad), None, "{bad}");
        }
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
