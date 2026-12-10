use satra_parse::{
    Namespace, call_js,
    scanner_utils::{
        NormalizedTitle, build_part_query, build_search_query, build_season_query,
        build_smart_search_titles, compare_titles, extract_part_number, extract_season_number,
        extract_year, find_best_match, get_significant_tokens, normalize_title, sanitize_query,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

const NOT_FOUND: i64 = -1;
const UNCHECKED: i64 = 0;

struct NormalizeCase {
    input: &'static str,
    normalized: &'static str,
    base: &'static str,
    season: i64,
    part: i64,
    denoised: &'static str,
}

const SEANIME_NORMALIZE_CASES: [NormalizeCase; 14] = [
    NormalizeCase {
        input: "Attack on Titan",
        normalized: "attack on titan",
        base: "attack on titan",
        season: NOT_FOUND,
        part: NOT_FOUND,
        denoised: "attack titan",
    },
    NormalizeCase {
        input: "Attack on Titan Season 2",
        normalized: "attack on titan",
        base: "attack on titan",
        season: 2,
        part: NOT_FOUND,
        denoised: "attack titan",
    },
    NormalizeCase {
        input: "Attack on Titan Season 3 Part 2",
        normalized: "attack on titan",
        base: "attack on titan",
        season: 3,
        part: 2,
        denoised: "attack titan",
    },
    NormalizeCase {
        input: "Overlord III",
        normalized: "overlord iii",
        base: "overlord",
        season: 3,
        part: UNCHECKED,
        denoised: "overlord",
    },
    NormalizeCase {
        input: "Attack on Titan Part II",
        normalized: "attack on titan",
        base: "attack on titan",
        season: NOT_FOUND,
        part: 2,
        denoised: "attack titan",
    },
    NormalizeCase {
        input: "Mushoku Tensei II Part 2",
        normalized: "mushoku tensei ii",
        base: "mushoku tensei",
        season: 2,
        part: 2,
        denoised: "mushoku tensei",
    },
    NormalizeCase {
        input: "Steins;Gate",
        normalized: "steins gate",
        base: "steins gate",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "steins gate",
    },
    NormalizeCase {
        input: "Kino's Journey",
        normalized: "kino journey",
        base: "kino journey",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "kino journey",
    },
    NormalizeCase {
        input: "Persona 4 The Animation",
        normalized: "persona 4",
        base: "persona",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "persona",
    },
    NormalizeCase {
        input: "86 - Eighty Six",
        normalized: "86 eighty six",
        base: "86 eighty six",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "86 eighty six",
    },
    NormalizeCase {
        input: "ATTACK ON TITAN",
        normalized: "attack on titan",
        base: "attack on titan",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "attack titan",
    },
    NormalizeCase {
        input: "The Melancholy of Haruhi Suzumiya",
        normalized: "melancholy of haruhi suzumiya",
        base: "melancholy of haruhi suzumiya",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "melancholy haruhi suzumiya",
    },
    NormalizeCase {
        input: "One Piece Episode 1000",
        normalized: "one piece 1000",
        base: "one piece",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "one piece",
    },
    NormalizeCase {
        input: "Attack on Titan OAD",
        normalized: "attack on titan ova",
        base: "attack on titan",
        season: UNCHECKED,
        part: UNCHECKED,
        denoised: "attack titan",
    },
];

const SEANIME_SEASON_CASES: [(&str, i64); 9] = [
    ("JJK season 2", 2),
    ("Spy x Family 2nd Season", 2),
    ("Spy X Family", NOT_FOUND),
    ("Overlord III", 3),
    ("Diamond no Ace Act II", NOT_FOUND),
    ("Diamond no Ace Act II Second Season", 2),
    ("Attack on Titan Part II", NOT_FOUND),
    ("Attack on Titan Cour II", NOT_FOUND),
    ("This is a test", NOT_FOUND),
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TitleCase {
    title: String,
    normalize_title: Value,
    extract_part_number: Value,
    extract_season_number: Value,
    extract_year: Value,
    get_significant_tokens: Value,
    build_search_query: Value,
    sanitize_query: Value,
}

fn title_cases() -> Vec<TitleCase> {
    serde_json::from_str(include_str!("fixtures/scanner_utils/titles.json"))
        .expect("scanner title fixture is valid JSON")
}

#[test]
fn seanime_normalize_title_table_passes() {
    for case in SEANIME_NORMALIZE_CASES {
        let normalized = normalize_title(case.input);

        assert_eq!(normalized.normalized, case.normalized, "{}", case.input);
        assert_eq!(normalized.clean_base_title, case.base, "{}", case.input);
        assert_eq!(normalized.denoised_title, case.denoised, "{}", case.input);

        if case.season != UNCHECKED {
            assert_eq!(normalized.season, case.season, "{}", case.input);
        }
        if case.part != UNCHECKED {
            assert_eq!(normalized.part, case.part, "{}", case.input);
        }
    }
}

#[test]
fn seanime_extract_season_number_table_passes() {
    for (input, expected) in SEANIME_SEASON_CASES {
        assert_eq!(extract_season_number(input), expected, "{input}");
    }
}

#[test]
fn every_title_matches_seanime_through_js_and_typed_api() {
    let cases = title_cases();

    let mismatches: Vec<String> = cases
        .iter()
        .flat_map(|case| {
            let title = case.title.as_str();
            let checks = [
                (
                    "normalizeTitle",
                    &case.normalize_title,
                    serde_json::to_value(normalize_title(title)).expect("serializable"),
                ),
                (
                    "extractPartNumber",
                    &case.extract_part_number,
                    json!(extract_part_number(title)),
                ),
                (
                    "extractSeasonNumber",
                    &case.extract_season_number,
                    json!(extract_season_number(title)),
                ),
                ("extractYear", &case.extract_year, json!(extract_year(title))),
                (
                    "getSignificantTokens",
                    &case.get_significant_tokens,
                    json!(get_significant_tokens(title)),
                ),
                (
                    "buildSearchQuery",
                    &case.build_search_query,
                    json!(build_search_query(title)),
                ),
                (
                    "sanitizeQuery",
                    &case.sanitize_query,
                    json!(sanitize_query(title)),
                ),
            ];

            checks
                .into_iter()
                .filter_map(move |(function, expected, typed)| {
                    let through_js = call_js(Namespace::ScannerUtils, function, &[json!(title)]);

                    (through_js.as_ref() != Ok(expected) || &typed != expected).then(|| {
                        format!(
                            "{function}({title:?})\n  expected: {expected}\n  js:       {through_js:?}\n  typed:    {typed}"
                        )
                    })
                })
        })
        .collect();

    assert!(cases.len() > 900);
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

#[test]
fn empty_title_normalizes_to_zero_values() {
    let normalized = normalize_title("");

    assert_eq!(normalized, NormalizedTitle::default());
    assert_eq!(
        serde_json::to_value(&normalized).expect("serializable"),
        json!({
            "original": "",
            "normalized": "",
            "cleanBaseTitle": "",
            "denoisedTitle": "",
            "tokens": [],
            "season": 0,
            "part": 0,
            "year": 0,
            "isMain": false,
            "isExtra": false,
        })
    );
}

#[test]
fn typed_helpers_match_documented_seanime_examples() {
    let smart = build_smart_search_titles(&[
        "Overlord II",
        "Re:Zero kara Hajimeru Isekai Seikatsu Part 2",
    ]);

    assert_eq!(
        build_season_query("Overlord", 2),
        "(overlord S02 | overlord S2 | overlord Season 2 | overlord 2nd Season)"
    );
    assert_eq!(
        build_part_query("Re:Zero", 2),
        "(re zero Part 2 | re zero Part II | re zero 2nd Cour)"
    );
    assert_eq!(build_season_query("Overlord", 1), "overlord");
    assert_eq!(build_part_query("Re:Zero", 0), "re zero");
    assert_eq!(
        compare_titles("Attack on Titan", "attack titan"),
        0.8695652173913044
    );
    assert_eq!(compare_titles("Attack on Titan", "Shingeki"), 0.0);
    assert_eq!(
        find_best_match("Overlord", &["Overlord II", "Attack on Titan"]),
        Some("Overlord II")
    );
    assert_eq!(find_best_match::<&str>("Overlord", &[]), None);
    assert_eq!(
        smart.titles,
        ["overlord", "re zero kara hajimeru isekai seikatsu"]
    );
    assert_eq!((smart.season, smart.part), (2, 2));
}
