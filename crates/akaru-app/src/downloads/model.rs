use akaru_core::{ProfileError, ScopeClosed};
use akaru_downloads::{DownloadEngineError, SourceAuth};
use akaru_types::{DebridProvider, EpisodeRef, ExtensionId, TitleKey};

use crate::{MediaError, ServerError};

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    WebVideo(#[from] akaru_web_video::WebVideoError),
    #[error(transparent)]
    Engine(#[from] DownloadEngineError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error("choose a profile to use downloads")]
    ProfileRequired,
    #[error("downloads don’t work in the demo")]
    Synthetic,
    #[error("this can’t be downloaded from here")]
    NotDownloadable,
    #[error("the server has no file to download for this")]
    NoDownloadableParts,
    #[error("the download stopped. Try again")]
    Worker(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Closed(#[from] ScopeClosed),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSetDownloadFile {
    pub auth: SourceAuth,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub filename: String,
    pub expected_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSetDownloadRequest {
    pub chapter: Option<String>,
    pub global_key: String,
    pub title_key: Option<TitleKey>,
    pub category: String,
    pub series_title: String,
    pub unit_title: String,
    pub provider_id: ExtensionId,
    pub is_book: bool,
    pub files: Vec<FileSetDownloadFile>,
    pub cover_url: Option<String>,
    pub cover_headers: Vec<(String, String)>,
    pub inline_epub: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineSubtitleSpec {
    pub index: i32,
    pub url: String,
    pub language: Option<String>,
    pub codec: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineStreamDownloadRequest {
    pub global_key: String,
    pub title_key: Option<TitleKey>,
    pub episode: Option<EpisodeRef>,
    pub provider: ExtensionId,
    pub title: String,
    pub series_title: Option<String>,
    pub season: Option<u32>,
    pub episode_number: Option<u32>,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub is_hls: bool,
    pub quality_label: Option<String>,
    pub subtitles: Vec<OnlineSubtitleSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebridDownloadRequest {
    pub global_key: String,
    pub title_key: Option<TitleKey>,
    pub episode: Option<EpisodeRef>,
    pub provider: DebridProvider,
    pub title: String,
    pub series_title: Option<String>,
    pub season: Option<u32>,
    pub episode_number: Option<u32>,
    pub url: String,
    pub quality_label: Option<String>,
    pub expected_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncRulesReport {
    pub evaluated: usize,
    pub enqueued: usize,
    pub removed: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub replayed_ops: usize,
    pub skipped_stale_ops: usize,
    pub failed_ops: usize,
    pub rules: SyncRulesReport,
}
