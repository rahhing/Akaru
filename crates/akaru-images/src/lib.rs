use std::{
    collections::HashMap,
    fs::{self, File},
    future::Future,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use akaru_net::FetchResponse;
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage, imageops::FilterType};
use parking_lot::Mutex;
use tokio::sync::Semaphore;

const MAX_EDGE: u32 = 4096;
const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
const PARALLEL_WORK: usize = 4;
const REQUEST_SLOTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFit {
    Contain,
    Cover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
    pub fit: ImageFit,
    pub blurred: bool,
}

impl ImageSize {
    fn validate(self) -> Result<(), ImageError> {
        if (1..=MAX_EDGE).contains(&self.width) && (1..=MAX_EDGE).contains(&self.height) {
            return Ok(());
        }

        Err(ImageError::Dimensions {
            width: self.width,
            height: self.height,
        })
    }
}

#[derive(Clone, Debug)]
pub struct CacheConfig {
    pub directory: PathBuf,
    pub disk_bytes: u64,
    pub memory_bytes: usize,
}

impl CacheConfig {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            disk_bytes: 512 * 1024 * 1024,
            memory_bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Clone)]
pub struct CachedImage {
    pub file: Option<PathBuf>,
    pixels: Arc<RgbaImage>,
}

impl CachedImage {
    pub fn width(&self) -> u32 {
        self.pixels.width()
    }

    pub fn height(&self) -> u32 {
        self.pixels.height()
    }

    pub fn rgba(&self) -> &[u8] {
        self.pixels.as_raw()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("unsupported image dimensions {width}×{height}")]
    Dimensions { width: u32, height: u32 },
    #[error("image response exceeds the input byte limit")]
    InputTooLarge,
    #[error("image server returned HTTP {code}")]
    Status { code: u16 },
    #[error("could not read image data")]
    Read(#[source] io::Error),
    #[error("could not decode image data")]
    Decode(#[source] image::ImageError),
    #[error("could not encode image data")]
    Encode(#[source] image::ImageError),
    #[error("could not update image cache")]
    Cache(#[source] io::Error),
    #[error("artwork worker failed")]
    Worker(#[from] tokio::task::JoinError),
}

#[derive(Debug)]
pub enum LoadError<E> {
    Fetch(E),
    Image(ImageError),
}

#[derive(Clone)]
pub struct ImageCache(Arc<Cache>);

struct Cache {
    config: CacheConfig,
    memory: Mutex<Memory>,
    disk: Mutex<()>,
    work: Arc<Semaphore>,
    requests: [tokio::sync::Mutex<()>; REQUEST_SLOTS],
}

#[derive(Default)]
struct Memory {
    entries: HashMap<blake3::Hash, (u64, CachedImage)>,
    bytes: usize,
    sequence: u64,
}

impl Memory {
    fn get(&mut self, key: &blake3::Hash) -> Option<CachedImage> {
        self.sequence += 1;

        self.entries.get_mut(key).map(|(sequence, image)| {
            *sequence = self.sequence;

            image.clone()
        })
    }

    fn insert(&mut self, key: blake3::Hash, image: CachedImage, limit: usize) {
        let size = image.rgba().len();

        if size > limit {
            return;
        }

        while self.bytes > limit - size {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, (age, _))| age) else {
                break;
            };
            let oldest = *oldest.0;

            if let Some((_, entry)) = self.entries.remove(&oldest) {
                self.bytes -= entry.rgba().len();
            }
        }

        self.sequence += 1;
        self.bytes += size;
        self.entries.insert(key, (self.sequence, image));
    }
}

impl ImageCache {
    pub fn new(config: CacheConfig) -> Self {
        Self(Arc::new(Cache {
            config,
            memory: Mutex::new(Memory::default()),
            disk: Mutex::new(()),
            work: Arc::new(Semaphore::new(PARALLEL_WORK)),
            requests: std::array::from_fn(|_| tokio::sync::Mutex::new(())),
        }))
    }

    pub fn forget_pixels(&self) {
        *self.0.memory.lock() = Memory::default();
    }

    pub async fn load<E, F>(
        &self,
        namespace: &[&str],
        path: &str,
        size: ImageSize,
        fetch: impl FnOnce() -> F,
    ) -> Result<CachedImage, LoadError<E>>
    where
        F: Future<Output = Result<FetchResponse, E>>,
    {
        size.validate().map_err(LoadError::Image)?;

        let key = cache_key(namespace, path, size);
        let bucket = usize::from(key.as_bytes()[0]) % self.0.requests.len();
        let _request = self.0.requests[bucket].lock().await;

        let memory = self.0.memory.lock().get(&key);

        if let Some(mut hit) = memory {
            if self.0.config.disk_bytes > 0 {
                let cache = self.clone();
                let pixels = hit.pixels.clone();

                hit.file = tokio::task::spawn_blocking(move || cache.ensure_file(key, &pixels))
                    .await
                    .map_err(|error| LoadError::Image(error.into()))?
                    .map_err(LoadError::Image)?;
            }

            return Ok(hit);
        }

        let cache = self.clone();
        let hit = self
            .work(move || cache.read_disk(key))
            .await
            .map_err(LoadError::Image)?;

        let result = if let Some(hit) = hit {
            hit
        } else {
            let response = fetch().await.map_err(LoadError::Fetch)?;

            if !response.is_success() {
                return Err(LoadError::Image(ImageError::Status {
                    code: response.status,
                }));
            }

            let cache = self.clone();

            self.work(move || cache.process(key, &response.body, size))
                .await
                .map_err(LoadError::Image)?
                .map_err(LoadError::Image)?
        };

        self.0
            .memory
            .lock()
            .insert(key, result.clone(), self.0.config.memory_bytes);

        Ok(result)
    }

    async fn work<T: Send + 'static>(
        &self,
        task: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ImageError> {
        let permit = self
            .0
            .work
            .clone()
            .acquire_owned()
            .await
            .expect("artwork semaphore is open");

        let output = tokio::task::spawn_blocking(move || {
            let _permit = permit;

            task()
        })
        .await?;

        Ok(output)
    }

    fn path(&self, key: blake3::Hash, extension: &str) -> PathBuf {
        self.0
            .config
            .directory
            .join(format!("{}.{extension}", key.to_hex()))
    }

    fn open_cached(&self, key: blake3::Hash) -> Option<(File, PathBuf)> {
        let mut reference = File::open(self.path(key, "ref")).ok()?;
        let mut digest = [0; 32];

        reference.read_exact(&mut digest).ok()?;

        let path = self.path(blake3::Hash::from_bytes(digest), "png");
        let file = File::open(&path).ok()?;

        if file.metadata().ok()?.len() > self.0.config.disk_bytes {
            return None;
        }

        let now = SystemTime::now();
        let _ = reference.set_modified(now);
        let _ = file.set_modified(now);

        Some((file, path))
    }

    fn read_disk(&self, key: blake3::Hash) -> Option<CachedImage> {
        let (file, path) = {
            let _disk = self.0.disk.lock();

            self.open_cached(key)?
        };

        let image = match decode(ImageReader::with_format(
            io::BufReader::new(&file),
            ImageFormat::Png,
        )) {
            Ok(image) => image,
            Err(_) => {
                drop(file);

                let _disk = self.0.disk.lock();
                let _ = fs::remove_file(&path);
                let _ = fs::remove_file(self.path(key, "ref"));

                return None;
            }
        };

        Some(CachedImage {
            file: Some(path),
            pixels: Arc::new(image.into_rgba8()),
        })
    }

    fn process(
        &self,
        key: blake3::Hash,
        bytes: &[u8],
        size: ImageSize,
    ) -> Result<CachedImage, ImageError> {
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(ImageError::InputTooLarge);
        }

        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(ImageError::Read)?;
        let image = decode(reader)?;
        let image = match size.fit {
            ImageFit::Contain => image.resize(size.width, size.height, FilterType::Triangle),
            ImageFit::Cover => cover(image, size),
        };
        let image = if size.blurred {
            let sigma = (size.width.min(size.height) as f32 / 25.0).clamp(2.0, 40.0);

            image.blur(sigma)
        } else {
            image
        };
        let pixels = Arc::new(image.into_rgba8());
        let file = self.ensure_file(key, &pixels)?;

        Ok(CachedImage { file, pixels })
    }

    fn ensure_file(
        &self,
        key: blake3::Hash,
        pixels: &RgbaImage,
    ) -> Result<Option<PathBuf>, ImageError> {
        let config = &self.0.config;

        if config.disk_bytes == 0 {
            return Ok(None);
        }

        {
            let _disk = self.0.disk.lock();

            if let Some((_, path)) = self.open_cached(key) {
                return Ok(Some(path));
            }
        }

        let mut encoded = Cursor::new(Vec::new());

        pixels
            .write_to(&mut encoded, ImageFormat::Png)
            .map_err(ImageError::Encode)?;

        let bytes = encoded.into_inner();
        let digest = blake3::hash(&bytes);
        let reference_size = digest.as_bytes().len() as u64;
        let length = bytes.len() as u64;

        if length + reference_size > config.disk_bytes {
            return Ok(None);
        }

        let _disk = self.0.disk.lock();
        let path = self.path(digest, "png");
        let reference = self.path(key, "ref");
        let new_blob = !path.is_file();
        let required = reference_size + if new_blob { length } else { 0 };

        fs::create_dir_all(&config.directory).map_err(ImageError::Cache)?;
        trim_disk(&config.directory, config.disk_bytes - required, &path)
            .map_err(ImageError::Cache)?;

        if new_blob {
            write_atomic(&path, &bytes).map_err(ImageError::Cache)?;
        } else if let Ok(file) = File::open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }

        write_atomic(&reference, digest.as_bytes()).map_err(ImageError::Cache)?;

        Ok(Some(path))
    }
}

fn cover(image: DynamicImage, size: ImageSize) -> DynamicImage {
    let width = image.width();
    let height = image.height();
    let target_width = u64::from(size.width);
    let target_height = u64::from(size.height);

    let scaled_width = u64::from(height) * target_width / target_height;
    let scaled_height = u64::from(width) * target_height / target_width;
    let crop_width = scaled_width.clamp(1, u64::from(width)) as u32;
    let crop_height = scaled_height.clamp(1, u64::from(height)) as u32;

    let cropped = image.crop_imm(
        (width - crop_width) / 2,
        (height - crop_height) / 2,
        crop_width,
        crop_height,
    );

    cropped.resize_exact(size.width, size.height, FilterType::Triangle)
}

fn cache_key(namespace: &[&str], path: &str, size: ImageSize) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();

    for value in std::iter::once("akaru-artwork-v1")
        .chain(namespace.iter().copied())
        .chain([path])
    {
        hash.update(&(value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    }

    hash.update(&size.width.to_le_bytes());
    hash.update(&size.height.to_le_bytes());
    hash.update(&[
        u8::from(size.fit == ImageFit::Cover),
        u8::from(size.blurred),
    ]);

    hash.finalize()
}

fn decode<R: io::BufRead + io::Seek>(
    mut reader: ImageReader<R>,
) -> Result<DynamicImage, ImageError> {
    let mut limits = Limits::default();

    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);

    reader.decode().map_err(ImageError::Decode)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    let directory = path.parent().expect("cache path has a directory");
    let file = tempfile::NamedTempFile::new_in(directory)?;

    fs::write(file.path(), bytes)?;
    file.persist(path).map_err(|error| error.error)?;

    Ok(())
}

fn trim_disk(directory: &Path, budget: u64, preserve: &Path) -> Result<(), io::Error> {
    let mut entries = Vec::new();
    let mut bytes = 0u64;

    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();

        if path
            .extension()
            .is_none_or(|extension| extension != "png" && extension != "ref")
            || path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_none_or(|stem| blake3::Hash::from_hex(stem).is_err())
            || !entry.file_type()?.is_file()
        {
            continue;
        }

        let metadata = entry.metadata()?;
        let length = metadata.len();

        bytes = bytes.saturating_add(length);
        if path != preserve {
            entries.push((metadata.modified()?, path, length));
        }
    }

    // Most inserts fit. Only pay for ordering by age when we must evict.
    if bytes <= budget {
        return Ok(());
    }
    entries.sort_unstable_by_key(|(age, _, _)| *age);

    for (_, path, length) in entries {
        if bytes <= budget {
            break;
        }

        fs::remove_file(path)?;
        bytes -= length;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, path::Path, time::Duration};

    use akaru_net::FetchResponse;
    use image::{ImageFormat, Rgba, RgbaImage};

    use crate::{CacheConfig, ImageCache, ImageFit, ImageSize, LoadError, PARALLEL_WORK};

    fn sample() -> FetchResponse {
        let pixels = RgbaImage::from_fn(160, 90, |x, _| {
            if x < 80 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut bytes = Cursor::new(Vec::new());

        pixels.write_to(&mut bytes, ImageFormat::Png).unwrap();

        FetchResponse {
            status: 200,
            status_text: String::new(),
            url: String::new(),
            redirected: false,
            headers: Vec::new(),
            body: bytes.into_inner().into(),
        }
    }

    fn config(directory: &Path, disk_bytes: u64, memory_bytes: usize) -> CacheConfig {
        CacheConfig {
            directory: directory.to_owned(),
            disk_bytes,
            memory_bytes,
        }
    }

    #[tokio::test]
    async fn resize_blur_and_read_disk_without_another_fetch() {
        let directory = tempfile::tempdir().unwrap();
        let config = config(directory.path(), 8_192, 1_024);
        let cache = ImageCache::new(config.clone());
        let size = ImageSize {
            width: 20,
            height: 20,
            fit: ImageFit::Cover,
            blurred: true,
        };

        let blurred = cache
            .load(&["server", "profile"], "/poster", size, || async {
                Ok::<_, ()>(sample())
            })
            .await
            .unwrap();
        let sharp = cache
            .load(
                &["server", "profile"],
                "/poster",
                ImageSize {
                    blurred: false,
                    ..size
                },
                || async { Ok::<_, ()>(sample()) },
            )
            .await
            .unwrap();

        assert_eq!((blurred.width(), blurred.height()), (20, 20));
        assert_ne!(sharp.rgba(), blurred.rgba());
        assert_ne!(sharp.file, blurred.file);

        let reopened = ImageCache::new(config);
        let hit = reopened
            .load(&["server", "profile"], "/poster", size, || async {
                Err::<FetchResponse, _>(())
            })
            .await
            .unwrap();

        assert_eq!(hit.rgba(), blurred.rgba());
        assert_eq!(hit.file, blurred.file);
        assert!(matches!(
            reopened
                .load(&["server", "another-profile"], "/poster", size, || async {
                    Err::<FetchResponse, _>(())
                })
                .await,
            Err(LoadError::Fetch(()))
        ));
    }

    #[tokio::test]
    async fn forgotten_pixels_come_back_from_the_disk() {
        let directory = tempfile::tempdir().unwrap();
        let cache = ImageCache::new(config(directory.path(), 1024 * 1024, 1024 * 1024));
        let size = ImageSize {
            width: 16,
            height: 9,
            fit: ImageFit::Contain,
            blurred: false,
        };

        let shown = cache
            .load(&["test"], "/poster", size, || async {
                Ok::<_, ()>(sample())
            })
            .await
            .unwrap();

        cache.forget_pixels();

        let again = cache
            .load(&["test"], "/poster", size, || async { Err(()) })
            .await
            .unwrap();

        assert_eq!(cache.0.memory.lock().entries.len(), 1);
        assert_eq!(shown.rgba(), again.rgba());
    }

    #[tokio::test]
    async fn slow_servers_do_not_hold_back_pictures_on_disk() {
        let directory = tempfile::tempdir().unwrap();
        let config = config(directory.path(), 1024 * 1024, 0);
        let cache = ImageCache::new(config);
        let size = ImageSize {
            width: 16,
            height: 9,
            fit: ImageFit::Contain,
            blurred: false,
        };

        cache
            .load(&["test"], "/saved", size, || async {
                Ok::<_, ()>(sample())
            })
            .await
            .unwrap();

        let stalled = (0..PARALLEL_WORK)
            .map(|item| {
                let cache = cache.clone();

                tokio::spawn(async move {
                    cache
                        .load(&["test"], &format!("/stalled-{item}"), size, || {
                            std::future::pending::<Result<FetchResponse, ()>>()
                        })
                        .await
                        .is_ok()
                })
            })
            .collect::<Vec<_>>();

        tokio::time::sleep(Duration::from_millis(50)).await;

        let saved = tokio::time::timeout(
            Duration::from_secs(5),
            cache.load(&["test"], "/saved", size, || async {
                Err::<FetchResponse, _>(())
            }),
        )
        .await;

        assert!(saved.is_ok_and(|result| result.is_ok()));
        assert!(stalled.iter().all(|task| !task.is_finished()));

        for task in stalled {
            task.abort();
        }
    }

    #[tokio::test]
    async fn disk_and_memory_remain_bounded() {
        let directory = tempfile::tempdir().unwrap();
        let budget = 1_024;

        let cache = ImageCache::new(config(directory.path(), budget, 512));
        let size = ImageSize {
            width: 16,
            height: 8,
            fit: ImageFit::Cover,
            blurred: false,
        };

        for item in 0..40 {
            let path = format!("/{item}");

            cache
                .load(&["test"], &path, size, || async { Ok::<_, ()>(sample()) })
                .await
                .unwrap();
        }

        let entries = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect::<Vec<_>>();
        let bytes: u64 = entries
            .iter()
            .map(|entry| entry.metadata().unwrap().len())
            .sum();
        let blobs = entries
            .iter()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
            .count();

        assert_eq!(blobs, 1);
        assert!(entries.len() < 41);
        assert!(bytes <= budget);
        assert_eq!(cache.0.memory.lock().bytes, 512);
        assert_eq!(cache.0.memory.lock().entries.len(), 1);
    }
}
