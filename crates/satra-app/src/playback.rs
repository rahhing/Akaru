use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use satra_servers::{
    Item, MediaKind, PlayMethod, PlaybackRequest, PlaybackState, PlaybackUpdate, ServerFeature,
    ServerSession,
};
use tokio::sync::Mutex;

use crate::{
    ArtworkSet, MediaDuration, MediaError, PlaybackIdentity, SeriesEpisode, ServerBackend,
    ServerError, TitleKey, TitleShaderPreferences, TmdbKind, TrackingPlayback, VersionId,
    binge::{EpisodeLocation, aniskip_cues, merge_cues},
    catalog_graph::cached_roots,
    media::{Media, MediaProfile},
    server_catalog::{capability, media_time},
    shader_preferences::{scope_keys, server_title},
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
    reporting: Arc<Mutex<Reporting>>,
    tracking: Option<Arc<TrackingPlayback>>,
    shader_preferences: Option<TitleShaderPreferences>,
}

#[derive(Default)]
struct Reporting {
    last: Option<(PlaybackState, Instant)>,
    end: Option<PlaybackEvent>,
    scrobbled: bool,
}

impl PlaybackSession {
    pub fn shader_preferences(&self) -> Option<&TitleShaderPreferences> {
        self.shader_preferences.as_ref()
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

        Ok(headers(&session, url)?)
    }

    pub async fn report(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
    ) -> Result<(), MediaError> {
        let profile = self.profile.upgrade().ok_or(crate::ScopeClosed)?;
        let session = self
            .session
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        let mut update = self.update.clone();
        let key = self.key.clone();
        let reporting = self.reporting.clone();
        let tracking = self.tracking.clone();
        let owner = profile.clone();

        update.duration = progress.duration.map(Duration::from).or(update.duration);
        update.position = update.duration.map_or(progress.position.into(), |total| {
            Duration::from(progress.position).min(total)
        });
        update.audio_stream = progress.audio_stream.or(update.audio_stream);
        update.subtitle_stream = progress.subtitle_stream.or(update.subtitle_stream);

        profile
            .run(async move {
                let mut reporting = reporting.lock().await;

                owner.ensure_current(&session)?;

                if let Some(tracking) = tracking {
                    let _outcome = tracking.report(
                        event,
                        PlaybackProgress {
                            position: media_time(update.position),
                            duration: update.duration.map(media_time),
                            ..progress
                        },
                    );
                }

                let report = session
                    .source
                    .playback_report()
                    .ok_or_else(|| capability(&session, "playback reporting"))?;

                if let Some(end) = reporting.end {
                    if event != end {
                        return Err(MediaError::PlaybackStopped);
                    }
                } else {
                    let state = match event {
                        PlaybackEvent::Started => PlaybackState::Started,
                        PlaybackEvent::Playing => PlaybackState::Playing,
                        PlaybackEvent::Paused => PlaybackState::Paused,
                        PlaybackEvent::Seeked => {
                            if reporting
                                .last
                                .is_some_and(|(state, _)| state == PlaybackState::Paused)
                            {
                                PlaybackState::Paused
                            } else {
                                PlaybackState::Playing
                            }
                        }
                        PlaybackEvent::Stopped | PlaybackEvent::Completed => PlaybackState::Stopped,
                    };
                    let send = match (event, reporting.last) {
                        (PlaybackEvent::Started, Some(_)) => return Ok(()),
                        (
                            PlaybackEvent::Playing | PlaybackEvent::Paused,
                            Some((previous, last)),
                        ) => state != previous || last.elapsed() >= REPORT_INTERVAL,
                        _ => true,
                    };

                    if !send {
                        return Ok(());
                    }

                    update.state = state;

                    report.report(&update).await?;

                    reporting.last = Some((state, Instant::now()));

                    if state == PlaybackState::Stopped {
                        reporting.end = Some(event);
                    }
                }

                if event == PlaybackEvent::Completed && !reporting.scrobbled {
                    if session
                        .source
                        .profile()
                        .supports(ServerFeature::WatchMarkOnStop)
                    {
                        owner.ensure_current(&session)?;
                        owner.record_watch(key, true);
                    } else {
                        owner
                            .set_server_watch(&session, key, &update.item, true)
                            .await?;
                    }

                    reporting.scrobbled = true;
                }

                Ok(())
            })
            .await
    }
}

impl MediaProfile {
    pub(crate) async fn prepare_playback(
        self: &Arc<Self>,
        media: &Media,
        key: TitleKey,
        options: PlayOptions,
    ) -> Result<PlaybackSession, MediaError> {
        self.restore(media).await?;

        let (session, id) = self.target(&key)?;
        let init = session
            .source
            .playback_init()
            .ok_or_else(|| capability(&session, "playback"))?;

        let mut item = self
            .playback_item(&session, &id, &key, options.start.is_none())
            .await?;
        let index = media.tracking.index.read().clone();
        let show = self.playback_show(&session, &mut item).await;

        let tracking = if item.kind != MediaKind::Track
            && let Some(tracking) = media.tracking.activate(Some(self.profile.clone()))
        {
            let identity = PlaybackIdentity::for_server(&item, show.as_ref(), index.as_deref());

            tracking.playback(identity).ok().map(Arc::new)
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
                    headers: headers(&session, &part.stream)?,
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
                    .map(|url| headers(&session, url))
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

        Ok(PlaybackSession {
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
        })
    }

    async fn playback_show(&self, session: &ServerSession, item: &mut Item) -> Option<Item> {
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

        if cached.is_some() {
            return cached;
        }

        let show = session
            .source
            .browse()?
            .item(&series)
            .await
            .ok()
            .flatten()
            .filter(|show| show.kind == MediaKind::Series)?;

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

        if self.profile.watched_state(key) == Some(true) {
            item.progress = Duration::ZERO;
        }

        Ok(item)
    }
}

fn headers(session: &ServerSession, url: &url::Url) -> Result<Vec<RequestHeader>, ServerError> {
    Ok(session
        .source
        .stream_headers(url)?
        .into_iter()
        .map(|(name, value)| RequestHeader { name, value })
        .collect())
}
