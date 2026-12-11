use crate::{
    go_compat::text::rune_count,
    habari::{
        keyword::{KeywordCategory, standalone_keyword},
        parser::Parser,
        queries::Skipping,
        token::{MetadataField, Token, TokenCategory},
        token_list::TokenId,
        tokenizer::is_matching_closing_bracket,
    },
};

const MIN_OPENING_BRACKETS_FOR_SECOND_GROUP: usize = 3;
const MOVIE: &str = "MOVIE";

fn is_title_candidate(token: &Token) -> bool {
    token.is_unknown() && !token.is_keyword() && !token.is_separator()
}

fn is_square_opening_or_keyword(token: &Token) -> bool {
    (token.is_opening_bracket() && token.value == "[") || token.is_keyword()
}

impl Parser {
    pub(super) fn parse_episode_title(&mut self) {
        let episode_should_be_enclosed = self.list.all_unknown_tokens_are_enclosed();
        let Some(episodes) = self
            .list
            .with_field(MetadataField::EpisodeNumber)
            .or_else(|| self.list.with_field(MetadataField::OtherEpisodeNumber))
        else {
            return;
        };
        let last_episode = episodes[episodes.len() - 1];

        let Some(collected) = self.list.walk_and_collect(
            self.list.index_of(last_episode) + 1,
            |token| {
                if !episode_should_be_enclosed && token.enclosed {
                    return false;
                }
                is_title_candidate(token)
            },
            is_square_opening_or_keyword,
        ) else {
            return;
        };

        self.record_anime_types(&collected);
        self.list.combine(
            collected[0],
            collected[collected.len() - 1],
            MetadataField::EpisodeTitle,
        );
    }

    fn record_anime_types(&mut self, ids: &[TokenId]) {
        for &id in ids {
            let value = &self.list.get(id).value;
            if standalone_keyword(value)
                .is_some_and(|keyword| keyword.category == KeywordCategory::AnimeType)
            {
                self.metadata.anime_type.push(value.clone());
            }
        }
    }

    pub(super) fn parse_title(&mut self) {
        if self.parse_title_when_all_enclosed() {
            return;
        }
        if self.parse_title_before_episode() {
            return;
        }
        self.parse_title_from_first_unenclosed();
    }

    fn parse_title_when_all_enclosed(&mut self) -> bool {
        if !self.list.all_unknown_tokens_are_enclosed() {
            return false;
        }

        self.parse_enclosed_title_before_episode() || self.parse_second_enclosed_group()
    }

    fn parse_enclosed_title_before_episode(&mut self) -> bool {
        let Some(episodes) = self.list.with_field(MetadataField::EpisodeNumber) else {
            return false;
        };
        let first_episode = episodes[0];

        let Some(nearest_opening) = self
            .list
            .first_before(self.list.index_of(first_episode), Token::is_opening_bracket)
        else {
            return false;
        };
        let episode_is_enclosed = self.list.get(first_episode).enclosed;

        let title_opening = if episode_is_enclosed {
            let Some(previous_opening) = self.list.first_before(
                self.list.index_of(nearest_opening),
                Token::is_opening_bracket,
            ) else {
                return false;
            };
            previous_opening
        } else {
            nearest_opening
        };

        let nearest_opening_identity = self.list.get(nearest_opening).identity;
        let Some(collected) = self.list.walk_and_collect(
            self.list.index_of(title_opening) + 1,
            is_title_candidate,
            |token| {
                if episode_is_enclosed {
                    token.identity == nearest_opening_identity || token.is_keyword()
                } else {
                    token.is_closing_bracket()
                }
            },
        ) else {
            return false;
        };

        self.list.combine(
            collected[0],
            collected[collected.len() - 1],
            MetadataField::Title,
        );
        true
    }

    fn parse_second_enclosed_group(&mut self) -> bool {
        let Some(openings) = self
            .list
            .filter(|token| token.is_opening_bracket() && token.value != "(")
        else {
            return false;
        };

        if openings.len() < MIN_OPENING_BRACKETS_FOR_SECOND_GROUP {
            return false;
        }

        let third_opening_identity = self.list.get(openings[2]).identity;
        let Some(collected) = self.list.walk_and_collect(
            self.list.index_of(openings[1]) + 1,
            is_title_candidate,
            |token| token.identity == third_opening_identity || token.is_keyword(),
        ) else {
            return false;
        };

        self.list.combine(
            collected[0],
            collected[collected.len() - 1],
            MetadataField::Title,
        );
        true
    }

    fn parse_title_before_episode(&mut self) -> bool {
        let Some(episodes) = self.list.with_field(MetadataField::EpisodeNumber) else {
            return false;
        };
        let first_episode = episodes[0];

        let Some(mut collected) = self.list.walk_back_and_collect(
            self.list.index_of(first_episode) - 1,
            is_title_candidate,
            |token| token.is_closing_bracket() && token.value == "]",
        ) else {
            return false;
        };

        self.record_anime_types(&collected);
        collected.reverse();
        self.list.combine(
            collected[0],
            collected[collected.len() - 1],
            MetadataField::Title,
        );
        true
    }

    fn parse_title_from_first_unenclosed(&mut self) {
        let is_unenclosed_candidate =
            |token: &Token| !token.enclosed && token.is_unknown() && !token.is_keyword();
        let Some(unenclosed) = self.list.filter(is_unenclosed_candidate) else {
            return;
        };

        let collected = self
            .list
            .walk_and_collect(
                self.list.index_of(unenclosed[0]),
                is_unenclosed_candidate,
                is_square_opening_or_keyword,
            )
            .unwrap_or(unenclosed);

        if self.list.is_after_file_metadata(collected[0]) {
            return;
        }

        self.record_anime_types(&collected);
        self.list.combine(
            collected[0],
            collected[collected.len() - 1],
            MetadataField::Title,
        );
    }

    pub(super) fn parse_release_group(&mut self) {
        if self.list.with_field(MetadataField::ReleaseGroup).is_some() {
            return;
        }

        if self.parse_release_group_before_title() || self.parse_release_group_in_brackets() {
            return;
        }
        self.parse_release_group_from_trailing_word();
    }

    fn assign_release_group(&mut self, ids: &[TokenId]) {
        match ids {
            [single] => self
                .list
                .get_mut(*single)
                .set_field(MetadataField::ReleaseGroup),
            [first, .., last] => self
                .list
                .combine(*first, *last, MetadataField::ReleaseGroup),
            [] => {}
        }
    }

    fn parse_release_group_before_title(&mut self) -> bool {
        let Some(titles) = self.list.with_field(MetadataField::Title) else {
            return false;
        };
        let title_identity = self.list.get(titles[0]).identity;

        let Some(collected) = self.list.walk_and_collect(
            0,
            |token| is_title_candidate(token) && token.enclosed,
            |token| token.identity == title_identity,
        ) else {
            return false;
        };

        self.assign_release_group(&collected);
        true
    }

    fn parse_release_group_in_brackets(&mut self) -> bool {
        let Some(mut closings) = self
            .list
            .filter(|token| token.is_closing_bracket() && token.value != ")")
        else {
            return false;
        };

        closings.reverse();

        for closing in closings {
            let closing_value = self.list.get(closing).value.clone();
            let Some(opening) = self
                .list
                .first_before(self.list.index_of(closing), |token| {
                    token.is_opening_bracket()
                        && is_matching_closing_bracket(&token.value, &closing_value)
                })
            else {
                continue;
            };

            let closing_identity = self.list.get(closing).identity;
            let Some(enclosed) = self.list.walk_and_collect(
                self.list.index_of(opening) + 1,
                |token| !token.is_separator(),
                |token| token.identity == closing_identity,
            ) else {
                continue;
            };

            let is_single_character =
                enclosed.len() == 1 && rune_count(&self.list.get(enclosed[0]).value) == 1;

            if is_single_character {
                continue;
            }

            let contains_metadata = enclosed.iter().any(|&id| {
                let token = self.list.get(id);
                token.is_keyword() || token.is_crc32()
            });

            if contains_metadata {
                continue;
            }

            self.assign_release_group(&enclosed);
            return true;
        }
        false
    }

    fn parse_release_group_from_trailing_word(&mut self) {
        let Some(unknowns) = self
            .list
            .filter(|token| is_title_candidate(token) && token.is_word_kind())
        else {
            return;
        };

        let all_enclosed = unknowns.iter().all(|&id| self.list.get(id).enclosed);
        let mut candidates: Vec<TokenId> = unknowns
            .iter()
            .copied()
            .filter(|&id| all_enclosed || !self.list.get(id).enclosed)
            .collect();

        if candidates.is_empty() {
            candidates = unknowns;
        }

        let candidate = candidates[candidates.len() - 1];

        if self.list.is_in_first_half(candidate) {
            return;
        }

        let dashed = self.list.sequence_before(
            self.list.index_of(candidate) + 1,
            &[
                TokenCategory::Unknown,
                TokenCategory::Separator,
                TokenCategory::Unknown,
            ],
            Skipping::Nothing,
        );

        if let Some(dashed) = dashed
            && !self.list.get(dashed.tokens[0]).is_keyword()
            && !self.list.get(dashed.tokens[2]).is_keyword()
        {
            self.list.combine(
                dashed.tokens[2],
                dashed.tokens[0],
                MetadataField::ReleaseGroup,
            );
            return;
        }

        self.list
            .get_mut(candidate)
            .set_field(MetadataField::ReleaseGroup);
    }

    pub(super) fn write_formatted_title(&mut self) {
        let Some(titles) = self.list.with_field(MetadataField::Title) else {
            return;
        };
        let title_token = titles[0];
        let mut title = self.list.get(title_token).value.clone();

        if let Some(parenthesized) = self.parenthesized_after(title_token) {
            title.push_str(" (");
            title.push_str(&parenthesized.join(" "));
            title.push(')');
        }

        let Some(anime_types) = self.list.with_keyword_category(KeywordCategory::AnimeType) else {
            self.metadata.formatted_title = title;
            return;
        };
        let anime_types: Vec<TokenId> = anime_types
            .into_iter()
            .filter(|&id| self.is_formatted_anime_type(id))
            .collect();
        let other_episodes = self
            .list
            .with_field(MetadataField::OtherEpisodeNumber)
            .unwrap_or_default();

        let mut includes_movie = false;

        for (position, &id) in anime_types.iter().enumerate() {
            let token = self.list.get(id);

            title.push(' ');
            title.push_str(&token.value);
            if let Some(&other) = other_episodes.get(position) {
                title.push(' ');
                title.push_str(&self.list.get(other).value);
            }
            if token.normalized().contains(MOVIE) {
                includes_movie = true;
            }
        }

        if includes_movie
            && let Some(episode_titles) = self.list.with_field(MetadataField::EpisodeTitle)
        {
            title.push(' ');
            title.push_str(&self.list.get(episode_titles[0]).value);
        }

        self.metadata.formatted_title = title;
    }

    fn parenthesized_after(&self, title_token: TokenId) -> Option<Vec<String>> {
        let opening = self.list.next_non_delimiter(title_token).filter(|&id| {
            let token = self.list.get(id);
            token.is_opening_bracket() && token.value == "("
        })?;
        let closing = self
            .list
            .first_after(self.list.index_of(opening), |token| token.value == ")")
            .filter(|&id| {
                let token = self.list.get(id);
                token.is_closing_bracket() && token.value == ")"
            })?;

        let inside = self
            .list
            .slice_between(self.list.index_of(opening) + 1, self.list.index_of(closing))?;

        let values: Option<Vec<String>> = inside
            .iter()
            .map(|&id| {
                let token = self.list.get(id);
                (token.is_year() || token.is_unknown()).then(|| token.value.clone())
            })
            .collect();
        values.filter(|values| !values.is_empty())
    }

    fn is_formatted_anime_type(&self, id: TokenId) -> bool {
        let follows_plus = self
            .list
            .previous_non_delimiter(id)
            .is_some_and(|previous| {
                let previous = self.list.get(previous);
                previous.is_separator() && previous.value == "+"
            });

        if follows_plus {
            return false;
        }

        let token = self.list.get(id);
        token.is_standalone_keyword() || token.normalized().contains(MOVIE)
    }
}
