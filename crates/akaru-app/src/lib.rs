mod actions;
mod activity;
mod availability;
pub use availability::AvailabilityAlert;
mod anilist;
pub mod autodl;
mod binge;
mod calendar;
mod catalog;
mod catalog_graph;
mod connected_stats;
mod context;
mod inventory;
pub use akaru_plex::DiscoverHub as PlexDiscoverHub;
pub use akaru_servers::LibraryInventory;
mod continuity;
mod downloads;
pub mod extensions;
pub mod link;
mod little_data;
pub mod live_tv;
mod local_library;
mod media;
mod media_api;
#[cfg(test)]
mod media_tests;
mod music;
mod playback;
mod playback_recovery;
pub use playback_recovery::CopyRetry;
mod card_preferences;
mod playback_tracking;
mod playlists;
mod presence;
mod reading;
mod reminders;
mod resting;
mod routes;
mod search;
mod search_memory;
mod season_metadata;
pub mod seerr;
mod server_anime;
mod server_catalog;
mod settings_transfer;
mod shader_preferences;
mod small_window;
mod source_accounts;
#[cfg(feature = "stand-in")]
mod stand_in;
mod startup;
pub mod streaming;
mod title_metadata;
pub use card_preferences::{CardPreferences, SavedCardKey};
mod today;
mod tracking;
mod trailers;
mod tts;
pub use trailers::Trailer;
mod units;
mod views;
mod watch_order;
mod web_video;
use std::{path::PathBuf, sync::Arc};

pub use actions::{ActionError, ActionOutcome, ActionUnavailable, ItemAction, MediaAction};
pub use activity::{ActivityCategory, ActivityStats, PlaybackUsage, WatchView};
pub use akaru_calendar::{
    CalendarEntry, CalendarError, CalendarSourceKind, DEFAULT_FEED_TTL, DubEndpoints, PopularKind,
    PopularRelease, PopularSchedule, ReleaseFilter, ReleaseFlags, ReleaseKind, TimeRange,
    merge_and_filter,
};
#[cfg(target_os = "android")]
pub use akaru_core::keep_data_in;
use akaru_core::{
    AppScope, ProfileSession, ViewScope, bridge::FirstLaunchImport, diagnostics::Diagnostics,
};
pub use akaru_core::{
    DataDirectoryError, DomainEvent, MAX_AVATAR_BYTES, Profile, ProfileError, ProfilePin,
    ProfileSettings, ScopeClosed, StartError, cache_directory, data_directory, pictures_directory,
    records::{DownloadFilter, SeriesTracks, SyncTarget, TitleShaderPreferences, TrackSignature},
    runtime_directory, settings,
};
pub use akaru_device::{Condition, Device, Preloading};
pub use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, BestSourceCandidate, Checksum, DownloadEngine,
    DownloadEngineError, DownloadErrorClass, DownloadEvent, DownloadItemMetadata, DownloadJob,
    DownloadMediaKind, DownloadProgress, DownloadState, EngineSettings, EnqueueOutcome,
    EnqueueRequest, FileSetEntry, FileSetPayload, HlsVariantPolicy, HlsVodPayload, HttpFilePayload,
    HttpPartPayload, HttpSource, LocalAttachment, LocalCopy, MobileData, OfflineOpAction,
    OfflineOpScope, OfflineProgressOp, Payload, QueueHaltReason, SourceKind, SourcePreferenceTier,
    SyncRuleRecord, Traffic, WaitReason,
};
pub use akaru_images::{CachedImage, ImageError, ImageFit, ImageSize};
pub use akaru_library::{
    Assignment, Candidate, CandidateFormat, EpisodeSpan, FileState, HintSource, InboxItem,
    LibraryEvent, LibraryRoot, LibraryRootId, LocalFile, ReviewReason, ScanMode, ScoredCandidate,
    UnmatchedReason,
};
pub use akaru_metadata::{AnimeQuery, LoadPolicy, LookupProvider};
use akaru_metadata::{DEFAULT_TTL, MetadataPipeline};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub use akaru_secrets::DesktopSecretStore;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub use akaru_secrets::DeviceSecretStore;
pub use akaru_secrets::{MemorySecretStore, SecretError, SecretId, SecretStore, SecretValue};
pub use akaru_servers::{EndpointError, PlayMethod, PreviewIndex, ServerError, TileSheets};
pub use akaru_types::{
    AniListId, ArtworkSet, Availability, CreditlessKind, CustomItemId, DebridItemRef,
    DebridProvider, EpisodeRef, ExtensionId, HubId, ImdbId, LibraryId, LinkDeviceId, LocalFileId,
    MediaDuration, OnlineEpisodeRef, PeerFileRef, PersonKey, PluginId, PluginPageId, ProfileId,
    SeasonMetadata, ServerBackend, ServerId, ServerItemId, SpecialCode, Timestamp, TitleKey,
    TitleKind, TmdbKey, TmdbKind, TorrentCandidateId, VersionId,
};
pub use akaru_web_video::{
    WebChoice, WebLink, WebList, WebPick, WebQuality, WebSubtitle, WebVideo, WebVideoError,
    WebVideoFound,
};
pub use anilist::*;
pub use binge::{BingeCountdown, NextAction, QueueItem, ResolvedNext, automatic_skip, skip_target};
pub use calendar::{
    CalendarPreferences, CalendarSnapshot, ResolvedCalendarEntry, SchedulePart, WeekStart,
};
pub use catalog::{
    Card, CatalogRail, CollectionStatus, CollectionView, EpisodeCard, HomeView, LibraryQuery,
    LibrarySort, Progress, RailKind, SeriesEpisode, SpotlightView, TitleView, Viewport,
};
pub use catalog_graph::{CatalogError, CatalogPlayback, CopyLocation, EpisodeCopy, SourcePin};
pub use connected_stats::{
    ConnectedHistory, HistoryChart, HistoryChartKind, HistoryMetric, HistoryPoint, HistoryProvider,
    stats_duration,
};
pub use context::ProfilePreferenceError;
pub use continuity::{Continuity, ContinuityError, EpisodeWatchState, ResumePoint};
pub use downloads::{
    DebridDownloadRequest, DownloadError, FileSetDownloadFile, FileSetDownloadRequest,
    OnlineStreamDownloadRequest, OnlineSubtitleSpec, SavedEpisode, SyncReport, SyncRulesReport,
    format_download_state, trip,
};
pub use local_library::{
    InboxGroup, LibraryIssue, LocalLibraryError, MatchDecision, MatchInboxSnapshot, ScanProgress,
    ScanSummary,
};
pub use media::{
    ConnectionStatus, MediaBrowserKind, MediaError, ServerResource, ServerSummary, SignInId,
    SignInState,
};
pub use music::{
    LyricLine, Lyrics, MusicDetail, MusicHome, MusicItem, MusicKind, MusicQueue, MusicTab,
    RepeatMode,
};
pub use playback::{
    PlayLinkError, PlayOptions, PlaybackCue, PlaybackEvent, PlaybackPart, PlaybackProgress,
    PlaybackSession, PlaybackSource, PlaybackSubtitle, RequestHeader,
};
pub use playback_tracking::{PlaybackIdentity, TrackingPlayback};
pub use playlists::ServerPlaylist;
pub use presence::{PresenceMedia, PresencePreferences, PrivateMedia};
pub use reading::*;
pub use reminders::{EpisodeReminders, Reminder};
pub use routes::*;
pub use search::{
    ActiveFilter, AdultChoice, BrowseSearchHit, BrowseSearchPage, Country, FILTERS, FilterId,
    FilterOption, FilterSpec, FilterView, HitIdentity, LibraryChoice, ListChoice, ReleaseFormat,
    ReleaseSeason, ReleaseStatus, SearchArea, SearchConditions, SearchError, SearchFacets,
    SearchFailure, SearchGroup, SearchHit, SearchResponse, SearchScope, SearchShelf, SearchSkip,
    SearchSlot, SearchSort, SearchSource, SearchSourceError, SearchTitleError, SentencePart,
    SlotAnswer, SourceMaterial, Span, SpanView, Stage, StageHit, StageShelf, TitleCharacter,
    TitlePresentation, Wish, Wishes, arrange,
};
pub use search_memory::{SavedSearch, SearchMemory};
pub use server_catalog::{
    ServerLibrary, ServerLibraryKind, ServerLibraryQuery, ServerLibrarySort, ServerSeason,
    ServerTitleView,
};
pub use settings_transfer::SettingsTransferError;
pub use small_window::SmallWindowPreferences;
pub use source_accounts::SourceAccountsError;
pub use startup::{StartupError, StartupOptions};
pub use title_metadata::{
    MatchCandidate, MatchProvider, MetadataArtworkOption, MetadataEditError, MetadataEditor,
    MetadataFields, MetadataImageKind, MetadataMenu, MetadataOverride, MetadataTarget,
};
pub use today::{
    HomeLibrary, HomePageLayout, HomeSection, HomeSectionItem, PlaybackPreferences, ShelfPick,
    SmartShelf, TodayItem, TodayLayout, TodayRow,
};
pub use tracking::{
    DeviceAuthorization, DevicePoll, MalAuthorization, MalListEntry, MalListPatch, MalListStatus,
    MediaIds, MediaTarget, OAuthTokens, TrackerConnection, TrackerService, TrackerSettings,
    TrackingError, TrackingProfile, TrackingSettings,
};
pub use tts::{
    SpeechPlayback, SpeechStream, SpeechWav, TtsAdvanced, TtsDevice, TtsHost, TtsModelView,
    TtsPronunciations, TtsRuntime, TtsServiceError, TtsSettings,
};
pub use units::{count_text, size_text};
pub use views::{Subscription, Vector, VectorDiff, View, ViewSubscription, ViewUpdate};
pub use watch_order::{LibrarySpan, ListProgress, WatchEntry, WatchOrder, WatchState};
pub use web_video::{WebPlayback, web_video_download_key};

use crate::{
    catalog::Catalog,
    local_library::LocalLibrary,
    media::{Media, MediaOptions},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartConfig {
    pub database_path: PathBuf,
    pub synthetic_catalog: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteProfileError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("the accounts of the profile could not be forgotten")]
    Accounts(#[from] SourceAccountsError),
}

pub struct App {
    scope: AppScope,
    device: Device,
    local: LocalLibrary,
    downloads: Arc<DownloadEngine>,
    diagnostics: Option<Diagnostics>,
    bridge_import: Option<FirstLaunchImport>,
    metadata_online: bool,
    catalog: Catalog,
    media: Option<Arc<Media>>,
    synthetic_catalog: bool,
    profile_switch: tokio::sync::Mutex<()>,
    tracking: Arc<tracking::TrackingHub>,
    play_queues: binge::PlayQueues,
    streaming: streaming::StreamingState,
    extensions: extensions::ExtensionStore,
    seerr: Arc<seerr::SeerrHub>,
    autodl: autodl::AutoDownloader,
    link: link::LinkHub,
    reading: reading::Reading,
    lookups: title_metadata::Lookups,
    web_videos: web_video::Cache,
    tts: Arc<tts::ReadAloud>,
}

struct Foundation {
    scope: AppScope,
    device: Device,
    secrets: Arc<dyn SecretStore>,
    local: LocalLibrary,
    downloads: Arc<DownloadEngine>,
    tracking: Arc<tracking::TrackingHub>,
    media: Option<Arc<Media>>,
    synthetic: bool,
}

impl App {
    pub async fn start(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, StartError> {
        Self::start_internal(config, secrets, MediaOptions::default()).await
    }

    pub async fn start_with_downloads(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        downloads_root: Option<PathBuf>,
        address_policy: akaru_net::AddressPolicy,
    ) -> Result<Self, StartError> {
        let scope = AppScope::open(config.database_path.clone(), secrets.clone()).await?;
        let local = empty_local_library(&scope);

        Self::from_scope_with_downloads(
            scope,
            config,
            secrets,
            MediaOptions::default(),
            local,
            downloads_root,
            address_policy,
        )
    }

    async fn start_internal(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        options: MediaOptions,
    ) -> Result<Self, StartError> {
        let scope = AppScope::open(config.database_path.clone(), secrets.clone()).await?;
        let local = empty_local_library(&scope);

        Self::from_scope(scope, config, secrets, options, local)
    }

    fn from_scope(
        scope: AppScope,
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        options: MediaOptions,
        local: LocalLibrary,
    ) -> Result<Self, StartError> {
        let root = Some(downloads_root(&config));

        Self::from_scope_with_downloads(
            scope,
            config,
            secrets,
            options,
            local,
            root,
            akaru_net::AddressPolicy::AllowPrivate,
        )
    }

    fn from_scope_with_downloads(
        scope: AppScope,
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        options: MediaOptions,
        local: LocalLibrary,
        downloads_root: Option<PathBuf>,
        address_policy: akaru_net::AddressPolicy,
    ) -> Result<Self, StartError> {
        let tracking = Arc::new(tracking::TrackingHub::new(
            scope.store(),
            secrets.clone(),
            config.synthetic_catalog,
            options.device.clone(),
        ));

        *tracking.index.write() = local.mappings.clone();

        let _watching = scope.spawn(options.device.clone().notice_absence());

        let device = options.device.clone();
        let downloads = open_downloads(&scope, downloads_root, address_policy, &device)?;
        let media = Media::new(
            scope.store(),
            secrets.clone(),
            config.database_path,
            options,
            scope.event_sink(),
            tracking.clone(),
            downloads.clone(),
        );

        downloads.set_credentials(Arc::new(downloads::ServerCredentials::new(Arc::downgrade(
            &media,
        ))));

        let profile = scope.current_profile();

        if let Some(active) = &profile {
            local.activate(active.clone());
        }

        tracking.activate(profile.clone());

        let _profile = media.activate(profile);

        let app = Self::assemble(Foundation {
            scope,
            device,
            secrets,
            local,
            downloads,
            tracking,
            media: Some(media),
            synthetic: config.synthetic_catalog,
        });

        app.streaming
            .torrents
            .tidy_after_the_start(&app.scope, app.streamed_torrents());

        Ok(app)
    }

    pub fn synthetic() -> Result<Self, StartError> {
        let secrets = Arc::new(MemorySecretStore::default());
        let scope = AppScope::in_memory(secrets.clone())?;
        let downloads_root = std::env::temp_dir().join("akaru-synthetic-downloads");

        let downloads = open_downloads(
            &scope,
            Some(downloads_root),
            akaru_net::AddressPolicy::AllowPrivate,
            &Device::default(),
        )?;
        let tracking = Arc::new(tracking::TrackingHub::new(
            scope.store(),
            secrets.clone(),
            true,
            Device::default(),
        ));
        let local = empty_local_library(&scope);

        Ok(Self::assemble(Foundation {
            scope,
            device: Device::default(),
            secrets,
            local,
            downloads,
            tracking,
            media: None,
            synthetic: true,
        }))
    }

    fn assemble(foundation: Foundation) -> Self {
        let Foundation {
            scope,
            device,
            secrets,
            local,
            downloads,
            tracking,
            media,
            synthetic,
        } = foundation;
        let store = scope.store();

        Self {
            local,
            downloads,
            diagnostics: None,
            bridge_import: None,
            metadata_online: false,
            catalog: Catalog::new(synthetic),
            media,
            synthetic_catalog: synthetic,
            profile_switch: tokio::sync::Mutex::new(()),
            tracking,
            play_queues: binge::PlayQueues::default(),
            streaming: streaming::StreamingState::new(secrets.clone(), &device),
            extensions: extensions::ExtensionStore::new(store.clone(), secrets.clone()),
            seerr: Arc::new(seerr::SeerrHub::new(store, secrets.clone())),
            autodl: autodl::AutoDownloader::default(),
            link: link::LinkHub::new(secrets),
            reading: reading::Reading::new(),
            lookups: title_metadata::Lookups::default(),
            web_videos: web_video::Cache::default(),
            tts: Arc::default(),
            device,
            scope,
        }
    }

    pub fn home(&self) -> HomeView {
        if !self.synthetic_catalog
            && let Ok((media, profile)) = self.media_profile()
        {
            let view = profile.home_view();
            let hero = view.hero.clone();
            let rails = view.rails.clone();
            let owner = profile.clone();

            let _task = profile.scope.spawn(async move {
                let _ = owner.fill_home(&media, None, hero, rails).await;
            });

            return view;
        }

        let profile = self.scope.current_profile();
        let hero = self.collection(
            self.catalog
                .rail(RailKind::Trending)
                .into_iter()
                .take(6)
                .collect(),
            6,
            &profile,
        );
        let continue_watching =
            self.collection(self.catalog.rail(RailKind::ContinueWatching), 24, &profile);
        let trending = self.collection(self.catalog.rail(RailKind::Trending), 24, &profile);
        let aired_recently = View::new(self.view_scope(&profile), self.catalog.recent_episodes());

        let rails = [
            (
                RailKind::ContinueWatching,
                "Continue watching",
                continue_watching.clone(),
            ),
            (RailKind::Trending, "Trending now", trending.clone()),
            (
                RailKind::NewThisSeason,
                "Best this season",
                self.collection(self.catalog.rail(RailKind::NewThisSeason), 24, &profile),
            ),
            (
                RailKind::Movies,
                "Trending movies",
                self.collection(self.catalog.rail(RailKind::Movies), 24, &profile),
            ),
        ]
        .into_iter()
        .map(|(kind, title, cards)| CatalogRail {
            kind,
            title: title.into(),
            cards,
        })
        .collect();
        let layout = profile
            .as_ref()
            .map_or_else(Default::default, |session| session.settings().home);

        HomeView {
            hero,
            continue_watching,
            trending,
            aired_recently,
            rails,
            genres: self.catalog.genres(),
            layout,
        }
    }

    pub fn continue_watching(&self, kind: Option<TitleKind>) -> CollectionView {
        if !self.synthetic_catalog
            && let Ok((media, profile)) = self.media_profile()
        {
            let view =
                CollectionView::server(profile.scope.child(), Vec::new(), profile.profile.clone());
            let collection = view.clone();
            let owner = profile.clone();
            let mappings = self.local.mappings.clone();

            let _task = profile.scope.spawn(async move {
                if let Ok(cards) = owner
                    .shelf_continue(&media, kind, mappings.as_deref())
                    .await
                {
                    collection.replace(cards);
                }
            });

            return view;
        }

        let profile = self.scope.current_profile();
        let cards = self
            .catalog
            .rail(RailKind::ContinueWatching)
            .into_iter()
            .filter(|card| kind.is_none_or(|kind| card.kind == kind))
            .collect();

        self.collection(cards, 24, &profile)
    }

    pub fn library(&self, query: LibraryQuery) -> CollectionView {
        let profile = self.scope.current_profile();
        let page_size = query.page_size.unwrap_or(48);

        let cards = if self.synthetic_catalog {
            self.catalog.query(&query)
        } else {
            self.graph_cards(&query)
        };

        self.collection(cards, page_size, &profile)
    }

    pub fn local_library_cover_candidates(
        &self,
        query: &LibraryQuery,
        seed: u64,
    ) -> (Vec<Card>, usize) {
        let cards = if self.synthetic_catalog {
            self.catalog.query(query)
        } else {
            self.graph_cards(query)
        };
        let count = cards.len();
        let mut sample = cards
            .into_iter()
            .filter(|card| {
                card.artwork
                    .backdrop
                    .as_ref()
                    .is_some_and(|url| !url.is_empty())
                    || card
                        .artwork
                        .poster
                        .as_ref()
                        .is_some_and(|url| !url.is_empty())
            })
            .collect::<Vec<_>>();

        if !sample.is_empty() {
            let start = (seed as usize) % sample.len();

            sample.rotate_left(start);
            sample.truncate(24);
        }
        (sample, count)
    }

    pub fn title(&self, key: &TitleKey) -> Option<TitleView> {
        self.graph_title(key)
    }

    pub fn spotlight(&self, query: String) -> SpotlightView {
        let results = self.library(LibraryQuery {
            search: query,
            page_size: Some(12),
            ..LibraryQuery::default()
        });

        SpotlightView { results }
    }

    fn collection(
        &self,
        cards: Vec<Card>,
        page_size: usize,
        profile: &Option<Arc<ProfileSession>>,
    ) -> CollectionView {
        CollectionView::new(self.view_scope(profile), cards, page_size, profile.clone())
    }

    fn view_scope(&self, profile: &Option<Arc<ProfileSession>>) -> ViewScope {
        profile
            .as_ref()
            .map_or_else(|| self.scope.view_scope(), |session| session.view_scope())
    }

    pub fn resolve_route(&self, url: &str) -> Result<Route, RouteError> {
        let path = url.split_once('?').map_or(url, |(path, _)| path);

        if path == "/auto-downloader" {
            let tab = url.split_once('?').and_then(|(_, query)| {
                url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "tab")
            });
            let tab = match tab {
                Some((_, tab)) => {
                    AutoDownloaderTab::parse(&tab).ok_or(RouteError::AutoDownloaderTab)?
                }

                None => AutoDownloaderTab::Rules,
            };

            return Ok(Route::AutoDownloader { tab });
        }

        Ok(DeepLink::parse(url)?.into())
    }

    pub fn actions(&self, key: &TitleKey) -> Result<Vec<ItemAction>, ActionError> {
        let server_card = self
            .media_profile()
            .ok()
            .and_then(|(_, profile)| profile.cached_card(key));
        let graph_card = self.title(key).map(|view| view.card);

        let card = graph_card
            .as_ref()
            .or(server_card.as_ref())
            .ok_or_else(|| ActionError::UnknownTitle(key.clone()))?;
        let watch_action = server_card.as_ref().map_or_else(
            || {
                self.scope
                    .current_profile()
                    .is_some_and(|profile| profile.is_watched(key))
            },
            |card| card.watched,
        );
        let key = || card.key.clone();

        let actions = [
            MediaAction::OpenTitle { key: key() },
            MediaAction::Play {
                key: key(),
                episode: None,
            },
            if watch_action {
                MediaAction::MarkUnwatched { key: key() }
            } else {
                MediaAction::MarkWatched { key: key() }
            },
            MediaAction::AddToList { key: key() },
            MediaAction::Download { key: key() },
            MediaAction::Match { key: key() },
            MediaAction::Delete { key: key() },
            MediaAction::Request { key: key() },
            MediaAction::ShareToWatchTogether { key: key() },
        ];

        Ok(actions
            .into_iter()
            .map(|action| {
                let availability = self.action_availability(card, &action);

                ItemAction {
                    action,
                    availability,
                }
            })
            .collect())
    }

    fn action_availability(
        &self,
        card: &Card,
        action: &MediaAction,
    ) -> Result<(), ActionUnavailable> {
        match action {
            MediaAction::OpenTitle { .. } => Ok(()),

            MediaAction::MarkWatched { .. } | MediaAction::MarkUnwatched { .. } => {
                if card.kind == TitleKind::Manga {
                    return Err(ActionUnavailable::UnsupportedTitleKind);
                }

                self.scope
                    .current_profile()
                    .map(|_| ())
                    .ok_or(ActionUnavailable::ProfileRequired)
            }

            MediaAction::Play { episode, .. }
                if matches!(card.key, TitleKey::Server { .. })
                    && !card.playable_sources.is_empty() =>
            {
                match (card.kind, episode) {
                    (_, None)
                    | (TitleKind::Movie, Some(EpisodeRef::Movie))
                    | (TitleKind::Show, Some(_)) => Ok(()),
                    _ => Err(ActionUnavailable::NoSource),
                }
            }

            MediaAction::Play { .. } if card.playable_sources.is_empty() => {
                Err(ActionUnavailable::NoSource)
            }

            MediaAction::Download { .. } => {
                if !matches!(card.key, TitleKey::Server { .. }) && card.playable_sources.is_empty()
                {
                    return Err(ActionUnavailable::NoSource);
                }

                self.scope
                    .current_profile()
                    .map(|_| ())
                    .ok_or(ActionUnavailable::ProfileRequired)
            }

            MediaAction::Request { key } => {
                if matches!(card.key, TitleKey::Server { .. }) || !card.playable_sources.is_empty()
                {
                    return Err(ActionUnavailable::AlreadyOnServer);
                }

                if self.seerr_target(key).is_none() {
                    return Err(ActionUnavailable::NotOnTmdb);
                }

                match self.seerr_account() {
                    Ok(Some(_)) => Ok(()),
                    _ => Err(ActionUnavailable::RequestsNotConnected),
                }
            }

            _ => Err(ActionUnavailable::ServiceUnavailable),
        }
    }

    pub async fn perform(&self, action: MediaAction) -> Result<ActionOutcome, ActionError> {
        let server_card = self
            .media_profile()
            .ok()
            .and_then(|(_, profile)| profile.cached_card(action.key()));
        let graph_card = self.title(action.key()).map(|view| view.card);

        if let MediaAction::Download { key } = &action
            && graph_card.is_none()
            && server_card.is_none()
            && matches!(key, TitleKey::Server { .. })
        {
            return self.queue_download(key.clone()).await;
        }

        let card = graph_card
            .as_ref()
            .or(server_card.as_ref())
            .ok_or_else(|| ActionError::UnknownTitle(action.key().clone()))?;

        self.action_availability(card, &action)?;

        match action {
            MediaAction::OpenTitle { key } => Ok(ActionOutcome::Navigate {
                route: Route::Title {
                    key,
                    tab: TitleTab::Library,
                },
            }),
            MediaAction::Play {
                key: TitleKey::Server { server, item },
                ..
            } => Ok(ActionOutcome::Navigate {
                route: Route::Play {
                    link: PlayLink {
                        target: PlayTarget::Item { server, item },
                        mode: PlayMode::Next,
                        profile: None,
                    },
                },
            }),
            MediaAction::MarkWatched { key } => self.mark_watched(key, true).await,
            MediaAction::MarkUnwatched { key } => self.mark_watched(key, false).await,
            MediaAction::Download { key } => self.queue_download(key).await,
            _ => Err(ActionUnavailable::ServiceUnavailable.into()),
        }
    }

    async fn queue_download(&self, key: TitleKey) -> Result<ActionOutcome, ActionError> {
        let outcomes = self.download_title(key.clone()).await?;
        let added = outcomes.iter().filter(|outcome| outcome.is_new()).count();

        Ok(ActionOutcome::DownloadQueued {
            key,
            added: u32::try_from(added).unwrap_or(u32::MAX),
        })
    }

    async fn mark_watched(
        &self,
        key: TitleKey,
        watched: bool,
    ) -> Result<ActionOutcome, ActionError> {
        if matches!(key, TitleKey::Server { .. }) {
            self.set_server_watched(key.clone(), watched).await?;
        } else {
            self.scope.mark_watched(key.clone(), watched).await?;
        }

        let _ = self.evaluate_sync_rules().await;

        Ok(ActionOutcome::WatchStateChanged { key, watched })
    }

    pub fn active_profile(&self) -> Option<Profile> {
        self.scope
            .current_profile()
            .map(|session| session.summary())
    }

    pub async fn rename_profile(&self, name: String) -> Result<Profile, ProfileError> {
        self.scope.rename_profile(name).await
    }

    pub async fn set_profile_pin(&self, pin: Option<ProfilePin>) -> Result<Profile, ProfileError> {
        self.scope.set_profile_pin(pin).await
    }

    pub async fn set_profile_avatar(
        &self,
        image: Option<Vec<u8>>,
    ) -> Result<Profile, ProfileError> {
        self.scope.set_profile_avatar(image).await
    }

    pub async fn profile_avatar(&self, id: ProfileId) -> Result<Option<Vec<u8>>, ProfileError> {
        self.scope.profile_avatar(id).await
    }

    pub async fn finish_profile_setup(&self) -> Result<Profile, ProfileError> {
        self.scope.finish_profile_setup().await
    }

    pub async fn delete_profile(&self) -> Result<ProfileId, DeleteProfileError> {
        let _switch = self.profile_switch.lock().await;
        let session = self
            .scope
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?;
        let id = session.profile().id.clone();

        if self.scope.list_profiles().await?.len() < 2 {
            return Err(ProfileError::LastProfile.into());
        }

        if let Ok(tracking) = self.tracking() {
            let _ = tracking.anilist_sign_out().await;

            for service in tracking::SERVICES {
                let _ = tracking.tracker_disconnect(service).await;
            }
        }

        self.forget_source_accounts(&id).await?;

        let deleted = self.scope.delete_profile().await?;

        self.link.stop().await;

        if let Some(media) = &self.media {
            let _profile = media.activate(None);
        }

        self.tracking.activate(None);

        Ok(deleted)
    }

    pub async fn create_profile(
        &self,
        name: String,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        self.scope.create_profile(name, pin).await
    }

    pub async fn list_profiles(&self) -> Result<Vec<Profile>, ProfileError> {
        self.scope.list_profiles().await
    }

    pub async fn switch_profile(
        &self,
        id: ProfileId,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.scope.switch_profile(id, pin).await?;

        if self.active_link().is_none() {
            self.link.stop().await;
        }

        if let Some(media) = &self.media {
            let _profile = media.activate(self.scope.current_profile());
        }

        self.tracking.activate(self.scope.current_profile());

        Ok(profile)
    }

    pub fn settings(&self) -> Result<ProfileSettings, ProfileError> {
        self.scope
            .current_profile()
            .map(|session| session.settings())
            .ok_or(ProfileError::NoActiveProfile)
    }

    pub async fn set_settings(&self, settings: ProfileSettings) -> Result<(), ProfileError> {
        self.scope.set_settings(settings).await
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    pub fn subscribe_events(&self) -> tokio::sync::broadcast::Receiver<DomainEvent> {
        self.scope.subscribe_events()
    }

    pub fn replaceable_folders(&self) -> Result<[PathBuf; 2], DataDirectoryError> {
        Ok([self.downloads.root(), tts::models_folder()?])
    }

    pub async fn shutdown(&self) {
        self.stop_auto_downloader().await;
        self.link.stop().await;
        self.downloads.shutdown().await;
        self.streaming.stop().await;
        self.tracking.shutdown().await;
        self.scope.shutdown().await;
        self.local.stop();
    }
}

fn empty_local_library(scope: &AppScope) -> LocalLibrary {
    LocalLibrary::new(
        scope.store(),
        MetadataPipeline::new(scope.store(), DEFAULT_TTL),
        None,
        Vec::new(),
    )
}

fn downloads_root(config: &StartConfig) -> PathBuf {
    let beside_the_database = || match config.database_path.parent() {
        Some(parent) => parent.join("downloads"),
        None => std::env::temp_dir().join("akaru-downloads"),
    };

    if config.synthetic_catalog {
        beside_the_database()
    } else {
        akaru_downloads::default_downloads_root().unwrap_or_else(|_| beside_the_database())
    }
}

fn open_downloads(
    scope: &AppScope,
    root: Option<PathBuf>,
    address_policy: akaru_net::AddressPolicy,
    device: &Device,
) -> Result<Arc<DownloadEngine>, StartError> {
    let open = if device.is_handheld() {
        DownloadEngine::open_until_traffic_is_known
    } else {
        DownloadEngine::open
    };
    let downloads = Arc::new(
        open(scope.store(), scope.runtime(), root, address_policy).map_err(download_start_error)?,
    );

    downloads::spawn_event_bridge(&downloads, scope);

    Ok(downloads)
}

fn download_start_error(error: DownloadEngineError) -> StartError {
    match error {
        DownloadEngineError::Store(error) => StartError::Store(error),
        other => StartError::Downloads(std::io::Error::other(other)),
    }
}
