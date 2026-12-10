use std::collections::BTreeMap;

use crate::{
    go_compat::{case::to_upper, text::rune_count},
    habari::{
        keyword::KeywordCategory,
        lexical::is_number_zero_padded,
        token::{MetadataField, Token, TokenCategory, TokenKind},
        token_list::{TokenId, TokenList},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skipping {
    Nothing,
    Delimiters,
    DelimitersAndSeparators,
}

impl Skipping {
    fn skips(self, token: &Token) -> bool {
        match self {
            Self::Nothing => false,
            Self::Delimiters => token.is_delimiter(),
            Self::DelimitersAndSeparators => token.is_delimiter() || token.is_separator(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Sequence {
    pub(super) tokens: Vec<TokenId>,
    pub(super) skipped: usize,
}

impl Sequence {
    pub(super) fn first(&self) -> TokenId {
        self.tokens[0]
    }

    pub(super) fn second(&self) -> TokenId {
        self.tokens[1]
    }
}

const SEPARATOR_THEN_UNKNOWN: [TokenCategory; 2] =
    [TokenCategory::Separator, TokenCategory::Unknown];

impl TokenList {
    pub(super) fn token_after(&self, id: TokenId) -> Option<TokenId> {
        let index = self.index_of(id);

        if index == -1 {
            return None;
        }
        self.at(index + 1)
    }

    pub(super) fn token_before(&self, id: TokenId) -> Option<TokenId> {
        let index = self.index_of(id);

        if index == -1 {
            return None;
        }
        self.at(index - 1)
    }

    pub(super) fn next_non_delimiter(&self, id: TokenId) -> Option<TokenId> {
        let index = self.index_of(id);

        if index == -1 {
            return None;
        }
        (index + 1..self.len())
            .filter_map(|position| self.at(position))
            .find(|&candidate| !self.get(candidate).is_delimiter())
    }

    pub(super) fn previous_non_delimiter(&self, id: TokenId) -> Option<TokenId> {
        let index = self.index_of(id);

        if index == -1 {
            return None;
        }
        (0..index)
            .rev()
            .filter_map(|position| self.at(position))
            .find(|&candidate| !self.get(candidate).is_delimiter())
    }

    pub(super) fn sequence_after(
        &self,
        start: isize,
        categories: &[TokenCategory],
        skipping: Skipping,
    ) -> Option<Sequence> {
        let start = start.max(-1);

        if start + 1 > self.len() {
            return None;
        }

        self.collect_sequence(start + 1..self.len(), categories, skipping)
    }

    pub(super) fn sequence_before(
        &self,
        start: isize,
        categories: &[TokenCategory],
        skipping: Skipping,
    ) -> Option<Sequence> {
        let start = start.min(self.len());

        if start < 0 {
            return None;
        }

        self.collect_sequence((0..start).rev(), categories, skipping)
    }

    fn collect_sequence(
        &self,
        positions: impl Iterator<Item = isize>,
        categories: &[TokenCategory],
        skipping: Skipping,
    ) -> Option<Sequence> {
        let mut tokens = Vec::with_capacity(categories.len());
        let mut skipped = 0;

        for position in positions {
            if tokens.len() == categories.len() {
                break;
            }

            let id = self.at(position)?;
            let token = self.get(id);

            if skipping.skips(token) {
                skipped += 1;
                continue;
            }
            if token.category != categories[tokens.len()] {
                break;
            }
            tokens.push(id);
        }

        (tokens.len() == categories.len()).then_some(Sequence { tokens, skipped })
    }

    pub(super) fn is_isolated(&self, id: TokenId) -> bool {
        if self.index_of(id) == -1 {
            return false;
        }

        let isolated_on_the_left = match self.token_before(id) {
            None => true,
            Some(previous) => {
                let previous_value = self.get(previous).value.as_str();
                match self.token_before(previous) {
                    None => true,
                    Some(before_previous) => {
                        (previous_value == "." && !self.get(before_previous).is_number_kind())
                            || previous_value != "."
                    }
                }
            }
        };
        let isolated_on_the_right = self.token_after(id).is_none_or(|next| {
            let next = self.get(next);
            next.is_delimiter() || next.is_opening_bracket()
        });

        isolated_on_the_left && isolated_on_the_right
    }

    pub(super) fn is_in_first_half(&self, id: TokenId) -> bool {
        let index = self.index_of(id);
        index != -1 && index <= self.len() / 2
    }

    pub(super) fn is_after_file_metadata(&self, id: TokenId) -> bool {
        let index = self.index_of(id);

        if index == -1 {
            return false;
        }

        self.ids().into_iter().enumerate().any(|(position, other)| {
            let position = position as isize;
            self.get(other).is_file_info_metadata()
                && position != index
                && position < index
                && !self.is_in_first_half(other)
        })
    }

    pub(super) fn season_relation(&self, id: TokenId) -> SeasonRelation {
        let index = self.index_of(id);

        if index == -1 {
            return SeasonRelation::default();
        }

        let mut relation = SeasonRelation::default();

        for (position, other) in self.ids().into_iter().enumerate() {
            let token = self.get(other);
            if token.has_field(MetadataField::Season) {
                relation.season_found = true;
                if (position as isize) < index {
                    relation.after_season = true;
                }
            }
        }
        relation
    }

    pub(super) fn is_last(&self, id: TokenId) -> bool {
        self.index_of(id) == self.len() - 1
    }

    pub(super) fn is_first(&self, id: TokenId) -> bool {
        self.index_of(id) == 0
    }

    pub(super) fn has_dash_before(&self, id: TokenId) -> bool {
        self.previous_non_delimiter(id)
            .is_some_and(|previous| self.get(previous).is_dash_separator())
    }

    pub(super) fn has_dash_after(&self, id: TokenId) -> bool {
        self.next_non_delimiter(id)
            .is_some_and(|next| self.get(next).is_dash_separator())
    }

    pub(super) fn episode_range_before(&self, id: TokenId) -> Option<Sequence> {
        let range = self.sequence_before(
            self.index_of(id),
            &SEPARATOR_THEN_UNKNOWN,
            Skipping::Delimiters,
        )?;
        let number = self.get(range.second());

        if !number.is_number_or_like_kind() || number.is_keyword() {
            return None;
        }
        if range.skipped > 0
            && self.get(range.first()).is_dash_separator()
            && !is_number_zero_padded(&number.value)
        {
            return None;
        }
        Some(range)
    }

    pub(super) fn number_range_before(&self, id: TokenId, skipping: Skipping) -> Option<Sequence> {
        let range = self.sequence_before(self.index_of(id), &SEPARATOR_THEN_UNKNOWN, skipping)?;
        let number = self.get(range.second());

        (number.is_number_or_like_kind() && !number.is_keyword()).then_some(range)
    }

    pub(super) fn number_range_after(&self, id: TokenId, skipping: Skipping) -> Option<Sequence> {
        let range = self.sequence_after(self.index_of(id), &SEPARATOR_THEN_UNKNOWN, skipping)?;

        self.get(range.second()).is_number_kind().then_some(range)
    }

    pub(super) fn all_unknown_tokens_are_enclosed(&self) -> bool {
        self.ids().into_iter().all(|id| {
            let token = self.get(id);
            token.is_keyword_category(KeywordCategory::FileExtension)
                || !(token.is_unknown() && !token.enclosed && rune_count(&token.value) > 1)
        })
    }

    pub(super) fn walk_and_collect(
        &self,
        start: isize,
        collect: impl Fn(&Token) -> bool,
        stop: impl Fn(&Token) -> bool,
    ) -> Option<Vec<TokenId>> {
        if start + 1 > self.len() - 1 {
            return None;
        }

        let mut collected = Vec::new();

        for id in self.ids().into_iter().skip(start.max(0) as usize) {
            let token = self.get(id);

            if stop(token) {
                break;
            }
            if collect(token) {
                collected.push(id);
            }
        }
        (!collected.is_empty()).then_some(collected)
    }

    pub(super) fn walk_back_and_collect(
        &self,
        start: isize,
        collect: impl Fn(&Token) -> bool,
        stop: impl Fn(&Token) -> bool,
    ) -> Option<Vec<TokenId>> {
        if start - 1 < 0 {
            return None;
        }

        let mut collected = Vec::new();

        for position in (0..=start).rev() {
            let Some(id) = self.at(position) else {
                continue;
            };
            let token = self.get(id);

            if stop(token) {
                break;
            }
            if collect(token) {
                collected.push(id);
            }
        }
        (!collected.is_empty()).then_some(collected)
    }

    pub(super) fn first_after(
        &self,
        start: isize,
        predicate: impl Fn(&Token) -> bool,
    ) -> Option<TokenId> {
        let start = start.max(-1);
        (start + 1..self.len())
            .filter_map(|position| self.at(position))
            .find(|&id| predicate(self.get(id)))
    }

    pub(super) fn first_before(
        &self,
        start: isize,
        predicate: impl Fn(&Token) -> bool,
    ) -> Option<TokenId> {
        let start = start.min(self.len());
        (0..start.max(0))
            .rev()
            .filter_map(|position| self.at(position))
            .find(|&id| predicate(self.get(id)))
    }

    pub(super) fn filter(&self, predicate: impl Fn(&Token) -> bool) -> Option<Vec<TokenId>> {
        let found: Vec<TokenId> = self
            .ids()
            .into_iter()
            .filter(|&id| predicate(self.get(id)))
            .collect();
        (!found.is_empty()).then_some(found)
    }

    pub(super) fn with_field(&self, field: MetadataField) -> Option<Vec<TokenId>> {
        self.filter(|token| token.has_field(field))
    }

    pub(super) fn with_keyword_category(&self, category: KeywordCategory) -> Option<Vec<TokenId>> {
        self.filter(|token| token.is_keyword_category(category))
    }

    pub(super) fn is_between_unknown_tokens(&self, id: TokenId, left: usize, right: usize) -> bool {
        let unknowns = |count: usize| vec![TokenCategory::Unknown; count];
        let index = self.index_of(id);

        let left_found = left == 0
            || self
                .sequence_before(index, &unknowns(left), Skipping::DelimitersAndSeparators)
                .is_some();
        let right_found = right == 0
            || self
                .sequence_after(index, &unknowns(right), Skipping::DelimitersAndSeparators)
                .is_some();

        left_found && right_found
    }

    pub(super) fn following_values(&self, start: isize, values: &[&str]) -> Option<Vec<TokenId>> {
        let first = start + 1;

        if first + values.len() as isize > self.len() {
            return None;
        }

        let mut matched = Vec::with_capacity(values.len());

        for (offset, expected) in values.iter().enumerate() {
            let id = self.at(first + offset as isize)?;
            let token = self.get(id);

            if to_upper(&token.value) != to_upper(expected) {
                break;
            }

            let Some(found) = self.find_by_identity(token.identity) else {
                break;
            };

            matched.push(found);
        }

        (matched.len() == values.len()).then_some(matched)
    }

    pub(super) fn slice_between(&self, start: isize, end: isize) -> Option<Vec<TokenId>> {
        if start < 0 || end < 0 || start > end || start > self.len() || end > self.len() {
            return None;
        }
        Some(self.ids()[start as usize..end as usize].to_vec())
    }

    fn slice_inclusive(&self, start: isize, end: isize) -> Option<Vec<TokenId>> {
        if start < 0 || end < 0 || start > end || end + 1 > self.len() {
            return None;
        }
        Some(self.ids()[start as usize..=end as usize].to_vec())
    }

    pub(super) fn merge_decimal(&mut self, id: TokenId) -> bool {
        if !self.get(id).is_number_kind() {
            return false;
        }

        let Some(dot) = self
            .token_after(id)
            .filter(|&dot| self.get(dot).is_dot_delimiter())
        else {
            return false;
        };
        let Some(fraction) = self
            .token_after(dot)
            .filter(|&fraction| self.get(fraction).is_number_kind())
        else {
            return false;
        };

        if self.token_after(fraction).is_none() && !self.is_last(fraction) {
            return false;
        }

        let fraction_value = self.get(fraction).value.clone();
        let token = self.get_mut(id);

        token.value = format!("{}.{fraction_value}", token.value);
        token.kind = TokenKind::NumberLike;

        self.remove_at(self.index_of(dot));
        self.remove_at(self.index_of(fraction));
        true
    }

    pub(super) fn combine(&mut self, begin: TokenId, end: TokenId, field: MetadataField) {
        let begin_index = self.index_of(begin);
        let end_index = self.index_of(end);

        let Some(mut span) = self.slice_inclusive(begin_index, end_index) else {
            return;
        };

        let includes_opening_parenthesis = span.iter().any(|&id| self.get(id).value == "(");

        for &id in &span {
            let token = self.get_mut(id);
            let is_bracket = token.is_opening_bracket() || token.is_closing_bracket();
            if is_bracket && token.value != "(" && token.value != ")" {
                token.value.clear();
            }
        }

        let mut end = end;

        let closing_parenthesis = self.next_non_delimiter(end).filter(|&next| {
            let next = self.get(next);
            next.is_closing_bracket() && next.value == ")"
        });

        if let Some(closing) = closing_parenthesis
            && includes_opening_parenthesis
        {
            end = closing;
            self.overwrite_at((end_index + 1) as usize, closing);
            span.push(closing);
        }

        self.normalize_delimiters(&span);

        let combined_value: String = span.iter().map(|&id| self.get(id).value.as_str()).collect();
        let first = self.get(begin);

        let combined = Token {
            identity: first.identity,
            value: combined_value,
            category: TokenCategory::Known,
            kind: TokenKind::Word,
            keyword: None,
            enclosed: first.enclosed,
            field: Some(field),
        };
        let combined_id = self.store(combined);

        self.overwrite_at(self.index_of(begin) as usize, combined_id);

        let prefix_len = (self.index_of(begin) + 1) as usize;
        let suffix_start = (self.index_of(end) + 1) as usize;

        self.keep_prefix_and_suffix(prefix_len, suffix_start);
    }

    fn normalize_delimiters(&mut self, span: &[TokenId]) {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();

        for &id in span {
            let token = self.get(id);
            if token.is_delimiter() {
                *counts.entry(token.value.clone()).or_default() += 1;
            }
        }

        let single_delimiter_kind = counts.len() == 1;
        let majority = span.len() / 2;

        for &id in span {
            let token = self.get_mut(id);

            if !token.is_delimiter() {
                continue;
            }

            let count = counts.get(&token.value).copied().unwrap_or(0);
            if single_delimiter_kind || count > majority {
                token.value = " ".to_owned();
            }
        }

        for &id in span {
            let token = self.get_mut(id);
            if token.value == "_" {
                token.value = " ".to_owned();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SeasonRelation {
    pub(super) after_season: bool,
    pub(super) season_found: bool,
}
