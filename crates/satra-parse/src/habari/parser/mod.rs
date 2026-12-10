mod episode;
mod keywords;
mod season;
mod title;

use crate::{
    go_compat::{case::to_lower, text::byte_prefix},
    habari::{
        keyword::KeywordCategory, lexical::is_digits_only, metadata::Metadata,
        token::MetadataField, token_list::TokenList, tokenizer::tokenize,
    },
};

pub(super) struct Parser {
    list: TokenList,
    metadata: Metadata,
}

impl Parser {
    pub(super) fn parse(filename: &str) -> Metadata {
        let mut parser = Self::new(filename);

        parser.parse_file_extension();
        parser.identify_keywords(keywords::Priority::Unambiguous);
        parser.parse_season();
        parser.parse_episode();
        parser.parse_episode_title();
        parser.parse_title();
        parser.parse_release_group();
        parser.identify_keywords(keywords::Priority::All);
        parser.write_formatted_title();
        parser.collect_metadata(filename);
        parser.split_number_suffixes();

        parser.metadata
    }

    fn new(filename: &str) -> Self {
        let mut list = TokenList::new();

        tokenize(&mut list, filename.trim());

        let mut parser = Self {
            list,
            metadata: Metadata::default(),
        };

        parser.merge_decimals();
        parser
    }

    fn merge_decimals(&mut self) {
        let view = self.list.view();
        for position in 0..view.len() {
            let id = self.list.read(view, position);
            if self.list.get(id).is_number_kind() {
                self.list.merge_decimal(id);
            }
        }
    }

    fn collect_metadata(&mut self, filename: &str) {
        self.metadata.file_name = filename.to_owned();

        for id in self.list.ids() {
            let token = self.list.get(id);
            let value = token.value.clone();

            if let Some(keyword) = token.keyword {
                collect_keyword(&mut self.metadata, keyword.category, value.clone(), || {
                    token.normalized().replacen('V', "", 1)
                });
            }
            if let Some(field) = token.field {
                collect_field(&mut self.metadata, field, value);
            }
        }

        if self.metadata.episode_number.is_empty() && !self.metadata.other_episode_number.is_empty()
        {
            self.metadata.episode_number = std::mem::take(&mut self.metadata.other_episode_number);
        }
    }

    fn split_number_suffixes(&mut self) {
        let metadata = &mut self.metadata;
        for numbers in [
            &mut metadata.episode_number,
            &mut metadata.season_number,
            &mut metadata.part_number,
            &mut metadata.volume_number,
        ] {
            if numbers.is_empty() {
                continue;
            }

            let (cleaned, version) = split_numbers(numbers);

            *numbers = cleaned;
            if !version.is_empty() {
                metadata.release_version.push(version);
            }
        }
    }
}

fn collect_keyword(
    metadata: &mut Metadata,
    category: KeywordCategory,
    value: String,
    release_version: impl FnOnce() -> String,
) {
    match category {
        KeywordCategory::Year => metadata.year = value,
        KeywordCategory::ReleaseVersion => metadata.release_version.push(release_version()),
        KeywordCategory::FileChecksum => metadata.file_checksum = value,
        KeywordCategory::VideoResolution => metadata.video_resolution = value,
        KeywordCategory::ReleaseGroup => metadata.release_group = value,
        KeywordCategory::AudioTerm => metadata.audio_term.push(value),
        KeywordCategory::AnimeType => metadata.anime_type.push(value),
        KeywordCategory::VideoTerm => metadata.video_term.push(value),
        KeywordCategory::DeviceCompat => metadata.device_compatibility.push(value),
        KeywordCategory::Language => metadata.language.push(value),
        KeywordCategory::Subtitles => metadata.subtitles.push(value),
        KeywordCategory::Source => metadata.source.push(value),
        KeywordCategory::ReleaseInformation => metadata.release_information.push(value),
        KeywordCategory::SeasonPrefix
        | KeywordCategory::EpisodePrefix
        | KeywordCategory::PartPrefix
        | KeywordCategory::VolumePrefix
        | KeywordCategory::FileExtension => {}
    }
}

fn collect_field(metadata: &mut Metadata, field: MetadataField, value: String) {
    match field {
        MetadataField::FileExtension => metadata.file_extension = value,
        MetadataField::Title => metadata.title = value,
        MetadataField::EpisodeTitle => metadata.episode_title = value,
        MetadataField::EpisodeNumber => metadata.episode_number.push(value),
        MetadataField::OtherEpisodeNumber => metadata.other_episode_number.push(value),
        MetadataField::EpisodeNumberAlt => metadata.episode_number_alt.push(value),
        MetadataField::Season => metadata.season_number.push(value),
        MetadataField::Part => metadata.part_number.push(value),
        MetadataField::VolumeNumber => metadata.volume_number.push(value),
        MetadataField::AnimeType => metadata.anime_type.push(value),
        MetadataField::ReleaseGroup => metadata.release_group = value,
    }
}

fn split_numbers(numbers: &[String]) -> (Vec<String>, String) {
    let mut version = String::new();

    let cleaned = numbers
        .iter()
        .map(|number| {
            let (cleaned, suffix) = split_number(number);

            version = suffix;
            cleaned
        })
        .collect();
    (cleaned, version)
}

fn split_number(number: &str) -> (String, String) {
    if is_digits_only(number) {
        return (number.to_owned(), String::new());
    }

    let lower = to_lower(number);

    if let Some(index) = lower.find('v') {
        let base = byte_prefix(number, index);
        let version = lower
            .strip_prefix(&format!("{base}v"))
            .unwrap_or_default()
            .to_owned();

        return (base, version);
    }
    if let Some(index) = number.find('\'') {
        return (byte_prefix(number, index), "2".to_owned());
    }
    for letter in ['a', 'b', 'c'] {
        if let Some(index) = lower.find(letter) {
            return (byte_prefix(number, index), letter.to_string());
        }
    }
    (number.to_owned(), String::new())
}
