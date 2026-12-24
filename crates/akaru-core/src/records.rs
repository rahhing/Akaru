use std::sync::{Arc, Weak};

use akaru_export::Section;
use akaru_store::{
    ReadTransaction, Record, RecordError, Store, StoreError, TableSpec, WriteTransaction,
};
use akaru_types::{MediaDuration, ProfileId, ServerBackend, ServerId, ServerItemId, Timestamp};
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
    pub profile_id: Option<ProfileId>,
    pub scope_key: String,
    pub updated_at: Timestamp,
    pub value: PlayerPreferenceValue,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct ScopedPlayerPreferenceV1 {
    scope_key: String,
    updated_at: Timestamp,
    value: PlayerPreferenceValue,
}

impl Record for ScopedPlayerPreference {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        if version != 1 {
            return Err(RecordError::UnsupportedVersion {
                found: version,
                current: Self::VERSION,
            });
        }

        let old = RecordError::decode::<ScopedPlayerPreferenceV1>(payload)?;

        Ok(Self {
            profile_id: None,
            scope_key: old.scope_key,
            updated_at: old.updated_at,
            value: old.value,
        })
    }
}

const LEGACY_PLAYER_PREFERENCES: TableSpec<(&str, &str), ScopedPlayerPreference> =
    TableSpec::new("player_preferences");
const SHADER_PRESET_PROPERTY: &str = "shader_preset";

pub(crate) fn migrate_player_preferences(
    store: &Store,
    profile: &ProfileId,
) -> Result<(), StoreError> {
    let read = store.read()?;
    let Some(legacy) = read.open_if_exists(&LEGACY_PLAYER_PREFERENCES)? else {
        return Ok(());
    };

    if legacy.range(..)?.next().is_none() {
        return Ok(());
    }

    drop(legacy);
    drop(read);

    let tx = store.write()?;

    {
        let mut legacy = tx.open(&LEGACY_PLAYER_PREFERENCES)?;
        let mut preferences = tx.open(&PLAYER_PREFERENCES)?;
        let records = legacy
            .range(..)?
            .map(|row| row.map(|(_, record)| record))
            .collect::<Result<Vec<_>, _>>()?;

        for mut record in records {
            record.profile_id = Some(profile.clone());

            let property = record.value.property();
            let scope = record.scope_key.as_str();

            let key = (Some(profile.as_str()), property, scope);

            if preferences.get(key)?.is_none() {
                preferences.insert(key, &record)?;
            }
            legacy.remove((property, scope))?;
        }
    }

    tx.commit()
}

/// Shared profile and canonical title scope, including the server aliases
/// used when switching between local and remote copies of a series.
pub struct TitlePlaybackPreferences {
    store: Weak<Store>,
    profile: ProfileId,
    scopes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TitleShaderPreferenceError {
    #[error("the player preference store has closed")]
    StoreClosed,
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub type TitleShaderPreferences = TitlePlaybackPreferences;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SeriesTracks {
    pub audio: Option<TrackSignature>,
    pub subtitles: Option<TrackSignature>,
    pub subtitles_off: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TrackSignature {
    pub language: Option<String>,
    pub title: Option<String>,
    pub forced: bool,
    pub hearing_impaired: bool,
    pub channels: Option<u32>,
    pub place: Option<TrackPlace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TrackPlace {
    pub index: u32,
    pub of: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SeriesTracksV1 {
    pub audio: Option<TrackSignatureV1>,
    pub subtitles: Option<TrackSignatureV1>,
    pub subtitles_off: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TrackSignatureV1 {
    pub language: Option<String>,
    pub title: Option<String>,
    pub forced: bool,
    pub hearing_impaired: bool,
    pub channels: Option<u32>,
}

impl From<TrackSignatureV1> for TrackSignature {
    fn from(old: TrackSignatureV1) -> Self {
        Self {
            language: old.language,
            title: old.title,
            forced: old.forced,
            hearing_impaired: old.hearing_impaired,
            channels: old.channels,
            place: None,
        }
    }
}

impl From<SeriesTracksV1> for SeriesTracks {
    fn from(old: SeriesTracksV1) -> Self {
        Self {
            audio: old.audio.map(Into::into),
            subtitles: old.subtitles.map(Into::into),
            subtitles_off: old.subtitles_off,
        }
    }
}

const SERIES_TRACKS_PROPERTY: &str = "series_tracks";

impl TitlePlaybackPreferences {
    pub fn new(
        store: &Arc<Store>,
        profile: ProfileId,
        primary: String,
        aliases: impl IntoIterator<Item = String>,
    ) -> Self {
        let scopes = std::iter::once(primary).chain(aliases).collect();

        Self {
            store: Arc::downgrade(store),
            profile,
            scopes,
        }
    }

    pub fn get(&self) -> Result<Option<String>, TitleShaderPreferenceError> {
        Ok(match self.read_value(SHADER_PRESET_PROPERTY)? {
            Some(PlayerPreferenceValue::ShaderPreset(id)) => Some(id),
            _ => None,
        })
    }

    pub fn tracks(&self) -> Result<Option<SeriesTracks>, TitleShaderPreferenceError> {
        Ok(match self.read_value(SERIES_TRACKS_PROPERTY)? {
            Some(PlayerPreferenceValue::SeriesTracks(tracks)) => Some(tracks),
            Some(PlayerPreferenceValue::SeriesTracksV1(tracks)) => Some(tracks.into()),
            _ => None,
        })
    }

    pub fn set_tracks(
        &self,
        tracks: Option<SeriesTracks>,
    ) -> Result<(), TitleShaderPreferenceError> {
        self.write_value(
            SERIES_TRACKS_PROPERTY,
            tracks.map(PlayerPreferenceValue::SeriesTracks),
        )
    }

    fn read_value(
        &self,
        property: &'static str,
    ) -> Result<Option<PlayerPreferenceValue>, TitleShaderPreferenceError> {
        let store = self
            .store
            .upgrade()
            .ok_or(TitleShaderPreferenceError::StoreClosed)?;
        let read = store.read()?;
        let Some(table) = read.open_if_exists(&PLAYER_PREFERENCES)? else {
            return Ok(None);
        };

        let mut latest = None;

        for scope in &self.scopes {
            if let Some(record) = table.get(self.key(property, scope))?
                && latest
                    .as_ref()
                    .is_none_or(|(updated, _)| record.updated_at > *updated)
                && record.value.property() == property
            {
                latest = Some((record.updated_at, record.value));
            }
        }

        Ok(latest.map(|(_, value)| value))
    }

    pub fn set(&self, preset: Option<&str>) -> Result<(), TitleShaderPreferenceError> {
        self.write_value(
            SHADER_PRESET_PROPERTY,
            preset.map(|id| PlayerPreferenceValue::ShaderPreset(id.to_owned())),
        )
    }

    fn write_value(
        &self,
        property: &'static str,
        value: Option<PlayerPreferenceValue>,
    ) -> Result<(), TitleShaderPreferenceError> {
        let store = self
            .store
            .upgrade()
            .ok_or(TitleShaderPreferenceError::StoreClosed)?;
        let tx = store.write()?;

        {
            let mut table = tx.open(&PLAYER_PREFERENCES)?;
            let primary = &self.scopes[0];

            for alias in &self.scopes[1..] {
                table.remove(self.key(property, alias))?;
            }

            if let Some(value) = value {
                let record = ScopedPlayerPreference {
                    profile_id: Some(self.profile.clone()),
                    scope_key: primary.clone(),
                    updated_at: Timestamp::now(),
                    value,
                };

                table.insert(self.key(property, primary), &record)?;
            } else {
                table.remove(self.key(property, primary))?;
            }
        }

        Ok(tx.commit()?)
    }

    fn key<'a>(
        &'a self,
        property: &'static str,
        scope: &'a str,
    ) -> (Option<&'a str>, &'static str, &'a str) {
        (Some(self.profile.as_str()), property, scope)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum PlayerPreferenceValue {
    PlaybackSpeed(f64),
    ShaderPreset(String),
    BoxFitMode(i32),
    VideoZoom(f64),
    AudioSyncOffset(i32),
    SubtitleSyncOffset(i32),
    SeriesTracksV1(SeriesTracksV1),
    SeriesTracks(SeriesTracks),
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
            Self::ShaderPreset(_) => SHADER_PRESET_PROPERTY,
            Self::BoxFitMode(_) => "box_fit_mode",
            Self::VideoZoom(_) => "video_zoom",
            Self::AudioSyncOffset(_) => "audio_sync_offset",
            Self::SubtitleSyncOffset(_) => "subtitle_sync_offset",
            Self::SeriesTracksV1(_) | Self::SeriesTracks(_) => SERIES_TRACKS_PROPERTY,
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

    pub(crate) fn import_player_preferences(
        &self,
        rows: impl IntoIterator<Item = ScopedPlayerPreference>,
        profile: Option<ProfileId>,
    ) -> Result<(), BridgeError> {
        let rows = rows.into_iter();

        if let Some(profile) = profile {
            self.scoped_player_preferences(rows.map(|mut record| {
                record.profile_id = Some(profile.clone());
                record
            }))
        } else {
            let mut legacy = self.transaction.open(&LEGACY_PLAYER_PREFERENCES)?;

            for record in rows {
                let key = (record.value.property(), record.scope_key.as_str());

                check(
                    legacy.insert_or_compare(key, &record)?,
                    Section::ScopedPlayerPreferences,
                )?;
            }

            Ok(())
        }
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
    PLAYER_PREFERENCES, scoped_player_preferences, scoped_player_preferences: (Option<&str>, &str, &str) => ScopedPlayerPreference, ScopedPlayerPreferences, "profile_player_preferences", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.value.property(), row.scope_key.as_str());
    PLAY_HISTORY, play_history, play_history: &str => PlayHistory, LocalPlayHistory, "local_play_history", |row| row.global_key.as_str();
    OFFLINE_PROGRESS, offline_progress_by_owner, offline_progress: (Option<&str>, &str, u64) => OfflineProgress, OfflineProgressQueue, "offline_progress_queue", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.server_id.as_str(), row.id);
    TRACKER_QUEUES, tracker_queues, tracker_queues: &str => TrackerQueue, TrackerWriteQueues, "tracker_write_queues", |row| row.profile_id.as_str();
    SYNC_RULES, sync_rules, sync_rules: (Option<&str>, u64) => SyncRule, SyncRules, "sync_rules", |row| (row.profile_id.as_ref().map(ProfileId::as_str), row.id);
    SYNC_RULE_DOWNLOADS, sync_rule_downloads, sync_rule_downloads: (u64, &str, &str) => SyncRuleDownload, SyncRuleDownloads, "sync_rule_downloads", |row| (row.sync_rule_id, row.profile_id.as_str(), row.download_global_key.as_str());
    DOWNLOADS, downloads, downloads: &str => Download, Downloads, "downloads", |row| row.global_key.as_str();
    DOWNLOAD_OWNERS, download_owners, download_owners: (&str, &str) => DownloadOwner, DownloadOwners, "download_owners", |row| (row.profile_id.as_str(), row.global_key.as_str());
    THEMES, themes, themes: () => Theme, Theme, "themes", |_row| ();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_store::{Record, Store, TableSpec};
    use akaru_types::{ProfileId, Timestamp};

    use super::{
        PlayerPreferenceValue, SHADER_PRESET_PROPERTY, ScopedPlayerPreferenceV1,
        TitleShaderPreferences, migrate_player_preferences,
    };

    impl Record for ScopedPlayerPreferenceV1 {}

    #[test]
    fn track_choices_follow_series_aliases_but_not_profiles_or_shaders() {
        let store = Arc::new(Store::in_memory().unwrap());
        let scope = |owner: &str, title: &str, aliases: Vec<String>| {
            TitleShaderPreferences::new(&store, ProfileId::new(owner), title.to_owned(), aliases)
        };
        let original = scope("owner", "plex:series:42", vec![]);

        original.set(Some("nvscaler")).unwrap();

        let choice = super::SeriesTracks {
            subtitles_off: true,
            ..Default::default()
        };

        original.set_tracks(Some(choice.clone())).unwrap();

        let linked = scope("owner", "anilist:1", vec!["plex:series:42".into()]);

        assert_eq!(linked.tracks().unwrap(), Some(choice));
        assert_eq!(
            scope("guest", "plex:series:42", vec![]).tracks().unwrap(),
            None
        );
        assert_eq!(
            scope("owner", "plex:series:43", vec![]).tracks().unwrap(),
            None
        );

        linked.set_tracks(None).unwrap();

        assert_eq!(original.tracks().unwrap(), None);
        assert_eq!(linked.get().unwrap().as_deref(), Some("nvscaler"));
    }

    #[test]
    fn track_choices_from_before_the_place_was_kept_still_apply() {
        let store = Arc::new(Store::in_memory().unwrap());
        let scope = TitleShaderPreferences::new(
            &store,
            ProfileId::new("owner"),
            "anilist:1".to_owned(),
            [],
        );
        let old = super::TrackSignatureV1 {
            language: Some("jpn".into()),
            title: Some("main".into()),
            forced: false,
            hearing_impaired: false,
            channels: Some(2),
        };

        scope
            .write_value(
                super::SERIES_TRACKS_PROPERTY,
                Some(PlayerPreferenceValue::SeriesTracksV1(
                    super::SeriesTracksV1 {
                        audio: Some(old.clone()),
                        subtitles: None,
                        subtitles_off: true,
                    },
                )),
            )
            .unwrap();

        let tracks = scope.tracks().unwrap().unwrap();

        assert_eq!(tracks.audio, Some(old.into()));
        assert!(tracks.subtitles_off);
    }

    #[test]
    fn legacy_player_preferences_move_to_one_profile_and_stay_cleared() {
        const LEGACY: TableSpec<(&str, &str), ScopedPlayerPreferenceV1> =
            TableSpec::new("player_preferences");

        let store = Arc::new(Store::in_memory().unwrap());
        let key = "title:server:series";
        let legacy = ScopedPlayerPreferenceV1 {
            scope_key: key.to_owned(),
            updated_at: Timestamp::now(),
            value: PlayerPreferenceValue::ShaderPreset("nvscaler".to_owned()),
        };
        let owner = ProfileId::new("owner");
        let guest = ProfileId::new("guest");
        let write = store.write().unwrap();

        write
            .open(&LEGACY)
            .unwrap()
            .insert((SHADER_PRESET_PROPERTY, key), &legacy)
            .unwrap();
        write.commit().unwrap();
        migrate_player_preferences(&store, &owner).unwrap();
        migrate_player_preferences(&store, &guest).unwrap();

        let saved = TitleShaderPreferences::new(&store, owner.clone(), key.to_owned(), []);
        let isolated = TitleShaderPreferences::new(&store, guest, key.to_owned(), []);

        assert_eq!(saved.get().unwrap().as_deref(), Some("nvscaler"));
        assert_eq!(isolated.get().unwrap(), None);

        saved.set(None).unwrap();
        migrate_player_preferences(&store, &owner).unwrap();

        assert_eq!(saved.get().unwrap(), None);
    }
}
