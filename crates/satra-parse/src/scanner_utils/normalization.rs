use std::{collections::HashSet, ops::RangeInclusive, sync::LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::season::{SEASON_WORD_ORDINAL, extract_season_number, extract_word_ordinal_season};
use crate::{
    go_compat::{case::to_lower, strconv::atoi},
    pattern::compile,
};

pub(super) const NOT_FOUND: i64 = -1;

const NOISE_WORD_WEIGHT: f64 = 0.3;
const YEAR_WEIGHT: f64 = 0.5;
const WORD_WEIGHT: f64 = 1.0;

const PARENTHESIZED_YEARS: RangeInclusive<i64> = 1900..=2100;

const NOISE_WORDS: [&str; 53] = [
    "the",
    "a",
    "an",
    "of",
    "to",
    "in",
    "for",
    "on",
    "with",
    "at",
    "by",
    "from",
    "as",
    "is",
    "it",
    "that",
    "this",
    "be",
    "are",
    "was",
    "were",
    "no",
    "wa",
    "wo",
    "ga",
    "ni",
    "de",
    "ka",
    "mo",
    "ya",
    "e",
    "he",
    "anime",
    "ova",
    "ona",
    "oad",
    "tv",
    "movie",
    "nc",
    "nced",
    "ncop",
    "extras",
    "ending",
    "opening",
    "preview",
    "special",
    "specials",
    "sp",
    "finale",
    "season",
    "uncensored",
    "censored",
    "bluray",
];

const FORMAT_WORDS: [&str; 18] = [
    "ova", "ona", "oad", "oav", "sp", "special", "specials", "movie", "film", "tv", "nc", "nced",
    "ncop", "extras", "opening", "ending", "preview", "finale",
];

const ROMAN_NUMERALS: [(&str, i64); 11] = [
    ("ii", 2),
    ("iii", 3),
    ("iv", 4),
    ("v", 5),
    ("vi", 6),
    ("vii", 7),
    ("viii", 8),
    ("ix", 9),
    ("xi", 11),
    ("xii", 12),
    ("xiii", 13),
];

const AMBIGUOUS_ROMAN_NUMERALS: [&str; 2] = ["i", "x"];

const CHARACTER_REPLACEMENTS: [(&str, &str); 6] = [
    ("ō", "ou"),
    ("ū", "uu"),
    ("@", "a"),
    ("×", " x "),
    ("꞉", ":"),
    ("＊", " * "),
];

const WORD_REPLACEMENTS: [(&str, &str); 7] = [
    ("the animation", ""),
    ("the", ""),
    ("episode", ""),
    ("oad", "ova"),
    ("oav", "ova"),
    ("specials", "sp"),
    ("special", "sp"),
];

const POSSESSIVES: [&str; 3] = ["'s", "’s", "`s"];
const QUOTES: [&str; 6] = ["'", "’", "`", "\"", "“", "”"];
const TOKEN_SEPARATORS: [char; 4] = [' ', '\t', '\n', '\r'];

static SEASON_EXPLICIT: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)(?-u:\b)(?:season|s|series)[\t\n\f\r ]*0*([0-9]+)(?-u:\b)"));
static SEASON_ORDINAL: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"(?i)(?-u:\b)([0-9]+)(?:st|nd|rd|th)[\t\n\f\r ]*(?:part|season|series)(?-u:\b)")
});
static SEASON_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)(?-u:\b)([0-9]+)[\t\n\f\r ]*(?:期|シーズン)(?-u:\b)"));
static PART_EXPLICIT: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)(?-u:\b)(?:part|cour)[\t\n\f\r ]*0*([0-9]+)(?-u:\b)"));
static PART_ORDINAL: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"(?i)(?-u:\b)([0-9]+)(?:st|nd|rd|th)[\t\n\f\r ]*(?:part|cour)(?-u:\b)")
});
static PART_ROMAN: LazyLock<Regex> = LazyLock::new(|| {
    compile(r"(?i)(?-u:\b)(?:part|cour)[\t\n\f\r ]+(i{1,3}|iv|vi?i?i?|ix|x)(?-u:\b)")
});
static YEAR_IN_PARENTHESES: LazyLock<Regex> = LazyLock::new(|| compile(r"\(([0-9]{4})\)"));
static STANDALONE_YEAR: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?-u:\b)(19[0-9]{2}|20[0-9]{2})(?-u:\b)"));
static TRAILING_NUMBER: LazyLock<Regex> = LazyLock::new(|| compile(r"(?-u:\b)[0-9]+(?-u:\b)$"));

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NormalizedTitle {
    pub original: String,
    pub normalized: String,
    pub clean_base_title: String,
    pub denoised_title: String,
    pub tokens: Vec<String>,
    pub season: i64,
    pub part: i64,
    pub year: i64,
    pub is_main: bool,
    pub is_extra: bool,
}

impl NormalizedTitle {
    pub(super) fn search_text(&self) -> &str {
        [
            &self.denoised_title,
            &self.clean_base_title,
            &self.normalized,
        ]
        .into_iter()
        .find(|text| !text.is_empty())
        .map_or("", String::as_str)
    }
}

pub fn normalize_title(title: &str) -> NormalizedTitle {
    if title.is_empty() {
        return NormalizedTitle::default();
    }

    let season = match extract_season_number(title) {
        NOT_FOUND => extract_word_ordinal_season(title),
        season => season,
    };
    let normalized = normalize_text(title);
    let (clean_base_title, denoised_title) = clean_base_titles(&normalized);
    let tokens = tokenize(&normalized);

    NormalizedTitle {
        original: title.to_owned(),
        normalized,
        clean_base_title,
        denoised_title,
        tokens,
        season,
        part: extract_part_number(title),
        year: extract_year(title),
        is_main: false,
        is_extra: false,
    }
}

pub fn extract_part_number(title: &str) -> i64 {
    let lower = to_lower(title);

    if let Some(part) = [&*PART_EXPLICIT, &*PART_ORDINAL]
        .into_iter()
        .find_map(|pattern| first_number(pattern, &lower))
    {
        return part;
    }

    let Some(captures) = PART_ROMAN.captures(&lower) else {
        return NOT_FOUND;
    };
    let numeral = to_lower(&captures[1]);

    if AMBIGUOUS_ROMAN_NUMERALS.contains(&numeral.as_str()) {
        return NOT_FOUND;
    }

    roman_numeral_value(&numeral).unwrap_or(NOT_FOUND)
}

pub fn extract_year(title: &str) -> i64 {
    first_number(&YEAR_IN_PARENTHESES, title)
        .filter(|year| PARENTHESIZED_YEARS.contains(year))
        .or_else(|| first_number(&STANDALONE_YEAR, title))
        .unwrap_or(NOT_FOUND)
}

pub(super) fn significant_tokens(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .filter(|token| !is_noise_word(token) && token.len() > 1)
        .cloned()
        .collect()
}

pub(super) fn weighted_token_match_ratio(tokens: &[String], others: &[String]) -> f64 {
    if tokens.is_empty() || others.is_empty() {
        return 0.0;
    }

    let others: HashSet<&str> = others.iter().map(String::as_str).collect();
    let (total_weight, matched_weight) =
        tokens.iter().fold((0.0, 0.0), |(total, matched), token| {
            let weight = token_weight(token);
            let matched = if others.contains(token.as_str()) {
                matched + weight
            } else {
                matched
            };

            (total + weight, matched)
        });

    matched_weight / total_weight
}

pub(super) fn first_number(pattern: &Regex, text: &str) -> Option<i64> {
    let captures = pattern.captures(text)?;

    atoi(&captures[1]).ok()
}

pub(super) fn roman_numeral_value(numeral: &str) -> Option<i64> {
    ROMAN_NUMERALS
        .iter()
        .find(|(candidate, _)| *candidate == numeral)
        .map(|&(_, value)| value)
}

fn normalize_text(title: &str) -> String {
    let lower = to_lower(title);
    let replaced = CHARACTER_REPLACEMENTS
        .iter()
        .fold(lower, |text, (from, to)| text.replace(from, to));
    let reworded = WORD_REPLACEMENTS
        .iter()
        .fold(replaced, |text, (word, replacement)| {
            replace_word(&text, word, replacement)
        });
    let without_tv = replace_word(&reworded.replace("(tv)", ""), "&", "and");
    let without_possessives = POSSESSIVES
        .iter()
        .fold(without_tv, |text, possessive| text.replace(possessive, " "));
    let without_quotes = QUOTES
        .iter()
        .fold(without_possessives, |text, quote| text.replace(quote, ""));
    let markers = [
        &*SEASON_EXPLICIT,
        &*SEASON_ORDINAL,
        &*SEASON_WORD_ORDINAL,
        &*SEASON_SUFFIX,
        &*PART_EXPLICIT,
        &*PART_ORDINAL,
        &*PART_ROMAN,
    ];

    let without_markers = markers
        .into_iter()
        .fold(symbols_to_spaces(&without_quotes), |text, marker| {
            marker.replace_all(&text, " ").into_owned()
        });

    collapse_whitespace(&without_markers)
}

fn replace_word(text: &str, word: &str, replacement: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut start = 0;

    while let Some(offset) = text[start..].find(word) {
        let index = start + offset;
        let end = index + word.len();
        let starts_word = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
        let ends_word = end == text.len() || !bytes[end].is_ascii_alphanumeric();

        if starts_word && ends_word {
            output.push_str(&text[start..index]);
            output.push_str(replacement);
            start = end;
        } else {
            output.push_str(&text[start..=index]);
            start = index + 1;
        }
    }
    output.push_str(&text[start..]);

    output
}

fn symbols_to_spaces(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut previous_was_space = false;

    for character in text.chars() {
        if matches!(character, 'a'..='z' | '0'..='9' | ' ') {
            output.push(character);
            previous_was_space = character == ' ';
        } else if !previous_was_space {
            output.push(' ');
            previous_was_space = true;
        }
    }

    output
}

fn collapse_whitespace(text: &str) -> String {
    tokenize(text).join(" ")
}

fn tokenize(text: &str) -> Vec<String> {
    text.split(TOKEN_SEPARATORS)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

fn clean_base_titles(normalized: &str) -> (String, String) {
    let without_number = TRAILING_NUMBER.replace_all(normalized, " ");
    let base: Vec<&str> = without_number
        .split_whitespace()
        .filter(|token| !FORMAT_WORDS.contains(token) && roman_numeral_value(token).is_none())
        .collect();
    let denoised: Vec<&str> = base
        .iter()
        .copied()
        .filter(|token| !is_noise_word(token))
        .collect();

    (base.join(" "), denoised.join(" "))
}

fn is_noise_word(word: &str) -> bool {
    NOISE_WORDS.contains(&word)
}

fn token_weight(token: &str) -> f64 {
    if is_noise_word(token) {
        NOISE_WORD_WEIGHT
    } else if is_year_token(token) {
        YEAR_WEIGHT
    } else {
        WORD_WEIGHT
    }
}

fn is_year_token(token: &str) -> bool {
    let bytes = token.as_bytes();

    bytes.len() == 4
        && (token.starts_with("19") || token.starts_with("20"))
        && bytes[2].is_ascii_digit()
        && bytes[3].is_ascii_digit()
}
