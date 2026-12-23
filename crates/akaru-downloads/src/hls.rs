use std::path::Path;

use akaru_net::{FetchRequest, RetryAfter, ScopedClient};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use tokio::{
    fs::{self, OpenOptions},
    io::AsyncWriteExt,
};
use url::Url;

use crate::{
    error::{DownloadErrorClass, HlsError, IoErrorKind},
    model::HlsVariantPolicy,
    storage::{hls_state_path, part_temp_path},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlsVariant {
    pub url: Url,
    pub bandwidth: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlsMediaPlaylist {
    pub init_segment: Option<Url>,
    pub segments: Vec<Url>,
    pub is_fmp4: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct HlsResumeState {
    media_playlist_url: String,
    is_fmp4: bool,
    init_written: bool,
    completed_segments: usize,
    total_segments: usize,
    downloaded_bytes: u64,
}

pub fn is_master_playlist(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with("#EXT-X-STREAM-INF:"))
}

pub fn parse_master_variants(base: &Url, text: &str) -> Result<Vec<HlsVariant>, HlsError> {
    let mut variants = Vec::new();
    let mut pending: Option<(u64, Option<(u32, u32)>)> = None;

    for raw in text.lines() {
        let line = raw.trim();

        if line.is_empty() {
            continue;
        }

        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let bandwidth = parse_u64_attr(attrs, "BANDWIDTH").unwrap_or(0);
            let resolution = parse_resolution_attr(attrs);

            pending = Some((bandwidth, resolution));
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        if let Some((bandwidth, resolution)) = pending.take() {
            let url = base.join(line).map_err(|_| HlsError::InvalidUri {
                uri: line.to_owned(),
            })?;

            variants.push(HlsVariant {
                url,
                bandwidth,
                width: resolution.map(|(w, _)| w),
                height: resolution.map(|(_, h)| h),
            });
        }
    }

    if variants.is_empty() {
        return Err(HlsError::InvalidPlaylist {
            url: base.to_string(),
        });
    }

    Ok(variants)
}

pub fn select_variant(variants: &[HlsVariant], policy: HlsVariantPolicy) -> Option<&HlsVariant> {
    let rank = |variant: &HlsVariant| {
        let pixels = u64::from(variant.width.unwrap_or(0)) * u64::from(variant.height.unwrap_or(0));

        (variant.bandwidth, pixels)
    };

    match policy {
        HlsVariantPolicy::HighestBandwidth => variants.iter().max_by_key(|v| rank(v)),
        HlsVariantPolicy::LowestBandwidth => variants.iter().min_by_key(|v| rank(v)),
    }
}

pub fn parse_media_playlist(base: &Url, text: &str) -> Result<HlsMediaPlaylist, HlsError> {
    let mut init_segment = None;
    let mut segments = Vec::new();
    let mut expect_segment = false;

    for raw in text.lines() {
        let line = raw.trim();

        if line.is_empty() {
            continue;
        }

        if let Some(attrs) = line.strip_prefix("#EXT-X-KEY:") {
            let method = parse_quoted_or_bare_attr(attrs, "METHOD").unwrap_or("NONE");

            if !method.eq_ignore_ascii_case("NONE") {
                return Err(HlsError::Encrypted {
                    url: base.to_string(),
                });
            }

            continue;
        }

        if let Some(attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = parse_quoted_or_bare_attr(attrs, "URI") {
                let resolved = base.join(uri).map_err(|_| HlsError::InvalidUri {
                    uri: uri.to_owned(),
                })?;

                init_segment = Some(resolved);
            }

            continue;
        }

        if line.starts_with("#EXTINF:") {
            expect_segment = true;
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        if expect_segment {
            let resolved = base.join(line).map_err(|_| HlsError::InvalidUri {
                uri: line.to_owned(),
            })?;

            segments.push(resolved);
            expect_segment = false;
        }
    }

    if segments.is_empty() {
        return Err(HlsError::InvalidPlaylist {
            url: base.to_string(),
        });
    }

    Ok(HlsMediaPlaylist {
        is_fmp4: init_segment.is_some(),
        init_segment,
        segments,
    })
}

pub fn hls_output_extension(is_fmp4: bool) -> &'static str {
    if is_fmp4 { "mp4" } else { "ts" }
}

pub async fn download_hls_vod<F>(
    client: &ScopedClient,
    playlist_url: &str,
    headers: &[(String, String)],
    target_path: &Path,
    policy: HlsVariantPolicy,
    mut on_progress: F,
) -> Result<(u64, u32, bool), DownloadErrorClass>
where
    F: FnMut(u64, u32, u32, u64) + Send,
{
    let base_url = Url::parse(playlist_url).map_err(|_| DownloadErrorClass::InvalidUrl)?;
    let master_text = fetch_text(client, &base_url, headers).await?;

    let media_url = if is_master_playlist(&master_text) {
        let variants = parse_master_variants(&base_url, &master_text).map_err(map_hls_error)?;
        let chosen =
            select_variant(&variants, policy).ok_or(DownloadErrorClass::InvalidPlaylist)?;

        chosen.url.clone()
    } else {
        base_url
    };

    let media_text = if media_url.as_str() == playlist_url && !is_master_playlist(&master_text) {
        master_text
    } else {
        fetch_text(client, &media_url, headers).await?
    };

    let playlist = parse_media_playlist(&media_url, &media_text).map_err(map_hls_error)?;
    let part_path = part_temp_path(target_path);
    let state_path = hls_state_path(target_path);

    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|err| map_io_error(&err))?;
    }

    let total_segments = playlist.segments.len();
    let mut resume = load_resume_state(
        &state_path,
        &part_path,
        media_url.as_str(),
        playlist.is_fmp4,
        total_segments,
    )
    .await;

    if resume.completed_segments == 0 && !resume.init_written {
        let _ = fs::remove_file(&part_path).await;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&part_path)
        .await
        .map_err(|err| map_io_error(&err))?;

    if let Some(init_url) = &playlist.init_segment
        && !resume.init_written
    {
        let bytes = fetch_bytes(client, init_url, headers).await?;

        file.write_all(&bytes)
            .await
            .map_err(|err| map_io_error(&err))?;
        file.flush().await.map_err(|err| map_io_error(&err))?;
        resume.init_written = true;
        resume.downloaded_bytes = resume.downloaded_bytes.saturating_add(bytes.len() as u64);
        save_resume_state(&state_path, &resume).await?;
    }

    let total_u32 = u32::try_from(total_segments).unwrap_or(u32::MAX);

    for (index, segment_url) in playlist
        .segments
        .iter()
        .enumerate()
        .skip(resume.completed_segments)
    {
        let bytes = fetch_bytes(client, segment_url, headers).await?;
        let chunk_len = bytes.len() as u64;

        file.write_all(&bytes)
            .await
            .map_err(|err| map_io_error(&err))?;
        file.flush().await.map_err(|err| map_io_error(&err))?;

        resume.completed_segments = index + 1;
        resume.downloaded_bytes = resume.downloaded_bytes.saturating_add(chunk_len);
        save_resume_state(&state_path, &resume).await?;

        let completed_u32 = u32::try_from(resume.completed_segments).unwrap_or(u32::MAX);

        on_progress(resume.downloaded_bytes, completed_u32, total_u32, chunk_len);
    }

    drop(file);
    fs::rename(&part_path, target_path)
        .await
        .map_err(|err| map_io_error(&err))?;

    let _ = fs::remove_file(&state_path).await;

    Ok((resume.downloaded_bytes, total_u32, playlist.is_fmp4))
}

async fn load_resume_state(
    state_path: &Path,
    part_path: &Path,
    media_playlist_url: &str,
    is_fmp4: bool,
    total_segments: usize,
) -> HlsResumeState {
    if let Ok(bytes) = fs::read(state_path).await
        && let Ok(state) = serde_json::from_slice::<HlsResumeState>(&bytes)
        && state.media_playlist_url == media_playlist_url
        && state.is_fmp4 == is_fmp4
        && state.total_segments == total_segments
        && part_path.exists()
    {
        return state;
    }

    HlsResumeState {
        media_playlist_url: media_playlist_url.to_owned(),
        is_fmp4,
        init_written: false,
        completed_segments: 0,
        total_segments,
        downloaded_bytes: 0,
    }
}

async fn save_resume_state(path: &Path, state: &HlsResumeState) -> Result<(), DownloadErrorClass> {
    let json = serde_json::to_vec(state).map_err(|_| DownloadErrorClass::InvalidPlaylist)?;

    fs::write(path, json)
        .await
        .map_err(|err| map_io_error(&err))
}

async fn fetch_text(
    client: &ScopedClient,
    url: &Url,
    headers: &[(String, String)],
) -> Result<String, DownloadErrorClass> {
    let bytes = fetch_bytes(client, url, headers).await?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn fetch_bytes(
    client: &ScopedClient,
    url: &Url,
    headers: &[(String, String)],
) -> Result<Bytes, DownloadErrorClass> {
    let host = url.host_str().unwrap_or_default();
    let request = FetchRequest {
        url: url.to_string(),
        method: "GET".to_owned(),
        headers: headers.to_vec(),
        ..FetchRequest::default()
    };

    let response = client
        .fetch(request)
        .await
        .map_err(|err| DownloadErrorClass::from_fetch_error(&err, host))?;

    if !response.is_success() {
        let retry_after_ms = parse_retry_after_ms(response.header("retry-after"));

        return Err(DownloadErrorClass::from_status(
            response.status,
            retry_after_ms,
        ));
    }

    Ok(response.body)
}

pub(crate) fn parse_retry_after_ms(header: Option<&str>) -> Option<u64> {
    match RetryAfter::parse(header?)? {
        RetryAfter::Delay(delay) => Some(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX)),
        RetryAfter::At(_) => None,
    }
}

fn map_hls_error(error: HlsError) -> DownloadErrorClass {
    match error {
        HlsError::Encrypted { .. } => DownloadErrorClass::EncryptedHls,
        HlsError::InvalidPlaylist { .. } | HlsError::InvalidUri { .. } => {
            DownloadErrorClass::InvalidPlaylist
        }
        HlsError::Fetch(err) => DownloadErrorClass::from_fetch_error(&err, ""),
        HlsError::HttpStatus {
            code,
            retry_after_ms,
        } => DownloadErrorClass::from_status(code, retry_after_ms),
        HlsError::Io(err) => map_io_error(&err),
    }
}

fn map_io_error(error: &std::io::Error) -> DownloadErrorClass {
    let kind = IoErrorKind::from_io(error);

    if kind == IoErrorKind::StorageFull {
        DownloadErrorClass::DiskFull
    } else {
        DownloadErrorClass::Io { kind }
    }
}

fn parse_u64_attr(attrs: &str, name: &str) -> Option<u64> {
    parse_quoted_or_bare_attr(attrs, name)?.parse().ok()
}

fn parse_resolution_attr(attrs: &str) -> Option<(u32, u32)> {
    let value = parse_quoted_or_bare_attr(attrs, "RESOLUTION")?;
    let (w, h) = value.split_once('x')?;

    Some((w.parse().ok()?, h.parse().ok()?))
}

fn parse_quoted_or_bare_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;

    while !rest.is_empty() {
        let trimmed = rest.trim_start_matches([',', ' ']);

        if trimmed.is_empty() {
            break;
        }

        let Some((key, after_eq)) = trimmed.split_once('=') else {
            break;
        };

        let (value, remaining) = if let Some(after_quote) = after_eq.strip_prefix('"') {
            let end = after_quote.find('"')?;
            (&after_quote[..end], &after_quote[end + 1..])
        } else {
            match after_eq.find(',') {
                Some(idx) => (&after_eq[..idx], &after_eq[idx + 1..]),
                None => (after_eq, ""),
            }
        };

        if key.trim().eq_ignore_ascii_case(name) {
            return Some(value.trim());
        }

        rest = remaining;
    }

    None
}
