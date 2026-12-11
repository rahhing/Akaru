use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=SATRA_MPV_LIB_DIR");

    if let Some(directory) = env::var_os("SATRA_MPV_LIB_DIR") {
        println!(
            "cargo:rustc-link-search=native={}",
            std::path::Path::new(&directory).display()
        );
    }
}
