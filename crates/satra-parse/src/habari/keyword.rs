use self::{KeywordCategory as Category, KeywordKind as Kind};
use crate::habari::lexical::normalize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeywordCategory {
    SeasonPrefix,
    AnimeType,
    Year,
    AudioTerm,
    DeviceCompat,
    EpisodePrefix,
    PartPrefix,
    VolumePrefix,
    FileChecksum,
    FileExtension,
    Language,
    ReleaseGroup,
    ReleaseInformation,
    ReleaseVersion,
    Source,
    Subtitles,
    VideoResolution,
    VideoTerm,
}

impl KeywordCategory {
    pub(super) fn is_numbering_prefix(self) -> bool {
        matches!(
            self,
            Self::SeasonPrefix | Self::VolumePrefix | Self::PartPrefix
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeywordKind {
    CombinedWithNumber,
    SeparatedWithNumber,
    OrdinalSuffix,
    Standalone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Keyword {
    pub(super) value: &'static str,
    pub(super) category: KeywordCategory,
    pub(super) kind: KeywordKind,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct KeywordSequence {
    pub(super) category: KeywordCategory,
    pub(super) continuation: &'static [&'static str],
}

const AMBIGUOUS_KEYWORDS: [&str; 10] = [
    "SP", "ANDROID", "ITA", "ESP", "FR", "JP", "EN", "RU", "CH", "FINAL",
];

const SEASON_WORDS: &[&str] = &["SEASON", "SAISON", "SEASONS", "SAISONS"];
const EPISODE_WORDS: &[&str] = &[
    "EP", "EPS", "EPISODE", "EPISODES", "CAPITULO", "EPISODIO", "FOLDE",
];
const VOLUME_WORDS: &[&str] = &["VOL", "VOLUME", "VOLUMES"];
const PART_WORDS: &[&str] = &["PART", "PARTS", "COUR"];
const NUMBERED_ANIME_TYPES: &[&str] = &[
    "SP",
    "MOVIE",
    "OAD",
    "OAV",
    "ONA",
    "OVA",
    "SPECIAL",
    "SPECIALS",
    "ED",
    "ENDING",
    "NCED",
    "NCOP",
    "OPED",
    "OP",
    "OPENING",
    "番外編",
    "總集編",
    "映像特典",
    "特典",
    "特典アニメ",
];

const KEYWORD_GROUPS: &[(Category, Kind, &[&str])] = &[
    (Category::SeasonPrefix, Kind::OrdinalSuffix, SEASON_WORDS),
    (Category::SeasonPrefix, Kind::CombinedWithNumber, &["S"]),
    (
        Category::SeasonPrefix,
        Kind::SeparatedWithNumber,
        SEASON_WORDS,
    ),
    (
        Category::EpisodePrefix,
        Kind::CombinedWithNumber,
        &[
            "E", "#", "{2C", "EP", "EPS", "EPISODE", "EPISODES", "CAPITULO", "EPISODIO", "FOLDE",
        ],
    ),
    (
        Category::EpisodePrefix,
        Kind::SeparatedWithNumber,
        EPISODE_WORDS,
    ),
    (
        Category::VolumePrefix,
        Kind::CombinedWithNumber,
        VOLUME_WORDS,
    ),
    (
        Category::VolumePrefix,
        Kind::SeparatedWithNumber,
        VOLUME_WORDS,
    ),
    (Category::PartPrefix, Kind::CombinedWithNumber, PART_WORDS),
    (Category::PartPrefix, Kind::SeparatedWithNumber, PART_WORDS),
    (Category::PartPrefix, Kind::OrdinalSuffix, &["COUR"]),
    (Category::AnimeType, Kind::CombinedWithNumber, &["SP"]),
    (
        Category::AnimeType,
        Kind::CombinedWithNumber,
        NUMBERED_ANIME_TYPES,
    ),
    (
        Category::AnimeType,
        Kind::SeparatedWithNumber,
        NUMBERED_ANIME_TYPES,
    ),
    (
        Category::AnimeType,
        Kind::Standalone,
        &[
            "MOVIE",
            "GEKIJOUBAN",
            "ONA",
            "OVA",
            "OAV",
            "OAD",
            "SPECIALS",
            "TV",
            "ED",
            "ENDING",
            "NCED",
            "NCOP",
            "OPED",
            "OP",
            "OPENING",
            "PREVIEW",
            "PV",
            "EVENT",
            "TOKUTEN",
            "LOGO",
            "CM",
            "SPOT",
            "MENU",
        ],
    ),
    (
        Category::AudioTerm,
        Kind::Standalone,
        &[
            "2CH",
            "DTS",
            "DTS-ES",
            "DTS5.1",
            "TRUEHD5.1",
            "5.1",
            "2.0",
            "7.1",
            "AAC",
            "AACX2",
            "AACX3",
            "AACX4",
            "AC3",
            "EAC3",
            "E-AC-3",
            "FLAC",
            "FLACX2",
            "FLACX3",
            "FLACX4",
            "LOSSLESS",
            "MP3",
            "OGG",
            "VORBIS",
            "OPUS",
            "DD2",
            "DD2.0",
            "DDP",
            "DD",
            "HDMA",
            "DTSHD",
            "DUALAUDIO",
            "DUAL-AUDIO",
            "MULTIAUDIO",
            "PCM",
        ],
    ),
    (
        Category::VideoTerm,
        Kind::Standalone,
        &[
            "24FPS", "30FPS", "60FPS", "120FPS", "8BIT", "10BIT", "10BITS", "HI10", "HI10P",
            "HI444", "HI444P", "HI444PP", "H264", "H265", "X264", "X265", "AVC", "HEVC", "HEVC2",
            "DIVX", "DIVX5", "DIVX6", "XVID", "AV1", "VP9", "HDR", "DV", "AVI", "RMVB", "WMV",
            "WMV3", "WMV9", "HQ", "LQ", "HD", "SD", "4K",
        ],
    ),
    (
        Category::ReleaseVersion,
        Kind::Standalone,
        &["V0", "V1", "V2", "V3", "V4", "V5"],
    ),
    (
        Category::DeviceCompat,
        Kind::Standalone,
        &[
            "IPAD3", "IPHONE5", "IPOD", "PS3", "XBOX", "XBOX360", "ANDROID",
        ],
    ),
    (
        Category::FileExtension,
        Kind::Standalone,
        &[
            "3GP", "AVI", "DIVX", "FLV", "M2TS", "MKV", "MOV", "MP4", "MPG", "OGM", "RM", "RMVB",
            "TS", "WEBM", "WMV",
        ],
    ),
    (
        Category::Language,
        Kind::Standalone,
        &[
            "ENG", "ENGLISH", "ESPANOL", "FRENCH", "JAP", "JP", "EN", "JPN", "FR", "PT-BR",
            "SPANISH", "VOSTFR", "ESP", "ITA", "SPA", "RU", "CHT", "CHS", "CH", "POR", "GERMAN",
            "GER", "DEUTSCH", "RUSSIAN", "RUS",
        ],
    ),
    (
        Category::ReleaseInformation,
        Kind::Standalone,
        &[
            "REMASTER",
            "REMASTERED",
            "UNCENSORED",
            "UNCUT",
            "TS",
            "VFR",
            "WIDESCREEN",
            "WS",
            "BATCH",
            "COMPLETE",
            "PATCH",
            "REMUX",
            "FINAL",
        ],
    ),
    (
        Category::Subtitles,
        Kind::Standalone,
        &[
            "ASS",
            "BIG5",
            "DUB",
            "DUBBED",
            "HARDSUB",
            "HARDSUBS",
            "RAW",
            "VF",
            "SOFTSUB",
            "SOFTSUBS",
            "SUB",
            "SUBBED",
            "SUBTITLED",
            "MULTISUB",
            "MULTIAUDIO",
            "MULTISUBS",
            "MULTIAUDIOS",
        ],
    ),
    (
        Category::Source,
        Kind::Standalone,
        &[
            "BD",
            "ASF",
            "BDRIP",
            "BLURAY",
            "BLU-RAY",
            "DVD",
            "DVD5",
            "DVD9",
            "DVD-R2J",
            "DVDRIP",
            "DVD-RIP",
            "R2DVD",
            "R2J",
            "R2JDVD",
            "R2JDVDRIP",
            "HDTV",
            "HDTVRIP",
            "TVRIP",
            "TV-RIP",
            "WEBCAST",
            "WEBRIP",
            "NF",
            "NHK",
            "CR",
            "HIDIVE",
            "AMZN",
            "AT-X",
            "MX",
            "DSNP",
        ],
    ),
];

const KEYWORD_SEQUENCES: &[(Category, &str, &[&str])] = &[
    (Category::ReleaseGroup, "CENTRAL", &[" ", "ANIME"]),
    (Category::AudioTerm, "AAC", &[" ", "2", ".", "0"]),
    (Category::AudioTerm, "AAC2", &[".", "0"]),
    (Category::AudioTerm, "AAC2", &[".", "0CH"]),
    (Category::AudioTerm, "2", &[".", "0CH"]),
    (Category::AudioTerm, "5", &[".", "1"]),
    (Category::AudioTerm, "5", &[".", "1", "+", "2", ".", "0"]),
    (Category::AudioTerm, "5", &[".", "1ch"]),
    (Category::AudioTerm, "DTS", &["-", "ES"]),
    (Category::AudioTerm, "DTS", &["-", "HD"]),
    (Category::AudioTerm, "DTS", &["-", "HDMA"]),
    (Category::AudioTerm, "DTS5", &[".", "1"]),
    (Category::AudioTerm, "TRUEHD5", &[".", "1"]),
    (Category::AudioTerm, "DUAL", &["-", "AUDIO"]),
    (Category::AudioTerm, "DUAL", &[".", "AUDIO"]),
    (Category::AudioTerm, "DUAL", &[" ", "AUDIO"]),
    (Category::AudioTerm, "MULTI", &["-", "AUDIO"]),
    (Category::AudioTerm, "MULTI", &[".", "AUDIO"]),
    (Category::AudioTerm, "MULTI", &[" ", "AUDIO"]),
    (Category::AudioTerm, "DD2", &[".", "0"]),
    (Category::AudioTerm, "E", &["-", "AC", "-", "3"]),
    (Category::AudioTerm, "E", &["-", "AC3"]),
    (Category::AudioTerm, "EAC", &["-", "3"]),
    (Category::VideoTerm, "23", &[".", "976FPS"]),
    (Category::VideoTerm, "29", &[".", "97FPS"]),
    (Category::VideoTerm, "8", &[".", "BIT"]),
    (Category::VideoTerm, "8", &["-", "BIT"]),
    (Category::VideoTerm, "10", &[" ", "BIT"]),
    (Category::VideoTerm, "10", &[".", "BIT"]),
    (Category::VideoTerm, "10", &["-", "BIT"]),
    (Category::VideoTerm, "10", &["-", "BITS"]),
    (Category::VideoTerm, "10", &[" ", "BITS"]),
    (Category::VideoTerm, "10", &[".", "BITS"]),
    (Category::VideoTerm, "H", &[".", "264"]),
    (Category::VideoTerm, "H", &[" ", "264"]),
    (Category::VideoTerm, "H", &[".", "265"]),
    (Category::VideoTerm, "H", &[" ", "265"]),
    (Category::VideoTerm, "X", &[".", "264"]),
    (Category::VideoTerm, "DOLBY", &[" ", "VISION"]),
    (Category::Language, "PT", &["-", "BR"]),
    (Category::Language, "PT", &[".", "BR"]),
    (Category::Language, "PT", &[" ", "BR"]),
    (Category::Language, "POR", &[" ", "BR"]),
    (Category::Language, "POR", &["-", "BR"]),
    (Category::Language, "SPA", &["-", "LA"]),
    (Category::Language, "SP", &["-", "LA"]),
    (Category::Subtitles, "MULTIPLE", &["-", "SUBTITLE"]),
    (Category::Subtitles, "MULTIPLE", &["-", "SUBTITLES"]),
    (Category::Subtitles, "MULTIPLE", &[".", "SUBTITLE"]),
    (Category::Subtitles, "MULTIPLE", &[".", "SUBTITLES"]),
    (Category::Subtitles, "MULTIPLE", &[" ", "SUBTITLE"]),
    (Category::Subtitles, "MULTIPLE", &[" ", "SUBTITLES"]),
    (Category::Subtitles, "MULTI", &["_", "SUB"]),
    (Category::Subtitles, "MULTI", &[" ", "SUB"]),
    (Category::Subtitles, "MULTI", &["-", "SUB"]),
    (Category::Subtitles, "MULTI", &[".", "SUB"]),
    (Category::Subtitles, "MULTI", &["-", "SUBS"]),
    (Category::Subtitles, "MULTI", &[" ", "SUBS"]),
    (Category::Subtitles, "MULTI", &[".", "SUBS"]),
    (Category::Subtitles, "MULTI", &["-", "AUDIO"]),
    (Category::Subtitles, "MULTI", &[" ", "AUDIO"]),
    (Category::Subtitles, "MULTI", &[".", "AUDIO"]),
    (Category::Source, "BLU", &["-", "RAY"]),
    (Category::Source, "BLU", &[" ", "RAY"]),
    (Category::Source, "DVD", &["-", "R2J"]),
    (Category::Source, "DVD", &["-", "RIP"]),
    (Category::Source, "DVD", &[" ", "RIP"]),
    (Category::Source, "TV", &["-", "RIP"]),
    (Category::Source, "TV", &[" ", "RIP"]),
    (Category::Source, "WEB", &[" ", "DL"]),
    (Category::Source, "WEB", &["-", "DL"]),
    (Category::Source, "WEB", &[" ", "RIP"]),
    (Category::Source, "WEB", &["-", "RIP"]),
];

pub(super) fn all_keywords() -> impl Iterator<Item = Keyword> {
    KEYWORD_GROUPS.iter().flat_map(|&(category, kind, values)| {
        values.iter().map(move |&value| Keyword {
            value,
            category,
            kind,
        })
    })
}

pub(super) fn sequences_starting_with(text: &str) -> Vec<KeywordSequence> {
    let normalized = normalize(text);

    KEYWORD_SEQUENCES
        .iter()
        .filter(|(_, prefix, _)| normalized == *prefix)
        .map(|&(category, _, continuation)| KeywordSequence {
            category,
            continuation,
        })
        .collect()
}

pub(super) fn standalone_keyword(text: &str) -> Option<Keyword> {
    let normalized = normalize(text);

    all_keywords().find(|keyword| keyword.kind == Kind::Standalone && keyword.value == normalized)
}

pub(super) fn keywords_where(predicate: impl Fn(&Keyword) -> bool) -> Vec<Keyword> {
    all_keywords()
        .filter(|keyword| predicate(keyword))
        .collect()
}

pub(super) fn is_ambiguous(keyword: &Keyword) -> bool {
    AMBIGUOUS_KEYWORDS.contains(&keyword.value)
}
