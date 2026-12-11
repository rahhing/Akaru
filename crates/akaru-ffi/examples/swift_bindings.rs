use std::env;

use camino::Utf8PathBuf;
use uniffi_bindgen::bindings::{SwiftBindingsOptions, generate_swift_bindings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = env::args().skip(1);
    let usage = "usage: swift_bindings <compiled-library> <output-directory>";

    let source = Utf8PathBuf::from(arguments.next().ok_or(usage)?);
    let out_dir = Utf8PathBuf::from(arguments.next().ok_or(usage)?);

    if arguments.next().is_some() {
        return Err(usage.into());
    }

    generate_swift_bindings(SwiftBindingsOptions {
        source,
        out_dir,
        generate_swift_sources: true,
        generate_headers: true,
        generate_modulemap: true,
        module_name: Some("akaru_ffiFFI".into()),
        modulemap_filename: Some("module.modulemap".into()),
        ..SwiftBindingsOptions::default()
    })?;

    Ok(())
}
