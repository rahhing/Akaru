use std::path::Path;

use super::review_window;
use crate::pages::settings::record::Recorder;

const KEYS_OF_A_MAC: [(&str, &str); 2] = [("⌘+[", "Alt+Left"), ("⌘+]", "Alt+Right")];

fn as_on_other_systems(rows: String) -> String {
    KEYS_OF_A_MAC
        .iter()
        .fold(rows, |rows, (key, other)| rows.replace(key, other))
}

fn compare(name: &str, actual: &str) -> bool {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/pages/settings/record")
        .join(name);

    if std::env::var_os("AKARU_RECORD_SETTINGS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return true;
    }

    let expected = std::fs::read_to_string(&path).unwrap();
    let mut remaining = expected.lines().collect::<Vec<_>>();
    let mut added = Vec::new();

    for line in actual.lines() {
        match remaining.iter().position(|expected| *expected == line) {
            Some(index) => {
                remaining.remove(index);
            }
            None => added.push(line),
        }
    }
    for line in &remaining {
        println!("{name} - {line}");
    }
    for line in &added {
        println!("{name} + {line}");
    }
    expected == actual
}

#[test]
fn every_settings_row_change_and_search_matches_the_record() {
    let (pump, ui, _context) = review_window(640, 480);
    let directory = tempfile::tempdir().unwrap();
    let step = || pump.step();

    let recorder = Recorder::new(&ui, &step, directory.path());

    let mut rows = vec![
        recorder.record_rows("A new profile", false),
        recorder.record_rows("A new profile with every option open", true),
    ];
    let mut changes = vec![
        recorder.record_changes("Changes from a new profile"),
        recorder.record_retired_names(),
    ];

    recorder.alter();
    rows.extend([
        recorder.record_rows("Every setting changed", false),
        recorder.record_rows("Every setting changed with every option open", true),
    ]);
    changes.extend([
        recorder.record_changes("Changes after every setting changed"),
        recorder.record_actions(),
    ]);

    let same = [
        compare("rows.txt", &as_on_other_systems(rows.join("\n"))),
        compare("changes.txt", &changes.join("\n")),
        compare("searches.txt", &recorder.record_searches()),
    ];

    assert_eq!(
        same, [true; 3],
        "the settings differ from src/pages/settings/record; check the lines above, then run this \
         test with AKARU_RECORD_SETTINGS=1 to accept them"
    );
}
