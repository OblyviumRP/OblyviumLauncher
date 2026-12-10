//! Formatos de texto do conteúdo: manifesto da loja (`lerManifesto`) e lista do pack da rede (`lerRede`).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFile {
    pub sha256: String,
    /// `None` se o número não vale (a 5.x guarda `NaN`).
    pub size: Option<u64>,
    /// Lido e guardado, mas o launcher nunca usa: quem lê a loja é o jogo.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkList {
    pub sha256: String,
    pub size: Option<u64>,
    /// sha1 que o pack "cobre", gravados em `cobre.txt` para o jogo.
    pub covers: Vec<String>,
}

fn lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_sha256(s: &str) -> bool {
    lower_hex(s, 64)
}

pub fn is_sha1(s: &str) -> bool {
    lower_hex(s, 40)
}

/// `oblyvium-manifesto 1`; linhas 1–3 ignoradas; depois `arquivo <sha256> <tamanho> <caminho com espaços>`.
/// Separa só por `\n`: com CRLF a primeira linha não bate e o manifesto é recusado, como na 5.x.
pub fn parse_manifest(text: &str) -> Result<Vec<StoreFile>, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines[0] != "oblyvium-manifesto 1" {
        return Err("manifesto inválido".into());
    }
    let mut out = Vec::new();
    for line in lines.iter().skip(4) {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() < 4 || parts[0] != "arquivo" || !is_sha256(parts[1]) {
            return Err(format!("linha inválida no manifesto: {line}"));
        }
        out.push(StoreFile { sha256: parts[1].into(), size: parts[2].parse().ok(), path: parts[3..].join(" ") });
    }
    Ok(out)
}

/// `oblyvium-rede 1`, depois `pack <sha256> <tamanho>` (o último vale) e `cobre <sha1>`. Linhas aparadas
/// (CRLF serve) e vazias puladas.
pub fn parse_network(text: &str) -> Result<NetworkList, String> {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.first() != Some(&"oblyvium-rede 1") {
        return Err("lista do pack da rede inválida".into());
    }
    let mut pack = None;
    let mut covers = Vec::new();
    for line in &lines[1..] {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            ["pack", h, size] if is_sha256(h) => pack = Some((h.to_string(), size.parse().ok())),
            ["cobre", h] if is_sha1(h) => covers.push(h.to_string()),
            _ => return Err(format!("linha inválida na lista do pack da rede: {line}")),
        }
    }
    let (sha256, size) = pack.ok_or("lista do pack da rede sem pack")?;
    Ok(NetworkList { sha256, size, covers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_reads_paths_and_hashes() {
        let a = "a".repeat(64);
        let text = format!("oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\narquivo {a} 3 modelos/x.obm\n");
        assert_eq!(parse_manifest(&text).unwrap(), vec![StoreFile { sha256: a.clone(), size: Some(3), path: "modelos/x.obm".into() }]);
        assert!(parse_manifest("outra coisa").is_err());
    }

    #[test]
    fn manifest_details_match_5x() {
        let a = "a".repeat(64);
        // Linhas 1–3 não são conferidas; linha vazia é pulada; caminho com espaço; tamanho inválido vira None.
        let text = format!("oblyvium-manifesto 1\nqualquer\ncoisa\naqui\n\narquivo {a} x pasta/com espaço.obm\n");
        assert_eq!(parse_manifest(&text).unwrap(), vec![StoreFile { sha256: a.clone(), size: None, path: "pasta/com espaço.obm".into() }]);
        // Com CRLF a primeira linha não bate.
        assert!(parse_manifest(&format!("oblyvium-manifesto 1\r\na\nb\nc\narquivo {a} 1 x\n")).is_err());
        for bad in [format!("arquivo {} 1 x", a.to_uppercase()), format!("arquivo {a} 1"), format!("outro {a} 1 x")] {
            assert!(parse_manifest(&format!("oblyvium-manifesto 1\na\nb\nc\n{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn network_list_reads_pack_and_covers() {
        let (b, c, d) = ("b".repeat(64), "c".repeat(40), "d".repeat(40));
        let text = format!("oblyvium-rede 1\npack {b} 10\ncobre {c}\ncobre {d}\n");
        assert_eq!(parse_network(&text).unwrap(), NetworkList { sha256: b.clone(), size: Some(10), covers: vec![c.clone(), d] });
        assert!(parse_network(&format!("oblyvium-rede 1\ncobre {c}\n")).is_err());
        assert!(parse_network(&format!("oblyvium-manifesto 1\npack {b} 10\n")).is_err());
    }

    #[test]
    fn network_list_accepts_crlf_and_the_last_pack_wins() {
        let (b, e) = ("b".repeat(64), "e".repeat(64));
        let text = format!("oblyvium-rede 1\r\npack {b} 1\r\n\r\npack {e} 2\r\n");
        assert_eq!(parse_network(&text).unwrap(), NetworkList { sha256: e.clone(), size: Some(2), covers: vec![] });
        // BOM no começo: o trim do JS o remove.
        assert_eq!(parse_network(&format!("\u{feff}{text}")).unwrap().sha256, e);
        assert!(parse_network(&format!("oblyvium-rede 1\npack {b} 1\ncobre {}\n", "C".repeat(40))).is_err());
    }
}
