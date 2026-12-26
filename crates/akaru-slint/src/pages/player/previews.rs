use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{PlayMethod, PlaybackSession, PreviewIndex};
use akaru_player::{
    ContentKey, IndexError, MediaSource, PlayerSnapshot, PreviewFrame, ServerIndex, Storyboard,
    StoryboardStore, StreamProtocol, Thumbnailer, TileLayout, bif_index,
    storyboard::{MAX_INTERVAL, Sweep},
    thumbnail::ThumbnailerOptions,
    tile_index,
};
use tokio::{
    runtime::Handle,
    sync::oneshot::{self, error::TryRecvError},
    task::AbortHandle,
};

use crate::{
    playback::{Prepared, Remote},
    stream::RelayAddresses,
};

const RESTORE_POLL: Duration = Duration::from_millis(50);
const LONGEST_OLD_PICTURE: Duration = Duration::from_millis(400);
const LONGEST_EMPTY_FRAME: Duration = Duration::from_secs(3);
const NETWORK_FRAME_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, thiserror::Error)]
enum Missing {
    #[error("live television has no pictures to seek to")]
    LiveTelevision,
    #[error("a live web video has no pictures to seek to")]
    LiveWebVideo,
    #[error("the server has no preview pictures and did not name the original file")]
    OriginalFile,
    #[error("the preview decoder did not start")]
    Decoder,
}

impl Missing {
    fn report(self) {
        tracing::info!(reason = %self, "no seek previews");
    }
}

struct ServerSupply {
    session: Arc<PlaybackSession>,
    part: usize,
    direct: Option<MediaSource>,
    relay: Option<RelayAddresses>,
}

struct Origin {
    content: ContentKey,
    sweep: Sweep,
    network: bool,
    floor: Duration,
    lead: Duration,
    protocols: Vec<StreamProtocol>,
    server: Option<ServerSupply>,
}

impl Origin {
    fn file(path: &Path) -> Self {
        Self {
            content: ContentKey::from_file(path)
                .unwrap_or_else(|_| ContentKey::from_identity(&path.to_string_lossy())),
            sweep: Sweep::Exact,
            network: false,
            floor: Duration::ZERO,
            lead: Duration::ZERO,
            protocols: Vec::new(),
            server: None,
        }
    }

    fn network(identity: &str) -> Self {
        Self {
            content: ContentKey::from_identity(identity),
            sweep: Sweep::Keyframes,
            network: true,
            floor: Duration::ZERO,
            lead: Duration::ZERO,
            protocols: Vec::new(),
            server: None,
        }
    }

    fn server(remote: &Remote, part: usize, media: &MediaSource) -> Self {
        let source = &remote.session().source;
        let direct = source.method == PlayMethod::DirectPlay;

        let lead = match source.parts.as_slice() {
            [only] if !direct => only.timeline_offset.into(),
            _ => Duration::ZERO,
        };

        Self {
            lead,
            server: Some(ServerSupply {
                session: Arc::clone(remote.session()),
                part,
                direct: direct.then(|| media.clone()),
                relay: remote.relay_addresses(),
            }),
            ..Self::network(&format!(
                "server:{:?}:{:?}:{part}",
                remote.key(),
                source.version
            ))
        }
    }

    fn of(playback: &Prepared, part: usize, media: &MediaSource) -> Self {
        if let Some(path) = &playback.local {
            return Self::file(path);
        }

        if let Some(streaming) = &playback.streaming {
            return Self {
                floor: if streaming.preview.segmented {
                    MAX_INTERVAL
                } else {
                    Duration::ZERO
                },
                protocols: streaming
                    .torrent
                    .iter()
                    .map(|(session, _)| session.preview_protocol())
                    .collect(),
                ..Self::network(&streaming.preview.identity)
            };
        }

        if is_file(media) {
            return Self::file(Path::new(&media.uri));
        }

        playback.remote.as_ref().map_or_else(
            || Self::network(&media.uri),
            |remote| Self::server(remote, part, media),
        )
    }

    fn sweep(&self, touched: bool) -> Sweep {
        match (touched, self.network) {
            (false, _) => self.sweep,
            (true, false) => Sweep::Keyframes,
            (true, true) => Sweep::HoveredOnly,
        }
    }
}

fn is_file(media: &MediaSource) -> bool {
    !media.uri.contains("://")
}

fn generator(
    media: MediaSource,
    storyboard: &Arc<Storyboard>,
    protocols: Vec<StreamProtocol>,
) -> Option<Thumbnailer> {
    let defaults = ThumbnailerOptions::default();
    let frame_timeout = if is_file(&media) {
        defaults.frame_timeout
    } else {
        NETWORK_FRAME_TIMEOUT
    };

    Thumbnailer::open(
        media,
        Arc::clone(storyboard),
        ThumbnailerOptions {
            protocols,
            frame_timeout,
            ..defaults
        },
    )
    .inspect_err(|_| Missing::Decoder.report())
    .ok()
}

fn server_index(index: PreviewIndex) -> Result<ServerIndex, IndexError> {
    match index {
        PreviewIndex::Bif(bytes) => bif_index(&bytes),
        PreviewIndex::Tiles(tiles) => tile_index(
            &tiles.sheets,
            TileLayout {
                interval: tiles.interval,
                width: tiles.width,
                height: tiles.height,
                columns: tiles.columns,
                rows: tiles.rows,
                count: tiles.count,
            },
        ),
    }
}

async fn has_index(session: &PlaybackSession, part: usize, storyboard: &Storyboard) -> bool {
    while !storyboard.is_restored() {
        tokio::time::sleep(RESTORE_POLL).await;
    }

    if storyboard.is_indexed() {
        return storyboard.len() > 1;
    }

    let Ok(Some(index)) = session.seek_previews(part as u32).await else {
        return false;
    };
    let Ok(Ok(index)) = tokio::task::spawn_blocking(move || server_index(index)).await else {
        return false;
    };

    if index.frames.len() < 2 {
        return false;
    }

    storyboard.add_index(index);
    true
}

impl ServerSupply {
    async fn original(&self) -> Option<MediaSource> {
        let url = self
            .session
            .original_file(self.part as u32)
            .await
            .ok()
            .flatten()?;
        let uri = self.relay.as_ref()?.resource(url.as_str()).ok()?;

        Some(MediaSource::new(uri))
    }

    async fn thumbnailer(self, storyboard: Arc<Storyboard>) -> Option<Thumbnailer> {
        if has_index(&self.session, self.part, &storyboard).await {
            return None;
        }

        let media = if let Some(media) = self.direct {
            media
        } else {
            storyboard.set_sweep(Sweep::HoveredOnly);

            let original = self.original().await;

            if original.is_none() {
                Missing::OriginalFile.report();
            }
            original?
        };

        tokio::task::spawn_blocking(move || generator(media, &storyboard, Vec::new()))
            .await
            .ok()
            .flatten()
    }
}

struct Starting {
    task: AbortHandle,
    thumbnailer: oneshot::Receiver<Option<Thumbnailer>>,
}

impl Starting {
    fn new(
        runtime: &Handle,
        start: impl Future<Output = Option<Thumbnailer>> + Send + 'static,
    ) -> Self {
        let (send, thumbnailer) = oneshot::channel();

        let task = runtime
            .spawn(async move {
                let _ = send.send(start.await);
            })
            .abort_handle();

        Self { task, thumbnailer }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) enum PreviewUpdate {
    Unchanged,
    Clear,
    Loading,
    Frame(PreviewFrame),
}

#[derive(Clone, Copy, PartialEq)]
enum Waiting {
    No,
    Since(Instant),
    GivenUp,
}

struct OnDemand {
    pending: Option<(Handle, MediaSource)>,
    busy: bool,
}

pub(super) struct Previews {
    on_demand: Option<OnDemand>,
    storyboard: Arc<Storyboard>,
    thumbnailer: Option<Thumbnailer>,
    starting: Option<Starting>,
    network: bool,
    lead: Duration,
    hover: Option<Duration>,
    shown: Option<Duration>,
    waiting: Waiting,
    may_wait: bool,
    seen_version: Option<u64>,
}

impl Previews {
    fn new(storyboard: Arc<Storyboard>, network: bool) -> Self {
        Self {
            on_demand: None,
            storyboard,
            thumbnailer: None,
            starting: None,
            network,
            lead: Duration::ZERO,
            hover: None,
            shown: None,
            waiting: Waiting::No,
            may_wait: true,
            seen_version: None,
        }
    }

    pub(super) fn open(
        store: &Arc<StoryboardStore>,
        runtime: &Handle,
        playback: &Prepared,
        part: usize,
        media: &MediaSource,
        needs_still: bool,
        touched: bool,
    ) -> Option<Self> {
        if playback.trailer.is_some() {
            return Some(Self::unsaved(runtime, media, needs_still));
        }
        if playback.live.is_some() {
            Missing::LiveTelevision.report();
            return None;
        }
        if playback.web.is_some() {
            if playback.is_live() {
                Missing::LiveWebVideo.report();
                return None;
            }
            return Some(Self::unsaved(runtime, media, needs_still));
        }

        let origin = Origin::of(playback, part, media);
        let storyboard = store.open(origin.content);

        storyboard.set_sweep(origin.sweep(touched));
        storyboard.set_floor(origin.floor);

        let mut previews = Self::new(Arc::clone(&storyboard), origin.network);

        previews.lead = origin.lead;
        previews.may_wait = origin.protocols.is_empty();
        if let Some(server) = origin.server {
            previews.starting = Some(Starting::new(runtime, server.thumbnailer(storyboard)));
        } else {
            previews.thumbnailer = generator(media.clone(), &storyboard, origin.protocols);
        }

        Some(previews)
    }

    pub(super) fn show_only_what_is_asked_for(&self) {
        self.storyboard.set_sweep(Sweep::HoveredOnly);
    }

    fn unsaved(runtime: &Handle, media: &MediaSource, needs_still: bool) -> Self {
        let storyboard = Storyboard::in_memory(ContentKey::from_identity(&media.uri));
        let mut previews = Self::new(Arc::clone(&storyboard), true);

        storyboard.set_sweep(Sweep::Keyframes);
        storyboard.set_held(!needs_still);
        if needs_still {
            previews.thumbnailer = generator(media.clone(), &storyboard, Vec::new());
        } else {
            previews.on_demand = Some(OnDemand {
                pending: Some((runtime.clone(), media.clone())),
                busy: false,
            });
        }

        previews
    }

    fn start_on_demand(&mut self) {
        let Some(on_demand) = &mut self.on_demand else {
            return;
        };

        self.storyboard.set_held(on_demand.busy);

        let Some((runtime, media)) = on_demand.pending.take() else {
            return;
        };
        let storyboard = Arc::clone(&self.storyboard);

        self.starting = Some(Starting::new(&runtime, async move {
            tokio::task::spawn_blocking(move || generator(media, &storyboard, Vec::new()))
                .await
                .ok()
                .flatten()
        }));
    }

    fn take_started(&mut self) {
        let Some(starting) = &mut self.starting else {
            return;
        };

        match starting.thumbnailer.try_recv() {
            Err(TryRecvError::Empty) => {}
            outcome => {
                self.thumbnailer = outcome.ok().flatten();
                self.starting = None;
            }
        }
    }

    pub(super) fn thumbnailer(&self) -> Option<&Thumbnailer> {
        self.thumbnailer.as_ref()
    }

    pub(super) fn observe(&mut self, snapshot: &PlayerSnapshot) {
        self.take_started();
        if let Some(duration) = snapshot.duration {
            self.storyboard.set_duration(duration + self.lead);
        }
        if self.network {
            let busy = snapshot.buffering || snapshot.seeking;

            if let Some(on_demand) = &mut self.on_demand {
                on_demand.busy = busy;
            }

            let held = busy || (self.on_demand.is_some() && self.hover.is_none());
            let was_held = self.storyboard.is_held();

            self.storyboard.set_held(held);

            if was_held
                && !held
                && let Some(thumbnailer) = &self.thumbnailer
            {
                thumbnailer.wake();
            }
        }
    }

    fn focus(&self, at: Duration) {
        match &self.thumbnailer {
            Some(thumbnailer) => thumbnailer.focus(at),
            None => self.storyboard.focus(at),
        }
    }

    pub(super) fn hover(&mut self, at: Duration) -> PreviewUpdate {
        let at = at + self.lead;

        self.hover = Some(at);
        self.start_on_demand();
        self.focus(at);
        self.next_frame()
    }

    pub(super) fn has_stills(&self) -> bool {
        self.on_demand.is_none()
            && (self.thumbnailer.is_some() || self.starting.is_some() || self.storyboard.len() > 1)
    }

    pub(super) fn still_at(&self, at: Duration) -> Option<PreviewFrame> {
        let at = at + self.lead;
        let still = self.storyboard.hover_frame(at);

        if still.is_none() {
            self.focus(at);
        }

        still
    }

    pub(super) fn leave(&mut self) {
        self.hover = None;
        if self.on_demand.is_some() {
            self.storyboard.set_held(true);
        }
        self.shown = None;
        self.waiting = Waiting::No;
        self.seen_version = None;
    }

    pub(super) fn refresh(&mut self) -> PreviewUpdate {
        self.take_started();

        let Some(at) = self.hover else {
            return PreviewUpdate::Unchanged;
        };

        self.storyboard.focus(at);
        if self.seen_version != Some(self.storyboard.version()) {
            return self.next_frame();
        }
        if matches!(self.waiting, Waiting::Since(_)) {
            return self.wait();
        }
        PreviewUpdate::Unchanged
    }

    fn next_frame(&mut self) -> PreviewUpdate {
        self.seen_version = Some(self.storyboard.version());

        if let Some(frame) = self.hover.and_then(|at| self.storyboard.hover_frame(at)) {
            self.waiting = Waiting::No;
            return if self.shown.replace(frame.at) == Some(frame.at) {
                PreviewUpdate::Unchanged
            } else {
                PreviewUpdate::Frame(frame)
            };
        }

        self.wait()
    }

    fn wait(&mut self) -> PreviewUpdate {
        let can_wait = self.may_wait
            && self.waiting != Waiting::GivenUp
            && self.thumbnailer.is_some()
            && !self.storyboard.is_empty()
            && self.storyboard.is_filling();

        if !can_wait {
            return self.stop_waiting(Waiting::No);
        }

        let Waiting::Since(since) = self.waiting else {
            self.waiting = Waiting::Since(Instant::now());

            return if self.shown.is_some() {
                PreviewUpdate::Unchanged
            } else {
                PreviewUpdate::Loading
            };
        };

        if since.elapsed() > LONGEST_EMPTY_FRAME {
            return self.stop_waiting(Waiting::GivenUp);
        }
        if since.elapsed() > LONGEST_OLD_PICTURE && self.shown.take().is_some() {
            return PreviewUpdate::Loading;
        }
        PreviewUpdate::Unchanged
    }

    fn stop_waiting(&mut self, next: Waiting) -> PreviewUpdate {
        let was_shown = self.shown.take().is_some();
        let was_waiting = matches!(self.waiting, Waiting::Since(_));

        if self.waiting != Waiting::GivenUp {
            self.waiting = next;
        }

        if was_shown || was_waiting {
            PreviewUpdate::Clear
        } else {
            PreviewUpdate::Unchanged
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{App, MediaBrowserKind, MemorySecretStore, StartConfig};
    use akaru_player::{PlayerSession, SessionConfig, StartupProfile, storyboard::DEFAULT_BUDGET};
    use axum::{
        Router,
        body::Body,
        extract::State,
        http::{HeaderMap, StatusCode, Uri, header},
        response::{IntoResponse, Response},
    };
    use parking_lot::Mutex;
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;
    use crate::{navigation::PlayRequest, playback, prepare_profile};

    const FILM: &[u8] = include_bytes!("../../../../../fixtures/player/two-languages.mkv");
    const FILM_LENGTH: Duration = Duration::from_secs(6);
    const HOVERED: Duration = Duration::from_secs(5);

    #[derive(Clone)]
    struct FakeServer {
        transcodes: bool,
        streamed: Arc<Mutex<Vec<String>>>,
    }

    fn film(headers: &HeaderMap) -> Response {
        let asked = headers
            .get(header::RANGE)
            .and_then(|range| range.to_str().ok()?.strip_prefix("bytes="));
        let (first, last) = asked
            .and_then(|range| range.split_once('-'))
            .unwrap_or(("0", ""));
        let first: usize = first.parse().unwrap();
        let last = last
            .parse::<usize>()
            .unwrap_or(usize::MAX)
            .min(FILM.len() - 1);

        if first >= FILM.len() {
            return StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        }

        (
            StatusCode::PARTIAL_CONTENT,
            [
                (header::CONTENT_TYPE, "video/x-matroska".to_owned()),
                (header::ACCEPT_RANGES, "bytes".to_owned()),
                (
                    header::CONTENT_RANGE,
                    format!("bytes {first}-{last}/{}", FILM.len()),
                ),
            ],
            Body::from(&FILM[first..=last]),
        )
            .into_response()
    }

    async fn respond(State(server): State<FakeServer>, uri: Uri, headers: HeaderMap) -> Response {
        let source = json!({
            "Id": "movie", "Container": "mkv", "RunTimeTicks": 60_000_000_u64,
            "SupportsDirectPlay": !server.transcodes, "SupportsDirectStream": false,
            "TranscodingUrl": "/Videos/movie/main.m3u8",
            "MediaStreams": [{"Type": "Video", "Index": 0, "Width": 320, "Height": 180}],
        });

        let body = match uri.path() {
            "/System/Info/Public" => json!({
                "ServerName": "Screening Room", "Version": "10.10.7", "Id": "server",
                "ProductName": "Jellyfin Server", "StartupWizardCompleted": true,
            }),
            "/Users/AuthenticateByName" => json!({
                "User": {"Id": "viewer", "Name": "test-user"},
                "AccessToken": "test-token", "ServerId": "server",
            }),
            "/Users/Me" | "/Users/viewer" => json!({"Id": "viewer"}),
            "/Items/movie" | "/Users/viewer/Items/movie" => json!({
                "Id": "movie", "Name": "Northbound", "Type": "Movie",
                "RunTimeTicks": 60_000_000_u64, "MediaSources": [source],
            }),
            "/Items/movie/PlaybackInfo" => {
                json!({"PlaySessionId": "session", "MediaSources": [source]})
            }
            path if path.starts_with("/Videos/") => {
                server.streamed.lock().push(path.to_owned());

                return film(&headers);
            }
            _ => json!({"TotalRecordCount": 0, "Items": []}),
        };

        (
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response()
    }

    struct Watching {
        _app: App,
        _folder: tempfile::TempDir,
        playback: Prepared,
        streamed: Arc<Mutex<Vec<String>>>,
        previews: Previews,
        snapshot: PlayerSnapshot,
    }

    impl Watching {
        async fn start(transcodes: bool, touched: bool) -> Self {
            let server = FakeServer {
                transcodes,
                streamed: Arc::default(),
            };
            let streamed = Arc::clone(&server.streamed);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            let routes = Router::new().fallback(respond).with_state(server);

            tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });

            let folder = tempfile::tempdir().unwrap();
            let app = App::start(
                StartConfig {
                    database_path: folder.path().join("app.redb"),
                    synthetic_catalog: false,
                },
                Arc::new(MemorySecretStore::default()),
            )
            .await
            .unwrap();

            prepare_profile(&app).await.unwrap();
            app.finish_profile_setup().await.unwrap();

            let account = app
                .sign_in_with_password(
                    MediaBrowserKind::Jellyfin,
                    vec![address],
                    "test-user".into(),
                    "test-password".into(),
                    true,
                )
                .await
                .unwrap();
            let request = PlayRequest::Title {
                key: akaru_app::TitleKey::Server {
                    server: account.id,
                    item: akaru_app::ServerItemId::new("movie"),
                },
                series: None,
                episode: None,
            };
            let playback = playback::prepare(&app, request, None).await.unwrap();
            let previews = Previews::open(
                &StoryboardStore::new(folder.path().join("storyboards"), DEFAULT_BUDGET),
                &Handle::current(),
                &playback,
                0,
                &playback.parts[0].source,
                false,
                touched,
            )
            .unwrap();
            let session =
                PlayerSession::start(SessionConfig::new(StartupProfile::headless())).unwrap();
            let mut snapshot = (*session.snapshot()).clone();

            snapshot.duration = Some(FILM_LENGTH);

            Self {
                _app: app,
                _folder: folder,
                playback,
                streamed,
                previews,
                snapshot,
            }
        }

        async fn until(&mut self, what: &str, mut done: impl FnMut(&mut Previews) -> bool) {
            let started = Instant::now();

            while !done(&mut self.previews) {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "still waiting for {what}"
                );

                self.previews.observe(&self.snapshot);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }

        async fn until_pictured(&mut self, at: Duration) {
            let mut update = self.previews.hover(at);

            self.until("the hovered picture", |previews| {
                let pictured = matches!(&update, PreviewUpdate::Frame(frame) if frame.at == at);

                if !pictured {
                    update = previews.refresh();
                }
                pictured
            })
            .await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_transcoded_title_reads_its_original_file_once_the_pointer_asks() {
        let mut watching = Watching::start(true, false).await;

        assert_eq!(
            watching
                .playback
                .remote
                .as_ref()
                .unwrap()
                .session()
                .source
                .method,
            PlayMethod::Transcode
        );

        watching
            .until("the decoder", |previews| previews.thumbnailer.is_some())
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;

        assert!(watching.streamed.lock().is_empty());

        watching.until_pictured(HOVERED).await;

        assert_eq!(watching.previews.storyboard.len(), 1);
        assert!(
            watching
                .streamed
                .lock()
                .iter()
                .all(|path| path == "/Videos/movie/stream")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_directly_played_title_fills_its_previews_before_any_hover() {
        let mut watching = Watching::start(false, false).await;

        watching
            .until("the pictures", |previews| !previews.storyboard.is_empty())
            .await;
        watching.until_pictured(HOVERED).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_reads_only_the_pictures_a_finger_asks_for() {
        let mut watching = Watching::start(false, true).await;

        watching
            .until("the decoder", |previews| previews.thumbnailer.is_some())
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;

        assert!(watching.streamed.lock().is_empty());

        watching.until_pictured(HOVERED).await;

        assert_eq!(watching.previews.storyboard.len(), 1);
    }

    #[test]
    fn a_phone_reads_a_file_on_it_with_little_work() {
        let file = Origin::file(Path::new("/films/northbound.mkv"));

        assert_eq!(file.sweep(false), Sweep::Exact);
        assert_eq!(file.sweep(true), Sweep::Keyframes);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_last_picture_stays_until_the_next_one_is_ready() {
        let elsewhere = Duration::from_secs(1);
        let mut watching = Watching::start(true, false).await;

        watching.until_pictured(HOVERED).await;

        assert!(matches!(
            watching.previews.hover(elsewhere),
            PreviewUpdate::Unchanged
        ));
        assert_eq!(watching.previews.shown, Some(HOVERED));

        watching.until_pictured(elsewhere).await;

        assert_eq!(watching.previews.shown, Some(elsewhere));
    }

    #[tokio::test]
    async fn unopened_trailer_seek_bar_never_creates_a_decoder_or_disk_storyboard() {
        let media = MediaSource::new("http://127.0.0.1:1/trailer".to_owned());
        let mut previews = Previews::unsaved(&Handle::current(), &media, false);

        assert!(previews.storyboard.is_restored());
        assert!(previews.storyboard.is_held());
        assert!(previews.thumbnailer.is_none());
        assert!(previews.on_demand.as_ref().unwrap().pending.is_some());
        assert!(previews.starting.is_none());

        previews.leave();

        assert!(previews.storyboard.is_held());
    }
}
