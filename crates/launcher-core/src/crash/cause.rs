//! A causa provável de uma queda, lida no log e no crash report: o jogador vê o que fazer antes de pedir ajuda.

/// Regras na ordem de prioridade: falta de memória derruba tudo e aparece junto de outros erros.
const RULES: [(&str, &[&str]); 4] = [
    (
        "memory",
        &["java.lang.outofmemoryerror", "could not reserve enough space for", "insufficient memory for the java runtime"],
    ),
    (
        "java",
        &["unsupportedclassversionerror", "compiled by a more recent version of the java runtime", "unsupported java version"],
    ),
    (
        "missingMod",
        &["missing or unsupported mandatory dependencies", "which is missing!", "incompatible mod set", "missing mods:"],
    ),
    (
        "driver",
        &["pixel format not accelerated", "glfw error 65542", "the driver does not appear to support opengl", "atio6axx.dll", "nvoglv64.dll", "ig9icd64.dll", "ig7icd64.dll", "ig75icd64.dll"],
    ),
];

/// `memory`, `java`, `missingMod` ou `driver`; `None` quando nada no texto aponta uma causa conhecida.
pub fn probable_cause(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    RULES.iter().find(|(_, needles)| needles.iter().any(|n| text.contains(n))).map(|(cause, _)| *cause)
}

#[cfg(test)]
mod tests {
    use super::probable_cause;

    #[test]
    fn known_failures_point_to_what_to_do() {
        assert_eq!(probable_cause("Exception in thread \"main\" java.lang.OutOfMemoryError: Java heap space"), Some("memory"));
        assert_eq!(probable_cause("Error occurred during initialization of VM\nCould not reserve enough space for 8388608KB object heap"), Some("memory"));
        assert_eq!(
            probable_cause("java.lang.UnsupportedClassVersionError: net/minecraft/client/main/Main has been compiled by a more recent version of the Java Runtime (class file version 65.0)"),
            Some("java")
        );
        assert_eq!(probable_cause("Mod 'Create' (create) 0.5.1 requires version 0.12 of 'Flywheel' (flywheel), which is missing!"), Some("missingMod"));
        assert_eq!(probable_cause("Missing or unsupported mandatory dependencies:\n\tMod ID: 'jei'"), Some("missingMod"));
        assert_eq!(probable_cause("EXCEPTION_ACCESS_VIOLATION (0xc0000005)\n# C  [atio6axx.dll+0x1a2b]"), Some("driver"));
        assert_eq!(probable_cause("GLFW error 65542: WGL: The driver does not appear to support OpenGL"), Some("driver"));
    }

    #[test]
    fn memory_wins_over_other_errors_and_unknown_text_has_no_cause() {
        assert_eq!(probable_cause("which is missing!\njava.lang.OutOfMemoryError"), Some("memory"));
        assert_eq!(probable_cause("[Render thread/ERROR]: Something odd happened"), None);
    }
}
