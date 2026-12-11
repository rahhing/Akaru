use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u16 = 1;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Bundle {
    pub format_version: u16,
    pub source_schema: u16,
    pub data: BridgeData,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct BridgeData {
    pub profiles: Vec<Profile>,
    pub connections: Vec<Connection>,
    pub profile_connections: Vec<ProfileConnection>,
    pub settings: Vec<Setting>,
    pub hidden_libraries: Vec<HiddenLibrary>,
    pub scoped_player_preferences: Vec<ScopedPlayerPreference>,
    pub local_play_history: Vec<PlayHistory>,
    pub offline_progress_queue: Vec<OfflineProgress>,
    pub tracker_write_queues: Vec<TrackerQueue>,
    pub sync_rules: Vec<SyncRule>,
    pub sync_rule_downloads: Vec<SyncRuleDownload>,
    pub downloads: Vec<Download>,
    pub download_owners: Vec<DownloadOwner>,
    pub theme: Option<Theme>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub avatar_thumb_url: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub config: ProfileConfig,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    deny_unknown_fields,
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ProfileConfig {
    Local {
        #[serde(default)]
        has_local_pin: bool,
    },
    PlexHome {
        parent_connection_id: Option<String>,
        plex_home_user_uuid: Option<String>,
        #[serde(default)]
        restricted: bool,
        #[serde(default)]
        admin: bool,
        #[serde(default)]
        protected: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    pub display_name: String,
    pub created_at: i64,
    pub last_authenticated_at: Option<i64>,
    pub config: ConnectionConfig,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    deny_unknown_fields,
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ConnectionConfig {
    Plex {
        account_label: String,
        #[serde(default)]
        servers: Vec<PlexServer>,
    },
    Jellyfin(MediaBrowser),
    Emby(MediaBrowser),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlexServer {
    pub machine_identifier: String,
    pub name: String,
    #[serde(default)]
    pub base_urls: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MediaBrowser {
    pub base_url: String,
    #[serde(default)]
    pub base_urls: Vec<String>,
    pub server_name: String,
    pub server_machine_id: String,
    pub user_id: String,
    pub user_name: String,
    #[serde(default)]
    pub is_administrator: bool,
    pub primary_image_tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProfileConnection {
    pub profile_id: String,
    pub connection_id: String,
    pub user_identifier: String,
    #[serde(default)]
    pub is_default: bool,
    pub last_used_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Setting {
    pub profile_id: Option<String>,
    pub key: String,
    pub value: PreferenceValue,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "type",
    content = "value",
    deny_unknown_fields,
    rename_all = "camelCase"
)]
pub enum PreferenceValue {
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    StringList(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HiddenLibrary {
    pub profile_id: String,
    pub library_global_key: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScopedPlayerPreference {
    pub scope_key: String,
    pub updated_at: i64,
    pub value: ScopedValue,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "property",
    content = "value",
    deny_unknown_fields,
    rename_all = "snake_case"
)]
pub enum ScopedValue {
    PlaybackSpeed(f64),
    ShaderPreset(String),
    BoxFitMode(i32),
    VideoZoom(f64),
    AudioSyncOffset(i32),
    SubtitleSyncOffset(i32),
}

impl ScopedValue {
    pub(crate) fn property(&self) -> &'static str {
        match self {
            Self::PlaybackSpeed(_) => "playback_speed",
            Self::ShaderPreset(_) => "shader_preset",
            Self::BoxFitMode(_) => "box_fit_mode",
            Self::VideoZoom(_) => "video_zoom",
            Self::AudioSyncOffset(_) => "audio_sync_offset",
            Self::SubtitleSyncOffset(_) => "subtitle_sync_offset",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlayHistory {
    pub global_key: String,
    pub played_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineAction {
    Progress,
    Watched,
    Unwatched,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OfflineProgress {
    pub id: u64,
    pub profile_id: Option<String>,
    pub server_id: String,
    pub client_scope_id: Option<String>,
    pub rating_key: String,
    pub global_key: String,
    pub action_type: OfflineAction,
    pub view_offset: Option<u64>,
    pub duration: Option<u64>,
    #[serde(default)]
    pub should_mark_watched: bool,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub sync_attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TrackerQueue {
    pub profile_id: String,
    pub items: Vec<TrackerWrite>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackerService {
    Mal,
    Anilist,
    Simkl,
    Trakt,
    Mdblist,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TrackerWrite {
    pub service: TrackerService,
    pub watched: bool,
    pub ctx: TrackerContext,
    pub coalesce_key: String,
    pub progress_claim: Option<i32>,
    pub watched_at_iso: String,
    #[serde(default)]
    pub attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TrackerContext {
    pub external: TrackerExternalIds,
    pub anime: Option<TrackerAnimeIds>,
    pub is_movie: bool,
    pub rating_key: String,
    pub library_global_key: Option<String>,
    pub season: Option<i32>,
    pub episode_number: Option<i32>,
    pub anime_progress: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrackerExternalIds {
    pub imdb: Option<String>,
    pub tmdb: Option<u32>,
    pub tvdb: Option<u32>,
    pub anidb: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrackerAnimeIds {
    pub mal: Option<u32>,
    pub anilist: Option<u32>,
    pub simkl: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncTarget {
    Show,
    Season,
    Collection,
    Playlist,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadFilter {
    #[default]
    Unwatched,
    All,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SyncRule {
    pub id: u64,
    pub profile_id: Option<String>,
    pub server_id: String,
    pub rating_key: String,
    pub global_key: String,
    pub target_type: SyncTarget,
    pub episode_count: u32,
    pub enabled: bool,
    pub created_at: i64,
    pub last_executed_at: Option<i64>,
    #[serde(default)]
    pub media_index: u32,
    #[serde(default)]
    pub download_filter: DownloadFilter,
    #[serde(default = "default_true")]
    pub include_specials: bool,
    #[serde(default)]
    pub download_links_initialized: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SyncRuleDownload {
    pub sync_rule_id: u64,
    pub profile_id: String,
    pub download_global_key: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Download {
    pub id: u64,
    pub server_id: String,
    pub client_scope_id: Option<String>,
    pub rating_key: String,
    pub global_key: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub parent_rating_key: Option<String>,
    pub grandparent_rating_key: Option<String>,
    pub status: u8,
    #[serde(default)]
    pub progress: u8,
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub downloaded_bytes: u64,
    pub video_file_path: Option<String>,
    #[serde(default)]
    pub additional_part_paths: Vec<Option<String>>,
    pub saf_root_uri: Option<String>,
    pub thumb_path: Option<String>,
    pub md5_tag: Option<String>,
    pub downloaded_at: Option<i64>,
    #[serde(default)]
    pub retry_count: u32,
    #[serde(default)]
    pub media_index: u32,
    pub media_source_id: Option<String>,
    pub library_id: Option<String>,
    pub library_title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DownloadOwner {
    pub profile_id: String,
    pub global_key: String,
    pub backend: Option<Backend>,
    pub client_scope_id: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Plex,
    Jellyfin,
    Emby,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
    Oled,
    Ember,
    Glacier,
    Forest,
    Plum,
    Paper,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Theme {
    pub mode: ThemeMode,
    pub custom_palette: Option<Palette>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Palette {
    pub bg: String,
    pub surface: String,
    pub outline: String,
    pub text: String,
    pub text_muted: String,
    pub accent: String,
}
