use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use gettext::Catalog;
use rspolib::{pofile, prelude::AsBytes};
use serde_json::Value;
use tempfile::tempdir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn tool(action: &str, input: &Path, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_akaru-i18n"))
        .arg(action)
        .arg(input)
        .arg(output)
        .output()
        .unwrap()
}

fn successful(result: Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn po_path(output: &Path, locale: &str) -> PathBuf {
    output
        .join("slint")
        .join(locale)
        .join("LC_MESSAGES/akaru-slint.po")
}

#[test]
fn generates_golden_catalogs() {
    let directory = tempdir().unwrap();
    let output = directory.path();

    successful(tool("generate", &fixtures().join("catalogs"), output));

    assert_eq!(
        fs::read_to_string(po_path(output, "pl")).unwrap(),
        include_str!("fixtures/golden/pl.po"),
    );
    assert_eq!(
        fs::read_to_string(output.join("apple/Localizable.xcstrings")).unwrap(),
        include_str!("fixtures/golden/Localizable.xcstrings"),
    );
}

#[test]
fn selects_gettext_plural_forms() {
    let directory = tempdir().unwrap();
    let output = directory.path();

    successful(tool("generate", &fixtures().join("catalogs"), output));

    let cases: [(&str, &[(u64, &str)]); 5] = [
        ("en", &[(0, "{n} items"), (1, "{n} item"), (2, "{n} items")]),
        (
            "de",
            &[(0, "{n} Einträge"), (1, "{n} Eintrag"), (2, "{n} Einträge")],
        ),
        (
            "pl",
            &[
                (0, "{n} pozycji"),
                (1, "{n} pozycja"),
                (2, "{n} pozycje"),
                (5, "{n} pozycji"),
                (12, "{n} pozycji"),
                (22, "{n} pozycje"),
            ],
        ),
        ("ja", &[(0, "{n} 件"), (1, "{n} 件"), (9, "{n} 件")]),
        (
            "ar",
            &[
                (0, "{n} عناصر (صفر)"),
                (1, "عنصر واحد"),
                (2, "{n} عنصران"),
                (3, "{n} عناصر"),
                (11, "{n} عنصرًا"),
                (100, "{n} عنصر"),
                (103, "{n} عناصر"),
                (111, "{n} عنصرًا"),
            ],
        ),
    ];

    for (locale, forms) in cases {
        let po = pofile(po_path(output, locale).as_path()).unwrap();
        let mo = po.as_bytes();
        let catalog = Catalog::parse(mo.as_ref()).unwrap();

        for &(n, expected) in forms {
            assert_eq!(
                catalog.npgettext("library.items", "{n} item", "{n} items", n),
                expected,
                "{locale} at {n}",
            );
        }
    }

    let german = fs::read_to_string(po_path(output, "de")).unwrap();

    assert!(german.contains("msgstr \"{1}% für {0}\\nBereit\""));
}

#[test]
fn imports_slang_names_and_empty_fallbacks() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("slang");
    let catalogs = directory.path().join("catalogs");
    let output = directory.path().join("generated");

    fs::create_dir(&input).unwrap();
    fs::write(input.join("en.i18n.json"), r#"{"library":{"count":{"one":"${n} item","other":"${n} items"},"label":"${name}: ${count}"}}"#).unwrap();
    fs::write(
        input.join("ja.i18n.json"),
        r#"{"library":{"count":{"other":"${n} 件"},"label":""}}"#,
    )
    .unwrap();

    successful(tool("import", &input, &catalogs));
    successful(tool("generate", &catalogs, &output));

    let japanese: Value =
        serde_json::from_slice(&fs::read(catalogs.join("ja.json")).unwrap()).unwrap();
    let catalog: Value =
        serde_json::from_slice(&fs::read(output.join("apple/Localizable.xcstrings")).unwrap())
            .unwrap();

    assert_eq!(japanese["messages"]["library.count"]["other"], "${n} 件");
    assert!(japanese["messages"].get("library.label").is_none());
    assert!(
        catalog["strings"]["library.label"]["localizations"]
            .get("ja")
            .is_none()
    );
}

#[test]
fn rejects_placeholder_mismatches_before_writing() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("catalogs");
    let output = directory.path().join("generated");

    fs::create_dir(&input).unwrap();
    fs::copy(fixtures().join("catalogs/en.json"), input.join("en.json")).unwrap();

    for (message, expected) in [
        (
            r#"{"player.progress":"${title}: ${percent}%"}"#,
            "missing placeholders [\"name\"] and unexpected placeholders [\"title\"]",
        ),
        (
            r#"{"library.items":{"one":"1 Eintrag","other":"${n} Einträge"}}"#,
            "missing placeholders [\"n\"]",
        ),
        (
            r#"{"library.items":{"one":"${n} Eintrag","other":{"implicit_count":"Einträge"}}}"#,
            "cannot imply a fixed count",
        ),
        (
            r#"{"player.progress":"${name}: ${percent"}"#,
            "invalid placeholder",
        ),
    ] {
        fs::write(input.join("de.json"), format!("{{\"messages\":{message}}}")).unwrap();

        let result = tool("generate", &input, &output);

        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(expected));
        assert!(!output.exists());
    }
}

#[test]
fn rejects_slang_placeholder_mismatches_before_importing() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("slang");
    let output = directory.path().join("catalogs");

    fs::create_dir(&input).unwrap();
    fs::write(input.join("en.i18n.json"), r#"{"label":"${name}"}"#).unwrap();
    fs::write(input.join("de.i18n.json"), r#"{"label":"${title}"}"#).unwrap();

    let result = tool("import", &input, &output);

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("de/label"));
    assert!(!output.exists());
}
