use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::{
    go_compat::{
        case::{to_lower, to_upper},
        strconv::{atoi, atoi_ignoring_error, is_atoi, parse_int},
    },
    pattern::compile,
};

const YEAR_MIN: i64 = 1900;
const YEAR_MAX: i64 = 2050;
const HEXADECIMAL: u32 = 16;
const CRC32_LEN: usize = 8;

static DIGITS_ONLY: LazyLock<Regex> = LazyLock::new(|| compile(r"^[0-9]+$"));
static NUMBER_LIKE: LazyLock<Regex> =
    LazyLock::new(|| compile(r"^(?i)[0-9]+((x([0-9]{1,2}))|(v[0-9])|[abc])?(')?$"));
static ORDINAL_SUFFIXED: LazyLock<Regex> = LazyLock::new(|| compile(r"^(?i)[0-9]+(st|nd|rd|th)$"));
static RESOLUTION: LazyLock<Regex> =
    LazyLock::new(|| compile(r"[0-9]{3,4}([pP]|[×xX\\u00D7][0-9]{3,4})$"));
static SEASON_AND_EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"(?i)^(s?)([0-9]+)(e|x|ep|ova|oad|sp)(([0-9]+)('|([vV][0-9]{1,2}))?)$")
});
static SEASON_AND_PART: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)^(s?)([0-9]+)(p)(([0-9]+)('|([vV][0-9]{1,2}))?)$"));

const ORDINAL_WORDS: [&str; 9] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
];
const ORDINAL_VALUES: [(&str, i64); 20] = [
    ("1st", 1),
    ("first", 1),
    ("2nd", 2),
    ("second", 2),
    ("3rd", 3),
    ("third", 3),
    ("4th", 4),
    ("fourth", 4),
    ("5th", 5),
    ("fifth", 5),
    ("6th", 6),
    ("sixth", 6),
    ("7th", 7),
    ("seventh", 7),
    ("8th", 8),
    ("eighth", 8),
    ("9th", 9),
    ("ninth", 9),
    ("10th", 10),
    ("tenth", 10),
];

pub(super) fn normalize(text: &str) -> String {
    let decomposed: String = text.nfkd().collect();

    to_upper(&decomposed)
}

pub(super) fn is_number(text: &str) -> bool {
    is_atoi(text)
}

pub(super) fn is_digits_only(text: &str) -> bool {
    DIGITS_ONLY.is_match(text)
}

pub(super) fn is_number_like(text: &str) -> bool {
    NUMBER_LIKE.is_match(text)
}

pub(super) fn is_number_or_like(text: &str) -> bool {
    is_number(text) || is_number_like(text)
}

pub(super) fn is_number_zero_padded(text: &str) -> bool {
    text.len() >= 2 && is_number_or_like(text) && text.starts_with('0')
}

pub(super) fn is_ordinal_number(text: &str) -> bool {
    let lower = to_lower(text);

    ORDINAL_WORDS.contains(&lower.as_str()) || ORDINAL_SUFFIXED.is_match(text)
}

pub(super) fn number_from_ordinal(text: &str) -> Option<i64> {
    let lower = to_lower(text);

    ORDINAL_VALUES
        .iter()
        .find(|(word, _)| *word == lower)
        .map(|&(_, value)| value)
}

pub(super) fn is_crc32(text: &str) -> bool {
    text.len() == CRC32_LEN && parse_int(text, HEXADECIMAL).is_ok()
}

pub(super) fn is_resolution(text: &str) -> bool {
    RESOLUTION.is_match(text)
}

pub(super) fn is_year_number(text: &str) -> bool {
    atoi(text).is_ok_and(|value| (YEAR_MIN..=YEAR_MAX).contains(&value))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CombinedNumbering {
    pub(super) season: String,
    pub(super) separator: String,
    pub(super) number: String,
}

pub(super) fn split_season_and_episode(text: &str) -> Option<CombinedNumbering> {
    let numbering = capture_numbering(&SEASON_AND_EPISODE, text)?;

    if to_lower(&numbering.separator) == "x" {
        let episode = atoi_ignoring_error(&numbering.number);

        if numbering.season == "0" && episode > 500 {
            return None;
        }
        if episode < 10 && !numbering.number.starts_with('0') {
            return None;
        }
    }

    Some(numbering)
}

pub(super) fn split_season_and_part(text: &str) -> Option<CombinedNumbering> {
    capture_numbering(&SEASON_AND_PART, text)
}

fn capture_numbering(pattern: &Regex, text: &str) -> Option<CombinedNumbering> {
    let captures = pattern.captures(text)?;
    let group = |index: usize| {
        captures
            .get(index)
            .map_or("", |found| found.as_str())
            .trim()
            .to_owned()
    };

    Some(CombinedNumbering {
        season: group(2),
        separator: group(3),
        number: group(4),
    })
}
