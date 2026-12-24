use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_app::{PlayMethod, PlaybackSession, PreviewIndex};
use akaru_player::{
    ContentKey, IndexError, MediaSource, PlayerSnapshot, PreviewFrame, ServerIndex, Storyboard,
    StoryboardStore, StreamProtocol, Thumbnailer, TileLayout, bif_index, storyboard::MAX_INTERVAL,
    thumbnail::ThumbnailerOptions, tile_index,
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
    if playback.live.is_some() || playback.web.is_some() {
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
        return storyboard.len() > 1;
    }

    let Ok(Some(index)) = session.seek_previews(part as u32).await else {
        return false;
    };
    let Ok(Ok(index)) = tokio::task::spawn_blocking(move || server_index(index)).await else {
        return false;
    };

    let spans_video = index.frames.len() > 1;

    storyboard.add_index(index);
    spans_video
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

pub(super) enum PreviewUpdate {
    Unchanged,
    Clear,
    Frame(PreviewFrame),
}

// Trailer relay URLs are unique to one viewing. Never create a persistent
// storyboard for them, or open a second media stream just to show a trailer.
// If the user actually scrubs, initialize mpv off the UI thread.
struct OnDemand {
    pending: Option<(Handle, MediaSource)>,
    starting: Option<tokio::sync::oneshot::Receiver<Option<Thumbnailer>>>,
    busy: bool,
}

impl OnDemand {
    fn start(&mut self, storyboard: &Arc<Storyboard>) {
        storyboard.set_held(self.busy);

        let Some((runtime, media)) = self.pending.take() else {
            return;
        };
        let (send, receive) = tokio::sync::oneshot::channel();

        self.starting = Some(receive);

        let storyboard = storyboard.clone();
        let _worker = runtime.spawn_blocking(move || {
            if !send.is_closed() {
                let _ = send.send(generator(media, &storyboard, Vec::new()));
            }
        });
    }

    fn take_ready(&mut self) -> Option<Thumbnailer> {
        use tokio::sync::oneshot::error::TryRecvError;

        let result = self.starting.as_mut()?.try_recv();

        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.starting.take();
        result.ok().flatten()
    }
}

pub(super) struct Previews {
    on_demand: Option<OnDemand>,
    storyboard: Arc<Storyboard>,
    thumbnailer: Option<Thumbnailer>,
    fetch: Option<IndexFetch>,
    network: bool,
    hover: Option<Duration>,
    shown: Option<Duration>,
    seen_version: Option<u64>,
}

impl Previews {
    pub(super) fn open(
        store: &Arc<StoryboardStore>,
        runtime: &Handle,
        playback: &Prepared,
        part: usize,
        media: &MediaSource,
        needs_still: bool,
    ) -> Option<Self> {
        if playback.trailer.is_some() {
            return Some(Self::trailer(runtime, media, needs_still));
        }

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
            on_demand: None,
            storyboard,
            thumbnailer,
            fetch,
            network: origin.network,
            hover: None,
            shown: None,
            seen_version: None,
        })
    }

    fn trailer(runtime: &Handle, media: &MediaSource, needs_still: bool) -> Self {
        let storyboard = Storyboard::in_memory(ContentKey::from_identity(&media.uri));

        storyboard.set_held(!needs_still);

        let on_demand = (!needs_still).then(|| OnDemand {
            pending: Some((runtime.clone(), media.clone())),
            starting: None,
            busy: false,
        });
        Self {
            on_demand,
            thumbnailer: if needs_still {
                generator(media.clone(), &storyboard, Vec::new())
            } else {
                None
            },
            storyboard,
            fetch: None,
            network: true,
            hover: None,
            shown: None,
            seen_version: None,
        }
    }

    pub(super) fn thumbnailer(&self) -> Option<&Thumbnailer> {
        self.thumbnailer.as_ref()
    }

    pub(super) fn observe(&mut self, snapshot: &PlayerSnapshot) {
        if let Some(media) = self.fetch.as_mut().and_then(IndexFetch::take_fallback) {
            self.thumbnailer = generator(media, &self.storyboard, Vec::new());
        }
        if let Some(duration) = snapshot.duration {
            self.storyboard.set_duration(duration);
        }
        if self.network {
            let busy = snapshot.buffering || snapshot.seeking;

            if let Some(on_demand) = &mut self.on_demand {
                on_demand.busy = busy;
                if let Some(worker) = on_demand.take_ready() {
                    self.thumbnailer = Some(worker);
                }
            }
            self.storyboard
                .set_held(busy || (self.on_demand.is_some() && self.hover.is_none()));
        }
    }

    pub(super) fn hover(&mut self, at: Duration) -> PreviewUpdate {
        self.hover = Some(at);
        if let Some(on_demand) = &mut self.on_demand {
            on_demand.start(&self.storyboard);
        }

        match &self.thumbnailer {
            Some(thumbnailer) => thumbnailer.focus(at),
            None => self.storyboard.focus(at),
        }

        self.next_frame()
    }

    pub(super) fn leave(&mut self) {
        self.hover = None;
        if self.on_demand.is_some() {
            self.storyboard.set_held(true);
        }
        self.shown = None;
        self.seen_version = None;
    }

    pub(super) fn refresh(&mut self) -> PreviewUpdate {
        if self.hover.is_none() || self.seen_version == Some(self.storyboard.version()) {
            return PreviewUpdate::Unchanged;
        }
        self.next_frame()
    }

    fn next_frame(&mut self) -> PreviewUpdate {
        self.seen_version = Some(self.storyboard.version());
        match self.hover.and_then(|at| self.storyboard.hover_frame(at)) {
            Some(frame) if self.shown != Some(frame.at) => {
                self.shown = Some(frame.at);
                PreviewUpdate::Frame(frame)
            }
            None if self.shown.take().is_some() => PreviewUpdate::Clear,
            _ => PreviewUpdate::Unchanged,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unopened_trailer_seek_bar_never_creates_a_decoder_or_disk_storyboard() {
        let media = MediaSource::new("http://127.0.0.1:1/trailer".to_owned());
        let mut previews = Previews::trailer(&Handle::current(), &media, false);

        assert!(previews.storyboard.is_restored());
        assert!(previews.storyboard.is_held());
        assert!(previews.thumbnailer.is_none());

        let worker = previews.on_demand.as_ref().unwrap();

        assert!(worker.pending.is_some());
        assert!(worker.starting.is_none());

        previews.leave();

        assert!(previews.storyboard.is_held());
    }
}
