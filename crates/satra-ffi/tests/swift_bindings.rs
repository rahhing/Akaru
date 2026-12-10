use std::{env, fs};

use camino::Utf8PathBuf;
use uniffi_bindgen::bindings::{SwiftBindingsOptions, generate_swift_bindings};

#[test]
fn generates_swift_bindings_from_compiled_exports() -> Result<(), Box<dyn std::error::Error>> {
    let test_binary = env::current_exe()?;
    let library_name = format!(
        "{}satra_ffi{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    );

    let candidates = test_binary.ancestors().skip(1).flat_map(|directory| {
        [
            directory.join(&library_name),
            directory.join("deps").join(&library_name),
        ]
    });
    let package_outputs = test_binary
        .ancestors()
        .find(|directory| directory.ends_with("build/satra-ffi"))
        .and_then(|directory| fs::read_dir(directory).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("out").join(&library_name));

    let library = candidates
        .chain(package_outputs)
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
        .ok_or("compiled satra-ffi dynamic library was not found")?;
    let output = tempfile::tempdir()?;
    let source = Utf8PathBuf::try_from(library)?;
    let out_dir = Utf8PathBuf::try_from(output.path().to_owned())?;

    generate_swift_bindings(SwiftBindingsOptions {
        source,
        out_dir,
        generate_swift_sources: true,
        generate_headers: true,
        generate_modulemap: true,
        module_name: Some("satra_ffiFFI".into()),
        modulemap_filename: Some("module.modulemap".into()),
        ..SwiftBindingsOptions::default()
    })?;

    let swift = fs::read_to_string(output.path().join("satra_ffi.swift"))?;
    let module_map = fs::read_to_string(output.path().join("module.modulemap"))?;
    let header = fs::read_to_string(output.path().join("satra_ffiFFI.h"))?;

    assert!(swift.contains("class Satra"));
    assert!(swift.contains("protocol CollectionListener"));
    assert!(swift.contains("enum CardDiff"));
    assert!(swift.contains("struct ProfileSettings"));
    assert!(swift.contains("enum Route"));
    assert!(swift.contains("enum SignInState"));
    assert!(swift.contains("func startPlexSignIn"));
    assert!(swift.contains("func preparePlayback"));
    assert!(swift.contains("func serverLibrary"));
    assert!(swift.contains("protocol PagingListener"));
    assert!(swift.contains("struct ArtworkFile"));
    assert!(swift.contains("import satra_ffiFFI"));
    assert!(module_map.contains("module satra_ffiFFI"));
    assert!(module_map.contains("header \"satra_ffiFFI.h\""));
    assert!(header.contains("uniffi_satra_ffi"));

    Ok(())
}
