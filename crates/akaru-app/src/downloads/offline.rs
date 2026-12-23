use akaru_downloads::{NewOfflineOp, OfflineOpAction, OfflineOpScope};
use akaru_servers::{PlayMethod, PlaybackState, PlaybackUpdate, ServerSession};
use akaru_types::{ServerBackend, ServerId, ServerItemId, Timestamp, TitleKey};
use time::OffsetDateTime;
use uuid::Uuid;

use super::model::{DownloadError, SyncReport};
use crate::App;

impl App {
    pub async fn sync_now(&self) -> Result<SyncReport, DownloadError> {
        let _sync = match &self.media {
            Some(media) => Some(media.offline_sync.lock().await),
            None => None,
        };
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let pending = self.downloads.pending_offline_ops(Some(&profile.id))?;
        let mut report = SyncReport::default();

        if !pending.is_empty()
            && !self.is_offline_mode()
            && let Ok((media, media_profile)) = self.media_profile()
        {
            if pending
                .iter()
                .filter_map(|op| op.server_id.as_ref())
                .any(|id| media_profile.session(id).is_err())
            {
                let _ = media_profile.restore_saved(&media).await;
            }

            let mut resolved_revisions = Vec::new();

            for op in pending {
                let (Some(server_id), Some(item_id)) = (&op.server_id, &op.server_item_id) else {
                    resolved_revisions.push(op.revision);
                    continue;
                };

                let Ok(session) = media_profile.session(server_id) else {
                    report.failed_ops += 1;
                    continue;
                };

                if let Some(browse) = session.source.browse()
                    && let Ok(Some(remote_item)) = browse.item(item_id).await
                    && let Some(remote_ts) = remote_item
                        .last_played
                        .as_deref()
                        .and_then(parse_server_timestamp)
                    && remote_ts >= op.occurred_at
                {
                    report.skipped_stale_ops += 1;
                    resolved_revisions.push(op.revision);
                    continue;
                }

                match replay_op_to_server(&session, item_id, &op.action, op.occurred_at).await {
                    Ok(()) => {
                        report.replayed_ops += 1;
                        resolved_revisions.push(op.revision);
                    }
                    Err(_) => {
                        report.failed_ops += 1;
                    }
                }
            }

            self.downloads.remove_offline_ops(&resolved_revisions)?;
        }

        if let Ok(tracking) = self.tracking() {
            tracking.wake_trackers();
        }

        if !self.is_offline_mode() {
            report.rules = self.evaluate_sync_rules().await.unwrap_or_default();
        }

        Ok(report)
    }

    pub fn record_offline_progress_event(
        &self,
        item: TitleKey,
        server_id: Option<ServerId>,
        server_item_id: Option<ServerItemId>,
        scope: OfflineOpScope,
        action: OfflineOpAction,
        occurred_at: Timestamp,
    ) -> Result<(), DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        self.downloads.record_offline_op(NewOfflineOp {
            profile_id: profile.id,
            item,
            server_id,
            server_item_id,
            scope,
            action,
            occurred_at,
        })?;

        Ok(())
    }
}

async fn replay_op_to_server(
    session: &ServerSession,
    item_id: &ServerItemId,
    action: &OfflineOpAction,
    recorded_at: Timestamp,
) -> Result<(), DownloadError> {
    let backend = session.source.profile().backend;

    match action {
        OfflineOpAction::Watched | OfflineOpAction::Unwatched => {
            let watch = session
                .source
                .watch_state()
                .ok_or(DownloadError::NotDownloadable)?;

            watch
                .set_watched(item_id, matches!(action, OfflineOpAction::Watched))
                .await?;
        }
        OfflineOpAction::Progress {
            position_ms,
            duration_ms,
        }
        | OfflineOpAction::Completed {
            position_ms,
            duration_ms,
        } => {
            let position = std::time::Duration::from_millis(*position_ms);
            let duration = duration_ms.map(std::time::Duration::from_millis);

            if backend == ServerBackend::Plex {
                let report = session
                    .source
                    .playback_report()
                    .ok_or(DownloadError::NotDownloadable)?;
                let completed = matches!(action, OfflineOpAction::Completed { .. });
                let mut update = PlaybackUpdate::new(item_id.clone(), PlaybackState::Stopped);

                update.position = if completed {
                    duration.unwrap_or(position)
                } else {
                    position
                };
                update.duration = duration;
                update.play_session = Some(Uuid::new_v4().to_string());
                if !completed
                    && !position.is_zero()
                    && duration.is_none_or(|total| position < total)
                {
                    update.state = PlaybackState::Started;

                    let _ = report.report(&update).await;

                    update.state = PlaybackState::Stopped;
                }
                report.report_offline(&update, recorded_at).await?;

                if completed {
                    session
                        .source
                        .watch_state()
                        .ok_or(DownloadError::NotDownloadable)?
                        .set_watched(item_id, true)
                        .await?;
                }
            } else {
                let report = session
                    .source
                    .playback_report()
                    .ok_or(DownloadError::NotDownloadable)?;
                let mut start = PlaybackUpdate::new(item_id.clone(), PlaybackState::Started);

                start.position = position;
                start.duration = duration;
                start.method = PlayMethod::DirectPlay;
                report.report(&start).await?;

                let mut stop = PlaybackUpdate::new(item_id.clone(), PlaybackState::Stopped);

                stop.position = position;
                stop.duration = duration;
                stop.method = PlayMethod::DirectPlay;
                report.report(&stop).await?;
            }
        }
    }

    Ok(())
}

fn parse_server_timestamp(raw: &str) -> Option<Timestamp> {
    let trimmed = raw.trim();

    if let Ok(epoch) = trimmed.parse::<i64>() {
        let millis = if epoch < 10_000_000_000 {
            epoch.saturating_mul(1000)
        } else {
            epoch
        };

        return Some(Timestamp::from_unix_millis(millis));
    }

    let dt = OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc3339).ok()?;
    let millis = i64::try_from(dt.unix_timestamp_nanos() / 1_000_000).ok()?;

    Some(Timestamp::from_unix_millis(millis))
}
