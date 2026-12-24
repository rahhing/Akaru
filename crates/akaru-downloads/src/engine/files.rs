use std::{collections::HashSet, path::Path};

use super::{EngineInner, JOBS};
use crate::{
    error::{DownloadErrorClass, IoErrorKind},
    model::{AttachmentKind, DownloadJob, LocalAttachment, LocalCopy, Payload, SourceAuth},
    storage::{hls_state_path, part_temp_path, prune_empty_parents, resolve_relative},
};

pub(super) fn resolve_local_copy(root: &Path, job: &DownloadJob) -> Option<LocalCopy> {
    let primary_rel = job.resolved_primary_path.as_deref()?;
    let primary_path = resolve_relative(root, primary_rel).ok()?;

    if !primary_path.exists() {
        return None;
    }

    let mut part_paths = Vec::new();

    for rel in &job.resolved_part_paths {
        if let Ok(path) = resolve_relative(root, rel)
            && path.exists()
        {
            part_paths.push(path);
        }
    }

    let mut attachments = Vec::new();

    for rel in &job.resolved_attachment_paths {
        if let Ok(path) = resolve_relative(root, rel)
            && path.exists()
        {
            let kind = job
                .attachments
                .iter()
                .find(|att| att.relative_path == *rel)
                .map_or(AttachmentKind::Thumb, |att| att.kind.clone());

            attachments.push(LocalAttachment { kind, path });
        }
    }

    Some(LocalCopy {
        global_key: job.global_key.clone(),
        canonical_title: job.canonical_title.clone(),
        canonical_episode: job.canonical_episode.clone(),
        primary_path,
        part_paths,
        attachments,
        metadata: job.metadata.clone(),
        total_bytes: job
            .progress
            .total_bytes
            .unwrap_or(job.progress.downloaded_bytes),
        completed_at: job.completed_at,
    })
}

pub(super) fn clean_reading_requests(inner: &EngineInner, job: &DownloadJob) {
    if let Payload::FileSet(set) = &job.payload
        && let Some(provider) = inner.credentials.read().as_ref()
    {
        for entry in &set.files {
            if let SourceAuth::PrivateReading { secret, .. } = &entry.source.auth {
                provider.remove_reading_request(secret);
            }
        }
    }
}

fn pictures_others_need(inner: &EngineInner, job: &DownloadJob) -> HashSet<String> {
    let has_shared_pictures = job
        .attachments
        .iter()
        .any(|attachment| attachment.kind.belongs_to_the_folder());

    if !has_shared_pictures {
        return HashSet::new();
    }

    let Ok(read) = inner.store.read() else {
        return HashSet::new();
    };
    let Ok(jobs) = read.open(&JOBS) else {
        return HashSet::new();
    };
    let Ok(rows) = jobs.range(..) else {
        return HashSet::new();
    };

    rows.filter_map(Result::ok)
        .map(|(_, other)| other)
        .filter(|other| other.global_key != job.global_key)
        .flat_map(|other| other.attachments)
        .filter(|attachment| attachment.kind.belongs_to_the_folder())
        .map(|attachment| attachment.relative_path)
        .collect()
}

pub(super) fn delete_job_files(inner: &EngineInner, root: &Path, job: &DownloadJob) {
    let needed = pictures_others_need(inner, job);
    let mut paths_to_delete: HashSet<String> = HashSet::new();

    if let Some(primary) = &job.resolved_primary_path {
        paths_to_delete.insert(primary.clone());
    }

    for rel in &job.resolved_part_paths {
        paths_to_delete.insert(rel.clone());
    }

    for rel in &job.resolved_attachment_paths {
        paths_to_delete.insert(rel.clone());
    }

    match &job.payload {
        Payload::WebVideo(web) => {
            if let Some(file) = web.file()
                && let Ok(target) = resolve_relative(root, &file.relative_path)
            {
                let staging = super::web_video::staging(&target, job);

                if super::web_video::moving(&staging) {
                    paths_to_delete.insert(file.relative_path.clone());
                    paths_to_delete.extend(
                        job.attachments
                            .iter()
                            .map(|attachment| attachment.relative_path.clone()),
                    );
                }

                let _ = std::fs::remove_dir_all(staging);
            }
        }
        Payload::HttpFile(http) => {
            for part in http.parts() {
                paths_to_delete.insert(part.relative_path.clone());
            }
        }
        Payload::InlineFile { relative_path, .. } => {
            paths_to_delete.insert(relative_path.clone());
        }
        Payload::HlsVod(hls) => {
            paths_to_delete.insert(hls.relative_path.clone());
        }
        Payload::TorrentFile(torrent) => {
            paths_to_delete.insert(torrent.relative_path.clone());

            if let Ok(path) = resolve_relative(root, &format!("{}.torrent", torrent.relative_path))
            {
                let _ = std::fs::remove_dir_all(path);
            }
        }
        Payload::FileSet(set) => {
            let dir_rel = set.directory.trim_end_matches('/');

            for entry in &set.files {
                let rel = if dir_rel.is_empty() {
                    entry.relative_path.clone()
                } else {
                    format!("{dir_rel}/{}", entry.relative_path.trim_start_matches('/'))
                };

                paths_to_delete.insert(rel);
            }
        }
    }

    if !matches!(job.payload, Payload::WebVideo(_)) {
        for attachment in &job.attachments {
            paths_to_delete.insert(attachment.relative_path.clone());
        }
    }

    for rel in paths_to_delete.difference(&needed) {
        if let Ok(path) = resolve_relative(root, rel) {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(part_temp_path(&path));
            let _ = std::fs::remove_file(hls_state_path(&path));

            prune_empty_parents(&path, root);
        }
    }

    if let Payload::FileSet(set) = &job.payload
        && let Ok(dir) = resolve_relative(root, set.directory.trim_end_matches('/'))
    {
        let _ = std::fs::remove_dir(&dir);

        prune_empty_parents(&dir, root);
    }
}

pub(super) fn map_io_error(error: &std::io::Error) -> DownloadErrorClass {
    let kind = IoErrorKind::from_io(error);

    if kind == IoErrorKind::StorageFull {
        DownloadErrorClass::DiskFull
    } else {
        DownloadErrorClass::Io { kind }
    }
}
