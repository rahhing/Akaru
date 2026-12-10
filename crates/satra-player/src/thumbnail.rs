use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

use parking_lot::{Condvar, Mutex};

use crate::{
    completion::{Completer, Completion, completion_pair},
    error::PlayerError,
    media::{LoadMode, MediaSource},
    mpv::{MpvEvent, MpvHandle},
    profile::{HardwareDecoding, StartupProfile},
    render::{RgbaFrame, SwRenderContext},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct ContentKey(pub u64);

impl ContentKey {
    pub fn from_identity(identity: &str) -> Self {
        let mut hasher = DefaultHasher::new();

        identity.hash(&mut hasher);
        Self(hasher.finish())
    }

    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let mut hasher = DefaultHasher::new();

        path.hash(&mut hasher);
        metadata.len().hash(&mut hasher);
        modified.hash(&mut hasher);
        Ok(Self(hasher.finish()))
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

pub trait ThumbnailSource: Send + Sync {
    fn thumbnail(&self, request: ThumbnailRequest) -> Option<Arc<RgbaFrame>>;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbnailerOptions {
    pub hardware_decoding: bool,
    pub frame_timeout: Duration,
    pub cache_capacity: usize,
}

impl Default for ThumbnailerOptions {
    fn default() -> Self {
        Self {
            hardware_decoding: false,
            frame_timeout: Duration::from_secs(5),
            cache_capacity: 256,
        }
    }
}

pub struct Thumbnailer {
    content: ContentKey,
    server: Option<Arc<dyn ThumbnailSource>>,
    cache: Arc<Mutex<ThumbnailCache>>,
    queue: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
    inbox: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
}

impl Thumbnailer {
    pub fn open(
        media: MediaSource,
        content: ContentKey,
        server: Option<Arc<dyn ThumbnailSource>>,
        options: ThumbnailerOptions,
    ) -> Result<Self, PlayerError> {
        let cache = Arc::new(Mutex::new(ThumbnailCache::new(options.cache_capacity)));
        let worker = ThumbnailWorker::create(media, options)?;
        let (inbox, jobs) = mpsc::channel();
        let shared_cache = Arc::clone(&cache);

        let worker = thread::Builder::new()
            .name("satra-thumbnailer".into())
            .spawn(move || worker.run(jobs, content, shared_cache))
            .map_err(PlayerError::ThreadSpawn)?;

        Ok(Self {
            content,
            server,
            cache,
            queue: Arc::new(Mutex::new(Vec::new())),
            inbox: Some(inbox),
            worker: Some(worker),
        })
    }

    pub fn request(&self, request: ThumbnailRequest) -> ThumbnailTicket {
        self.enqueue(request, false)
    }

    pub fn scrub(&self, request: ThumbnailRequest) -> ThumbnailTicket {
        self.enqueue(request, true)
    }

    pub fn cached_count(&self) -> usize {
        self.cache.lock().len()
    }

    fn enqueue(&self, request: ThumbnailRequest, supersede: bool) -> ThumbnailTicket {
        let cancelled = Arc::new(AtomicBool::new(false));
        let key = CacheKey::new(self.content, &request);

        if let Some(frame) = self.cache.lock().get(&key) {
            return ThumbnailTicket {
                completion: Completion::ready(Ok(frame)),
                cancelled,
            };
        }
        if let Some(frame) = self
            .server
            .as_ref()
            .and_then(|server| server.thumbnail(request))
        {
            self.cache.lock().insert(key, Arc::clone(&frame));
            return ThumbnailTicket {
                completion: Completion::ready(Ok(frame)),
                cancelled,
            };
        }

        if supersede {
            let mut queue = self.queue.lock();

            for earlier in queue.drain(..) {
                earlier.store(true, Ordering::Release);
            }
            queue.push(Arc::clone(&cancelled));
        }

        let (completer, completion) = completion_pair();

        if let Some(inbox) = &self.inbox {
            let _ = inbox.send(Job {
                request,
                cancelled: Arc::clone(&cancelled),
                completer,
            });
        }
        ThumbnailTicket {
            completion,
            cancelled,
        }
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        for pending in self.queue.lock().drain(..) {
            pending.store(true, Ordering::Release);
        }
        self.inbox.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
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
    options: ThumbnailerOptions,
}

impl ThumbnailWorker {
    fn create(media: MediaSource, options: ThumbnailerOptions) -> Result<Self, PlayerError> {
        let mut profile = StartupProfile::thumbnail();

        if options.hardware_decoding {
            profile.hardware_decoding = HardwareDecoding::AutoCopy;
        }

        let core = Arc::new(MpvHandle::create()?);

        for (name, value) in profile.options() {
            core.set_option(&name, &value)?;
        }
        core.initialize()?;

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
            options,
        })
    }

    fn run(mut self, jobs: Receiver<Job>, content: ContentKey, cache: Arc<Mutex<ThumbnailCache>>) {
        while let Ok(job) = jobs.recv() {
            if job.cancelled.load(Ordering::Acquire) {
                job.completer.complete(Err(PlayerError::ThumbnailCancelled));
                continue;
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
            let remaining = deadline.saturating_duration_since(Instant::now());

            if remaining.is_zero() {
                return Err(PlayerError::Timeout);
            }

            let event = self.core.wait_event(Some(remaining));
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

    fn ensure_loaded(&mut self, deadline: Instant) -> Result<(), PlayerError> {
        if self.loaded {
            return Ok(());
        }
        self.drain_events();
        self.core
            .command_async(0, &self.media.loadfile_args(LoadMode::Replace))
            .map_err(|_| PlayerError::ThumbnailSourceFailed {
                path: self.media.uri.clone(),
            })?;
        self.wait_for(deadline, |event| match event {
            MpvEvent::FileLoaded => Some(true),
            MpvEvent::EndFile { .. } => Some(false),
            _ => None,
        })?;
        self.loaded = true;
        Ok(())
    }

    fn capture(&mut self, request: ThumbnailRequest) -> Result<RgbaFrame, PlayerError> {
        let deadline = Instant::now() + self.options.frame_timeout;

        self.ensure_loaded(deadline)?;
        self.drain_events();

        *self.signal.ready.lock() = false;

        let target = format!("{:.3}", request.at.as_secs_f64());

        self.core
            .command_async(0, &["seek".into(), target, "absolute+keyframes".into()])
            .map_err(|_| PlayerError::ThumbnailNoFrame {
                seconds: request.at.as_secs_f64(),
            })?;
        self.wait_for(deadline, |event| match event {
            MpvEvent::PlaybackRestart => Some(true),
            MpvEvent::EndFile { .. } => Some(false),
            _ => None,
        })?;

        loop {
            self.wait_for_update(deadline, request.at)?;
            if self.render.update().new_frame {
                return self.render.render_rgba(request.width, request.height);
            }
        }
    }

    fn wait_for_update(&self, deadline: Instant, at: Duration) -> Result<(), PlayerError> {
        let mut ready = self.signal.ready.lock();

        while !*ready {
            if self
                .signal
                .changed
                .wait_until(&mut ready, deadline)
                .timed_out()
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
    fn content_keys_depend_on_identity() {
        assert_eq!(
            ContentKey::from_identity("plex:1"),
            ContentKey::from_identity("plex:1")
        );
        assert_ne!(
            ContentKey::from_identity("plex:1"),
            ContentKey::from_identity("plex:2")
        );
    }
}
