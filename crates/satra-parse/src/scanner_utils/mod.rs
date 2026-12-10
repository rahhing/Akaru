mod normalization;
mod query;
mod season;

use self::normalization::{significant_tokens, weighted_token_match_ratio};
pub use self::{
    normalization::{NormalizedTitle, extract_part_number, extract_year, normalize_title},
    query::{
        SmartSearchTitles, build_advanced_query, build_part_query, build_search_query,
        build_season_query, build_smart_search_titles, sanitize_query,
    },
    season::extract_season_number,
};

pub fn compare_titles(first: &str, second: &str) -> f64 {
    weighted_token_match_ratio(
        &normalize_title(first).tokens,
        &normalize_title(second).tokens,
    )
}

pub fn find_best_match<'a, S: AsRef<str>>(target: &str, candidates: &'a [S]) -> Option<&'a str> {
    let target_tokens = normalize_title(target).tokens;
    let mut best: Option<(&str, f64)> = None;

    for candidate in candidates.iter().map(AsRef::as_ref) {
        let score = weighted_token_match_ratio(&target_tokens, &normalize_title(candidate).tokens);
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((candidate, score));
        }
    }

    best.map(|(candidate, _)| candidate)
}

pub fn get_significant_tokens(title: &str) -> Vec<String> {
    significant_tokens(&normalize_title(title).tokens)
}
