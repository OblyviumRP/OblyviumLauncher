//! Ids Maven do helios (`MavenUtil`), comparação de versão do Minecraft (`mcVersionAtLeast`) e as conversões do
//! JS que os argumentos do jogo usam.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// `MavenUtil.ID_REGEX`, sem âncora como no helios.
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([^@:]+):([^@:]+):?([^@:]+)?:?(?:([^@:]+))?:?(?:@{1}([^@:]+))?").expect("regex"));

pub struct Maven<'a> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub version: Option<&'a str>,
    pub classifier: Option<&'a str>,
    /// `jar` quando o id não tem `@extensão`.
    pub extension: &'a str,
}

pub fn parts(id: &str) -> Option<Maven<'_>> {
    let c = ID.captures(id)?;
    Some(Maven {
        group: c.get(1)?.as_str(),
        artifact: c.get(2)?.as_str(),
        version: c.get(3).map(|m| m.as_str()),
        classifier: c.get(4).map(|m| m.as_str()),
        extension: c.get(5).map_or("jar", |m| m.as_str()),
    })
}

/// `getExtensionlessMavenIdentifier`: `grupo:artefato:versão[:classificador]`. Sem versão o JS escreve "undefined".
pub fn extensionless(id: &str) -> String {
    match parts(id) {
        Some(m) => format!(
            "{}:{}:{}{}",
            m.group,
            m.artifact,
            m.version.unwrap_or("undefined"),
            m.classifier.map(|c| format!(":{c}")).unwrap_or_default()
        ),
        None => id.to_string(),
    }
}

/// `getMavenIdentifier`: o de cima com `@extensão`.
pub fn full(id: &str) -> String {
    match parts(id) {
        Some(m) => format!("{}@{}", extensionless(id), m.extension),
        None => id.to_string(),
    }
}

/// `parseInt` do JS na base 10: espaços, sinal e os dígitos do começo. Sem dígito é NaN (`None`).
pub fn parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let v: f64 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `Number(texto)` do JS: vazio é 0; o que não é número é NaN.
pub fn number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    // `f64::parse` aceita `inf` e `nan`; o `Number` do JS não.
    if !t.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}

/// `mcVersionAtLeast(desired, actual)` do helios. Comparação com NaN não decide; no fim vale.
pub fn mc_version_at_least(desired: &str, actual: &str) -> bool {
    let act: Vec<&str> = actual.split('.').collect();
    for (i, d) in desired.split('.').enumerate() {
        let a = act.get(i).copied().unwrap_or("0");
        if let (Some(a), Some(d)) = (parse_int(a), parse_int(d)) {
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

/// `String(valor)` do JS, que é o que o `spawn` faz com cada argumento.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maven_ids_like_helios() {
        let f = "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal";
        assert_eq!(extensionless(f), f);
        assert_eq!(full(f), format!("{f}@jar"));
        assert_eq!(full("com.exemplo:minimapa:1.0@litemod"), "com.exemplo:minimapa:1.0@litemod");
        assert_eq!(extensionless("com.exemplo:minimapa:1.0@litemod"), "com.exemplo:minimapa:1.0");
        assert_eq!(extensionless("com.exemplo:c:1.0:client@zip"), "com.exemplo:c:1.0:client");
        assert_eq!(extensionless("g:a"), "g:a:undefined", "sem versão o JS escreve undefined");
        let p = parts("g:a:1:c@zip").unwrap();
        assert_eq!((p.group, p.artifact, p.version, p.classifier, p.extension), ("g", "a", Some("1"), Some("c"), "zip"));
        assert!(parts("sem-dois-pontos").is_none());
    }

    #[test]
    fn version_at_least_like_mojang_utils() {
        assert!(mc_version_at_least("1.13", "26.3"));
        assert!(mc_version_at_least("1.13", "1.13"));
        assert!(mc_version_at_least("1.17", "1.20.1"));
        assert!(!mc_version_at_least("1.13", "1.7.10"));
        assert!(!mc_version_at_least("1.20", "1.19.4"));
        assert!(mc_version_at_least("1.20", "1.20"), "a parte que falta conta como 0");
        assert!(mc_version_at_least("1.13", "x.y"), "NaN não decide e no fim vale");
    }

    #[test]
    fn js_number_parsing() {
        assert_eq!(parse_int("10abc"), Some(10.0));
        assert_eq!(parse_int("  -3"), Some(-3.0));
        assert_eq!(parse_int("abc"), None);
        assert_eq!(number(""), 0.0);
        assert_eq!(number(" 25570 "), 25570.0);
        assert!(number("1614a").is_nan());
        assert!(number("inf").is_nan() && number("NaN").is_nan());
    }

    #[test]
    fn js_string_of_values() {
        assert_eq!(js_string(&json!("a")), "a");
        assert_eq!(js_string(&json!(1280)), "1280");
        assert_eq!(js_string(&json!(true)), "true");
        assert_eq!(js_string(&json!(null)), "null");
        assert_eq!(js_string(&json!(["a", 1, null])), "a,1,");
        assert_eq!(js_string(&json!({"a": 1})), "[object Object]");
    }
}
