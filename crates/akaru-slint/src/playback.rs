use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{
    ActivityCategory, App, AttachmentKind, CatalogError, CatalogPlayback, CustomItemId,
    EpisodeCard, EpisodeRef, ExtensionId, LiveLink, LocalCopy, MediaDuration, PlayLink,
    PlayLinkError, PlayMethod, PlayOptions, PlayTarget, PlaybackEvent, PlaybackIdentity,
    PlaybackProgress, PlaybackSession, PresenceMedia, TitleKey, TitleShaderPreferences,
    TrackingPlayback, TrackingProfile, WebPlayback, WebVideoError,
    link::{LinkAppError, LinkPlayback},
    live_tv::{ChannelEntry, LiveTvError, TunedChannel},
    settings::{PlayerSettings, SubtitleMode},
    streaming::{
        OnlineQuery, PreparedTorrent, ResolvedStream, StreamSelection, StreamingError,
        StreamingProvider, StreamingSource, TorrentSession,
    },
    web_video_download_key,
};
use akaru_player::{
    ExternalSubtitle, MediaSource, PlaybackPhase, PlayerCommand, PlayerSession, PlayerSnapshot,
    TrackTarget,
    markers::{Marker, MarkerKind},
    tracks::{Track, TrackKind, TrackPreferences},
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    navigation::{PlayRequest, StreamTarget},
    pages::Context,
    stream::{RelayAddresses, StreamError, StreamRelay},
    stream_loading::StreamLoading,
};

const UPDATE_INTERVAL: Duration = Duration::from_secs(10);
const COMPLETION_PERCENT: u8 = 90;
const BETWEEN_RENEWALS: Duration = Duration::from_secs(10 * 60);
const END_MARGIN: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error(transparent)]
    WebVideo(#[from] WebVideoError),
    #[error("this file can’t be played here")]
    MissingClip,
    #[error("the file is no longer there. Check that its drive is connected")]
    LocalFile(#[source] std::io::Error),
    #[error("the server has no file for this title")]
    NoParts,
    #[error(transparent)]
    Link(#[from] PlayLinkError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Stream(#[from] StreamError),
    #[error(transparent)]
    Streaming(Box<StreamingError>),
    #[error(transparent)]
    Live(Box<LiveTvError>),
    #[error(transparent)]
    AkaruLink(Box<LinkAppError>),
}

impl From<StreamingError> for PlayError {
    fn from(error: StreamingError) -> Self {
        Self::Streaming(Box::new(error))
    }
}

impl From<LiveTvError> for PlayError {
    fn from(error: LiveTvError) -> Self {
        Self::Live(Box::new(error))
    }
}

impl From<LinkAppError> for PlayError {
    fn from(error: LinkAppError) -> Self {
        Self::AkaruLink(Box::new(error))
    }
}

pub struct Prepared {
    pub series: String,
    pub episode: String,
    pub parts: Vec<Part>,
    pub initial_part: usize,
    pub local: Option<PathBuf>,
    pub remote: Option<Remote>,
    pub tracking: Option<Arc<TrackingPlayback>>,
    pub presence: Box<PresenceMedia>,
    pub shader_preferences: Option<TitleShaderPreferences>,
    pub streaming: Option<Box<StreamingPlayback>>,
    pub live: Option<Box<LivePlayback>>,
    pub link: Option<Box<LinkPlayback>>,
    pub trailer: Option<Box<StreamRelay>>,
    pub web: Option<Box<WebMedia>>,
}

pub struct WebMedia {
    live: bool,
    stream: Option<WebStream>,
}

struct WebStream {
    playback: Box<WebPlayback>,
    renewed: Option<Instant>,
}

pub struct Renewal {
    playback: Box<WebPlayback>,
    position: Option<Duration>,
    subtitle: Option<String>,
}

impl WebMedia {
    pub fn renewal(&self, snapshot: &PlayerSnapshot, start: Option<Duration>) -> Option<Renewal> {
        let stream = self.stream.as_ref()?;
        let rested = stream
            .renewed
            .is_none_or(|at| at.elapsed() >= BETWEEN_RENEWALS);
        let cut_short = snapshot
            .duration
            .is_some_and(|whole| snapshot.position + END_MARGIN < whole);

        if !snapshot.address_refused || !rested {
            return None;
        }

        let position = match snapshot.phase {
            PlaybackPhase::Failed => start,
            PlaybackPhase::Ended if self.live => None,
            PlaybackPhase::Ended if cut_short => Some(snapshot.position),
            _ => return None,
        };

        Some(Renewal {
            playback: stream.playback.clone(),
            position,
            subtitle: snapshot
                .tracks_of(TrackKind::Subtitle)
                .find(|track| track.is_selected)
                .and_then(|track| track.language.clone()),
        })
    }
}

impl Renewal {
    pub async fn prepare(self, app: &App) -> Result<Prepared, PlayError> {
        let refreshed = Box::new(app.refresh_web_video(&self.playback).await?);
        let mut prepared = prepare(app, PlayRequest::WebVideo(refreshed), None).await?;

        if let Some(stream) = prepared.web.as_mut().and_then(|web| web.stream.as_mut()) {
            stream.renewed = Some(Instant::now());
        }
        for part in &mut prepared.parts {
            part.source.start = self.position;
            for subtitle in &mut part.source.external_subtitles {
                subtitle.shown = self.subtitle.is_some() && subtitle.language == self.subtitle;
            }
        }
        Ok(prepared)
    }
}

pub struct LivePlayback {
    tuned: TunedChannel,
    _relay: StreamRelay,
}

impl LivePlayback {
    pub fn channels(&self) -> &[ChannelEntry] {
        &self.tuned.channels
    }

    pub fn selected(&self) -> usize {
        self.tuned.selected
    }

    pub fn release(&mut self) -> Option<JoinHandle<()>> {
        self.tuned.release()
    }
}

pub struct StreamPreview {
    pub identity: String,
    pub segmented: bool,
}

#[derive(Clone)]
enum StreamMode {
    Manual,
    Automatic,
    Online {
        provider: StreamingProvider,
        dub: bool,
    },
}

impl StreamMode {
    const fn is_subbed(&self) -> bool {
        matches!(self, Self::Online { dub: false, .. })
    }
}

#[derive(Clone)]
pub struct StreamItem {
    pub episode: EpisodeCard,
    pub series: String,
    pub target: StreamTarget,
    mode: StreamMode,
    episodes: Arc<akaru_app::Vector<EpisodeCard>>,
}

impl StreamItem {
    pub fn forget_failed_stream(&self, app: &App) {
        if let StreamMode::Online { provider, dub } = &self.mode {
            self.target.forget_online(app, provider, *dub);
        }
    }

    pub fn requires_choice(&self) -> bool {
        matches!(self.mode, StreamMode::Manual)
    }

    pub fn next_card(&self) -> Option<&EpisodeCard> {
        let EpisodeRef::Main { number } = self.episode.reference else {
            return None;
        };
        let number = number.checked_add(1)?;
        self.episodes.iter().find(|candidate| {
            candidate.title_key == self.episode.title_key
                && candidate.reference == EpisodeRef::Main { number }
        })
    }

    pub fn next_episode(&self) -> Option<Self> {
        self.next_card().map(|episode| self.for_episode(episode))
    }

    pub fn for_episode(&self, episode: &EpisodeCard) -> Self {
        let mut target = self.target.clone();

        target.episode = episode.reference.clone();
        Self {
            episode: episode.clone(),
            series: self.series.clone(),
            target,
            mode: self.mode.clone(),
            episodes: self.episodes.clone(),
        }
    }

    pub async fn prepare(self, app: &App) -> Result<Prepared, PlayError> {
        if !self.target.available(app) {
            return Err(StreamingError::ProfileChanged.into());
        }

        let selection = match self.mode {
            StreamMode::Manual => return Err(StreamingError::FileRequired.into()),
            StreamMode::Automatic => {
                if self.target.source == StreamingSource::Torrent
                    && !app
                        .settings()
                        .is_ok_and(|settings| !settings.streaming.manual_torrent_selection)
                {
                    return Err(StreamingError::FileRequired.into());
                }
                StreamSelection::Automatic(self.target.source)
            }
            StreamMode::Online { provider, dub } => {
                if !app
                    .streaming_providers(StreamingSource::Online)?
                    .contains(&provider)
                {
                    return Err(StreamingError::ProviderUnavailable.into());
                }

                let anime = app.streaming_episode(&self.series, &self.episode)?;
                let streams = app
                    .online_streams(
                        &anime,
                        OnlineQuery {
                            provider: Some(provider.id.clone()),
                            dub: Some(dub),
                        },
                    )
                    .await?;
                let stream = streams
                    .into_iter()
                    .find(|s| s.provider == provider && s.dub == dub)
                    .ok_or(StreamingError::SourcesMissing)?;
                StreamSelection::Online(stream)
            }
        };

        if !self.target.available(app) {
            return Err(StreamingError::ProfileChanged.into());
        }
        streaming(app, self.episode, self.series, selection, self.episodes).await
    }
}

pub struct StreamingPlayback {
    pub item: StreamItem,
    pub torrent: Option<(Arc<TorrentSession>, PreparedTorrent)>,
    pub preview: StreamPreview,
    _relay: Option<StreamRelay>,
}

#[cfg(test)]
pub(crate) fn stream_fixture(
    app: &App,
    episode: EpisodeCard,
    episodes: akaru_app::Vector<EpisodeCard>,
    source: StreamingSource,
    automatic: bool,
) -> StreamingPlayback {
    StreamingPlayback {
        item: StreamItem {
            target: StreamTarget::new(app, &episode, source).unwrap(),
            episode,
            episodes: Arc::new(episodes),
            series: "Fixture".into(),
            mode: if automatic {
                StreamMode::Automatic
            } else {
                StreamMode::Manual
            },
        },
        torrent: None,
        preview: StreamPreview {
            identity: "fixture".into(),
            segmented: false,
        },
        _relay: None,
    }
}

pub struct Part {
    pub source: MediaSource,
    pub(crate) offset: Duration,
    pub(crate) duration: Option<Duration>,
}

pub struct Remote {
    playback: Arc<PlaybackSession>,
    relay: Option<StreamRelay>,
    subtitles: Vec<(i32, String)>,
}

fn saved_web_media(app: &App, key: &str, copy: LocalCopy) -> Prepared {
    let mut source = MediaSource::new(copy.primary_path.display().to_string())
        .with_title(copy.metadata.title.clone());

    for attachment in copy.attachments {
        if let AttachmentKind::Subtitle { language, .. } = attachment.kind {
            source = source.with_subtitle(ExternalSubtitle {
                uri: attachment.path.display().to_string(),
                title: language.clone(),
                language,
                shown: false,
            });
        }
    }

    web_media(
        source,
        web_video_preferences(app, key),
        copy.metadata.series_title.unwrap_or_default(),
        copy.metadata.title,
        copy.metadata.duration_ms.map(Duration::from_millis),
        WebMedia {
            live: false,
            stream: None,
        },
    )
}

pub async fn prepare(
    app: &App,
    request: PlayRequest,
    clip: Option<PathBuf>,
) -> Result<Prepared, PlayError> {
    match request {
        PlayRequest::WebVideo(playback) => {
            let key = web_video_download_key(&playback.video);

            if let Some(copy) = app.local_copy_by_key(&key) {
                return Ok(saved_web_media(app, &key, copy));
            }

            let playback = Box::new(app.ready_web_video(*playback).await?);
            let source = playback.source()?;
            let video = &playback.video;

            Ok(web_media(
                source,
                web_video_preferences(app, &key),
                video.uploader.clone(),
                video.title.clone(),
                video.length,
                WebMedia {
                    live: video.live,
                    stream: Some(WebStream {
                        playback,
                        renewed: None,
                    }),
                },
            ))
        }
        PlayRequest::SavedWebVideo(key) => app
            .local_copy_by_key(&key)
            .map(|copy| saved_web_media(app, &key, copy))
            .ok_or(PlayError::MissingClip),
        PlayRequest::AnotherEdition(offer) => {
            let playback = offer.prepare(app).await.map_err(PlayLinkError::from)?;
            remote(app, playback, None, None).await
        }
        PlayRequest::Trailer(clip) => {
            let url = clip.stream_for(app).map_err(PlayLinkError::from)?.clone();
            let relay = StreamRelay::trailer((*clip).clone()).await?;

            let source =
                MediaSource::new(relay.resource(url.as_str())?).with_title(clip.title.clone());
            Ok(Prepared {
                series: "Trailer".into(),
                episode: clip.title,
                parts: vec![Part {
                    source,
                    offset: Duration::ZERO,
                    duration: clip.duration,
                }],
                initial_part: 0,
                local: None,
                remote: None,
                tracking: None,
                presence: Box::default(),
                shader_preferences: None,
                streaming: None,
                live: None,
                link: None,
                trailer: Some(Box::new(relay)),
                web: None,
            })
        }
        PlayRequest::Catalog {
            episode,
            chosen,
            series,
        } => {
            let playback = app
                .prepare_catalog_playback(&episode, chosen, PlayOptions::default())
                .await?;

            match playback {
                CatalogPlayback::Local {
                    path,
                    source,
                    tracking,
                } => {
                    let (shader_preferences, presence) = app.playback_preferences_for_title(
                        &episode.title_key,
                        Some(&episode.reference),
                    );
                    let part = source.parts.first().ok_or(PlayError::NoParts)?;
                    let media = MediaSource::new(path.display().to_string())
                        .with_title(source.title)
                        .starting_at(source.start_in_part.into());

                    Ok(Prepared {
                        series,
                        episode: episode.title,
                        parts: vec![Part {
                            source: media,
                            offset: part.timeline_offset.into(),
                            duration: part.duration.map(Duration::from),
                        }],
                        initial_part: 0,
                        local: Some(path),
                        remote: None,
                        tracking,
                        presence: Box::new(presence),
                        shader_preferences,
                        streaming: None,
                        live: None,
                        link: None,
                        trailer: None,
                        web: None,
                    })
                }
                CatalogPlayback::Server(playback) => {
                    let mut prepared =
                        remote(app, *playback, Some(series), Some(episode.title)).await?;

                    let (preferences, media) = app.playback_preferences_for_title(
                        &episode.title_key,
                        Some(&episode.reference),
                    );

                    prepared.presence.include(media);
                    if prepared.shader_preferences().is_none() {
                        prepared.shader_preferences = preferences;
                    }

                    Ok(prepared)
                }
            }
        }
        PlayRequest::Streaming {
            episode,
            series,
            selection,
        } => {
            streaming(
                app,
                *episode,
                series,
                selection.selection.as_ref().clone(),
                selection.episodes,
            )
            .await
        }
        PlayRequest::Local(path) => local(app, path, None, None, None).await,
        PlayRequest::Title {
            key: TitleKey::Server { server, item },
            series,
            episode,
        } => {
            let link = PlayLink {
                target: PlayTarget::Item { server, item },
                mode: Default::default(),
                profile: None,
            };
            let playback = app.prepare_play_link(link, PlayOptions::default()).await?;

            remote(app, playback, series, episode).await
        }
        PlayRequest::Title {
            key,
            series,
            episode,
        } => {
            local(
                app,
                clip.ok_or(PlayError::MissingClip)?,
                Some(key),
                series,
                episode,
            )
            .await
        }
        PlayRequest::Link(link) => {
            let playback = app.prepare_play_link(link, PlayOptions::default()).await?;

            remote(app, playback, None, None).await
        }
        PlayRequest::Live(link) => live(app, link).await,
        PlayRequest::PeerFile { peer, file, .. } => {
            let playback = app.prepare_link_playback(peer, file).await?;
            let episode = playback.file.name.clone();

            let source = MediaSource::new(playback.uri()).with_title(episode.clone());

            Ok(Prepared {
                series: "Akaru Link".to_owned(),
                episode,
                parts: vec![Part {
                    source,
                    offset: Duration::ZERO,
                    duration: None,
                }],
                initial_part: 0,
                local: None,
                remote: None,
                tracking: None,
                presence: Box::default(),
                shader_preferences: None,
                streaming: None,
                live: None,
                link: Some(Box::new(playback)),
                trailer: None,
                web: None,
            })
        }
        PlayRequest::PartyLocal { file, .. } => {
            let path = app.link_local_file(&file)?;

            local(
                app,
                path,
                None,
                Some("Watch together".to_owned()),
                Some(file.name),
            )
            .await
        }
    }
}

pub async fn live(app: &App, link: LiveLink) -> Result<Prepared, PlayError> {
    let tuned = app.tune_live_link(link).await?;

    live_prepared(tuned).await
}

pub async fn live_channel(
    app: &App,
    channels: Vec<ChannelEntry>,
    selected: usize,
    released: Option<JoinHandle<()>>,
) -> Result<Prepared, PlayError> {
    if let Some(released) = released {
        let _ = released.await;
    }

    let tuned = app.tune_live_channel(channels, selected).await?;

    live_prepared(tuned).await
}

async fn live_prepared(tuned: TunedChannel) -> Result<Prepared, PlayError> {
    let relay = StreamRelay::live(tuned.access.clone()).await?;
    let stream = &tuned.stream;

    let uri = if stream.hls {
        relay.playlist(&stream.url)?
    } else {
        relay.resource(stream.url.as_str())?
    };
    let series = tuned
        .channels
        .get(tuned.selected)
        .map(|entry| channel_label(&entry.channel))
        .unwrap_or_default();
    let episode = tuned
        .programme
        .as_ref()
        .map_or_else(|| "Live".to_owned(), |programme| programme.title.clone());

    let source = MediaSource::new(uri).with_title(&episode).without_end();

    Ok(Prepared {
        series,
        episode,
        parts: vec![Part {
            source,
            offset: Duration::ZERO,
            duration: None,
        }],
        initial_part: 0,
        local: None,
        remote: None,
        tracking: None,
        presence: Box::default(),
        shader_preferences: None,
        streaming: None,
        live: Some(Box::new(LivePlayback {
            tuned,
            _relay: relay,
        })),
        link: None,
        trailer: None,
        web: None,
    })
}

pub fn channel_label(channel: &akaru_app::live_tv::TvChannel) -> String {
    match &channel.number {
        Some(number) => format!("{number} · {}", channel.name),
        None => channel.name.clone(),
    }
}

async fn streaming(
    app: &App,
    episode: EpisodeCard,
    series: String,
    selection: StreamSelection,
    episodes: Arc<akaru_app::Vector<EpisodeCard>>,
) -> Result<Prepared, PlayError> {
    let anime = app.streaming_episode(&series, &episode)?;
    let owner = app
        .active_profile()
        .ok_or(StreamingError::ProfileChanged)?
        .id;
    let automatic = matches!(selection, StreamSelection::Automatic(_));
    let preferred = match (&selection, &episode.title_key) {
        (StreamSelection::Automatic(StreamingSource::Online), TitleKey::AniList(id)) => {
            Some(app.title_streaming_settings(*id))
        }
        _ => None,
    };

    let selection = if let Some(preference) = preferred.filter(|p| !p.online_provider.is_empty()) {
        let streams = app
            .online_streams(
                &anime,
                OnlineQuery {
                    provider: Some(preference.online_provider),
                    dub: preference.dub,
                },
            )
            .await?;
        StreamSelection::Online(
            streams
                .into_iter()
                .next()
                .ok_or(StreamingError::SourcesMissing)?,
        )
    } else {
        selection
    };

    if !app.active_profile().is_some_and(|p| p.id == owner) {
        return Err(StreamingError::ProfileChanged.into());
    }

    let resolved = app.resolve_stream(&anime, selection).await?;
    let mode = match &resolved {
        ResolvedStream::Online(stream) => StreamMode::Online {
            provider: stream.provider.clone(),
            dub: stream.dub,
        },
        _ if automatic => StreamMode::Automatic,
        _ => StreamMode::Manual,
    };
    let (mut media, source, torrent, relay, preview) = match resolved {
        ResolvedStream::Online(stream) => {
            let preview = StreamPreview {
                identity: format!("online:{:?}:{:?}", episode.title_key, episode.reference),
                segmented: stream.hls,
            };
            let relay = StreamRelay::public(&stream.url, stream.headers).await?;
            let uri = if stream.hls {
                relay.playlist(&stream.url)?
            } else {
                relay.resource(stream.url.as_str())?
            };
            let mut media = MediaSource::new(uri);
            let mut subtitles = stream.subtitles;

            subtitles.sort_by_key(|subtitle| !subtitle.preferred);

            for subtitle in subtitles {
                let uri = relay.resource(subtitle.url.as_str())?;
                let language = (!subtitle.language.is_empty()).then_some(subtitle.language);

                media.external_subtitles.push(ExternalSubtitle {
                    uri,
                    title: None,
                    language,
                    shown: subtitle.preferred,
                });
            }

            (media, StreamingSource::Online, None, Some(relay), preview)
        }
        ResolvedStream::Debrid(stream) => {
            let url = stream.link.url();
            let relay = StreamRelay::public(url, Vec::new()).await?;

            let media = MediaSource::new(relay.resource(url.as_str())?);
            let preview = StreamPreview {
                identity: format!("debrid:{}:{}", stream.filename, stream.size),
                segmented: false,
            };

            (media, StreamingSource::Debrid, None, Some(relay), preview)
        }
        ResolvedStream::Torrent { session, prepared } => {
            let media = prepared.media_source();
            let preview = StreamPreview {
                identity: format!("torrent:{}", media.uri),
                segmented: false,
            };

            (
                media,
                StreamingSource::Torrent,
                Some((session, prepared)),
                None,
                preview,
            )
        }
    };
    let target = StreamTarget::new(app, &episode, source).ok_or(StreamingError::EpisodeMismatch)?;

    if !app.active_profile().is_some_and(|p| p.id == owner) {
        return Err(StreamingError::ProfileChanged.into());
    }

    let identity = PlaybackIdentity::new(episode.title_key.clone(), episode.reference.clone());
    let tracking = app.track_playback(identity).ok().map(Arc::new);
    let (shader_preferences, presence) =
        app.playback_preferences_for_title(&episode.title_key, Some(&episode.reference));
    let resume = tracking
        .as_ref()
        .and_then(|tracking| tracking.resume().ok())
        .and_then(|state| state.resume);
    let duration = episode.duration.map(Duration::from);

    media = media.with_title(&episode.title);
    if let Some(resume) = resume {
        media = media.starting_at(resume.position.into());
    }

    Ok(Prepared {
        series: series.clone(),
        episode: episode.title.clone(),
        parts: vec![Part {
            source: media,
            offset: Duration::ZERO,
            duration,
        }],
        initial_part: 0,
        local: None,
        remote: None,
        tracking,
        presence: Box::new(presence),
        shader_preferences,
        streaming: Some(Box::new(StreamingPlayback {
            item: StreamItem {
                episode,
                series,
                target,
                mode,
                episodes,
            },
            torrent,
            preview,
            _relay: relay,
        })),
        live: None,
        link: None,
        trailer: None,
        web: None,
    })
}

fn web_video_preferences(app: &App, key: &str) -> Option<TitleShaderPreferences> {
    let title = TitleKey::Custom {
        source: ExtensionId::new("web-video"),
        item: CustomItemId::new(key),
    };

    app.title_shader_preferences(&title, None)
}

fn web_media(
    source: MediaSource,
    shader_preferences: Option<TitleShaderPreferences>,
    series: String,
    episode: String,
    duration: Option<Duration>,
    web: WebMedia,
) -> Prepared {
    Prepared {
        series,
        episode,
        parts: vec![Part {
            source,
            offset: Duration::ZERO,
            duration,
        }],
        initial_part: 0,
        local: None,
        remote: None,
        tracking: None,
        presence: Box::default(),
        shader_preferences,
        streaming: None,
        live: None,
        link: None,
        trailer: None,
        web: Some(Box::new(web)),
    }
}

async fn local(
    app: &App,
    path: PathBuf,
    key: Option<TitleKey>,
    series: Option<String>,
    episode: Option<String>,
) -> Result<Prepared, PlayError> {
    let path = tokio::fs::canonicalize(path)
        .await
        .map_err(PlayError::LocalFile)?;
    let episode = episode.unwrap_or_else(|| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    });

    let catalog_title = key.is_some();
    let key = key.unwrap_or_else(|| TitleKey::Custom {
        source: ExtensionId::new("local-file"),
        item: CustomItemId::new(
            url::Url::from_file_path(&path)
                .map_or_else(|()| path.display().to_string(), |url| url.into()),
        ),
    });

    let (shader_preferences, presence) = if catalog_title {
        app.playback_preferences_for_title(&key, None)
    } else {
        app.local_playback_preferences(&path, &key).await
    };
    let tracking = app
        .track_playback(PlaybackIdentity::new(key, EpisodeRef::Movie))
        .ok()
        .map(Arc::new);
    let start = tracking
        .as_ref()
        .and_then(|run| run.resume().ok())
        .and_then(|state| state.resume)
        .map_or(Duration::ZERO, |point| point.position.into());
    let source = MediaSource::new(path.display().to_string())
        .with_title(episode.clone())
        .starting_at(start);

    Ok(Prepared {
        series: series.unwrap_or_else(|| "Local file".to_owned()),
        episode,
        parts: vec![Part {
            source,
            offset: Duration::ZERO,
            duration: None,
        }],
        initial_part: 0,
        local: Some(path),
        remote: None,
        tracking,
        presence: Box::new(presence),
        shader_preferences,
        streaming: None,
        live: None,
        link: None,
        trailer: None,
        web: None,
    })
}

fn player_file_path(url: &str) -> Result<PathBuf, PlayError> {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.to_file_path().ok())
        .ok_or(PlayError::NoParts)
}

pub(crate) async fn remote(
    app: &App,
    playback: impl Into<Arc<PlaybackSession>>,
    series: Option<String>,
    episode: Option<String>,
) -> Result<Prepared, PlayError> {
    let playback = playback.into();
    let planned = &playback.source;
    let initial_part = usize::try_from(planned.initial_part).map_err(|_| PlayError::NoParts)?;

    if planned.parts.get(initial_part).is_none() {
        return Err(PlayError::NoParts);
    }

    let needs_relay = planned
        .parts
        .iter()
        .any(|part| !part.url.starts_with("file://"))
        || planned.subtitles.iter().any(|sub| {
            sub.url
                .as_deref()
                .is_some_and(|url| !url.starts_with("file://"))
        });
    let relay = if needs_relay {
        Some(StreamRelay::start(playback.clone()).await?)
    } else {
        None
    };

    let mut subtitles = Vec::new();
    let mut external = Vec::new();

    for subtitle in &planned.subtitles {
        let Some(url) = &subtitle.url else {
            continue;
        };
        let uri = if url.starts_with("file://") {
            url.clone()
        } else if let Some(relay) = &relay {
            relay.resource(url)?
        } else {
            continue;
        };

        subtitles.push((subtitle.index, uri.clone()));
        external.push(ExternalSubtitle {
            uri,
            title: None,
            language: subtitle.language.clone(),
            shown: playback.source.subtitle_stream == Some(subtitle.index),
        });
    }

    let mut parts = Vec::with_capacity(planned.parts.len());

    for (index, part) in planned.parts.iter().enumerate() {
        let offset = Duration::from(part.timeline_offset);
        let duration = part.duration.map(Duration::from);
        let markers = planned
            .cues
            .iter()
            .filter_map(|cue| {
                let kind = match cue.kind.trim().to_ascii_lowercase().as_str() {
                    "intro" | "opening" => MarkerKind::Intro,
                    "recap" => MarkerKind::Recap,
                    "credit" | "credits" | "outro" | "ending" => MarkerKind::Credits,
                    "preview" => MarkerKind::Preview,
                    "commercial" => MarkerKind::Commercial,
                    _ => return None,
                };
                let start = Duration::from(cue.start).saturating_sub(offset);
                let end = Duration::from(cue.end).saturating_sub(offset);
                let end = duration.map_or(end, |duration| duration.min(end));

                (start < end).then(|| Marker::new(kind, start, end))
            })
            .collect();
        let part_uri = if part.url.starts_with("file://") {
            player_file_path(&part.url)?.display().to_string()
        } else if let Some(relay) = &relay {
            relay.resource(&part.url)?
        } else {
            return Err(PlayError::NoParts);
        };

        let mut source = MediaSource::new(part_uri)
            .with_title(planned.title.clone())
            .with_markers(markers);

        source.external_subtitles.clone_from(&external);

        if index == initial_part && planned.start_in_part.as_millis() != 0 {
            source = source.starting_at(planned.start_in_part.into());
        }

        parts.push(Part {
            source,
            offset,
            duration,
        });
    }

    let series = series.or_else(|| playback.episode()?.series.clone());
    let episode = episode.or_else(|| playback.episode().map(|_| planned.title.clone()));

    Ok(Prepared {
        series: series.unwrap_or_else(|| planned.title.clone()),
        episode: episode.unwrap_or_default(),
        parts,
        initial_part,
        local: if playback.is_local_copy() && planned.parts.len() == 1 {
            Some(player_file_path(&planned.parts[0].url)?)
        } else {
            None
        },
        tracking: playback.tracking().cloned(),
        presence: Box::new(app.server_presence(&playback)),
        shader_preferences: None,
        streaming: None,
        live: None,
        link: None,
        trailer: None,
        web: None,
        remote: Some(Remote {
            playback,
            relay,
            subtitles,
        }),
    })
}

fn listed(languages: &str) -> Vec<String> {
    languages
        .split(',')
        .map(str::trim)
        .filter(|language| !language.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Prepared {
    pub fn track_preferences(&self, settings: &PlayerSettings) -> TrackPreferences {
        let is_subbed_stream = self
            .streaming
            .as_ref()
            .is_some_and(|streaming| streaming.item.mode.is_subbed());

        TrackPreferences {
            audio_languages: if is_subbed_stream {
                Vec::new()
            } else {
                listed(&settings.audio_language)
            },
            subtitle_languages: listed(&settings.subtitle_language),
            subtitle_mode: if self.web.is_some() {
                SubtitleMode::Off
            } else {
                settings.subtitle_mode
            },
        }
    }

    pub fn is_live(&self) -> bool {
        self.live.is_some() || self.web.as_ref().is_some_and(|web| web.live)
    }

    pub fn shader_preferences(&self) -> Option<&TitleShaderPreferences> {
        self.remote
            .as_ref()
            .and_then(|remote| remote.session().shader_preferences())
            .or(self.shader_preferences.as_ref())
    }
}

impl Remote {
    pub(crate) fn session(&self) -> &Arc<PlaybackSession> {
        &self.playback
    }

    pub(crate) fn key(&self) -> &TitleKey {
        self.playback.key()
    }

    pub(crate) fn relay_addresses(&self) -> Option<RelayAddresses> {
        self.relay.as_ref().map(StreamRelay::addresses)
    }

    fn index(&self, track: &Track) -> Option<i32> {
        if let Some(uri) = &track.external_uri {
            return self
                .subtitles
                .iter()
                .find(|(_, url)| url == uri)
                .map(|(index, _)| *index);
        }

        (self.playback.source.method == PlayMethod::DirectPlay)
            .then_some(track.demux_index)
            .flatten()
    }

    pub fn apply_selection(&self, session: &PlayerSession, snapshot: &PlayerSnapshot) {
        for (kind, selected) in [
            (TrackKind::Audio, self.playback.source.audio_stream),
            (TrackKind::Subtitle, self.playback.source.subtitle_stream),
        ] {
            let target = match selected {
                Some(index) if index < 0 => Some(TrackTarget::Off),
                Some(index) => snapshot
                    .tracks
                    .iter()
                    .find(|track| track.kind == kind && self.index(track) == Some(index))
                    .map(|track| TrackTarget::Track(track.id)),
                None => None,
            };

            if let Some(target) = target {
                drop(session.send(PlayerCommand::SelectTrack { kind, target }));
            }
        }
    }
}

enum TimelineMessage {
    Report(PlaybackEvent, PlaybackProgress),
    Played(u64),
    Delivered(oneshot::Sender<()>),
}

#[derive(Default)]
struct PlaybackClock {
    previous: Option<(Instant, Duration, bool)>,
    pending: Duration,
}

impl PlaybackClock {
    fn sample(
        &mut self,
        now: Instant,
        position: Duration,
        playing: bool,
        seeked: bool,
        speed: f64,
    ) {
        let prior = self.previous.replace((now, position, playing));
        if let Some((then, earlier, was_playing)) = prior
            && playing
            && was_playing
            && !seeked
            && let Some(advanced) = position.checked_sub(earlier)
        {
            let elapsed = now.saturating_duration_since(then);
            let speed = if speed.is_finite() {
                speed.clamp(0.1, 8.0)
            } else {
                1.0
            };
            if !advanced.is_zero()
                && elapsed <= Duration::from_secs(3)
                && advanced <= elapsed.mul_f64(speed) + Duration::from_millis(450)
            {
                self.pending += elapsed.min(advanced.div_f64(speed));
            }
        }
    }

    fn drain(&mut self) -> u64 {
        std::mem::take(&mut self.pending)
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX)
    }
}

pub struct Timeline {
    send: mpsc::UnboundedSender<TimelineMessage>,
    clock: PlaybackClock,
    latest: PlaybackProgress,
    started: bool,
    ended: bool,
    state: Option<(bool, Instant)>,
    loading: StreamLoading,
    joins_loading: bool,
    plex_threshold: Option<u8>,
    reached: bool,
}

impl Timeline {
    pub fn new(ctx: &std::rc::Rc<Context>, prepared: &Prepared) -> Option<Self> {
        if prepared.trailer.is_some() || prepared.web.is_some() {
            return None;
        }

        let category = if prepared.live.is_some() {
            Some(ActivityCategory::LiveTv)
        } else if prepared.link.is_some() && prepared.tracking.is_none() {
            Some(ActivityCategory::SharedVideo)
        } else if prepared
            .remote
            .as_ref()
            .is_some_and(|remote| remote.session().is_audio())
        {
            Some(ActivityCategory::Music)
        } else {
            None
        };
        let activity = ctx.app.tracking().ok().map(|profile| (profile, category));
        let rewatch = prepared.tracking.as_ref().and_then(|run| {
            let (owner, _) = activity.as_ref()?;
            let label = match (prepared.series.as_str(), prepared.episode.as_str()) {
                ("", episode) => episode.to_owned(),
                (series, "") => series.to_owned(),
                (series, episode) if series == episode => series.to_owned(),
                (series, episode) => format!("{series} · {episode}"),
            };
            Some(crate::rewatch::listen(ctx, owner, run.clone(), label))
        });

        let (mut timeline, task) = Self::start(&ctx.runtime, prepared, None, activity, rewatch)?;

        timeline.joins_loading = ctx.app.device().is_handheld();
        ctx.track_reporter(task);
        Some(timeline)
    }

    pub fn start(
        runtime: &tokio::runtime::Handle,
        prepared: &Prepared,
        previous: Option<tokio::task::JoinHandle<()>>,
        activity: Option<(Arc<TrackingProfile>, Option<ActivityCategory>)>,
        mut rewatch: Option<oneshot::Sender<()>>,
    ) -> Option<(Self, tokio::task::JoinHandle<()>)> {
        if prepared.trailer.is_some() || prepared.web.is_some() {
            return None;
        }

        let playback = prepared
            .remote
            .as_ref()
            .map(|remote| remote.playback.clone());
        let tracking = prepared.tracking.clone();

        if playback.is_none() && tracking.is_none() && activity.is_none() {
            return None;
        }

        let duration = playback.as_ref().and_then(|playback| playback.duration());
        let plex_threshold = playback
            .as_ref()
            .and_then(|playback| playback.plex_watch_threshold());
        let server = playback.as_ref().and_then(|session| match session.key() {
            TitleKey::Server { server, .. } if !session.is_local_copy() => Some(server.clone()),
            _ => None,
        });
        let audio = activity
            .as_ref()
            .is_some_and(|(_, kind)| *kind == Some(ActivityCategory::Music));
        let anime = tracking
            .as_ref()
            .is_some_and(|track| track.identity().anilist.is_some());
        let video = if matches!(&activity, Some((_, None))) {
            playback
                .as_ref()
                .map(|p| (p.key().clone(), None))
                .or_else(|| {
                    tracking.as_ref().map(|t| {
                        (
                            t.identity().title.clone(),
                            Some(t.identity().episode.clone()),
                        )
                    })
                })
                .map(|(key, episode)| {
                    let label =
                        if prepared.episode.is_empty() || prepared.series == prepared.episode {
                            prepared.series.clone()
                        } else if prepared.series.is_empty() {
                            prepared.episode.clone()
                        } else {
                            format!("{} · {}", prepared.series, prepared.episode)
                        };
                    (key, episode, label)
                })
        } else {
            None
        };
        let (send, mut recv) = mpsc::unbounded_channel();

        let task = runtime.spawn(async move {
            let mut measured = false;

            if let Some(previous) = previous {
                let _ = previous.await;
            }

            while let Some(message) = recv.recv().await {
                let (event, progress) = match message {
                    TimelineMessage::Report(event, progress) => (event, progress),
                    TimelineMessage::Played(millis) => {
                        measured |= millis > 0;
                        if let Some((profile, _)) = &activity {
                            let _recorded =
                                profile.record_playback_time(server.as_ref(), audio, anime, millis);
                        }
                        continue;
                    }
                    TimelineMessage::Delivered(done) => {
                        let _ = done.send(());

                        continue;
                    }
                };
                let terminal = matches!(event, PlaybackEvent::Stopped | PlaybackEvent::Completed);

                if measured
                    && event == PlaybackEvent::Completed
                    && let (Some((profile, _)), Some((key, episode, title))) = (&activity, &video)
                {
                    let _ = profile.record_video_completion(key.clone(), episode.clone(), title);

                    measured = false;
                }
                if let Some((profile, Some(kind))) = &activity {
                    let milestone = match kind {
                        ActivityCategory::LiveTv => PlaybackEvent::Started,
                        _ => PlaybackEvent::Completed,
                    };
                    if event == milestone {
                        let _recorded = profile.record_activity(*kind);
                    }
                }

                if let Some(playback) = &playback {
                    let result = playback.report(event, progress).await;

                    if result.is_err() && terminal {
                        let _retry = playback.report(event, progress).await;
                    }
                } else if let Some(tracking) = &tracking {
                    let result = tracking.report(event, progress);

                    if result.is_err() && terminal {
                        let _retry = tracking.report(event, progress);
                    }
                }
                if terminal
                    && tracking.as_ref().is_some_and(|run| run.rewatch_pending())
                    && let Some(prompt) = rewatch.take()
                {
                    let _ = prompt.send(());
                }
                if terminal {
                    break;
                }
            }
        });

        Some((
            Self {
                send,
                clock: PlaybackClock::default(),
                latest: PlaybackProgress {
                    duration,
                    ..Default::default()
                },
                started: false,
                ended: false,
                state: None,
                loading: StreamLoading::default(),
                joins_loading: false,
                plex_threshold,
                reached: false,
            },
            task,
        ))
    }

    pub fn observe(
        &mut self,
        remote: Option<&Remote>,
        part: &Part,
        snapshot: &PlayerSnapshot,
        seeked: bool,
    ) {
        if self.ended
            || snapshot.path.as_deref() != Some(&part.source.uri)
            || !matches!(snapshot.phase, PlaybackPhase::Ready | PlaybackPhase::Ended)
        {
            self.clock.previous = None;
            return;
        }

        let now = Instant::now();

        self.clock.sample(
            now,
            part.offset.saturating_add(snapshot.position),
            snapshot.phase == PlaybackPhase::Ready && !snapshot.paused && !snapshot.buffering,
            seeked || snapshot.seeking,
            snapshot.speed,
        );
        if self.clock.pending >= UPDATE_INTERVAL {
            self.flush_clock();
        }

        let loads_again =
            self.loading.begins_again(now, snapshot.buffered_until) && self.joins_loading;

        if let Some(remote) = remote {
            remote.playback.set_loading(self.loading.goes_on(now));
        }

        let position = if snapshot.has_ended() {
            snapshot
                .duration
                .or(part.duration)
                .unwrap_or(snapshot.position)
        } else {
            snapshot.position
        };
        let selected = |kind| {
            snapshot
                .tracks
                .iter()
                .find(|track| track.kind == kind && track.is_selected)
        };

        self.latest.position = media_time(part.offset.saturating_add(position));
        self.latest.duration = remote
            .and_then(|remote| remote.playback.duration())
            .or_else(|| {
                if self.plex_threshold.is_some()
                    && remote.is_some_and(|remote| remote.playback.source.parts.len() > 1)
                {
                    return None;
                }
                snapshot
                    .duration
                    .or(part.duration)
                    .map(|duration| media_time(part.offset.saturating_add(duration)))
            })
            .or(self.latest.duration);
        self.latest.audio_stream =
            selected(TrackKind::Audio).and_then(|track| remote?.index(track));
        self.latest.subtitle_stream = match selected(TrackKind::Subtitle) {
            Some(track) => remote.and_then(|remote| remote.index(track)),
            None if snapshot
                .tracks
                .iter()
                .any(|track| track.kind == TrackKind::Subtitle) =>
            {
                Some(-1)
            }
            None => None,
        };

        let paused = snapshot.paused;
        let crossing = self.plex_threshold.is_some() && !self.reached && self.at_threshold();

        self.reached |= crossing;

        if !self.started {
            self.send(PlaybackEvent::Started);
            self.started = true;

            if paused {
                self.send_state(true);
            } else {
                self.state = Some((false, Instant::now()));
            }

            return;
        }

        if (crossing && !seeked && snapshot.phase == PlaybackPhase::Ready)
            || self
                .state
                .is_none_or(|(was_paused, _)| was_paused != paused)
        {
            self.send_state(paused);
        }
        if seeked {
            self.send(PlaybackEvent::Seeked);
            self.state = Some((paused, Instant::now()));
        } else if loads_again
            || self
                .state
                .is_some_and(|(_, last)| last.elapsed() >= UPDATE_INTERVAL)
        {
            self.send_state(paused);
        }
    }

    fn at_threshold(&self) -> bool {
        let percent = self.plex_threshold.unwrap_or(COMPLETION_PERCENT);
        self.latest.duration.is_some_and(|duration| {
            duration.as_millis() > 0
                && u128::from(self.latest.position.as_millis()) * 100
                    >= u128::from(duration.as_millis()) * u128::from(percent)
        })
    }

    pub fn settle(&mut self) -> oneshot::Receiver<()> {
        let (done, delivered) = oneshot::channel();

        if self.started && !self.ended {
            if self.reached || self.at_threshold() {
                self.finish(false);
            } else {
                self.flush_clock();
                self.send_state(true);
            }
        }

        let _ = self.send.send(TimelineMessage::Delivered(done));

        delivered
    }

    pub fn finish_replacement(&mut self, offered: bool) {
        self.finish(offered && self.plex_threshold.is_some());
    }

    pub fn finish(&mut self, eof: bool) {
        if !self.started || std::mem::replace(&mut self.ended, true) {
            return;
        }

        if eof && let Some(duration) = self.latest.duration {
            self.latest.position = duration;
        }

        let complete = eof || self.reached || self.at_threshold();

        self.flush_clock();
        self.send(if complete {
            PlaybackEvent::Completed
        } else {
            PlaybackEvent::Stopped
        });
    }

    fn send_state(&mut self, paused: bool) {
        self.send(if paused {
            PlaybackEvent::Paused
        } else {
            PlaybackEvent::Playing
        });
        self.state = Some((paused, Instant::now()));
    }

    fn flush_clock(&mut self) {
        let millis = self.clock.drain();
        if millis > 0 {
            let _ = self.send.send(TimelineMessage::Played(millis));
        }
    }

    fn send(&self, event: PlaybackEvent) {
        let _ = self.send.send(TimelineMessage::Report(event, self.latest));
    }
}

fn media_time(time: Duration) -> MediaDuration {
    MediaDuration::from_millis(time.as_millis().try_into().unwrap_or(u64::MAX))
}

#[cfg(test)]
mod playback_clock_tests {
    use super::*;

    #[test]
    fn measured_time_ignores_pauses_seeks_and_position_jumps() {
        let start = Instant::now();
        let mut clock = PlaybackClock::default();

        for (elapsed, position, playing, seeked) in [
            (0, 0, true, false),
            (1, 2, true, false),
            (2, 2, false, false),
            (3, 2, false, false),
            (4, 100, true, true),
            (5, 102, true, false),
            (6, 260, true, false),
            (12, 272, true, false),
        ] {
            clock.sample(
                start + Duration::from_secs(elapsed),
                Duration::from_secs(position),
                playing,
                seeked,
                2.0,
            );
        }

        assert_eq!(clock.drain(), 2000);
        assert_eq!(clock.drain(), 0);
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::*;

    fn finish(
        plex_threshold: Option<u8>,
        position: u64,
        replacement: Option<bool>,
    ) -> (PlaybackEvent, u64) {
        let (send, mut receive) = mpsc::unbounded_channel();
        let mut timeline = Timeline {
            send,
            clock: PlaybackClock::default(),
            latest: PlaybackProgress {
                position: MediaDuration::from_millis(position),
                duration: Some(MediaDuration::from_millis(100000)),
                ..Default::default()
            },
            started: true,
            ended: false,
            state: None,
            loading: StreamLoading::default(),
            joins_loading: false,
            plex_threshold,
            reached: false,
        };

        if let Some(offered) = replacement {
            timeline.finish_replacement(offered);
        } else {
            timeline.finish(false);
        }
        timeline.finish(true);

        let TimelineMessage::Report(event, progress) = receive.try_recv().unwrap() else {
            panic!()
        };

        assert!(receive.try_recv().is_err());
        (event, progress.position.as_millis())
    }

    #[test]
    fn accepting_up_next_or_autoplay_at_credits_finishes_plex_but_an_early_skip_preserves_resume() {
        assert_eq!(
            finish(Some(95), 82000, Some(true)),
            (PlaybackEvent::Completed, 100000)
        );
        assert_eq!(
            finish(Some(95), 82000, Some(false)),
            (PlaybackEvent::Stopped, 82000)
        );
        assert_eq!(
            finish(None, 82000, Some(true)),
            (PlaybackEvent::Stopped, 82000)
        );
    }

    #[test]
    fn leaving_first_saves_the_position_and_only_ends_what_was_finished() {
        let settled = |position| {
            let (send, mut receive) = mpsc::unbounded_channel();
            let mut timeline = Timeline {
                send,
                clock: PlaybackClock::default(),
                latest: PlaybackProgress {
                    position: MediaDuration::from_millis(position),
                    duration: Some(MediaDuration::from_millis(100000)),
                    ..Default::default()
                },
                started: true,
                ended: false,
                state: None,
                loading: StreamLoading::default(),
                joins_loading: false,
                plex_threshold: None,
                reached: false,
            };

            let delivered = timeline.settle();

            let Ok(TimelineMessage::Report(event, progress)) = receive.try_recv() else {
                panic!()
            };
            let Ok(TimelineMessage::Delivered(done)) = receive.try_recv() else {
                panic!()
            };

            done.send(()).unwrap();
            delivered.blocking_recv().unwrap();
            (event, progress.position.as_millis())
        };

        assert_eq!(settled(40000), (PlaybackEvent::Paused, 40000));
        assert_eq!(settled(93000), (PlaybackEvent::Completed, 93000));
    }

    #[test]
    fn close_respects_the_server_threshold_and_keeps_the_actual_position() {
        assert_eq!(
            finish(Some(95), 93000, None),
            (PlaybackEvent::Stopped, 93000)
        );
        assert_eq!(
            finish(Some(80), 80000, None),
            (PlaybackEvent::Completed, 80000)
        );
        assert_eq!(finish(None, 90000, None), (PlaybackEvent::Completed, 90000));
    }

    #[test]
    fn downloaded_file_matches_the_decoded_path_mpv_reports() {
        let path = std::env::temp_dir().join("episode #1.mkv");
        let url = url::Url::from_file_path(&path).unwrap();

        assert_eq!(player_file_path(url.as_str()).unwrap(), path);
        assert!(player_file_path("https://example.invalid/episode.mkv").is_err());
    }
}

#[cfg(test)]
mod web_video_tests {
    use akaru_app::{
        MemorySecretStore, StartConfig, WebChoice, WebLink, WebPick, WebQuality, WebVideo,
    };
    use akaru_player::{SessionConfig, StartupProfile};

    use super::*;

    #[test]
    fn an_expired_stream_is_renewed_where_it_stopped() {
        let video = WebVideo {
            link: WebLink::parse("https://example.org/watch").unwrap(),
            site: "Web".into(),
            id: "1".into(),
            uploader: String::new(),
            title: "Film".into(),
            picture: None,
            length: None,
            live: false,
            qualities: Vec::new(),
            subtitles: Vec::new(),
        };
        let mut web = WebMedia {
            live: false,
            stream: Some(WebStream {
                playback: Box::new(WebPlayback {
                    video,
                    pick: WebPick::UpTo(1080),
                }),
                renewed: None,
            }),
        };
        let minute = Duration::from_secs(60);
        let session = PlayerSession::start(SessionConfig::new(StartupProfile::headless())).unwrap();
        let mut snapshot = (*session.snapshot()).clone();
        let place = |web: &WebMedia, snapshot: &PlayerSnapshot| {
            web.renewal(snapshot, Some(minute))
                .map(|renewal| renewal.position)
        };

        snapshot.phase = PlaybackPhase::Ended;
        snapshot.position = 12 * minute;
        snapshot.duration = Some(40 * minute);

        assert_eq!(place(&web, &snapshot), None);

        snapshot.address_refused = true;

        assert_eq!(place(&web, &snapshot), Some(Some(12 * minute)));

        snapshot.phase = PlaybackPhase::Failed;

        assert_eq!(place(&web, &snapshot), Some(Some(minute)));

        snapshot.phase = PlaybackPhase::Ended;
        snapshot.position = 40 * minute;

        assert_eq!(place(&web, &snapshot), None);

        web.live = true;

        assert_eq!(place(&web, &snapshot), Some(None));

        web.stream.as_mut().unwrap().renewed = Some(Instant::now());

        assert_eq!(place(&web, &snapshot), None);
    }

    #[tokio::test]
    async fn live_web_video_keeps_its_titles_and_has_no_timeline() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::start(
            StartConfig {
                database_path: dir.path().join("test.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let choice = WebChoice {
            id: "1".into(),
            format: "1".into(),
            audio: None,
        };
        let video = WebVideo {
            link: WebLink::parse("https://example.org/live").unwrap(),
            site: "Web".into(),
            id: "1".into(),
            uploader: "Channel".into(),
            title: "Live film".into(),
            picture: None,
            length: None,
            live: true,
            qualities: vec![WebQuality {
                choice: choice.clone(),
                label: "Video".into(),
                height: None,
                bytes: None,
                video: WebLink::parse("https://example.org/stream.m3u8").unwrap(),
                audio: None,
                audio_only: false,
                headers: Vec::new(),
                container: "mp4".into(),
            }],
            subtitles: Vec::new(),
        };

        let request = PlayRequest::WebVideo(Box::new(WebPlayback {
            video,
            pick: WebPick::Quality(choice),
        }));
        let prepared = prepare(&app, request, None).await.unwrap();

        assert!(prepared.is_live());
        assert_eq!(prepared.series, "Channel");
        assert_eq!(prepared.episode, "Live film");
        assert!(prepared.parts[0].duration.is_none());
        assert!(prepared.remote.is_none());
        assert!(prepared.tracking.is_none());
        assert!(
            Timeline::start(
                &tokio::runtime::Handle::current(),
                &prepared,
                None,
                None,
                None
            )
            .is_none()
        );
    }
}
