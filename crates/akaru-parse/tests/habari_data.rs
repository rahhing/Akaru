use std::collections::HashMap;

use akaru_parse::habari::{self, Metadata};
use serde::Deserialize;
use serde_json::{Map, Value};

const KNOWN_UPSTREAM_FAILURES: [(&str, &[&str]); 11] = [
    (
        "Evangelion_1.0_You_Are_[Not]_Alone_(1080p)_[@Home]",
        &["title", "formatted_title"],
    ),
    (
        "[FFF] Futsuu no Joshikousei ga [Locodol] Yatte Mita. - 01 [BAD09C76].mkv",
        &["title", "formatted_title", "release_group"],
    ),
    (
        "[Keroro].148.[Xvid.mp3].[FE68D5F1].avi",
        &["title", "formatted_title", "release_group"],
    ),
    (
        "[Rakuda].Gift.~eternal.rainbow~.01.dvd.h.264.vorbis.mkv",
        &["title", "formatted_title"],
    ),
    (
        "「K」 Image Blu-ray WHITE & BLACK - Main (BD 1280x720 AVC AAC).mp4",
        &["title", "formatted_title", "release_group"],
    ),
    (
        "Episode 14 Ore no Imouto ga Konnani Kawaii Wake ga Nai. (saison 2) VOSTFR",
        &["title", "formatted_title", "episode_title"],
    ),
    (
        "[Hiryuu] Maji de Watashi ni Koi Shinasai!! - 02 [720].mkv",
        &[],
    ),
    (
        "[LRL] 1001 Nights (1998) [DVD]",
        &[
            "title",
            "formatted_title",
            "episode_number",
            "episode_title",
        ],
    ),
    (
        "Fairy Tail - S06E32 - Tartaros Arc Iron Fist of the Fire Dragon [Episode 83]",
        &["release_group", "episode_number_alt"],
    ),
    (
        "The iDOLM@STER 765 Pro to Iu Monogatari.mkv",
        &["title", "formatted_title", "episode_number"],
    ),
    (
        "[UTW]_Accel_World_-_EX01_[BD][h264-720p_AAC][3E56EE18].mkv",
        &["title", "formatted_title", "episode_number"],
    ),
];

#[derive(Deserialize)]
struct FailingCase {
    expected: Metadata,
}

#[derive(Deserialize)]
struct OracleCase {
    input: String,
    expected: Metadata,
}

fn upstream_cases() -> Vec<Metadata> {
    let cases: Vec<Map<String, Value>> =
        serde_json::from_str(include_str!("fixtures/habari/data.json"))
            .expect("upstream data fixture is valid JSON");

    cases
        .into_iter()
        .map(|mut case| {
            case.retain(|_, value| !value.is_null());
            serde_json::from_value(Value::Object(case)).expect("upstream data case is metadata")
        })
        .collect()
}

fn failing_cases() -> Vec<FailingCase> {
    serde_json::from_str(include_str!("fixtures/habari/failing.json"))
        .expect("upstream failing fixture is valid JSON")
}

fn go_results() -> HashMap<String, Metadata> {
    let cases: Vec<OracleCase> = serde_json::from_str(include_str!("fixtures/habari/oracle.json"))
        .expect("oracle fixture is valid JSON");

    cases
        .into_iter()
        .map(|case| (case.input, case.expected))
        .collect()
}

fn elements_match(expected: &[String], actual: &[String]) -> bool {
    let mut expected = expected.to_vec();
    let mut actual = actual.to_vec();

    expected.sort();
    actual.sort();

    expected == actual
}

fn differing_fields(expected: &Metadata, actual: &Metadata) -> Vec<&'static str> {
    let strings = [
        ("title", &expected.title, &actual.title),
        (
            "formatted_title",
            &expected.formatted_title,
            &actual.formatted_title,
        ),
        ("year", &expected.year, &actual.year),
        (
            "episode_title",
            &expected.episode_title,
            &actual.episode_title,
        ),
        (
            "file_checksum",
            &expected.file_checksum,
            &actual.file_checksum,
        ),
        (
            "file_extension",
            &expected.file_extension,
            &actual.file_extension,
        ),
        ("file_name", &expected.file_name, &actual.file_name),
        (
            "release_group",
            &expected.release_group,
            &actual.release_group,
        ),
        (
            "video_resolution",
            &expected.video_resolution,
            &actual.video_resolution,
        ),
    ];
    let lists = [
        (
            "season_number",
            &expected.season_number,
            &actual.season_number,
        ),
        ("part_number", &expected.part_number, &actual.part_number),
        ("anime_type", &expected.anime_type, &actual.anime_type),
        ("audio_term", &expected.audio_term, &actual.audio_term),
        (
            "device_compatibility",
            &expected.device_compatibility,
            &actual.device_compatibility,
        ),
        (
            "episode_number",
            &expected.episode_number,
            &actual.episode_number,
        ),
        (
            "other_episode_number",
            &expected.other_episode_number,
            &actual.other_episode_number,
        ),
        (
            "episode_number_alt",
            &expected.episode_number_alt,
            &actual.episode_number_alt,
        ),
        ("language", &expected.language, &actual.language),
        (
            "release_information",
            &expected.release_information,
            &actual.release_information,
        ),
        (
            "release_version",
            &expected.release_version,
            &actual.release_version,
        ),
        ("source", &expected.source, &actual.source),
        ("subtitles", &expected.subtitles, &actual.subtitles),
        ("video_term", &expected.video_term, &actual.video_term),
        (
            "volume_number",
            &expected.volume_number,
            &actual.volume_number,
        ),
    ];

    let differing_strings = strings
        .into_iter()
        .filter(|(_, expected, actual)| expected != actual)
        .map(|(name, _, _)| name);
    let differing_lists = lists
        .into_iter()
        .filter(|(_, expected, actual)| !elements_match(expected, actual))
        .map(|(name, _, _)| name);

    differing_strings.chain(differing_lists).collect()
}

#[test]
fn every_upstream_table_case_passes_with_upstream_semantics() {
    let cases = upstream_cases();

    let failures: Vec<String> = cases
        .iter()
        .filter_map(|expected| {
            let actual = habari::parse(&expected.file_name);
            let fields = differing_fields(expected, &actual);

            (!fields.is_empty()).then(|| format!("{:?}: {fields:?}", expected.file_name))
        })
        .collect();

    assert_eq!(cases.len(), 218);
    assert!(
        failures.is_empty(),
        "{} of {} upstream cases fail:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn upstream_known_failures_fail_exactly_as_go_habari_does() {
    let cases = failing_cases();
    let go = go_results();

    assert_eq!(cases.len(), KNOWN_UPSTREAM_FAILURES.len());

    for (case, (file_name, known_fields)) in cases.iter().zip(KNOWN_UPSTREAM_FAILURES) {
        let actual = habari::parse(&case.expected.file_name);
        let mut fields = differing_fields(&case.expected, &actual);
        let mut known_fields = known_fields.to_vec();

        fields.sort_unstable();
        known_fields.sort_unstable();

        assert_eq!(case.expected.file_name, file_name);
        assert_eq!(Some(&actual), go.get(file_name), "{file_name}");
        assert_eq!(fields, known_fields, "{file_name}");
    }
}
