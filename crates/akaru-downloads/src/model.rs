use std::path::PathBuf;

use akaru_core::records::{DownloadFilter, SyncTarget};
use akaru_types::{
    DebridProvider, EpisodeRef, ExtensionId, ProfileId, ServerBackend, ServerId, ServerItemId,
    Timestamp, TitleKey,
};
use akaru_web_video::{WebChoice, WebLink};
use serde::{Deserialize, Serialize};

use crate::error::DownloadErrorClass;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SourceKind {
    MediaServer {
        server_id: ServerId,
        backend: ServerBackend,
        server_name: String,
    },
    Debrid {
        provider: DebridProvider,
    },
    OnlineStream {
        provider: ExtensionId,
    },
    Manga {
        provider: ExtensionId,
    },
    Book {
        source: String,
    },
    Direct,
    Torrent,
    WebVideo {
        site: String,
    },
}

impl SourceKind {
    pub fn concurrency_key(&self) -> String {
        match self {
            Self::MediaServer { server_id, .. } => format!("server:{server_id}"),
            Self::Debrid { provider } => format!("debrid:{provider:?}"),
            Self::OnlineStream { provider } => format!("online:{provider}"),
            Self::Manga { provider } => format!("manga:{provider}"),
            Self::Book { source } => format!("book:{source}"),
            Self::Direct => "direct".to_owned(),
            Self::Torrent => "torrent".to_owned(),
            Self::WebVideo { site } => format!("web:{site}"),
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::MediaServer {
                server_name,
                backend,
                ..
            } => {
                if server_name.is_empty() {
                    backend.name().to_owned()
                } else {
                    server_name.clone()
                }
            }
            Self::Debrid { provider } => format!("{provider:?}"),
            Self::OnlineStream { provider } | Self::Manga { provider } => provider.to_string(),
            Self::Book { source } => source.clone(),
            Self::Torrent => "Torrent".to_owned(),
            Self::WebVideo { site } => site.clone(),
            Self::Direct => "Direct".to_owned(),
        }
    }

    pub fn per_source_limit(&self, settings: &EngineSettings) -> usize {
        match self {
            Self::MediaServer {
                backend: ServerBackend::Plex,
                ..
            } => settings.plex_concurrency.max(1),
            Self::MediaServer { .. } => settings.server_concurrency.max(1),
            _ => settings.host_concurrency.max(1),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Checksum {
    Sha256(String),
    Md5(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SourceAuth {
    #[default]
    Anonymous,
    Server(ServerId),
    Debrid {
        profile: ProfileId,
        provider: DebridProvider,
        torrent: String,
        file: String,
    },
    Opds {
        secret: String,
        origin: String,
    },
    PrivateReading {
        secret: String,
        public_only: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HttpSource {
    pub url: String,
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub auth: SourceAuth,
    pub expected_bytes: Option<u64>,
    pub checksum: Option<Checksum>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HttpPartPayload {
    pub source: HttpSource,
    pub relative_path: String,
    pub duration_ms: Option<u64>,
    pub offset_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HttpFilePayload {
    pub primary: HttpPartPayload,
    pub additional_parts: Vec<HttpPartPayload>,
}

impl HttpFilePayload {
    pub fn single(source: HttpSource, relative_path: String) -> Self {
        Self {
            primary: HttpPartPayload {
                source,
                relative_path,
                duration_ms: None,
                offset_ms: 0,
            },
            additional_parts: Vec::new(),
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = &HttpPartPayload> {
        std::iter::once(&self.primary).chain(self.additional_parts.iter())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum HlsVariantPolicy {
    #[default]
    HighestBandwidth,
    LowestBandwidth,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HlsVodPayload {
    pub playlist_url: String,
    pub headers: Vec<(String, String)>,
    pub relative_path: String,
    pub variant_policy: HlsVariantPolicy,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileSetEntry {
    pub index: u32,
    pub source: HttpSource,
    pub relative_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileSetPayload {
    pub directory: String,
    pub files: Vec<FileSetEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TorrentFilePayload {
    pub secret: String,
    pub index: usize,
    pub relative_path: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebVideoPayload {
    pub url: WebLink,
    pub plan: WebVideoPlan,
    pub joining: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum WebVideoPlan {
    UpTo(u32),
    File(WebVideoFile),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebVideoFile {
    pub choice: WebChoice,
    pub relative_path: String,
    pub bytes: Option<u64>,
}

impl WebVideoPayload {
    pub fn file(&self) -> Option<&WebVideoFile> {
        match &self.plan {
            WebVideoPlan::File(file) => Some(file),
            WebVideoPlan::UpTo(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Payload {
    HttpFile(HttpFilePayload),
    HlsVod(HlsVodPayload),
    FileSet(FileSetPayload),
    TorrentFile(TorrentFilePayload),
    InlineFile {
        bytes: Vec<u8>,
        relative_path: String,
    },
    WebVideo(WebVideoPayload),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum AttachmentKind {
    Poster,
    Backdrop,
    Thumb,
    Subtitle {
        index: i32,
        language: Option<String>,
        codec: String,
        forced: bool,
    },
    Chapters,
}

impl AttachmentKind {
    pub(crate) fn belongs_to_the_folder(&self) -> bool {
        matches!(self, Self::Poster | Self::Backdrop)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum AttachmentSource {
    Http(HttpSource),
    InlineBytes(Vec<u8>),
    WebSubtitle,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Attachment {
    pub kind: AttachmentKind,
    pub relative_path: String,
    pub source: AttachmentSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum WaitReason {
    ServerLimit {
        server_name: String,
    },
    HostLimit {
        host: String,
    },
    GlobalLimit,
    Offline,
    DiskFull {
        available_bytes: u64,
        required_bytes: Option<u64>,
    },
    RateLimited {
        retry_after_ms: u64,
    },
    NoWifi,
    LowData,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Traffic {
    #[default]
    Free,
    Metered,
    LowData,
    CutOff,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum MobileData {
    #[default]
    Unasked,
    Allowed,
    OnlyWifi,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct AutomaticDownload;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum DownloadState {
    Queued,
    Waiting {
        reason: WaitReason,
    },
    Running,
    Paused,
    Failed {
        error: DownloadErrorClass,
        attempts: u32,
        next_retry_at: Option<Timestamp>,
    },
    Completed,
}

impl DownloadState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Waiting { .. } => "waiting",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Failed { .. } => "failed",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum DownloadMediaKind {
    Movie,
    Episode,
    MangaChapter,
    Book,
    Other,
}

impl DownloadMediaKind {
    pub fn is_reading(self) -> bool {
        matches!(self, Self::MangaChapter | Self::Book)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DownloadItemMetadata {
    pub title: String,
    pub series_title: Option<String>,
    pub media_kind: DownloadMediaKind,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub chapter: Option<String>,
    pub year: Option<u32>,
    pub duration_ms: Option<u64>,
    pub server_id: Option<ServerId>,
    pub server_item_id: Option<ServerItemId>,
    pub library_id: Option<String>,
    pub library_title: Option<String>,
    pub media_source_id: Option<String>,
    pub quality_label: Option<String>,
}

impl DownloadItemMetadata {
    pub fn server_item(&self) -> Option<TitleKey> {
        let server = self.server_id.clone()?;
        let item = self.server_item_id.clone()?;

        Some(TitleKey::Server { server, item })
    }

    pub fn server_season(&self) -> Option<u32> {
        self.server_item_id.as_ref().and(self.season)
    }

    pub fn quality(&self) -> Option<&str> {
        let label = self.quality_label.as_deref()?;
        let resolution = label.split_once(" · ").and_then(|(resolution, name)| {
            let rest = resolution.strip_prefix(name)?;

            matches!(rest, "" | "p").then_some(resolution)
        });

        Some(resolution.unwrap_or(label))
    }

    pub(crate) fn may_be_the_same_episode(&self, other: &Self) -> bool {
        let another_item = self.server_id.is_some()
            && self.server_id == other.server_id
            && self.server_item_id != other.server_item_id;

        !another_item && seasons_agree(self.server_season(), other.server_season())
    }
}

pub fn seasons_agree(first: Option<u32>, second: Option<u32>) -> bool {
    first
        .zip(second)
        .is_none_or(|(first, second)| first == second)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub completed_units: u32,
    pub total_units: Option<u32>,
    pub speed_bytes_per_sec: u64,
}

impl DownloadProgress {
    pub fn fraction(&self) -> f32 {
        if let Some(total_units) = self.total_units.filter(|total| *total > 1) {
            return (self.completed_units as f32 / total_units as f32).clamp(0.0, 1.0);
        }

        match self.total_bytes {
            Some(total) if total > 0 => {
                (self.downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DownloadJob {
    pub global_key: String,
    pub canonical_title: Option<TitleKey>,
    pub canonical_episode: Option<EpisodeRef>,
    pub md5_tag: String,
    pub source: SourceKind,
    pub metadata: DownloadItemMetadata,
    pub payload: Payload,
    pub attachments: Vec<Attachment>,
    pub state: DownloadState,
    pub progress: DownloadProgress,
    pub resolved_primary_path: Option<String>,
    pub resolved_part_paths: Vec<String>,
    pub resolved_attachment_paths: Vec<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub completed_at: Option<Timestamp>,
    pub is_legacy_bridge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DownloadOwnerRecord {
    pub profile_id: ProfileId,
    pub global_key: String,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnqueueRequest {
    pub profile_id: ProfileId,
    pub global_key: String,
    pub canonical_title: Option<TitleKey>,
    pub canonical_episode: Option<EpisodeRef>,
    pub source: SourceKind,
    pub metadata: DownloadItemMetadata,
    pub payload: Payload,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnqueueOutcome {
    Enqueued(Box<DownloadJob>),
    Deduplicated {
        existing: Box<DownloadJob>,
        added_owner: bool,
    },
}

impl EnqueueOutcome {
    pub fn is_new(&self) -> bool {
        matches!(self, Self::Enqueued(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalAttachment {
    pub kind: AttachmentKind,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCopy {
    pub global_key: String,
    pub canonical_title: Option<TitleKey>,
    pub canonical_episode: Option<EpisodeRef>,
    pub primary_path: PathBuf,
    pub part_paths: Vec<PathBuf>,
    pub attachments: Vec<LocalAttachment>,
    pub metadata: DownloadItemMetadata,
    pub total_bytes: u64,
    pub completed_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct EngineSettings {
    pub custom_root: Option<PathBuf>,
    pub global_concurrency: usize,
    pub host_concurrency: usize,
    pub server_concurrency: usize,
    pub plex_concurrency: usize,
    pub max_retries: u32,
    pub base_retry_delay_ms: u64,
    pub max_retry_delay_ms: u64,
    pub min_free_bytes: u64,
    pub source_preference: Vec<SourcePreferenceTier>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            custom_root: None,
            global_concurrency: 3,
            host_concurrency: 2,
            server_concurrency: 2,
            plex_concurrency: 1,
            max_retries: 4,
            base_retry_delay_ms: 1000,
            max_retry_delay_ms: 30_000,
            min_free_bytes: 64 * 1024 * 1024,
            source_preference: vec![
                SourcePreferenceTier::MediaServer,
                SourcePreferenceTier::Debrid,
                SourcePreferenceTier::OnlineStream,
                SourcePreferenceTier::Manga,
                SourcePreferenceTier::Book,
                SourcePreferenceTier::Direct,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum SourcePreferenceTier {
    MediaServer,
    Debrid,
    OnlineStream,
    Manga,
    Book,
    Direct,
}

impl SourcePreferenceTier {
    pub fn of(source: &SourceKind) -> Self {
        match source {
            SourceKind::MediaServer { .. } => Self::MediaServer,
            SourceKind::Debrid { .. } => Self::Debrid,
            SourceKind::OnlineStream { .. } => Self::OnlineStream,
            SourceKind::Manga { .. } => Self::Manga,
            SourceKind::Book { .. } => Self::Book,
            SourceKind::Direct | SourceKind::Torrent | SourceKind::WebVideo { .. } => Self::Direct,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BestSourceCandidate<T> {
    pub source: SourceKind,
    pub quality_score: u32,
    pub is_lan: bool,
    pub payload: T,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum OfflineOpScope {
    Item,
    Season,
    Show,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum OfflineOpAction {
    Progress {
        position_ms: u64,
        duration_ms: Option<u64>,
    },
    Watched,
    Unwatched,
    Completed {
        position_ms: u64,
        duration_ms: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewOfflineOp {
    pub profile_id: ProfileId,
    pub item: TitleKey,
    pub server_id: Option<ServerId>,
    pub server_item_id: Option<ServerItemId>,
    pub scope: OfflineOpScope,
    pub action: OfflineOpAction,
    pub occurred_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfflineProgressOp {
    pub revision: u64,
    pub profile_id: ProfileId,
    pub item: TitleKey,
    pub server_id: Option<ServerId>,
    pub server_item_id: Option<ServerItemId>,
    pub scope: OfflineOpScope,
    pub action: OfflineOpAction,
    pub occurred_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SyncRuleRecord {
    pub id: u64,
    pub profile_id: ProfileId,
    pub title_key: TitleKey,
    pub title_name: String,
    pub server_id: ServerId,
    pub rating_key: ServerItemId,
    pub global_key: String,
    pub target_type: SyncTarget,
    pub episode_count: u32,
    pub enabled: bool,
    pub download_filter: DownloadFilter,
    pub include_specials: bool,
    pub created_at: Timestamp,
    pub last_executed_at: Option<Timestamp>,
    pub is_legacy_bridge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SyncRuleLink {
    pub sync_rule_id: u64,
    pub profile_id: ProfileId,
    pub download_global_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueHaltReason {
    DiskFull {
        available_bytes: u64,
        required_bytes: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadEvent {
    Updated(Box<DownloadJob>),
    Removed { global_key: String },
    OwnershipChanged { global_key: String },
    QueueHalted(QueueHaltReason),
    QueueResumed,
    OfflineModeChanged { offline: bool },
}

#[cfg(test)]
mod tests {
    use akaru_types::{DebridProvider, ServerBackend, ServerId};

    use super::{DownloadItemMetadata, DownloadMediaKind, SourceKind};

    fn server(backend: ServerBackend, name: &str) -> SourceKind {
        SourceKind::MediaServer {
            server_id: ServerId::new("server-1"),
            backend,
            server_name: name.to_owned(),
        }
    }

    #[test]
    fn a_server_without_a_name_is_shown_by_its_kind() {
        let unnamed = [
            ServerBackend::Plex,
            ServerBackend::Jellyfin,
            ServerBackend::Emby,
        ]
        .map(|backend| server(backend, "").display_name());
        let named = server(ServerBackend::Plex, "Living room").display_name();

        assert_eq!(unnamed, ["Plex", "Jellyfin", "Emby"]);
        assert_eq!(named, "Living room");
    }

    #[test]
    fn a_version_named_after_its_resolution_says_it_once() {
        let shown = |label: &str| {
            let item = DownloadItemMetadata {
                title: "Rust and Roses".to_owned(),
                series_title: None,
                media_kind: DownloadMediaKind::Movie,
                season: None,
                episode: None,
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: None,
                media_source_id: None,
                quality_label: Some(label.to_owned()),
            };

            item.quality().map(str::to_owned).unwrap()
        };

        assert_eq!(shown("720p · 720p"), "720p");
        assert_eq!(shown("1080p · 1080"), "1080p");
        assert_eq!(shown("1080p · Director's cut"), "1080p · Director's cut");
        assert_eq!(shown("720p"), "720p");
    }

    #[test]
    fn debrid_sources_keep_their_label_and_queue_key() {
        let sources = [
            DebridProvider::TorBox,
            DebridProvider::RealDebrid,
            DebridProvider::AllDebrid,
            DebridProvider::Premiumize,
        ]
        .map(|provider| SourceKind::Debrid { provider });
        let labels = sources.each_ref().map(SourceKind::display_name);
        let keys = sources.each_ref().map(SourceKind::concurrency_key);

        assert_eq!(labels, ["TorBox", "RealDebrid", "AllDebrid", "Premiumize"]);
        assert_eq!(
            keys,
            [
                "debrid:TorBox",
                "debrid:RealDebrid",
                "debrid:AllDebrid",
                "debrid:Premiumize",
            ]
        );
    }
}
