use crate::habari::{
    keyword::{KeywordCategory, KeywordKind},
    lexical::normalize,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenCategory {
    Unknown,
    Delimiter,
    Separator,
    Known,
    OpeningBracket,
    ClosingBracket,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    Unclassified,
    Character,
    Word,
    Number,
    NumberLike,
    OrdinalNumber,
    Crc32,
    PossibleVideoResolution,
    Year,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MetadataField {
    Season,
    EpisodeNumber,
    Part,
    Title,
    AnimeType,
    EpisodeNumberAlt,
    EpisodeTitle,
    VolumeNumber,
    OtherEpisodeNumber,
    ReleaseGroup,
    FileExtension,
}

impl MetadataField {
    pub(super) fn for_numbering_prefix(category: KeywordCategory) -> Option<Self> {
        match category {
            KeywordCategory::SeasonPrefix => Some(Self::Season),
            KeywordCategory::EpisodePrefix => Some(Self::EpisodeNumber),
            KeywordCategory::PartPrefix => Some(Self::Part),
            KeywordCategory::VolumePrefix => Some(Self::VolumeNumber),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct IdentifiedKeyword {
    pub(super) category: KeywordCategory,
    pub(super) kind: KeywordKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity(pub(super) u32);

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) identity: Identity,
    pub(super) value: String,
    pub(super) category: TokenCategory,
    pub(super) kind: TokenKind,
    pub(super) keyword: Option<IdentifiedKeyword>,
    pub(super) enclosed: bool,
    pub(super) field: Option<MetadataField>,
}

impl Token {
    pub(super) fn new(identity: Identity, value: String) -> Self {
        Self {
            identity,
            value,
            category: TokenCategory::Unknown,
            kind: TokenKind::Unclassified,
            keyword: None,
            enclosed: false,
            field: None,
        }
    }

    pub(super) fn set_field(&mut self, field: MetadataField) {
        self.field = Some(field);
        self.category = TokenCategory::Known;
    }

    pub(super) fn identify_keyword(&mut self, category: KeywordCategory, kind: KeywordKind) {
        self.keyword = Some(IdentifiedKeyword { category, kind });
    }

    pub(super) fn normalized(&self) -> String {
        normalize(&self.value)
    }

    pub(super) fn is_unknown(&self) -> bool {
        self.category == TokenCategory::Unknown
    }

    pub(super) fn is_delimiter(&self) -> bool {
        self.category == TokenCategory::Delimiter
    }

    pub(super) fn is_separator(&self) -> bool {
        self.category == TokenCategory::Separator
    }

    pub(super) fn is_opening_bracket(&self) -> bool {
        self.category == TokenCategory::OpeningBracket
    }

    pub(super) fn is_closing_bracket(&self) -> bool {
        self.category == TokenCategory::ClosingBracket
    }

    pub(super) fn is_dot_delimiter(&self) -> bool {
        self.is_delimiter() && self.value == "."
    }

    pub(super) fn is_dash_separator(&self) -> bool {
        self.is_separator() && matches!(self.value.as_str(), "-" | "–" | "—" | "―")
    }

    pub(super) fn is_keyword(&self) -> bool {
        self.keyword.is_some()
    }

    pub(super) fn is_keyword_category(&self, category: KeywordCategory) -> bool {
        self.keyword
            .is_some_and(|keyword| keyword.category == category)
    }

    pub(super) fn is_standalone_keyword(&self) -> bool {
        self.keyword
            .is_some_and(|keyword| keyword.kind == KeywordKind::Standalone)
    }

    pub(super) fn has_field(&self, field: MetadataField) -> bool {
        self.field == Some(field)
    }

    pub(super) fn is_number_kind(&self) -> bool {
        self.kind == TokenKind::Number
    }

    pub(super) fn is_number_like_kind(&self) -> bool {
        self.kind == TokenKind::NumberLike
    }

    pub(super) fn is_number_or_like_kind(&self) -> bool {
        self.is_number_kind() || self.is_number_like_kind()
    }

    pub(super) fn is_year(&self) -> bool {
        self.kind == TokenKind::Year
    }

    pub(super) fn is_word_kind(&self) -> bool {
        self.kind == TokenKind::Word
    }

    pub(super) fn is_ordinal_number(&self) -> bool {
        self.kind == TokenKind::OrdinalNumber
    }

    pub(super) fn is_crc32(&self) -> bool {
        self.kind == TokenKind::Crc32
    }

    pub(super) fn is_file_info_metadata(&self) -> bool {
        self.keyword.is_some_and(|keyword| {
            !matches!(
                keyword.category,
                KeywordCategory::Year
                    | KeywordCategory::ReleaseVersion
                    | KeywordCategory::ReleaseGroup
                    | KeywordCategory::SeasonPrefix
                    | KeywordCategory::PartPrefix
                    | KeywordCategory::VolumePrefix
                    | KeywordCategory::EpisodePrefix
            )
        })
    }
}
