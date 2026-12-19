use std::{collections::BTreeMap, sync::LazyLock};

use serde::{Deserialize, Serialize};

use crate::lenient;

macro_rules! canonical_names {
    ($($name:literal),* $(,)?) => {
        &[$($name),*]
    };
}

const FIELD_NAMES: &[&str] = canonical_names!(
    "id",
    "idMal",
    "anilistId",
    "status",
    "format",
    "englishTitle",
    "romajiTitle",
    "episodeCount",
    "absoluteSeasonOffset",
    "synonyms",
    "isAdult",
    "startDate",
    "year",
    "month",
    "day",
    "media",
    "query",
    "batch",
    "episodeNumber",
    "resolution",
    "anidbAID",
    "anidbEID",
    "bestReleases",
    "provider",
    "name",
    "date",
    "size",
    "formattedSize",
    "seeders",
    "leechers",
    "downloadCount",
    "link",
    "downloadUrl",
    "magnetLink",
    "infoHash",
    "isBatch",
    "releaseGroup",
    "isBestRelease",
    "confirmed",
    "canSmartSearch",
    "smartSearchFilters",
    "supportsAdult",
    "type",
    "dub",
    "title",
    "url",
    "subOrDub",
    "number",
    "server",
    "headers",
    "videoSources",
    "label",
    "quality",
    "subtitles",
    "language",
    "isDefault",
    "episodeServers",
    "supportsDub",
    "supportsMultiScanlator",
    "supportsMultiLanguage",
    "image",
    "imageHeaders",
    "searchRating",
    "chapter",
    "index",
    "scanlator",
    "rating",
    "updatedAt",
    "localIsPDF",
    "supportsAnime",
    "supportsManga",
    "page",
    "totalPages",
    "total",
);

pub(crate) static CANONICAL_KEYS: LazyLock<BTreeMap<String, &'static str>> = LazyLock::new(|| {
    FIELD_NAMES
        .iter()
        .map(|name| (name.to_ascii_lowercase(), *name))
        .collect()
});

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FuzzyDate {
    #[serde(default, deserialize_with = "lenient::i64")]
    pub year: i64,
    #[serde(default, deserialize_with = "lenient::opt_i64")]
    pub month: Option<i64>,
    #[serde(default, deserialize_with = "lenient::opt_i64")]
    pub day: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    #[serde(default, deserialize_with = "lenient::i64")]
    pub id: i64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient::opt_i64"
    )]
    pub id_mal: Option<i64>,
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub status: String,
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub format: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient::opt_string"
    )]
    pub english_title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub romaji_title: String,
    #[serde(
        default,
        skip_serializing_if = "is_zero",
        deserialize_with = "lenient::i64"
    )]
    pub episode_count: i64,
    #[serde(
        default,
        skip_serializing_if = "is_zero",
        deserialize_with = "lenient::i64"
    )]
    pub absolute_season_offset: i64,
    #[serde(default, deserialize_with = "lenient::vec")]
    pub synonyms: Vec<String>,
    #[serde(default, deserialize_with = "lenient::bool")]
    pub is_adult: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<FuzzyDate>,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnimeSearchOptions {
    pub media: Media,
    pub query: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimeSmartSearchOptions {
    pub media: Media,
    pub query: String,
    pub batch: bool,
    pub episode_number: i64,
    pub resolution: String,
    #[serde(rename = "anidbAID")]
    pub anidb_aid: i64,
    #[serde(rename = "anidbEID")]
    pub anidb_eid: i64,
    pub best_releases: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnimeTorrent {
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::string")]
    pub date: String,
    #[serde(deserialize_with = "lenient::i64")]
    pub size: i64,
    #[serde(deserialize_with = "lenient::string")]
    pub formatted_size: String,
    #[serde(deserialize_with = "lenient::i64")]
    pub seeders: i64,
    #[serde(deserialize_with = "lenient::i64")]
    pub leechers: i64,
    #[serde(deserialize_with = "lenient::i64")]
    pub download_count: i64,
    #[serde(deserialize_with = "lenient::string")]
    pub link: String,
    #[serde(deserialize_with = "lenient::string")]
    pub download_url: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub magnet_link: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub info_hash: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub resolution: String,
    #[serde(skip_serializing_if = "is_false", deserialize_with = "lenient::bool")]
    pub is_batch: bool,
    #[serde(skip_serializing_if = "is_zero", deserialize_with = "lenient::i64")]
    pub episode_number: i64,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub release_group: String,
    #[serde(deserialize_with = "lenient::bool")]
    pub is_best_release: bool,
    #[serde(deserialize_with = "lenient::bool")]
    pub confirmed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnimeProviderSettings {
    #[serde(deserialize_with = "lenient::bool")]
    pub can_smart_search: bool,
    #[serde(deserialize_with = "lenient::vec")]
    pub smart_search_filters: Vec<String>,
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_adult: bool,
    #[serde(rename = "type", deserialize_with = "lenient::string")]
    pub provider_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct OnlinestreamSearchOptions {
    pub media: Media,
    pub query: String,
    pub dub: bool,
    pub year: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnlinestreamSearchResult {
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    #[serde(deserialize_with = "lenient::string")]
    pub title: String,
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(deserialize_with = "lenient::string")]
    pub sub_or_dub: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EpisodeDetails {
    #[serde(deserialize_with = "lenient::string")]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    #[serde(deserialize_with = "lenient::i64")]
    pub number: i64,
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoSubtitle {
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(deserialize_with = "lenient::string")]
    pub language: String,
    #[serde(deserialize_with = "lenient::bool")]
    pub is_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoSource {
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(rename = "type", deserialize_with = "lenient::string")]
    pub source_type: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub label: String,
    #[serde(deserialize_with = "lenient::string")]
    pub quality: String,
    #[serde(deserialize_with = "lenient::vec")]
    pub subtitles: Vec<VideoSubtitle>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EpisodeServer {
    #[serde(deserialize_with = "lenient::string")]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub server: String,
    #[serde(deserialize_with = "lenient::string_map")]
    pub headers: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient::vec")]
    pub video_sources: Vec<VideoSource>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnlinestreamSettings {
    #[serde(deserialize_with = "lenient::vec")]
    pub episode_servers: Vec<String>,
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_dub: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MangaSearchOptions {
    pub query: String,
    pub year: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MangaSearchResult {
    #[serde(deserialize_with = "lenient::string")]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    #[serde(deserialize_with = "lenient::string")]
    pub title: String,
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "lenient::vec"
    )]
    pub synonyms: Vec<String>,
    #[serde(skip_serializing_if = "is_zero", deserialize_with = "lenient::i64")]
    pub year: i64,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub image: String,
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient::string_map"
    )]
    pub image_headers: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient::f64")]
    pub search_rating: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChapterDetails {
    #[serde(deserialize_with = "lenient::string")]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(deserialize_with = "lenient::string")]
    pub title: String,
    #[serde(deserialize_with = "lenient::string")]
    pub chapter: String,
    #[serde(deserialize_with = "lenient::i64")]
    pub index: i64,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub scanlator: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub language: String,
    #[serde(skip_serializing_if = "is_zero", deserialize_with = "lenient::i64")]
    pub rating: i64,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "lenient::string"
    )]
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChapterPage {
    #[serde(deserialize_with = "lenient::string")]
    pub provider: String,
    #[serde(deserialize_with = "lenient::string")]
    pub url: String,
    #[serde(deserialize_with = "lenient::i64")]
    pub index: i64,
    #[serde(deserialize_with = "lenient::string_map")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MangaSettings {
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_multi_scanlator: bool,
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_multi_language: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogSettings {
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_anime: bool,
    #[serde(deserialize_with = "lenient::bool")]
    pub supports_manga: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogPage {
    #[serde(deserialize_with = "lenient::vec")]
    pub media: Vec<serde_json::Value>,
    #[serde(deserialize_with = "lenient::i64")]
    pub page: i64,
    #[serde(deserialize_with = "lenient::i64")]
    pub total_pages: i64,
    #[serde(deserialize_with = "lenient::i64")]
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProviderSettings {
    AnimeTorrentProvider(AnimeProviderSettings),
    OnlinestreamProvider(OnlinestreamSettings),
    MangaProvider(MangaSettings),
    CatalogSource(CatalogSettings),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct NovelSearchOptions {
    pub query: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct NovelSearchResult {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub synopsis: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub banner: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelDetails {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub synopsis: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub banner: String,
    pub anilist_id: Option<u32>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub groups: Vec<NovelGroup>,
    #[serde(default)]
    pub categories: Vec<NovelCategory>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelGroup {
    pub id: String,
    pub title: String,
    pub order: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelCategory {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub banner: String,
    pub anilist_id: Option<u32>,
    pub order: Option<i64>,
    pub parent: Option<String>,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct NovelChapter {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub number: Option<u32>,
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum NovelChapterContent {
    Html(String),
    #[serde(rename_all = "camelCase")]
    Document {
        html: String,
        #[serde(default)]
        base_url: Option<String>,
    },
}

impl NovelChapterContent {
    pub fn into_document(self) -> (String, Option<String>) {
        match self {
            Self::Html(html) => (html, None),
            Self::Document { html, base_url } => (html, base_url),
        }
    }

    pub fn into_html(self) -> String {
        self.into_document().0
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AnimeTorrent, CANONICAL_KEYS, EpisodeServer};
    use crate::lenient::canonicalize_keys;

    #[test]
    fn go_style_case_insensitive_keys_and_nulls_are_accepted() {
        let raw = json!({
            "Name": "[Group] Show - 01 [1080p].mkv",
            "SEEDERS": "42",
            "size": 1.5e9,
            "magnetlink": null,
            "isBatch": 1,
            "episodeNumber": 1.0
        });

        let torrent: AnimeTorrent =
            serde_json::from_value(canonicalize_keys(raw, &CANONICAL_KEYS)).expect("decodes");

        assert_eq!(torrent.name, "[Group] Show - 01 [1080p].mkv");
        assert_eq!(torrent.seeders, 42);
        assert_eq!(torrent.size, 1_500_000_000);
        assert!(torrent.magnet_link.is_empty());
        assert!(torrent.is_batch);
        assert_eq!(torrent.episode_number, 1);
    }

    #[test]
    fn episode_server_keeps_header_names() {
        let raw = json!({
            "server": "main",
            "headers": {"Referer": "https://example.org/", "X-Count": 3},
            "videoSources": [{"url": "https://cdn.example.org/a.m3u8", "type": "m3u8", "quality": "1080p", "subtitles": null}]
        });

        let server: EpisodeServer =
            serde_json::from_value(canonicalize_keys(raw, &CANONICAL_KEYS)).expect("decodes");

        assert_eq!(
            server.headers.get("Referer").map(String::as_str),
            Some("https://example.org/")
        );
        assert_eq!(server.headers.get("X-Count").map(String::as_str), Some("3"));
        assert_eq!(server.video_sources.len(), 1);
        assert!(server.video_sources[0].subtitles.is_empty());
    }
}
