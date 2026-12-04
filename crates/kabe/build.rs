//! Embeds the application manifest and the icon in the Windows program.

fn main() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let icon = here.join("../../assets/icon/kabe.res");
    println!("cargo:rerun-if-changed=kabe.manifest");
    println!("cargo:rerun-if-changed={}", icon.display());
    let target = |name| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        let manifest = here.join("kabe.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
        println!("cargo:rustc-link-arg-bins={}", icon.display());
    }
}
