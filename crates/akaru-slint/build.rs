fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bin=akaru-slint=-Wl,-headerpad_max_install_names");
    }

    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());

    slint_build::compile_with_config("ui/app.slint", config).expect("the Slint interface compiles");
}
