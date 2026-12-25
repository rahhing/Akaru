#[cfg(any(target_os = "ios", test))]
mod batch;
#[cfg(any(target_os = "android", test))]
mod resting;
#[cfg(any(target_os = "android", test))]
mod wifi_job;

use std::{cmp::Reverse, collections::BTreeMap};

use akaru_app::{DownloadEvent, DownloadJob, DownloadState, WaitReason};

#[cfg(any(target_os = "ios", test))]
pub use self::batch::Batch;
#[cfg(any(target_os = "android", test))]
pub use self::resting::{Rest, Resting};
#[cfg(target_os = "android")]
pub use self::wifi_job::{Order, Situation, WifiJob};
use crate::{pages::downloads, text};

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub title: String,
    pub detail: String,
    pub others: usize,
    pub progress: Option<f32>,
}

impl Notice {
    #[cfg(target_os = "android")]
    pub fn is_about_the_same(&self, other: &Self) -> bool {
        self.title == other.title && self.others == other.others
    }

    pub fn line(&self) -> String {
        let others = (self.others > 0).then(|| format!("{} more", self.others));

        text::joined([Some(self.detail.as_str()), others.as_deref()])
    }
}

#[derive(Clone, Debug)]
struct Transfer {
    title: String,
    amount: String,
    progress: Option<f32>,
    running: bool,
    since: i64,
}

#[derive(Debug, Default)]
pub struct Transfers {
    unfinished: BTreeMap<String, Transfer>,
    #[cfg(any(target_os = "android", test))]
    resting: Resting,
    halted: bool,
}

impl Transfers {
    pub fn of(jobs: Vec<DownloadJob>, halted: bool) -> Self {
        let mut transfers = Self {
            halted,
            ..Self::default()
        };

        for job in &jobs {
            transfers.follow(job);
        }

        transfers
    }

    pub fn hear(&mut self, event: &DownloadEvent) {
        match event {
            DownloadEvent::Updated(job) => self.follow(job),
            DownloadEvent::Removed { global_key } => {
                self.unfinished.remove(global_key);
                #[cfg(any(target_os = "android", test))]
                self.resting.remove(global_key);
            }
            DownloadEvent::QueueHalted(_) => self.halted = true,
            DownloadEvent::QueueResumed => self.halted = false,
            DownloadEvent::OfflineModeChanged { offline } => self.halted = *offline,
            DownloadEvent::OwnershipChanged { .. } => {}
        }
    }

    #[cfg(any(target_os = "android", test))]
    pub fn keys(&self) -> Vec<String> {
        self.unfinished
            .keys()
            .chain(self.resting.keys())
            .cloned()
            .collect()
    }

    #[cfg(any(target_os = "android", test))]
    pub fn has_begun(&self) -> bool {
        self.unfinished.values().any(|transfer| transfer.running)
    }

    #[cfg(any(target_os = "android", test))]
    pub fn rests(&self, mobile_data: akaru_app::MobileData) -> Option<(&str, Rest)> {
        self.resting.next(mobile_data).filter(|_| !self.halted)
    }

    pub fn notice(&self) -> Option<Notice> {
        let first = self
            .unfinished
            .values()
            .filter(|transfer| transfer.running || !self.halted)
            .min_by_key(|transfer| (Reverse(transfer.running), transfer.since))?;

        Some(Notice {
            title: first.title.clone(),
            detail: first.amount.clone(),
            others: self.unfinished.len() - 1,
            progress: first.progress,
        })
    }

    fn follow(&mut self, job: &DownloadJob) {
        #[cfg(any(target_os = "android", test))]
        if self.resting.follow(job) {
            self.unfinished.remove(&job.global_key);
            return;
        }

        if !goes_on(&job.state) {
            self.unfinished.remove(&job.global_key);
            return;
        }

        let progress = job.progress.fraction();

        self.unfinished.insert(
            job.global_key.clone(),
            Transfer {
                title: downloads::title(job),
                amount: downloads::amount(&job.progress),
                progress: (progress > 0.0).then_some(progress),
                running: job.state == DownloadState::Running,
                since: job.created_at.unix_millis(),
            },
        );
    }
}

fn goes_on(state: &DownloadState) -> bool {
    match state {
        DownloadState::Queued | DownloadState::Running => true,
        DownloadState::Waiting { reason } => matches!(
            reason,
            WaitReason::ServerLimit { .. }
                | WaitReason::HostLimit { .. }
                | WaitReason::GlobalLimit
                | WaitReason::Offline
        ),
        DownloadState::Failed { next_retry_at, .. } => next_retry_at.is_some(),
        DownloadState::Paused | DownloadState::Completed => false,
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{
        DownloadErrorClass, DownloadItemMetadata, DownloadMediaKind, DownloadProgress, MobileData,
        Payload, QueueHaltReason, SourceKind, Timestamp,
    };

    use super::{
        wifi_job::{Order, Situation, WifiJob},
        *,
    };

    const HOUR: i64 = 60 * 60 * 1000;
    const WITHOUT_WIFI: DownloadState = DownloadState::Waiting {
        reason: WaitReason::NoWifi,
    };
    const WITHOUT_ANY_NETWORK: DownloadState = DownloadState::Waiting {
        reason: WaitReason::Offline,
    };

    fn job(key: &str, hour: i64, state: DownloadState) -> DownloadJob {
        DownloadJob {
            global_key: key.to_owned(),
            canonical_title: None,
            canonical_episode: None,
            md5_tag: String::new(),
            source: SourceKind::Direct,
            metadata: DownloadItemMetadata {
                title: key.to_owned(),
                series_title: Some("Orbit of Ash".to_owned()),
                media_kind: DownloadMediaKind::Episode,
                season: None,
                episode: None,
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: None,
                media_source_id: None,
                quality_label: None,
            },
            payload: Payload::InlineFile {
                bytes: Vec::new(),
                relative_path: String::new(),
            },
            attachments: Vec::new(),
            state,
            progress: DownloadProgress {
                downloaded_bytes: 35,
                total_bytes: Some(100),
                ..DownloadProgress::default()
            },
            resolved_primary_path: None,
            resolved_part_paths: Vec::new(),
            resolved_attachment_paths: Vec::new(),
            created_at: Timestamp::from_unix_millis(hour * HOUR),
            updated_at: Timestamp::from_unix_millis(hour * HOUR),
            completed_at: None,
            is_legacy_bridge: false,
        }
    }

    fn failed(next_retry_at: Option<Timestamp>) -> DownloadState {
        DownloadState::Failed {
            error: DownloadErrorClass::NotFound,
            attempts: 1,
            next_retry_at,
        }
    }

    fn updated(job: DownloadJob) -> DownloadEvent {
        DownloadEvent::Updated(Box::new(job))
    }

    fn left_alone(transfers: &Transfers) -> Situation {
        Situation {
            seen: false,
            served: false,
            moves: transfers.notice().is_some(),
            rests: transfers.rests(MobileData::Unasked).map(|(_, rest)| rest),
            now: Timestamp::now(),
        }
    }

    fn full_disk() -> QueueHaltReason {
        QueueHaltReason::DiskFull {
            available_bytes: 0,
            required_bytes: None,
        }
    }

    #[test]
    fn the_notice_names_what_runs_and_counts_the_rest() {
        let transfers = Transfers::of(
            vec![
                job("Episode 1", 1, DownloadState::Completed),
                job("Episode 2", 2, DownloadState::Queued),
                job("Episode 3", 3, DownloadState::Running),
                job("Episode 4", 4, DownloadState::Running),
                job("Episode 5", 5, DownloadState::Paused),
            ],
            false,
        );

        let notice = transfers.notice().unwrap();

        assert_eq!(notice.title, "Orbit of Ash · Episode 3");
        assert_eq!(notice.others, 2);
        assert_eq!(notice.progress, Some(0.35));
        assert!(notice.line().starts_with("35% · "));
        assert!(notice.line().ends_with(" · 2 more"));
        assert_eq!(transfers.keys(), ["Episode 2", "Episode 3", "Episode 4"]);
    }

    #[test]
    fn nothing_is_said_once_all_downloads_rest() {
        let mut transfers = Transfers::of(vec![job("Episode 1", 1, DownloadState::Running)], false);

        for state in [
            DownloadState::Completed,
            DownloadState::Paused,
            failed(None),
            WITHOUT_ANY_NETWORK,
        ] {
            transfers.hear(&updated(job("Episode 1", 1, DownloadState::Running)));

            assert!(transfers.notice().is_some());

            transfers.hear(&updated(job("Episode 1", 1, state)));

            assert!(transfers.notice().is_none());
        }
    }

    #[test]
    fn a_download_that_is_tried_again_still_goes_on() {
        let soon = Some(Timestamp::from_unix_millis(HOUR));
        let transfers = Transfers::of(vec![job("Episode 1", 1, failed(soon))], false);

        assert!(transfers.notice().is_some());
    }

    #[test]
    fn a_halted_queue_leaves_only_what_already_runs() {
        let mut transfers = Transfers::of(
            vec![
                job("Episode 1", 1, DownloadState::Queued),
                job("Episode 2", 2, DownloadState::Running),
            ],
            false,
        );

        transfers.hear(&DownloadEvent::QueueHalted(full_disk()));

        assert_eq!(
            transfers.notice().unwrap().title,
            "Orbit of Ash · Episode 2"
        );

        transfers.hear(&updated(job("Episode 2", 2, DownloadState::Completed)));

        assert!(transfers.notice().is_none());

        transfers.hear(&DownloadEvent::QueueResumed);

        assert!(transfers.notice().is_some());
    }

    #[test]
    fn a_queued_download_has_not_begun_yet() {
        let mut transfers = Transfers::of(vec![job("Episode 1", 1, DownloadState::Queued)], false);

        assert!(!transfers.has_begun());

        transfers.hear(&updated(job("Episode 1", 1, WITHOUT_WIFI)));

        assert!(!transfers.has_begun());

        transfers.hear(&updated(job("Episode 1", 1, DownloadState::Running)));

        assert!(transfers.has_begun());
    }

    #[test]
    fn a_download_without_wifi_waits_until_it_runs_or_is_paused() {
        let mut transfers = Transfers::of(vec![job("Episode 1", 1, DownloadState::Running)], false);

        assert_eq!(transfers.rests(MobileData::Unasked), None);

        for state in [DownloadState::Running, DownloadState::Paused] {
            transfers.hear(&updated(job("Episode 1", 1, WITHOUT_WIFI)));

            assert_eq!(
                transfers.rests(MobileData::Unasked),
                Some(("Orbit of Ash · Episode 1", Rest::UntilWifi))
            );
            assert!(transfers.notice().is_none());
            assert_eq!(transfers.keys(), ["Episode 1"]);

            transfers.hear(&updated(job("Episode 1", 1, state)));

            assert_eq!(transfers.rests(MobileData::Unasked), None);
        }
    }

    #[test]
    fn without_any_network_the_next_one_of_any_kind_is_waited_for() {
        let mut transfers = Transfers::of(
            vec![
                job("Episode 1", 1, WITHOUT_WIFI),
                job("Episode 2", 2, WITHOUT_ANY_NETWORK),
            ],
            false,
        );

        for mobile_data in [MobileData::Unasked, MobileData::Allowed] {
            assert_eq!(
                transfers.rests(mobile_data),
                Some(("Orbit of Ash · Episode 2", Rest::UntilOnline))
            );
        }

        transfers.hear(&DownloadEvent::OfflineModeChanged { offline: true });

        assert_eq!(transfers.rests(MobileData::Allowed), None);
    }

    #[test]
    fn a_download_that_is_tried_again_much_later_rests_until_then() {
        let from_now =
            |millis| Timestamp::from_unix_millis(Timestamp::now().unix_millis() + millis);
        let (soon, later, much_later) = (from_now(30_000), from_now(HOUR), from_now(2 * HOUR));

        let mut transfers = Transfers::of(
            vec![
                job("Episode 1", 1, failed(Some(much_later))),
                job("Episode 2", 2, failed(Some(later))),
                job("Episode 3", 3, failed(Some(soon))),
            ],
            false,
        );

        assert_eq!(
            transfers.notice().unwrap().title,
            "Orbit of Ash · Episode 3"
        );
        assert_eq!(transfers.notice().unwrap().others, 0);
        assert_eq!(transfers.keys().len(), 3);

        transfers.hear(&updated(job("Episode 3", 3, DownloadState::Completed)));

        assert!(transfers.notice().is_none());
        assert_eq!(
            transfers.rests(MobileData::Unasked),
            Some(("Orbit of Ash · Episode 2", Rest::Until(later)))
        );
    }

    #[test]
    fn a_next_try_within_the_hour_comes_before_the_wifi_if_mobile_data_may_be_used() {
        let from_now = |minutes: i64| {
            Timestamp::from_unix_millis(Timestamp::now().unix_millis() + minutes * 60_000)
        };
        let (soon, much_later) = (from_now(50), from_now(120));

        let mut transfers = Transfers::of(
            vec![
                job("Episode 1", 1, WITHOUT_WIFI),
                job("Episode 2", 2, failed(Some(soon))),
            ],
            false,
        );

        assert_eq!(
            transfers.rests(MobileData::Allowed).unwrap().1,
            Rest::Until(soon)
        );
        assert_eq!(
            transfers.rests(MobileData::OnlyWifi).unwrap().1,
            Rest::UntilWifi
        );

        transfers.hear(&updated(job("Episode 2", 2, failed(Some(much_later)))));

        assert_eq!(
            transfers.rests(MobileData::Allowed).unwrap().1,
            Rest::UntilWifi
        );
    }

    #[test]
    fn a_job_carries_a_download_from_the_lost_wifi_to_its_end() {
        let mut transfers = Transfers::of(vec![job("Episode 1", 1, WITHOUT_WIFI)], false);
        let mut android = WifiJob::default();

        assert_eq!(
            android.schedule(Rest::UntilWifi),
            Order::Schedule(Rest::UntilWifi)
        );
        assert_eq!(android.look_at(left_alone(&transfers)), None);

        android.began();

        assert!(android.holds_for_nothing(left_alone(&transfers)));

        transfers.hear(&updated(job("Episode 1", 1, DownloadState::Running)));

        assert!(!android.holds_for_nothing(left_alone(&transfers)));
        assert_eq!(android.look_at(left_alone(&transfers)), None);

        transfers.hear(&updated(job("Episode 1", 1, DownloadState::Completed)));

        assert_eq!(
            android.look_at(left_alone(&transfers)),
            Some(Order::Finish { again: false })
        );
    }

    #[test]
    fn a_tunnel_takes_nothing_from_the_batch() {
        let mut batch = Batch::default();

        batch.look_at(&[
            job("Episode 1", 1, DownloadState::Running),
            job("Episode 2", 2, DownloadState::Running),
        ]);
        batch.hear(&updated(job("Episode 1", 1, DownloadState::Completed)));
        batch.hear(&updated(job("Episode 2", 2, WITHOUT_ANY_NETWORK)));

        assert!((batch.progress() - 0.675).abs() < 0.001);
    }

    #[test]
    fn a_removed_download_is_forgotten() {
        let mut transfers = Transfers::of(vec![job("Episode 1", 1, DownloadState::Running)], false);

        transfers.hear(&DownloadEvent::Removed {
            global_key: "Episode 1".to_owned(),
        });

        assert!(transfers.notice().is_none());
    }

    #[test]
    fn what_is_done_still_counts_until_the_whole_batch_is() {
        let mut batch = Batch::default();

        batch.look_at(&[
            job("Episode 1", 1, DownloadState::Running),
            job("Episode 2", 2, DownloadState::Queued),
            job("Episode 3", 3, DownloadState::Completed),
        ]);

        assert!((batch.progress() - 0.35).abs() < 0.001);

        batch.hear(&updated(job("Episode 1", 1, DownloadState::Completed)));

        assert!((batch.progress() - 0.675).abs() < 0.001);

        batch.hear(&updated(job("Episode 2", 2, DownloadState::Paused)));

        assert!((batch.progress() - 1.0).abs() < 0.001);

        batch.hear(&DownloadEvent::Removed {
            global_key: "Episode 1".to_owned(),
        });

        assert_eq!(batch.progress(), 0.0);
    }
}
