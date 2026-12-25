mod engine;
mod error;
mod hls;
mod model;
mod storage;
mod web_video;

pub use engine::{Coverage, CredentialHeaders, DownloadEngine, Pace, summarize_by_title};
pub use error::{DownloadEngineError, DownloadErrorClass, HlsError, IoErrorKind, StorageError};
pub use hls::{
    HlsMediaPlaylist, HlsVariant, hls_output_extension, is_master_playlist, parse_master_variants,
    parse_media_playlist, select_variant,
};
pub use model::{
    Attachment, AttachmentKind, AttachmentSource, BestSourceCandidate, Checksum, DownloadEvent,
    DownloadItemMetadata, DownloadJob, DownloadMediaKind, DownloadOwnerRecord, DownloadProgress,
    DownloadState, EngineSettings, EnqueueOutcome, EnqueueRequest, FileSetEntry, FileSetPayload,
    HlsVariantPolicy, HlsVodPayload, HttpFilePayload, HttpPartPayload, HttpSource, LocalAttachment,
    LocalCopy, MobileData, NewOfflineOp, OfflineOpAction, OfflineOpScope, OfflineProgressOp,
    Payload, QueueHaltReason, SourceAuth, SourceKind, SourcePreferenceTier, SyncRuleLink,
    SyncRuleRecord, TorrentFilePayload, Traffic, WaitReason, WebVideoFile, WebVideoPayload,
    WebVideoPlan, seasons_agree,
};
pub use storage::{
    DiskSpaceProbe, StatvfsProbe, default_downloads_root, download_tag, episode_relative_path,
    extension_from_url, file_set_relative_dir, media_folder_attachment_path, movie_relative_path,
    normalize_extension, part_relative_path, pick_best_candidate, rank_candidates,
    resolve_relative, sanitize_component, sidecar_relative_path,
};
pub use web_video::{WebVideoDetails, listed_metadata};
