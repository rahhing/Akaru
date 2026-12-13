use std::path::{Path, PathBuf};

use akaru_net::{FetchError, FetchRequest, ScopedClient};
use image::imageops::FilterType;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use url::Url;

use crate::catalog::Catalog;

const COVER_WIDTH: u32 = 500;
const BANNER_WIDTH: u32 = 1920;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    Cover,
    Banner,
    Square,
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
    #[error("artwork request for {url} failed")]
    Fetch { url: String, source: FetchError },
    #[error("artwork request for {url} answered with HTTP status {status}")]
    Status { url: String, status: u16 },
    #[error("artwork from {url} could not be decoded")]
    Decode {
        url: String,
        source: image::ImageError,
    },
    #[error("local artwork URL is invalid")]
    LocalUrl,
    #[error("local artwork {path} could not be read")]
    LocalRead {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("artwork cache file {path} could not be written")]
    CacheWrite {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub struct ArtworkCache {
    client: ScopedClient,
    directory: PathBuf,
}

impl Kind {
    const fn max_width(self) -> u32 {
        match self {
            Self::Cover | Self::Square => COVER_WIDTH,
            Self::Banner => BANNER_WIDTH,
        }
    }
}

impl ArtworkCache {
    pub fn new(client: ScopedClient, directory: PathBuf) -> Self {
        Self { client, directory }
    }

    pub async fn load(&self, job: Job) -> Result<Artwork, ArtworkError> {
        let bytes = if job.url.starts_with("file:") {
            let local = Url::parse(&job.url)
                .map_err(|_| ArtworkError::LocalUrl)?
                .to_file_path()
                .map_err(|()| ArtworkError::LocalUrl)?;

            tokio::fs::read(&local)
                .await
                .map_err(|source| ArtworkError::LocalRead {
                    path: local,
                    source,
                })?
        } else {
            let path = self.path(&job.url);

            match tokio::fs::read(&path).await {
                Ok(bytes) => bytes,
                Err(_) => self.download(&job.url, &path).await?,
            }
        };
        let pixels =
            decode(&bytes, job.kind.max_width()).map_err(|source| ArtworkError::Decode {
                url: job.url.clone(),
                source,
            })?;

        if job.kind == Kind::Banner {
            crate::smart_backdrop::prewarm(&pixels);
        }

        Ok(Artwork {
            id: job.id,
            kind: job.kind,
            pixels,
        })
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

        Some(path)
    }

    async fn download(&self, url: &str, path: &Path) -> Result<Vec<u8>, ArtworkError> {
        let response = self
            .client
            .fetch(FetchRequest::get(url))
            .await
            .map_err(|source| ArtworkError::Fetch {
                url: url.to_owned(),
                source,
            })?;

        if !response.is_success() {
            return Err(ArtworkError::Status {
                url: url.to_owned(),
                status: response.status,
            });
        }

        tokio::fs::create_dir_all(&self.directory)
            .await
            .map_err(|source| ArtworkError::CacheWrite {
                path: self.directory.clone(),
                source,
            })?;
        tokio::fs::write(path, &response.body)
            .await
            .map_err(|source| ArtworkError::CacheWrite {
                path: path.to_owned(),
                source,
            })?;

        Ok(response.body.to_vec())
    }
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
    let image = image::load_from_memory(bytes)?;
    let image = if image.width() > max_width {
        image.resize(max_width, u32::MAX, FilterType::Triangle)
    } else {
        image
    };
    let rgba = image.to_rgba8();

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
