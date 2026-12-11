use akaru_parse::habari::{self, Metadata};
use serde::Deserialize;

#[derive(Deserialize)]
struct OracleCase {
    input: String,
    expected: Metadata,
}

fn oracle_cases() -> Vec<OracleCase> {
    let fixture = include_str!("fixtures/habari/oracle.json");
    serde_json::from_str(fixture).expect("oracle fixture is valid JSON")
}

#[test]
fn every_filename_parses_exactly_like_go_habari() {
    let cases = oracle_cases();

    let mismatches: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let actual = habari::parse(&case.input);
            (actual != case.expected).then(|| {
                format!(
                    "input: {:?}\n  expected: {:?}\n  actual:   {:?}",
                    case.input, case.expected, actual
                )
            })
        })
        .collect();

    assert!(cases.len() > 1000);
    assert!(
        mismatches.is_empty(),
        "{} of {} cases differ:\n{}",
        mismatches.len(),
        cases.len(),
        mismatches.join("\n")
    );
}
