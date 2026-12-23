use std::collections::HashMap;

use akaru_core::records::CoreRecords;
use akaru_store::Store;
use akaru_types::{EpisodeRef, ServerBackend, TitleKey};

use super::{JOBS, META, META_KEY, OWNERS, SYNC_RULE_LINKS, SYNC_RULES, now_timestamp};
use crate::{
    error::{DownloadEngineError, DownloadErrorClass},
    model::{
        DownloadItemMetadata, DownloadJob, DownloadMediaKind, DownloadOwnerRecord,
        DownloadProgress, DownloadState, HttpFilePayload, HttpSource, Payload, SourceAuth,
        SourceKind, SyncRuleLink, SyncRuleRecord,
    },
    storage::download_tag,
};

pub(super) fn reconcile_satra2_records(store: &Store) -> Result<(), DownloadEngineError> {
    let core = CoreRecords::new(store)?;
    let legacy_downloads = core.downloads()?;
    let legacy_owners = core.download_owners()?;
    let legacy_rules = core.sync_rules()?;
    let legacy_links = core.sync_rule_downloads()?;

    if legacy_downloads.is_empty()
        && legacy_owners.is_empty()
        && legacy_rules.is_empty()
        && legacy_links.is_empty()
    {
        return Ok(());
    }

    let write = store.write()?;
    let mut jobs = write.open(&JOBS)?;
    let mut owners = write.open(&OWNERS)?;
    let mut rules = write.open(&SYNC_RULES)?;
    let mut links = write.open(&SYNC_RULE_LINKS)?;
    let mut meta_table = write.open(&META)?;

    let mut meta = meta_table.get(META_KEY)?.unwrap_or_default();
    let mut owner_backend = HashMap::new();

    for owner in legacy_owners {
        owner_backend.insert(owner.global_key.clone(), owner.backend);

        let key = (owner.profile_id.as_str(), owner.global_key.as_str());

        if owners.get(key)?.is_none() {
            owners.insert(
                key,
                &DownloadOwnerRecord {
                    profile_id: owner.profile_id.clone(),
                    global_key: owner.global_key.clone(),
                    created_at: owner.created_at,
                },
            )?;
        }
    }

    for legacy in legacy_downloads {
        if jobs.get(legacy.global_key.as_str())?.is_some() {
            continue;
        }

        let backend = owner_backend
            .get(&legacy.global_key)
            .copied()
            .flatten()
            .unwrap_or(ServerBackend::Jellyfin);
        let state = match legacy.status {
            3 => DownloadState::Completed,
            2 => DownloadState::Paused,
            4..=6 => DownloadState::Failed {
                error: DownloadErrorClass::Transport,
                attempts: legacy.retry_count,
                next_retry_at: None,
            },
            _ => DownloadState::Queued,
        };
        let media_kind = match legacy.media_type.as_str() {
            "movie" => DownloadMediaKind::Movie,
            "episode" => DownloadMediaKind::Episode,
            _ => DownloadMediaKind::Other,
        };
        let additional_parts: Vec<String> =
            legacy.additional_part_paths.into_iter().flatten().collect();
        let primary_path = legacy.video_file_path.clone().unwrap_or_default();
        let part_payloads = additional_parts
            .iter()
            .map(|path| crate::model::HttpPartPayload {
                source: HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: String::new(),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                relative_path: path.clone(),
                duration_ms: None,
                offset_ms: 0,
            })
            .collect();
        let mut resolved_attachments = Vec::new();

        if let Some(thumb) = &legacy.thumb_path {
            resolved_attachments.push(thumb.clone());
        }

        let job = DownloadJob {
            global_key: legacy.global_key.clone(),
            canonical_title: Some(TitleKey::Server {
                server: legacy.server_id.clone(),
                item: legacy.rating_key.clone(),
            }),
            canonical_episode: if media_kind == DownloadMediaKind::Movie {
                Some(EpisodeRef::Movie)
            } else if legacy.media_index > 0 {
                Some(EpisodeRef::Main {
                    number: legacy.media_index,
                })
            } else {
                None
            },
            md5_tag: legacy
                .md5_tag
                .unwrap_or_else(|| download_tag(&legacy.global_key)),
            source: SourceKind::MediaServer {
                server_id: legacy.server_id.clone(),
                backend,
                server_name: backend.as_str().to_owned(),
            },
            metadata: DownloadItemMetadata {
                title: legacy
                    .library_title
                    .clone()
                    .unwrap_or_else(|| legacy.rating_key.to_string()),
                series_title: None,
                media_kind,
                season: None,
                episode: (legacy.media_index > 0).then_some(legacy.media_index),
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: Some(legacy.server_id),
                server_item_id: Some(legacy.rating_key),
                library_id: legacy.library_id,
                library_title: legacy.library_title,
                media_source_id: legacy.media_source_id,
                quality_label: None,
            },
            payload: Payload::HttpFile(HttpFilePayload {
                primary: crate::model::HttpPartPayload {
                    source: HttpSource {
                        auth: SourceAuth::Anonymous,
                        url: String::new(),
                        headers: Vec::new(),
                        expected_bytes: legacy.total_bytes,
                        checksum: None,
                    },
                    relative_path: primary_path,
                    duration_ms: None,
                    offset_ms: 0,
                },
                additional_parts: part_payloads,
            }),
            attachments: Vec::new(),
            state,
            progress: DownloadProgress {
                downloaded_bytes: legacy.downloaded_bytes,
                total_bytes: legacy.total_bytes,
                completed_units: u32::from(legacy.status == 3),
                total_units: Some(1 + u32::try_from(additional_parts.len()).unwrap_or(0)),
                speed_bytes_per_sec: 0,
            },
            resolved_primary_path: legacy.video_file_path,
            resolved_part_paths: additional_parts,
            resolved_attachment_paths: resolved_attachments,
            created_at: legacy.downloaded_at.unwrap_or_else(now_timestamp),
            updated_at: legacy.downloaded_at.unwrap_or_else(now_timestamp),
            completed_at: legacy.downloaded_at,
            is_legacy_bridge: true,
        };

        jobs.insert(job.global_key.as_str(), &job)?;
    }

    for rule in legacy_rules {
        let Some(profile_id) = rule.profile_id else {
            continue;
        };
        let key = (profile_id.as_str(), rule.id);

        if rules.get(key)?.is_some() {
            continue;
        }

        meta.next_rule_id = meta.next_rule_id.max(rule.id.saturating_add(1));

        let record = SyncRuleRecord {
            id: rule.id,
            profile_id: profile_id.clone(),
            title_key: TitleKey::Server {
                server: rule.server_id.clone(),
                item: rule.rating_key.clone(),
            },
            title_name: format!("Item {}", rule.rating_key),
            server_id: rule.server_id,
            rating_key: rule.rating_key,
            global_key: rule.global_key,
            target_type: rule.target_type,
            episode_count: rule.episode_count,
            enabled: rule.enabled,
            download_filter: rule.download_filter,
            include_specials: rule.include_specials,
            created_at: rule.created_at,
            last_executed_at: rule.last_executed_at,
            is_legacy_bridge: true,
        };

        rules.insert(key, &record)?;
    }

    for link in legacy_links {
        let key = (
            link.sync_rule_id,
            link.profile_id.as_str(),
            link.download_global_key.as_str(),
        );

        if links.get(key)?.is_none() {
            links.insert(
                key,
                &SyncRuleLink {
                    sync_rule_id: link.sync_rule_id,
                    profile_id: link.profile_id.clone(),
                    download_global_key: link.download_global_key.clone(),
                },
            )?;
        }
    }

    meta_table.insert(META_KEY, &meta)?;
    drop(meta_table);
    drop(links);
    drop(rules);
    drop(owners);
    drop(jobs);
    write.commit()?;

    Ok(())
}
