//! Predefinições de desempenho: Leve, Equilibrado, Alto e Personalizado (o que o jogador fez à mão).

use super::ram::{self, GB};

pub const IDS: [&str; 4] = ["light", "balanced", "high", "custom"];
pub const CUSTOM: &str = "custom";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub ram_gb: f64,
    /// Só nos modpacks do jogador: o servidor oficial usa os argumentos da distribuição.
    pub jvm_args: &'static str,
    /// `options.txt`, só em modpack com Sodium ou Embeddium.
    pub render_distance: u32,
    pub fancy: bool,
}

pub fn spec(id: &str) -> Option<Spec> {
    match id {
        "light" => Some(Spec { ram_gb: 3.0, jvm_args: "-XX:+UseG1GC", render_distance: 6, fancy: false }),
        "balanced" => Some(Spec {
            ram_gb: 4.0,
            jvm_args: "-XX:+UseG1GC -XX:MaxGCPauseMillis=50 -XX:+ParallelRefProcEnabled",
            render_distance: 10,
            fancy: false,
        }),
        "high" => Some(Spec {
            ram_gb: 6.0,
            jvm_args: "-XX:+UseG1GC -XX:MaxGCPauseMillis=50 -XX:+ParallelRefProcEnabled -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=30 -XX:G1ReservePercent=20",
            render_distance: 16,
            fancy: true,
        }),
        _ => None,
    }
}

pub fn is_valid(id: &str) -> bool {
    IDS.contains(&id)
}

/// Até 8 GB, Leve; até 16 GB, Equilibrado; acima, Alto.
pub fn suggested(total: u64) -> &'static str {
    match total {
        t if t <= 8 * GB + GB / 2 => "light",
        t if t <= 16 * GB + GB / 2 => "balanced",
        _ => "high",
    }
}

/// A memória do preset, nunca acima do que este PC aguenta (`absolute_max_ram`).
pub fn ram_gb(id: &str, total: u64) -> Option<f64> {
    spec(id).map(|s| s.ram_gb.min(ram::absolute_max_ram(total).max(1.0)))
}

/// Troca só `renderDistance` e o modo gráfico (`graphicsMode`, ou `fancyGraphics` nas versões antigas); o resto fica.
pub fn apply_options(options: &str, s: &Spec) -> String {
    let mut seen = (false, false, false);
    let mut out: Vec<String> = options
        .lines()
        .map(|line| match line.split_once(':') {
            Some(("renderDistance", _)) => {
                seen.0 = true;
                format!("renderDistance:{}", s.render_distance)
            }
            Some(("graphicsMode", _)) => {
                seen.1 = true;
                format!("graphicsMode:{}", u8::from(s.fancy))
            }
            Some(("fancyGraphics", _)) => {
                seen.2 = true;
                format!("fancyGraphics:{}", s.fancy)
            }
            _ => line.to_string(),
        })
        .collect();
    if !seen.0 {
        out.push(format!("renderDistance:{}", s.render_distance));
    }
    if !seen.1 && !seen.2 {
        out.push(format!("graphicsMode:{}", u8::from(s.fancy)));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Sodium ou Embeddium ligado na pasta de mods (só então o preset mexe no `options.txt`).
pub fn has_render_mod(mod_files: &[String]) -> bool {
    mod_files.iter().any(|f| {
        let f = f.to_lowercase();
        f.ends_with(".jar") && (f.contains("sodium") || f.contains("embeddium"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_follows_the_pc_memory() {
        assert_eq!(suggested(8 * GB), "light");
        assert_eq!(suggested(16 * GB), "balanced");
        assert_eq!(suggested(15 * GB + GB / 2), "balanced", "16 GB que o Windows mostra como 15,9");
        assert_eq!(suggested(32 * GB), "high");
    }

    #[test]
    fn ram_never_passes_what_the_pc_can_give() {
        assert_eq!(ram_gb("high", 32 * GB), Some(6.0));
        assert_eq!(ram_gb("high", 4 * GB), Some(3.0), "4 GB: reserva 1 GB, sobra 3");
        assert_eq!(ram_gb("custom", 32 * GB), None);
        assert_eq!(ram_gb("x", 32 * GB), None);
    }

    #[test]
    fn options_change_only_render_distance_and_graphics() {
        let s = spec("high").unwrap();
        let out = apply_options("version:3953\nrenderDistance:8\ngraphicsMode:0\nlang:pt_br", &s);
        assert_eq!(out, "version:3953\nrenderDistance:16\ngraphicsMode:1\nlang:pt_br\n");
        let old = apply_options("fancyGraphics:true\nrenderDistance:12", &spec("light").unwrap());
        assert_eq!(old, "fancyGraphics:false\nrenderDistance:6\n", "versão antiga: fancyGraphics, sem graphicsMode novo");
        assert_eq!(apply_options("", &spec("balanced").unwrap()), "renderDistance:10\ngraphicsMode:0\n", "sem options.txt ainda");
    }

    #[test]
    fn render_mod_is_sodium_or_embeddium_jar() {
        assert!(has_render_mod(&["sodium-fabric-0.6.5.jar".into()]));
        assert!(has_render_mod(&["Embeddium-1.0.jar".into()]));
        assert!(!has_render_mod(&["sodium-0.6.jar.disabled".into(), "lithium.jar".into()]));
    }
}
