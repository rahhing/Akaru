use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use parking_lot::{Condvar, Mutex};
use sha2::{Digest, Sha256};

use crate::{
    completion::{Completer, Completion, completion_pair},
    error::{MpvErrorCode, PlayerError},
    media::{LoadMode, MediaSource},
    mpv::{MpvEvent, MpvHandle, ProtocolStream},
    profile::{HardwareDecoding, StartupProfile},
    render::{RgbaFrame, SwRenderContext},
    storyboard::{Storyboard, StoryboardStatus, encode_jpeg, preview_size},
    tracks::{TrackKind, parse_track_list},
};

const IDLE_POLL: Duration = Duration::from_millis(200);
const EVENT_SLICE: Duration = Duration::from_millis(100);
const FIRST_BACK_OFF: Duration = Duration::from_secs(15);
const LONGEST_BACK_OFF: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct ContentKey(pub u64);

impl ContentKey {
    fn digest(parts: &[&[u8]]) -> Self {
        let mut hasher = Sha256::new();

        for part in parts {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        }

        let digest = hasher.finalize();
        let mut word = [0; 8];

        word.copy_from_slice(&digest[..8]);
        Self(u64::from_le_bytes(word))
    }

    pub fn from_identity(identity: &str) -> Self {
        Self::digest(&[identity.as_bytes()])
    }

    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        let modified = metadata
            .modified()
            .unwrap_or(SystemTime::UNIX_EPOCH)
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        Ok(Self::digest(&[
            path.as_os_str().as_encoded_bytes(),
            &metadata.len().to_le_bytes(),
            &modified.to_le_bytes(),
        ]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbnailRequest {
    pub at: Duration,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct CacheKey {
    content: ContentKey,
    bucket_ms: u64,
    width: u32,
    height: u32,
}

pub const CACHE_BUCKET: Duration = Duration::from_secs(1);

impl CacheKey {
    fn new(content: ContentKey, request: &ThumbnailRequest) -> Self {
        let bucket = CACHE_BUCKET.as_millis() as u64;
        let at = u64::try_from(request.at.as_millis()).unwrap_or(u64::MAX);
        Self {
            content,
            bucket_ms: at / bucket * bucket,
            width: request.width,
            height: request.height,
        }
    }
}

pub struct ThumbnailCache {
    capacity: usize,
    entries: HashMap<CacheKey, Arc<RgbaFrame>>,
    order: VecDeque<CacheKey>,
}

impl ThumbnailCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &CacheKey) -> Option<Arc<RgbaFrame>> {
        let frame = self.entries.get(key).cloned()?;

        self.order.retain(|candidate| candidate != key);
        self.order.push_back(*key);
        Some(frame)
    }

    fn insert(&mut self, key: CacheKey, frame: Arc<RgbaFrame>) {
        if self.entries.insert(key, frame).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > self.capacity {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub struct ThumbnailTicket {
    pub completion: Completion<Arc<RgbaFrame>>,
    cancelled: Arc<AtomicBool>,
}

impl ThumbnailTicket {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

struct Job {
    request: ThumbnailRequest,
    cancelled: Arc<AtomicBool>,
    completer: Completer<Arc<RgbaFrame>>,
}

enum Message {
    Capture(Job),
    Wake,
}

pub type OpenStream = dyn Fn(&str) -> io::Result<ProtocolStream> + Send + Sync;

#[derive(Clone)]
pub struct StreamProtocol {
    pub scheme: String,
    pub open: Arc<OpenStream>,
}

#[derive(Clone)]
pub struct ThumbnailerOptions {
    pub hardware_decoding: bool,
    pub frame_timeout: Duration,
    pub cache_capacity: usize,
    pub protocols: Vec<StreamProtocol>,
}

impl Default for ThumbnailerOptions {
    fn default() -> Self {
        Self {
            hardware_decoding: false,
            frame_timeout: Duration::from_secs(5),
            cache_capacity: 16,
            protocols: Vec::new(),
        }
    }
}

pub struct Thumbnailer {
    storyboard: Arc<Storyboard>,
    cache: Arc<Mutex<ThumbnailCache>>,
    stop: Arc<AtomicBool>,
    inbox: Sender<Message>,
}

impl Thumbnailer {
    pub fn open(
        mut media: MediaSource,
        storyboard: Arc<Storyboard>,
        options: ThumbnailerOptions,
    ) -> Result<Self, PlayerError> {
        media.start = None;
        media.file_options.retain(|(name, _)| name != "pause");

        let cache = Arc::new(Mutex::new(ThumbnailCache::new(options.cache_capacity)));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = ThumbnailWorker::create(media, options, Arc::clone(&stop))?;
        let (inbox, messages) = mpsc::channel();
        let shared_cache = Arc::clone(&cache);
        let shared_storyboard = Arc::clone(&storyboard);

        thread::Builder::new()
            .name("satra-thumbnailer".into())
            .spawn(move || worker.run(messages, shared_storyboard, shared_cache))
            .map_err(PlayerError::ThreadSpawn)?;

        Ok(Self {
            storyboard,
            cache,
            stop,
            inbox,
        })
    }

    pub fn storyboard(&self) -> &Arc<Storyboard> {
        &self.storyboard
    }

    pub fn request(&self, request: ThumbnailRequest) -> ThumbnailTicket {
        let cancelled = Arc::new(AtomicBool::new(false));
        let key = CacheKey::new(self.storyboard.content(), &request);

        if let Some(frame) = self.cache.lock().get(&key) {
            return ThumbnailTicket {
                completion: Completion::ready(Ok(frame)),
                cancelled,
            };
        }

        let (completer, completion) = completion_pair();

        let _ = self.inbox.send(Message::Capture(Job {
            request,
            cancelled: Arc::clone(&cancelled),
            completer,
        }));
        ThumbnailTicket {
            completion,
            cancelled,
        }
    }

    pub fn focus(&self, at: Duration) {
        self.storyboard.focus(at);

        let _ = self.inbox.send(Message::Wake);
    }

    pub fn cached_count(&self) -> usize {
        self.cache.lock().len()
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

struct FrameSignal {
    ready: Mutex<bool>,
    changed: Condvar,
}

struct ThumbnailWorker {
    render: SwRenderContext,
    core: Arc<MpvHandle>,
    media: MediaSource,
    signal: Arc<FrameSignal>,
    loaded: bool,
    preview: Option<(u32, u32)>,
    back_off: Duration,
    stop: Arc<AtomicBool>,
    read_failures: Arc<AtomicU64>,
    options: ThumbnailerOptions,
}

enum Probe {
    Video(Option<Duration>),
    NoVideo,
}

impl ThumbnailWorker {
    fn create(
        media: MediaSource,
        options: ThumbnailerOptions,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, PlayerError> {
        let mut profile = StartupProfile::thumbnail();

        if options.hardware_decoding {
            profile.hardware_decoding = HardwareDecoding::AutoCopy;
        }

        let core = Arc::new(MpvHandle::create()?);

        for (name, value) in profile.options() {
            core.set_option(&name, &value)?;
        }
        core.initialize()?;

        let read_failures = Arc::new(AtomicU64::new(0));

        for protocol in &options.protocols {
            let open = Arc::clone(&protocol.open);
            let failures = Arc::clone(&read_failures);

            core.register_stream_protocol(&protocol.scheme, move |uri| {
                open(uri).map(|stream| stream.counting_failures(Arc::clone(&failures)))
            })?;
        }

        let signal = Arc::new(FrameSignal {
            ready: Mutex::new(false),
            changed: Condvar::new(),
        });
        let mut render = SwRenderContext::create(Arc::clone(&core))?;
        let callback_signal = Arc::clone(&signal);

        render.set_update_callback(move || {
            *callback_signal.ready.lock() = true;
            callback_signal.changed.notify_all();
        });

        Ok(Self {
            render,
            core,
            media,
            signal,
            loaded: false,
            preview: None,
            back_off: FIRST_BACK_OFF,
            stop,
            read_failures,
            options,
        })
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn run(
        mut self,
        messages: Receiver<Message>,
        storyboard: Arc<Storyboard>,
        cache: Arc<Mutex<ThumbnailCache>>,
    ) {
        while !self.stopped() {
            if storyboard.needs_probe() {
                self.probe(&storyboard);
                continue;
            }

            let message = match storyboard.next_slot() {
                Some(slot) => match messages.try_recv() {
                    Ok(message) => message,
                    Err(TryRecvError::Empty) => {
                        self.fill(&storyboard, slot);
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => return,
                },
                None => match messages.recv_timeout(IDLE_POLL) {
                    Ok(message) => message,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };

            if let Message::Capture(job) = message {
                self.serve(job, storyboard.content(), &cache);
            }
        }
    }

    fn serve(&mut self, job: Job, content: ContentKey, cache: &Mutex<ThumbnailCache>) {
        if job.cancelled.load(Ordering::Acquire) {
            job.completer.complete(Err(PlayerError::ThumbnailCancelled));
            return;
        }

        let key = CacheKey::new(content, &job.request);
        let cached = cache.lock().get(&key);

        let result = match cached {
            Some(frame) => Ok(frame),
            None => self
                .capture(job.request)
                .map(Arc::new)
                .inspect(|frame| cache.lock().insert(key, Arc::clone(frame))),
        };

        job.completer.complete(result);
    }

    fn probe(&mut self, storyboard: &Storyboard) {
        let deadline = Instant::now() + self.options.frame_timeout;

        match self.ensure_loaded(deadline) {
            Ok(Probe::Video(Some(duration))) => {
                self.back_off = FIRST_BACK_OFF;
                storyboard.set_duration(duration);
            }
            Ok(Probe::Video(None)) => storyboard.finish(StoryboardStatus::Unavailable),
            Ok(Probe::NoVideo) => storyboard.finish(StoryboardStatus::NoVideo),
            Err(PlayerError::ThumbnailCancelled) => {}
            Err(_) => self.retreat(storyboard),
        }
    }

    fn retreat(&mut self, storyboard: &Storyboard) {
        self.loaded = false;
        storyboard.back_off(self.back_off);
        self.back_off = (self.back_off * 2).min(LONGEST_BACK_OFF);
    }

    fn fill(&mut self, storyboard: &Storyboard, (slot, target): (u32, Duration)) {
        let deadline = Instant::now() + self.options.frame_timeout;

        match self.ensure_loaded(deadline) {
            Ok(Probe::Video(_)) => {}
            Ok(Probe::NoVideo) => return storyboard.finish(StoryboardStatus::NoVideo),
            Err(PlayerError::ThumbnailCancelled) => return,
            Err(_) => return self.retreat(storyboard),
        }

        let failures = self.read_failures.load(Ordering::Acquire);

        match self.present(target, deadline) {
            Ok(_) if self.read_failures.load(Ordering::Acquire) != failures => {
                self.loaded = false;
                storyboard.defer(slot);
            }
            Ok(at) => {
                let jpeg = if storyboard.has_frame_at(at) {
                    None
                } else {
                    let (width, height) = self.preview_size();

                    match self.render.render_rgba(width, height) {
                        Ok(frame) => encode_jpeg(&frame),
                        Err(_) => return storyboard.defer(slot),
                    }
                };

                self.back_off = FIRST_BACK_OFF;
                storyboard.record(target, at, jpeg);
            }
            Err(PlayerError::ThumbnailCancelled) => {}
            Err(_) => {
                self.loaded = false;
                storyboard.defer(slot);
            }
        }
    }

    fn preview_size(&mut self) -> (u32, u32) {
        *self.preview.get_or_insert_with(|| {
            let dimension = |name: &str| {
                self.core
                    .get_property_node(name)
                    .ok()
                    .and_then(|value| value.as_i64())
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(0)
            };

            preview_size(dimension("dwidth"), dimension("dheight"))
        })
    }

    fn drain_events(&self) {
        while self.core.wait_event(Some(Duration::ZERO)) != MpvEvent::None {}
    }

    fn wait_for(
        &self,
        deadline: Instant,
        mut accept: impl FnMut(&MpvEvent) -> Option<bool>,
    ) -> Result<(), PlayerError> {
        loop {
            if self.stopped() {
                return Err(PlayerError::ThumbnailCancelled);
            }

            let remaining = deadline.saturating_duration_since(Instant::now());

            if remaining.is_zero() {
                return Err(PlayerError::Timeout);
            }

            let event = self.core.wait_event(Some(remaining.min(EVENT_SLICE)));

            match accept(&event) {
                Some(true) => return Ok(()),
                Some(false) => {
                    return Err(PlayerError::ThumbnailSourceFailed {
                        path: self.media.uri.clone(),
                    });
                }
                None => {}
            }
        }
    }

    fn ensure_loaded(&mut self, deadline: Instant) -> Result<Probe, PlayerError> {
        if !self.loaded {
            self.drain_events();
            self.core
                .command_async(0, &self.media.loadfile_args(LoadMode::Replace))
                .map_err(|_| PlayerError::ThumbnailSourceFailed {
                    path: self.media.uri.clone(),
                })?;

            let mut nothing_to_play = false;

            let loaded = self.wait_for(deadline, |event| match event {
                MpvEvent::FileLoaded => Some(true),
                MpvEvent::EndFile { error, .. } => {
                    nothing_to_play = *error == MpvErrorCode::NOTHING_TO_PLAY.0;
                    Some(false)
                }
                _ => None,
            });

            if nothing_to_play {
                return Ok(Probe::NoVideo);
            }
            loaded?;
            self.loaded = true;
        }

        let tracks = self
            .core
            .get_property_node("track-list")
            .map(|value| parse_track_list(&value))
            .unwrap_or_default();

        if !tracks
            .iter()
            .any(|track| track.kind == TrackKind::Video && !track.is_album_art)
        {
            return Ok(Probe::NoVideo);
        }

        let duration = self
            .core
            .get_property_node("duration")
            .ok()
            .and_then(|value| value.as_f64())
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map(Duration::from_secs_f64);

        Ok(Probe::Video(duration))
    }

    fn present(&mut self, at: Duration, deadline: Instant) -> Result<Duration, PlayerError> {
        self.drain_events();

        *self.signal.ready.lock() = false;

        let target = format!("{:.3}", at.as_secs_f64());

        self.core
            .command_async(0, &["seek".into(), target, "absolute+keyframes".into()])
            .map_err(|_| PlayerError::ThumbnailNoFrame {
                seconds: at.as_secs_f64(),
            })?;
        self.wait_for(deadline, |event| match event {
            MpvEvent::PlaybackRestart => Some(true),
            MpvEvent::EndFile { .. } => Some(false),
            _ => None,
        })?;

        loop {
            self.wait_for_update(deadline, at)?;
            if self.render.update().new_frame {
                break;
            }
        }

        Ok(self
            .core
            .get_property_node("time-pos")
            .ok()
            .and_then(|value| value.as_f64())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map_or(at, Duration::from_secs_f64))
    }

    fn capture(&mut self, request: ThumbnailRequest) -> Result<RgbaFrame, PlayerError> {
        let deadline = Instant::now() + self.options.frame_timeout;

        if let Probe::NoVideo = self.ensure_loaded(deadline)? {
            return Err(PlayerError::ThumbnailNoVideo);
        }
        self.present(request.at, deadline)?;
        self.render.render_rgba(request.width, request.height)
    }

    fn wait_for_update(&self, deadline: Instant, at: Duration) -> Result<(), PlayerError> {
        let mut ready = self.signal.ready.lock();

        while !*ready {
            if self.stopped() {
                return Err(PlayerError::ThumbnailCancelled);
            }

            let slice = (Instant::now() + EVENT_SLICE).min(deadline);

            if self
                .signal
                .changed
                .wait_until(&mut ready, slice)
                .timed_out()
                && Instant::now() >= deadline
            {
                return Err(PlayerError::ThumbnailNoFrame {
                    seconds: at.as_secs_f64(),
                });
            }
        }
        *ready = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(value: u8) -> Arc<RgbaFrame> {
        Arc::new(RgbaFrame {
            width: 1,
            height: 1,
            pixels: vec![value, value, value, 255],
        })
    }

    fn key(content: u64, seconds: u64) -> CacheKey {
        CacheKey::new(
            ContentKey(content),
            &ThumbnailRequest {
                at: Duration::from_secs(seconds),
                width: 200,
                height: 112,
            },
        )
    }

    #[test]
    fn requests_inside_one_bucket_share_a_cache_entry() {
        let early = CacheKey::new(
            ContentKey(1),
            &ThumbnailRequest {
                at: Duration::from_millis(12_100),
                width: 200,
                height: 112,
            },
        );
        let late = CacheKey::new(
            ContentKey(1),
            &ThumbnailRequest {
                at: Duration::from_millis(12_900),
                width: 200,
                height: 112,
            },
        );

        assert_eq!(early, late);
        assert_ne!(early, key(2, 12));
    }

    #[test]
    fn cache_evicts_the_least_recently_used_entry() {
        let mut cache = ThumbnailCache::new(2);

        cache.insert(key(1, 1), frame(1));
        cache.insert(key(1, 2), frame(2));
        cache.get(&key(1, 1));
        cache.insert(key(1, 3), frame(3));

        assert!(cache.get(&key(1, 1)).is_some());
        assert!(cache.get(&key(1, 2)).is_none());
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn content_keys_depend_on_identity_and_are_stable() {
        assert_eq!(
            ContentKey::from_identity("plex:1"),
            ContentKey::from_identity("plex:1")
        );
        assert_ne!(
            ContentKey::from_identity("plex:1"),
            ContentKey::from_identity("plex:2")
        );
        assert_eq!(
            ContentKey::from_identity("plex:1"),
            ContentKey(0xca53_d3bc_0f7b_b857)
        );
    }
}
