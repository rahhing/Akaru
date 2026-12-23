use std::{
    collections::BTreeSet,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use akaru_downloads::{
    DownloadItemMetadata, DownloadState, EnqueueOutcome, EnqueueRequest, Payload,
};
use akaru_servers::{Health, HubKind, MediaKind, PageRequest};

use super::{
    DownloadError,
    server_items::{episode_ref_for_item, prepare_server_item},
};
use crate::{App, media::MediaProfile};

pub struct Plan {
    profile: Weak<MediaProfile>,
    jobs: Vec<EnqueueRequest>,
    limit: usize,
    cap: u64,
    bytes: u64,
    created: Instant,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn episodes(&self) -> impl Iterator<Item = (&DownloadItemMetadata, u64)> {
        self.jobs
            .iter()
            .map(|job| (&job.metadata, size(job).unwrap_or_default()))
    }

    fn add(&mut self, job: EnqueueRequest) -> bool {
        let Some(bytes) = size(&job) else {
            return false;
        };
        if self.jobs.len() >= self.limit || !fits(self.bytes, bytes, self.cap) {
            return false;
        }
        self.bytes += bytes;
        self.jobs.push(job);
        true
    }
}

fn fits(used: u64, next: u64, cap: u64) -> bool {
    next > 0 && used.checked_add(next).is_some_and(|sum| sum <= cap)
}

fn size(job: &EnqueueRequest) -> Option<u64> {
    let Payload::HttpFile(http) = &job.payload else {
        return None;
    };
    if !job.attachments.is_empty() {
        return None;
    }
    http.parts().try_fold(0u64, |sum, part| {
        sum.checked_add(part.source.expected_bytes.filter(|bytes| *bytes > 0)?)
    })
}

fn eligible(kind: MediaKind, played: bool, season: Option<u32>, number: Option<u32>) -> bool {
    kind == MediaKind::Episode && !played && season != Some(0) && number.is_some_and(|n| n > 0)
}

impl App {
    pub async fn plan_trip(&self, count: usize, cap_bytes: u64) -> Result<Plan, DownloadError> {
        if self.is_offline_mode() || !(1..=5).contains(&count) || cap_bytes == 0 {
            return Err(DownloadError::NotDownloadable);
        }
        let (media, profile) = self.media_profile()?;
        let owner = profile.profile.profile().id.clone();
        let cancelled = profile.profile.cancellation();
        let mut plan = Plan {
            profile: Arc::downgrade(&profile),
            jobs: Vec::new(),
            limit: count,
            cap: cap_bytes,
            bytes: 0,
            created: Instant::now(),
        };
        let mut seen: BTreeSet<_> = self
            .downloads
            .list_for_profile(&owner)?
            .into_iter()
            .map(|job| job.global_key)
            .collect();
        profile.restore(&media).await?;
        let mut attempts = 0;
        'servers: for session in profile.sessions() {
            if self.is_offline_mode() || cancelled.is_cancelled() {
                return Err(DownloadError::NotDownloadable);
            }
            let (Some(hubs), Some(browse), Some(_)) = (
                session.source.hubs(),
                session.source.browse(),
                session.source.download_resolve(),
            ) else {
                continue;
            };
            let Ok(rails) = hubs.hubs(None, 12).await else {
                continue;
            };
            // Only the first recommendation for a season may expand it. If
            // its next episode failed measurement or exceeded the cap, a
            // repeated rail must not jump over that episode.
            let mut seasons = BTreeSet::new();
            for anchor in rails
                .iter()
                .filter(|hub| matches!(hub.kind, HubKind::ContinueWatching | HubKind::NextUp))
                .flat_map(|hub| &hub.items)
                .filter(|item| eligible(item.kind, item.played, item.season, item.episode))
                .take(5)
            {
                if self.is_offline_mode() || cancelled.is_cancelled() {
                    return Err(DownloadError::NotDownloadable);
                }
                if let Some(parent) = anchor.parent.as_ref()
                    && !seasons.insert((parent, anchor.season))
                {
                    continue;
                }
                let mut candidates = vec![anchor.clone()];
                if let Some(parent) = &anchor.parent
                    && let Ok(page) = browse
                        .children(
                            parent,
                            PageRequest {
                                offset: 0,
                                limit: 250,
                            },
                        )
                        .await
                {
                    candidates.extend(page.items.into_iter().filter(|item| {
                        item.parent.as_ref() == Some(parent)
                            && item.season == anchor.season
                            && item.episode > anchor.episode
                            && eligible(item.kind, item.played, item.season, item.episode)
                    }));
                    candidates.sort_by_key(|item| item.episode);
                }
                for episode in &candidates {
                    if !seen.insert(format!("{}:{}", session.id, episode.id)) {
                        continue;
                    }
                    if attempts >= 12 {
                        break 'servers;
                    }
                    attempts += 1;
                    if self.is_offline_mode() || cancelled.is_cancelled() {
                        return Err(DownloadError::NotDownloadable);
                    }
                    let Ok(mut request) = prepare_server_item(
                        &profile,
                        &owner,
                        &session,
                        episode,
                        None,
                        Some(episode.key.clone()),
                        episode_ref_for_item(episode),
                        false,
                    )
                    .await
                    else {
                        break;
                    };
                    let Payload::HttpFile(http) = &mut request.payload else {
                        break;
                    };
                    for part in std::iter::once(&mut http.primary).chain(&mut http.additional_parts)
                    {
                        part.source.expected_bytes =
                            self.downloads.server_part_size(&part.source).await;
                        if part.source.expected_bytes.is_none() {
                            break;
                        }
                    }
                    // Do not skip ahead to a later episode when this one cannot fit.
                    if !plan.add(request) {
                        break;
                    }
                    if plan.jobs.len() == count {
                        break 'servers;
                    }
                }
            }
        }
        Ok(plan)
    }

    /// Consumes the exact measured requests instead of resolving a potentially
    /// different version when the user confirms. Never deletes existing files.
    pub fn start_trip(&self, plan: Plan) -> Result<usize, DownloadError> {
        let (_, active) = self.media_profile()?;
        if self.is_offline_mode()
            || plan.created.elapsed() > Duration::from_secs(600)
            || !plan.profile.ptr_eq(&Arc::downgrade(&active))
            || active.profile.cancellation().is_cancelled()
        {
            return Err(DownloadError::NotDownloadable);
        }
        let mut queued = 0;
        for request in plan.jobs {
            if self.is_offline_mode() || active.profile.cancellation().is_cancelled() {
                break;
            }
            match self.downloads.enqueue(request) {
                Ok(EnqueueOutcome::Enqueued(_)) => queued += 1,
                Ok(EnqueueOutcome::Deduplicated { .. }) => {}
                Err(error) if queued == 0 => return Err(error.into()),
                Err(_) => break,
            }
        }
        Ok(queued)
    }

    /// Explicit, bounded checks. Local-only mode must never trigger a probe.
    pub async fn connection_report(&self, check: bool) -> Vec<String> {
        let Ok(owner) = self.tracking() else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        if let Some(profile) = self
            .media
            .as_ref()
            .and_then(|media| media.current_profile())
            .filter(|profile| {
                !profile.profile.cancellation().is_cancelled()
                    && profile.profile.profile().id == *owner.profile_id()
            })
        {
            // A status page must not start a sign-in/restore or mutate session health.
            // One shared deadline keeps a slow server from hiding the other results.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
            let checks = profile.summaries().into_iter().map(|server| {
                let profile = &profile;
                async move {
                    let label = if check
                        && !self.is_offline_mode()
                        && !profile.profile.cancellation().is_cancelled()
                    {
                        if let Ok(session) = profile.session(&server.id) {
                            if tokio::time::Instant::now() >= deadline {
                                "Not checked · time limit reached"
                            } else {
                                let probe_deadline =
                                    tokio::time::Instant::now() + Duration::from_secs(5);
                                let until = deadline.min(probe_deadline);
                                let result =
                                    tokio::time::timeout_at(until, session.source.check_health())
                                        .await;
                                if profile.ensure_current(&session).is_err()
                                    || self.is_offline_mode()
                                {
                                    "Connection changed · check again"
                                } else {
                                    match result {
                                        Ok(Some(Health::Online)) => "Reachable",
                                        Ok(Some(Health::Unauthorized)) => {
                                            "Sign in again in Accounts"
                                        }
                                        Ok(Some(Health::Forbidden)) => {
                                            "Access denied · check permissions"
                                        }
                                        Ok(Some(Health::Connecting)) => "Connecting",
                                        Ok(None) => status(server.status),
                                        Err(_) => timeout_label(probe_deadline, deadline),
                                        _ => "Unreachable · check the server or network",
                                    }
                                }
                            }
                        } else {
                            status(server.status)
                        }
                    } else {
                        status(server.status)
                    };
                    format!("{} · {} · {label}", server.name, server.backend.as_str())
                }
            });
            lines = ordered_checks(checks).await;
            if owner.check_open().is_err()
                || !self
                    .tracking()
                    .is_ok_and(|current| Arc::ptr_eq(&owner, &current))
            {
                return Vec::new();
            }
        }
        if lines.is_empty() {
            lines.push("No server sessions loaded · open Accounts to connect".into());
        }
        let signed_in = owner.anilist_state().ok();
        lines.push(format!(
            "AniList · {}",
            match signed_in {
                Some(crate::AniListAuthState::SignedIn { .. }) => "Signed in · network not checked",
                Some(crate::AniListAuthState::NeedsSignIn { .. }) => "Sign in again in Accounts",
                Some(crate::AniListAuthState::Local) => "Local lists only",
                None => "Sign-in status unavailable",
            }
        ));
        if let Ok(jobs) = self.downloads() {
            let ready = jobs
                .iter()
                .filter(|job| job.state == DownloadState::Completed)
                .filter(|job| {
                    self.local_copy_by_key(&job.global_key).is_some_and(|copy| {
                        copy.primary_path.is_file()
                            && copy.part_paths.iter().all(|path| path.is_file())
                            && copy.part_paths.len() == job.resolved_part_paths.len()
                    })
                })
                .count();
            lines.push(format!(
                "{ready} saved items found on this device · open Saved to browse"
            ));
        }
        if owner.check_open().is_err() {
            return Vec::new();
        }
        lines
    }
}

async fn ordered_checks<F: Future<Output = String>>(
    checks: impl Iterator<Item = F>,
) -> Vec<String> {
    use futures_util::{StreamExt, stream::FuturesUnordered};
    // Fill slots on completion; a slow first server must not delay later checks.
    let mut pending = FuturesUnordered::new();
    let mut rows = Vec::new();
    for (index, check) in checks.enumerate() {
        pending.push(async move { (index, check.await) });
        if pending.len() == 3
            && let Some(row) = pending.next().await
        {
            rows.push(row);
        }
    }
    while let Some(row) = pending.next().await {
        rows.push(row);
    }
    rows.sort_unstable_by_key(|(index, _)| *index);
    rows.into_iter().map(|(_, line)| line).collect()
}

fn timeout_label(probe: tokio::time::Instant, shared: tokio::time::Instant) -> &'static str {
    if shared < probe {
        "Check incomplete · time limit reached"
    } else {
        "Check timed out · try again"
    }
}

fn status(state: crate::ConnectionStatus) -> &'static str {
    use crate::ConnectionStatus::*;
    match state {
        Online => "Last known online",
        Offline => "Last known offline",
        Unauthorized => "Sign in again in Accounts",
        Forbidden => "Access denied · check permissions",
        CredentialsUnavailable => "Unlock credentials or sign in again",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_fill_vacancies_while_first_is_pending_and_restore_order() {
        use futures_util::FutureExt;
        let (release, gate) = tokio::sync::oneshot::channel::<()>();
        let mut gate = Some(gate);
        let completed = std::cell::Cell::new(0);
        let checks = (0..8).map(|i| {
            let wait = gate.take();
            let completed = &completed;
            async move {
                if let Some(wait) = wait {
                    wait.await.unwrap();
                }
                completed.set(completed.get() + 1);
                i.to_string()
            }
        });
        let mut report = Box::pin(ordered_checks(checks));
        assert!(report.as_mut().now_or_never().is_none());
        assert_eq!(completed.get(), 7);
        release.send(()).unwrap();
        assert_eq!(
            report.now_or_never().unwrap(),
            ["0", "1", "2", "3", "4", "5", "6", "7"]
        );
    }
    #[test]
    fn clipped_probe_is_not_reported_as_unreachable() {
        let now = tokio::time::Instant::now();
        let later = now + Duration::from_secs(1);
        assert!(timeout_label(later, now).contains("time limit"));
        assert!(timeout_label(now, later).contains("timed out"));
    }
    #[test]
    fn trip_caps_are_inclusive_without_overflow_or_zero_size() {
        assert!(fits(10, 5, 15));
        assert!(!fits(10, 6, 15));
        assert!(!fits(0, 0, 15));
        assert!(!fits(u64::MAX, 1, u64::MAX));
    }
    #[test]
    fn trip_skips_movies_specials_and_watched_episodes() {
        assert!(eligible(MediaKind::Episode, false, Some(1), Some(2)));
        assert!(!eligible(MediaKind::Episode, true, Some(1), Some(2)));
        assert!(!eligible(MediaKind::Episode, false, Some(0), Some(2)));
        assert!(!eligible(MediaKind::Movie, false, None, None));
    }
}
