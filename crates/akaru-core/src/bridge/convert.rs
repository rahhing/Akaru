use akaru_types::{MediaDuration, ProfileId, ServerBackend, ServerId, ServerItemId, Timestamp};

use crate::records::{
    Connection, ConnectionKind, Download, DownloadFilter, DownloadOwner, HiddenLibrary,
    MediaBrowserAccount, OfflineAction, OfflineProgress, PlayHistory, PlayerPreferenceValue,
    PlexServer, Preference, PreferenceValue, ProfileConnection, ScopedPlayerPreference, SyncRule,
    SyncRuleDownload, SyncTarget, Theme, ThemeMode, ThemePalette, TrackerAnimeIds, TrackerContext,
    TrackerExternalIds, TrackerQueue, TrackerService, TrackerWrite,
};

impl From<akaru_export::Connection> for Connection {
    fn from(row: akaru_export::Connection) -> Self {
        Self {
            id: row.id,
            display_name: row.display_name,
            created_at: Timestamp::from_unix_millis(row.created_at),
            last_authenticated_at: row.last_authenticated_at.map(Timestamp::from_unix_millis),
            kind: Into::into(row.config),
        }
    }
}

impl From<akaru_export::ConnectionConfig> for ConnectionKind {
    fn from(row: akaru_export::ConnectionConfig) -> Self {
        match row {
            akaru_export::ConnectionConfig::Plex {
                account_label,
                servers,
            } => Self::Plex {
                account_label,
                servers: servers.into_iter().map(Into::into).collect(),
            },
            akaru_export::ConnectionConfig::Jellyfin(value) => Self::Jellyfin(value.into()),
            akaru_export::ConnectionConfig::Emby(value) => Self::Emby(value.into()),
        }
    }
}

impl From<akaru_export::PlexServer> for PlexServer {
    fn from(row: akaru_export::PlexServer) -> Self {
        Self {
            machine_identifier: ServerId::new(row.machine_identifier),
            name: row.name,
            base_urls: row.base_urls,
        }
    }
}

impl From<akaru_export::MediaBrowser> for MediaBrowserAccount {
    fn from(row: akaru_export::MediaBrowser) -> Self {
        Self {
            base_url: row.base_url,
            base_urls: row.base_urls,
            server_name: row.server_name,
            server_machine_id: ServerId::new(row.server_machine_id),
            user_id: row.user_id,
            user_name: row.user_name,
            is_administrator: row.is_administrator,
            primary_image_tag: row.primary_image_tag,
        }
    }
}

impl From<akaru_export::ProfileConnection> for ProfileConnection {
    fn from(row: akaru_export::ProfileConnection) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            connection_id: row.connection_id,
            user_identifier: row.user_identifier,
            is_default: row.is_default,
            last_used_at: row.last_used_at.map(Timestamp::from_unix_millis),
        }
    }
}

impl From<akaru_export::Setting> for Preference {
    fn from(row: akaru_export::Setting) -> Self {
        Self {
            profile_id: row.profile_id.map(ProfileId::new),
            key: row.key,
            value: Into::into(row.value),
        }
    }
}

impl From<akaru_export::PreferenceValue> for PreferenceValue {
    fn from(row: akaru_export::PreferenceValue) -> Self {
        match row {
            akaru_export::PreferenceValue::Bool(value) => Self::Bool(value),
            akaru_export::PreferenceValue::Int(value) => Self::Int(value),
            akaru_export::PreferenceValue::Double(value) => Self::Double(value),
            akaru_export::PreferenceValue::String(value) => Self::String(value),
            akaru_export::PreferenceValue::StringList(value) => Self::StringList(value),
        }
    }
}

impl From<akaru_export::HiddenLibrary> for HiddenLibrary {
    fn from(row: akaru_export::HiddenLibrary) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            library_global_key: row.library_global_key,
        }
    }
}

impl From<akaru_export::ScopedPlayerPreference> for ScopedPlayerPreference {
    fn from(row: akaru_export::ScopedPlayerPreference) -> Self {
        Self {
            profile_id: None,
            scope_key: row.scope_key,
            updated_at: Timestamp::from_unix_millis(row.updated_at),
            value: Into::into(row.value),
        }
    }
}

impl From<akaru_export::ScopedValue> for PlayerPreferenceValue {
    fn from(row: akaru_export::ScopedValue) -> Self {
        match row {
            akaru_export::ScopedValue::PlaybackSpeed(value) => Self::PlaybackSpeed(value),
            akaru_export::ScopedValue::ShaderPreset(value) => Self::ShaderPreset(value),
            akaru_export::ScopedValue::BoxFitMode(value) => Self::BoxFitMode(value),
            akaru_export::ScopedValue::VideoZoom(value) => Self::VideoZoom(value),
            akaru_export::ScopedValue::AudioSyncOffset(value) => Self::AudioSyncOffset(value),
            akaru_export::ScopedValue::SubtitleSyncOffset(value) => Self::SubtitleSyncOffset(value),
        }
    }
}

impl From<akaru_export::PlayHistory> for PlayHistory {
    fn from(row: akaru_export::PlayHistory) -> Self {
        Self {
            global_key: row.global_key,
            played_at: Timestamp::from_unix_millis(row.played_at),
        }
    }
}

impl From<akaru_export::OfflineAction> for OfflineAction {
    fn from(row: akaru_export::OfflineAction) -> Self {
        match row {
            akaru_export::OfflineAction::Progress => Self::Progress,
            akaru_export::OfflineAction::Watched => Self::Watched,
            akaru_export::OfflineAction::Unwatched => Self::Unwatched,
        }
    }
}

impl From<akaru_export::OfflineProgress> for OfflineProgress {
    fn from(row: akaru_export::OfflineProgress) -> Self {
        Self {
            id: row.id,
            profile_id: row.profile_id.map(ProfileId::new),
            server_id: ServerId::new(row.server_id),
            client_scope_id: row.client_scope_id,
            rating_key: ServerItemId::new(row.rating_key),
            global_key: row.global_key,
            action_type: Into::into(row.action_type),
            view_offset: row.view_offset.map(MediaDuration::from_millis),
            duration: row.duration.map(MediaDuration::from_millis),
            should_mark_watched: row.should_mark_watched,
            created_at: Timestamp::from_unix_millis(row.created_at),
            updated_at: Timestamp::from_unix_millis(row.updated_at),
            sync_attempts: row.sync_attempts,
        }
    }
}

impl From<akaru_export::TrackerQueue> for TrackerQueue {
    fn from(row: akaru_export::TrackerQueue) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            items: row.items.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<akaru_export::TrackerService> for TrackerService {
    fn from(row: akaru_export::TrackerService) -> Self {
        match row {
            akaru_export::TrackerService::Mal => Self::Mal,
            akaru_export::TrackerService::Anilist => Self::Anilist,
            akaru_export::TrackerService::Simkl => Self::Simkl,
            akaru_export::TrackerService::Trakt => Self::Trakt,
            akaru_export::TrackerService::Mdblist => Self::Mdblist,
        }
    }
}

impl From<akaru_export::TrackerWrite> for TrackerWrite {
    fn from(row: akaru_export::TrackerWrite) -> Self {
        Self {
            service: Into::into(row.service),
            watched: row.watched,
            ctx: Into::into(row.ctx),
            coalesce_key: row.coalesce_key,
            progress_claim: row.progress_claim,
            watched_at_iso: row.watched_at_iso,
            attempts: row.attempts,
        }
    }
}

impl From<akaru_export::TrackerContext> for TrackerContext {
    fn from(row: akaru_export::TrackerContext) -> Self {
        Self {
            external: Into::into(row.external),
            anime: row.anime.map(Into::into),
            is_movie: row.is_movie,
            rating_key: ServerItemId::new(row.rating_key),
            library_global_key: row.library_global_key,
            season: row.season,
            episode_number: row.episode_number,
            anime_progress: row.anime_progress,
        }
    }
}

impl From<akaru_export::TrackerExternalIds> for TrackerExternalIds {
    fn from(row: akaru_export::TrackerExternalIds) -> Self {
        Self {
            imdb: row.imdb,
            tmdb: row.tmdb,
            tvdb: row.tvdb,
            anidb: row.anidb,
        }
    }
}

impl From<akaru_export::TrackerAnimeIds> for TrackerAnimeIds {
    fn from(row: akaru_export::TrackerAnimeIds) -> Self {
        Self {
            mal: row.mal,
            anilist: row.anilist,
            simkl: row.simkl,
        }
    }
}

impl From<akaru_export::SyncTarget> for SyncTarget {
    fn from(row: akaru_export::SyncTarget) -> Self {
        match row {
            akaru_export::SyncTarget::Show => Self::Show,
            akaru_export::SyncTarget::Season => Self::Season,
            akaru_export::SyncTarget::Collection => Self::Collection,
            akaru_export::SyncTarget::Playlist => Self::Playlist,
        }
    }
}

impl From<akaru_export::DownloadFilter> for DownloadFilter {
    fn from(row: akaru_export::DownloadFilter) -> Self {
        match row {
            akaru_export::DownloadFilter::Unwatched => Self::Unwatched,
            akaru_export::DownloadFilter::All => Self::All,
        }
    }
}

impl From<akaru_export::SyncRule> for SyncRule {
    fn from(row: akaru_export::SyncRule) -> Self {
        Self {
            id: row.id,
            profile_id: row.profile_id.map(ProfileId::new),
            server_id: ServerId::new(row.server_id),
            rating_key: ServerItemId::new(row.rating_key),
            global_key: row.global_key,
            target_type: Into::into(row.target_type),
            episode_count: row.episode_count,
            enabled: row.enabled,
            created_at: Timestamp::from_unix_millis(row.created_at),
            last_executed_at: row.last_executed_at.map(Timestamp::from_unix_millis),
            media_index: row.media_index,
            download_filter: Into::into(row.download_filter),
            include_specials: row.include_specials,
            download_links_initialized: row.download_links_initialized,
        }
    }
}

impl From<akaru_export::SyncRuleDownload> for SyncRuleDownload {
    fn from(row: akaru_export::SyncRuleDownload) -> Self {
        Self {
            sync_rule_id: row.sync_rule_id,
            profile_id: ProfileId::new(row.profile_id),
            download_global_key: row.download_global_key,
        }
    }
}

impl From<akaru_export::Download> for Download {
    fn from(row: akaru_export::Download) -> Self {
        Self {
            id: row.id,
            server_id: ServerId::new(row.server_id),
            client_scope_id: row.client_scope_id,
            rating_key: ServerItemId::new(row.rating_key),
            global_key: row.global_key,
            media_type: row.media_type,
            parent_rating_key: row.parent_rating_key.map(ServerItemId::new),
            grandparent_rating_key: row.grandparent_rating_key.map(ServerItemId::new),
            status: row.status,
            progress: row.progress,
            total_bytes: row.total_bytes,
            downloaded_bytes: row.downloaded_bytes,
            video_file_path: row.video_file_path,
            additional_part_paths: row.additional_part_paths,
            saf_root_uri: row.saf_root_uri,
            thumb_path: row.thumb_path,
            md5_tag: row.md5_tag,
            downloaded_at: row.downloaded_at.map(Timestamp::from_unix_millis),
            retry_count: row.retry_count,
            media_index: row.media_index,
            media_source_id: row.media_source_id,
            library_id: row.library_id,
            library_title: row.library_title,
        }
    }
}

impl From<akaru_export::DownloadOwner> for DownloadOwner {
    fn from(row: akaru_export::DownloadOwner) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            global_key: row.global_key,
            backend: row.backend.map(server_backend),
            client_scope_id: row.client_scope_id,
            created_at: Timestamp::from_unix_millis(row.created_at),
        }
    }
}

impl From<akaru_export::ThemeMode> for ThemeMode {
    fn from(row: akaru_export::ThemeMode) -> Self {
        match row {
            akaru_export::ThemeMode::System => Self::System,
            akaru_export::ThemeMode::Light => Self::Light,
            akaru_export::ThemeMode::Dark => Self::Dark,
            akaru_export::ThemeMode::Oled => Self::Oled,
            akaru_export::ThemeMode::Ember => Self::Ember,
            akaru_export::ThemeMode::Glacier => Self::Glacier,
            akaru_export::ThemeMode::Forest => Self::Forest,
            akaru_export::ThemeMode::Plum => Self::Plum,
            akaru_export::ThemeMode::Paper => Self::Paper,
            akaru_export::ThemeMode::Custom => Self::Custom,
        }
    }
}

impl From<akaru_export::Theme> for Theme {
    fn from(row: akaru_export::Theme) -> Self {
        Self {
            mode: Into::into(row.mode),
            custom_palette: row.custom_palette.map(Into::into),
        }
    }
}

impl From<akaru_export::Palette> for ThemePalette {
    fn from(row: akaru_export::Palette) -> Self {
        Self {
            bg: row.bg,
            surface: row.surface,
            outline: row.outline,
            text: row.text,
            text_muted: row.text_muted,
            accent: row.accent,
        }
    }
}

fn server_backend(backend: akaru_export::Backend) -> ServerBackend {
    match backend {
        akaru_export::Backend::Plex => ServerBackend::Plex,
        akaru_export::Backend::Jellyfin => ServerBackend::Jellyfin,
        akaru_export::Backend::Emby => ServerBackend::Emby,
    }
}
