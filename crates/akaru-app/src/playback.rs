mod cues;

use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use akaru_downloads::{
    AttachmentKind, DownloadEngine, DownloadMediaKind, LocalCopy, NewOfflineOp, OfflineOpAction,
    OfflineOpScope,
};
use akaru_servers::{
    Item, MediaKind, PlayMethod, PlaybackRequest, PlaybackState, PlaybackUpdate, PreviewIndex,
    ServerFeature, ServerSession,
};
use akaru_types::IdLinks;
use serde::Deserialize;
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

pub(crate) use self::cues::{EpisodeLocation, SkipKind};
use self::cues::{aniskip_cues, merge_cues};
use crate::{
    ArtworkSet, MediaDuration, MediaError, PlaybackIdentity, ProfileId, SeriesEpisode,
    ServerBackend, ServerError, ServerId, ServerItemId, Timestamp, TitleKey,
    TitleShaderPreferences, TmdbKind, TrackingPlayback, VersionId,
    catalog_graph::cached_roots,
    context::{capability, media_time, scope_keys},
    media::{Media, MediaProfile},
    shader_preferences::server_title,
};

const REPORT_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum PlayLinkError {
    #[error("no connected server has a matching title")]
    NoMatchingTitle,
    #[error("activate the profile requested by this playback link first")]
    ProfileRequired,
    #[error(transparent)]
    Media(#[from] MediaError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayOptions {
    pub version: Option<VersionId>,
    pub max_bitrate: Option<u32>,
    pub start: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub burn_subtitles: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct RequestHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackPart {
    pub url: String,
    pub headers: Vec<RequestHeader>,
    pub duration: Option<MediaDuration>,
    pub timeline_offset: MediaDuration,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackSubtitle {
    pub index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub forced: bool,
    pub url: Option<String>,
    pub headers: Vec<RequestHeader>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackCue {
    pub kind: String,
    pub start: MediaDuration,
    pub end: MediaDuration,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackSource {
    pub title: String,
    pub parts: Vec<PlaybackPart>,
    pub initial_part: u32,
    pub start_in_part: MediaDuration,
    pub version: VersionId,
    pub available_versions: Vec<VersionId>,
    pub method: PlayMethod,
    pub subtitles: Vec<PlaybackSubtitle>,
    pub cues: Vec<PlaybackCue>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

impl PlaybackSource {
    pub(crate) fn local(
        title: String,
        url: url::Url,
        file: &crate::LocalFileId,
        options: PlayOptions,
    ) -> Self {
        let version = VersionId::new(file.as_str());

        Self {
            title,
            parts: vec![PlaybackPart {
                url: url.into(),
                headers: Vec::new(),
                duration: None,
                timeline_offset: MediaDuration::default(),
            }],
            initial_part: 0,
            start_in_part: options.start.unwrap_or_default(),
            version: version.clone(),
            available_versions: vec![version],
            method: PlayMethod::DirectPlay,
            subtitles: Vec::new(),
            cues: Vec::new(),
            audio_stream: options.audio_stream,
            subtitle_stream: options.subtitle_stream,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEvent {
    Started,
    Playing,
    Paused,
    Seeked,
    Stopped,
    Completed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaybackProgress {
    pub position: MediaDuration,
    pub duration: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

#[derive(Clone)]
pub(crate) struct LocalPlaybackTarget {
    pub(crate) downloads: Arc<DownloadEngine>,
    pub(crate) profile_id: ProfileId,
    pub(crate) server_id: Option<ServerId>,
    pub(crate) server_item_id: Option<ServerItemId>,
}

pub struct PlaybackSession {
    pub source: PlaybackSource,
    profile: Weak<MediaProfile>,
    session: Weak<ServerSession>,
    key: TitleKey,
    episode_location: EpisodeLocation,
    episode: Option<SeriesEpisode>,
    artwork: ArtworkSet,
    audio_artist: Option<String>,
    update: PlaybackUpdate,
    plex_threshold: Option<u8>,
    reporting: Arc<Mutex<Reporting>>,
    tracking: Option<Arc<TrackingPlayback>>,
    shader_preferences: Option<TitleShaderPreferences>,
    local_target: Option<LocalPlaybackTarget>,
}

#[derive(Default)]
struct Reporting {
    last: Option<(PlaybackState, Instant)>,
    end: Option<PlaybackEvent>,
    delivered_below: bool,
    crossed: bool,
    watched: bool,
    settled: bool,
    pending_progress: Option<u64>,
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
        let plex = session
            .upgrade()
            .is_some_and(|session| session.source.profile().backend == ServerBackend::Plex)
            || matches!(
                job.as_ref().map(|job| &job.source),
                Some(akaru_downloads::SourceKind::MediaServer {
                    backend: ServerBackend::Plex,
                    ..
                })
            );
        let mut parts = Vec::with_capacity(1 + copy.part_paths.len());

        for (index, path) in std::iter::once(&copy.primary_path)
            .chain(copy.part_paths.iter())
            .enumerate()
        {
            let url = Url::from_file_path(path).map_err(|()| MediaError::NotPlayable)?;

            let timing = match job.as_ref().map(|job| &job.payload) {
                Some(akaru_downloads::Payload::HttpFile(file)) if plex => {
                    if index == 0 {
                        Some(&file.primary)
                    } else {
                        file.additional_parts.get(index - 1)
                    }
                }
                _ => None,
            };
            let duration = timing.and_then(|part| part.duration_ms).or_else(|| {
                (index == 0 && (!plex || copy.part_paths.is_empty()))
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
        if plex {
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
            reporting: Arc::new(Mutex::new(Reporting::default())),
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

    pub async fn report(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
    ) -> Result<(), MediaError> {
        let mut reporting = self.reporting.clone().lock_owned().await;

        if self
            .profile
            .upgrade()
            .is_some_and(|profile| profile.profile.cancellation().is_cancelled())
        {
            return Err(crate::ScopeClosed.into());
        }

        let target = self.local_target.clone();
        let connection = self.connection();
        let offline = target
            .as_ref()
            .is_some_and(|target| target.downloads.is_offline_mode() || connection.is_err());

        if target.is_none()
            && let Err(error) = connection
        {
            return Err(error);
        }

        let mut update = self.update.clone();

        update.duration = progress.duration.map(Duration::from).or(update.duration);
        update.position = update.duration.map_or(progress.position.into(), |total| {
            Duration::from(progress.position).min(total)
        });
        update.audio_stream = progress.audio_stream.or(update.audio_stream);
        update.subtitle_stream = progress.subtitle_stream.or(update.subtitle_stream);

        let reached = self
            .plex_threshold
            .zip(update.duration)
            .and_then(|(percent, duration)| {
                let total = duration.as_millis();
                (total > 0)
                    .then(|| update.position.as_millis() * 100 >= total * u128::from(percent))
            });
        let plex = self.plex_threshold.is_some();
        let key = self.key.clone();

        if let Some(end) = reporting.end {
            let upgrade =
                plex && end == PlaybackEvent::Stopped && event == PlaybackEvent::Completed;

            if end != event && !upgrade {
                return Err(MediaError::PlaybackStopped);
            }
            if reporting.settled || (!upgrade && !reporting.watched) {
                return Ok(());
            }
        }
        reporting.watched |= reached == Some(true) || event == PlaybackEvent::Completed;

        if let Some(tracking) = &self.tracking {
            let _outcome = tracking.report(
                event,
                PlaybackProgress {
                    position: media_time(update.position),
                    duration: update.duration.map(media_time),
                    ..progress
                },
            );
        }

        update.state = reporting.state(event);
        if offline && let Some(target) = &target {
            return reporting.report_offline(
                target,
                self.profile.upgrade().as_deref(),
                key,
                event,
                &update,
                plex,
            );
        }

        let (profile, session) = connection?;
        let owner = profile.clone();

        profile
            .run(async move {
                let result = reporting
                    .report_online(&owner, &session, &key, event, &update, reached)
                    .await;

                if let Some(target) = target {
                    if result.is_err() {
                        return reporting.report_offline(
                            &target,
                            Some(&owner),
                            key,
                            event,
                            &update,
                            plex,
                        );
                    }
                    if let Some(revision) = reporting.pending_progress.take() {
                        let _ = target.downloads.remove_offline_ops(&[revision]);
                    }
                }

                result
            })
            .await
    }
}

impl Reporting {
    fn state(&self, event: PlaybackEvent) -> PlaybackState {
        match event {
            PlaybackEvent::Started => PlaybackState::Started,
            PlaybackEvent::Playing => PlaybackState::Playing,
            PlaybackEvent::Paused => PlaybackState::Paused,
            PlaybackEvent::Seeked
                if self
                    .last
                    .is_some_and(|(state, _)| state == PlaybackState::Paused) =>
            {
                PlaybackState::Paused
            }
            PlaybackEvent::Seeked => PlaybackState::Playing,
            PlaybackEvent::Stopped | PlaybackEvent::Completed => PlaybackState::Stopped,
        }
    }

    async fn report_online(
        &mut self,
        owner: &MediaProfile,
        session: &Arc<ServerSession>,
        key: &TitleKey,
        event: PlaybackEvent,
        update: &PlaybackUpdate,
        reached: Option<bool>,
    ) -> Result<(), MediaError> {
        owner.ensure_current(session)?;

        if self.end.is_none() {
            let send = match (event, self.last) {
                (PlaybackEvent::Started, Some(_)) => false,
                (PlaybackEvent::Playing | PlaybackEvent::Paused, Some((previous, last))) => {
                    update.state != previous
                        || last.elapsed() >= REPORT_INTERVAL
                        || self.pending_progress.is_some()
                        || reached == Some(true) && !self.crossed && self.delivered_below
                }
                _ => true,
            };

            if !send {
                return Ok(());
            }

            let report = session
                .source
                .playback_report()
                .ok_or_else(|| capability(session, "playback reporting"))?;
            let sent = Instant::now();

            if let Err(error) = report.report(update).await {
                if matches!(error, ServerError::PlaybackTerminated { .. }) {
                    self.delivered_below = false;
                }
                return Err(error.into());
            }

            match reached {
                Some(true) => self.crossed |= self.delivered_below,
                Some(false)
                    if update.position_millis() > 0 && update.state != PlaybackState::Stopped =>
                {
                    self.delivered_below = true
                }
                _ => {}
            }
            if !matches!(event, PlaybackEvent::Started | PlaybackEvent::Completed)
                && !update.position.is_zero()
                && update.duration.is_none_or(|total| update.position < total)
            {
                owner.profile.record_server_rewatch_progress(key);
            }
            self.last = Some((update.state, sent));
            if update.state == PlaybackState::Stopped {
                self.end = Some(event);
            }
        }

        if self.end.is_some() && self.watched && !self.settled {
            if self.crossed
                || session
                    .source
                    .profile()
                    .supports(ServerFeature::WatchMarkOnStop)
            {
                owner.ensure_current(session)?;
                owner.record_watch(key.clone(), true);
            } else {
                owner
                    .set_server_watch(session, key.clone(), &update.item, true)
                    .await?;
            }
            self.settled = true;
        }

        Ok(())
    }

    fn report_offline(
        &mut self,
        target: &LocalPlaybackTarget,
        profile: Option<&MediaProfile>,
        key: TitleKey,
        event: PlaybackEvent,
        update: &PlaybackUpdate,
        plex: bool,
    ) -> Result<(), MediaError> {
        if event == PlaybackEvent::Started {
            return Ok(());
        }

        let terminal = update.state == PlaybackState::Stopped;
        let completed = self.watched && terminal;
        let position_ms = update.position_millis();
        let duration_ms = update.duration.map(akaru_servers::duration_millis);

        let action = if completed && plex && !self.crossed {
            OfflineOpAction::Completed {
                position_ms,
                duration_ms,
            }
        } else if completed && !plex {
            OfflineOpAction::Watched
        } else {
            OfflineOpAction::Progress {
                position_ms,
                duration_ms,
            }
        };
        let op = target.downloads.replace_offline_progress(
            NewOfflineOp {
                profile_id: target.profile_id.clone(),
                item: key.clone(),
                server_id: target.server_id.clone(),
                server_item_id: target.server_item_id.clone(),
                scope: OfflineOpScope::Item,
                action,
                occurred_at: Timestamp::now(),
            },
            self.pending_progress,
        )?;

        if plex {
            self.pending_progress = Some(op.revision);
        }
        if terminal {
            self.end = Some(event);
        }
        if completed {
            self.settled = true;
            if let Some(profile) = profile {
                profile.record_watch(key, true);
            }
        }

        Ok(())
    }
}

#[derive(Deserialize)]
struct ChapterMarkerJson {
    kind: String,
    start_ms: u64,
    end_ms: u64,
}

impl MediaProfile {
    pub(crate) async fn plex_watch_threshold(
        &self,
        server: &ServerId,
        session: Option<&ServerSession>,
    ) -> u8 {
        let key = format!("{}:{}", self.profile.profile().id, server);
        let Some(cache) = self.watch_thresholds.upgrade() else {
            return 90;
        };

        let cached = |age| {
            cache
                .get(&key, age)
                .and_then(|bytes| bytes.first().copied())
        };

        if let Some(percent) = cached(Duration::from_secs(900)) {
            return percent;
        }
        if let Some(report) = session.and_then(|session| session.source.playback_report())
            && let Ok(Some(percent)) = tokio::time::timeout(
                Duration::from_millis(1500),
                report.watched_threshold_percent(),
            )
            .await
        {
            cache.put(&key, vec![percent]);
            return percent;
        }

        cached(Duration::MAX).unwrap_or(90)
    }

    pub(crate) async fn prepare_playback(
        self: &Arc<Self>,
        media: &Media,
        key: TitleKey,
        options: PlayOptions,
    ) -> Result<PlaybackSession, MediaError> {
        let profile_id = self.profile.profile().id.clone();

        if let Ok(Some(copy)) = media.downloads.local_copy(&profile_id, &key, None)
            && options
                .version
                .as_ref()
                .is_none_or(|ver| copy.metadata.media_source_id.as_deref() == Some(ver.as_str()))
        {
            let session_weak = copy
                .metadata
                .server_id
                .as_ref()
                .and_then(|server| self.session(server).ok())
                .map_or_else(Weak::new, |session| Arc::downgrade(&session));
            let tracking =
                if let Some(tracking) = media.tracking.activate(Some(self.profile.clone())) {
                    let episode = copy
                        .canonical_episode
                        .clone()
                        .unwrap_or(crate::EpisodeRef::Movie);
                    let title = copy.canonical_title.clone().unwrap_or_else(|| key.clone());

                    tracking
                        .playback(PlaybackIdentity::new(title, episode))
                        .ok()
                        .map(Arc::new)
                } else {
                    None
                };

            let shader_title = copy.canonical_title.clone().unwrap_or_else(|| key.clone());
            let shader_kind = if matches!(copy.metadata.media_kind, DownloadMediaKind::Movie) {
                TmdbKind::Movie
            } else {
                TmdbKind::Tv
            };

            let (primary, aliases) = scope_keys(
                &shader_title,
                shader_kind,
                &IdLinks::default(),
                &cached_roots(self),
                None,
            );

            let shader_preferences =
                TitleShaderPreferences::new(media.store(), profile_id.clone(), primary, aliases);

            return PlaybackSession::from_local_copy(
                &copy,
                key,
                options,
                Arc::downgrade(self),
                session_weak,
                LocalPlaybackTarget {
                    downloads: media.downloads.clone(),
                    profile_id,
                    server_id: copy.metadata.server_id.clone(),
                    server_item_id: copy.metadata.server_item_id.clone(),
                },
                tracking,
            )
            .await
            .map(|session| session.with_shader_preferences(Some(shader_preferences)));
        }

        self.prepare_server_playback(media, key, options, None)
            .await
    }

    pub(crate) async fn prepare_server_playback(
        self: &Arc<Self>,
        media: &Media,
        key: TitleKey,
        options: PlayOptions,
        expected: Option<Arc<ServerSession>>,
    ) -> Result<PlaybackSession, MediaError> {
        if media.downloads.is_offline_mode() {
            return Err(MediaError::UnknownTitle(key));
        }

        self.restore(media).await?;

        let (session, id) = self.target(&key)?;

        if expected.as_ref().is_some_and(|s| !Arc::ptr_eq(s, &session)) {
            return Err(MediaError::ConnectionChanged);
        }

        let init = session
            .source
            .playback_init()
            .ok_or_else(|| capability(&session, "playback"))?;

        let mut item = self
            .playback_item(&session, &id, &key, options.start.is_none())
            .await?;
        let index = media.tracking.index.read().clone();
        let tracking = (item.kind != MediaKind::Track)
            .then(|| media.tracking.activate(Some(self.profile.clone())))
            .flatten();
        let resolver = media.tracking.server_anime.read().clone();

        let client = (item.kind == MediaKind::Episode && resolver.is_some())
            .then(|| tracking.as_ref()?.anilist().ok())
            .flatten()
            .filter(|client| {
                matches!(
                    client.auth_state(),
                    crate::AniListAuthState::SignedIn { .. }
                )
            });
        let show = self
            .playback_show(&session, &mut item, client.is_some())
            .await;
        let tracking = if let Some(tracking) = tracking {
            let identity = PlaybackIdentity::for_server(&item, show.as_ref(), index.as_deref());
            let target = match (&identity.anilist, resolver, client, show.as_ref()) {
                (None, Some(resolver), Some(client), Some(show)) => {
                    resolver.target(&tracking, &client, show, &item).await
                }
                _ => None,
            };
            tracking
                .playback_with_target(identity, target)
                .ok()
                .map(Arc::new)
        } else {
            None
        };
        let shader_preferences =
            server_title(&session.id, &item, show.as_ref()).map(|(title, links)| {
                let roots = if item.kind == MediaKind::Track {
                    Vec::new()
                } else {
                    cached_roots(self)
                };
                let kind = if item.kind == MediaKind::Movie {
                    TmdbKind::Movie
                } else {
                    TmdbKind::Tv
                };

                let (primary, aliases) = scope_keys(&title, kind, &links, &roots, index.as_deref());

                TitleShaderPreferences::new(
                    media.store(),
                    self.profile.profile().id.clone(),
                    primary,
                    aliases,
                )
            });
        let resume = tracking
            .as_ref()
            .and_then(|run| run.resume().ok())
            .and_then(|state| state.resume);
        let start = options
            .start
            .or_else(|| resume.map(|resume| resume.position))
            .map_or(item.progress, Duration::from);

        let start = item.duration.map_or(start, |duration| start.min(duration));
        let request = PlaybackRequest {
            item: id.clone(),
            kind: item.kind,
            version: options.version,
            max_bitrate: options.max_bitrate,
            audio_stream: options.audio_stream,
            subtitle_stream: options.subtitle_stream,
            burn_subtitles: options.burn_subtitles,
            start,
        };
        let (playback, enrichment) =
            tokio::join!(init.initialize(&request), aniskip_cues(self, &item));
        let playback = playback?;
        let selected = playback.selected.ok_or(ServerError::NoPlayableStream)?;

        let version = playback
            .versions
            .iter()
            .find(|version| version.id == selected)
            .ok_or(ServerError::MissingVersion)?;
        let initial_part = version
            .parts
            .iter()
            .rposition(|part| part.offset <= start)
            .unwrap_or_default();

        let first = version
            .parts
            .get(initial_part)
            .ok_or(ServerError::NoPlayableStream)?;
        let mut stream_offset = first.offset;

        if playback.method == PlayMethod::Transcode
            && session.source.profile().backend != ServerBackend::Plex
            && let Some(ticks) = first
                .stream
                .query_pairs()
                .find(|(name, _)| name.eq_ignore_ascii_case("StartTimeTicks"))
            && let Ok(ticks) = ticks.1.parse::<u64>()
        {
            stream_offset = Duration::from_nanos(ticks.saturating_mul(100));
        }

        let parts = version
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| -> Result<_, ServerError> {
                let timeline_offset = if index == initial_part {
                    stream_offset
                } else {
                    part.offset
                };

                Ok(PlaybackPart {
                    url: part.stream.to_string(),
                    headers: headers(&session, &part.stream, playback.play_session.as_deref())?,
                    duration: part.duration.map(media_time),
                    timeline_offset: media_time(timeline_offset),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let subtitles = version
            .subtitles
            .iter()
            .map(|subtitle| -> Result<_, ServerError> {
                let headers = subtitle
                    .external_url
                    .as_ref()
                    .map(|url| headers(&session, url, None))
                    .transpose()?
                    .unwrap_or_default();

                Ok(PlaybackSubtitle {
                    index: subtitle.index,
                    codec: subtitle.codec.clone(),
                    language: subtitle.language.clone(),
                    forced: subtitle.forced,
                    url: subtitle.external_url.as_ref().map(ToString::to_string),
                    headers,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let duration = item.duration.or_else(|| {
            let last = version.parts.last()?;

            Some(last.offset.saturating_add(last.duration?))
        });
        let cues = merge_cues(playback.markers, enrichment, duration);
        let episode_location = EpisodeLocation::from(&item);
        let episode = (item.kind == MediaKind::Episode).then(|| SeriesEpisode {
            series: item.series_title.clone(),
            season: item.season,
            number: item.episode,
        });
        let audio_artist = (item.kind == MediaKind::Track)
            .then_some(item.series_title)
            .flatten();

        let plex_threshold = if session.source.profile().backend == ServerBackend::Plex
            && item.kind != MediaKind::Track
        {
            Some(self.plex_watch_threshold(&session.id, Some(&session)).await)
        } else {
            None
        };

        Ok(PlaybackSession {
            plex_threshold,
            source: PlaybackSource {
                title: item.title,
                parts,
                initial_part: initial_part.try_into().unwrap_or(u32::MAX),
                start_in_part: media_time(start.saturating_sub(stream_offset)),
                version: selected.clone(),
                available_versions: playback
                    .versions
                    .into_iter()
                    .map(|version| version.id)
                    .collect(),
                method: playback.method,
                subtitles,
                cues,
                audio_stream: options.audio_stream,
                subtitle_stream: options.subtitle_stream,
            },
            profile: Arc::downgrade(self),
            session: Arc::downgrade(&session),
            key,
            episode_location,
            episode,
            artwork: item.artwork,
            audio_artist,
            update: PlaybackUpdate {
                item: id,
                state: PlaybackState::Started,
                position: start,
                duration,
                play_session: playback.play_session,
                live_stream: playback.live_stream,
                version: Some(selected),
                method: playback.method,
                audio_stream: options.audio_stream,
                subtitle_stream: options.subtitle_stream,
            },
            reporting: Arc::new(Mutex::new(Reporting::default())),
            tracking,
            shader_preferences,
            local_target: None,
        })
    }

    async fn playback_show(
        &self,
        session: &ServerSession,
        item: &mut Item,
        need_tvdb: bool,
    ) -> Option<Item> {
        if item.kind != MediaKind::Episode {
            return None;
        }

        let series = if let Some(series) = item.series.as_ref().filter(|series| *series != &item.id)
        {
            series.clone()
        } else {
            let parent = item.parent.as_ref()?;
            let browse = session.source.browse()?;

            let parent = browse.item(parent).await.ok().flatten()?;

            match parent.kind {
                MediaKind::Series => {
                    item.series = Some(parent.id.clone());
                    self.items
                        .write()
                        .insert(parent.key.clone(), parent.clone());
                    return Some(parent);
                }
                MediaKind::Season => parent.series.or(parent.parent)?,
                _ => return None,
            }
        };

        if series == item.id {
            return None;
        }

        item.series = Some(series.clone());

        let key = TitleKey::Server {
            server: session.id.clone(),
            item: series.clone(),
        };
        let cached = self.items.read().get(&key).cloned();

        if cached
            .as_ref()
            .is_some_and(|show| !need_tvdb || show.ids.tvdb.is_some() || show.ids.anilist.is_some())
        {
            return cached;
        }

        let show = session
            .source
            .browse()?
            .item(&series)
            .await
            .ok()
            .flatten()
            .filter(|show| show.kind == MediaKind::Series)
            .or(cached)?;

        self.items.write().insert(key, show.clone());
        Some(show)
    }

    async fn playback_item(
        &self,
        session: &ServerSession,
        id: &crate::ServerItemId,
        key: &TitleKey,
        resume: bool,
    ) -> Result<Item, MediaError> {
        let cached = if resume {
            None
        } else {
            self.items.read().get(key).cloned()
        };

        let mut item = if let Some(cached) = cached {
            cached
        } else {
            let browse = session
                .source
                .browse()
                .ok_or_else(|| capability(session, "playback metadata"))?;

            browse
                .item(id)
                .await?
                .ok_or_else(|| MediaError::UnknownTitle(key.clone()))?
        };

        if !matches!(
            item.kind,
            MediaKind::Movie | MediaKind::Episode | MediaKind::Track
        ) {
            return Err(MediaError::NotPlayable);
        }

        if self.profile.server_resume_cleared(key) {
            item.progress = Duration::ZERO;
        }

        Ok(item)
    }
}

fn headers(
    session: &ServerSession,
    url: &url::Url,
    play_session: Option<&str>,
) -> Result<Vec<RequestHeader>, ServerError> {
    let mut headers: Vec<_> = session
        .source
        .stream_headers(url)?
        .into_iter()
        .map(|(name, value)| RequestHeader { name, value })
        .collect();

    if session.source.profile().backend == ServerBackend::Plex
        && let Some(id) = play_session
    {
        headers.push(RequestHeader {
            name: "X-Plex-Session-Identifier".to_owned(),
            value: id.to_owned(),
        });
    }

    Ok(headers)
}
