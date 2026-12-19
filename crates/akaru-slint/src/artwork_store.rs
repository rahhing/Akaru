use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{App, ImageFit, ImageSize, ServerId, TitleKey};
use akaru_net::{ClientProfile, FetchError, ScopedClient};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tokio::{runtime::Handle, sync::Semaphore};

use crate::artwork::{ArtworkCache, Job, Kind};

const PARALLEL_LOADS: usize = 8;
const BYTE_BUDGET: usize = 384 * 1024 * 1024;

thread_local! {
    static STORE: RefCell<Weak<ArtworkStore>> = const { RefCell::new(Weak::new()) };
}

type Sink = Rc<dyn Fn(&str, &Image)>;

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
        Kind::Cover => (480, 720),
        Kind::Square => (480, 480),
        Kind::Banner => (1920, 1080),
    };
    ImageSize {
        width,
        height,
        // A server-side cover crop would remove details before the shared
        // backdrop can select a frame. Keep the whole source for banners.
        fit: if kind == Kind::Banner {
            ImageFit::Contain
        } else {
            ImageFit::Cover
        },
        blurred: false,
    }
}

// Briefly suppress repeated failures, not every future request after an outage.
// Both expiry and capacity eviction follow insertion order; no full-map scan.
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
    server_artwork: RefCell<HashMap<String, ServerArtwork>>,
    cache: Arc<ArtworkCache>,
    runtime: Handle,
    permits: Arc<Semaphore>,
    images: RefCell<HashMap<String, Entry>>,
    pending: RefCell<HashSet<String>>,
    failed: RefCell<FailedArtwork>,
    clock: Cell<u64>,
    bytes: Cell<usize>,
    sink: RefCell<Option<Sink>>,
}

impl ArtworkStore {
    pub fn cache(&self) -> Arc<ArtworkCache> {
        self.cache.clone()
    }

    pub fn install(runtime: Handle, app: Arc<App>) -> Result<Rc<Self>, FetchError> {
        let client = ScopedClient::new(ClientProfile::default())?;
        let directory = crate::loader::cache_directory().join("artwork");

        let store = Rc::new(Self {
            app,
            server_keys: RefCell::new(HashMap::new()),
            server_artwork: RefCell::new(HashMap::new()),
            cache: Arc::new(ArtworkCache::new(client, directory)),
            runtime,
            permits: Arc::new(Semaphore::new(PARALLEL_LOADS)),
            images: RefCell::new(HashMap::new()),
            pending: RefCell::new(HashSet::new()),
            failed: RefCell::default(),
            clock: Cell::new(0),
            bytes: Cell::new(0),
            sink: RefCell::new(None),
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
        if url::Url::parse(path).ok().is_some_and(|url| {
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
        }) {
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
        self.server_artwork
            .borrow_mut()
            .insert(key.clone(), artwork);

        key
    }

    pub fn set_sink(&self, sink: impl Fn(&str, &Image) + 'static) {
        *self.sink.borrow_mut() = Some(Rc::new(sink));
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

    pub fn cached(&self, url: &str) -> Image {
        self.get(url).unwrap_or_default()
    }

    // A next-episode card is not a hero backdrop. Reuse its authenticated
    // handle, but request a small still without polluting the banner cache.
    pub fn preview_pixels(
        &self,
        key: &str,
    ) -> impl Future<Output = Option<SharedPixelBuffer<Rgba8Pixel>>> + Send + 'static + use<> {
        let server = self.server_artwork.borrow().get(key).cloned();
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
            // Never interpret an untrusted provider string as a local path.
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

    pub fn request(&self, url: &str, kind: Kind) {
        if url.is_empty()
            || self.images.borrow().contains_key(url)
            || self.failed.borrow_mut().blocked(url, Instant::now())
            || !self.pending.borrow_mut().insert(url.to_owned())
        {
            return;
        }

        let cache = Arc::clone(&self.cache);
        let permits = Arc::clone(&self.permits);
        let job = Job {
            id: 0,
            kind,
            url: url.to_owned(),
        };

        let server_artwork = self.server_artwork.borrow().get(url).cloned();
        let app = self.app.clone();

        self.runtime.spawn(async move {
            let Ok(_permit) = permits.acquire_owned().await else {
                return;
            };
            let url = job.url.clone();
            // Server handles already encode their artwork kind. A card can
            // pass a cover handle as a fallback banner; honor the handle.
            let server_banner = server_artwork
                .as_ref()
                .is_some_and(|artwork| artwork.kind == Kind::Banner);
            let pixels = match server_artwork {
                Some(artwork) => {
                    let size = server_image_size(artwork.kind);
                    app.artwork(artwork.server, artwork.path, size)
                        .await
                        .ok()
                        .map(|image| {
                            SharedPixelBuffer::clone_from_slice(
                                image.rgba(),
                                image.width(),
                                image.height(),
                            )
                        })
                }
                None => cache.load(job).await.map(|artwork| artwork.pixels).ok(),
            };

            if server_banner && let Some(pixels) = &pixels {
                crate::smart_backdrop::prewarm(pixels);
            }

            let _queued = slint::invoke_from_event_loop(move || {
                if let Some(store) = Self::current_for(&cache) {
                    store.arrived(url, pixels);
                }
            });
        });
    }

    // Server handles restart at zero for each installation. A late response
    // must not satisfy a different store's request for the same handle.
    fn current_for(cache: &Arc<ArtworkCache>) -> Option<Rc<Self>> {
        STORE
            .with(|slot| slot.borrow().upgrade())
            .filter(|store| Arc::ptr_eq(&store.cache, cache))
    }

    fn arrived(&self, url: String, pixels: Option<SharedPixelBuffer<Rgba8Pixel>>) {
        self.pending.borrow_mut().remove(&url);

        let Some(pixels) = pixels else {
            self.failed.borrow_mut().record(url, Instant::now());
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

    fn evict(&self) {
        let mut images = self.images.borrow_mut();

        while self.bytes.get() > BYTE_BUDGET && images.len() > 1 {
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

#[cfg(test)]
mod backdrop_size_tests {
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
    fn server_banner_preserves_source_composition() {
        let size = server_image_size(Kind::Banner);

        assert!(matches!(size.fit, ImageFit::Contain));
        assert_eq!((size.width, size.height), (1920, 1080));
        assert!(!size.blurred);

        for kind in [Kind::Cover, Kind::Square] {
            assert!(matches!(server_image_size(kind).fit, ImageFit::Cover));
        }
    }
}
