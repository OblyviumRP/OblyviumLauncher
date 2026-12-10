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

/// Grava o agente (`u32` grande-endian com o tamanho, depois os bytes) e o mod (o resto) em `dir`.
fn split(plain: &[u8], dir: &std::path::Path, name: &dyn Fn() -> std::io::Result<String>) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let bad = || std::io::Error::other("vac.bin menor que o tamanho que declara");
    let len = u32::from_be_bytes(plain.get(..4).ok_or_else(bad)?.try_into().map_err(|_| bad())?) as usize;
    let agent_bytes = plain.get(4..4 + len).ok_or_else(bad)?;
    std::fs::create_dir_all(dir)?;
    let agent = dir.join(format!("{}.jar", name()?));
    let module = dir.join(format!("{}.jar", name()?));
    std::fs::write(&agent, agent_bytes)?;
    std::fs::write(&module, &plain[4 + len..])?;
    Ok((agent, module))
}

/// Sem fonte de aleatório é erro, como o `randomBytes` da 5.x (nomes iguais fariam o mod sobrescrever o agente).
fn random_name() -> std::io::Result<String> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 8];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| std::io::Error::other("sem fonte de aleatório"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// O `vac.bin` do build, embutido quando o build-c.cjs gerou `vac-native/` (o mesmo arquivo que a 5.x leva nos recursos).
#[cfg(vac_bundle)]
const BUNDLE: Option<&[u8]> = Some(include_bytes!("../vac-native/vac.bin"));
#[cfg(not(vac_bundle))]
const BUNDLE: Option<&[u8]> = None;

/// Decifra e grava agente e mod em `dir`; a cópia decifrada é zerada antes de sair.
fn unpack_sealed(sealed: &[u8], dir: &std::path::Path) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let mut plain = open_bundle(sealed).ok_or_else(|| std::io::Error::other("vac.bin inválido"))?;
    let out = split(&plain, dir, &random_name);
    plain.fill(0);
    out
}

/// `unpackVac` da 5.x: agente e mod do `vac.bin` em `dir` com nomes aleatórios. `None` sem o módulo ou sem o
/// arquivo (o jogo abre sem o VAC, como na 5.x).
pub fn unpack(bundle: &std::path::Path, dir: &std::path::Path) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    if !available() || !bundle.exists() {
        return Ok(None);
    }
    unpack_sealed(&std::fs::read(bundle)?, dir).map(Some)
}

/// O `unpack` com o `vac.bin` embutido no executável.
pub fn unpack_built_in(dir: &std::path::Path) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    match BUNDLE {
        Some(sealed) if available() => unpack_sealed(sealed, dir).map(Some),
        _ => Ok(None),
    }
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
    #[test]
    fn split_writes_agent_and_mod() {
        let dir = tempfile::tempdir().unwrap();
        let mut plain = vec![0, 0, 0, 2];
        plain.extend_from_slice(b"AGmod");
        let n = std::cell::Cell::new(0);
        let name = || {
            n.set(n.get() + 1);
            Ok(format!("n{}", n.get()))
        };
        let (agent, m) = split(&plain, &dir.path().join("x"), &name).unwrap();
        assert_eq!(std::fs::read(&agent).unwrap(), b"AG");
        assert_eq!(std::fs::read(&m).unwrap(), b"mod");
        assert_eq!(agent.file_name().unwrap(), "n1.jar");
        assert!(split(&[0, 0, 0, 9, 1], dir.path(), &name).is_err(), "menor que o tamanho declarado");
        assert!(split(&[0, 0], dir.path(), &name).is_err());
    }

    #[test]
    fn unpack_without_bundle_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unpack(&dir.path().join("vac.bin"), dir.path()).unwrap(), None);
    }

    #[cfg(all(vac_native, vac_bundle))]
    #[test]
    fn built_in_bundle_unpacks_like_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vac-native").join("vac.bin");
        let (a1, m1) = unpack(&file, &tmp.path().join("arquivo")).unwrap().unwrap();
        let (a2, m2) = unpack_built_in(&tmp.path().join("embutido")).unwrap().unwrap();
        assert_eq!(std::fs::read(a1).unwrap(), std::fs::read(a2).unwrap());
        assert_eq!(std::fs::read(m1).unwrap(), std::fs::read(m2).unwrap());
    }

    #[cfg(not(all(vac_native, vac_bundle)))]
    #[test]
    fn without_the_vac_sources_the_game_opens_without_vac() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(unpack_built_in(tmp.path()).unwrap().is_none());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
