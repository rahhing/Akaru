mod schema {
    cynic::use_schema!("schema.graphql");
}

pub use selections::{
    AiringEpisode, AiringPage, BrowsePage, Character, CharacterConnection, CharacterCredit,
    CharacterRole, CoverImage, ExternalLink, FavouriteCharacters, FavouritePage, FavouriteStaff,
    FavouriteStudios, ListCardMedia, ListOptions, ListStatus, MediaComplete, MediaConnection,
    MediaDetails, MediaFormat, MediaKind, MediaRelation, MediaSeason, MediaSort, MediaSource,
    MediaStatus, MediaSummary, MediaTag, MediaTitle, MediaTitleInfo, NextAiringEpisode, PageInfo,
    PersonImage, PersonName, Recommendation, RecommendationConnection, RelatedMedia,
    RelationConnection, ReleaseDate, ScoreDistribution, ScoreFormat, Staff, StaffConnection,
    StaffCredit, StaffImage, StaffName, Stats, StatusDistribution, StreamingEpisode, Studio,
    StudioConnection, StudioDetails, StudioEdge, TitleRankType, Trailer, TypeOptions, UserAvatar,
    UserFormatStatistic, UserGenreStatistic, UserReleaseYearStatistic, UserScoreStatistic,
    UserStartYearStatistic, UserStatistics, UserStats, UserStatusStatistic, UserStudioStatistic,
    Viewer, WatchRelations,
};
pub(crate) use selections::{
    AiringQuery, AiringSort, AiringVariables, BaseById, BrowseQuery, BrowseVariables,
    CollectionQuery, CollectionVariables, CompleteAnimeById, CountryCode, DeleteEntry,
    DeleteVariables, DetailsById, EntryByMedia, EntryVariables, Facets, FavouriteVariables,
    FavouritesQuery, FuzzyDateInput, FuzzyDateInt, GetViewer, ListCardsQuery, ListCardsVariables,
    ListEntryFields, PageForId, Probe, SaveEntry, SaveVariables, StudioDetailsQuery, TitleInfoById,
    ToggleFavourite, ToggleVariables, TrendingMangaQuery, ViewerStats, WatchRelationsById,
};

#[derive(cynic::QueryVariableLiterals, cynic::QueryVariables)]
pub(crate) struct IdByMedia {
    pub id: i32,
    pub kind: MediaKind,
}

#[cynic::schema_for_derives(file = "schema.graphql", module = "schema")]
mod selections {
    use serde_json::Value;

    use super::{IdByMediaFields, schema};

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, cynic::Enum)]
    #[cynic(graphql_type = "MediaType")]
    pub enum MediaKind {
        #[default]
        Anime,
        Manga,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaFormat {
        Tv,
        TvShort,
        Movie,
        Special,
        Ova,
        Ona,
        Music,
        Manga,
        Novel,
        OneShot,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaSeason {
        Winter,
        Spring,
        Summer,
        Fall,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaStatus {
        Finished,
        Releasing,
        NotYetReleased,
        Cancelled,
        Hiatus,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaSource {
        Original,
        Manga,
        LightNovel,
        VisualNovel,
        VideoGame,
        Other,
        Novel,
        Doujinshi,
        Anime,
        WebNovel,
        LiveAction,
        Game,
        Comic,
        MultimediaProject,
        PictureBook,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaSort {
        Id,
        IdDesc,
        TitleRomaji,
        TitleRomajiDesc,
        TitleEnglish,
        TitleEnglishDesc,
        TitleNative,
        TitleNativeDesc,
        Type,
        TypeDesc,
        Format,
        FormatDesc,
        StartDate,
        StartDateDesc,
        EndDate,
        EndDateDesc,
        Score,
        ScoreDesc,
        Popularity,
        PopularityDesc,
        Trending,
        TrendingDesc,
        Episodes,
        EpisodesDesc,
        Duration,
        DurationDesc,
        Status,
        StatusDesc,
        Chapters,
        ChaptersDesc,
        Volumes,
        VolumesDesc,
        UpdatedAt,
        UpdatedAtDesc,
        SearchMatch,
        Favourites,
        FavouritesDesc,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum MediaRelation {
        Adaptation,
        Prequel,
        Sequel,
        Parent,
        SideStory,
        Character,
        Summary,
        Alternative,
        SpinOff,
        Other,
        Source,
        Compilation,
        Contains,
        SameUniverse,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    pub enum CharacterRole {
        Main,
        Supporting,
        Background,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, cynic::Enum)]
    pub enum ScoreFormat {
        #[default]
        #[cynic(rename = "POINT_100")]
        Point100,
        #[cynic(rename = "POINT_10_DECIMAL")]
        Point10Decimal,
        #[cynic(rename = "POINT_10")]
        Point10,
        #[cynic(rename = "POINT_5")]
        Point5,
        #[cynic(rename = "POINT_3")]
        Point3,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, cynic::Enum)]
    #[cynic(graphql_type = "MediaListStatus")]
    pub enum ListStatus {
        Current,
        #[default]
        Planning,
        Completed,
        Dropped,
        Paused,
        Repeating,
    }

    #[derive(Clone, Debug, cynic::Scalar)]
    pub(crate) struct Json(pub Value);

    #[derive(Clone, Debug, cynic::Scalar)]
    pub struct FuzzyDateInt(pub i32);

    #[derive(Clone, Debug, cynic::Scalar)]
    pub struct CountryCode(pub String);

    #[derive(Clone, Debug, PartialEq, Eq, cynic::QueryFragment)]
    pub struct MediaTitle {
        pub romaji: Option<String>,
        pub english: Option<String>,
        pub native: Option<String>,
        pub user_preferred: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaCoverImage")]
    pub struct CoverImage {
        pub large: Option<String>,
        pub extra_large: Option<String>,
        pub medium: Option<String>,
        pub color: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "FuzzyDate")]
    pub struct ReleaseDate {
        pub year: Option<i32>,
        pub month: Option<i32>,
        pub day: Option<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "AiringSchedule")]
    pub struct NextAiringEpisode {
        pub episode: i32,
        pub airing_at: i32,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub struct MediaSummary {
        pub(crate) id: i32,
        pub(crate) id_mal: Option<i32>,
        pub title: Option<MediaTitle>,
        #[cynic(rename = "type")]
        pub kind: Option<MediaKind>,
        pub format: Option<MediaFormat>,
        #[arguments(version: 2)]
        pub status: Option<MediaStatus>,
        pub cover_image: Option<CoverImage>,
        pub banner_image: Option<String>,
        pub episodes: Option<i32>,
        pub duration: Option<i32>,
        pub chapters: Option<i32>,
        pub volumes: Option<i32>,
        #[cynic(flatten)]
        pub genres: Vec<String>,
        pub season: Option<MediaSeason>,
        pub season_year: Option<i32>,
        pub start_date: Option<ReleaseDate>,
        pub weighted_score: Option<i32>,
        pub popularity: Option<i32>,
        pub is_adult: Option<bool>,
        pub is_favourite: bool,
        pub next_airing_episode: Option<NextAiringEpisode>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub(crate) struct CollectionMedia {
        #[cynic(rename = "type")]
        pub kind: Option<MediaKind>,
        pub id: i32,
        pub title: Option<MediaTitle>,
        pub cover_image: Option<CoverImage>,
        pub episodes: Option<i32>,
        pub chapters: Option<i32>,
        pub volumes: Option<i32>,
        #[cynic(feature = "relations")]
        pub relations: Option<RelationConnection>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaConnection")]
    pub struct RelationConnection {
        #[cynic(flatten)]
        pub edges: Vec<RelatedMedia>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaEdge")]
    pub struct RelatedMedia {
        #[arguments(version: 2)]
        pub relation_type: Option<MediaRelation>,
        pub node: Option<MediaSummary>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct MediaTag {
        pub id: i32,
        pub name: String,
        pub description: Option<String>,
        pub category: Option<String>,
        pub rank: Option<i32>,
        pub is_general_spoiler: Option<bool>,
        pub is_media_spoiler: Option<bool>,
        pub is_adult: Option<bool>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaTrailer")]
    pub struct Trailer {
        pub id: Option<String>,
        pub site: Option<String>,
        pub thumbnail: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaExternalLink")]
    pub struct ExternalLink {
        pub id: i32,
        pub url: Option<String>,
        pub site: String,
        pub language: Option<String>,
        pub icon: Option<String>,
        pub is_disabled: Option<bool>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaStreamingEpisode")]
    pub struct StreamingEpisode {
        pub title: Option<String>,
        pub thumbnail: Option<String>,
        pub url: Option<String>,
        pub site: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct Studio {
        pub id: i32,
        pub name: String,
        pub is_animation_studio: bool,
        pub is_favourite: bool,
        pub site_url: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StudioEdge {
        pub node: Option<Studio>,
        pub is_main: bool,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StudioConnection {
        #[cynic(flatten)]
        pub edges: Vec<StudioEdge>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub struct MediaComplete {
        #[cynic(spread)]
        pub summary: MediaSummary,
        pub description: Option<String>,
        pub end_date: Option<ReleaseDate>,
        #[cynic(flatten)]
        pub synonyms: Vec<String>,
        #[cynic(flatten)]
        pub tags: Vec<MediaTag>,
        pub trailer: Option<Trailer>,
        pub relations: Option<RelationConnection>,
        pub studios: Option<StudioConnection>,
        #[cynic(flatten)]
        pub external_links: Vec<ExternalLink>,
        #[cynic(flatten)]
        pub streaming_episodes: Vec<StreamingEpisode>,
        pub site_url: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterName")]
    pub struct PersonName {
        pub full: Option<String>,
        pub native: Option<String>,
        #[cynic(flatten)]
        pub alternative: Vec<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StaffName {
        pub full: Option<String>,
        pub native: Option<String>,
        #[cynic(flatten)]
        pub alternative: Vec<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterImage")]
    pub struct PersonImage {
        pub large: Option<String>,
        pub medium: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StaffImage {
        pub large: Option<String>,
        pub medium: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct Character {
        pub id: i32,
        pub name: Option<PersonName>,
        pub image: Option<PersonImage>,
        pub site_url: Option<String>,
        pub is_favourite: bool,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct Staff {
        pub id: i32,
        pub name: Option<StaffName>,
        pub image: Option<StaffImage>,
        pub language_v2: Option<String>,
        pub site_url: Option<String>,
        pub is_favourite: bool,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterEdge")]
    pub struct CharacterCredit {
        pub node: Option<Character>,
        pub role: Option<CharacterRole>,
        #[cynic(flatten)]
        pub voice_actors: Vec<Staff>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct CharacterConnection {
        #[cynic(flatten)]
        pub edges: Vec<CharacterCredit>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "StaffEdge")]
    pub struct StaffCredit {
        pub node: Option<Staff>,
        pub role: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StaffConnection {
        #[cynic(flatten)]
        pub edges: Vec<StaffCredit>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct Recommendation {
        pub id: i32,
        pub rating: Option<i32>,
        pub media_recommendation: Option<MediaSummary>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct RecommendationConnection {
        #[cynic(flatten)]
        pub nodes: Vec<Recommendation>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct ScoreDistribution {
        pub score: Option<i32>,
        pub amount: Option<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct StatusDistribution {
        pub status: Option<ListStatus>,
        pub amount: Option<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaStats")]
    pub struct Stats {
        #[cynic(flatten)]
        pub score_distribution: Vec<ScoreDistribution>,
        #[cynic(flatten)]
        pub status_distribution: Vec<StatusDistribution>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media", variables = "PageForId")]
    pub struct MediaDetails {
        #[cynic(spread)]
        pub complete: MediaComplete,
        #[arguments(page: $page, perPage: $per_page, sort: [ROLE, RELEVANCE])]
        pub characters: Option<CharacterConnection>,
        #[arguments(page: $page, perPage: $per_page, sort: [RELEVANCE])]
        pub staff: Option<StaffConnection>,
        #[arguments(page: $page, perPage: $per_page, sort: [RATING_DESC])]
        pub recommendations: Option<RecommendationConnection>,
        pub stats: Option<Stats>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, cynic::Enum)]
    #[cynic(graphql_type = "MediaRankType")]
    pub enum TitleRankType {
        Rated,
        Popular,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaRank")]
    pub struct TitleRank {
        pub rank: i32,
        #[cynic(rename = "type")]
        pub kind: TitleRankType,
        pub all_time: Option<bool>,
        pub year: Option<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Character")]
    pub struct TitleCharacter {
        pub id: i32,
        pub name: Option<PersonName>,
        pub image: Option<PersonImage>,
        pub age: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterEdge")]
    pub struct TitleCastMember {
        pub node: Option<TitleCharacter>,
        pub role: Option<CharacterRole>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterConnection")]
    pub struct TitleCast {
        #[cynic(flatten)]
        pub edges: Vec<TitleCastMember>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub struct MediaTitleInfo {
        id: i32,
        pub title: Option<MediaTitle>,
        pub format: Option<MediaFormat>,
        cover_image: Option<CoverImage>,
        banner_image: Option<String>,
        episodes: Option<i32>,
        chapters: Option<i32>,
        volumes: Option<i32>,
        #[cynic(flatten)]
        genres: Vec<String>,
        season_year: Option<i32>,
        pub start_date: Option<ReleaseDate>,
        pub season: Option<MediaSeason>,
        weighted_score: Option<i32>,
        pub is_adult: Option<bool>,
        pub country_of_origin: Option<CountryCode>,
        description: Option<String>,
        #[cynic(flatten)]
        synonyms: Vec<String>,
        #[arguments(isMain: true)]
        pub studios: Option<StudioConnection>,
        pub trailer: Option<Trailer>,
        #[cynic(flatten)]
        pub rankings: Vec<TitleRank>,
        #[arguments(page: 1, perPage: 10, sort: [ROLE, RELEVANCE])]
        pub characters: Option<TitleCast>,
    }

    impl MediaTitleInfo {
        pub fn into_parts(self, kind: MediaKind) -> (MediaSummary, Option<String>, Vec<String>) {
            // Inline fragments generated by spread can yield a server-side
            // HTTP 500 for AniList title queries. Keep this selection flat.
            let summary = MediaSummary {
                id: self.id,
                id_mal: None,
                title: self.title,
                kind: Some(kind),
                format: self.format,
                status: None,
                cover_image: self.cover_image,
                banner_image: self.banner_image,
                episodes: self.episodes,
                duration: None,
                chapters: self.chapters,
                volumes: self.volumes,
                genres: self.genres,
                season: self.season,
                season_year: self.season_year,
                start_date: self.start_date,
                weighted_score: self.weighted_score,
                popularity: None,
                is_adult: self.is_adult,
                is_favourite: false,
                next_airing_episode: None,
            };
            (summary, self.description, self.synonyms)
        }
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "IdByMedia")]
    pub(crate) struct TitleInfoById {
        #[cynic(rename = "Media")]
        #[arguments(id: $id, type: $kind)]
        pub media: Option<MediaTitleInfo>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Page")]
    pub(crate) struct TrendingMangaPage {
        #[arguments(type: MANGA, format_in: [MANGA, ONE_SHOT], sort: [TRENDING_DESC], isAdult: false)]
        #[cynic(flatten)]
        pub media: Vec<MediaSummary>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query")]
    pub(crate) struct TrendingMangaQuery {
        #[cynic(rename = "Page")]
        #[arguments(page: 1, perPage: 20)]
        pub page: Option<TrendingMangaPage>,
    }

    #[derive(cynic::QueryVariables)]
    pub struct PageForId {
        pub id: i32,
        pub kind: MediaKind,
        pub page: i32,
        pub per_page: i32,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "IdByMedia")]
    pub(crate) struct BaseById {
        #[cynic(rename = "Media")]
        #[arguments(id: $id, type: $kind)]
        pub media: Option<MediaSummary>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "IdByMedia")]
    pub(crate) struct WatchRelationsById {
        #[cynic(rename = "Media")]
        #[arguments(id: $id, type: $kind)]
        pub media: Option<WatchRelations>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub struct WatchRelations {
        #[cynic(spread)]
        pub summary: MediaSummary,
        pub relations: Option<RelationConnection>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "IdByMedia")]
    pub(crate) struct CompleteAnimeById {
        #[cynic(rename = "Media")]
        #[arguments(id: $id, type: $kind)]
        pub media: Option<MediaComplete>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "PageForId")]
    pub(crate) struct DetailsById {
        #[cynic(rename = "Media")]
        #[arguments(id: $id, type: $kind)]
        pub media: Option<MediaDetails>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct PageInfo {
        pub current_page: Option<i32>,
        pub per_page: Option<i32>,
        pub has_next_page: Option<bool>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaTag")]
    pub struct ListCardTag {
        pub name: String,
        pub is_general_spoiler: Option<bool>,
        pub is_media_spoiler: Option<bool>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Media")]
    pub struct ListCardMedia {
        pub id: i32,
        pub cover_image: Option<CoverImage>,
        pub banner_image: Option<String>,
        pub format: Option<MediaFormat>,
        #[arguments(version: 2)]
        pub status: Option<MediaStatus>,
        #[cynic(flatten)]
        pub genres: Vec<String>,
        #[cynic(flatten)]
        pub tags: Vec<ListCardTag>,
        pub season: Option<MediaSeason>,
        pub season_year: Option<i32>,
        pub start_date: Option<ReleaseDate>,
        pub is_adult: Option<bool>,
    }

    #[derive(cynic::QueryVariables)]
    pub(crate) struct ListCardsVariables {
        pub ids: Option<Vec<Option<i32>>>,
        pub kind: MediaKind,
        pub per_page: i32,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Page", variables = "ListCardsVariables")]
    pub(crate) struct ListCardsPage {
        #[arguments(id_in: $ids, type: $kind)]
        #[cynic(flatten)]
        pub media: Vec<ListCardMedia>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "ListCardsVariables")]
    pub(crate) struct ListCardsQuery {
        #[cynic(rename = "Page")]
        #[arguments(perPage: $per_page)]
        pub page: Option<ListCardsPage>,
    }

    #[derive(cynic::QueryVariables)]
    pub struct BrowseVariables {
        pub page: i32,
        pub per_page: i32,
        pub kind: MediaKind,
        // Omitted filters and explicitly null variables are not equivalent in AniList.
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub search: Option<String>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub season: Option<MediaSeason>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub year: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub start_date_like: Option<String>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub formats: Option<Vec<MediaFormat>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub statuses: Option<Vec<MediaStatus>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub genres: Option<Vec<String>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub excluded_genres: Option<Vec<String>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub tags: Option<Vec<String>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub excluded_tags: Option<Vec<String>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub minimum_tag_rank: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub minimum_score_exclusive: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub is_adult: Option<bool>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub on_list: Option<bool>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub sort: Option<Vec<MediaSort>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub ids: Option<Vec<i32>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub excluded_ids: Option<Vec<i32>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub started_after: Option<FuzzyDateInt>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub started_before: Option<FuzzyDateInt>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub episodes_above: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub episodes_below: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub chapters_above: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub chapters_below: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub minutes_above: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub minutes_below: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub score_below: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub materials: Option<Vec<MediaSource>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub countries: Option<Vec<CountryCode>>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Page", variables = "BrowseVariables")]
    pub struct BrowsePage {
        pub page_info: Option<PageInfo>,
        #[arguments(type: $kind, search: $search, season: $season, seasonYear: $year,
            startDate_like: $start_date_like, format_in: $formats, status_in: $statuses, genre_in: $genres,
            genre_not_in: $excluded_genres, tag_in: $tags, tag_not_in: $excluded_tags,
            minimumTagRank: $minimum_tag_rank, weightedScore_greater: $minimum_score_exclusive, isAdult: $is_adult, onList: $on_list, sort: $sort,
            id_in: $ids, id_not_in: $excluded_ids, startDate_greater: $started_after, startDate_lesser: $started_before,
            episodes_greater: $episodes_above, episodes_lesser: $episodes_below,
            chapters_greater: $chapters_above, chapters_lesser: $chapters_below,
            duration_greater: $minutes_above, duration_lesser: $minutes_below,
            weightedScore_lesser: $score_below, source_in: $materials, countryOfOrigin_in: $countries)]
        #[cynic(flatten)]
        pub media: Vec<MediaSummary>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "BrowseVariables")]
    pub(crate) struct BrowseQuery {
        #[cynic(rename = "Page")]
        #[arguments(page: $page, perPage: $per_page)]
        pub page: Option<BrowsePage>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query")]
    pub(crate) struct Facets {
        #[cynic(rename = "GenreCollection", flatten)]
        pub genres: Vec<String>,
        #[cynic(rename = "MediaTagCollection", flatten)]
        pub tags: Vec<MediaTag>,
    }

    #[derive(Clone, Copy, Debug, cynic::Enum)]
    pub(crate) enum AiringSort {
        Id,
        IdDesc,
        MediaId,
        MediaIdDesc,
        Time,
        TimeDesc,
        Episode,
        EpisodeDesc,
    }

    #[derive(cynic::QueryVariables)]
    pub struct AiringVariables {
        pub page: i32,
        pub per_page: i32,
        pub media_ids: Option<Vec<i32>>,
        pub after: Option<i32>,
        pub before: Option<i32>,
        pub not_yet_aired: Option<bool>,
        pub sort: Option<Vec<AiringSort>>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "AiringSchedule")]
    pub struct AiringEpisode {
        pub id: i32,
        pub airing_at: i32,
        pub episode: i32,
        pub(crate) media_id: i32,
        pub media: Option<MediaSummary>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Page", variables = "AiringVariables")]
    pub struct AiringPage {
        pub page_info: Option<PageInfo>,
        #[arguments(mediaId_in: $media_ids, airingAt_greater: $after, airingAt_lesser: $before,
            notYetAired: $not_yet_aired, sort: $sort)]
        #[cynic(flatten)]
        pub airing_schedules: Vec<AiringEpisode>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "AiringVariables")]
    pub(crate) struct AiringQuery {
        #[cynic(rename = "Page")]
        #[arguments(page: $page, perPage: $per_page)]
        pub page: Option<AiringPage>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserAvatar {
        pub large: Option<String>,
        pub medium: Option<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaListTypeOptions")]
    pub struct TypeOptions {
        #[cynic(flatten)]
        pub section_order: Vec<String>,
        #[cynic(flatten)]
        pub custom_lists: Vec<String>,
        #[cynic(flatten)]
        pub advanced_scoring: Vec<String>,
        pub advanced_scoring_enabled: Option<bool>,
        pub split_completed_section_by_format: Option<bool>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaListOptions")]
    pub struct ListOptions {
        pub score_format: Option<ScoreFormat>,
        pub anime_list: Option<TypeOptions>,
        pub manga_list: Option<TypeOptions>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "User")]
    pub struct Viewer {
        pub(crate) id: i32,
        pub name: String,
        pub avatar: Option<UserAvatar>,
        pub banner_image: Option<String>,
        pub media_list_options: Option<ListOptions>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query")]
    pub(crate) struct GetViewer {
        #[cynic(rename = "Viewer")]
        pub viewer: Option<Viewer>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query")]
    pub(crate) struct Probe {
        #[cynic(rename = "GenreCollection", flatten)]
        pub _genres: Vec<String>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserGenreStatistic {
        pub genre: Option<String>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserFormatStatistic {
        pub format: Option<MediaFormat>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserStatusStatistic {
        pub status: Option<ListStatus>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserScoreStatistic {
        pub score: Option<i32>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserReleaseYearStatistic {
        pub release_year: Option<i32>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserStartYearStatistic {
        pub start_year: Option<i32>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserStudioStatistic {
        pub studio: Option<Studio>,
        pub count: i32,
        pub mean_score: f64,
        pub minutes_watched: i32,
        pub chapters_read: i32,
        #[cynic(flatten)]
        pub media_ids: Vec<i32>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct UserStatistics {
        pub count: i32,
        pub mean_score: f64,
        pub standard_deviation: f64,
        pub minutes_watched: i32,
        pub episodes_watched: i32,
        pub chapters_read: i32,
        pub volumes_read: i32,
        #[cynic(flatten)]
        pub genres: Vec<UserGenreStatistic>,
        #[cynic(flatten)]
        pub formats: Vec<UserFormatStatistic>,
        #[cynic(flatten)]
        pub statuses: Vec<UserStatusStatistic>,
        #[cynic(flatten)]
        pub studios: Vec<UserStudioStatistic>,
        #[cynic(flatten)]
        pub scores: Vec<UserScoreStatistic>,
        #[cynic(flatten)]
        pub start_years: Vec<UserStartYearStatistic>,
        #[cynic(flatten)]
        pub release_years: Vec<UserReleaseYearStatistic>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "UserStatisticTypes")]
    pub struct UserStats {
        pub anime: Option<UserStatistics>,
        pub manga: Option<UserStatistics>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "User")]
    pub(crate) struct UserWithStats {
        pub statistics: Option<UserStats>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query")]
    pub(crate) struct ViewerStats {
        #[cynic(rename = "Viewer")]
        pub viewer: Option<UserWithStats>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    pub struct MediaConnection {
        #[cynic(flatten)]
        pub nodes: Vec<MediaSummary>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Studio", variables = "PageForId")]
    pub struct StudioDetails {
        #[cynic(spread)]
        pub studio: Studio,
        #[arguments(page: $page, perPage: $per_page, sort: [TRENDING_DESC], isMain: true)]
        pub media: Option<MediaConnection>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "PageForId")]
    pub(crate) struct StudioDetailsQuery {
        #[cynic(rename = "Studio")]
        #[arguments(id: $id)]
        pub studio: Option<StudioDetails>,
    }

    #[derive(cynic::QueryVariables)]
    pub struct FavouriteVariables {
        pub page: i32,
        pub per_page: i32,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "CharacterConnection")]
    pub struct FavouriteCharacters {
        #[cynic(flatten)]
        pub nodes: Vec<Character>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "StaffConnection")]
    pub struct FavouriteStaff {
        #[cynic(flatten)]
        pub nodes: Vec<Staff>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "StudioConnection")]
    pub struct FavouriteStudios {
        #[cynic(flatten)]
        pub nodes: Vec<Studio>,
        pub page_info: Option<PageInfo>,
    }

    #[derive(Clone, Debug, cynic::QueryFragment)]
    #[cynic(graphql_type = "Favourites", variables = "FavouriteVariables")]
    pub struct FavouritePage {
        #[arguments(page: $page, perPage: $per_page)]
        pub anime: Option<MediaConnection>,
        #[arguments(page: $page, perPage: $per_page)]
        pub manga: Option<MediaConnection>,
        #[arguments(page: $page, perPage: $per_page)]
        pub characters: Option<FavouriteCharacters>,
        #[arguments(page: $page, perPage: $per_page)]
        pub staff: Option<FavouriteStaff>,
        #[arguments(page: $page, perPage: $per_page)]
        pub studios: Option<FavouriteStudios>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "User", variables = "FavouriteVariables")]
    pub(crate) struct UserWithFavourites {
        pub favourites: Option<FavouritePage>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "FavouriteVariables")]
    pub(crate) struct FavouritesQuery {
        #[cynic(rename = "Viewer")]
        pub viewer: Option<UserWithFavourites>,
    }

    #[derive(Default, cynic::QueryVariables)]
    pub(crate) struct ToggleVariables {
        pub anime_id: Option<i32>,
        pub manga_id: Option<i32>,
        pub character_id: Option<i32>,
        pub staff_id: Option<i32>,
        pub studio_id: Option<i32>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Favourites")]
    pub(crate) struct ToggledFavourites {
        #[cynic(rename = "anime")]
        pub _anime: Option<MediaConnectionId>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaConnection")]
    pub(crate) struct MediaConnectionId {
        #[cynic(rename = "pageInfo")]
        pub _page_info: Option<PageInfo>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Mutation", variables = "ToggleVariables")]
    pub(crate) struct ToggleFavourite {
        #[cynic(rename = "ToggleFavourite")]
        #[arguments(animeId: $anime_id, mangaId: $manga_id, characterId: $character_id, staffId: $staff_id, studioId: $studio_id)]
        pub result: Option<ToggledFavourites>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaList")]
    pub(crate) struct ListEntryFields {
        pub id: i32,
        pub user_id: i32,
        pub media_id: i32,
        pub status: Option<ListStatus>,
        #[arguments(format: POINT_100)]
        pub score: Option<f64>,
        pub progress: Option<i32>,
        pub progress_volumes: Option<i32>,
        pub repeat: Option<i32>,
        pub priority: Option<i32>,
        pub private: Option<bool>,
        pub notes: Option<String>,
        pub hidden_from_status_lists: Option<bool>,
        #[arguments(asArray: true)]
        pub custom_lists: Option<Json>,
        pub advanced_scores: Option<Json>,
        pub started_at: Option<ReleaseDate>,
        pub completed_at: Option<ReleaseDate>,
        pub updated_at: Option<i32>,
        pub created_at: Option<i32>,
        pub media: Option<CollectionMedia>,
    }

    #[derive(cynic::QueryVariables)]
    pub(crate) struct CollectionVariables {
        pub user_id: i32,
        pub kind: MediaKind,
        pub chunk: i32,
        pub per_chunk: i32,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaListGroup")]
    pub(crate) struct ListGroup {
        pub name: Option<String>,
        pub is_custom_list: Option<bool>,
        #[cynic(flatten)]
        pub entries: Vec<ListEntryFields>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "MediaListCollection")]
    pub(crate) struct ListCollection {
        #[cynic(flatten)]
        pub lists: Vec<ListGroup>,
        pub has_next_chunk: Option<bool>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "CollectionVariables")]
    pub(crate) struct CollectionQuery {
        #[cynic(rename = "MediaListCollection")]
        #[arguments(userId: $user_id, type: $kind, chunk: $chunk, perChunk: $per_chunk)]
        pub collection: Option<ListCollection>,
    }

    #[derive(cynic::QueryVariables)]
    pub(crate) struct EntryVariables {
        pub user_id: i32,
        pub media_id: i32,
        pub kind: MediaKind,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Query", variables = "EntryVariables")]
    pub(crate) struct EntryByMedia {
        #[cynic(rename = "MediaList")]
        #[arguments(userId: $user_id, mediaId: $media_id, type: $kind)]
        pub entry: Option<ListEntryFields>,
    }

    #[derive(Clone, Default, cynic::InputObject)]
    pub(crate) struct FuzzyDateInput {
        pub year: Option<i32>,
        pub month: Option<i32>,
        pub day: Option<i32>,
    }

    #[derive(Default, cynic::QueryVariables)]
    pub(crate) struct SaveVariables {
        pub media_id: i32,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub status: Option<ListStatus>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub score_raw: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub progress: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub progress_volumes: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub repeat: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub priority: Option<i32>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub private: Option<bool>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub notes: Option<String>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub hidden_from_status_lists: Option<bool>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub custom_lists: Option<Vec<String>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub advanced_scores: Option<Vec<f64>>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub started_at: Option<FuzzyDateInput>,
        #[cynic(skip_serializing_if = "Option::is_none")]
        pub completed_at: Option<FuzzyDateInput>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Mutation", variables = "SaveVariables")]
    pub(crate) struct SaveEntry {
        #[cynic(rename = "SaveMediaListEntry")]
        #[arguments(mediaId: $media_id, status: $status, scoreRaw: $score_raw, progress: $progress,
            progressVolumes: $progress_volumes, repeat: $repeat, priority: $priority, private: $private,
            notes: $notes, hiddenFromStatusLists: $hidden_from_status_lists, customLists: $custom_lists,
            advancedScores: $advanced_scores, startedAt: $started_at, completedAt: $completed_at)]
        pub entry: Option<ListEntryFields>,
    }

    #[derive(cynic::QueryVariables)]
    pub(crate) struct DeleteVariables {
        pub id: i32,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Deleted")]
    pub(crate) struct DeleteResult {
        pub deleted: Option<bool>,
    }

    #[derive(cynic::QueryFragment)]
    #[cynic(graphql_type = "Mutation", variables = "DeleteVariables")]
    pub(crate) struct DeleteEntry {
        #[cynic(rename = "DeleteMediaListEntry")]
        #[arguments(id: $id)]
        pub result: Option<DeleteResult>,
    }
}

#[cfg(test)]
#[test]
fn public_title_selections_avoid_unsupported_inline_fragments() {
    use cynic::QueryBuilder;

    let operation = TitleInfoById::build(IdByMedia {
        id: 30001,
        kind: MediaKind::Manga,
    });

    assert!(operation.query.contains("description"));
    assert!(operation.query.contains("countryOfOrigin"));
    assert!(!operation.query.contains("..."));

    let operation = TrendingMangaQuery::build(());

    assert!(operation.query.contains("TRENDING_DESC"));
    assert!(operation.query.contains("isAdult: false"));
}
