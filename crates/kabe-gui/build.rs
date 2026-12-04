//! Embeds the icon in the Windows program.

fn main() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let icon = here.join("../../assets/icon/kabe.res");
    println!("cargo:rerun-if-changed={}", icon.display());
    let target = |name| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bins={}", icon.display());
    }
}
