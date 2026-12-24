use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{App, ImageFit, ImageSize, ServerId, TitleKey};
use akaru_net::{ClientProfile, FetchError, ScopedClient};
use parking_lot::Mutex;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tokio::{runtime::Handle, sync::Semaphore};
use url::Url;

use crate::{
    artwork::{ArtworkCache, CardWidth, Job, Kind},
    picture_queue::PictureQueue,
};

const PARALLEL_LOADS: usize = 8;
const MEBIBYTE: usize = 1024 * 1024;
const RESERVE: usize = 24 * MEBIBYTE;
const BYTE_BUDGET: usize = if cfg!(mobile) { 192 } else { 384 } * MEBIBYTE;

thread_local! {
    static STORE: RefCell<Weak<ArtworkStore>> = const { RefCell::new(Weak::new()) };
}

type Sink = Rc<dyn Fn(&str, &Image)>;
type AbsentSink = Rc<dyn Fn(&str)>;

struct Entry {
    image: Image,
    bytes: usize,
    used: u64,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct ServerArtwork {
    server: ServerId,
    path: String,
    kind: Kind,
}

fn server_image_size(kind: Kind) -> ImageSize {
    let (width, height) = match kind {
        Kind::Cover | Kind::Card(_) => (480, 720),
        Kind::Square => (480, 480),
        Kind::Banner => (1920, 1080),
        Kind::Still => (960, 540),
    };
    ImageSize {
        width,
        height,
        fit: match kind {
            Kind::Banner | Kind::Still => ImageFit::Contain,
            Kind::Cover | Kind::Square | Kind::Card(_) => ImageFit::Cover,
        },
        blurred: false,
    }
}

const RETRY_AFTER: Duration = Duration::from_secs(30);
const MAX_FAILURES: usize = 1024;

#[derive(Default)]
struct FailedArtwork {
    urls: HashSet<Rc<str>>,
    order: VecDeque<(Instant, Rc<str>)>,
}

impl FailedArtwork {
    fn blocked(&mut self, url: &str, now: Instant) -> bool {
        while self
            .order
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= RETRY_AFTER)
        {
            self.pop();
        }
        self.urls.contains(url)
    }

    fn record(&mut self, url: String, now: Instant) {
        let key: Rc<str> = url.into();
        if self.urls.insert(key.clone()) {
            self.order.push_back((now, key));
            if self.order.len() > MAX_FAILURES {
                self.pop();
            }
        }
    }

    fn pop(&mut self) {
        if let Some((_, key)) = self.order.pop_front() {
            self.urls.remove(&key);
        }
    }
}

pub struct ArtworkStore {
    app: Arc<App>,
    server_keys: RefCell<HashMap<ServerArtwork, String>>,
    server_artwork: Arc<Mutex<HashMap<String, ServerArtwork>>>,
    cache: Arc<ArtworkCache>,
    runtime: Handle,
    permits: Arc<Semaphore>,
    queue: PictureQueue,
    images: RefCell<HashMap<String, Entry>>,
    pending: RefCell<HashSet<String>>,
    failed: RefCell<FailedArtwork>,
    clock: Cell<u64>,
    bytes: Cell<usize>,
    sink: RefCell<Option<Sink>>,
    absent_sink: RefCell<Option<AbsentSink>>,
}

impl ArtworkStore {
    pub fn cache(&self) -> Arc<ArtworkCache> {
        self.cache.clone()
    }

    pub fn install(runtime: Handle, app: Arc<App>) -> Result<Rc<Self>, FetchError> {
        let client = ScopedClient::new(ClientProfile::default())?;
        let directory = crate::loader::cache_directory().join("artwork");
        let owner = Arc::downgrade(&app);

        let cache = ArtworkCache::new(client, directory)
            .while_allowed(move || owner.upgrade().is_some_and(|app| !app.is_offline_mode()));

        let store = Rc::new(Self {
            app,
            server_keys: RefCell::new(HashMap::new()),
            server_artwork: Arc::default(),
            cache: Arc::new(cache),
            runtime,
            permits: Arc::new(Semaphore::new(PARALLEL_LOADS)),
            queue: PictureQueue::new(PARALLEL_LOADS),
            images: RefCell::new(HashMap::new()),
            pending: RefCell::new(HashSet::new()),
            failed: RefCell::default(),
            clock: Cell::new(0),
            bytes: Cell::new(0),
            sink: RefCell::new(None),
            absent_sink: RefCell::new(None),
        });

        STORE.with(|slot| *slot.borrow_mut() = Rc::downgrade(&store));

        Ok(store)
    }

    pub fn key(&self, title: &TitleKey, path: Option<&str>, kind: Kind) -> String {
        let Some(path) = path.filter(|path| !path.is_empty()) else {
            return String::new();
        };
        let server = match title {
            TitleKey::Server { server, .. } => Some(server),
            _ => None,
        };
        self.server_key(path, kind, server)
    }

    pub fn server_key(&self, path: &str, kind: Kind, server: Option<&ServerId>) -> String {
        if path.is_empty() {
            return String::new();
        }
        if is_public_picture(path) || self.is_saved_picture(path) {
            return path.to_owned();
        }

        let Some(server) = server else {
            return path.to_owned();
        };

        let artwork = ServerArtwork {
            server: server.clone(),
            path: path.to_owned(),
            kind,
        };
        let mut keys = self.server_keys.borrow_mut();

        if let Some(key) = keys.get(&artwork) {
            return key.clone();
        }

        let key = format!("server-artwork:{}", keys.len());

        keys.insert(artwork.clone(), key.clone());
        self.server_artwork.lock().insert(key.clone(), artwork);

        key
    }

    fn is_saved_picture(&self, address: &str) -> bool {
        address.starts_with("file:")
            && Url::parse(address)
                .ok()
                .and_then(|url| url.to_file_path().ok())
                .is_some_and(|file| file.starts_with(self.app.downloads_engine().root()))
    }

    pub fn set_sink(&self, sink: impl Fn(&str, &Image) + 'static) {
        *self.sink.borrow_mut() = Some(Rc::new(sink));
    }

    pub fn set_absent_sink(&self, sink: impl Fn(&str) + 'static) {
        *self.absent_sink.borrow_mut() = Some(Rc::new(sink));
    }

    pub fn is_absent(&self, key: &str) -> bool {
        self.failed.borrow_mut().blocked(key, Instant::now())
    }

    pub fn pending(&self) -> usize {
        self.pending.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn seed(&self, url: &str, image: &Image) {
        self.arrived(url.to_owned(), image.to_rgba8());
    }

    pub fn get(&self, url: &str) -> Option<Image> {
        let mut images = self.images.borrow_mut();

        let entry = images.get_mut(url)?;

        entry.used = self.tick();

        Some(entry.image.clone())
    }

    pub fn image(&self, url: &str, kind: Kind) -> Image {
        if url.is_empty() {
            return Image::default();
        }

        match self.get(url) {
            Some(image) => image,
            None => {
                self.request(url, kind);
                Image::default()
            }
        }
    }

    pub fn recall(&self, url: &str, kind: Kind) -> bool {
        let shown = self.get(url).is_some();

        if !shown && !self.cache.holds(url) {
            return false;
        }
        if !shown {
            self.request(url, kind);
        }
        true
    }

    pub fn cached(&self, url: &str) -> Image {
        self.get(url).unwrap_or_default()
    }

    pub fn preview_pixels(
        &self,
        key: &str,
    ) -> impl Future<Output = Option<SharedPixelBuffer<Rgba8Pixel>>> + Send + 'static + use<> {
        let server = self.server_artwork.lock().get(key).cloned();
        let app = self.app.clone();
        let cache = self.cache.clone();
        let permits = self.permits.clone();
        let url = key.to_owned();
        async move {
            let _permit = permits.acquire_owned().await.ok()?;

            if let Some(server) = server {
                let size = ImageSize {
                    width: 480,
                    height: 270,
                    fit: ImageFit::Contain,
                    blurred: false,
                };
                let image = app.artwork(server.server, server.path, size).await.ok()?;

                return Some(SharedPixelBuffer::clone_from_slice(
                    image.rgba(),
                    image.width(),
                    image.height(),
                ));
            }
            if !url.starts_with("https://") {
                return None;
            }
            cache
                .load(Job {
                    id: 0,
                    kind: Kind::Cover,
                    url,
                })
                .await
                .ok()
                .map(|art| art.pixels)
        }
    }

    pub fn picture(&self, url: &str, kind: Kind) -> Option<Image> {
        self.get(&kind.key(url)).or_else(|| self.get(url))
    }

    pub fn large_cover(&self, url: &str) -> Image {
        let cover = self.image(url, Kind::Cover);

        if cover.size().width > 0 {
            cover
        } else {
            self.card_stand_in(url)
        }
    }

    pub fn card_stand_in(&self, url: &str) -> Image {
        CardWidth::ALL
            .into_iter()
            .find_map(|width| self.get(&Kind::Card(width).key(url)))
            .unwrap_or_default()
    }

    pub fn prefer_new_requests(&self) {
        self.queue.prefer_new();
    }

    pub fn request(&self, url: &str, kind: Kind) {
        let key = kind.key(url);

        if url.is_empty() || self.holds(&key, url) {
            return;
        }
        if self.failed.borrow_mut().blocked(&key, Instant::now()) {
            return;
        }
        if !self.pending.borrow_mut().insert(key.to_string()) {
            self.queue.raise(&key);
            return;
        }

        let start_worker = self.queue.push(Job {
            id: 0,
            kind,
            url: url.to_owned(),
        });

        if start_worker {
            self.start_worker();
        }
    }

    fn holds(&self, key: &str, url: &str) -> bool {
        let images = self.images.borrow();

        images.contains_key(key) || images.contains_key(url)
    }

    fn start_worker(&self) {
        let queue = self.queue.clone();
        let cache = Arc::clone(&self.cache);
        let app = self.app.clone();
        let servers = Arc::clone(&self.server_artwork);

        self.runtime.spawn(async move {
            while let Some(job) = queue.next() {
                let key = job.key().into_owned();
                let server = servers.lock().get(&job.url).cloned();
                let pixels = load_pixels(&app, &cache, job, server).await;
                let origin = Arc::clone(&cache);

                let _queued = slint::invoke_from_event_loop(move || {
                    if let Some(store) = Self::current_for(&origin) {
                        store.arrived(key, pixels);
                    }
                });
            }
        });
    }

    fn current_for(cache: &Arc<ArtworkCache>) -> Option<Rc<Self>> {
        STORE
            .with(|slot| slot.borrow().upgrade())
            .filter(|store| Arc::ptr_eq(&store.cache, cache))
    }

    fn arrived(&self, url: String, pixels: Option<SharedPixelBuffer<Rgba8Pixel>>) {
        self.pending.borrow_mut().remove(&url);

        let Some(pixels) = pixels else {
            let sink = self.absent_sink.borrow().clone();

            self.failed.borrow_mut().record(url.clone(), Instant::now());
            if let Some(sink) = sink {
                sink(&url);
            }
            return;
        };
        let bytes = pixels.as_bytes().len();
        let image = Image::from_rgba8(pixels);

        let previous = self.images.borrow_mut().insert(
            url.clone(),
            Entry {
                image: image.clone(),
                bytes,
                used: self.tick(),
            },
        );

        self.bytes
            .set(self.bytes.get() - previous.map_or(0, |entry| entry.bytes) + bytes);
        self.evict();

        let sink = self.sink.borrow().clone();

        if let Some(sink) = sink {
            sink(&url, &image);
        }
    }

    pub fn give_back(&self) {
        self.shrink_to(RESERVE);
    }

    fn evict(&self) {
        self.shrink_to(BYTE_BUDGET);
    }

    fn shrink_to(&self, budget: usize) {
        let mut images = self.images.borrow_mut();

        while self.bytes.get() > budget && images.len() > 1 {
            let Some(oldest) = images
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(url, _)| url.clone())
            else {
                break;
            };

            if let Some(entry) = images.remove(&oldest) {
                self.bytes.set(self.bytes.get().saturating_sub(entry.bytes));
            }
        }
    }

    fn tick(&self) -> u64 {
        let now = self.clock.get() + 1;

        self.clock.set(now);
        now
    }
}

fn is_public_picture(address: &str) -> bool {
    Url::parse(address).ok().is_some_and(|url| {
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some(
                    "metadata-static.plex.tv"
                        | "images.plex.tv"
                        | "image.tmdb.org"
                        | "artworks.thetvdb.com"
                        | "s4.anilist.co"
                )
            )
    })
}

async fn load_pixels(
    app: &App,
    cache: &ArtworkCache,
    job: Job,
    server: Option<ServerArtwork>,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let kind = job.kind;
    let pixels = load_whole(app, cache, job, server).await?;

    tokio::task::spawn_blocking(move || match kind {
        Kind::Card(width) => width.shrink(&pixels).unwrap_or(pixels),
        Kind::Banner | Kind::Still => {
            let pixels = crate::framing::without_bars(pixels);

            crate::framing::subject(&pixels);
            if kind == Kind::Banner {
                crate::smart_backdrop::prewarm(&pixels);
            }
            pixels
        }
        Kind::Cover | Kind::Square => pixels,
    })
    .await
    .ok()
}

async fn load_whole(
    app: &App,
    cache: &ArtworkCache,
    job: Job,
    server: Option<ServerArtwork>,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let Some(artwork) = server else {
        return cache.load(job).await.ok().map(|artwork| artwork.pixels);
    };
    let kind = artwork.kind;

    let image = app
        .artwork(artwork.server, artwork.path, server_image_size(kind))
        .await
        .ok()?;

    Some(SharedPixelBuffer::clone_from_slice(
        image.rgba(),
        image.width(),
        image.height(),
    ))
}

#[cfg(test)]
mod backdrop_size_tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn transient_artwork_failures_expire_and_use_bounded_space() {
        let mut failures = FailedArtwork::default();
        let now = Instant::now();

        for i in 0..=MAX_FAILURES {
            failures.record(i.to_string(), now);
        }

        assert_eq!(failures.urls.len(), MAX_FAILURES);
        assert!(!failures.blocked("0", now));
        assert!(failures.blocked("1", now));
        assert!(!failures.blocked("1", now + RETRY_AFTER));
        assert!(failures.urls.is_empty() && failures.order.is_empty());
    }

    #[test]
    fn public_season_art_does_not_use_server_credentials() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let app = Arc::new(App::synthetic().unwrap());

        let store = ArtworkStore::install(runtime.handle().clone(), app).unwrap();
        let server = ServerId::new("fixture");

        for host in [
            "metadata-static.plex.tv",
            "images.plex.tv",
            "image.tmdb.org",
            "artworks.thetvdb.com",
        ] {
            let path = format!("https://{host}/poster.jpg");

            assert_eq!(store.server_key(&path, Kind::Cover, Some(&server)), path);
        }

        let local = store.server_key("/library/metadata/1/thumb/2", Kind::Cover, Some(&server));

        assert!(local.starts_with("server-artwork:"));

        let downloads = store.app.downloads_engine().root();
        let address = |file: PathBuf| Url::from_file_path(file).unwrap().to_string();

        let saved = address(downloads.join("Shows/Lanterns/poster.jpg"));
        let elsewhere = address(PathBuf::from("/etc/hostname"));
        let climbing = format!("{}/../../hostname", address(downloads));

        assert_eq!(store.server_key(&saved, Kind::Cover, Some(&server)), saved);
        for path in [elsewhere, climbing] {
            assert!(
                store
                    .server_key(&path, Kind::Cover, Some(&server))
                    .starts_with("server-artwork:")
            );
        }
    }

    #[test]
    fn late_artwork_cannot_cross_store_installations() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let app = Arc::new(App::synthetic().unwrap());

        let first = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
        let old_cache = first.cache();
        let second = ArtworkStore::install(runtime.handle().clone(), app).unwrap();

        assert!(ArtworkStore::current_for(&old_cache).is_none());
        assert!(Rc::ptr_eq(
            &ArtworkStore::current_for(&second.cache()).unwrap(),
            &second
        ));

        let key = "server-artwork:0".to_owned();

        second.arrived(key.clone(), Some(SharedPixelBuffer::new(4, 4)));
        second.arrived(key, Some(SharedPixelBuffer::new(3, 5)));

        assert_eq!(second.bytes.get(), 3 * 5 * 4);
    }

    #[test]
    fn a_picture_that_does_not_exist_is_reported_once_it_failed() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let app = Arc::new(App::synthetic().unwrap());

        let store = ArtworkStore::install(runtime.handle().clone(), app).unwrap();
        let url = "https://example.test/episode.jpg";
        let reported = Rc::new(RefCell::new(Vec::new()));
        let seen = reported.clone();

        store.set_absent_sink(move |url| seen.borrow_mut().push(url.to_owned()));

        assert!(!store.is_absent(url));

        store.arrived(url.to_owned(), None);

        assert!(store.is_absent(url));
        assert_eq!(*reported.borrow(), [url]);
    }

    #[test]
    fn a_card_cover_never_replaces_the_large_one() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let app = Arc::new(App::synthetic().unwrap());

        let store = ArtworkStore::install(runtime.handle().clone(), app).unwrap();
        let url = "https://image.tmdb.org/poster.jpg";
        let card = Kind::Card(CardWidth::Middle);
        let width = |image: Option<Image>| image.map(|image| image.size().width);

        store.arrived(
            card.key(url).into_owned(),
            Some(SharedPixelBuffer::new(320, 480)),
        );

        assert_eq!(width(store.picture(url, card)), Some(320));
        assert_eq!(width(store.picture(url, Kind::Cover)), None);
        assert_eq!(width(Some(store.cached(url))), Some(0));
        assert_eq!(width(Some(store.card_stand_in(url))), Some(320));

        store.request(url, card);

        assert_eq!(store.pending(), 0);

        store.arrived(url.to_owned(), Some(SharedPixelBuffer::new(480, 720)));

        assert_eq!(width(store.picture(url, card)), Some(320));
        assert_eq!(width(Some(store.large_cover(url))), Some(480));

        store.request(url, Kind::Card(CardWidth::Small));

        assert_eq!(store.pending(), 0);
    }

    #[test]
    fn server_banner_preserves_source_composition() {
        let size = server_image_size(Kind::Banner);

        assert!(matches!(size.fit, ImageFit::Contain));
        assert_eq!((size.width, size.height), (1920, 1080));
        assert!(!size.blurred);

        let still = server_image_size(Kind::Still);

        assert!(matches!(still.fit, ImageFit::Contain));
        assert!(still.width * still.height * 4 <= size.width * size.height);

        for kind in [Kind::Cover, Kind::Square, Kind::Card(CardWidth::Small)] {
            assert!(matches!(server_image_size(kind).fit, ImageFit::Cover));
        }
    }
}
