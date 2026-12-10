use satra_export::Section;
use satra_store::{ReadTransaction, Record, Store, StoreError, TableSpec, WriteTransaction};
use satra_types::{MediaDuration, ProfileId, ServerBackend, ServerId, ServerItemId, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    ProfileDetails, ProfileSettings,
    bridge::{BridgeError, check},
    profiles::{PROFILES, SETTINGS},
};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Connection {
    pub id: String,
    pub display_name: String,
    pub created_at: Timestamp,
    pub last_authenticated_at: Option<Timestamp>,
    pub kind: ConnectionKind,
}

impl Record for Connection {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum ConnectionKind {
    Plex {
        account_label: String,
        servers: Vec<PlexServer>,
    },
    Jellyfin(MediaBrowserAccount),
    Emby(MediaBrowserAccount),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlexServer {
    pub machine_identifier: ServerId,
    pub name: String,
    pub base_urls: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MediaBrowserAccount {
    pub base_url: String,
    pub base_urls: Vec<String>,
    pub server_name: String,
    pub server_machine_id: ServerId,
    pub user_id: String,
    pub user_name: String,
    pub is_administrator: bool,
    pub primary_image_tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProfileConnection {
    pub profile_id: ProfileId,
    pub connection_id: String,
    pub user_identifier: String,
    pub is_default: bool,
    pub last_used_at: Option<Timestamp>,
}

impl Record for ProfileConnection {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Preference {
    pub profile_id: Option<ProfileId>,
    pub key: String,
    pub value: PreferenceValue,
}

impl Record for Preference {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum PreferenceValue {
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    StringList(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct HiddenLibrary {
    pub profile_id: ProfileId,
    pub library_global_key: String,
}

impl Record for HiddenLibrary {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ScopedPlayerPreference {
    pub scope_key: String,
    pub updated_at: Timestamp,
    pub value: PlayerPreferenceValue,
}

impl Record for ScopedPlayerPreference {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum PlayerPreferenceValue {
    PlaybackSpeed(f64),
    ShaderPreset(String),
    BoxFitMode(i32),
    VideoZoom(f64),
    AudioSyncOffset(i32),
    SubtitleSyncOffset(i32),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayHistory {
    pub global_key: String,
    pub played_at: Timestamp,
}

impl Record for PlayHistory {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum OfflineAction {
    Progress,
    Watched,
    Unwatched,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct OfflineProgress {
    pub id: u64,
    pub profile_id: Option<ProfileId>,
    pub server_id: ServerId,
    pub client_scope_id: Option<String>,
    pub rating_key: ServerItemId,
    pub global_key: String,
    pub action_type: OfflineAction,
    pub view_offset: Option<MediaDuration>,
    pub duration: Option<MediaDuration>,
    pub should_mark_watched: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub sync_attempts: u32,
}

impl Record for OfflineProgress {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TrackerQueue {
    pub profile_id: ProfileId,
    pub items: Vec<TrackerWrite>,
}

impl Record for TrackerQueue {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum TrackerService {
    Mal,
    Anilist,
    Simkl,
    Trakt,
    Mdblist,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TrackerWrite {
    pub service: TrackerService,
    pub watched: bool,
    pub ctx: TrackerContext,
    pub coalesce_key: String,
    pub progress_claim: Option<i32>,
    pub watched_at_iso: String,
    pub attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TrackerContext {
    pub external: TrackerExternalIds,
    pub anime: Option<TrackerAnimeIds>,
    pub is_movie: bool,
    pub rating_key: ServerItemId,
    pub library_global_key: Option<String>,
    pub season: Option<i32>,
    pub episode_number: Option<i32>,
    pub anime_progress: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TrackerExternalIds {
    pub imdb: Option<String>,
    pub tmdb: Option<u32>,
    pub tvdb: Option<u32>,
    pub anidb: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TrackerAnimeIds {
    pub mal: Option<u32>,
    pub anilist: Option<u32>,
    pub simkl: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum SyncTarget {
    Show,
    Season,
    Collection,
    Playlist,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub enum DownloadFilter {
    #[default]
    Unwatched,
    All,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SyncRule {
    pub id: u64,
    pub profile_id: Option<ProfileId>,
    pub server_id: ServerId,
    pub rating_key: ServerItemId,
    pub global_key: String,
    pub target_type: SyncTarget,
    pub episode_count: u32,
    pub enabled: bool,
    pub created_at: Timestamp,
    pub last_executed_at: Option<Timestamp>,
    pub media_index: u32,
    pub download_filter: DownloadFilter,
    pub include_specials: bool,
    pub download_links_initialized: bool,
}

impl Record for SyncRule {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SyncRuleDownload {
    pub sync_rule_id: u64,
    pub profile_id: ProfileId,
    pub download_global_key: String,
}

impl Record for SyncRuleDownload {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Download {
    pub id: u64,
    pub server_id: ServerId,
    pub client_scope_id: Option<String>,
    pub rating_key: ServerItemId,
    pub global_key: String,
    pub media_type: String,
    pub parent_rating_key: Option<ServerItemId>,
    pub grandparent_rating_key: Option<ServerItemId>,
    pub status: u8,
    pub progress: u8,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub video_file_path: Option<String>,
    pub additional_part_paths: Vec<Option<String>>,
    pub saf_root_uri: Option<String>,
    pub thumb_path: Option<String>,
    pub md5_tag: Option<String>,
    pub downloaded_at: Option<Timestamp>,
    pub retry_count: u32,
    pub media_index: u32,
    pub media_source_id: Option<String>,
    pub library_id: Option<String>,
    pub library_title: Option<String>,
}

impl Record for Download {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct DownloadOwner {
    pub profile_id: ProfileId,
    pub global_key: String,
    pub backend: Option<ServerBackend>,
    pub client_scope_id: Option<String>,
    pub created_at: Timestamp,
}

impl Record for DownloadOwner {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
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
pub struct Theme {
    pub mode: ThemeMode,
    pub custom_palette: Option<ThemePalette>,
}

impl Record for Theme {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ThemePalette {
    pub bg: String,
    pub surface: String,
    pub outline: String,
    pub text: String,
    pub text_muted: String,
    pub accent: String,
}

impl ConnectionKind {
    pub fn backend(&self) -> ServerBackend {
        match self {
            Self::Plex { .. } => ServerBackend::Plex,
            Self::Jellyfin(_) => ServerBackend::Jellyfin,
            Self::Emby(_) => ServerBackend::Emby,
        }
    }

    pub fn endpoints(&self) -> impl Iterator<Item = &str> {
        let (plex, browser) = match self {
            Self::Plex { servers, .. } => (servers.as_slice(), None),
            Self::Jellyfin(account) | Self::Emby(account) => (&[][..], Some(account)),
        };

        plex.iter()
            .flat_map(|server| server.base_urls.iter().map(String::as_str))
            .chain(browser.into_iter().flat_map(|account| {
                std::iter::once(account.base_url.as_str())
                    .chain(account.base_urls.iter().map(String::as_str))
            }))
    }
}

impl PlayerPreferenceValue {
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

pub struct CoreRecords {
    read: ReadTransaction,
}

impl CoreRecords {
    pub fn new(store: &Store) -> Result<Self, StoreError> {
        Ok(Self {
            read: store.read()?,
        })
    }

    pub fn profile_details(&self, id: &ProfileId) -> Result<Option<ProfileDetails>, StoreError> {
        let Some(table) = self.read.open_if_exists(&PROFILES)? else {
            return Ok(None);
        };

        Ok(table.get(id.as_str())?.map(|record| record.details))
    }

    pub fn profile_settings(&self, id: &ProfileId) -> Result<Option<ProfileSettings>, StoreError> {
        let Some(table) = self.read.open_if_exists(&SETTINGS)? else {
            return Ok(None);
        };

        table.get(id.as_str())
    }

    pub fn theme(&self) -> Result<Option<Theme>, StoreError> {
        let Some(table) = self.read.open_if_exists(&THEMES)? else {
            return Ok(None);
        };

        table.get(())
    }

    pub fn offline_progress(&self) -> Result<Vec<OfflineProgress>, StoreError> {
        let mut rows = self.offline_progress_by_owner()?;

        rows.sort_by_key(|row| row.id);

        Ok(rows)
    }
}

pub(crate) struct RecordWriter<'a> {
    transaction: &'a WriteTransaction,
}

impl<'a> RecordWriter<'a> {
    pub(crate) fn new(transaction: &'a WriteTransaction) -> Self {
        Self { transaction }
    }
}

macro_rules! record_tables {
    ($($table:ident, $read:ident, $write:ident: $key_type:ty => $record:ty, $section:ident, $name:literal, |$row:ident| $key:expr;)*) => {
        $(const $table: TableSpec<$key_type, $record> = TableSpec::new($name);)*

        impl CoreRecords {
            $(
                pub fn $read(&self) -> Result<Vec<$record>, StoreError> {
                    let Some(table) = self.read.open_if_exists(&$table)? else {
                        return Ok(Vec::new());
                    };

                    table.range(..)?.map(|row| row.map(|(_, record)| record)).collect()
                }
            )*
        }

        impl RecordWriter<'_> {
            $(
                pub(crate) fn $write(
                    &self,
                    rows: impl IntoIterator<Item = $record>,
                ) -> Result<(), BridgeError> {
                    let mut rows = rows.into_iter().peekable();

                    if rows.peek().is_none() {
                        return Ok(());
                    }

                    let mut table = self.transaction.open(&$table)?;

                    for record in rows {
                        let $row = &record;

                        check(table.insert_or_compare($key, &record)?, Section::$section)?;
                    }

                    Ok(())
                }
            )*
        }
    };
}

record_tables! {
    CONNECTIONS, connections, connections: &str => Connection, Connections, "connections", |row| row.id.as_str();
    PROFILE_CONNECTIONS, profile_connections, profile_connections: (&str, &str) => ProfileConnection, ProfileConnections, "profile_connections", |row| (row.profile_id.as_str(), row.connection_id.as_str());
    PREFERENCES, preferences, preferences: (Option<&str>, &str) => Preference, Settings, "preferences", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.key.as_str());
    HIDDEN_LIBRARIES, hidden_libraries, hidden_libraries: (&str, &str) => HiddenLibrary, HiddenLibraries, "hidden_libraries", |row| (row.profile_id.as_str(), row.library_global_key.as_str());
    PLAYER_PREFERENCES, scoped_player_preferences, scoped_player_preferences: (&str, &str) => ScopedPlayerPreference, ScopedPlayerPreferences, "player_preferences", |row| (row.value.property(), row.scope_key.as_str());
    PLAY_HISTORY, play_history, play_history: &str => PlayHistory, LocalPlayHistory, "local_play_history", |row| row.global_key.as_str();
    OFFLINE_PROGRESS, offline_progress_by_owner, offline_progress: (Option<&str>, &str, u64) => OfflineProgress, OfflineProgressQueue, "offline_progress_queue", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.server_id.as_str(), row.id);
    TRACKER_QUEUES, tracker_queues, tracker_queues: &str => TrackerQueue, TrackerWriteQueues, "tracker_write_queues", |row| row.profile_id.as_str();
    SYNC_RULES, sync_rules, sync_rules: (Option<&str>, u64) => SyncRule, SyncRules, "sync_rules", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.id);
    SYNC_RULE_DOWNLOADS, sync_rule_downloads, sync_rule_downloads: (u64, &str, &str) => SyncRuleDownload, SyncRuleDownloads, "sync_rule_downloads", |row| (row.sync_rule_id, row.profile_id.as_str(), row.download_global_key.as_str());
    DOWNLOADS, downloads, downloads: &str => Download, Downloads, "downloads", |row| row.global_key.as_str();
    DOWNLOAD_OWNERS, download_owners, download_owners: (&str, &str) => DownloadOwner, DownloadOwners, "download_owners", |row| (row.profile_id.as_str(), row.global_key.as_str());
    THEMES, themes, themes: () => Theme, Theme, "themes", |_row| ();
}
