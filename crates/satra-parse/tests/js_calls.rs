use std::fmt;

use satra_parse::{
    ArgumentKind, CallError, JsException, Namespace, call_js, habari,
    scanner_utils::{build_smart_search_titles, normalize_title},
};
use serde::{
    Deserialize, Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Value, json};

const METADATA_KEYS: [&str; 24] = [
    "season_number",
    "part_number",
    "title",
    "formatted_title",
    "anime_type",
    "year",
    "audio_term",
    "device_compatibility",
    "episode_number",
    "other_episode_number",
    "episode_number_alt",
    "episode_title",
    "file_checksum",
    "file_extension",
    "file_name",
    "language",
    "release_group",
    "release_information",
    "release_version",
    "source",
    "subtitles",
    "video_resolution",
    "video_term",
    "volume_number",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CallCase {
    namespace: String,
    function: String,
    args: Vec<Value>,
    returns: Option<Value>,
    keys: Option<Vec<String>>,
    throws: Option<String>,
    type_error: Option<String>,
}

impl CallCase {
    fn namespace(&self) -> Namespace {
        match self.namespace.as_str() {
            "habari" => Namespace::Habari,
            "scannerUtils" => Namespace::ScannerUtils,
            other => panic!("unknown namespace {other}"),
        }
    }

    fn matches(&self, outcome: &Result<Value, CallError>) -> bool {
        match (outcome, &self.returns, &self.throws, &self.type_error) {
            (Ok(value), Some(expected), None, None) => {
                value == expected && self.keys.as_ref().is_none_or(|keys| has_keys(value, keys))
            }
            (Err(error), None, Some(thrown), None) => {
                error.js_exception() == JsException::String(thrown.clone())
            }
            (Err(error), None, None, Some(message)) => {
                error.js_exception()
                    == JsException::TypeError {
                        message: message.clone(),
                    }
            }
            _ => false,
        }
    }
}

struct KeyOrder(Vec<String>);

impl<'de> Deserialize<'de> for KeyOrder {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyOrderVisitor;

        impl<'de> Visitor<'de> for KeyOrderVisitor {
            type Value = KeyOrder;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<KeyOrder, A::Error> {
                let mut keys = Vec::new();

                while let Some(key) = map.next_key::<String>()? {
                    map.next_value::<IgnoredAny>()?;
                    keys.push(key);
                }

                Ok(KeyOrder(keys))
            }
        }

        deserializer.deserialize_map(KeyOrderVisitor)
    }
}

fn call_cases() -> Vec<CallCase> {
    serde_json::from_str(include_str!("fixtures/js/calls.json"))
        .expect("call fixture is valid JSON")
}

fn has_keys(value: &Value, keys: &[String]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(key))
    })
}

fn key_order(json: &str) -> Vec<String> {
    let KeyOrder(keys) = serde_json::from_str(json).expect("serialized object");

    keys
}

fn parse_through_js(args: &[Value]) -> Value {
    call_js(Namespace::Habari, "parse", args).expect("habari parse never throws")
}

#[test]
fn every_call_matches_what_seanime_extensions_see() {
    let cases = call_cases();

    let mismatches: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let outcome = call_js(case.namespace(), &case.function, &case.args);

            (!case.matches(&outcome)).then(|| {
                format!(
                    "{}.{}({:?})\n  expected: {:?} {:?} {:?}\n  actual:   {outcome:?}",
                    case.namespace,
                    case.function,
                    case.args,
                    case.returns,
                    case.throws,
                    case.type_error
                )
            })
        })
        .collect();

    assert!(cases.len() > 2000);
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

#[test]
fn typed_results_serialize_keys_in_seanime_order() {
    let cases = call_cases();
    let ordered_keys = |function: &str| {
        cases
            .iter()
            .find(|case| case.function == function && case.keys.is_some())
            .and_then(|case| case.keys.clone())
            .expect("fixture has an object result")
    };

    let metadata =
        serde_json::to_string(&habari::parse("[Group] Title - 01.mkv")).expect("serializable");
    let normalized = serde_json::to_string(&normalize_title("Title")).expect("serializable");
    let smart =
        serde_json::to_string(&build_smart_search_titles(&["Title"])).expect("serializable");

    assert_eq!(key_order(&metadata), ordered_keys("parse"));
    assert_eq!(key_order(&metadata), METADATA_KEYS);
    assert_eq!(key_order(&normalized), ordered_keys("normalizeTitle"));
    assert_eq!(key_order(&smart), ordered_keys("buildSmartSearchTitles"));
}

#[test]
fn habari_parse_always_returns_every_field_with_arrays_for_lists() {
    let parsed = parse_through_js(&[json!(
        "[SubsPlease] Jujutsu Kaisen - 01 (1080p) [ABCD1234].mkv"
    )]);
    let object = parsed.as_object().expect("metadata is an object");

    assert_eq!(object.len(), METADATA_KEYS.len());
    assert!(METADATA_KEYS.iter().all(|key| object.contains_key(*key)));
    assert!(
        object
            .values()
            .all(|value| value.is_string() || value.is_array())
    );
    assert_eq!(parsed["title"], "Jujutsu Kaisen");
    assert_eq!(parsed["episode_number"], json!(["01"]));
    assert_eq!(parsed["season_number"], json!([]));
    assert_eq!(parsed["file_checksum"], "ABCD1234");
    assert_eq!(parsed["release_group"], "SubsPlease");
    assert_eq!(parsed["video_resolution"], "1080p");
}

#[test]
fn habari_parse_converts_arguments_like_js_to_string() {
    let file_name = |args: &[Value]| parse_through_js(args)["file_name"].clone();

    assert_eq!(file_name(&[]), "");
    assert_eq!(file_name(&[Value::Null]), "");
    assert_eq!(file_name(&[json!(1.5)]), "1.5");
    assert_eq!(file_name(&[json!(-0.0)]), "0");
    assert_eq!(file_name(&[json!(1e21)]), "1e+21");
    assert_eq!(file_name(&[json!(1e-7)]), "1e-7");
    assert_eq!(file_name(&[json!(0.000001)]), "0.000001");
    assert_eq!(
        file_name(&[json!(12_345_678_901_234_567_890_u64)]),
        "12345678901234567000"
    );
    assert_eq!(file_name(&[json!(true)]), "true");
    assert_eq!(file_name(&[json!({"a": 1})]), "[object Object]");
    assert_eq!(file_name(&[json!([null, 1, [2, 3]])]), ",1,2,3");
    assert_eq!(file_name(&[json!("x"), json!(5)]), "x");
}

#[test]
fn scanner_utils_errors_name_the_failure_and_throw_like_seanime() {
    let selection_is_nil = JsException::String("selection is nil".to_owned());
    let missing = call_js(Namespace::ScannerUtils, "compareTitles", &[json!("a")]);
    let not_string = call_js(Namespace::ScannerUtils, "normalizeTitle", &[json!(5)]);
    let not_array = call_js(
        Namespace::ScannerUtils,
        "findBestMatch",
        &[json!("a"), json!("b")],
    );
    let not_integer = call_js(
        Namespace::ScannerUtils,
        "buildSeasonQuery",
        &[json!("a"), json!(" 2")],
    );
    let unknown = call_js(Namespace::Habari, "Parse", &[json!("a")]);

    assert_eq!(
        missing,
        Err(CallError::MissingArgument {
            function: "compareTitles",
            index: 1,
        })
    );
    assert_eq!(
        not_string,
        Err(CallError::InvalidArgument {
            function: "normalizeTitle",
            index: 0,
            expected: ArgumentKind::String,
        })
    );
    assert_eq!(
        not_array,
        Err(CallError::InvalidArgument {
            function: "findBestMatch",
            index: 1,
            expected: ArgumentKind::Array,
        })
    );
    assert_eq!(
        not_integer,
        Err(CallError::InvalidArgument {
            function: "buildSeasonQuery",
            index: 1,
            expected: ArgumentKind::Integer,
        })
    );
    assert_eq!(
        unknown,
        Err(CallError::UnknownFunction {
            namespace: Namespace::Habari,
            name: "Parse".to_owned(),
        })
    );

    for error in [missing, not_string, not_array, not_integer] {
        assert_eq!(
            error.map_err(|error| error.js_exception()),
            Err(selection_is_nil.clone())
        );
    }

    assert_eq!(
        unknown.map_err(|error| error.js_exception()),
        Err(JsException::TypeError {
            message: "Object has no member 'Parse'".to_owned(),
        })
    );
}

#[test]
fn scanner_utils_integers_convert_like_goja_exports() {
    let season_query = |season: Value| {
        call_js(
            Namespace::ScannerUtils,
            "buildSeasonQuery",
            &[json!("Overlord"), season],
        )
    };
    let s02 = Ok(json!(
        "(overlord S02 | overlord S2 | overlord Season 2 | overlord 2nd Season)"
    ));

    assert_eq!(season_query(json!(2)), s02);
    assert_eq!(season_query(json!(2.7)), s02);
    assert_eq!(season_query(json!("02")), s02);
    assert_eq!(season_query(json!("+2")), s02);
    assert_eq!(season_query(json!(-2.5)), Ok(json!("overlord")));
    assert_eq!(season_query(json!(1e20)), Ok(json!("overlord")));
    assert!(season_query(Value::Null).is_err());
    assert!(season_query(json!(true)).is_err());
    assert!(season_query(json!("99999999999999999999")).is_err());
}

#[test]
fn scanner_utils_results_have_seanime_shapes() {
    let compare = |first: &str, second: &str| {
        call_js(
            Namespace::ScannerUtils,
            "compareTitles",
            &[json!(first), json!(second)],
        )
    };

    assert_eq!(
        compare("Attack on Titan", "attack titan"),
        Ok(json!(0.8695652173913044))
    );
    assert_eq!(compare("Attack on Titan", "Shingeki"), Ok(json!(0)));
    assert_eq!(compare("Overlord", "Overlord"), Ok(json!(1)));
    assert_eq!(
        call_js(
            Namespace::ScannerUtils,
            "findBestMatch",
            &[json!("Overlord"), json!([])]
        ),
        Ok(json!(""))
    );
    assert_eq!(
        call_js(
            Namespace::ScannerUtils,
            "findBestMatch",
            &[json!("Overlord"), json!(["a", 5, "Overlord II", null])]
        ),
        Ok(json!("Overlord II"))
    );
    assert_eq!(
        call_js(
            Namespace::ScannerUtils,
            "getSignificantTokens",
            &[json!("the")]
        ),
        Ok(json!([]))
    );
    assert_eq!(
        call_js(
            Namespace::ScannerUtils,
            "buildSmartSearchTitles",
            &[json!([])]
        ),
        Ok(json!({"titles": [], "season": -1, "part": -1}))
    );
}

#[test]
fn namespaces_list_the_seanime_globals() {
    let habari: Vec<_> = Namespace::Habari.function_names().collect();
    let scanner_utils: Vec<_> = Namespace::ScannerUtils.function_names().collect();

    assert_eq!(Namespace::Habari.global_name(), "$habari");
    assert_eq!(Namespace::ScannerUtils.global_name(), "$scannerUtils");
    assert_eq!(habari, ["parse"]);
    assert_eq!(
        scanner_utils,
        [
            "normalizeTitle",
            "extractPartNumber",
            "extractSeasonNumber",
            "extractYear",
            "compareTitles",
            "findBestMatch",
            "getSignificantTokens",
            "buildSearchQuery",
            "buildAdvancedQuery",
            "sanitizeQuery",
            "buildSeasonQuery",
            "buildPartQuery",
            "buildSmartSearchTitles",
        ]
    );
}
