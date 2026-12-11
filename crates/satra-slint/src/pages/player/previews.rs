use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use satra_app::{PlayMethod, PlaybackSession, PreviewIndex};
use satra_player::{
    ContentKey, IndexError, MediaSource, PlayerSnapshot, PreviewFrame, ServerIndex, Storyboard,
    StoryboardStatus, StoryboardStore, StreamProtocol, Thumbnailer, TileLayout, bif_index,
    storyboard::MAX_INTERVAL, thumbnail::ThumbnailerOptions, tile_index,
};
use tokio::{runtime::Handle, task::AbortHandle};

use crate::playback::Prepared;

const RESTORE_POLL: Duration = Duration::from_millis(50);

struct Origin {
    content: ContentKey,
    generate: bool,
    network: bool,
    coarse: bool,
    protocols: Vec<StreamProtocol>,
    server: Option<Arc<PlaybackSession>>,
}

fn origin(playback: &Prepared, part: usize, media: &MediaSource) -> Option<Origin> {
    if playback.live.is_some() {
        return None;
    }

    if let Some(path) = &playback.local {
        return Some(Origin {
            content: ContentKey::from_file(path)
                .unwrap_or_else(|_| ContentKey::from_identity(&path.to_string_lossy())),
            generate: true,
            network: false,
            coarse: false,
            protocols: Vec::new(),
            server: None,
        });
    }

    if let Some(streaming) = &playback.streaming {
        return Some(Origin {
            content: ContentKey::from_identity(&streaming.preview.identity),
            generate: true,
            network: true,
            coarse: streaming.preview.segmented,
            protocols: streaming
                .torrent
                .iter()
                .map(|(session, _)| session.preview_protocol())
                .collect(),
            server: None,
        });
    }

    if let Some(remote) = &playback.remote {
        let source = &remote.session().source;

        return Some(Origin {
            content: ContentKey::from_identity(&format!(
                "server:{:?}:{:?}:{part}",
                remote.key(),
                source.version
            )),
            generate: source.method == PlayMethod::DirectPlay,
            network: true,
            coarse: false,
            protocols: Vec::new(),
            server: Some(Arc::clone(remote.session())),
        });
    }

    let network = media.uri.contains("://") && !media.uri.starts_with("file://");

    Some(Origin {
        content: ContentKey::from_identity(&media.uri),
        generate: true,
        network,
        coarse: false,
        protocols: Vec::new(),
        server: None,
    })
}

fn generator(
    media: MediaSource,
    storyboard: &Arc<Storyboard>,
    protocols: Vec<StreamProtocol>,
) -> Option<Thumbnailer> {
    Thumbnailer::open(
        media,
        Arc::clone(storyboard),
        ThumbnailerOptions {
            protocols,
            ..ThumbnailerOptions::default()
        },
    )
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

async fn fetch_index(
    session: Arc<PlaybackSession>,
    part: usize,
    storyboard: Arc<Storyboard>,
) -> bool {
    while !storyboard.is_restored() {
        tokio::time::sleep(RESTORE_POLL).await;
    }

    if storyboard.is_indexed() {
        return true;
    }

    let Ok(Some(index)) = session.seek_previews(part as u32).await else {
        return false;
    };
    let Ok(Ok(index)) = tokio::task::spawn_blocking(move || server_index(index)).await else {
        return false;
    };

    storyboard.add_index(index);
    true
}

struct IndexFetch {
    task: AbortHandle,
    missing: Arc<AtomicBool>,
    fallback: Option<MediaSource>,
}

impl IndexFetch {
    fn start(
        runtime: &Handle,
        session: Arc<PlaybackSession>,
        part: usize,
        storyboard: &Arc<Storyboard>,
        fallback: Option<MediaSource>,
    ) -> Self {
        let missing = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&missing);
        let storyboard = Arc::clone(storyboard);

        let task = runtime
            .spawn(async move {
                if !fetch_index(session, part, storyboard).await {
                    flag.store(true, Ordering::Release);
                }
            })
            .abort_handle();

        Self {
            task,
            missing,
            fallback,
        }
    }

    fn take_fallback(&mut self) -> Option<MediaSource> {
        if self.missing.load(Ordering::Acquire) {
            self.fallback.take()
        } else {
            None
        }
    }
}

impl Drop for IndexFetch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) struct Previews {
    storyboard: Arc<Storyboard>,
    thumbnailer: Option<Thumbnailer>,
    fetch: Option<IndexFetch>,
    network: bool,
    hover: Option<Duration>,
    shown: Option<(Duration, u64)>,
}

impl Previews {
    pub(super) fn open(
        store: &Arc<StoryboardStore>,
        runtime: &Handle,
        playback: &Prepared,
        part: usize,
        media: &MediaSource,
    ) -> Option<Self> {
        let origin = origin(playback, part, media)?;
        let storyboard = store.open(origin.content);

        if origin.coarse {
            storyboard.set_floor(MAX_INTERVAL);
        }

        let (thumbnailer, fetch) = match origin.server {
            Some(session) => {
                let fallback = origin.generate.then(|| media.clone());

                (
                    None,
                    Some(IndexFetch::start(
                        runtime,
                        session,
                        part,
                        &storyboard,
                        fallback,
                    )),
                )
            }
            None if origin.generate => (
                generator(media.clone(), &storyboard, origin.protocols),
                None,
            ),
            None => (None, None),
        };

        Some(Self {
            storyboard,
            thumbnailer,
            fetch,
            network: origin.network,
            hover: None,
            shown: None,
        })
    }

    pub(super) fn thumbnailer(&self) -> Option<&Thumbnailer> {
        self.thumbnailer.as_ref()
    }

    pub(super) fn ready(&self) -> bool {
        !self.storyboard.is_empty() && self.storyboard.status() != StoryboardStatus::NoVideo
    }

    pub(super) fn observe(&mut self, snapshot: &PlayerSnapshot) {
        if let Some(media) = self.fetch.as_mut().and_then(IndexFetch::take_fallback) {
            self.thumbnailer = generator(media, &self.storyboard, Vec::new());
        }
        if let Some(duration) = snapshot.duration {
            self.storyboard.set_duration(duration);
        }
        if self.network {
            self.storyboard
                .set_held(snapshot.buffering || snapshot.seeking);
        }
    }

    pub(super) fn hover(&mut self, at: Duration) -> Option<PreviewFrame> {
        self.hover = Some(at);

        match &self.thumbnailer {
            Some(thumbnailer) => thumbnailer.focus(at),
            None => self.storyboard.focus(at),
        }

        self.next_frame()
    }

    pub(super) fn leave(&mut self) {
        self.hover = None;
        self.shown = None;
    }

    pub(super) fn refresh(&mut self) -> Option<PreviewFrame> {
        let version = self.storyboard.version();

        if self.hover.is_none() || self.shown.is_some_and(|(_, seen)| seen == version) {
            return None;
        }

        self.next_frame()
    }

    fn next_frame(&mut self) -> Option<PreviewFrame> {
        let version = self.storyboard.version();
        let frame = self.storyboard.frame_near(self.hover?)?;
        let unchanged = self.shown.is_some_and(|(at, _)| at == frame.at);

        self.shown = Some((frame.at, version));

        (!unchanged).then_some(frame)
    }
}
