use crate::habari::{
    keyword::{
        KeywordCategory, KeywordKind, is_ambiguous, sequences_starting_with, standalone_keyword,
    },
    parser::Parser,
    token::{MetadataField, TokenKind},
    token_list::TokenId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Priority {
    Unambiguous,
    All,
}

impl Parser {
    pub(super) fn parse_file_extension(&mut self) {
        let len = self.list.len();

        if len < 2 {
            return;
        }

        let (Some(last), Some(dot)) = (self.list.at(len - 1), self.list.at(len - 2)) else {
            return;
        };

        let is_extension_keyword =
            standalone_keyword(&self.list.get(last).value).is_some_and(|keyword| {
                matches!(
                    keyword.category,
                    KeywordCategory::FileExtension | KeywordCategory::VideoTerm
                )
            });
        if self.list.get(dot).value == "." && is_extension_keyword {
            self.list
                .get_mut(last)
                .set_field(MetadataField::FileExtension);
        }
    }

    pub(super) fn identify_keywords(&mut self, priority: Priority) {
        let view = self.list.view();
        for position in 0..view.len() {
            let id = self.list.read(view, position);
            let token = self.list.get(id);

            if token.is_keyword() || !token.is_unknown() {
                continue;
            }
            self.identify_keyword(id, priority);
        }
    }

    fn identify_keyword(&mut self, id: TokenId, priority: Priority) {
        let token = self.list.get(id);
        let structural_category = match token.kind {
            TokenKind::Crc32 => Some(KeywordCategory::FileChecksum),
            TokenKind::PossibleVideoResolution => Some(KeywordCategory::VideoResolution),
            TokenKind::Year if token.enclosed => Some(KeywordCategory::Year),
            _ => None,
        };

        if let Some(category) = structural_category {
            self.list
                .get_mut(id)
                .identify_keyword(category, KeywordKind::Standalone);
            return;
        }

        if self.merge_keyword_sequence(id) {
            return;
        }

        let value = &self.list.get(id).value;

        if value.len() <= 1 {
            return;
        }

        let Some(keyword) = standalone_keyword(value) else {
            return;
        };
        let restricted = priority == Priority::Unambiguous
            && (keyword.category == KeywordCategory::AnimeType || is_ambiguous(&keyword));

        if restricted {
            return;
        }
        self.list
            .get_mut(id)
            .identify_keyword(keyword.category, keyword.kind);
    }

    fn merge_keyword_sequence(&mut self, id: TokenId) -> bool {
        for sequence in sequences_starting_with(&self.list.get(id).value) {
            let start = self.list.index_of(id);
            let Some(followers) = self.list.following_values(start, sequence.continuation) else {
                continue;
            };

            let continuation: String = followers
                .iter()
                .map(|&follower| self.list.get(follower).value.as_str())
                .collect();
            let token = self.list.get_mut(id);

            token.value.push_str(&continuation);
            token.identify_keyword(sequence.category, KeywordKind::Standalone);
            token.kind = TokenKind::Word;

            for follower in followers {
                let index = self.list.index_of(follower);

                self.list.remove_at(index);
            }
            return true;
        }
        false
    }
}
