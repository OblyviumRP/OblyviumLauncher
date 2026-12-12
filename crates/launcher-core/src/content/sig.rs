//! Assinaturas Ed25519 do conteúdo (`assinaturaConfere`): sobre os bytes crus do arquivo, sem prehash;
//! uma chave que confira basta.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::signature::{UnparsedPublicKey, ED25519};

/// Chaves públicas dos manifestos da loja (base64 de SPKI DER), as mesmas da 5.4.2 (`conteudo.js:10-13`).
const STORE_KEYS: [&str; 2] = [
    "MCowBQYDK2VwAyEAAM3cikwPnorZmBSPZJgucGPI3hutH7zpg2fmw5SSmHM=",
    "MCowBQYDK2VwAyEAKdewBz5AHOuwJ9ImHCOlCQ5xgV8IXAr0JgLCObKQ5AA=",
];
/// Chave do pack da rede (`conteudo.js:14-16`): não confere manifesto, e as da loja não conferem o pack.
const NETWORK_KEYS: [&str; 1] = ["MCowBQYDK2VwAyEADRvqKApqa6Bs050Je1rm3Pdfm7AQnWG3Q9nAo5avaEY="];
/// Cabeçalho fixo do SPKI de uma chave Ed25519; os 32 bytes seguintes são a chave.
const SPKI_HEADER: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

pub struct Keys {
    pub store: Vec<[u8; 32]>,
    pub network: Vec<[u8; 32]>,
}

impl Keys {
    pub fn production() -> Keys {
        Keys {
            store: STORE_KEYS.into_iter().filter_map(raw_key).collect(),
            network: NETWORK_KEYS.into_iter().filter_map(raw_key).collect(),
        }
    }
}

/// Os 32 bytes da chave dentro do SPKI em base64.
pub fn raw_key(spki_b64: &str) -> Option<[u8; 32]> {
    let der = STANDARD.decode(spki_b64.trim()).ok()?;
    if der.len() != 44 || der[..12] != SPKI_HEADER[..] {
        return None;
    }
    der[12..].try_into().ok()
}

/// Como o `Buffer.from(…, 'base64')` do Node: aceita sem `=` e o alfabeto de URL.
pub fn decode(signature: &str) -> Option<Vec<u8>> {
    // O Node ignora espaço em branco no meio do base64.
    let s: String = signature.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let s = s.as_str();
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD].iter().find_map(|e| e.decode(s).ok())
}

/// Assinatura que não decodifica conta como "não confere", nunca como erro.
pub fn verify_any(data: &[u8], signature_b64: &str, keys: &[[u8; 32]]) -> bool {
    let Some(sig) = decode(signature_b64) else { return false };
    keys.iter().any(|k| UnparsedPublicKey::new(&ED25519, k).verify(data, &sig).is_ok())
}

#[cfg(test)]
pub(crate) mod test_keys {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    /// Par novo a cada teste: nenhuma chave privada fica no repositório.
    pub fn pair() -> (Ed25519KeyPair, [u8; 32]) {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let raw: [u8; 32] = kp.public_key().as_ref().try_into().unwrap();
        (kp, raw)
    }

    pub fn sign(kp: &Ed25519KeyPair, data: &[u8]) -> String {
        STANDARD.encode(kp.sign(data).as_ref())
    }

    pub fn spki(raw: &[u8; 32]) -> String {
        let mut der = super::SPKI_HEADER.to_vec();
        der.extend_from_slice(raw);
        STANDARD.encode(der)
    }
}

#[cfg(test)]
mod tests {
    use super::test_keys::{pair, sign, spki};
    use super::*;

    #[test]
    fn production_keys_parse() {
        let k = Keys::production();
        assert_eq!((k.store.len(), k.network.len()), (2, 1));
    }

    #[test]
    fn foreign_key_does_not_verify() {
        let (kp, _) = pair();
        assert!(!verify_any(b"conteudo", &sign(&kp, b"conteudo"), &Keys::production().store));
    }

    #[test]
    fn network_list_verifies_only_with_its_key() {
        let (kp, raw) = pair();
        let key = raw_key(&spki(&raw)).unwrap();
        assert_eq!(key, raw);
        let s = sign(&kp, b"oblyvium-rede 1");
        assert!(verify_any(b"oblyvium-rede 1", &s, &[key]));
        assert!(!verify_any(b"oblyvium-rede 1", &s, &Keys::production().store));
        assert!(!verify_any(b"oblyvium-rede 2", &s, &[key]));
    }

    #[test]
    fn signature_base64_is_lenient_and_junk_does_not_verify() {
        let (kp, raw) = pair();
        let bytes = STANDARD.decode(sign(&kp, b"x")).unwrap();
        assert!(verify_any(b"x", &format!(" {}\n", URL_SAFE_NO_PAD.encode(&bytes)), &[raw]));
        assert!(verify_any(b"x", &STANDARD_NO_PAD.encode(&bytes), &[raw]));
        let b64 = STANDARD.encode(&bytes);
        assert!(verify_any(b"x", &format!("{}\r\n {}\n", &b64[..40], &b64[40..]), &[raw]));
        assert!(!verify_any(b"x", "não é base64", &[raw]));
        assert!(!verify_any(b"x", "", &[raw]));
    }

    #[test]
    fn spki_with_wrong_header_or_length_is_refused() {
        assert_eq!(raw_key("AAAA"), None);
        assert_eq!(raw_key(&STANDARD.encode([0u8; 44])), None);
    }
}
