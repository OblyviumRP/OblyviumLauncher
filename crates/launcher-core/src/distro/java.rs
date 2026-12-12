//! Java de cada servidor (helios-core: parseEffectiveJavaOptions e mcVersionAtLeast; javadefaults.js).

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct JavaOptions {
    /// Faixa aceita, como ">=21.x".
    pub supported: String,
    pub suggested_major: u64,
    pub distribution: String,
}

/// `process.platform` do Node, que é o que a distribuição usa.
pub fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        os => os,
    }
}

/// `process.arch` do Node.
pub fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        arch => arch,
    }
}

/// `parseInt` do JS: espaços à esquerda, sinal e os dígitos do começo. Sem dígito é NaN, aqui `None`.
fn parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let (neg, rest) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: i64 = digits.parse().ok()?;
    Some(if neg { -n } else { n })
}

/// `mcVersionAtLeast` do helios: compara pedaço a pedaço; um pedaço que não é número não decide.
pub fn mc_version_at_least(desired: &str, actual: &str) -> bool {
    let actual: Vec<&str> = actual.split('.').collect();
    for (i, d) in desired.split('.').enumerate() {
        let a = actual.get(i).copied().unwrap_or("0");
        if let (Some(d), Some(a)) = (parse_int(d), parse_int(a)) {
            if a > d {
                return true;
            }
            if a < d {
                return false;
            }
        }
    }
    true
}

/// Java do servidor para esta plataforma (helios: parseEffectiveJavaOptions).
pub fn effective(server: &Value, platform: &str, arch: &str) -> JavaOptions {
    let jo = &server["javaOptions"];
    let mut exact = None;
    let mut same_platform = None;
    for o in jo["platformOptions"].as_array().into_iter().flatten() {
        if o["platform"].as_str() == Some(platform) {
            if o["architecture"].as_str() == Some(arch) {
                exact = Some(o);
            } else {
                // Como no helios: outra arquitetura da mesma plataforma também cai aqui, e a última vence.
                same_platform = Some(o);
            }
        }
    }
    // A opção mais específica substitui os três campos de uma vez, mesmo os que ela não traz.
    let chosen = exact.or(same_platform).unwrap_or(jo);
    let mc = server["minecraftVersion"].as_str().unwrap_or_default();
    let (range, major) = if mc_version_at_least("1.20.5", mc) {
        (">=21.x", 21)
    } else if mc_version_at_least("1.17", mc) {
        (">=17.x", 17)
    } else {
        ("8.x", 8)
    };
    let dist = if platform == "darwin" { "CORRETTO" } else { "TEMURIN" };
    JavaOptions {
        supported: chosen["supported"].as_str().unwrap_or(range).to_string(),
        suggested_major: chosen["suggestedMajor"].as_u64().unwrap_or(major),
        distribution: chosen["distribution"].as_str().unwrap_or(dist).to_string(),
    }
}

/// Minecraft 26 em diante pede Java 25 (javadefaults.js: requiredJava).
pub fn required_java(mc: &str) -> Option<(&'static str, u64)> {
    let major = parse_int(mc.split('.').next().unwrap_or_default())?;
    (major >= 26).then_some((">=25.x", 25))
}

/// O servidor escolheu o Java na distribuição (javadefaults.js: hasExplicitJava). Só `ram` não conta.
pub fn has_explicit_java(jo: &Value) -> bool {
    !jo.is_null()
        && (!jo["supported"].is_null()
            || !jo["suggestedMajor"].is_null()
            || jo["platformOptions"].as_array().is_some_and(|a| !a.is_empty()))
}

/// javadefaults.js: apply, para um servidor.
pub fn with_defaults_for_new_versions(server: &Value, mut eff: JavaOptions) -> JavaOptions {
    if !has_explicit_java(&server["javaOptions"]) {
        if let Some((supported, major)) = required_java(server["minecraftVersion"].as_str().unwrap_or_default()) {
            eff.supported = supported.to_string();
            eff.suggested_major = major;
        }
    }
    eff
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts(supported: &str, major: u64, dist: &str) -> JavaOptions {
        JavaOptions { supported: supported.into(), suggested_major: major, distribution: dist.into() }
    }

    #[test]
    fn version_compare_like_helios() {
        assert!(mc_version_at_least("1.20.5", "1.21"));
        assert!(!mc_version_at_least("1.20.5", "1.20"));
        assert!(mc_version_at_least("1.17", "1.17"));
        assert!(mc_version_at_least("1.17", "26.1"));
        assert!(!mc_version_at_least("1.17", "1.16.5"));
    }

    #[test]
    fn default_java_follows_the_minecraft_version() {
        let e = |mc: &str| effective(&json!({ "minecraftVersion": mc }), "win32", "x64");
        assert_eq!(e("1.21.4"), opts(">=21.x", 21, "TEMURIN"));
        assert_eq!(e("1.20.5").suggested_major, 21);
        assert_eq!(e("1.20.4").suggested_major, 17);
        assert_eq!(e("1.18.2").supported, ">=17.x");
        assert_eq!(e("1.12.2"), opts("8.x", 8, "TEMURIN"));
        assert_eq!(effective(&json!({ "minecraftVersion": "1.21.4" }), "darwin", "arm64").distribution, "CORRETTO");
    }

    #[test]
    fn most_specific_platform_option_replaces_all_three_fields() {
        let s = json!({
            "minecraftVersion": "1.16.5",
            "javaOptions": {
                "supported": ">=17.x", "suggestedMajor": 17, "distribution": "ZULU",
                "platformOptions": [
                    { "platform": "win32", "supported": ">=21.x", "suggestedMajor": 21 },
                    { "platform": "win32", "architecture": "x64", "suggestedMajor": 22 }
                ]
            }
        });
        // A opção exata não traz `supported` nem `distribution`: eles caem no padrão, não no nível de cima.
        assert_eq!(effective(&s, "win32", "x64"), opts("8.x", 22, "TEMURIN"));
        // A opção x64 é a última da mesma plataforma, então vence também para arm64.
        assert_eq!(effective(&s, "win32", "arm64"), opts("8.x", 22, "TEMURIN"));
        assert_eq!(effective(&s, "linux", "x64"), opts(">=17.x", 17, "ZULU"));
    }

    #[test]
    fn minecraft_26_and_later_need_java_25() {
        for mc in ["26.1", "26.2", "27"] {
            assert_eq!(required_java(mc), Some((">=25.x", 25)), "{mc}");
        }
        for mc in ["1.21.4", "1.20.1", "1.12.2", "1.7.10", "", "snapshot"] {
            assert_eq!(required_java(mc), None, "{mc}");
        }
    }

    #[test]
    fn java_25_default_respects_explicit_java_options() {
        let eff = opts(">=21.x", 21, "TEMURIN");
        let with = |jo: serde_json::Value| json!({ "minecraftVersion": "26.2", "javaOptions": jo });
        let mc26 = json!({ "minecraftVersion": "26.2" });
        assert_eq!(with_defaults_for_new_versions(&mc26, eff.clone()), opts(">=25.x", 25, "TEMURIN"));
        assert_eq!(with_defaults_for_new_versions(&json!({ "minecraftVersion": "1.20.1" }), eff.clone()), eff);
        assert_eq!(with_defaults_for_new_versions(&with(json!({ "supported": ">=26.x", "suggestedMajor": 26 })), eff.clone()), eff);
        let platform = with(json!({ "platformOptions": [{ "platform": "win32", "suggestedMajor": 24 }] }));
        assert_eq!(with_defaults_for_new_versions(&platform, eff.clone()), eff);
        // Só `ram` não é escolher o Java.
        assert_eq!(with_defaults_for_new_versions(&with(json!({ "ram": { "minimum": 4096 } })), eff.clone()).suggested_major, 25);
        let once = with_defaults_for_new_versions(&mc26, eff);
        assert_eq!(with_defaults_for_new_versions(&mc26, once).suggested_major, 25);
    }
}
