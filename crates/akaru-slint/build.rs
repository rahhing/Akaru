use std::env;

fn main() {
    let system = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mobile = matches!(system.as_str(), "android" | "ios");
    let staged = mobile && env::var_os("CARGO_FEATURE_STAND_IN").is_some();

    println!("cargo:rustc-check-cfg=cfg(mobile)");
    println!("cargo:rustc-check-cfg=cfg(staged)");

    if mobile {
        println!("cargo:rustc-cfg=mobile");
    }
    if staged {
        println!("cargo:rustc-cfg=staged");
    }
    if system == "macos" {
        println!("cargo:rustc-link-arg-bin=akaru-slint=-Wl,-headerpad_max_install_names");
    }
}
