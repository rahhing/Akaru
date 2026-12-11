use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{
    normalization::{NOT_FOUND, extract_part_number, normalize_title},
    season::extract_season_number,
};
use crate::{
    go_compat::{case::to_lower, strconv::float_to_int},
    pattern::compile,
};

const MIN_PREFIX_LEN: usize = 5;
const PART_NUMERALS: [&str; 8] = ["II", "III", "IV", "V", "VI", "VII", "VIII", "IX"];
const FIRST_NUMBERED_PART: i64 = 2;
const PREFIX_DELIMITERS: [&str; 2] = [":", " - "];

static SEARCH_SYNTAX: LazyLock<Regex> = LazyLock::new(|| compile(r#"[()\[\]{}|"'~*?\\^!]"#));
static REPEATED_SPACE: LazyLock<Regex> = LazyLock::new(|| compile(r"[\t\n\f\r ]{2,}"));

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SmartSearchTitles {
    pub titles: Vec<String>,
    pub season: i64,
    pub part: i64,
}

pub fn sanitize_query(query: &str) -> String {
    let spaced = SEARCH_SYNTAX.replace_all(query, " ");

    REPEATED_SPACE.replace_all(&spaced, " ").trim().to_owned()
}

pub fn build_search_query(title: &str) -> String {
    sanitize_query(normalize_title(title).search_text())
}

pub fn build_advanced_query<S: AsRef<str>>(titles: &[S]) -> String {
    let mut seen = HashSet::new();

    let parts: Vec<String> = titles
        .iter()
        .map(AsRef::as_ref)
        .filter(|title| !title.is_empty())
        .map(build_search_query)
        .filter(|query| !query.is_empty() && seen.insert(query.clone()))
        .collect();

    match parts.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        _ => format!("({})", parts.join(" | ")),
    }
}

pub fn build_season_query(title: &str, season: i64) -> String {
    let base = build_search_query(title);

    if season <= 1 {
        return base;
    }

    let ordinal = integer_to_ordinal(season);

    format!(
        "({base} S{season:02} | {base} S{season} | {base} Season {season} | {base} {ordinal} Season)"
    )
}

pub fn build_part_query(title: &str, part: i64) -> String {
    let base = build_search_query(title);

    if part <= 1 {
        return base;
    }

    let numeral = usize::try_from(part - FIRST_NUMBERED_PART)
        .ok()
        .and_then(|index| PART_NUMERALS.get(index));
    let variants: Vec<String> = [
        Some(format!("{base} Part {part}")),
        numeral.map(|numeral| format!("{base} Part {numeral}")),
        Some(format!("{base} {} Cour", integer_to_ordinal(part))),
    ]
    .into_iter()
    .flatten()
    .collect();

    format!("({})", variants.join(" | "))
}

pub fn build_smart_search_titles<S: AsRef<str>>(titles: &[S]) -> SmartSearchTitles {
    let mut result = SmartSearchTitles {
        titles: Vec::new(),
        season: NOT_FOUND,
        part: NOT_FOUND,
    };
    let mut seen = HashSet::new();

    for title in titles
        .iter()
        .map(AsRef::as_ref)
        .filter(|title| !title.is_empty())
    {
        let season = extract_season_number(title);

        if season > 0 && result.season <= 0 {
            result.season = season;
        }

        let part = extract_part_number(title);

        if part > 0 && result.part <= 0 {
            result.part = part;
        }

        let normalized = normalize_title(title);
        let clean_base = (!normalized.clean_base_title.is_empty())
            .then(|| sanitize_query(&normalized.clean_base_title));
        let prefixes = PREFIX_DELIMITERS
            .iter()
            .filter_map(|delimiter| meaningful_prefix(title, delimiter))
            .map(build_search_query);

        let variants = [sanitize_query(normalized.search_text())]
            .into_iter()
            .chain(clean_base)
            .chain(prefixes);

        for variant in variants {
            let variant = variant.trim();
            if !variant.is_empty() && seen.insert(to_lower(variant)) {
                result.titles.push(variant.to_owned());
            }
        }
    }

    result
}

fn meaningful_prefix<'a>(title: &'a str, delimiter: &str) -> Option<&'a str> {
    let index = title.find(delimiter).filter(|&index| index > 0)?;
    let prefix = title[..index].trim();

    (prefix.len() >= MIN_PREFIX_LEN).then_some(prefix)
}

fn integer_to_ordinal(number: i64) -> String {
    let magnitude = float_to_int((number as f64).abs());
    let suffix = match (magnitude % 100, magnitude % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };

    format!("{number}{suffix}")
}
