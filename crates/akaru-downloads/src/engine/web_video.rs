use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use akaru_web_video::{Helper, Request, Step, WebVideoError};
use tokio::fs;

use super::{
    EngineInner,
    files::map_io_error,
    progress::{emit_progress, maybe_emit_progress},
    worker::WorkerStop,
};
use crate::{
    AttachmentKind, AttachmentSource, DownloadErrorClass, DownloadJob, EngineSettings, Payload,
    WebVideoPayload, download_tag, resolve_relative,
};

pub(super) fn staging(target: &Path, job: &DownloadJob) -> PathBuf {
    target.with_file_name(format!(".web-{}.part", download_tag(&job.global_key)))
}

pub(super) async fn execute(
    inner: &EngineInner,
    job: &mut DownloadJob,
    web: WebVideoPayload,
    root: &Path,
    settings: &EngineSettings,
    last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    let target =
        resolve_relative(root, &web.relative_path).map_err(|_| DownloadErrorClass::InvalidPath)?;
    let dir = staging(&target, job);

    let file = dir
        .join("video")
        .with_extension(target.extension().ok_or(DownloadErrorClass::InvalidPath)?);
    let subtitles: Vec<_> = job
        .attachments
        .iter()
        .filter_map(|att| {
            if let (
                AttachmentSource::WebSubtitle,
                AttachmentKind::Subtitle {
                    language: Some(lang),
                    codec,
                    ..
                },
            ) = (&att.source, &att.kind)
            {
                Some((lang.clone(), codec.clone(), att.relative_path.clone()))
            } else {
                None
            }
        })
        .collect();
    let required = web
        .bytes
        .unwrap_or(0)
        .saturating_mul(if web.choice.audio.is_some() { 2 } else { 1 })
        .saturating_sub(job.progress.downloaded_bytes);

    if inner
        .disk_probe
        .available_bytes(root)
        .is_ok_and(|space| space < required.saturating_add(settings.min_free_bytes))
    {
        return Err(WorkerStop::disk_full(required));
    }
    if fs::try_exists(&target)
        .await
        .map_err(|e| map_io_error(&e))?
    {
        return Err(DownloadErrorClass::InvalidPath.into());
    }
    fs::create_dir_all(&dir)
        .await
        .map_err(|e| map_io_error(&e))?;

    let bytes = if let Ok(metadata) = fs::metadata(&file).await {
        metadata.len()
    } else {
        let request = Request::Download {
            url: web.url,
            choice: web.choice,
            file: file.clone(),
            subtitles: subtitles.iter().map(|(lang, _, _)| lang.clone()).collect(),
        };
        let result = Helper::default()
            .download(request, |progress| {
                let joining = progress.step == Step::Joining;

                if let Payload::WebVideo(payload) = &mut job.payload {
                    payload.joining = joining;
                }
                job.progress.downloaded_bytes = progress.bytes;
                job.progress.total_bytes = progress.total.or(web.bytes);
                job.progress.speed_bytes_per_sec = progress.speed;
                if joining {
                    emit_progress(inner, job);
                } else {
                    maybe_emit_progress(inner, job, last_emit);
                }
                if inner.disk_probe.available_bytes(root).is_ok_and(|space| {
                    space
                        < settings.min_free_bytes.saturating_add(if joining {
                            progress.bytes
                        } else {
                            0
                        })
                }) {
                    return Err(WebVideoError::DiskFull);
                }
                Ok(())
            })
            .await
            .map_err(|error| match error {
                WebVideoError::DiskFull => WorkerStop::disk_full(required),
                _ => DownloadErrorClass::WebVideo(error).into(),
            })?;
        let actual = fs::metadata(&file)
            .await
            .map_err(|e| map_io_error(&e))?
            .len();

        if actual != result.bytes || actual == 0 {
            return Err(DownloadErrorClass::ChecksumMismatch.into());
        }
        actual
    };

    for (lang, codec, relative) in subtitles {
        let path =
            resolve_relative(root, &relative).map_err(|_| DownloadErrorClass::InvalidPath)?;
        let sub = file.with_extension(format!(
            "{}.{}",
            crate::sanitize_component(&lang, 24),
            crate::normalize_extension(&codec)
        ));

        if fs::try_exists(&sub).await.unwrap_or(false) {
            fs::rename(sub, path).await.map_err(|e| map_io_error(&e))?;
        }
    }

    job.resolved_attachment_paths =
        super::http_transfer::download_attachments(inner, &job.attachments, root).await;
    fs::rename(file, &target)
        .await
        .map_err(|e| map_io_error(&e))?;

    let _ = fs::remove_dir_all(dir).await;

    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);
    job.resolved_primary_path = Some(web.relative_path);
    Ok(())
}
