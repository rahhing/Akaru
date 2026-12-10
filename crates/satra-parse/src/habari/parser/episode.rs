use crate::{
    go_compat::{
        strconv::{ParseIntError, atoi, is_atoi},
        text::byte_suffix,
    },
    habari::{
        keyword::{Keyword, KeywordCategory, KeywordKind, keywords_where},
        lexical::{is_digits_only, is_number, is_number_or_like, is_number_zero_padded},
        parser::{Parser, season::RangeKind},
        queries::Skipping,
        token::{MetadataField, TokenCategory, TokenKind},
        token_list::TokenId,
    },
};

const ALT_NUMBER_PATTERN: [TokenCategory; 3] = [
    TokenCategory::OpeningBracket,
    TokenCategory::Unknown,
    TokenCategory::ClosingBracket,
];
const UNREASONABLE_EPISODE_NUMBERS: [&str; 2] = ["3.0", "1.11"];
const RANGE_WORD: &str = "OF";
const PADDING_THRESHOLD: i64 = 10;
const SURROUNDING_UNKNOWN_TOKENS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    AfterDash,
    Aggressive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Enclosure {
    Outside,
    Inside,
}

impl Parser {
    pub(super) fn parse_episode(&mut self) {
        let strategies: [fn(&mut Self) -> bool; 8] = [
            Self::parse_known_episode_alt_number,
            Self::parse_episode_followed_by_alt_number,
            |parser| parser.parse_keywords_with_episodes(Enclosure::Outside),
            Self::parse_episode_by_range_word,
            |parser| parser.parse_episode_by_searching(Search::AfterDash),
            |parser| parser.parse_keywords_with_episodes(Enclosure::Inside),
            Self::parse_episode_by_enclosed_number,
            |parser| parser.parse_episode_by_searching(Search::Aggressive),
        ];

        for strategy in strategies {
            if strategy(self) {
                return;
            }
        }
    }

    fn alt_number_after(&self, id: TokenId) -> Option<TokenId> {
        let sequence = self.list.sequence_after(
            self.list.index_of(id),
            &ALT_NUMBER_PATTERN,
            Skipping::Delimiters,
        )?;
        let [opening, number, closing] = sequence.tokens[..] else {
            return None;
        };

        let is_parenthesized_number = self.list.get(opening).value == "("
            && self.list.get(number).is_number_kind()
            && self.list.get(closing).value == ")";
        is_parenthesized_number.then_some(number)
    }

    fn parse_known_episode_alt_number(&mut self) -> bool {
        let Some(episodes) = self.list.with_field(MetadataField::EpisodeNumber) else {
            return false;
        };
        let last = episodes[episodes.len() - 1];

        let has_alt_sequence = self
            .list
            .sequence_after(
                self.list.index_of(last),
                &ALT_NUMBER_PATTERN,
                Skipping::Delimiters,
            )
            .is_some();

        if !has_alt_sequence {
            if episodes.len() == 1
                && let Some(range) = self.list.number_range_after(last, Skipping::Nothing)
            {
                self.list
                    .get_mut(range.second())
                    .set_field(MetadataField::EpisodeNumber);
            }
            return true;
        }

        if let Some(alt) = self.alt_number_after(last) {
            self.list
                .get_mut(alt)
                .set_field(MetadataField::EpisodeNumberAlt);
        }
        true
    }

    fn parse_episode_followed_by_alt_number(&mut self) -> bool {
        for id in self.list.ids() {
            let token = self.list.get(id);

            if !token.is_number_or_like_kind() || !token.is_unknown() {
                continue;
            }

            let Some(alt) = self.alt_number_after(id) else {
                continue;
            };

            self.list
                .get_mut(id)
                .set_field(MetadataField::EpisodeNumber);
            self.list
                .get_mut(alt)
                .set_field(MetadataField::EpisodeNumberAlt);
            return true;
        }
        false
    }

    fn parse_episode_by_searching(&mut self, search: Search) -> bool {
        if let Some(found) = self.search_number_before_first_bracket(search) {
            return found;
        }
        if self.search_number_between_dashes() {
            return true;
        }
        self.search_last_number(search)
    }

    fn search_number_before_first_bracket(&mut self, search: Search) -> Option<bool> {
        let first_bracket_or_keyword = self.list.ids().into_iter().find(|&id| {
            let token = self.list.get(id);
            (token.is_opening_bracket() || token.is_keyword()) && self.list.index_of(id) != 0
        })?;
        let number = self.list.previous_non_delimiter(first_bracket_or_keyword)?;
        let number_token = self.list.get(number);

        if !number_token.is_number_or_like_kind() || !number_token.is_unknown() {
            return None;
        }

        if let Some(range) = self.list.episode_range_before(number)
            && is_reasonable_episode_number(&self.list.get(range.second()).value)
            && self
                .list
                .number_range_before(range.second(), Skipping::Nothing)
                .is_none()
        {
            self.list
                .get_mut(range.second())
                .set_field(MetadataField::EpisodeNumber);
            self.list
                .get_mut(number)
                .set_field(MetadataField::EpisodeNumber);
            return Some(true);
        }

        if search == Search::AfterDash && !self.list.has_dash_before(number) {
            return None;
        }
        if search == Search::Aggressive && self.list.get(number).is_number_kind() {
            let value = &self.list.get(number).value;
            let value_number = atoi(value).ok()?;

            if value_number < PADDING_THRESHOLD && !is_number_zero_padded(value) {
                return None;
            }
            if !self.list.is_isolated(number) {
                return None;
            }
        }

        self.list
            .get_mut(number)
            .set_field(MetadataField::EpisodeNumber);
        Some(true)
    }

    fn search_number_between_dashes(&mut self) -> bool {
        for id in self.list.ids() {
            let token = self.list.get(id);

            if !token.is_unknown() || !token.is_number_or_like_kind() {
                continue;
            }
            if !self.list.has_dash_before(id) || !self.list.has_dash_after(id) {
                continue;
            }
            if self
                .list
                .number_range_before(id, Skipping::Nothing)
                .is_some()
                || self
                    .list
                    .number_range_after(id, Skipping::Nothing)
                    .is_some()
            {
                continue;
            }

            self.list
                .get_mut(id)
                .set_field(MetadataField::EpisodeNumber);
            return true;
        }
        false
    }

    fn last_candidate_number(&self) -> Option<(TokenId, usize)> {
        let mut last = None;
        let mut count = 0;

        for id in self.list.ids() {
            let token = self.list.get(id);

            if token.is_year() {
                continue;
            }
            if !(token.is_number_or_like_kind() && token.is_unknown() && !token.is_keyword()) {
                continue;
            }
            if token.is_number_kind() {
                let Ok(value) = atoi(&token.value) else {
                    continue;
                };
                if value < PADDING_THRESHOLD && !is_number_zero_padded(&token.value) {
                    continue;
                }
            }
            last = Some(id);
            count += 1;
        }

        last.map(|id| (id, count))
    }

    fn search_last_number(&mut self, search: Search) -> bool {
        let Some((number, count)) = self.last_candidate_number() else {
            return false;
        };

        if let Some(range) = self.list.number_range_before(number, Skipping::Delimiters)
            && is_reasonable_episode_number(&self.list.get(range.second()).value)
        {
            let range_start = range.second();
            let is_padded_after_unpadded = is_number_zero_padded(&self.list.get(number).value)
                && !is_number_zero_padded(&self.list.get(range_start).value);

            if !is_padded_after_unpadded {
                self.list
                    .get_mut(range_start)
                    .set_field(MetadataField::EpisodeNumber);
            }
            self.list
                .get_mut(number)
                .set_field(MetadataField::EpisodeNumber);
            return true;
        }

        if search == Search::AfterDash && !self.list.has_dash_before(number) {
            return false;
        }
        if search == Search::Aggressive && !self.is_plausible_last_episode(number, count) {
            return false;
        }

        self.list
            .get_mut(number)
            .set_field(MetadataField::EpisodeNumber);
        true
    }

    fn is_plausible_last_episode(&self, number: TokenId, count: usize) -> bool {
        if count > 1 {
            return false;
        }

        let followed_by_dash = self.list.has_dash_after(number) && !self.list.is_first(number);

        if followed_by_dash
            && !self.list.is_between_unknown_tokens(
                number,
                SURROUNDING_UNKNOWN_TOKENS,
                SURROUNDING_UNKNOWN_TOKENS,
            )
        {
            return false;
        }

        let token = self.list.get(number);

        if token.is_number_kind() {
            let Ok(value) = atoi(&token.value) else {
                return false;
            };

            if value < PADDING_THRESHOLD && !is_number_zero_padded(&token.value) {
                return false;
            }
            if !self.list.is_isolated(number) {
                return false;
            }

            let relation = self.list.season_relation(number);
            if relation.season_found && !relation.after_season {
                return false;
            }
        } else if token.is_number_like_kind() && !is_reasonable_episode_number(&token.value) {
            return false;
        }
        true
    }

    fn parse_keywords_with_episodes(&mut self, enclosure: Enclosure) -> bool {
        let mut found_episode = false;
        let view = self.list.view();

        for position in 0..view.len() {
            let id = self.list.read(view, position);
            let token = self.list.get(id);

            if token.is_keyword() || !token.is_unknown() {
                continue;
            }

            let wanted_enclosure = match enclosure {
                Enclosure::Inside => token.enclosed,
                Enclosure::Outside => !token.enclosed,
            };

            if !wanted_enclosure {
                continue;
            }

            let normalized = token.normalized();
            let keywords = keywords_where(|keyword| {
                matches!(
                    keyword.kind,
                    KeywordKind::CombinedWithNumber | KeywordKind::SeparatedWithNumber
                ) && !keyword.category.is_numbering_prefix()
                    && normalized.starts_with(keyword.value)
            });

            for keyword in &keywords {
                if keyword.kind == KeywordKind::CombinedWithNumber
                    && self.split_combined_keyword_number(id, keyword)
                {
                    found_episode = true;
                    break;
                }
                if keyword.kind == KeywordKind::SeparatedWithNumber
                    && let Some(is_episode) = self.mark_separated_keyword_number(id, keyword)
                {
                    found_episode |= is_episode;
                    break;
                }
            }
        }

        found_episode
    }

    fn split_combined_keyword_number(&mut self, id: TokenId, keyword: &Keyword) -> bool {
        let normalized = self.list.get(id).normalized();
        let remaining = normalized
            .strip_prefix(keyword.value)
            .unwrap_or(&normalized);

        if remaining.is_empty() || !is_number_or_like(remaining) {
            return false;
        }

        let remaining_is_number = is_number(remaining);
        let field = episode_field_for(keyword);

        let prefix = self.list.create(keyword.value);
        let prefix_token = self.list.get_mut(prefix);

        prefix_token.identify_keyword(keyword.category, keyword.kind);
        prefix_token.kind = TokenKind::Word;

        let number_value = byte_suffix(&self.list.get(id).value, keyword.value.len());
        let number = self.list.create(number_value);
        let number_token = self.list.get_mut(number);

        number_token.set_field(field);
        number_token.kind = if remaining_is_number {
            TokenKind::Number
        } else {
            TokenKind::NumberLike
        };

        let index = self.list.index_of(id);

        self.list.replace_with_many(index, &[prefix, number]);
        if remaining_is_number {
            self.list.merge_decimal(number);
        }

        if let Some(range) = self.list.number_range_after(number, Skipping::Nothing) {
            self.list.get_mut(range.second()).set_field(field);
        }
        true
    }

    fn mark_separated_keyword_number(&mut self, id: TokenId, keyword: &Keyword) -> Option<bool> {
        let next = self.list.next_non_delimiter(id)?;
        let next_token = self.list.get(next);

        if !(next_token.is_number_or_like_kind() && next_token.is_unknown()) {
            return None;
        }

        let field = episode_field_for(keyword);

        self.list
            .get_mut(id)
            .identify_keyword(keyword.category, keyword.kind);
        self.list.get_mut(next).set_field(field);

        let first_is_padded = is_number_zero_padded(&self.list.get(next).value);

        if let Some(range) = self.number_range_after_token(next, first_is_padded)
            && range.kind == RangeKind::SameNumbering
        {
            self.list.get_mut(range.end).set_field(field);
        }
        Some(keyword.category == KeywordCategory::EpisodePrefix)
    }

    fn parse_episode_by_enclosed_number(&mut self) -> bool {
        for id in self.list.ids() {
            let token = self.list.get(id);

            if !token.is_unknown() || !token.is_number_or_like_kind() || !token.enclosed {
                continue;
            }

            let opened = self
                .list
                .token_before(id)
                .is_some_and(|previous| self.list.get(previous).is_opening_bracket());
            let closed = self
                .list
                .token_after(id)
                .is_some_and(|next| self.list.get(next).is_closing_bracket());

            if !opened || !closed {
                continue;
            }

            self.list
                .get_mut(id)
                .set_field(MetadataField::EpisodeNumber);
            return true;
        }
        false
    }

    fn parse_episode_by_range_word(&mut self) -> bool {
        for id in self.list.ids() {
            let token = self.list.get(id);

            if !token.is_unknown() || !token.is_number_or_like_kind() {
                continue;
            }

            let Some(word) = self
                .list
                .next_non_delimiter(id)
                .filter(|&word| self.list.get(word).normalized() == RANGE_WORD)
            else {
                continue;
            };
            let Some(total) = self
                .list
                .next_non_delimiter(word)
                .filter(|&total| self.list.get(total).is_number_or_like_kind())
            else {
                continue;
            };

            self.list
                .get_mut(id)
                .set_field(MetadataField::EpisodeNumber);
            self.list.get_mut(word).category = TokenCategory::Known;
            self.list
                .get_mut(total)
                .set_field(MetadataField::OtherEpisodeNumber);
            return true;
        }
        false
    }
}

fn episode_field_for(keyword: &Keyword) -> MetadataField {
    if keyword.category == KeywordCategory::EpisodePrefix {
        MetadataField::EpisodeNumber
    } else {
        MetadataField::OtherEpisodeNumber
    }
}

pub(super) fn is_reasonable_episode_number(text: &str) -> bool {
    if UNREASONABLE_EPISODE_NUMBERS.contains(&text) {
        return false;
    }
    if is_digits_only(text) || is_atoi(text) {
        return true;
    }

    let Some(dot) = text.find('.') else {
        return true;
    };

    match atoi(&text[dot + 1..]) {
        Ok(_) => false,
        Err(ParseIntError::Syntax) => true,
        Err(ParseIntError::Range { clamped }) => clamped <= 5,
    }
}
