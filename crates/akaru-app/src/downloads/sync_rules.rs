use akaru_core::records::{DownloadFilter, SyncTarget};
use akaru_downloads::SyncRuleRecord;
use akaru_servers::{Item, MediaKind, PageRequest, ServerSession};
use akaru_types::Timestamp;

use super::{
    model::{DownloadError, SyncRulesReport},
    server_items::{collect_children_episodes, enqueue_server_single_item, episode_ref_for_item},
};
use crate::App;

impl App {
    pub fn sync_rules(&self) -> Result<Vec<SyncRuleRecord>, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.list_sync_rules(&profile.id)?)
    }

    pub fn upsert_sync_rule(
        &self,
        mut rule: SyncRuleRecord,
    ) -> Result<SyncRuleRecord, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        rule.profile_id = profile.id;

        Ok(self.downloads.upsert_sync_rule(rule)?)
    }

    pub fn delete_sync_rule(&self, rule_id: u64) -> Result<(), DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        Ok(self.downloads.delete_sync_rule(&profile.id, rule_id)?)
    }

    pub async fn evaluate_sync_rules(&self) -> Result<SyncRulesReport, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let rules = self.downloads.list_sync_rules(&profile.id)?;
        let mut report = SyncRulesReport::default();

        if rules.is_empty() || self.is_offline_mode() {
            return Ok(report);
        }

        let Ok((media, media_profile)) = self.media_profile() else {
            return Ok(report);
        };

        media_profile.restore(&media).await?;

        for mut rule in rules {
            if !rule.enabled {
                continue;
            }

            report.evaluated += 1;

            let Ok(session) = media_profile.session(&rule.server_id) else {
                continue;
            };
            let Ok(episodes) = collect_rule_episodes(&session, &rule).await else {
                continue;
            };
            let mut filtered: Vec<_> = episodes
                .into_iter()
                .filter(|item| rule.include_specials || item.season != Some(0))
                .collect();

            filtered.sort_by_key(|item| (item.season.unwrap_or(1), item.episode.unwrap_or(0)));

            let desired: Vec<&Item> = match rule.download_filter {
                DownloadFilter::Unwatched => {
                    let iter = filtered.iter().filter(|item| !item.played);

                    if rule.episode_count > 0 {
                        iter.take(rule.episode_count as usize).collect()
                    } else {
                        iter.collect()
                    }
                }
                DownloadFilter::All => {
                    if rule.episode_count > 0 {
                        filtered.iter().take(rule.episode_count as usize).collect()
                    } else {
                        filtered.iter().collect()
                    }
                }
            };
            let desired_keys: Vec<String> = desired
                .iter()
                .map(|item| format!("{}:{}", rule.server_id, item.id))
                .collect();

            for item in desired {
                let global_key = format!("{}:{}", rule.server_id, item.id);

                if self.downloads.get(&global_key)?.is_none()
                    && enqueue_server_single_item(
                        &self.downloads,
                        &media_profile,
                        &profile.id,
                        &session,
                        &item.id,
                        None,
                        Some(item.key.clone()),
                        episode_ref_for_item(item),
                    )
                    .await
                    .is_ok()
                {
                    let _ =
                        self.downloads
                            .link_sync_rule_download(rule.id, &profile.id, &global_key);

                    report.enqueued += 1;
                }
            }

            if rule.download_filter == DownloadFilter::Unwatched {
                let linked = self.downloads.sync_rule_downloads(rule.id, &profile.id)?;

                for key in linked {
                    if !desired_keys.contains(&key) {
                        let _ =
                            self.downloads
                                .unlink_sync_rule_download(rule.id, &profile.id, &key);

                        if self.downloads.remove_for_profile(&profile.id, &key)? {
                            report.removed += 1;
                        }
                    }
                }
            }

            rule.last_executed_at = Some(now_timestamp());

            let _ = self.downloads.upsert_sync_rule(rule);
        }

        Ok(report)
    }
}

async fn collect_rule_episodes(
    session: &ServerSession,
    rule: &SyncRuleRecord,
) -> Result<Vec<Item>, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let kind = match rule.target_type {
        SyncTarget::Show => MediaKind::Series,
        SyncTarget::Season => MediaKind::Season,
        SyncTarget::Collection | SyncTarget::Playlist => {
            let page = browse
                .playlist_items(
                    &rule.rating_key,
                    PageRequest {
                        offset: 0,
                        limit: 500,
                    },
                )
                .await?;

            return Ok(page.items);
        }
    };

    collect_children_episodes(browse, &rule.rating_key, kind).await
}

fn now_timestamp() -> Timestamp {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    Timestamp::from_unix_millis(millis)
}
