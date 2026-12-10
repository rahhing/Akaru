use crate::{
    go_compat::{strconv::atoi, text::byte_suffix},
    habari::{
        keyword::{Keyword, KeywordCategory, KeywordKind, keywords_where},
        lexical::{
            CombinedNumbering, is_number, is_number_or_like, is_number_zero_padded,
            number_from_ordinal, split_season_and_episode, split_season_and_part,
        },
        parser::Parser,
        queries::Skipping,
        token::{MetadataField, TokenCategory, TokenKind},
        token_list::TokenId,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RangeKind {
    SameNumbering,
    Episode,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct NumberRange {
    pub(super) end: TokenId,
    pub(super) kind: RangeKind,
}

enum TokenOutcome {
    Next,
    Restart,
}

enum KeywordOutcome {
    Continue,
    Stop,
}

const EPISODE_ANIME_TYPE_SEPARATORS: [&str; 4] = ["SP", "OVA", "ONA", "OAD"];
const MAX_COMBINED_SEASON_DIGITS: usize = 2;
const MIN_COMBINED_LEN: usize = 3;
const PADDING_THRESHOLD: i64 = 10;

impl Parser {
    pub(super) fn parse_season(&mut self) {
        'restart: loop {
            let view = self.list.view();

            for position in 0..view.len() {
                let id = self.list.read(view, position);

                if !self.list.get(id).is_unknown() {
                    continue;
                }
                if let TokenOutcome::Restart = self.parse_season_token(id) {
                    continue 'restart;
                }
            }
            return;
        }
    }

    fn parse_season_token(&mut self, id: TokenId) -> TokenOutcome {
        let normalized = self.list.get(id).normalized();
        let value = self.list.get(id).value.clone();

        if normalized.starts_with('S') && value.len() > MIN_COMBINED_LEN {
            if let Some(numbering) = split_season_and_episode(&value) {
                return self.split_season_episode_token(id, numbering);
            }
            if let Some(numbering) = split_season_and_part(&value) {
                self.split_season_part_token(id, numbering);
                return TokenOutcome::Restart;
            }
        }

        let starts_like_numbering = normalized.starts_with('S')
            || normalized.starts_with('P')
            || normalized.starts_with('V');

        if starts_like_numbering {
            let keywords = keywords_where(|keyword| {
                keyword.category.is_numbering_prefix() && normalized.starts_with(keyword.value)
            });

            if keywords.is_empty() {
                return TokenOutcome::Next;
            }
            self.parse_numbering_keywords(id, &keywords);
        }

        let normalized = self.list.get(id).normalized();
        let value = self.list.get(id).value.clone();

        if normalized.contains('X')
            && value.len() > MIN_COMBINED_LEN
            && let Some(numbering) = split_season_and_episode(&value)
        {
            if numbering.season.len() > MAX_COMBINED_SEASON_DIGITS {
                return TokenOutcome::Next;
            }
            self.split_cross_numbering_token(id, numbering);
            return TokenOutcome::Restart;
        }

        TokenOutcome::Next
    }

    fn split_season_episode_token(
        &mut self,
        id: TokenId,
        numbering: CombinedNumbering,
    ) -> TokenOutcome {
        let prefix = self.list.create("S");
        let prefix_token = self.list.get_mut(prefix);

        prefix_token.identify_keyword(
            KeywordCategory::SeasonPrefix,
            KeywordKind::CombinedWithNumber,
        );
        prefix_token.kind = TokenKind::Character;

        let season = self.new_numbering_token(numbering.season, MetadataField::Season);

        self.list.get_mut(season).kind = TokenKind::Number;

        let separator = self.list.create(numbering.separator);
        let separator_token = self.list.get_mut(separator);

        separator_token.identify_keyword(
            KeywordCategory::EpisodePrefix,
            KeywordKind::CombinedWithNumber,
        );
        separator_token.kind = if separator_token.value.len() == 1 {
            TokenKind::Character
        } else {
            TokenKind::Word
        };
        if EPISODE_ANIME_TYPE_SEPARATORS.contains(&separator_token.normalized().as_str()) {
            separator_token.set_field(MetadataField::AnimeType);
        }

        let episode = self.new_numbering_token(numbering.number, MetadataField::EpisodeNumber);

        self.mark_number_kind(episode);

        let index = self.list.index_of(id);

        self.list
            .replace_with_many(index, &[prefix, season, separator, episode]);

        let episode_is_padded = is_number_zero_padded(&self.list.get(episode).value);
        let range = self.number_range_after_token(season, episode_is_padded);

        if let Some(range) = range
            && range.kind == RangeKind::SameNumbering
        {
            self.list
                .get_mut(range.end)
                .set_field(MetadataField::EpisodeNumber);
            self.list.merge_decimal(range.end);
            return TokenOutcome::Next;
        }

        TokenOutcome::Restart
    }

    fn split_season_part_token(&mut self, id: TokenId, numbering: CombinedNumbering) {
        let prefix = self.list.create("S");
        let prefix_token = self.list.get_mut(prefix);

        prefix_token.identify_keyword(
            KeywordCategory::SeasonPrefix,
            KeywordKind::CombinedWithNumber,
        );
        prefix_token.kind = TokenKind::Character;

        let season = self.new_numbering_token(numbering.season, MetadataField::Season);

        self.list.get_mut(season).kind = TokenKind::Number;

        let separator = self.list.create(numbering.separator);
        let separator_token = self.list.get_mut(separator);

        separator_token
            .identify_keyword(KeywordCategory::PartPrefix, KeywordKind::CombinedWithNumber);
        separator_token.kind = TokenKind::Character;

        let part = self.new_numbering_token(numbering.number, MetadataField::Part);

        self.mark_number_kind(part);

        let index = self.list.index_of(id);

        self.list
            .replace_with_many(index, &[prefix, season, separator, part]);
    }

    fn split_cross_numbering_token(&mut self, id: TokenId, numbering: CombinedNumbering) {
        let season = self.new_numbering_token(numbering.season, MetadataField::Season);

        self.list.get_mut(season).kind = TokenKind::Number;

        let separator = self.list.create(numbering.separator);
        let separator_token = self.list.get_mut(separator);

        separator_token.identify_keyword(
            KeywordCategory::EpisodePrefix,
            KeywordKind::CombinedWithNumber,
        );
        separator_token.kind = TokenKind::Character;

        let episode = self.new_numbering_token(numbering.number, MetadataField::EpisodeNumber);
        let episode_token = self.list.get_mut(episode);

        episode_token.kind = if is_number(&episode_token.value) {
            TokenKind::Number
        } else {
            TokenKind::NumberLike
        };

        let index = self.list.index_of(id);

        self.list
            .replace_with_many(index, &[season, separator, episode]);
    }

    fn new_numbering_token(&mut self, value: String, field: MetadataField) -> TokenId {
        let id = self.list.create(value);

        self.list.get_mut(id).set_field(field);
        id
    }

    fn mark_number_kind(&mut self, id: TokenId) {
        let token = self.list.get_mut(id);

        token.kind = TokenKind::NumberLike;
        if is_number(&token.value) {
            token.kind = TokenKind::Number;
            self.list.merge_decimal(id);
        }
    }

    fn parse_numbering_keywords(&mut self, id: TokenId, keywords: &[Keyword]) {
        for keyword in keywords {
            if keyword.kind == KeywordKind::CombinedWithNumber {
                match self.parse_combined_numbering(id, keyword) {
                    KeywordOutcome::Stop => return,
                    KeywordOutcome::Continue => {}
                }
            }
            if keyword.kind == KeywordKind::SeparatedWithNumber
                && self.parse_separated_numbering(id, keyword)
            {
                return;
            }
            if keyword.kind == KeywordKind::OrdinalSuffix
                && self.parse_ordinal_numbering(id, keyword)
            {
                return;
            }
        }
    }

    fn parse_combined_numbering(&mut self, id: TokenId, keyword: &Keyword) -> KeywordOutcome {
        let Some(field) = MetadataField::for_numbering_prefix(keyword.category) else {
            return KeywordOutcome::Continue;
        };

        if self.list.is_after_file_metadata(id) {
            return KeywordOutcome::Stop;
        }

        let normalized = self.list.get(id).normalized();
        let remaining = normalized
            .strip_prefix(keyword.value)
            .unwrap_or(&normalized);

        if remaining.is_empty() || !is_number_or_like(remaining) {
            return KeywordOutcome::Continue;
        }

        let remaining_is_number = is_number(remaining);
        let first_is_padded = is_number_zero_padded(remaining);

        let prefix = self.list.create(keyword.value);
        let prefix_token = self.list.get_mut(prefix);

        prefix_token.identify_keyword(keyword.category, keyword.kind);
        prefix_token.kind = TokenKind::Word;

        let number_value = byte_suffix(&self.list.get(id).value, keyword.value.len());
        let number = self.new_numbering_token(number_value, field);

        self.list.get_mut(number).kind = TokenKind::NumberLike;
        if remaining_is_number {
            self.list.get_mut(number).kind = TokenKind::Number;
            self.list.merge_decimal(number);
        }

        let index = self.list.index_of(id);

        self.list.replace_with_many(index, &[prefix, number]);
        if remaining_is_number {
            self.list.merge_decimal(number);
        }

        let Some(range) = self.number_range_after_token(number, first_is_padded) else {
            return KeywordOutcome::Continue;
        };
        let range_field = match range.kind {
            RangeKind::SameNumbering => field,
            RangeKind::Episode => MetadataField::EpisodeNumber,
        };

        self.list.get_mut(range.end).set_field(range_field);
        self.list.merge_decimal(range.end);
        KeywordOutcome::Stop
    }

    fn parse_separated_numbering(&mut self, id: TokenId, keyword: &Keyword) -> bool {
        let Some(field) = MetadataField::for_numbering_prefix(keyword.category) else {
            return false;
        };
        let Some(next) = self.list.next_non_delimiter(id) else {
            return false;
        };
        let next_token = self.list.get(next);

        if !(next_token.is_number_or_like_kind() && next_token.is_unknown()) {
            return false;
        }

        self.list
            .get_mut(id)
            .identify_keyword(keyword.category, keyword.kind);
        self.list.get_mut(next).set_field(field);

        let first_is_padded = is_number_zero_padded(&self.list.get(next).value);

        if let Some(range) = self.number_range_after_token(next, first_is_padded) {
            let range_field = match range.kind {
                RangeKind::SameNumbering => field,
                RangeKind::Episode => MetadataField::EpisodeNumber,
            };

            self.list.get_mut(range.end).set_field(range_field);
        }
        true
    }

    fn parse_ordinal_numbering(&mut self, id: TokenId, keyword: &Keyword) -> bool {
        let Some(previous) = self.list.previous_non_delimiter(id) else {
            return false;
        };
        let previous_token = self.list.get(previous);

        if !(previous_token.is_ordinal_number() && previous_token.is_unknown()) {
            return false;
        }

        self.list
            .get_mut(id)
            .identify_keyword(keyword.category, keyword.kind);

        let Some(number) = number_from_ordinal(&self.list.get(previous).value) else {
            return false;
        };
        let previous_token = self.list.get_mut(previous);

        previous_token.value = number.to_string();
        previous_token.set_field(MetadataField::Season);
        previous_token.kind = TokenKind::Number;

        if let Some(range) = self.number_range_after_token(id, false)
            && range.kind == RangeKind::Episode
        {
            self.list
                .get_mut(range.end)
                .set_field(MetadataField::EpisodeNumber);
        }
        true
    }

    pub(super) fn number_range_after_token(
        &mut self,
        id: TokenId,
        previous_is_padded: bool,
    ) -> Option<NumberRange> {
        let range = self.list.sequence_after(
            self.list.index_of(id),
            &[TokenCategory::Separator, TokenCategory::Unknown],
            Skipping::Delimiters,
        )?;
        let end = range.second();
        let end_value = self.list.get(end).value.clone();
        let end_is_padded = is_number_zero_padded(&end_value);

        if self.list.get(end).is_number_or_like_kind()
            && self.list.get(range.first()).is_dash_separator()
        {
            if range.skipped > 0 {
                let looks_like_episode = match atoi(&end_value) {
                    Ok(value) => {
                        (value < PADDING_THRESHOLD && end_is_padded) || value >= PADDING_THRESHOLD
                    }
                    Err(_) => true,
                };
                if looks_like_episode {
                    self.list
                        .get_mut(end)
                        .set_field(MetadataField::EpisodeNumber);
                    return Some(NumberRange {
                        end,
                        kind: RangeKind::Episode,
                    });
                }
            } else if !previous_is_padded && end_is_padded {
                self.list.get_mut(end).set_field(MetadataField::Season);
                return Some(NumberRange {
                    end,
                    kind: RangeKind::Episode,
                });
            }
        }

        if !self.list.get(end).is_number_kind() {
            return None;
        }

        let value = atoi(&end_value).ok()?;

        if value < PADDING_THRESHOLD && previous_is_padded && !end_is_padded {
            return None;
        }

        self.list.get_mut(end).set_field(MetadataField::Season);
        Some(NumberRange {
            end,
            kind: RangeKind::SameNumbering,
        })
    }
}
