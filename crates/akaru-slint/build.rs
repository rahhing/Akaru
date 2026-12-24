fn main() {
    let system = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    println!("cargo:rustc-check-cfg=cfg(mobile)");

    if matches!(system.as_str(), "android" | "ios") {
        println!("cargo:rustc-cfg=mobile");
    }
    if system == "macos" {
        println!("cargo:rustc-link-arg-bin=akaru-slint=-Wl,-headerpad_max_install_names");
    }
}
