use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use akaru_device::Device;
use akaru_downloads::{NewOfflineOp, OfflineOpAction, OfflineOpScope};
use akaru_servers::{PlayMethod, PlaybackState, PlaybackUpdate, ServerFeature, ServerSession};

use super::{
    model::{PlaybackEvent, PlaybackProgress},
    session::{LocalPlaybackTarget, PlaybackSession},
};
use crate::{
    MediaError, ServerError, ServerId, Timestamp, TitleKey,
    context::{capability, media_time},
    media::MediaProfile,
};

const REPORT_INTERVAL: Duration = Duration::from_secs(10);
const REPORT_INTERVAL_IN_THE_HAND: Duration = Duration::from_secs(25);
const REPORT_INTERVAL_BETWEEN_BURSTS: Duration = Duration::from_secs(55);

pub(super) struct Reporting {
    handheld: bool,
    method: PlayMethod,
    loading: bool,
    last: Option<(PlaybackState, Instant)>,
    end: Option<PlaybackEvent>,
    delivered_below: bool,
    crossed: bool,
    watched: bool,
    settled: bool,
    pending_progress: Option<u64>,
}

impl Reporting {
    pub(super) fn new(device: &Device, method: PlayMethod) -> Self {
        Self {
            handheld: device.is_handheld(),
            method,
            loading: false,
            last: None,
            end: None,
            delivered_below: false,
            crossed: false,
            watched: false,
            settled: false,
            pending_progress: None,
        }
    }
}

impl PlaybackSession {
    pub async fn report(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
    ) -> Result<(), MediaError> {
        let mut reporting = self.reporting.clone().lock_owned().await;

        reporting.loading = self.loading.load(Ordering::Relaxed);

        if self
            .profile
            .upgrade()
            .is_some_and(|profile| profile.profile.cancellation().is_cancelled())
        {
            return Err(crate::ScopeClosed.into());
        }

        let target = self.local_target.clone();
        let connection = self.connection();
        let offline = target
            .as_ref()
            .is_some_and(|target| target.downloads.is_offline_mode() || connection.is_err());

        if target.is_none()
            && let Err(error) = connection
        {
            return Err(error);
        }

        let mut update = self.update.clone();

        update.duration = progress.duration.map(Duration::from).or(update.duration);
        update.position = update.duration.map_or(progress.position.into(), |total| {
            Duration::from(progress.position).min(total)
        });
        update.audio_stream = progress.audio_stream.or(update.audio_stream);
        update.subtitle_stream = progress.subtitle_stream.or(update.subtitle_stream);

        let reached = self
            .plex_threshold
            .zip(update.duration)
            .and_then(|(percent, duration)| {
                let total = duration.as_millis();
                (total > 0)
                    .then(|| update.position.as_millis() * 100 >= total * u128::from(percent))
            });
        let plex = self.plex_threshold.is_some();
        let key = self.key.clone();

        if let Some(end) = reporting.end {
            let upgrade =
                plex && end == PlaybackEvent::Stopped && event == PlaybackEvent::Completed;

            if end != event && !upgrade {
                return Err(MediaError::PlaybackStopped);
            }
            if reporting.settled || (!upgrade && !reporting.watched) {
                return Ok(());
            }
        }
        reporting.watched |= reached == Some(true) || event == PlaybackEvent::Completed;

        if let Some(tracking) = &self.tracking {
            let _outcome = tracking.report(
                event,
                PlaybackProgress {
                    position: media_time(update.position),
                    duration: update.duration.map(media_time),
                    ..progress
                },
            );
        }

        update.state = reporting.state(event);
        if offline && let Some(target) = &target {
            return reporting.report_offline(
                target,
                self.profile.upgrade().as_deref(),
                key,
                event,
                &update,
                plex,
            );
        }

        let (profile, session) = connection?;
        let owner = profile.clone();

        profile
            .run(async move {
                let result = reporting
                    .report_online(&owner, &session, &key, event, &update, reached)
                    .await;

                if let Some(target) = target {
                    if result.is_err() {
                        return reporting.report_offline(
                            &target,
                            Some(&owner),
                            key,
                            event,
                            &update,
                            plex,
                        );
                    }
                    if let Some(revision) = reporting.pending_progress.take() {
                        let _ = target.downloads.remove_offline_ops(&[revision]);
                    }
                }

                result
            })
            .await
    }
}

impl Reporting {
    fn state(&self, event: PlaybackEvent) -> PlaybackState {
        match event {
            PlaybackEvent::Started => PlaybackState::Started,
            PlaybackEvent::Playing => PlaybackState::Playing,
            PlaybackEvent::Paused => PlaybackState::Paused,
            PlaybackEvent::Seeked
                if self
                    .last
                    .is_some_and(|(state, _)| state == PlaybackState::Paused) =>
            {
                PlaybackState::Paused
            }
            PlaybackEvent::Seeked => PlaybackState::Playing,
            PlaybackEvent::Stopped | PlaybackEvent::Completed => PlaybackState::Stopped,
        }
    }

    fn interval(&self, server_waits_for_minutes: bool) -> Duration {
        match self.method {
            _ if self.loading || !self.handheld => REPORT_INTERVAL,
            PlayMethod::DirectPlay if server_waits_for_minutes => REPORT_INTERVAL_BETWEEN_BURSTS,
            PlayMethod::Transcode if !server_waits_for_minutes => REPORT_INTERVAL,
            _ => REPORT_INTERVAL_IN_THE_HAND,
        }
    }

    fn is_due(
        &self,
        event: PlaybackEvent,
        state: PlaybackState,
        reached: Option<bool>,
        interval: Duration,
    ) -> bool {
        match (event, self.last) {
            (PlaybackEvent::Started, Some(_)) => false,
            (PlaybackEvent::Playing | PlaybackEvent::Paused, Some((previous, last))) => {
                state != previous
                    || last.elapsed() >= interval
                    || self.pending_progress.is_some()
                    || reached == Some(true) && !self.crossed && self.delivered_below
            }
            _ => true,
        }
    }

    async fn report_online(
        &mut self,
        owner: &MediaProfile,
        session: &Arc<ServerSession>,
        key: &TitleKey,
        event: PlaybackEvent,
        update: &PlaybackUpdate,
        reached: Option<bool>,
    ) -> Result<(), MediaError> {
        owner.ensure_current(session)?;

        if self.end.is_none() {
            let interval = self.interval(!session.supports(ServerFeature::ServerDecidesWatched));

            if !self.is_due(event, update.state, reached, interval) {
                return Ok(());
            }

            let report = session
                .source
                .playback_report()
                .ok_or_else(|| capability(session, "playback reporting"))?;
            let sent = Instant::now();

            if let Err(error) = report.report(update).await {
                if matches!(error, ServerError::PlaybackTerminated { .. }) {
                    self.delivered_below = false;
                }
                return Err(error.into());
            }

            match reached {
                Some(true) => self.crossed |= self.delivered_below,
                Some(false)
                    if update.position_millis() > 0 && update.state != PlaybackState::Stopped =>
                {
                    self.delivered_below = true
                }
                _ => {}
            }
            if !matches!(event, PlaybackEvent::Started | PlaybackEvent::Completed)
                && !update.position.is_zero()
                && update.duration.is_none_or(|total| update.position < total)
            {
                owner.profile.record_server_rewatch_progress(key);
            }
            self.last = Some((update.state, sent));
            if update.state == PlaybackState::Stopped {
                self.end = Some(event);
            }
        }

        if self.end.is_some() && self.watched && !self.settled {
            if self.crossed || session.supports(ServerFeature::WatchMarkOnStop) {
                owner.ensure_current(session)?;
                owner.record_watch(key.clone(), true);
            } else {
                owner
                    .set_server_watch(session, key.clone(), &update.item, true)
                    .await?;
            }
            self.settled = true;
        }

        Ok(())
    }

    fn report_offline(
        &mut self,
        target: &LocalPlaybackTarget,
        profile: Option<&MediaProfile>,
        key: TitleKey,
        event: PlaybackEvent,
        update: &PlaybackUpdate,
        plex: bool,
    ) -> Result<(), MediaError> {
        if event == PlaybackEvent::Started {
            return Ok(());
        }

        let terminal = update.state == PlaybackState::Stopped;
        let completed = self.watched && terminal;
        let position_ms = update.position_millis();
        let duration_ms = update.duration.map(akaru_servers::duration_millis);

        let action = if completed && plex && !self.crossed {
            OfflineOpAction::Completed {
                position_ms,
                duration_ms,
            }
        } else if completed && !plex {
            OfflineOpAction::Watched
        } else {
            OfflineOpAction::Progress {
                position_ms,
                duration_ms,
            }
        };
        let op = target.downloads.replace_offline_progress(
            NewOfflineOp {
                profile_id: target.profile_id.clone(),
                item: key.clone(),
                server_id: target.server_id.clone(),
                server_item_id: target.server_item_id.clone(),
                scope: OfflineOpScope::Item,
                action,
                occurred_at: Timestamp::now(),
            },
            self.pending_progress,
        )?;

        if plex {
            self.pending_progress = Some(op.revision);
        }
        if terminal {
            self.end = Some(event);
        }
        if completed {
            self.settled = true;
            if let Some(profile) = profile {
                profile.record_watch(key, true);
            }
        }

        Ok(())
    }
}

impl MediaProfile {
    pub(crate) async fn plex_watch_threshold(
        &self,
        server: &ServerId,
        session: Option<&ServerSession>,
    ) -> u8 {
        let key = format!("{}:{}", self.profile.profile().id, server);
        let Some(cache) = self.watch_thresholds.upgrade() else {
            return 90;
        };

        let cached = |age| {
            cache
                .get(&key, age)
                .and_then(|bytes| bytes.first().copied())
        };

        if let Some(percent) = cached(Duration::from_secs(900)) {
            return percent;
        }
        if let Some(report) = session.and_then(|session| session.source.playback_report())
            && let Ok(Some(percent)) = tokio::time::timeout(
                Duration::from_millis(1500),
                report.watched_threshold_percent(),
            )
            .await
        {
            cache.put(&key, vec![percent]);
            return percent;
        }

        cached(Duration::MAX).unwrap_or(90)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(device: &Device, method: PlayMethod, ago: u64) -> Reporting {
        Reporting {
            last: Instant::now()
                .checked_sub(Duration::from_secs(ago))
                .map(|sent| (PlaybackState::Playing, sent)),
            ..Reporting::new(device, method)
        }
    }

    fn is_told(reporting: &Reporting, server_waits_for_minutes: bool) -> bool {
        reporting.is_due(
            PlaybackEvent::Playing,
            PlaybackState::Playing,
            None,
            reporting.interval(server_waits_for_minutes),
        )
    }

    fn goes_on(reporting: &Reporting) -> bool {
        is_told(reporting, true)
    }

    #[test]
    fn a_computer_tells_the_server_every_ten_seconds() {
        let computer = Device::default();

        assert!(!goes_on(&sent(&computer, PlayMethod::DirectPlay, 9)));
        assert!(goes_on(&sent(&computer, PlayMethod::DirectPlay, 10)));
        assert!(goes_on(&sent(&computer, PlayMethod::Transcode, 10)));
    }

    #[test]
    fn a_phone_tells_the_server_once_a_minute_while_its_radio_rests() {
        let phone = Device::handheld();

        assert!(!goes_on(&sent(&phone, PlayMethod::DirectPlay, 50)));
        assert!(goes_on(&sent(&phone, PlayMethod::DirectPlay, 59)));
    }

    #[test]
    fn a_phone_tells_the_server_like_a_computer_while_the_stream_loads_anyway() {
        let loading = |ago| Reporting {
            loading: true,
            ..sent(&Device::handheld(), PlayMethod::DirectPlay, ago)
        };

        assert!(!goes_on(&loading(9)));
        assert!(goes_on(&loading(10)));
    }

    #[test]
    fn a_server_that_may_not_wait_for_a_minute_is_told_every_third_time_a_phone_looks() {
        let phone = Device::handheld();
        let to_plex = |ago| is_told(&sent(&phone, PlayMethod::DirectPlay, ago), false);
        let repacked = |ago| goes_on(&sent(&phone, PlayMethod::DirectStream, ago));

        assert!(!to_plex(20));
        assert!(to_plex(30));

        assert!(!repacked(20));
        assert!(repacked(30));
    }

    #[test]
    fn a_film_the_server_converts_is_told_twice_in_the_minute_it_waits() {
        let phone = Device::handheld();
        let converted = |ago| goes_on(&sent(&phone, PlayMethod::Transcode, ago));
        let converted_by_plex = |ago| is_told(&sent(&phone, PlayMethod::Transcode, ago), false);

        assert!(!converted(20));
        assert!(converted(30));

        assert!(converted_by_plex(10));
    }

    #[test]
    fn a_pause_a_jump_and_the_end_are_told_at_once_on_a_phone() {
        let reporting = sent(&Device::handheld(), PlayMethod::DirectPlay, 1);
        let is_told = |event, state| reporting.is_due(event, state, None, reporting.interval(true));

        assert!(is_told(PlaybackEvent::Paused, PlaybackState::Paused));
        assert!(is_told(PlaybackEvent::Seeked, PlaybackState::Playing));
        assert!(is_told(PlaybackEvent::Stopped, PlaybackState::Stopped));
        assert!(is_told(PlaybackEvent::Completed, PlaybackState::Stopped));
    }
}
