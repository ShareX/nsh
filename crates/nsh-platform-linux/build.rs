//! FORK PATCH: #1. Links `gtk4-layer-shell` (Wayland layer surfaces) when the
//! `layer-shell` feature is on and the library is installed; otherwise the
//! crate builds without it and full-screen windows stay ordinary windows.

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_gtk4_layer_shell)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    let wanted = std::env::var_os("CARGO_FEATURE_LAYER_SHELL").is_some();
    let linux = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    if !(wanted && linux) {
        return;
    }
    let found = std::process::Command::new("pkg-config")
        .args(["--exists", "gtk4-layer-shell-0"])
        .status()
        .is_ok_and(|s| s.success());
    if found {
        println!("cargo:rustc-cfg=has_gtk4_layer_shell");
        // It must come before libwayland-client; GTK pulls that in only
        // through its own dependencies, so a direct link here precedes it.
        println!("cargo:rustc-link-lib=gtk4-layer-shell");
    } else {
        println!(
            "cargo:warning=feature `layer-shell` is on but gtk4-layer-shell was not found; \
             full-screen windows above the dock will not cover panels"
        );
    }
}
