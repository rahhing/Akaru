use std::path::Path;

use akaru_net::{FetchRequest, ScopedClient};
use md5::Md5;
use sha2::{Digest, Sha256};
use tokio::{
    fs::{self, OpenOptions},
    io::AsyncWriteExt,
};
use url::Url;

use super::{EngineInner, files::map_io_error, worker::WorkerStop};
use crate::{
    error::DownloadErrorClass,
    hls::parse_retry_after_ms,
    model::{Attachment, AttachmentSource, Checksum, HttpSource, SourceAuth},
    storage::{part_temp_path, resolve_relative},
};

pub(super) async fn download_http_with_resume<F>(
    inner: &EngineInner,
    source: &HttpSource,
    target: &Path,
    root: &Path,
    min_free_bytes: u64,
    mut on_progress: F,
) -> Result<u64, WorkerStop>
where
    F: FnMut(u64, Option<u64>, u64),
{
    if target.exists()
        && !part_temp_path(target).exists()
        && let Ok(meta) = fs::metadata(target).await
    {
        let len = meta.len();
        let size_matches = source.expected_bytes.is_none_or(|expected| expected == len);

        if len > 0 && size_matches {
            if let Some(checksum) = &source.checksum {
                verify_checksum(target, checksum).await?;
            }

            on_progress(len, Some(len), 0);

            return Ok(len);
        }
    }

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|err| map_io_error(&err))?;
    }

    let (url, private_headers, client) = match &source.auth {
        SourceAuth::Debrid {
            profile,
            provider,
            torrent,
            file,
        } => {
            let credentials = inner
                .credentials
                .read()
                .clone()
                .ok_or(DownloadErrorClass::MissingSource)?;

            let url = credentials
                .debrid_link(profile, *provider, torrent, file)
                .await?;

            (url, Vec::new(), &inner.client)
        }
        SourceAuth::PrivateReading {
            secret,
            public_only,
        } => {
            let (url, headers) = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.reading_request(secret))
                .ok_or(DownloadErrorClass::MissingSource)?;
            let client = if *public_only {
                &inner.public_client
            } else {
                &inner.client
            };

            (url, headers, client)
        }
        _ => (
            Url::parse(&source.url).map_err(|_| DownloadErrorClass::InvalidUrl)?,
            Vec::new(),
            &inner.client,
        ),
    };
    let host = url.host_str().unwrap_or_default().to_owned();
    let part_path = part_temp_path(target);

    for attempt_reset in 0..2 {
        let mut offset = if attempt_reset == 0 {
            fs::metadata(&part_path).await.map_or(0, |m| m.len())
        } else {
            0
        };
        let mut headers = request_headers(inner, source, &url)?;

        headers.extend(private_headers.iter().cloned());

        if offset > 0 {
            headers.push(("Range".to_owned(), format!("bytes={offset}-")));
        }

        let mut response = client
            .fetch_stream(FetchRequest {
                url: url.to_string(),
                method: "GET".to_owned(),
                headers,
                redirect: if matches!(
                    source.auth,
                    SourceAuth::Opds { .. } | SourceAuth::PrivateReading { .. }
                ) {
                    akaru_net::RedirectMode::Error
                } else {
                    akaru_net::RedirectMode::Follow
                },
                ..FetchRequest::default()
            })
            .await
            .map_err(|err| DownloadErrorClass::from_fetch_error(&err, &host))?;

        if response.status == 416 {
            if let Some(total) = parse_content_range_total(response.header("content-range"))
                && offset > 0
                && total == offset
                && source
                    .expected_bytes
                    .is_none_or(|expected| expected == total)
            {
                if let Some(checksum) = &source.checksum {
                    verify_checksum(&part_path, checksum).await?;
                }

                fs::rename(&part_path, target)
                    .await
                    .map_err(|err| map_io_error(&err))?;
                on_progress(total, Some(total), 0);

                return Ok(total);
            }

            if offset > 0 {
                continue;
            }
        }

        if !response.is_success() {
            let retry_after_ms = parse_retry_after_ms(response.header("retry-after"));

            return Err(DownloadErrorClass::from_status(response.status, retry_after_ms).into());
        }

        if !matches!(response.status, 200 | 206) {
            return Err(DownloadErrorClass::Transport.into());
        }

        let (total_bytes, range_end) = if response.status == 206 {
            let Some((end, total)) = validated_range(
                response.header("content-range"),
                offset,
                response.content_length,
                source.expected_bytes,
            ) else {
                if offset > 0 {
                    continue;
                }
                return Err(DownloadErrorClass::Transport.into());
            };
            (Some(total), Some(end))
        } else {
            offset = 0;
            if let (Some(expected), Some(actual)) = (source.expected_bytes, response.content_length)
                && expected != actual
            {
                return Err(DownloadErrorClass::Transport.into());
            }
            (source.expected_bytes.or(response.content_length), None)
        };

        if let Some(total) = total_bytes {
            let needed = total.saturating_sub(offset).saturating_add(min_free_bytes);

            if let Ok(available) = inner.disk_probe.available_bytes(root)
                && available < needed
            {
                return Err(WorkerStop::disk_full(total.saturating_sub(offset)));
            }
        }

        let mut file = None;
        let mut written = offset;

        on_progress(written, total_bytes, 0);

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| DownloadErrorClass::from_fetch_error(&err, &host))?
        {
            if chunk.is_empty() {
                continue;
            }
            if range_end
                .or(total_bytes)
                .is_some_and(|end| chunk.len() as u64 > end.saturating_sub(written))
            {
                return Err(DownloadErrorClass::Transport.into());
            }
            if let Ok(available) = inner.disk_probe.available_bytes(root)
                && available < (chunk.len() as u64).saturating_add(min_free_bytes)
            {
                let remaining = total_bytes
                    .map(|total| total.saturating_sub(written))
                    .unwrap_or_default()
                    .max(chunk.len() as u64);

                return Err(WorkerStop::disk_full(remaining));
            }

            let output = match &mut file {
                Some(open) => open,
                None => file.insert(
                    OpenOptions::new()
                        .create(true)
                        .write(true)
                        .append(offset > 0)
                        .truncate(offset == 0)
                        .open(&part_path)
                        .await
                        .map_err(|err| map_io_error(&err))?,
                ),
            };

            output
                .write_all(&chunk)
                .await
                .map_err(|err| map_io_error(&err))?;

            let delta = chunk.len() as u64;

            written = written.saturating_add(delta);
            on_progress(written, total_bytes, delta);
        }

        let Some(mut file) = file else {
            return Err(DownloadErrorClass::Transport.into());
        };

        file.flush().await.map_err(|err| map_io_error(&err))?;
        drop(file);

        if total_bytes.is_some_and(|total| written != total) {
            return Err(DownloadErrorClass::Transport.into());
        }

        if let Some(checksum) = &source.checksum
            && let Err(error) = verify_checksum(&part_path, checksum).await
        {
            let _ = fs::remove_file(&part_path).await;

            return Err(error.into());
        }

        fs::rename(&part_path, target)
            .await
            .map_err(|err| map_io_error(&err))?;

        return Ok(written);
    }

    Err(DownloadErrorClass::Transport.into())
}

pub(super) fn request_headers(
    inner: &EngineInner,
    source: &HttpSource,
    url: &Url,
) -> Result<Vec<(String, String)>, DownloadErrorClass> {
    let mut headers = source.headers.clone();

    match &source.auth {
        SourceAuth::Server(server) => {
            let credentials = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.headers(server, url))
                .ok_or_else(|| DownloadErrorClass::CredentialsUnavailable {
                    server: server.clone(),
                })?;

            headers.extend(credentials);
        }
        SourceAuth::Opds { secret, origin } => {
            if url.origin().ascii_serialization() != *origin {
                return Err(DownloadErrorClass::InvalidUrl);
            }

            let credentials = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.opds_headers(secret))
                .ok_or(DownloadErrorClass::MissingSource)?;

            headers.extend(credentials);
        }
        SourceAuth::Anonymous | SourceAuth::Debrid { .. } | SourceAuth::PrivateReading { .. } => {}
    }

    Ok(headers)
}

pub(super) async fn download_attachments(
    inner: &EngineInner,
    client: &ScopedClient,
    attachments: &[Attachment],
    root: &Path,
) -> Vec<String> {
    let mut written = Vec::new();

    for attachment in attachments {
        let Ok(target) = resolve_relative(root, &attachment.relative_path) else {
            continue;
        };

        if attachment.kind.belongs_to_the_folder() && target.is_file() {
            written.push(attachment.relative_path.clone());
            continue;
        }

        if let Some(parent) = target.parent()
            && fs::create_dir_all(parent).await.is_err()
        {
            continue;
        }

        match &attachment.source {
            AttachmentSource::WebSubtitle => continue,
            AttachmentSource::InlineBytes(bytes) => {
                if write_or_remove(&target, bytes).await {
                    written.push(attachment.relative_path.clone());
                }
            }
            AttachmentSource::Http(source) => {
                let Some(headers) = Url::parse(&source.url)
                    .ok()
                    .and_then(|url| request_headers(inner, source, &url).ok())
                else {
                    continue;
                };
                let request = FetchRequest {
                    url: source.url.clone(),
                    method: "GET".to_owned(),
                    headers,
                    ..FetchRequest::default()
                };

                if let Ok(response) = client.fetch(request).await
                    && response.is_success()
                    && write_or_remove(&target, &response.body).await
                {
                    written.push(attachment.relative_path.clone());
                }
            }
        }
    }

    written
}

async fn write_or_remove(target: &Path, bytes: &[u8]) -> bool {
    let is_whole = fs::write(target, bytes).await.is_ok();

    if !is_whole {
        let _ = fs::remove_file(target).await;
    }

    is_whole
}

async fn verify_checksum(path: &Path, checksum: &Checksum) -> Result<(), DownloadErrorClass> {
    let path = path.to_path_buf();
    let checksum = checksum.clone();

    tokio::task::spawn_blocking(move || {
        use std::io::Read;

        let mut file = std::fs::File::open(&path).map_err(|err| map_io_error(&err))?;
        let mut buf = [0_u8; 64 * 1024];

        match checksum {
            Checksum::Sha256(expected) => {
                let mut hasher = Sha256::new();

                loop {
                    let count = file.read(&mut buf).map_err(|err| map_io_error(&err))?;

                    if count == 0 {
                        break;
                    }

                    hasher.update(&buf[..count]);
                }

                let actual = hex_encode(&hasher.finalize());

                if !actual.eq_ignore_ascii_case(&expected) {
                    return Err(DownloadErrorClass::ChecksumMismatch);
                }
            }
            Checksum::Md5(expected) => {
                let mut hasher = Md5::new();

                loop {
                    let count = file.read(&mut buf).map_err(|err| map_io_error(&err))?;

                    if count == 0 {
                        break;
                    }

                    hasher.update(&buf[..count]);
                }

                let actual = hex_encode(&hasher.finalize());

                if !actual.eq_ignore_ascii_case(&expected) {
                    return Err(DownloadErrorClass::ChecksumMismatch);
                }
            }
        }

        Ok(())
    })
    .await
    .map_err(|_| DownloadErrorClass::Transport)?
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);

    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }

    out
}

fn validated_range(
    header: Option<&str>,
    offset: u64,
    content_length: Option<u64>,
    expected: Option<u64>,
) -> Option<(u64, u64)> {
    let value = header?.trim().strip_prefix("bytes ")?;
    let (range, total) = value.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?.checked_add(1)?;
    let total = if total.trim() == "*" {
        expected?
    } else {
        total.trim().parse::<u64>().ok()?
    };
    (start == offset
        && end > start
        && end <= total
        && expected.is_none_or(|size| size == total)
        && content_length.is_none_or(|size| size == end - start))
    .then_some((end, total))
}

fn parse_content_range_total(header: Option<&str>) -> Option<u64> {
    header?.trim().strip_prefix("bytes */")?.trim().parse().ok()
}
