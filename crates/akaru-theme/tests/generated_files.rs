use std::{env, fs, path::PathBuf};

struct GeneratedFile {
    path: PathBuf,
    contents: String,
}

fn generated_files() -> Vec<GeneratedFile> {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let slint = crates.join("akaru-slint/ui/generated");
    let swift = crates.join("../apple/Packages/AkaruUI/Sources/AkaruUI");

    vec![
        GeneratedFile {
            path: slint.join("tokens.slint"),
            contents: akaru_theme::slint_tokens(),
        },
        GeneratedFile {
            path: slint.join("theme.slint"),
            contents: akaru_theme::slint_theme(),
        },
        GeneratedFile {
            path: swift.join("Tokens.swift"),
            contents: akaru_theme::swift_tokens(),
        },
    ]
}

#[test]
fn generated_token_files_are_current() {
    let update = env::var_os("AKARU_UPDATE_TOKENS").is_some();

    for file in generated_files() {
        if update {
            fs::create_dir_all(
                file.path
                    .parent()
                    .expect("generated files live in a directory"),
            )
            .expect("create generated directory");
            fs::write(&file.path, &file.contents).expect("write generated file");
            continue;
        }

        let on_disk = fs::read_to_string(&file.path).unwrap_or_default();

        assert!(
            on_disk == file.contents,
            "{} is stale; run AKARU_UPDATE_TOKENS=1 cargo test -p akaru-theme",
            file.path.display()
        );
    }
}
