use std::time::Duration;

use akaru_app::{MediaDuration, PlayLinkError, PlayOptions};
use tokio::task::AbortHandle;

use super::{Begin, PlayerController};
use crate::{
    playback::{self, PlayError, Prepared},
    playback_failure::{self, Cause},
};

const WAITS: [Duration; 2] = [Duration::ZERO, Duration::from_secs(3)];
const STEADY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Recovery {
    tries: usize,
    from: Duration,
    reached: Option<(Duration, Begin)>,
    task: Option<AbortHandle>,
}

impl Recovery {
    pub(super) fn is_running(&self) -> bool {
        self.task.is_some()
    }

    pub(super) fn loads(&mut self) {
        self.reached = None;
    }

    pub(super) fn played_to(&mut self, position: Duration, begin: Begin) {
        self.reached = Some((position, begin));

        if position.abs_diff(self.from) > STEADY {
            self.tries = 0;
        }
    }

    fn next_wait(&mut self, at: Duration) -> Option<Duration> {
        let wait = WAITS.get(self.tries).copied()?;

        self.tries += 1;
        self.from = at;

        Some(wait)
    }

    pub(super) fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl PlayerController {
    pub(super) fn is_reconnecting(&self) -> bool {
        self.recovery.borrow().is_running()
    }

    pub(super) fn interrupted(
        &self,
        playback: &Prepared,
        index: usize,
        broke_off_at: Option<Duration>,
        cause: Cause,
    ) {
        let reached = self.recovery.borrow().reached;
        let (asked_for, begun) = self.begun.get();

        let at = broke_off_at
            .or(reached.map(|(position, _)| position))
            .or(asked_for)
            .or(playback.parts[index].source.start)
            .unwrap_or_default();
        let begin = reached.map_or(begun, |(_, begin)| begin);

        if !self.reconnect(playback, index, at, begin) {
            self.give_up(playback, index, at, cause);
        }
    }

    fn reconnect(&self, playback: &Prepared, index: usize, at: Duration, begin: Begin) -> bool {
        let Some(remote) = playback
            .remote
            .as_ref()
            .filter(|remote| !remote.session().is_local_copy() && !self.ctx.is_offline())
        else {
            return false;
        };
        let Some(wait) = self.recovery.borrow_mut().next_wait(at) else {
            return false;
        };

        let key = remote.key().clone();
        let start = playback.parts[index].offset.saturating_add(at);
        let options = PlayOptions {
            version: Some(remote.session().source.version.clone()),
            start: Some(MediaDuration::from_millis(
                start.as_millis().try_into().unwrap_or(u64::MAX),
            )),
            ..PlayOptions::default()
        };
        let series = playback.series.clone();
        let episode = playback.episode.clone();
        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        let task = self.ctx.spawn(
            async move {
                tokio::time::sleep(wait).await;

                let session = app
                    .prepare_playback(key, options)
                    .await
                    .map_err(PlayLinkError::from)?;

                playback::remote(&app, session, Some(series), Some(episode)).await
            },
            move |prepared| {
                if let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) {
                    controller.reconnected(prepared, index, at, begin);
                }
            },
        );

        self.recovery.borrow_mut().task = Some(task);

        true
    }

    fn reconnected(
        &self,
        prepared: Result<Prepared, PlayError>,
        index: usize,
        at: Duration,
        begin: Begin,
    ) {
        self.recovery.borrow_mut().task = None;

        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let cause = Cause::classify(&error, self.ctx.is_offline());

                self.interrupted(&self.playback.borrow(), index, Some(at), cause);
                return;
            }
        };

        {
            let mut interrupted = self.playback.borrow_mut();

            prepared.presence = std::mem::take(&mut interrupted.presence);
            if prepared.shader_preferences().is_none() {
                prepared.shader_preferences = interrupted.shader_preferences.take();
            }
        }

        let recovery = self.recovery.take();

        self.begin_another(prepared, begin);
        self.recovery.replace(Recovery {
            from: at,
            ..recovery
        });
    }

    pub(super) fn give_up(&self, playback: &Prepared, index: usize, at: Duration, cause: Cause) {
        let weak = self.me.clone();

        playback_failure::stopped(
            &self.ctx,
            playback,
            index,
            at,
            cause,
            Box::new(move || {
                if let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) {
                    controller.try_again(index, at);
                }
            }),
        );
    }

    fn try_again(&self, index: usize, at: Duration) {
        self.recovery.borrow_mut().tries = 0;

        if !self.reconnect(&self.playback.borrow(), index, at, Begin::Playing) {
            self.load_part_at(index, Some(at), self.begin_in_sight(Begin::Playing));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_that_breaks_off_at_the_same_place_is_not_fetched_for_ever() {
        let mut recovery = Recovery::default();
        let at = Duration::from_secs(600);

        assert_eq!(recovery.next_wait(at), Some(WAITS[0]));
        assert_eq!(recovery.next_wait(at), Some(WAITS[1]));
        assert_eq!(recovery.next_wait(at), None);
    }

    #[test]
    fn a_film_that_played_on_may_reconnect_again() {
        let mut recovery = Recovery::default();

        recovery.next_wait(Duration::from_secs(600));
        recovery.next_wait(Duration::from_secs(600));
        recovery.played_to(Duration::from_secs(605), Begin::Playing);

        assert_eq!(recovery.next_wait(Duration::from_secs(605)), None);

        recovery.played_to(Duration::from_secs(620), Begin::Paused);

        assert_eq!(recovery.next_wait(Duration::from_secs(620)), Some(WAITS[0]));
        assert!(recovery.reached == Some((Duration::from_secs(620), Begin::Paused)));
    }
}
