use std::{
    borrow::Cow,
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use akaru_net::{FetchError, FetchRequest, ScopedClient};
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use url::Url;

use crate::catalog::Catalog;

const COVER_WIDTH: u32 = 500;
const BANNER_WIDTH: u32 = 1920;
const STILL_WIDTH: u32 = 960;
const CARD_HEIGHT_PER_WIDTH: f64 = 1.5;
const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
const MAX_IMAGE_EDGE: u32 = 8192;
const DISK_BUDGET: u64 = if cfg!(mobile) { 256 } else { 512 } * 1024 * 1024;
static DISK_WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum CardWidth {
    Small,
    Middle,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    Cover,
    Banner,
    Still,
    Square,
    Card(CardWidth),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: i32,
    pub kind: Kind,
    pub url: String,
}

pub struct Artwork {
    pub id: i32,
    pub kind: Kind,
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
}

#[derive(Debug, thiserror::Error)]
pub enum ArtworkError {
    #[error("artwork request failed")]
    Fetch(#[from] FetchError),
    #[error("artwork request answered with HTTP status {status}")]
    Status { status: u16 },
    #[error("artwork could not be decoded")]
    Decode(#[from] image::ImageError),
    #[error("local artwork URL is invalid")]
    LocalUrl,
    #[error("artwork file could not be read")]
    LocalRead(#[from] io::Error),
    #[error("artwork worker did not finish")]
    Worker(#[from] tokio::task::JoinError),
    #[error("artwork isn’t downloaded in offline mode")]
    Offline,
}

pub struct ArtworkCache {
    client: ScopedClient,
    directory: PathBuf,
    is_allowed: Box<dyn Fn() -> bool + Send + Sync>,
}

impl CardWidth {
    pub const ALL: [Self; 2] = [Self::Middle, Self::Small];

    pub const fn pixels(self) -> u32 {
        match self {
            Self::Small => 240,
            Self::Middle => 320,
        }
    }

    pub fn shrink(
        self,
        picture: &SharedPixelBuffer<Rgba8Pixel>,
    ) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        let (width, height) = (picture.width(), picture.height());
        let wanted = f64::from(self.pixels());

        let factor =
            (wanted / f64::from(width)).max(wanted * CARD_HEIGHT_PER_WIDTH / f64::from(height));

        if factor >= 1.0 {
            return None;
        }

        resized(picture.as_bytes(), (width, height), factor)
    }
}

fn resized(
    pixels: &[u8],
    (width, height): (u32, u32),
    factor: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let side = |length: u32| (f64::from(length) * factor).round().max(1.0) as u32;
    let mut small = SharedPixelBuffer::new(side(width), side(height));

    let (columns, rows) = (small.width(), small.height());
    let source = ImageRef::new(width, height, pixels, PixelType::U8x4).ok()?;

    let mut target =
        Image::from_slice_u8(columns, rows, small.make_mut_bytes(), PixelType::U8x4).ok()?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(false);

    Resizer::new().resize(&source, &mut target, &options).ok()?;

    Some(small)
}

impl Kind {
    pub fn for_card(pixels: u32) -> Self {
        match pixels {
            0 => Self::Cover,
            _ if pixels <= CardWidth::Small.pixels() => Self::Card(CardWidth::Small),
            _ if pixels <= CardWidth::Middle.pixels() => Self::Card(CardWidth::Middle),
            _ => Self::Cover,
        }
    }

    pub fn key(self, url: &str) -> Cow<'_, str> {
        match self {
            Self::Card(width) => Cow::Owned(format!("{url}#card-{}", width.pixels())),
            Self::Cover | Self::Banner | Self::Still | Self::Square => Cow::Borrowed(url),
        }
    }

    const fn max_width(self) -> u32 {
        match self {
            Self::Cover | Self::Square | Self::Card(_) => COVER_WIDTH,
            Self::Banner => BANNER_WIDTH,
            Self::Still => STILL_WIDTH,
        }
    }
}

impl Job {
    pub fn key(&self) -> Cow<'_, str> {
        self.kind.key(&self.url)
    }
}

impl ArtworkCache {
    pub fn new(client: ScopedClient, directory: PathBuf) -> Self {
        Self {
            client,
            directory,
            is_allowed: Box::new(|| true),
        }
    }

    pub fn while_allowed(mut self, is_allowed: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.is_allowed = Box::new(is_allowed);
        self
    }

    pub async fn load(&self, job: Job) -> Result<Artwork, ArtworkError> {
        let max_width = job.kind.max_width();
        let pixels = if job.url.starts_with("file:") {
            let local = Url::parse(&job.url)
                .map_err(|_| ArtworkError::LocalUrl)?
                .to_file_path()
                .map_err(|()| ArtworkError::LocalUrl)?;
            tokio::task::spawn_blocking(move || {
                let bytes = read_bounded(&local)?;
                Ok::<_, ArtworkError>(decode(&bytes, max_width)?)
            })
            .await??
        } else {
            let path = self.path(&job.url);
            let cached = path.clone();
            let ready = tokio::task::spawn_blocking(move || {
                let bytes = read_bounded(&cached).ok()?;
                decode(&bytes, max_width).ok()
            })
            .await?;
            match ready {
                Some(pixels) => pixels,
                None => self.download(&job.url, path, max_width).await?,
            }
        };

        Ok(Artwork {
            id: job.id,
            kind: job.kind,
            pixels,
        })
    }

    pub fn holds(&self, url: &str) -> bool {
        url.starts_with("file:") || url.starts_with("http") && self.path(url).is_file()
    }

    fn path(&self, url: &str) -> PathBuf {
        self.directory.join(format!("{:016x}", fnv1a(url)))
    }

    pub async fn cache_file(&self, url: String) -> Option<PathBuf> {
        let parsed = Url::parse(&url).ok()?;
        let path = match parsed.scheme() {
            "file" => parsed.to_file_path().ok()?,
            "https" | "http" => self.path(&url),
            _ => return None,
        };

        self.load(Job {
            id: 0,
            kind: Kind::Cover,
            url,
        })
        .await
        .ok()?;

        tokio::fs::try_exists(&path).await.ok()?.then_some(path)
    }

    async fn download(
        &self,
        url: &str,
        path: PathBuf,
        max_width: u32,
    ) -> Result<SharedPixelBuffer<Rgba8Pixel>, ArtworkError> {
        if !(self.is_allowed)() {
            return Err(ArtworkError::Offline);
        }

        let response = self.client.fetch(FetchRequest::get(url)).await?;

        if !response.is_success() {
            return Err(ArtworkError::Status {
                status: response.status,
            });
        }

        let directory = self.directory.clone();
        Ok(tokio::task::spawn_blocking(move || {
            let pixels = decode(&response.body, max_width)?;
            let _ = persist(&directory, &path, &response.body);
            Ok::<_, image::ImageError>(pixels)
        })
        .await??)
    }
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;

    if !file.metadata()?.is_file() {
        return Err(io::Error::other("artwork is not a regular file"));
    }

    let mut bytes = Vec::new();

    file.take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(io::Error::other("artwork input exceeds the byte limit"));
    }
    Ok(bytes)
}

fn cache_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.len() == 16 && name.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn make_cache_room(
    directory: &Path,
    destination: &Path,
    incoming: u64,
    budget: u64,
) -> io::Result<()> {
    let allowance = budget
        .checked_sub(incoming)
        .ok_or_else(|| io::Error::other("artwork does not fit the disk cache"))?;
    let mut remaining = 0u64;
    let mut entries = Vec::new();

    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();

        if path == destination || !cache_entry(&path) || !entry.file_type()?.is_file() {
            continue;
        }

        let metadata = entry.metadata()?;
        let size = metadata.len();

        remaining = remaining.saturating_add(size);
        entries.push((
            metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            path,
            size,
        ));
    }
    if remaining <= allowance {
        return Ok(());
    }
    entries.sort_unstable();
    for (_, path, size) in entries {
        fs::remove_file(path)?;
        remaining = remaining.saturating_sub(size);
        if remaining <= allowance {
            break;
        }
    }
    Ok(())
}

fn persist(directory: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let _guard = DISK_WRITE
        .lock()
        .map_err(|_| io::Error::other("artwork cache lock failed"))?;

    fs::create_dir_all(directory)?;
    make_cache_room(directory, path, bytes.len() as u64, DISK_BUDGET)?;

    let mut file = tempfile::NamedTempFile::new_in(directory)?;

    file.write_all(bytes)?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub fn jobs(catalog: &Catalog) -> Vec<Job> {
    let titles = catalog
        .trending
        .iter()
        .chain(catalog.aired.iter().map(|aired| &aired.title));
    let mut jobs: Vec<Job> = Vec::new();

    for title in titles {
        let wanted = [
            (Kind::Banner, title.banner.as_ref()),
            (Kind::Cover, title.cover.as_ref()),
        ];

        for (kind, url) in wanted {
            let Some(url) = url else {
                continue;
            };
            let job = Job {
                id: title.id,
                kind,
                url: url.clone(),
            };

            if !jobs.contains(&job) {
                jobs.push(job);
            }
        }
    }

    jobs
}

pub(crate) fn decode(
    bytes: &[u8],
    max_width: u32,
) -> Result<SharedPixelBuffer<Rgba8Pixel>, image::ImageError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(image::ImageError::Limits(
            image::error::LimitError::from_kind(image::error::LimitErrorKind::InsufficientMemory),
        ));
    }

    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();

    limits.max_image_width = Some(MAX_IMAGE_EDGE);
    limits.max_image_height = Some(MAX_IMAGE_EDGE);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);

    let rgba = reader.decode()?.into_rgba8();

    if rgba.width() > max_width
        && let Some(small) = resized(
            rgba.as_raw(),
            rgba.dimensions(),
            f64::from(max_width) / f64::from(rgba.width()),
        )
    {
        return Ok(small);
    }

    Ok(SharedPixelBuffer::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    ))
}

pub(crate) fn fnv1a(text: &str) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    text.bytes().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Aired, Title};

    #[test]
    fn cache_budget_preserves_the_new_image_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("1111111111111111");
        let destination = dir.path().join("2222222222222222");
        let note = dir.path().join("do-not-touch");

        fs::write(&first, [0; 6]).unwrap();
        fs::write(&destination, [0; 7]).unwrap();
        fs::write(&note, [0; 30]).unwrap();
        make_cache_room(dir.path(), &destination, 8, 10).unwrap();

        assert!(!first.exists());
        assert_eq!(fs::metadata(destination).unwrap().len(), 7);
        assert!(note.exists());
    }

    #[tokio::test]
    async fn without_permission_only_pictures_on_disk_are_loaded() {
        const SAVED: &str = "https://pictures.invalid/saved.png";
        const MISSING: &str = "https://pictures.invalid/missing.png";

        let folder = tempfile::tempdir().unwrap();
        let client = ScopedClient::new(akaru_net::ClientProfile::default()).unwrap();

        let cache = ArtworkCache::new(client, folder.path().to_path_buf()).while_allowed(|| false);
        let load = |url: &str| {
            cache.load(Job {
                id: 0,
                kind: Kind::Cover,
                url: url.to_owned(),
            })
        };

        image::RgbaImage::new(4, 6)
            .save_with_format(cache.path(SAVED), image::ImageFormat::Png)
            .unwrap();

        assert_eq!(load(SAVED).await.unwrap().pixels.width(), 4);
        assert!(matches!(load(MISSING).await, Err(ArtworkError::Offline)));
    }

    #[test]
    fn artwork_decode_honors_the_edge_limit_and_resizes_normal_images() {
        let png = |width| {
            let rgba = image::RgbaImage::from_pixel(width, 2, image::Rgba([1, 2, 3, 255]));
            let mut out = Cursor::new(Vec::new());

            rgba.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let normal = decode(&png(32), 16).unwrap();

        assert_eq!((normal.width(), normal.height()), (16, 1));
        assert!(decode(&png(MAX_IMAGE_EDGE + 1), 16).is_err());
    }

    #[test]
    fn a_card_takes_the_smallest_step_that_is_wide_enough() {
        let widths = [0, 208, 240, 241, 320, 321, 900].map(Kind::for_card);

        assert_eq!(
            widths,
            [
                Kind::Cover,
                Kind::Card(CardWidth::Small),
                Kind::Card(CardWidth::Small),
                Kind::Card(CardWidth::Middle),
                Kind::Card(CardWidth::Middle),
                Kind::Cover,
                Kind::Cover,
            ]
        );
    }

    #[test]
    fn a_shrunk_cover_still_fills_its_card() {
        let shrunk = |width, height| {
            CardWidth::Middle
                .shrink(&SharedPixelBuffer::new(width, height))
                .map(|small| (small.width(), small.height()))
        };

        assert_eq!(shrunk(480, 720), Some((320, 480)));
        assert_eq!(shrunk(500, 500), Some((480, 480)));
        assert_eq!(shrunk(400, 800), Some((320, 640)));
        assert_eq!(shrunk(320, 480), None);
        assert_eq!(shrunk(200, 900), None);
    }

    #[test]
    fn a_shrunk_picture_keeps_its_colours_in_place() {
        const SIDE: u32 = 600;

        let picture = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
            image::Rgba([(x * 255 / SIDE) as u8, (y * 255 / SIDE) as u8, 90, 255])
        });
        let wanted =
            image::imageops::resize(&picture, 300, 300, image::imageops::FilterType::Triangle);

        let small = super::resized(picture.as_raw(), (SIDE, SIDE), 0.5).unwrap();

        assert_eq!((small.width(), small.height()), (300, 300));
        assert!(
            small
                .as_bytes()
                .iter()
                .zip(wanted.as_raw())
                .all(|(new, old)| new.abs_diff(*old) <= 1)
        );
    }

    #[test]
    fn each_image_is_requested_once() {
        let title = Title {
            id: 7,
            cover: Some("https://example.test/cover.jpg".to_owned()),
            banner: Some("https://example.test/banner.jpg".to_owned()),
            ..Title::default()
        };
        let catalog = Catalog {
            trending: vec![title.clone()],
            aired: vec![Aired {
                title,
                episode: 2,
                aired_at: 0,
            }],
            ..Catalog::default()
        };

        let jobs = jobs(&catalog);

        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].kind, Kind::Banner);
    }

    #[test]
    fn cache_names_are_stable() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
