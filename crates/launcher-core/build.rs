use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(vac_native)");
    println!("cargo::rustc-check-cfg=cfg(vac_bundle)");
    // O vac.bin vai dentro do executável (include_bytes!); sem ele o launcher abre o jogo sem o VAC.
    if Path::new("vac-native").join("vac.bin").exists() {
        println!("cargo::rustc-cfg=vac_bundle");
    }
    println!("cargo::rerun-if-changed=vac-native");
    let dir = Path::new("vac-native");
    // Sem as fontes do VacOblyvium o launcher compila sem prova, como a 5.x sem vac_release.node.
    if !dir.join("release_key.h").exists() {
        return;
    }
    cc::Build::new()
        .file(dir.join("cripto.c"))
        .file(dir.join("release_c.c"))
        .include(dir)
        .opt_level(2)
        .compile("vac_release");
    println!("cargo::rustc-cfg=vac_native");
}
