use satra_types::{MediaDuration, ProfileId, ServerBackend, ServerId, ServerItemId, Timestamp};

use crate::records::{
    Connection, ConnectionKind, Download, DownloadFilter, DownloadOwner, HiddenLibrary,
    MediaBrowserAccount, OfflineAction, OfflineProgress, PlayHistory, PlayerPreferenceValue,
    PlexServer, Preference, PreferenceValue, ProfileConnection, ScopedPlayerPreference, SyncRule,
    SyncRuleDownload, SyncTarget, Theme, ThemeMode, ThemePalette, TrackerAnimeIds, TrackerContext,
    TrackerExternalIds, TrackerQueue, TrackerService, TrackerWrite,
};

impl From<satra_export::Connection> for Connection {
    fn from(row: satra_export::Connection) -> Self {
        Self {
            id: row.id,
            display_name: row.display_name,
            created_at: Timestamp::from_unix_millis(row.created_at),
            last_authenticated_at: row.last_authenticated_at.map(Timestamp::from_unix_millis),
            kind: Into::into(row.config),
        }
    }
}

impl From<satra_export::ConnectionConfig> for ConnectionKind {
    fn from(row: satra_export::ConnectionConfig) -> Self {
        match row {
            satra_export::ConnectionConfig::Plex {
                account_label,
                servers,
            } => Self::Plex {
                account_label,
                servers: servers.into_iter().map(Into::into).collect(),
            },
            satra_export::ConnectionConfig::Jellyfin(value) => Self::Jellyfin(value.into()),
            satra_export::ConnectionConfig::Emby(value) => Self::Emby(value.into()),
        }
    }
}

impl From<satra_export::PlexServer> for PlexServer {
    fn from(row: satra_export::PlexServer) -> Self {
        Self {
            machine_identifier: ServerId::new(row.machine_identifier),
            name: row.name,
            base_urls: row.base_urls,
        }
    }
}

impl From<satra_export::MediaBrowser> for MediaBrowserAccount {
    fn from(row: satra_export::MediaBrowser) -> Self {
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

impl From<satra_export::ProfileConnection> for ProfileConnection {
    fn from(row: satra_export::ProfileConnection) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            connection_id: row.connection_id,
            user_identifier: row.user_identifier,
            is_default: row.is_default,
            last_used_at: row.last_used_at.map(Timestamp::from_unix_millis),
        }
    }
}

impl From<satra_export::Setting> for Preference {
    fn from(row: satra_export::Setting) -> Self {
        Self {
            profile_id: row.profile_id.map(ProfileId::new),
            key: row.key,
            value: Into::into(row.value),
        }
    }
}

impl From<satra_export::PreferenceValue> for PreferenceValue {
    fn from(row: satra_export::PreferenceValue) -> Self {
        match row {
            satra_export::PreferenceValue::Bool(value) => Self::Bool(value),
            satra_export::PreferenceValue::Int(value) => Self::Int(value),
            satra_export::PreferenceValue::Double(value) => Self::Double(value),
            satra_export::PreferenceValue::String(value) => Self::String(value),
            satra_export::PreferenceValue::StringList(value) => Self::StringList(value),
        }
    }
}

impl From<satra_export::HiddenLibrary> for HiddenLibrary {
    fn from(row: satra_export::HiddenLibrary) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            library_global_key: row.library_global_key,
        }
    }
}

impl From<satra_export::ScopedPlayerPreference> for ScopedPlayerPreference {
    fn from(row: satra_export::ScopedPlayerPreference) -> Self {
        Self {
            profile_id: None,
            scope_key: row.scope_key,
            updated_at: Timestamp::from_unix_millis(row.updated_at),
            value: Into::into(row.value),
        }
    }
}

impl From<satra_export::ScopedValue> for PlayerPreferenceValue {
    fn from(row: satra_export::ScopedValue) -> Self {
        match row {
            satra_export::ScopedValue::PlaybackSpeed(value) => Self::PlaybackSpeed(value),
            satra_export::ScopedValue::ShaderPreset(value) => Self::ShaderPreset(value),
            satra_export::ScopedValue::BoxFitMode(value) => Self::BoxFitMode(value),
            satra_export::ScopedValue::VideoZoom(value) => Self::VideoZoom(value),
            satra_export::ScopedValue::AudioSyncOffset(value) => Self::AudioSyncOffset(value),
            satra_export::ScopedValue::SubtitleSyncOffset(value) => Self::SubtitleSyncOffset(value),
        }
    }
}

impl From<satra_export::PlayHistory> for PlayHistory {
    fn from(row: satra_export::PlayHistory) -> Self {
        Self {
            global_key: row.global_key,
            played_at: Timestamp::from_unix_millis(row.played_at),
        }
    }
}

impl From<satra_export::OfflineAction> for OfflineAction {
    fn from(row: satra_export::OfflineAction) -> Self {
        match row {
            satra_export::OfflineAction::Progress => Self::Progress,
            satra_export::OfflineAction::Watched => Self::Watched,
            satra_export::OfflineAction::Unwatched => Self::Unwatched,
        }
    }
}

impl From<satra_export::OfflineProgress> for OfflineProgress {
    fn from(row: satra_export::OfflineProgress) -> Self {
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

impl From<satra_export::TrackerQueue> for TrackerQueue {
    fn from(row: satra_export::TrackerQueue) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            items: row.items.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<satra_export::TrackerService> for TrackerService {
    fn from(row: satra_export::TrackerService) -> Self {
        match row {
            satra_export::TrackerService::Mal => Self::Mal,
            satra_export::TrackerService::Anilist => Self::Anilist,
            satra_export::TrackerService::Simkl => Self::Simkl,
            satra_export::TrackerService::Trakt => Self::Trakt,
            satra_export::TrackerService::Mdblist => Self::Mdblist,
        }
    }
}

impl From<satra_export::TrackerWrite> for TrackerWrite {
    fn from(row: satra_export::TrackerWrite) -> Self {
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

impl From<satra_export::TrackerContext> for TrackerContext {
    fn from(row: satra_export::TrackerContext) -> Self {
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

impl From<satra_export::TrackerExternalIds> for TrackerExternalIds {
    fn from(row: satra_export::TrackerExternalIds) -> Self {
        Self {
            imdb: row.imdb,
            tmdb: row.tmdb,
            tvdb: row.tvdb,
            anidb: row.anidb,
        }
    }
}

impl From<satra_export::TrackerAnimeIds> for TrackerAnimeIds {
    fn from(row: satra_export::TrackerAnimeIds) -> Self {
        Self {
            mal: row.mal,
            anilist: row.anilist,
            simkl: row.simkl,
        }
    }
}

impl From<satra_export::SyncTarget> for SyncTarget {
    fn from(row: satra_export::SyncTarget) -> Self {
        match row {
            satra_export::SyncTarget::Show => Self::Show,
            satra_export::SyncTarget::Season => Self::Season,
            satra_export::SyncTarget::Collection => Self::Collection,
            satra_export::SyncTarget::Playlist => Self::Playlist,
        }
    }
}

impl From<satra_export::DownloadFilter> for DownloadFilter {
    fn from(row: satra_export::DownloadFilter) -> Self {
        match row {
            satra_export::DownloadFilter::Unwatched => Self::Unwatched,
            satra_export::DownloadFilter::All => Self::All,
        }
    }
}

impl From<satra_export::SyncRule> for SyncRule {
    fn from(row: satra_export::SyncRule) -> Self {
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

impl From<satra_export::SyncRuleDownload> for SyncRuleDownload {
    fn from(row: satra_export::SyncRuleDownload) -> Self {
        Self {
            sync_rule_id: row.sync_rule_id,
            profile_id: ProfileId::new(row.profile_id),
            download_global_key: row.download_global_key,
        }
    }
}

impl From<satra_export::Download> for Download {
    fn from(row: satra_export::Download) -> Self {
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

impl From<satra_export::DownloadOwner> for DownloadOwner {
    fn from(row: satra_export::DownloadOwner) -> Self {
        Self {
            profile_id: ProfileId::new(row.profile_id),
            global_key: row.global_key,
            backend: row.backend.map(server_backend),
            client_scope_id: row.client_scope_id,
            created_at: Timestamp::from_unix_millis(row.created_at),
        }
    }
}

impl From<satra_export::ThemeMode> for ThemeMode {
    fn from(row: satra_export::ThemeMode) -> Self {
        match row {
            satra_export::ThemeMode::System => Self::System,
            satra_export::ThemeMode::Light => Self::Light,
            satra_export::ThemeMode::Dark => Self::Dark,
            satra_export::ThemeMode::Oled => Self::Oled,
            satra_export::ThemeMode::Ember => Self::Ember,
            satra_export::ThemeMode::Glacier => Self::Glacier,
            satra_export::ThemeMode::Forest => Self::Forest,
            satra_export::ThemeMode::Plum => Self::Plum,
            satra_export::ThemeMode::Paper => Self::Paper,
            satra_export::ThemeMode::Custom => Self::Custom,
        }
    }
}

impl From<satra_export::Theme> for Theme {
    fn from(row: satra_export::Theme) -> Self {
        Self {
            mode: Into::into(row.mode),
            custom_palette: row.custom_palette.map(Into::into),
        }
    }
}

impl From<satra_export::Palette> for ThemePalette {
    fn from(row: satra_export::Palette) -> Self {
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

fn server_backend(backend: satra_export::Backend) -> ServerBackend {
    match backend {
        satra_export::Backend::Plex => ServerBackend::Plex,
        satra_export::Backend::Jellyfin => ServerBackend::Jellyfin,
        satra_export::Backend::Emby => ServerBackend::Emby,
    }
}
