use akaru_types::{LibraryId, ServerItemId, Timestamp, VersionId};
use async_trait::async_trait;
use tokio::sync::broadcast;
use url::Url;

use crate::{
    BrowseQuery, EditableMetadata, ExternalLookup, FetchResponse, Filters, GuideRange, Health, Hub,
    IdLinks, Item, Library, LibraryChange, LiveStream, MatchQuery, MediaKind, MediaPart,
    MetadataImageKind, Page, PageRequest, Playback, PlaybackHistory, PlaybackRequest,
    PlaybackUpdate, PreviewIndex, RecordingEdits, RecordingMode, RecordingRule, RecordingTemplate,
    SearchQuery, ServerArtworkOption, ServerError, ServerMatch, ServerProfile, ServerResult,
    TrackPreferences, TvChannel, TvProgramme, TvRecording,
};

#[async_trait]
pub trait Browse: Send + Sync {
    async fn libraries(&self) -> ServerResult<Vec<Library>>;
    async fn item(&self, id: &ServerItemId) -> ServerResult<Option<Item>>;
    async fn library_items(&self, id: &LibraryId, query: &BrowseQuery) -> ServerResult<Page<Item>>;
    async fn children(&self, id: &ServerItemId, page: PageRequest) -> ServerResult<Page<Item>>;
    async fn folders(&self, id: &LibraryId, page: PageRequest) -> ServerResult<Page<Item>>;
    async fn filters(&self, id: &LibraryId, kind: MediaKind) -> ServerResult<Filters>;

    async fn library_inventory(
        &self,
        _id: &LibraryId,
        _kind: MediaKind,
    ) -> ServerResult<crate::LibraryInventory> {
        Err(ServerError::Unsupported {
            feature: "library inventory",
        })
    }

    async fn playlists(&self, _page: PageRequest) -> ServerResult<Page<Item>> {
        Err(ServerError::Unsupported {
            feature: "playlists",
        })
    }

    async fn playlist_items(
        &self,
        _id: &ServerItemId,
        _page: PageRequest,
    ) -> ServerResult<Page<Item>> {
        Err(ServerError::Unsupported {
            feature: "playlist items",
        })
    }
}

#[async_trait]
pub trait Search: Send + Sync {
    async fn search_items(&self, query: &SearchQuery) -> ServerResult<Vec<Item>>;
    async fn search_people(&self, query: &SearchQuery) -> ServerResult<Vec<Item>>;
}

#[async_trait]
pub trait Hubs: Send + Sync {
    async fn hubs(&self, library: Option<&LibraryId>, limit: u32) -> ServerResult<Vec<Hub>>;
    async fn related(&self, item: &ServerItemId, limit: u32) -> ServerResult<Vec<Hub>>;
}

#[async_trait]
pub trait WatchState: Send + Sync {
    async fn set_watched(&self, item: &ServerItemId, watched: bool) -> ServerResult<()>;
    async fn save_progress(&self, update: &PlaybackUpdate) -> ServerResult<()>;
    async fn rate(&self, item: &ServerItemId, rating: Option<u8>) -> ServerResult<()>;
    async fn set_favorite(&self, item: &ServerItemId, favorite: bool) -> ServerResult<()>;
    async fn remove_from_continue_watching(&self, item: &ServerItemId) -> ServerResult<()>;
}

#[derive(Clone, Debug)]
pub struct AvailableEdition {
    pub movie: Option<(IdLinks, std::time::Duration)>,
    pub version: Option<akaru_types::VersionId>,
    pub library: Option<LibraryId>,
    pub audio: Vec<String>,
    pub height: Option<u32>,
}

#[derive(Clone)]
pub struct LocalTrailer {
    pub item: ServerItemId,
    pub title: String,
    pub part: MediaPart,
}

impl LocalTrailer {
    pub fn display_title(value: Option<&str>) -> String {
        value
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 240
                    && !s.contains(['/', '\\', '?', '=', '&'])
                    && !s.chars().any(char::is_control)
            })
            .unwrap_or("Trailer")
            .to_owned()
    }
}

#[async_trait]
pub trait PlaybackInit: Send + Sync {
    async fn local_trailers(&self, _parent: &ServerItemId) -> ServerResult<Vec<LocalTrailer>> {
        Ok(Vec::new())
    }

    async fn available_editions(
        &self,
        _item: &ServerItemId,
    ) -> ServerResult<Vec<AvailableEdition>> {
        Ok(Vec::new())
    }

    async fn initialize(&self, request: &PlaybackRequest) -> ServerResult<Playback>;
}

#[async_trait]
pub trait PlaybackReport: Send + Sync {
    async fn watched_threshold_percent(&self) -> Option<u8> {
        None
    }

    async fn report(&self, update: &PlaybackUpdate) -> ServerResult<()>;

    async fn report_offline(
        &self,
        update: &PlaybackUpdate,
        _recorded_at: Timestamp,
    ) -> ServerResult<()> {
        self.report(update).await
    }
}

#[async_trait]
pub trait ExternalIds: Send + Sync {
    async fn ids_for(&self, item: &ServerItemId) -> ServerResult<Option<IdLinks>>;
    async fn find_matches(&self, lookup: &ExternalLookup<'_>) -> ServerResult<Vec<Item>>;
    async fn find_by_ids(
        &self,
        ids: &IdLinks,
        kind: MediaKind,
        title: Option<&str>,
    ) -> ServerResult<Vec<Item>> {
        self.find_matches(&ExternalLookup {
            ids,
            kind,
            titles: title.as_slice(),
            year: None,
            plex_guid: None,
            season: None,
        })
        .await
    }
}

#[async_trait]
pub trait LibraryEvents: Send + Sync {
    fn subscribe(&self) -> broadcast::Receiver<LibraryChange>;
    async fn listen(&self) -> ServerResult<()>;
}

#[async_trait]
pub trait Playlists: Send + Sync {
    async fn create(&self, title: &str, items: &[ServerItemId]) -> ServerResult<ServerItemId>;
    async fn replace_items(&self, list: &ServerItemId, items: &[ServerItemId]) -> ServerResult<()>;
    async fn delete(&self, list: &ServerItemId) -> ServerResult<()>;
}

#[async_trait]
pub trait Collections: Send + Sync {
    async fn create(
        &self,
        library: &LibraryId,
        title: &str,
        items: &[ServerItemId],
    ) -> ServerResult<ServerItemId>;
    async fn replace_items(
        &self,
        collection: &ServerItemId,
        items: &[ServerItemId],
    ) -> ServerResult<()>;
    async fn delete(&self, collection: &ServerItemId) -> ServerResult<()>;
}

#[async_trait]
pub trait MetadataEdit: Send + Sync {
    async fn editable(&self, item: &ServerItemId) -> ServerResult<Option<EditableMetadata>>;
    async fn artwork_options(
        &self,
        _item: &ServerItemId,
        _kind: MetadataImageKind,
    ) -> ServerResult<Vec<ServerArtworkOption>> {
        Ok(Vec::new())
    }
    async fn save_metadata(
        &self,
        item: &ServerItemId,
        before: &EditableMetadata,
        after: &EditableMetadata,
    ) -> ServerResult<()>;
    async fn matches(
        &self,
        item: &ServerItemId,
        query: &MatchQuery,
    ) -> ServerResult<Vec<ServerMatch>>;
    async fn apply_match(&self, item: &ServerItemId, choice: &ServerMatch) -> ServerResult<()>;
    async fn refresh_metadata(&self, item: &ServerItemId) -> ServerResult<()>;
}

#[async_trait]
pub trait DownloadResolve: Send + Sync {
    async fn resolve(
        &self,
        item: &ServerItemId,
        version: Option<&VersionId>,
    ) -> ServerResult<Vec<MediaPart>>;
}

pub trait Books: Send + Sync {
    fn book_url(&self, item: &ServerItemId) -> ServerResult<Url>;
}

#[async_trait]
pub trait LiveTv: Send + Sync {
    async fn channels(&self) -> ServerResult<Vec<TvChannel>>;
    async fn guide(
        &self,
        channels: &[TvChannel],
        range: GuideRange,
    ) -> ServerResult<Vec<TvProgramme>>;
    async fn tune(&self, channel: &ServerItemId) -> ServerResult<LiveStream>;
}

#[async_trait]
pub trait Dvr: Send + Sync {
    async fn recordings(&self) -> ServerResult<Vec<TvRecording>>;
    async fn rules(&self) -> ServerResult<Vec<RecordingRule>>;
    async fn recording_options(
        &self,
        programme: &TvProgramme,
    ) -> ServerResult<Vec<RecordingTemplate>>;
    async fn record(
        &self,
        programme: &TvProgramme,
        mode: RecordingMode,
        edits: &RecordingEdits,
    ) -> ServerResult<()>;
    async fn update_rule(&self, rule: &ServerItemId, edits: &RecordingEdits) -> ServerResult<()>;
    async fn remove_rule(&self, rule: &ServerItemId) -> ServerResult<()>;
    async fn cancel_recording(&self, recording: &ServerItemId) -> ServerResult<()>;
    async fn delete_recording(&self, recording: &ServerItemId) -> ServerResult<()>;
}

#[async_trait]
pub trait Music: Send + Sync {
    async fn albums(&self, artist: &ServerItemId) -> ServerResult<Vec<Item>>;
    async fn tracks(&self, album: &ServerItemId) -> ServerResult<Vec<Item>>;
    async fn artist_tracks(
        &self,
        artist: &ServerItemId,
        limit: Option<u32>,
    ) -> ServerResult<Vec<Item>>;
    async fn music_playlists(&self, page: PageRequest) -> ServerResult<Page<Item>>;
    async fn music_playlist(&self, id: &ServerItemId) -> ServerResult<Option<Item>>;
    async fn lyrics(&self, track: &ServerItemId) -> ServerResult<Option<String>>;
    async fn instant_mix(&self, item: &ServerItemId) -> ServerResult<Vec<Item>>;
}

#[async_trait]
pub trait SeekPreviews: Send + Sync {
    async fn seek_previews(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<PreviewIndex>>;
    async fn original_file(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<Url>>;
}

#[async_trait]
pub trait AccountPrefs: Send + Sync {
    async fn track_preferences(&self) -> ServerResult<TrackPreferences>;
    async fn set_track_preferences(&self, preferences: &TrackPreferences) -> ServerResult<()>;
}

macro_rules! capabilities {
    ($($method:ident => $capability:ident),* $(,)?) => {
        #[async_trait]
        pub trait Source: Send + Sync {
            fn profile(&self) -> &ServerProfile;
            fn endpoint(&self) -> Option<Url> { None }
            async fn check_health(&self) -> Option<Health> { None }

            fn stream_headers(&self, _url: &Url) -> ServerResult<Vec<(String, String)>> {
                Err(ServerError::Unsupported { feature: "authenticated streams" })
            }
            fn playback_headers(
                &self, url: &Url, _play_session: Option<&str>,
            ) -> ServerResult<Vec<(String, String)>> {
                self.stream_headers(url)
            }
            fn artwork_url(&self, _path: &str) -> ServerResult<Url> {
                Err(ServerError::Unsupported { feature: "artwork" })
            }
            async fn fetch_artwork(
                &self, _path: &str, _width: u32, _height: u32, _cover: bool,
            ) -> ServerResult<FetchResponse> {
                Err(ServerError::Unsupported { feature: "artwork" })
            }

            $(fn $method(&self) -> Option<&dyn $capability> { None })*
        }
    };
}

capabilities!(
    browse => Browse,
    search => Search,
    hubs => Hubs,
    watch_state => WatchState,
    playback_history => PlaybackHistory,
    playlists => Playlists,
    collections => Collections,
    metadata_edit => MetadataEdit,
    playback_init => PlaybackInit,
    playback_report => PlaybackReport,
    download_resolve => DownloadResolve,
    books => Books,
    external_ids => ExternalIds,
    live_tv => LiveTv,
    dvr => Dvr,
    music => Music,
    account_prefs => AccountPrefs,
    library_events => LibraryEvents,
    seek_previews => SeekPreviews,
);
