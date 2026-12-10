//! Prova e pacote do VAC. As chaves ficam no código em C do VacOblyvium (cripto.c + release_c.c), compilado
//! pelo build.rs quando o build-c.cjs gerou `vac-native/`; a chave nunca passa pela memória do Rust.

/// Maior entrada aceita por `prove` (a mesma do vac_release.node).
pub const MAX_PROOF_INPUT: usize = 4096;
/// Maior `vac.bin` aceito por `open_bundle`.
pub const MAX_BUNDLE: usize = 64 * 1024 * 1024;
/// IV (12) + tag (16) antes da cifra no `vac.bin`.
#[cfg_attr(not(vac_native), allow(dead_code))]
const SEAL_HEADER: usize = 28;

#[cfg(vac_native)]
mod ffi {
    extern "C" {
        pub fn vac_provar(data: *const u8, len: usize, mac: *mut u8) -> i32;
        pub fn vac_abrir(sealed: *const u8, len: usize, out: *mut u8) -> i32;
    }
}

/// O build tem a chave desta versão.
pub fn available() -> bool {
    cfg!(vac_native)
}

/// HMAC-SHA256 da entrada com a chave da versão. `None` sem o módulo ou com entrada maior que 4096 bytes.
#[cfg(vac_native)]
pub fn prove(data: &[u8]) -> Option<[u8; 32]> {
    if data.len() > MAX_PROOF_INPUT {
        return None;
    }
    let mut mac = [0u8; 32];
    // SAFETY: data vale por data.len() bytes e mac tem os 32 que vac_provar grava.
    let ok = unsafe { ffi::vac_provar(data.as_ptr(), data.len(), mac.as_mut_ptr()) };
    (ok == 1).then_some(mac)
}

#[cfg(not(vac_native))]
pub fn prove(_data: &[u8]) -> Option<[u8; 32]> {
    None
}

/// Decifra o `vac.bin` (AES-256-GCM: iv ‖ tag ‖ cifra). `None` sem o módulo, com tamanho fora de
/// 29 bytes a 64 MiB ou com a tag errada.
#[cfg(vac_native)]
pub fn open_bundle(sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() <= SEAL_HEADER || sealed.len() > MAX_BUNDLE {
        return None;
    }
    let mut out = vec![0u8; sealed.len() - SEAL_HEADER];
    // SAFETY: sealed vale por sealed.len() bytes e out tem os len - 28 que vac_abrir grava.
    let ok = unsafe { ffi::vac_abrir(sealed.as_ptr(), sealed.len(), out.as_mut_ptr()) };
    (ok == 1).then_some(out)
}

#[cfg(not(vac_native))]
pub fn open_bundle(_sealed: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_proof_input_over_4096_bytes() {
        assert!(prove(&vec![0u8; MAX_PROOF_INPUT + 1]).is_none());
    }

    #[test]
    fn refuses_bundle_without_room_for_iv_and_tag() {
        assert!(open_bundle(&[0u8; 28]).is_none());
    }

    #[cfg(not(vac_native))]
    #[test]
    fn without_native_sources_there_is_no_proof() {
        assert!(!available());
        assert!(prove(b"nonce").is_none());
    }
}
