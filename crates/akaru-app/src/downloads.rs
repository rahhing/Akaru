mod credentials;
mod file_sets;
mod model;
mod offline;
mod saved_episode;
mod saved_titles;
mod server_items;
mod sync_rules;
pub mod trip;

use std::sync::Arc;

use akaru_core::{DomainEvent, records::CoreRecords};
use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, DownloadEngine, DownloadEvent,
    DownloadItemMetadata, DownloadJob, DownloadMediaKind, DownloadState, EngineSettings,
    EnqueueOutcome, EnqueueRequest, HlsVariantPolicy, HlsVodPayload, HttpFilePayload, HttpSource,
    LocalCopy, MobileData, Payload, QueueHaltReason, SourceAuth, SourceKind, download_tag,
    episode_relative_path, extension_from_url, movie_relative_path, normalize_extension,
    sidecar_relative_path,
};
use akaru_types::{EpisodeRef, ExtensionId, LocalFileId, ProfileId, TitleKey};
use tokio::sync::broadcast;

pub(crate) use self::credentials::ServerCredentials;
pub use self::{
    model::{
        DebridDownloadRequest, DownloadError, FileSetDownloadFile, FileSetDownloadRequest,
        OnlineStreamDownloadRequest, OnlineSubtitleSpec, SyncReport, SyncRulesReport,
    },
    saved_episode::SavedEpisode,
};
use crate::{App, EpisodeCard};

const SAVED_COPY: &str = "download:";

pub(crate) fn saved_copy_id(global_key: &str) -> LocalFileId {
    LocalFileId::new(format!("{SAVED_COPY}{global_key}"))
}

pub(crate) fn saved_copy_key(file: &LocalFileId) -> Option<&str> {
    file.as_str().strip_prefix(SAVED_COPY)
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

    pub fn mobile_data(&self) -> MobileData {
        self.downloads.mobile_data()
    }

    pub fn set_mobile_data(&self, mobile_data: MobileData) -> Result<(), DownloadError> {
        Ok(self.downloads.set_mobile_data(mobile_data)?)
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

    pub fn saved_episode(&self, episode: &EpisodeCard) -> Option<LocalCopy> {
        let profile = self.active_profile()?;

        self.downloads
            .find_local_copy(&profile.id, |job| {
                SavedEpisode::of(job).matches(&episode.title_key, episode)
            })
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

    pub fn reconcile_legacy_downloads(&self) -> Result<(), DownloadError> {
        let _ = CoreRecords::new(&self.scope.store());
        Ok(())
    }
}

pub fn format_download_state(state: &DownloadState) -> String {
    match state {
        DownloadState::Queued => "Queued".to_owned(),
        DownloadState::Waiting { reason } => match reason {
            akaru_downloads::WaitReason::ServerLimit { server_name } => {
                format!("Waiting for {server_name}")
            }
            akaru_downloads::WaitReason::HostLimit { host } => format!("Waiting for {host}"),
            akaru_downloads::WaitReason::GlobalLimit => "Waiting for its turn".to_owned(),
            akaru_downloads::WaitReason::Offline => "Waiting for a connection".to_owned(),
            akaru_downloads::WaitReason::DiskFull { .. } => "Waiting, the disk is full".to_owned(),
            akaru_downloads::WaitReason::RateLimited { .. } => {
                "Waiting, the server is busy".to_owned()
            }
            akaru_downloads::WaitReason::NoWifi => "Waiting for Wi-Fi".to_owned(),
            akaru_downloads::WaitReason::LowData => "Waiting, the device is saving data".to_owned(),
        },
        DownloadState::Running => "Downloading".to_owned(),
        DownloadState::Paused => "Paused".to_owned(),
        DownloadState::Failed {
            error,
            next_retry_at: Some(_),
            ..
        } => format!("Trying again: {error}"),
        DownloadState::Failed { error, .. } => format!("Failed: {error}"),
        DownloadState::Completed => "Saved".to_owned(),
    }
}
