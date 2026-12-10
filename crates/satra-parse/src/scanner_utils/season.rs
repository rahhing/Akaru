use std::{ops::RangeInclusive, sync::LazyLock};

use regex::Regex;

use super::normalization::{NOT_FOUND, first_number};
use crate::{go_compat::case::to_lower, pattern::compile};

const SEASON_CODES: RangeInclusive<i64> = 1..=19;
const TRAILING_SEASONS: RangeInclusive<i64> = 2..=10;

const ROMAN_SEASONS: [(&str, i64); 8] = [
    ("ii", 2),
    ("iii", 3),
    ("iv", 4),
    ("v", 5),
    ("vi", 6),
    ("vii", 7),
    ("viii", 8),
    ("ix", 9),
];

const ORDINAL_WORDS: [&str; 10] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
];

pub(super) static SEASON_WORD_ORDINAL: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"(?i)(?-u:\b)(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth)[\t\n\f\r ]+(?:season)(?-u:\b)",
    )
});
static SEASON_KEYWORD: LazyLock<Regex> = LazyLock::new(|| compile(r"season[\t\n\f\r ]*([0-9]+)"));
static SEASON_CODE: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?-u:\b)s0?([0-9]{1,2})(?:e[0-9]|$|[\t\n\f\r ]|\.)"));
static ORDINAL_SEASON: LazyLock<Regex> =
    LazyLock::new(|| compile(r"([0-9]+)(?:st|nd|rd|th)[\t\n\f\r ]+season"));
static ROMAN_SEASON: LazyLock<Regex> =
    LazyLock::new(|| compile(r"[\t\n\f\r .](i{1,3}|iv|vi?i?i?|ix|x)(?:[\t\n\f\r ]|$|[:,.]|['])"));
static ROMAN_SEASON_BEFORE_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"[\t\n\f\r .](i{1,3}|iv|vi?i?i?|ix|x)[.\t\n\f\r ]*(?:s[0-9]|e[0-9]|part)")
});
static QUALIFIED_ROMAN_NUMERAL: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"(?-u:\b)((?:act|arc|chapter|saga|hen|part|cour))[\t\n\f\r ._:\-]+(i{1,3}|iv|vi?i?i?|ix|x)(?-u:\b)",
    )
});
static TRAILING_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?:^|[\t\n\f\r ])([0-9]{1,2})[\t\n\f\r ]*$"));
static TRAILING_PART_OR_FORMAT_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"(?:part|cour|specials?|sp|movie|ova|ona|oad)[\t\n\f\r ]*[0-9]{1,2}[\t\n\f\r ]*$")
});
static JAPANESE_SEASON: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?:第)?([0-9]+)[\t\n\f\r ]*期"));

pub fn extract_season_number(title: &str) -> i64 {
    let lower = to_lower(title);

    first_number(&SEASON_KEYWORD, &lower)
        .or_else(|| {
            first_number(&SEASON_CODE, &lower).filter(|season| SEASON_CODES.contains(season))
        })
        .or_else(|| first_number(&ORDINAL_SEASON, &lower))
        .or_else(|| roman_season(&lower))
        .or_else(|| trailing_season(&lower))
        .or_else(|| first_number(&JAPANESE_SEASON, &lower))
        .or_else(|| word_ordinal_season(&lower))
        .unwrap_or(NOT_FOUND)
}

pub(super) fn extract_word_ordinal_season(title: &str) -> i64 {
    word_ordinal_season(title).unwrap_or(NOT_FOUND)
}

fn word_ordinal_season(text: &str) -> Option<i64> {
    let captures = SEASON_WORD_ORDINAL.captures(text)?;
    let word = to_lower(&captures[1]);
    let position = ORDINAL_WORDS.iter().position(|ordinal| *ordinal == word)?;

    i64::try_from(position + 1).ok()
}

fn roman_season(lower: &str) -> Option<i64> {
    let unqualified = QUALIFIED_ROMAN_NUMERAL.replace_all(lower, "${1}");

    [&*ROMAN_SEASON, &*ROMAN_SEASON_BEFORE_MARKER]
        .into_iter()
        .find_map(|pattern| {
            let captures = pattern.captures(&unqualified)?;
            let numeral = to_lower(&captures[1]);

            ROMAN_SEASONS
                .iter()
                .find(|(candidate, _)| *candidate == numeral)
                .map(|&(_, season)| season)
        })
}

fn trailing_season(lower: &str) -> Option<i64> {
    if TRAILING_PART_OR_FORMAT_NUMBER.is_match(lower) {
        return None;
    }

    first_number(&TRAILING_NUMBER, lower).filter(|season| TRAILING_SEASONS.contains(season))
}
