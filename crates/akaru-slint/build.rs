fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bin=akaru-slint=-Wl,-headerpad_max_install_names");
    }
}
