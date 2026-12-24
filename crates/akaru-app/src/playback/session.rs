use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_device::Device;
use akaru_downloads::{AttachmentKind, DownloadEngine, LocalCopy};
use akaru_servers::{
    MediaKind, PlayMethod, PlaybackState, PlaybackUpdate, PreviewIndex, ServerFeature,
    ServerSession,
};
use serde::Deserialize;
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

use super::{
    cues::EpisodeLocation,
    model::{
        PlayOptions, PlaybackCue, PlaybackPart, PlaybackSource, PlaybackSubtitle, RequestHeader,
    },
    prepare::headers,
    reporting::Reporting,
};
use crate::{
    ArtworkSet, MediaDuration, MediaError, ProfileId, SeriesEpisode, ServerId, ServerItemId,
    TitleKey, TitleShaderPreferences, TrackingPlayback, VersionId, context::media_time,
    media::MediaProfile,
};

#[derive(Clone)]
pub(crate) struct LocalPlaybackTarget {
    pub(crate) device: Device,
    pub(crate) downloads: Arc<DownloadEngine>,
    pub(crate) profile_id: ProfileId,
    pub(crate) server_id: Option<ServerId>,
    pub(crate) server_item_id: Option<ServerItemId>,
}

pub struct PlaybackSession {
    pub source: PlaybackSource,
    pub(super) profile: Weak<MediaProfile>,
    pub(super) session: Weak<ServerSession>,
    pub(super) key: TitleKey,
    pub(super) episode_location: EpisodeLocation,
    pub(super) episode: Option<SeriesEpisode>,
    pub(super) artwork: ArtworkSet,
    pub(super) audio_artist: Option<String>,
    pub(super) update: PlaybackUpdate,
    pub(super) plex_threshold: Option<u8>,
    pub(super) reporting: Arc<Mutex<Reporting>>,
    pub(super) loading: AtomicBool,
    pub(super) tracking: Option<Arc<TrackingPlayback>>,
    pub(super) shader_preferences: Option<TitleShaderPreferences>,
    pub(super) local_target: Option<LocalPlaybackTarget>,
}

impl PlaybackSession {
    pub fn shader_preferences(&self) -> Option<&TitleShaderPreferences> {
        self.shader_preferences.as_ref()
    }

    pub(crate) async fn from_local_copy(
        copy: &LocalCopy,
        key: TitleKey,
        options: PlayOptions,
        profile: Weak<MediaProfile>,
        session: Weak<ServerSession>,
        local_target: LocalPlaybackTarget,
        tracking: Option<Arc<TrackingPlayback>>,
    ) -> Result<Self, MediaError> {
        let job = local_target.downloads.get(&copy.global_key).ok().flatten();
        let server_decides_watched = session
            .upgrade()
            .is_some_and(|session| session.supports(ServerFeature::ServerDecidesWatched))
            || matches!(
                job.as_ref().map(|job| &job.source),
                Some(akaru_downloads::SourceKind::MediaServer { backend, .. })
                    if ServerFeature::baseline(*backend).contains(&ServerFeature::ServerDecidesWatched)
            );
        let mut parts = Vec::with_capacity(1 + copy.part_paths.len());

        for (index, path) in std::iter::once(&copy.primary_path)
            .chain(copy.part_paths.iter())
            .enumerate()
        {
            let url = Url::from_file_path(path).map_err(|()| MediaError::NotPlayable)?;

            let timing = match job.as_ref().map(|job| &job.payload) {
                Some(akaru_downloads::Payload::HttpFile(file)) if server_decides_watched => {
                    if index == 0 {
                        Some(&file.primary)
                    } else {
                        file.additional_parts.get(index - 1)
                    }
                }
                _ => None,
            };
            let duration = timing.and_then(|part| part.duration_ms).or_else(|| {
                (index == 0 && (!server_decides_watched || copy.part_paths.is_empty()))
                    .then_some(copy.metadata.duration_ms)
                    .flatten()
            });

            parts.push(PlaybackPart {
                url: url.into(),
                headers: Vec::new(),
                duration: duration.map(MediaDuration::from_millis),
                timeline_offset: MediaDuration::from_millis(
                    timing.map_or(0, |part| part.offset_ms),
                ),
            });
        }

        let mut subtitles = Vec::new();
        let mut cues = Vec::new();

        for attachment in &copy.attachments {
            match &attachment.kind {
                AttachmentKind::Subtitle {
                    index,
                    language,
                    codec,
                    forced,
                } => {
                    if let Ok(url) = Url::from_file_path(&attachment.path) {
                        subtitles.push(PlaybackSubtitle {
                            index: *index,
                            codec: codec.clone(),
                            language: language.clone(),
                            forced: *forced,
                            url: Some(url.into()),
                            headers: Vec::new(),
                        });
                    }
                }
                AttachmentKind::Chapters => {
                    if let Ok(bytes) = std::fs::read(&attachment.path)
                        && let Ok(markers) =
                            serde_json::from_slice::<Vec<ChapterMarkerJson>>(&bytes)
                    {
                        cues.extend(markers.into_iter().map(|marker| PlaybackCue {
                            kind: marker.kind,
                            start: MediaDuration::from_millis(marker.start_ms),
                            end: MediaDuration::from_millis(marker.end_ms),
                        }));
                    }
                }
                _ => {}
            }
        }

        let start = options
            .start
            .or_else(|| {
                tracking
                    .as_ref()
                    .and_then(|run| run.resume().ok())
                    .and_then(|state| state.resume.map(|point| point.position))
            })
            .unwrap_or_default();
        let version = VersionId::new(
            copy.metadata
                .media_source_id
                .clone()
                .unwrap_or_else(|| copy.global_key.clone()),
        );
        let duration = copy
            .metadata
            .duration_ms
            .map(Duration::from_millis)
            .or_else(|| {
                let last = parts.last()?;

                Some(Duration::from(last.timeline_offset).saturating_add(last.duration?.into()))
            });
        let item_id = copy
            .metadata
            .server_item_id
            .clone()
            .unwrap_or_else(|| ServerItemId::new(copy.global_key.clone()));
        let kind = match copy.metadata.media_kind {
            akaru_downloads::DownloadMediaKind::Movie => MediaKind::Movie,
            akaru_downloads::DownloadMediaKind::Episode => MediaKind::Episode,
            _ => MediaKind::Unknown,
        };

        let initial_part = parts
            .iter()
            .rposition(|part| part.timeline_offset.as_millis() > 0 && part.timeline_offset <= start)
            .unwrap_or_default();
        let start_in_part = MediaDuration::from_millis(
            start
                .as_millis()
                .saturating_sub(parts[initial_part].timeline_offset.as_millis()),
        );

        let source = PlaybackSource {
            title: copy.metadata.title.clone(),
            parts,
            initial_part: initial_part.try_into().unwrap_or_default(),
            start_in_part,
            version: version.clone(),
            available_versions: vec![version],
            method: PlayMethod::DirectPlay,
            subtitles,
            cues,
            audio_stream: options.audio_stream,
            subtitle_stream: options.subtitle_stream,
        };
        let location = EpisodeLocation {
            kind,
            parent: None,
            series: None,
            season: copy.metadata.season,
            episode: copy.metadata.episode,
        };

        let mut playback = Self::from_local_source(
            source,
            key,
            profile,
            session,
            local_target,
            tracking,
            location,
        );

        playback.update.item = item_id;
        playback.update.position = start.into();
        playback.update.duration = duration;
        if server_decides_watched {
            playback.attach_plex().await;
        }

        Ok(playback)
    }

    pub(crate) fn from_local_source(
        source: PlaybackSource,
        key: TitleKey,
        profile: Weak<MediaProfile>,
        session: Weak<ServerSession>,
        local_target: LocalPlaybackTarget,
        tracking: Option<Arc<TrackingPlayback>>,
        episode_location: EpisodeLocation,
    ) -> Self {
        let item = local_target
            .server_item_id
            .clone()
            .unwrap_or_else(|| ServerItemId::new(source.version.as_str()));
        let reporting = Reporting::new(&local_target.device, source.method);

        Self {
            update: PlaybackUpdate {
                item,
                state: PlaybackState::Started,
                position: source.start_in_part.into(),
                duration: None,
                play_session: None,
                live_stream: None,
                version: Some(source.version.clone()),
                method: PlayMethod::DirectPlay,
                audio_stream: source.audio_stream,
                subtitle_stream: source.subtitle_stream,
            },
            source,
            profile,
            session,
            key,
            episode_location,
            plex_threshold: None,
            reporting: Arc::new(Mutex::new(reporting)),
            loading: AtomicBool::new(false),
            tracking,
            episode: None,
            artwork: ArtworkSet::default(),
            audio_artist: None,
            shader_preferences: None,
            local_target: Some(local_target),
        }
    }

    pub(crate) async fn attach_plex(&mut self) {
        let Some(target) = &self.local_target else {
            return;
        };
        let (Some(server), Some(item)) = (&target.server_id, &target.server_item_id) else {
            return;
        };
        let session = self
            .session
            .upgrade()
            .filter(|_| !target.downloads.is_offline_mode());

        self.key = TitleKey::Server {
            server: server.clone(),
            item: item.clone(),
        };
        self.update.play_session = Some(Uuid::new_v4().to_string());
        self.plex_threshold = Some(if let Some(profile) = self.profile.upgrade() {
            if let Some(row) = profile.items.read().get(&self.key) {
                self.episode_location = EpisodeLocation::from(row);
            }
            profile
                .plex_watch_threshold(server, session.as_deref())
                .await
        } else {
            90
        });
    }

    pub fn set_loading(&self, loading: bool) {
        self.loading.store(loading, Ordering::Relaxed);
    }

    pub fn plex_watch_threshold(&self) -> Option<u8> {
        self.plex_threshold
    }

    pub fn is_local_copy(&self) -> bool {
        self.local_target.is_some()
    }

    pub(crate) fn with_shader_preferences(
        mut self,
        preferences: Option<TitleShaderPreferences>,
    ) -> Self {
        self.shader_preferences = preferences;
        self
    }

    pub fn tracking(&self) -> Option<&Arc<TrackingPlayback>> {
        self.tracking.as_ref()
    }

    pub fn duration(&self) -> Option<MediaDuration> {
        self.update.duration.map(media_time)
    }

    pub fn key(&self) -> &TitleKey {
        &self.key
    }

    pub fn episode(&self) -> Option<&SeriesEpisode> {
        self.episode.as_ref()
    }

    pub fn shares_series(&self, other: &Self) -> bool {
        let (
            TitleKey::Server { server, .. },
            TitleKey::Server {
                server: other_server,
                ..
            },
        ) = (&self.key, &other.key)
        else {
            return false;
        };

        server == other_server
            && self.episode_location.series.is_some()
            && self.episode_location.series == other.episode_location.series
    }

    pub fn artwork(&self) -> &ArtworkSet {
        &self.artwork
    }

    pub fn is_audio(&self) -> bool {
        self.episode_location.kind == MediaKind::Track
    }

    pub fn audio_artist(&self) -> Option<&str> {
        self.audio_artist.as_deref()
    }

    pub(crate) fn episode_location(&self) -> &EpisodeLocation {
        &self.episode_location
    }

    pub(crate) fn connection(&self) -> Result<(Arc<MediaProfile>, Arc<ServerSession>), MediaError> {
        let profile = self.profile.upgrade().ok_or(crate::ScopeClosed)?;
        let session = self
            .session
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;

        profile.ensure_current(&session)?;

        Ok((profile, session))
    }

    pub fn stream_headers(&self, url: &url::Url) -> Result<Vec<RequestHeader>, MediaError> {
        let (_, session) = self.connection()?;

        Ok(headers(&session, url, self.update.play_session.as_deref())?)
    }

    pub async fn seek_previews(&self, part: u32) -> Result<Option<PreviewIndex>, MediaError> {
        let (profile, session) = self.connection()?;
        let item = self.update.item.clone();
        let version = self.source.version.clone();

        profile
            .run(async move {
                let Some(previews) = session.source.seek_previews() else {
                    return Ok(None);
                };

                Ok(previews
                    .seek_previews(&item, &version, part as usize)
                    .await?)
            })
            .await
    }

    pub async fn original_file(&self, part: u32) -> Result<Option<Url>, MediaError> {
        let (profile, session) = self.connection()?;
        let item = self.update.item.clone();
        let version = self.source.version.clone();

        profile
            .run(async move {
                let Some(previews) = session.source.seek_previews() else {
                    return Ok(None);
                };

                Ok(previews
                    .original_file(&item, &version, part as usize)
                    .await?)
            })
            .await
    }
}

#[derive(Deserialize)]
struct ChapterMarkerJson {
    kind: String,
    start_ms: u64,
    end_ms: u64,
}
