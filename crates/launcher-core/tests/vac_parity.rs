#![cfg(vac_native)]

use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn native_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("vac-native")
}

fn release() -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(native_dir().join("release-key.json")).unwrap()).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn prove_is_hmac_sha256_with_the_release_key() {
    let key = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(release()["key"].as_str().unwrap())
        .unwrap();
    for len in [0usize, 1, 63, 64, 65, 4096] {
        let data: Vec<u8> = (0..len).map(|i| (i * 31 + 7) as u8).collect();
        let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
        mac.update(&data);
        let expected = mac.finalize().into_bytes();
        assert_eq!(&launcher_core::vac::prove(&data).unwrap()[..], &expected[..], "len {len}");
    }
}

#[test]
fn open_bundle_returns_the_sealed_agent_and_mod() {
    let sealed = std::fs::read(native_dir().join("vac.bin")).unwrap();
    let plain = launcher_core::vac::open_bundle(&sealed).expect("abrir");
    let agent_len = u32::from_be_bytes(plain[..4].try_into().unwrap()) as usize;
    let (agent, module) = plain[4..].split_at(agent_len);
    let mut h = Sha256::new();
    h.update(Sha256::digest(agent));
    h.update(Sha256::digest(module));
    assert_eq!(hex(&h.finalize()), release()["vac"].as_str().unwrap());
}

#[test]
fn open_bundle_refuses_tampered_cipher_and_tag() {
    let sealed = std::fs::read(native_dir().join("vac.bin")).unwrap();
    let mut cipher = sealed.clone();
    *cipher.last_mut().unwrap() ^= 1;
    assert!(launcher_core::vac::open_bundle(&cipher).is_none());
    let mut tag = sealed;
    tag[12] ^= 1;
    assert!(launcher_core::vac::open_bundle(&tag).is_none());
}
