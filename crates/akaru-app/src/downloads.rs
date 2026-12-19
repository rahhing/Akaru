use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Weak},
};

use akaru_core::{
    DomainEvent, ProfileError, ScopeClosed,
    records::{CoreRecords, DownloadFilter, SyncTarget},
};
use akaru_debrid::{DebridError, FileId, TorrentId};
use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, CredentialHeaders, DownloadEngine,
    DownloadEngineError, DownloadErrorClass, DownloadEvent, DownloadItemMetadata, DownloadJob,
    DownloadMediaKind, DownloadState, EngineSettings, EnqueueOutcome, EnqueueRequest, FileSetEntry,
    FileSetPayload, HlsVariantPolicy, HlsVodPayload, HttpFilePayload, HttpPartPayload, HttpSource,
    LocalCopy, NewOfflineOp, OfflineOpAction, OfflineOpScope, Payload, QueueHaltReason, SourceAuth,
    SourceKind, SyncRuleRecord, download_tag, episode_relative_path, extension_from_url,
    file_set_relative_dir, media_folder_attachment_path, movie_relative_path, normalize_extension,
    part_relative_path, sidecar_relative_path,
};
use akaru_net::{ClientProfile, ScopedClient};
use akaru_secrets::SecretId;
use akaru_servers::{
    Item, MediaKind, PageRequest, PlayMethod, PlaybackRequest, PlaybackState, PlaybackUpdate,
    ServerSession,
};
use akaru_types::{
    DebridProvider, EpisodeRef, ExtensionId, ProfileId, ServerBackend, ServerId, ServerItemId,
    Timestamp, TitleKey, VersionId,
};
use serde::Serialize;
use time::OffsetDateTime;
use tokio::sync::broadcast;
use url::Url;
use uuid::Uuid;

use crate::{
    App, Availability, EpisodeCard, MediaError, ServerError, ServerSeason,
    media::{Media, MediaProfile},
    streaming::{debrid_kind, debrid_secret},
};

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Engine(#[from] DownloadEngineError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error("select a profile to manage downloads")]
    ProfileRequired,
    #[error("downloads require a non-synthetic media session")]
    Synthetic,
    #[error("this item has no downloadable source")]
    NotDownloadable,
    #[error("the server returned no downloadable parts")]
    NoDownloadableParts,
    #[error("the download task failed")]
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

#[derive(Serialize)]
struct SavedChapterMarker {
    kind: String,
    start_ms: u64,
    end_ms: u64,
}

pub(crate) struct ServerCredentials {
    media: Weak<Media>,
}

impl ServerCredentials {
    pub(crate) fn new(media: Weak<Media>) -> Self {
        Self { media }
    }
}

impl CredentialHeaders for ServerCredentials {
    fn headers(&self, server: &ServerId, url: &Url) -> Option<Vec<(String, String)>> {
        let profile = self.media.upgrade()?.current_profile()?;
        let session = profile.session(server).ok()?;

        session.source.stream_headers(url).ok()
    }
    fn reading_request(&self, secret: &str) -> Option<(Url, Vec<(String, String)>)> {
        let media = self.media.upgrade()?;
        let id = SecretId::new(secret).ok()?;

        let value = media.secrets().get(&id).ok()??;
        let file: crate::ReadingFile = serde_json::from_slice(value.expose()).ok()?;
        let credentials = match file.auth {
            SourceAuth::Anonymous => Vec::new(),
            SourceAuth::Server(server) => self.headers(&server, &file.url)?,
            SourceAuth::Opds { secret, origin }
                if file.url.origin().ascii_serialization() == origin =>
            {
                self.opds_headers(&secret)?
            }
            _ => return None,
        };

        let headers = file.headers.into_iter().chain(credentials).collect();

        Some((file.url, headers))
    }

    fn remove_reading_request(&self, secret: &str) {
        if let Some(media) = self.media.upgrade()
            && let Ok(id) = SecretId::new(secret)
        {
            let _removed = media.secrets().delete(&id);
        }
    }

    fn opds_headers(&self, secret: &str) -> Option<Vec<(String, String)>> {
        let media = self.media.upgrade()?;
        let id = SecretId::new(secret).ok()?;

        crate::reading::sources::opds_headers(media.secrets().as_ref(), &id).ok()
    }

    fn torrent_magnet(&self, secret: &str) -> Option<String> {
        let id = SecretId::new(secret).ok()?;
        let value = self.media.upgrade()?.secrets().get(&id).ok()??;

        String::from_utf8(value.expose().to_vec()).ok()
    }

    fn debrid_link<'a>(
        &'a self,
        profile: &'a ProfileId,
        provider: DebridProvider,
        torrent: &'a str,
        file: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Url, DownloadErrorClass>> + Send + 'a>> {
        Box::pin(async move {
            let client = ScopedClient::new(ClientProfile::default())
                .map_err(|_| DownloadErrorClass::Transport)?;
            let secret =
                debrid_secret(profile, provider).map_err(|_| DownloadErrorClass::MissingSource)?;
            let kind = debrid_kind(provider);

            let media = self
                .media
                .upgrade()
                .ok_or(DownloadErrorClass::MissingSource)?;
            let backend = akaru_debrid::connect(kind, client, media.secrets().clone(), secret);
            let torrent = TorrentId::new(kind, torrent).map_err(debrid_download_error)?;
            let file = FileId::new(file);

            let link = backend
                .file_link(&torrent, &file)
                .await
                .map_err(debrid_download_error)?;

            Ok(link.url().clone())
        })
    }
}

fn debrid_download_error(error: DebridError) -> DownloadErrorClass {
    match error {
        DebridError::MissingCredential { .. }
        | DebridError::InvalidCredential { .. }
        | DebridError::Authentication { .. } => DownloadErrorClass::Unauthorized,
        DebridError::PermissionDenied { .. } | DebridError::Quota { .. } => {
            DownloadErrorClass::Forbidden
        }
        DebridError::NotFound { .. } | DebridError::FileNotFound { .. } => {
            DownloadErrorClass::NotFound
        }
        DebridError::RateLimited { retry_after, .. } => DownloadErrorClass::RateLimited {
            retry_after_ms: retry_after.and_then(|delay| delay.as_millis().try_into().ok()),
        },
        DebridError::RequestTimeout { .. } => DownloadErrorClass::Timeout,
        DebridError::Rejected { status, .. } => DownloadErrorClass::from_status(status, None),
        _ => DownloadErrorClass::Transport,
    }
}

pub(crate) fn spawn_event_bridge(downloads: &Arc<DownloadEngine>, scope: &akaru_core::AppScope) {
    let mut rx = downloads.subscribe();
    let sink = scope.event_sink();

    let _task = scope.spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let DownloadEvent::Updated(job) = event {
                let title = job.canonical_title.clone().unwrap_or_else(|| {
                    if let (Some(server), Some(item)) =
                        (&job.metadata.server_id, &job.metadata.server_item_id)
                    {
                        TitleKey::Server {
                            server: server.clone(),
                            item: item.clone(),
                        }
                    } else {
                        TitleKey::Custom {
                            source: ExtensionId::new("downloads"),
                            item: akaru_types::CustomItemId::new(job.global_key.clone()),
                        }
                    }
                });

                sink(DomainEvent::DownloadProgress {
                    title,
                    bytes: job.progress.downloaded_bytes,
                    total: job.progress.total_bytes,
                });
            }
        }
    });
}

impl App {
    pub fn downloads_engine(&self) -> &Arc<DownloadEngine> {
        &self.downloads
    }

    pub fn subscribe_downloads(&self) -> broadcast::Receiver<DownloadEvent> {
        self.downloads.subscribe()
    }

    pub fn downloads(&self) -> Result<Vec<DownloadJob>, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.list_for_profile(&profile.id)?)
    }

    pub fn download_settings(&self) -> EngineSettings {
        self.downloads.settings()
    }

    pub fn set_download_settings(&self, settings: EngineSettings) -> Result<(), DownloadError> {
        Ok(self.downloads.update_settings(settings)?)
    }

    pub fn is_offline_mode(&self) -> bool {
        self.downloads.is_offline_mode()
    }

    pub fn set_offline_mode(&self, offline: bool) -> Result<(), DownloadError> {
        self.downloads.set_offline_mode(offline)?;

        if offline {
            self.link.suspend(&self.scope.runtime());
        }

        Ok(())
    }

    pub fn queue_halt(&self) -> Option<QueueHaltReason> {
        self.downloads.queue_halt()
    }

    pub fn enqueue_download(
        &self,
        request: EnqueueRequest,
    ) -> Result<EnqueueOutcome, DownloadError> {
        Ok(self.downloads.enqueue(request)?)
    }

    pub fn enqueue_file_set(
        &self,
        input: FileSetDownloadRequest,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let tag = download_tag(&input.global_key);
        let dir = file_set_relative_dir(
            &input.category,
            &input.series_title,
            &input.unit_title,
            &tag,
        );
        let files = input
            .files
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| FileSetEntry {
                index: u32::try_from(idx).unwrap_or(u32::MAX),
                source: HttpSource {
                    auth: entry.auth,
                    url: entry.url,
                    headers: entry.headers,
                    expected_bytes: entry.expected_bytes,
                    checksum: None,
                },
                relative_path: entry.filename,
            })
            .collect();
        let mut attachments = Vec::new();

        if let Some(cover_url) = input.cover_url {
            let ext = extension_from_url(&cover_url, "jpg");

            attachments.push(Attachment {
                kind: AttachmentKind::Poster,
                relative_path: format!("{dir}/cover.{ext}"),
                source: AttachmentSource::Http(HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: cover_url,
                    headers: input.cover_headers,
                    expected_bytes: None,
                    checksum: None,
                }),
            });
        }

        let source = if input.is_book {
            SourceKind::Book {
                source: input.provider_id.to_string(),
            }
        } else {
            SourceKind::Manga {
                provider: input.provider_id,
            }
        };
        let media_kind = if input.is_book {
            DownloadMediaKind::Book
        } else {
            DownloadMediaKind::MangaChapter
        };

        let payload = if let Some(bytes) = input.inline_epub {
            Payload::InlineFile {
                bytes,
                relative_path: format!("{dir}/book.epub"),
            }
        } else {
            Payload::FileSet(FileSetPayload {
                directory: dir,
                files,
            })
        };

        Ok(self.downloads.enqueue(EnqueueRequest {
            profile_id: profile.id,
            global_key: input.global_key,
            canonical_title: input.title_key,
            canonical_episode: None,
            source,
            metadata: DownloadItemMetadata {
                title: input.unit_title,
                series_title: Some(input.series_title),
                media_kind,
                season: None,
                episode: None,
                chapter: input.chapter,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: Some(input.category),
                media_source_id: None,
                quality_label: None,
            },
            payload,
            attachments,
        })?)
    }

    pub async fn download_online_stream(
        &self,
        input: OnlineStreamDownloadRequest,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let tag = download_tag(&input.global_key);
        let ext = if input.is_hls {
            "ts".to_owned()
        } else {
            extension_from_url(&input.url, "mp4")
        };

        let rel = if let Some(series) = &input.series_title {
            episode_relative_path(
                Some("Online"),
                series,
                input.season,
                input.episode_number,
                &tag,
                &ext,
            )
        } else {
            movie_relative_path(Some("Online"), &input.title, None, &tag, &ext)
        };
        let payload = if input.is_hls {
            Payload::HlsVod(HlsVodPayload {
                playlist_url: input.url,
                headers: input.headers.clone(),
                relative_path: rel.clone(),
                variant_policy: HlsVariantPolicy::HighestBandwidth,
            })
        } else {
            Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: input.url,
                    headers: input.headers.clone(),
                    expected_bytes: None,
                    checksum: None,
                },
                rel.clone(),
            ))
        };
        let attachments = input
            .subtitles
            .into_iter()
            .map(|sub| {
                let lang = sub.language.clone().unwrap_or_else(|| "und".to_owned());
                let sub_ext = normalize_extension(&sub.codec);

                Attachment {
                    kind: AttachmentKind::Subtitle {
                        index: sub.index,
                        language: sub.language,
                        codec: sub.codec,
                        forced: false,
                    },
                    relative_path: sidecar_relative_path(
                        &rel,
                        &format!("{lang}.{}", sub.index),
                        &sub_ext,
                    ),
                    source: AttachmentSource::Http(HttpSource {
                        auth: SourceAuth::Anonymous,
                        url: sub.url,
                        headers: input.headers.clone(),
                        expected_bytes: None,
                        checksum: None,
                    }),
                }
            })
            .collect();
        let media_kind = if input.series_title.is_some() {
            DownloadMediaKind::Episode
        } else {
            DownloadMediaKind::Movie
        };

        Ok(self.downloads.enqueue(EnqueueRequest {
            profile_id: profile.id,
            global_key: input.global_key,
            canonical_title: input.title_key,
            canonical_episode: input.episode,
            source: SourceKind::OnlineStream {
                provider: input.provider,
            },
            metadata: DownloadItemMetadata {
                title: input.title,
                series_title: input.series_title,
                media_kind,
                season: input.season,
                episode: input.episode_number,
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: Some("Online".to_owned()),
                media_source_id: None,
                quality_label: input.quality_label,
            },
            payload,
            attachments,
        })?)
    }

    pub async fn download_debrid_link(
        &self,
        input: DebridDownloadRequest,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        self.enqueue_debrid_link(profile.id, input, SourceAuth::Anonymous, None, None)
    }

    pub(crate) fn enqueue_debrid_link(
        &self,
        profile: ProfileId,
        input: DebridDownloadRequest,
        auth: SourceAuth,
        filename: Option<&str>,
        media_source_id: Option<String>,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let tag = download_tag(&input.global_key);
        let ext = extension_from_url(filename.unwrap_or(&input.url), "mkv");

        let rel = if let Some(series) = &input.series_title {
            episode_relative_path(
                Some("Debrid"),
                series,
                input.season,
                input.episode_number,
                &tag,
                &ext,
            )
        } else {
            movie_relative_path(Some("Debrid"), &input.title, None, &tag, &ext)
        };
        let media_kind = if input.series_title.is_some() {
            DownloadMediaKind::Episode
        } else {
            DownloadMediaKind::Movie
        };

        Ok(self.downloads.enqueue(EnqueueRequest {
            profile_id: profile,
            global_key: input.global_key,
            canonical_title: input.title_key,
            canonical_episode: input.episode,
            source: SourceKind::Debrid {
                provider: input.provider,
            },
            metadata: DownloadItemMetadata {
                title: input.title,
                series_title: input.series_title,
                media_kind,
                season: input.season,
                episode: input.episode_number,
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: Some("Debrid".to_owned()),
                media_source_id,
                quality_label: input.quality_label,
            },
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth,
                    url: input.url,
                    headers: Vec::new(),
                    expected_bytes: input.expected_bytes,
                    checksum: None,
                },
                rel,
            )),
            attachments: Vec::new(),
        })?)
    }

    pub fn pause_download(&self, global_key: &str) -> Result<DownloadJob, DownloadError> {
        Ok(self.downloads.pause(global_key)?)
    }

    pub fn resume_download(&self, global_key: &str) -> Result<DownloadJob, DownloadError> {
        Ok(self.downloads.resume(global_key)?)
    }

    pub fn cancel_download(&self, global_key: &str) -> Result<(), DownloadError> {
        Ok(self.downloads.cancel(global_key)?)
    }

    pub fn remove_download(&self, global_key: &str) -> Result<bool, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.remove_for_profile(&profile.id, global_key)?)
    }

    pub fn local_copy(&self, key: &TitleKey, episode: Option<&EpisodeRef>) -> Option<LocalCopy> {
        let profile = self.active_profile()?;

        self.downloads
            .local_copy(&profile.id, key, episode)
            .ok()
            .flatten()
    }

    pub fn local_copy_by_key(&self, global_key: &str) -> Option<LocalCopy> {
        let profile = self.active_profile()?;

        self.downloads
            .local_copy_by_key(&profile.id, global_key)
            .ok()
            .flatten()
    }

    pub async fn download_episode(
        &self,
        episode: &EpisodeCard,
        _series_title: Option<&str>,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let canonical_title = Some(episode.title_key.clone());
        let canonical_episode = Some(episode.reference.clone());

        if let Some((server, item, version)) = episode.availability.iter().find_map(|avail| {
            if let Availability::ServerItem {
                server,
                item,
                version,
            } = avail
            {
                Some((server.clone(), item.clone(), version.clone()))
            } else {
                None
            }
        }) {
            let (media, media_profile) = self.media_profile()?;

            media_profile.restore(&media).await?;

            let session = media_profile.session(&server)?;

            return enqueue_server_single_item(
                &self.downloads,
                &media_profile,
                &profile.id,
                &session,
                &item,
                version.as_ref(),
                canonical_title,
                canonical_episode,
            )
            .await;
        }

        Err(DownloadError::NotDownloadable)
    }

    pub async fn download_season(
        &self,
        show_key: &TitleKey,
        season: &ServerSeason,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let episodes = season.episodes.snapshot();
        let mut outcomes = Vec::new();

        for mut episode in episodes {
            episode.title_key = show_key.clone();

            if let Ok(outcome) = self.download_episode(&episode, None).await {
                outcomes.push(outcome);
            }
        }

        if outcomes.is_empty() {
            return Err(DownloadError::NotDownloadable);
        }

        Ok(outcomes)
    }

    pub async fn download_title(
        &self,
        key: TitleKey,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        if let TitleKey::Server { server, item } = &key {
            let (media, media_profile) = self.media_profile()?;

            media_profile.restore(&media).await?;

            let session = media_profile.session(server)?;

            return enqueue_server_tree(
                &self.downloads,
                &media_profile,
                &profile.id,
                &session,
                item,
                None,
                Some(key.clone()),
            )
            .await;
        }

        if let Some(view) = self.title(&key) {
            let episodes = view.episodes.snapshot();
            let mut outcomes = Vec::new();

            for episode in &episodes {
                if let Ok(outcome) = self.download_episode(episode, Some(&view.card.title)).await {
                    outcomes.push(outcome);
                }
            }

            if !outcomes.is_empty() {
                return Ok(outcomes);
            }
        }

        Err(DownloadError::NotDownloadable)
    }

    pub fn sync_rules(&self) -> Result<Vec<SyncRuleRecord>, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.list_sync_rules(&profile.id)?)
    }

    pub fn upsert_sync_rule(
        &self,
        mut rule: SyncRuleRecord,
    ) -> Result<SyncRuleRecord, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        rule.profile_id = profile.id;

        Ok(self.downloads.upsert_sync_rule(rule)?)
    }

    pub fn delete_sync_rule(&self, rule_id: u64) -> Result<(), DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.delete_sync_rule(&profile.id, rule_id)?)
    }

    pub async fn sync_now(&self) -> Result<SyncReport, DownloadError> {
        let _sync = match &self.media {
            Some(media) => Some(media.offline_sync.lock().await),
            None => None,
        };
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let pending = self.downloads.pending_offline_ops(Some(&profile.id))?;
        let mut report = SyncReport::default();

        if !pending.is_empty()
            && !self.is_offline_mode()
            && let Ok((media, media_profile)) = self.media_profile()
        {
            if pending
                .iter()
                .filter_map(|op| op.server_id.as_ref())
                .any(|id| media_profile.session(id).is_err())
            {
                let _ = media_profile.restore_saved(&media).await;
            }

            let mut resolved_revisions = Vec::new();

            for op in pending {
                let (Some(server_id), Some(item_id)) = (&op.server_id, &op.server_item_id) else {
                    resolved_revisions.push(op.revision);
                    continue;
                };

                let Ok(session) = media_profile.session(server_id) else {
                    report.failed_ops += 1;
                    continue;
                };

                if let Some(browse) = session.source.browse()
                    && let Ok(Some(remote_item)) = browse.item(item_id).await
                    && let Some(remote_ts) = remote_item
                        .last_played
                        .as_deref()
                        .and_then(parse_server_timestamp)
                    && remote_ts >= op.occurred_at
                {
                    report.skipped_stale_ops += 1;
                    resolved_revisions.push(op.revision);
                    continue;
                }

                match replay_op_to_server(&session, item_id, &op.action, op.occurred_at).await {
                    Ok(()) => {
                        report.replayed_ops += 1;
                        resolved_revisions.push(op.revision);
                    }
                    Err(_) => {
                        report.failed_ops += 1;
                    }
                }
            }

            self.downloads.remove_offline_ops(&resolved_revisions)?;
        }

        if let Ok(tracking) = self.tracking() {
            tracking.wake_trackers();
        }

        if !self.is_offline_mode() {
            report.rules = self.evaluate_sync_rules().await.unwrap_or_default();
        }

        Ok(report)
    }

    pub async fn evaluate_sync_rules(&self) -> Result<SyncRulesReport, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let rules = self.downloads.list_sync_rules(&profile.id)?;
        let mut report = SyncRulesReport::default();

        if rules.is_empty() || self.is_offline_mode() {
            return Ok(report);
        }

        let Ok((media, media_profile)) = self.media_profile() else {
            return Ok(report);
        };

        media_profile.restore(&media).await?;

        for mut rule in rules {
            if !rule.enabled {
                continue;
            }

            report.evaluated += 1;

            let Ok(session) = media_profile.session(&rule.server_id) else {
                continue;
            };
            let Ok(episodes) = collect_rule_episodes(&session, &rule).await else {
                continue;
            };
            let mut filtered: Vec<_> = episodes
                .into_iter()
                .filter(|item| rule.include_specials || item.season != Some(0))
                .collect();

            filtered.sort_by_key(|item| (item.season.unwrap_or(1), item.episode.unwrap_or(0)));

            let desired: Vec<&Item> = match rule.download_filter {
                DownloadFilter::Unwatched => {
                    let iter = filtered.iter().filter(|item| !item.played);

                    if rule.episode_count > 0 {
                        iter.take(rule.episode_count as usize).collect()
                    } else {
                        iter.collect()
                    }
                }
                DownloadFilter::All => {
                    if rule.episode_count > 0 {
                        filtered.iter().take(rule.episode_count as usize).collect()
                    } else {
                        filtered.iter().collect()
                    }
                }
            };
            let desired_keys: Vec<String> = desired
                .iter()
                .map(|item| format!("{}:{}", rule.server_id, item.id))
                .collect();

            for item in desired {
                let global_key = format!("{}:{}", rule.server_id, item.id);

                if self.downloads.get(&global_key)?.is_none()
                    && enqueue_server_single_item(
                        &self.downloads,
                        &media_profile,
                        &profile.id,
                        &session,
                        &item.id,
                        None,
                        Some(item.key.clone()),
                        episode_ref_for_item(item),
                    )
                    .await
                    .is_ok()
                {
                    let _ =
                        self.downloads
                            .link_sync_rule_download(rule.id, &profile.id, &global_key);

                    report.enqueued += 1;
                }
            }

            if rule.download_filter == DownloadFilter::Unwatched {
                let linked = self.downloads.sync_rule_downloads(rule.id, &profile.id)?;

                for key in linked {
                    if !desired_keys.contains(&key) {
                        let _ =
                            self.downloads
                                .unlink_sync_rule_download(rule.id, &profile.id, &key);

                        if self.downloads.remove_for_profile(&profile.id, &key)? {
                            report.removed += 1;
                        }
                    }
                }
            }

            rule.last_executed_at = Some(now_timestamp());

            let _ = self.downloads.upsert_sync_rule(rule);
        }

        Ok(report)
    }

    pub fn record_offline_progress_event(
        &self,
        item: TitleKey,
        server_id: Option<ServerId>,
        server_item_id: Option<ServerItemId>,
        scope: OfflineOpScope,
        action: OfflineOpAction,
        occurred_at: Timestamp,
    ) -> Result<(), DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        self.downloads.record_offline_op(NewOfflineOp {
            profile_id: profile.id,
            item,
            server_id,
            server_item_id,
            scope,
            action,
            occurred_at,
        })?;

        Ok(())
    }

    pub fn reconcile_legacy_downloads(&self) -> Result<(), DownloadError> {
        let _ = CoreRecords::new(&self.scope.store());
        Ok(())
    }
}

async fn enqueue_server_tree(
    downloads: &Arc<DownloadEngine>,
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item_id: &ServerItemId,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
) -> Result<Vec<EnqueueOutcome>, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let root_item = browse
        .item(item_id)
        .await?
        .ok_or(DownloadError::NotDownloadable)?;

    match root_item.kind {
        MediaKind::Movie | MediaKind::Episode => {
            let ep_ref = episode_ref_for_item(&root_item);
            let outcome = enqueue_server_single_item(
                downloads,
                media_profile,
                profile_id,
                session,
                &root_item.id,
                version,
                canonical_title,
                ep_ref,
            )
            .await?;

            Ok(vec![outcome])
        }
        MediaKind::Season | MediaKind::Series => {
            let episodes = collect_children_episodes(browse, &root_item.id, root_item.kind).await?;
            let mut outcomes = Vec::new();

            for ep in episodes {
                let ep_ref = episode_ref_for_item(&ep);

                if let Ok(outcome) = enqueue_server_single_item(
                    downloads,
                    media_profile,
                    profile_id,
                    session,
                    &ep.id,
                    None,
                    canonical_title.clone(),
                    ep_ref,
                )
                .await
                {
                    outcomes.push(outcome);
                }
            }

            if outcomes.is_empty() {
                return Err(DownloadError::NotDownloadable);
            }

            Ok(outcomes)
        }
        _ => Err(DownloadError::NotDownloadable),
    }
}

async fn collect_children_episodes(
    browse: &dyn akaru_servers::Browse,
    parent_id: &ServerItemId,
    parent_kind: MediaKind,
) -> Result<Vec<Item>, DownloadError> {
    let first_page = browse
        .children(
            parent_id,
            PageRequest {
                offset: 0,
                limit: 500,
            },
        )
        .await?;

    if parent_kind == MediaKind::Season {
        return Ok(first_page
            .items
            .into_iter()
            .filter(|item| item.kind == MediaKind::Episode)
            .collect());
    }

    let mut episodes = Vec::new();

    for child in first_page.items {
        match child.kind {
            MediaKind::Episode => episodes.push(child),
            MediaKind::Season => {
                let season_eps = browse
                    .children(
                        &child.id,
                        PageRequest {
                            offset: 0,
                            limit: 500,
                        },
                    )
                    .await?;

                episodes.extend(
                    season_eps
                        .items
                        .into_iter()
                        .filter(|item| item.kind == MediaKind::Episode),
                );
            }
            _ => {}
        }
    }

    Ok(episodes)
}

async fn collect_rule_episodes(
    session: &ServerSession,
    rule: &SyncRuleRecord,
) -> Result<Vec<Item>, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let kind = match rule.target_type {
        SyncTarget::Show => MediaKind::Series,
        SyncTarget::Season => MediaKind::Season,
        SyncTarget::Collection | SyncTarget::Playlist => {
            let page = browse
                .playlist_items(
                    &rule.rating_key,
                    PageRequest {
                        offset: 0,
                        limit: 500,
                    },
                )
                .await?;

            return Ok(page.items);
        }
    };

    collect_children_episodes(browse, &rule.rating_key, kind).await
}

#[allow(clippy::too_many_arguments)]
async fn enqueue_server_single_item(
    downloads: &Arc<DownloadEngine>,
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item_id: &ServerItemId,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
    canonical_episode: Option<EpisodeRef>,
) -> Result<EnqueueOutcome, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let item = browse
        .item(item_id)
        .await?
        .ok_or(DownloadError::NotDownloadable)?;
    let request = prepare_server_item(
        media_profile,
        profile_id,
        session,
        &item,
        version,
        canonical_title,
        canonical_episode,
        true,
    )
    .await?;
    Ok(downloads.enqueue(request)?)
}

pub mod trip;

#[allow(clippy::too_many_arguments)]
async fn prepare_server_item(
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item: &Item,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
    canonical_episode: Option<EpisodeRef>,
    include_extras: bool,
) -> Result<EnqueueRequest, DownloadError> {
    let resolver = session
        .source
        .download_resolve()
        .ok_or(DownloadError::NotDownloadable)?;

    let parts = resolver.resolve(&item.id, version).await?;

    if parts.is_empty() {
        return Err(DownloadError::NoDownloadableParts);
    }

    let global_key = format!("{}:{}", session.id, item.id);
    let tag = download_tag(&global_key);
    let server_name = media_profile
        .summaries()
        .into_iter()
        .find(|summary| summary.id == session.id)
        .map(|summary| summary.name)
        .unwrap_or_else(|| session.id.to_string());
    let backend = session.source.profile().backend;

    if backend == ServerBackend::Plex {
        media_profile
            .plex_watch_threshold(&session.id, Some(session))
            .await;
    }

    let first_ext = extension_from_url(parts[0].stream.as_ref(), "mkv");

    let primary_rel = match item.kind {
        MediaKind::Movie => movie_relative_path(None, &item.title, item.year, &tag, &first_ext),
        _ => episode_relative_path(
            None,
            item.series_title.as_deref().unwrap_or(&item.title),
            item.season,
            item.episode,
            &tag,
            &first_ext,
        ),
    };
    let mut part_payloads = Vec::with_capacity(parts.len());

    for (idx, part) in parts.iter().enumerate() {
        let ext = extension_from_url(part.stream.as_ref(), &first_ext);
        let relative_path = if idx == 0 {
            primary_rel.clone()
        } else {
            part_relative_path(&primary_rel, idx, &tag, &ext)
        };

        part_payloads.push(HttpPartPayload {
            source: HttpSource {
                auth: SourceAuth::Server(session.id.clone()),
                url: part.stream.to_string(),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            },
            relative_path,
            duration_ms: part
                .duration
                .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
            offset_ms: u64::try_from(part.offset.as_millis()).unwrap_or(u64::MAX),
        });
    }

    let mut additional_parts = part_payloads.split_off(1);
    let primary = part_payloads.remove(0);
    let mut attachments = Vec::new();
    let mut quality_label = None;

    if include_extras
        && let Some(init) = session.source.playback_init()
        && let Ok(playback) = init
            .initialize(&PlaybackRequest {
                item: item.id.clone(),
                version: version.cloned(),
                ..PlaybackRequest::new(item.id.clone())
            })
            .await
    {
        if let Some(selected_ver) = playback
            .selected
            .as_ref()
            .and_then(|id| playback.versions.iter().find(|v| &v.id == id))
        {
            let res = selected_ver.height.map(|h| format!("{h}p"));

            quality_label = match (res, &selected_ver.name) {
                (Some(r), Some(n)) => Some(format!("{r} · {n}")),
                (Some(r), None) => Some(r),
                (None, Some(n)) => Some(n.clone()),
                (None, None) => None,
            };

            for sub in &selected_ver.subtitles {
                let Some(url) = &sub.external_url else {
                    continue;
                };
                let lang = sub.language.clone().unwrap_or_else(|| "und".to_owned());
                let sub_ext = normalize_extension(&sub.codec);

                attachments.push(Attachment {
                    kind: AttachmentKind::Subtitle {
                        index: sub.index,
                        language: sub.language.clone(),
                        codec: sub.codec.clone(),
                        forced: sub.forced,
                    },
                    relative_path: sidecar_relative_path(
                        &primary_rel,
                        &format!("{lang}.{}", sub.index),
                        &sub_ext,
                    ),
                    source: AttachmentSource::Http(HttpSource {
                        auth: SourceAuth::Server(session.id.clone()),
                        url: url.to_string(),
                        headers: Vec::new(),
                        expected_bytes: None,
                        checksum: None,
                    }),
                });
            }
        }

        if !playback.markers.is_empty() {
            let markers: Vec<_> = playback
                .markers
                .iter()
                .map(|m| SavedChapterMarker {
                    kind: m.kind.clone(),
                    start_ms: u64::try_from(m.start.as_millis()).unwrap_or(u64::MAX),
                    end_ms: u64::try_from(m.end.as_millis()).unwrap_or(u64::MAX),
                })
                .collect();

            if let Ok(json_bytes) = serde_json::to_vec(&markers) {
                attachments.push(Attachment {
                    kind: AttachmentKind::Chapters,
                    relative_path: sidecar_relative_path(&primary_rel, "chapters", "json"),
                    source: AttachmentSource::InlineBytes(json_bytes),
                });
            }
        }
    }

    if include_extras
        && let Some(poster) = &item.artwork.poster
        && let Ok(url) = session.source.endpoint().map_or_else(
            || Err(ServerError::NoEndpoint),
            |base| {
                base.join(poster.trim_start_matches('/'))
                    .map_err(|_| ServerError::InvalidInput {
                        field: "poster URL",
                    })
            },
        )
    {
        attachments.push(Attachment {
            kind: AttachmentKind::Poster,
            relative_path: media_folder_attachment_path(&primary_rel, "poster", "jpg"),
            source: AttachmentSource::Http(HttpSource {
                auth: SourceAuth::Server(session.id.clone()),
                url: url.to_string(),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            }),
        });
    }

    Ok(EnqueueRequest {
        profile_id: profile_id.clone(),
        global_key,
        canonical_title: canonical_title.or_else(|| Some(item.key.clone())),
        canonical_episode,
        source: SourceKind::MediaServer {
            server_id: session.id.clone(),
            backend,
            server_name,
        },
        metadata: DownloadItemMetadata {
            title: item.title.clone(),
            series_title: item.series_title.clone(),
            media_kind: if item.kind == MediaKind::Movie {
                DownloadMediaKind::Movie
            } else {
                DownloadMediaKind::Episode
            },
            season: item.season,
            episode: item.episode,
            chapter: None,
            year: item.year,
            duration_ms: item
                .duration
                .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
            server_id: Some(session.id.clone()),
            server_item_id: Some(item.id.clone()),
            library_id: item.library.as_ref().map(|id| id.to_string()),
            library_title: None,
            media_source_id: version.map(|id| id.to_string()),
            quality_label,
        },
        payload: Payload::HttpFile(HttpFilePayload {
            primary,
            additional_parts: std::mem::take(&mut additional_parts),
        }),
        attachments,
    })
}

async fn replay_op_to_server(
    session: &ServerSession,
    item_id: &ServerItemId,
    action: &OfflineOpAction,
    recorded_at: Timestamp,
) -> Result<(), DownloadError> {
    let backend = session.source.profile().backend;

    match action {
        OfflineOpAction::Watched | OfflineOpAction::Unwatched => {
            let watch = session
                .source
                .watch_state()
                .ok_or(DownloadError::NotDownloadable)?;

            watch
                .set_watched(item_id, matches!(action, OfflineOpAction::Watched))
                .await?;
        }
        OfflineOpAction::Progress {
            position_ms,
            duration_ms,
        }
        | OfflineOpAction::Completed {
            position_ms,
            duration_ms,
        } => {
            let position = std::time::Duration::from_millis(*position_ms);
            let duration = duration_ms.map(std::time::Duration::from_millis);

            if backend == ServerBackend::Plex {
                let report = session
                    .source
                    .playback_report()
                    .ok_or(DownloadError::NotDownloadable)?;
                let completed = matches!(action, OfflineOpAction::Completed { .. });
                let mut update = PlaybackUpdate::new(item_id.clone(), PlaybackState::Stopped);

                update.position = if completed {
                    duration.unwrap_or(position)
                } else {
                    position
                };
                update.duration = duration;
                update.play_session = Some(Uuid::new_v4().to_string());
                if !completed
                    && !position.is_zero()
                    && duration.is_none_or(|total| position < total)
                {
                    update.state = PlaybackState::Started;

                    let _ = report.report(&update).await;

                    update.state = PlaybackState::Stopped;
                }
                report.report_offline(&update, recorded_at).await?;

                if completed {
                    session
                        .source
                        .watch_state()
                        .ok_or(DownloadError::NotDownloadable)?
                        .set_watched(item_id, true)
                        .await?;
                }
            } else {
                let report = session
                    .source
                    .playback_report()
                    .ok_or(DownloadError::NotDownloadable)?;
                let mut start = PlaybackUpdate::new(item_id.clone(), PlaybackState::Started);

                start.position = position;
                start.duration = duration;
                start.method = PlayMethod::DirectPlay;
                report.report(&start).await?;

                let mut stop = PlaybackUpdate::new(item_id.clone(), PlaybackState::Stopped);

                stop.position = position;
                stop.duration = duration;
                stop.method = PlayMethod::DirectPlay;
                report.report(&stop).await?;
            }
        }
    }

    Ok(())
}

fn parse_server_timestamp(raw: &str) -> Option<Timestamp> {
    let trimmed = raw.trim();

    if let Ok(epoch) = trimmed.parse::<i64>() {
        let millis = if epoch < 10_000_000_000 {
            epoch.saturating_mul(1000)
        } else {
            epoch
        };

        return Some(Timestamp::from_unix_millis(millis));
    }

    let dt = OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc3339).ok()?;
    let millis = i64::try_from(dt.unix_timestamp_nanos() / 1_000_000).ok()?;

    Some(Timestamp::from_unix_millis(millis))
}

fn episode_ref_for_item(item: &Item) -> Option<EpisodeRef> {
    match item.kind {
        MediaKind::Movie => Some(EpisodeRef::Movie),
        MediaKind::Episode => match (item.season, item.episode) {
            (Some(0), Some(num)) => Some(EpisodeRef::Special {
                code: akaru_types::SpecialCode::new(format!("s00e{num}")),
            }),
            (_, Some(num)) => Some(EpisodeRef::Main { number: num }),
            _ => None,
        },
        _ => None,
    }
}

fn now_timestamp() -> Timestamp {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    Timestamp::from_unix_millis(millis)
}

pub fn format_download_state(state: &DownloadState) -> String {
    match state {
        DownloadState::Queued => "Queued".to_owned(),
        DownloadState::Waiting { reason } => match reason {
            akaru_downloads::WaitReason::ServerLimit { server_name } => {
                format!("Waiting for {server_name}")
            }
            akaru_downloads::WaitReason::HostLimit { host } => format!("Waiting for {host}"),
            akaru_downloads::WaitReason::GlobalLimit => "Waiting for queue slot".to_owned(),
            akaru_downloads::WaitReason::Offline => "Waiting for connection (Offline)".to_owned(),
            akaru_downloads::WaitReason::DiskFull { .. } => "Disk full".to_owned(),
            akaru_downloads::WaitReason::RateLimited { .. } => "Rate limited".to_owned(),
        },
        DownloadState::Running => "Downloading".to_owned(),
        DownloadState::Paused => "Paused".to_owned(),
        DownloadState::Failed { error, .. } => format!("Failed: {error}"),
        DownloadState::Completed => "Completed".to_owned(),
    }
}
