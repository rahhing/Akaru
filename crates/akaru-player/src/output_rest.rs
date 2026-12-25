use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputRestLimits {
    pub kept_awake: Duration,
    pub waking: Duration,
}

impl Default for OutputRestLimits {
    fn default() -> Self {
        Self {
            kept_awake: Duration::from_secs(600),
            waking: Duration::from_millis(300),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestAction {
    Release,
    Play,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Awake { paused_since: Option<Instant> },
    Released,
    Waking { until: Instant },
}

#[derive(Debug)]
pub(crate) struct OutputRest {
    limits: Option<OutputRestLimits>,
    phase: Phase,
}

impl OutputRest {
    pub(crate) fn new(limits: Option<OutputRestLimits>) -> Self {
        Self {
            limits,
            phase: Phase::Awake { paused_since: None },
        }
    }

    pub(crate) fn is_released(&self) -> bool {
        self.phase == Phase::Released
    }

    pub(crate) fn is_waking(&self) -> bool {
        matches!(self.phase, Phase::Waking { .. })
    }

    pub(crate) fn pause_changed(&mut self, paused: bool, now: Instant) {
        match &mut self.phase {
            Phase::Awake { paused_since } => {
                *paused_since = paused.then(|| paused_since.unwrap_or(now));
            }
            Phase::Released if !paused => self.phase = Phase::Awake { paused_since: None },
            Phase::Released | Phase::Waking { .. } => {}
        }
    }

    pub(crate) fn wake(&mut self, now: Instant) {
        if let Some(limits) = self.limits {
            self.phase = Phase::Waking {
                until: now + limits.waking,
            };
        }
    }

    pub(crate) fn stay_paused(&mut self, now: Instant) {
        self.phase = Phase::Awake {
            paused_since: Some(now),
        };
    }

    pub(crate) fn next_action(&mut self, now: Instant) -> Option<RestAction> {
        if self.next_deadline()? > now {
            return None;
        }

        if self.is_waking() {
            self.phase = Phase::Awake { paused_since: None };
            Some(RestAction::Play)
        } else {
            self.phase = Phase::Released;
            Some(RestAction::Release)
        }
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let limits = self.limits?;

        match self.phase {
            Phase::Awake { paused_since } => paused_since.map(|since| since + limits.kept_awake),
            Phase::Released => None,
            Phase::Waking { until } => Some(until),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: OutputRestLimits = OutputRestLimits {
        kept_awake: Duration::from_secs(600),
        waking: Duration::from_millis(300),
    };

    #[test]
    fn a_long_pause_releases_the_output_once() {
        let start = Instant::now();
        let mut rest = OutputRest::new(Some(LIMITS));

        rest.pause_changed(true, start);
        rest.pause_changed(true, start + Duration::from_secs(60));

        assert_eq!(rest.next_deadline(), Some(start + LIMITS.kept_awake));
        assert_eq!(rest.next_action(start + Duration::from_secs(599)), None);
        assert_eq!(
            rest.next_action(start + LIMITS.kept_awake),
            Some(RestAction::Release)
        );
        assert!(rest.is_released());
        assert_eq!(rest.next_action(start + Duration::from_secs(9000)), None);
    }

    #[test]
    fn playing_again_in_time_never_releases_the_output() {
        let start = Instant::now();
        let mut rest = OutputRest::new(Some(LIMITS));

        rest.pause_changed(true, start);
        rest.pause_changed(false, start + Duration::from_secs(300));

        assert_eq!(rest.next_deadline(), None);

        rest.pause_changed(true, start + Duration::from_secs(400));

        assert_eq!(rest.next_action(start + Duration::from_secs(700)), None);
    }

    #[test]
    fn a_released_output_wakes_before_the_film_plays() {
        let start = Instant::now();
        let mut rest = OutputRest::new(Some(LIMITS));

        rest.pause_changed(true, start);
        rest.next_action(start + LIMITS.kept_awake);

        let asked = start + Duration::from_secs(3600);

        rest.wake(asked);

        assert!(rest.is_waking());
        assert_eq!(rest.next_action(asked), None);
        assert_eq!(
            rest.next_action(asked + LIMITS.waking),
            Some(RestAction::Play)
        );
        assert_eq!(rest.next_deadline(), None);
    }

    #[test]
    fn pausing_while_the_output_wakes_starts_a_new_pause() {
        let start = Instant::now();
        let mut rest = OutputRest::new(Some(LIMITS));

        rest.wake(start);
        rest.stay_paused(start);

        assert_eq!(rest.next_action(start + LIMITS.waking), None);
        assert_eq!(rest.next_deadline(), Some(start + LIMITS.kept_awake));
    }

    #[test]
    fn a_film_that_plays_without_asking_leaves_the_released_state() {
        let start = Instant::now();
        let mut rest = OutputRest::new(Some(LIMITS));

        rest.pause_changed(true, start);
        rest.next_action(start + LIMITS.kept_awake);
        rest.pause_changed(false, start + Duration::from_secs(700));

        assert!(!rest.is_released());
        assert_eq!(rest.next_deadline(), None);
    }

    #[test]
    fn a_profile_without_limits_leaves_the_output_alone() {
        let start = Instant::now();
        let mut rest = OutputRest::new(None);

        rest.pause_changed(true, start);

        assert_eq!(rest.next_deadline(), None);
        assert_eq!(rest.next_action(start + Duration::from_secs(9000)), None);
    }
}
