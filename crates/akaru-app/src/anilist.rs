use std::{sync::Arc, time::Duration};

use akaru_anilist::{AniList, Availability, RefreshReason};
pub use akaru_anilist::{
    AuthError as AniListAuthError, AuthState as AniListAuthState, EntryPatch as AniListEntryPatch,
    ImplicitGrant as AniListGrant, LOOPBACK_PATH as ANILIST_LOOPBACK_PATH,
    LOOPBACK_PORT as ANILIST_LOOPBACK_PORT, LOOPBACK_URL as ANILIST_LOOPBACK_URL,
    ListCardMedia as AniListCardMedia, ListDate as AniListDate, ListEntry as AniListEntry,
    ListKey as AniListKey, ListMedia as AniListMedia, ListScope as AniListScope,
    ListStatus as AniListStatus, MediaFormat as AniListFormat, MediaKind as AniListKind,
    MediaSeason as AniListSeason, MediaStatus as AniListReleaseStatus,
    OperationId as AniListOperationId, PlaybackOutcome as AniListPlaybackOutcome,
    RateLimit as AniListRateLimit, RequestError as AniListRequestError, RewatchMode,
    WatchThreshold, discover_document as anilist_discover_document,
    rate_limit_status as anilist_rate_limit_status,
};
use tokio::time::Instant;

use crate::{
    Timestamp, View,
    tracking::{TrackingError, TrackingProfile, update_view},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(600);
const ERROR_INTERVAL: Duration = Duration::from_secs(30);

impl TrackingProfile {
    pub fn anilist_state(&self) -> Result<AniListAuthState, TrackingError> {
        Ok(self.anilist()?.auth_state())
    }

    pub fn anilist_login(&self) -> Result<AniListGrant, TrackingError> {
        Ok(self.settings()?.anilist_auth().implicit_grant()?)
    }

    pub fn anilist_pin_url(&self) -> Result<url::Url, TrackingError> {
        Ok(self.settings()?.anilist_auth().pin_url()?)
    }

    pub async fn anilist_complete(
        &self,
        grant: &AniListGrant,
        callback: &str,
    ) -> Result<(), TrackingError> {
        let anilist = self.anilist()?;

        anilist.finish_implicit(grant, callback).await?;
        self.anilist_changed(&anilist);

        Ok(())
    }

    pub async fn anilist_sign_in_with_pin(&self, pin: &str) -> Result<(), TrackingError> {
        let anilist = self.anilist()?;

        anilist.sign_in_with_pin(pin).await?;
        self.anilist_changed(&anilist);

        Ok(())
    }

    pub async fn anilist_sign_out(&self) -> Result<(), TrackingError> {
        let anilist = self.anilist()?;

        anilist.sign_out().await?;
        self.anilist_changed(&anilist);

        Ok(())
    }

    pub fn anilist_active_scope(&self) -> Result<AniListScope, TrackingError> {
        Ok(active_scope(self.anilist()?.as_ref()))
    }

    pub fn anilist_list(
        &self,
        scope: AniListScope,
        kind: AniListKind,
    ) -> Result<View<AniListEntry>, TrackingError> {
        let anilist = self.anilist()?;
        let mut lists = self.anilist_lists.lock();

        if let Some((_, _, view)) = lists.iter().find(|(s, k, _)| *s == scope && *k == kind) {
            return Ok(view.clone());
        }

        let snapshot = anilist.snapshot(scope, kind)?;
        let view = View::new(self.scope.child(), snapshot.entries);

        lists.push((scope, kind, view.clone()));
        self.anilist_wake.notify_one();

        Ok(view)
    }

    pub async fn anilist_card_media(
        &self,
        ids: &[crate::AniListId],
        kind: AniListKind,
    ) -> Result<Vec<AniListCardMedia>, TrackingError> {
        Ok(self.anilist()?.list_card_media(ids, kind).await?)
    }

    pub fn anilist_edit(
        &self,
        scope: AniListScope,
        key: AniListKey,
        patch: AniListEntryPatch,
    ) -> Result<Option<AniListOperationId>, TrackingError> {
        let anilist = self.anilist()?;
        let id = anilist.stage_edit(scope, key, patch, Timestamp::now())?;

        self.anilist_changed(&anilist);

        Ok(id)
    }

    pub fn anilist_delete(
        &self,
        scope: AniListScope,
        key: AniListKey,
    ) -> Result<Option<AniListOperationId>, TrackingError> {
        let anilist = self.anilist()?;
        let id = anilist.stage_delete(scope, key, Timestamp::now())?;

        self.anilist_changed(&anilist);

        Ok(id)
    }

    pub fn anilist_push_local(
        &self,
        kind: AniListKind,
    ) -> Result<Vec<AniListOperationId>, TrackingError> {
        let anilist = self.anilist()?;
        let ids = anilist.stage_local_push(kind)?;

        self.anilist_changed(&anilist);

        Ok(ids)
    }

    pub(crate) fn anilist_changed(&self, anilist: &AniList) {
        self.publish_anilist(anilist);
        self.anilist_wake.notify_one();
    }

    pub(crate) fn publish_anilist(&self, anilist: &AniList) {
        for (scope, kind, view) in &*self.anilist_lists.lock() {
            match anilist.snapshot(*scope, *kind) {
                Ok(snapshot) => update_view(view, snapshot.entries),
                Err(akaru_anilist::Error::NoAccount) => update_view(view, Vec::new()),
                Err(_) => {}
            }
        }
    }

    pub(crate) async fn maintain_anilist(profile: Arc<Self>) {
        loop {
            let next = match profile.anilist() {
                Ok(anilist) => profile.anilist_cycle(&anilist).await,
                Err(_) => Instant::now() + ERROR_INTERVAL,
            };

            let pause = next.saturating_duration_since(Instant::now());

            tokio::select! {
                () = profile.device.pause_between_refreshes(pause) => {},
                () = profile.anilist_wake.notified() => {},
            }
        }
    }

    async fn anilist_cycle(&self, anilist: &AniList) -> Instant {
        if !matches!(anilist.auth_state(), AniListAuthState::SignedIn { .. }) {
            return Instant::now() + REFRESH_INTERVAL;
        }

        let Ok(maintenance) = anilist.maintain().await else {
            return Instant::now() + ERROR_INTERVAL;
        };
        let report = maintenance.replay;
        let mut next = Instant::now() + REFRESH_INTERVAL;

        if let Some(retry) = report.retry_at {
            next = next.min(retry);
        } else if report.more_pending {
            next = Instant::now();
        }

        if let Availability::Unavailable { probe_at } = anilist.availability() {
            next = next.min(
                anilist
                    .rate_limit_until()
                    .map_or(probe_at, |until| until.max(probe_at)),
            );
        } else if report.blocked_by.is_none() {
            for kind in [AniListKind::Anime, AniListKind::Manga] {
                if anilist
                    .refresh_if_due(kind, RefreshReason::Periodic)
                    .await
                    .is_err()
                {
                    next = next.min(Instant::now() + ERROR_INTERVAL);
                }
            }
        }

        self.publish_anilist(anilist);

        next.max(Instant::now())
    }
}

pub(crate) fn active_scope(anilist: &AniList) -> AniListScope {
    match anilist.auth_state() {
        AniListAuthState::Local => AniListScope::Local,
        AniListAuthState::SignedIn { .. } | AniListAuthState::NeedsSignIn { .. } => {
            AniListScope::Account
        }
    }
}

pub(crate) fn seed_lists(anilist: &AniList) -> Result<(), akaru_anilist::Error> {
    use akaru_types::AniListId;

    let entries = [
        (
            1,
            "Frieren: Beyond Journey’s End",
            AniListStatus::Current,
            18,
            28,
            94,
        ),
        (2, "Delicious in Dungeon", AniListStatus::Current, 9, 24, 88),
        (
            3,
            "The Apothecary Diaries",
            AniListStatus::Current,
            12,
            24,
            91,
        ),
        (
            4,
            "A Place Further Than the Universe",
            AniListStatus::Repeating,
            4,
            13,
            96,
        ),
        (5, "Mob Psycho 100", AniListStatus::Completed, 12, 12, 92),
        (
            6,
            "Keep Your Hands Off Eizouken!",
            AniListStatus::Completed,
            12,
            12,
            89,
        ),
        (7, "Violet Evergarden", AniListStatus::Planning, 0, 13, 0),
        (8, "Barakamon", AniListStatus::Paused, 5, 12, 78),
    ];

    for (id, title, status, progress, total, score) in entries {
        anilist.stage_edit(
            AniListScope::Local,
            AniListKey::anime(AniListId::new(id)),
            AniListEntryPatch {
                media: Some(AniListMedia {
                    title: Some(title.into()),
                    episodes: Some(total),
                    ..AniListMedia::default()
                }),
                status: Some(status),
                progress: Some(progress),
                score_raw: Some(score),
                ..AniListEntryPatch::default()
            },
            Timestamp::now(),
        )?;
    }

    Ok(())
}
