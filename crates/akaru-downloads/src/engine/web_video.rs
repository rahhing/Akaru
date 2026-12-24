use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    time::Instant,
};

use akaru_web_video::{Helper, Request, Step, WebLink, WebPick, WebVideoError, WebVideoFound};
use tokio::fs;

use super::{
    EngineInner,
    files::map_io_error,
    http_transfer::download_attachments,
    progress::{emit_progress, maybe_emit_progress},
    settle_web_video,
    worker::WorkerStop,
};
use crate::{
    AttachmentKind, AttachmentSource, DownloadEngineError, DownloadErrorClass, DownloadJob,
    EngineSettings, Payload, WebVideoDetails, WebVideoFile, WebVideoPayload, WebVideoPlan,
    download_tag, resolve_relative,
};

const MOVING: &str = "moving";

struct Piece {
    staged: PathBuf,
    place: PathBuf,
    relative_path: String,
}

pub(super) fn staging(target: &Path, job: &DownloadJob) -> PathBuf {
    target.with_file_name(format!(".web-{}.part", download_tag(&job.global_key)))
}

pub(super) fn moving(staging: &Path) -> bool {
    staging.join(MOVING).exists()
}

fn publish(staging: &Path, video: &Piece, sidecars: Vec<Piece>) -> io::Result<Vec<String>> {
    let again = moving(staging);
    let placed = |piece: &Piece| match std::fs::rename(&piece.staged, &piece.place) {
        Err(_) if again && piece.place.exists() => Ok(()),
        moved => moved,
    };

    File::create(staging.join(MOVING))?;

    let sidecars = sidecars
        .into_iter()
        .filter(|piece| placed(piece).is_ok())
        .map(|piece| piece.relative_path)
        .collect();

    placed(video)?;

    let _ = std::fs::remove_dir_all(staging);

    Ok(sidecars)
}

async fn settle(
    inner: &EngineInner,
    job: &mut DownloadJob,
    url: &WebLink,
    height: u32,
) -> Result<WebVideoFile, DownloadErrorClass> {
    let refused = DownloadErrorClass::WebVideo;

    let video = match Helper::default().look_up(url).await.map_err(refused)? {
        WebVideoFound::Video(video) if video.live => {
            return Err(refused(WebVideoError::LiveOnly));
        }
        WebVideoFound::Video(video) => video,
        WebVideoFound::List(_) => return Err(refused(WebVideoError::Unsupported)),
    };
    let quality = video.picked(&WebPick::UpTo(height)).map_err(refused)?;

    let details = WebVideoDetails::of(&video, quality);
    let file = details.file.clone();

    *job =
        settle_web_video(&inner.store, &job.global_key, details).map_err(|error| match error {
            DownloadEngineError::PathInUse => DownloadErrorClass::InvalidPath,
            _ => refused(WebVideoError::Disk),
        })?;
    emit_progress(inner, job);

    Ok(file)
}

pub(super) async fn execute(
    inner: &EngineInner,
    job: &mut DownloadJob,
    web: WebVideoPayload,
    root: &Path,
    settings: &EngineSettings,
    last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    let planned = match web.plan {
        WebVideoPlan::File(file) => file,
        WebVideoPlan::UpTo(height) => settle(inner, job, &web.url, height).await?,
    };
    let target = resolve_relative(root, &planned.relative_path)
        .map_err(|_| DownloadErrorClass::InvalidPath)?;
    let dir = staging(&target, job);

    let file = dir
        .join("video")
        .with_extension(target.extension().ok_or(DownloadErrorClass::InvalidPath)?);
    let required = planned
        .bytes
        .unwrap_or(0)
        .saturating_mul(if planned.choice.audio.is_some() { 2 } else { 1 })
        .saturating_sub(job.progress.downloaded_bytes);

    if inner
        .disk_probe
        .available_bytes(root)
        .is_ok_and(|space| space < required.saturating_add(settings.min_free_bytes))
    {
        return Err(WorkerStop::disk_full(required));
    }
    fs::create_dir_all(&dir)
        .await
        .map_err(|e| map_io_error(&e))?;

    let again = moving(&dir);

    let bytes = if let Ok(metadata) = fs::metadata(&file).await {
        metadata.len()
    } else if again && let Ok(metadata) = fs::metadata(&target).await {
        metadata.len()
    } else {
        let mut lacking = required;
        let request = Request::Download {
            url: web.url,
            choice: planned.choice,
            file: file.clone(),
            subtitles: job
                .attachments
                .iter()
                .filter_map(|att| match &att.kind {
                    AttachmentKind::Subtitle { language, .. } => language.clone(),
                    _ => None,
                })
                .collect(),
        };

        let result = Helper::default()
            .download(request, |progress| {
                let joining = progress.step == Step::Joining;

                lacking = if joining { progress.bytes } else { required };
                if let Payload::WebVideo(payload) = &mut job.payload {
                    payload.joining = joining;
                }
                job.progress.downloaded_bytes = progress.bytes;
                job.progress.total_bytes = progress.total.or(planned.bytes);
                job.progress.speed_bytes_per_sec = progress.speed;
                if joining {
                    emit_progress(inner, job);
                } else {
                    maybe_emit_progress(inner, job, last_emit);
                }

                let kept_free = settings.min_free_bytes.saturating_add(if joining {
                    progress.bytes
                } else {
                    0
                });

                if inner
                    .disk_probe
                    .available_bytes(root)
                    .is_ok_and(|space| space < kept_free)
                {
                    return Err(WebVideoError::DiskFull);
                }
                Ok(())
            })
            .await
            .map_err(|error| match error {
                WebVideoError::DiskFull => WorkerStop::disk_full(lacking),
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

    let fetched = download_attachments(inner, &inner.public_client, &job.attachments, &dir).await;
    let mut sidecars = Vec::new();

    for attachment in &job.attachments {
        let relative = &attachment.relative_path;
        let staged = match (&attachment.source, &attachment.kind) {
            (
                AttachmentSource::WebSubtitle,
                AttachmentKind::Subtitle {
                    language: Some(lang),
                    codec,
                    ..
                },
            ) => file.with_extension(format!(
                "{}.{}",
                crate::sanitize_component(lang, 24),
                crate::normalize_extension(codec)
            )),
            _ if again || fetched.contains(relative) => {
                resolve_relative(&dir, relative).map_err(|_| DownloadErrorClass::InvalidPath)?
            }
            _ => continue,
        };

        sidecars.push(Piece {
            staged,
            place: resolve_relative(root, relative).map_err(|_| DownloadErrorClass::InvalidPath)?,
            relative_path: relative.clone(),
        });
    }

    let video = Piece {
        staged: file,
        place: target,
        relative_path: planned.relative_path,
    };

    job.resolved_attachment_paths =
        publish(&dir, &video, sidecars).map_err(|error| map_io_error(&error))?;
    job.resolved_primary_path = Some(video.relative_path);
    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{MOVING, Piece, publish};

    fn piece(root: &std::path::Path, name: &str) -> Piece {
        Piece {
            staged: root.join("staging").join(name),
            place: root.join(name),
            relative_path: name.to_owned(),
        }
    }

    #[test]
    fn a_finished_video_moves_with_its_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let staging = root.join("staging");

        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("clip.mp4"), "video").unwrap();
        fs::write(staging.join("clip.en.vtt"), "text").unwrap();
        fs::write(root.join("clip.poster.jpg"), "from an earlier download").unwrap();

        let sidecars = vec![piece(root, "clip.en.vtt"), piece(root, "clip.poster.jpg")];
        let moved = publish(&staging, &piece(root, "clip.mp4"), sidecars).unwrap();

        assert_eq!(moved, ["clip.en.vtt"]);
        assert_eq!(fs::read(root.join("clip.mp4")).unwrap(), b"video");
        assert!(!staging.exists());
    }

    #[test]
    fn an_interrupted_move_is_finished_the_next_time() {
        for video_moved in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let staging = root.join("staging");

            let video = if video_moved { root } else { &staging };

            fs::create_dir(&staging).unwrap();
            fs::write(staging.join(MOVING), "").unwrap();
            fs::write(video.join("clip.mp4"), "video").unwrap();
            fs::write(root.join("clip.en.vtt"), "text").unwrap();

            let sidecars = vec![piece(root, "clip.en.vtt"), piece(root, "clip.poster.jpg")];
            let moved = publish(&staging, &piece(root, "clip.mp4"), sidecars).unwrap();

            assert_eq!(moved, ["clip.en.vtt"]);
            assert_eq!(fs::read(root.join("clip.mp4")).unwrap(), b"video");
            assert!(!staging.exists());
        }
    }

    #[test]
    fn a_missing_video_is_not_taken_for_a_moved_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let staging = root.join("staging");

        fs::create_dir(&staging).unwrap();
        fs::write(root.join("clip.mp4"), "from an earlier download").unwrap();

        assert!(publish(&staging, &piece(root, "clip.mp4"), Vec::new()).is_err());
    }
}
