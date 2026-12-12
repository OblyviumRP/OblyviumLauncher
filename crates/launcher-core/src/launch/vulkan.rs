//! Checagem de Vulkan antes de abrir um servidor Vulkan (`vulkan.js` da 5.x): sem o loader do Vulkan ou sem
//! `VK_KHR_surface` o jogo não abre. A 5.x fazia a sonda num PowerShell; aqui o `vulkan-1.dll` é carregado direto.
//! Um driver com defeito que quebre na sonda derruba o processo que a roda: a 4c decide se roda num processo à parte.

/// O que impede o Vulkan (`sem-loader` e `sem-suporte` na 5.x). Erro na sonda não impede: `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NoLoader,
    NoSupport,
}

/// Só servidores com "vulkan" no id passam pela checagem (`vulkanProblem` do backend da 5.x).
pub fn applies(server_id: &str) -> bool {
    server_id.to_lowercase().contains("vulkan")
}

#[cfg_attr(not(windows), allow(dead_code))]
const SURFACE: &[u8] = b"VK_KHR_surface";
/// `VkExtensionProperties`: nome de 256 bytes e a versão (u32).
#[cfg_attr(not(windows), allow(dead_code))]
const PROPERTIES: usize = 260;

/// Alguma das `count` primeiras `VkExtensionProperties` de `buf` se chama `VK_KHR_surface`?
#[cfg_attr(not(windows), allow(dead_code))]
fn has_surface(buf: &[u8], count: usize) -> bool {
    buf.as_chunks::<PROPERTIES>().0.iter().take(count).any(|p| {
        let name = &p[..256];
        let end = name.iter().position(|&b| b == 0).unwrap_or(256);
        &name[..end] == SURFACE
    })
}

/// Resultado guardado depois da primeira sonda, como na 5.x.
#[cfg(windows)]
pub fn problem() -> Option<Problem> {
    static CACHE: std::sync::OnceLock<Option<Problem>> = std::sync::OnceLock::new();
    *CACHE.get_or_init(probe)
}

/// Fora do Windows não há checagem.
#[cfg(not(windows))]
pub fn problem() -> Option<Problem> {
    None
}

#[cfg(windows)]
type Enumerate = unsafe extern "system" fn(layer: *const u8, count: *mut u32, props: *mut u8) -> i32;

/// O `PROBE_PS` da 5.x: sem o dll (ou sem conseguir carregar) é `NoLoader`; função ausente ou segunda chamada com
/// erro é erro (`None`).
#[cfg(windows)]
fn probe() -> Option<Problem> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let name: Vec<u16> = "vulkan-1.dll".encode_utf16().chain([0]).collect();
    // SAFETY: nome terminado em zero; o módulo é liberado no fim.
    let lib = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if lib.is_null() {
        return Some(Problem::NoLoader);
    }
    // SAFETY: lib é um módulo carregado e o nome termina em zero.
    let f = unsafe { GetProcAddress(lib, c"vkEnumerateInstanceExtensionProperties".as_ptr().cast()) };
    let out = if f.is_null() {
        None
    } else {
        // SAFETY: é a função do Vulkan com essa assinatura (VKAPI_CALL é a convenção "system").
        enumerate(unsafe { std::mem::transmute::<*mut c_void, Enumerate>(f) })
    };
    // SAFETY: lib veio do LoadLibraryExW acima e não é mais usado.
    unsafe { FreeLibrary(lib) };
    out
}

#[cfg(windows)]
fn enumerate(f: Enumerate) -> Option<Problem> {
    let mut count = 0u32;
    // SAFETY: camada nula e lista nula pedem só a quantidade.
    if unsafe { f(std::ptr::null(), &mut count, std::ptr::null_mut()) } != 0 || count == 0 {
        return Some(Problem::NoSupport);
    }
    let mut buf = vec![0u8; count as usize * PROPERTIES];
    // SAFETY: buf tem lugar para `count` VkExtensionProperties de 260 bytes.
    if unsafe { f(std::ptr::null(), &mut count, buf.as_mut_ptr()) } != 0 {
        return None;
    }
    if has_surface(&buf, count as usize) { None } else { Some(Problem::NoSupport) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(names: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; names.len() * PROPERTIES];
        for (i, n) in names.iter().enumerate() {
            b[i * PROPERTIES..][..n.len()].copy_from_slice(n.as_bytes());
        }
        b
    }

    #[test]
    fn surface_is_found_by_its_exact_name() {
        assert!(has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface"]), 2));
        assert!(!has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface_x"]), 2));
        assert!(!has_surface(&props(&["VK_KHR_win32_surface", "VK_KHR_surface"]), 1), "só as `count` primeiras");
    }

    #[test]
    fn only_vulkan_servers_are_checked() {
        assert!(applies("OblyviumVulkan"));
        assert!(!applies("oblyvium"));
    }

    /// Mesma resposta que o `vulkanProblem` da 5.x (o vulkan.js de verdade, rodado pelo node) nesta máquina.
    #[cfg(windows)]
    #[test]
    #[ignore = "roda o node e o PowerShell; rodar com --ignored"]
    fn same_answer_as_the_5x_probe() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let out = std::process::Command::new("node")
            .current_dir(root)
            .args(["-e", "require('./app/assets/js/vulkan').vulkanProblem().then(r => console.log(String(r)))"])
            .output()
            .unwrap();
        let js = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let expected = match js.as_str() {
            "sem-loader" => Some(Problem::NoLoader),
            "sem-suporte" => Some(Problem::NoSupport),
            _ => None,
        };
        println!("5.x: {js}; Rust: {:?}", problem());
        assert_eq!(problem(), expected);
    }
}
