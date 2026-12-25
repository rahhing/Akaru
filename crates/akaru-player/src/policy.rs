use std::time::{Duration, Instant};

pub const MPV_VERBOSE_LOG_BUFFER_LINES: usize = 10_000;
pub const ERROR_END_FILE_DRAIN_LIMIT: usize = MPV_VERBOSE_LOG_BUFFER_LINES + 1;

#[derive(Debug)]
pub struct ErrorEndFileHold<M> {
    holding: bool,
    dequeued: usize,
    held: Vec<M>,
}

impl<M> Default for ErrorEndFileHold<M> {
    fn default() -> Self {
        Self {
            holding: false,
            dequeued: 0,
            held: Vec::new(),
        }
    }
}

impl<M> ErrorEndFileHold<M> {
    pub fn begin(&mut self) -> bool {
        if self.holding {
            return false;
        }
        self.holding = true;
        self.dequeued = 0;
        true
    }

    pub fn is_holding(&self) -> bool {
        self.holding
    }

    pub fn count_dequeued(&mut self) -> bool {
        if !self.holding {
            return false;
        }
        self.dequeued += 1;
        self.dequeued >= ERROR_END_FILE_DRAIN_LIMIT
    }

    pub fn should_hold(&self, is_log_message: bool) -> bool {
        !is_log_message && self.holding
    }

    pub fn hold(&mut self, message: M) {
        self.held.push(message);
    }

    pub fn release(&mut self) -> Vec<M> {
        self.holding = false;
        std::mem::take(&mut self.held)
    }
}

pub const WRITE_HANG_LIMIT: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Write,
    Read,
    SideFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HangVerdict {
    Healthy,
    Condemned { waited: Duration },
}

pub fn hang_verdict<'a>(
    pending: impl IntoIterator<Item = (OperationKind, &'a Instant)>,
    now: Instant,
) -> HangVerdict {
    pending
        .into_iter()
        .filter(|(kind, _)| *kind == OperationKind::Write)
        .map(|(_, submitted)| now.saturating_duration_since(*submitted))
        .filter(|waited| *waited >= WRITE_HANG_LIMIT)
        .max()
        .map_or(HangVerdict::Healthy, |waited| HangVerdict::Condemned {
            waited,
        })
}

pub fn next_hang_deadline<'a>(
    pending: impl IntoIterator<Item = (OperationKind, &'a Instant)>,
) -> Option<Instant> {
    pending
        .into_iter()
        .filter(|(kind, _)| *kind == OperationKind::Write)
        .map(|(_, submitted)| *submitted + WRITE_HANG_LIMIT)
        .min()
}

pub const SILENCE_LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct SignsOfLife {
    watched: bool,
    heard: Instant,
}

impl SignsOfLife {
    pub fn new(watched: bool, now: Instant) -> Self {
        Self {
            watched,
            heard: now,
        }
    }

    pub fn heard(&mut self, now: Instant) {
        self.heard = now;
    }

    pub fn ask_at(&self, plays: bool, is_asked: bool) -> Option<Instant> {
        (self.watched && plays && !is_asked).then(|| self.heard + SILENCE_LIMIT)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioReloadReason {
    Resume,
    NullFallback,
    GiveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioReloadAction {
    pub reason: AudioReloadReason,
    pub attempt: u32,
    pub exhausted: bool,
    pub request_generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioOutputTransition {
    None,
    FellBackToNull,
    Recovered,
}

const RESUME_RELOAD_ATTEMPTS: u32 = 2;
const NULL_RETRY_BUDGET: u32 = 5;
const RESUME_FIRST_DELAY: Duration = Duration::from_millis(1500);
const RESUME_RETRY_DELAY: Duration = Duration::from_millis(4500);
const NULL_FIRST_DELAY: Duration = Duration::from_millis(500);
const NULL_BACKOFF_CAP: Duration = Duration::from_millis(8000);
const DEVICE_LIST_DEBOUNCE: Duration = Duration::from_millis(250);
const STABLE_AUDIO_WINDOW: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct AudioRecoveryState {
    resume_requested: bool,
    file_loaded: bool,
    current_output_is_null: bool,
    reload_pending: bool,
    next_request_generation: u64,
    pending_request_generation: u64,
    resume_attempts_left: u32,
    resume_next_attempt: Instant,
    null_attempts_left: u32,
    null_next_attempt: Instant,
    null_backoff: Duration,
    episode_active: bool,
    recovered_in_episode: bool,
    last_recovered_at: Instant,
    gave_up: bool,
}

impl AudioRecoveryState {
    pub fn new(now: Instant) -> Self {
        Self {
            resume_requested: false,
            file_loaded: false,
            current_output_is_null: false,
            reload_pending: false,
            next_request_generation: 0,
            pending_request_generation: 0,
            resume_attempts_left: 0,
            resume_next_attempt: now,
            null_attempts_left: 0,
            null_next_attempt: now,
            null_backoff: Duration::ZERO,
            episode_active: false,
            recovered_in_episode: false,
            last_recovered_at: now,
            gave_up: false,
        }
    }

    pub fn set_file_loaded(&mut self, loaded: bool, now: Instant) {
        let was_loaded = self.file_loaded;

        self.file_loaded = loaded;
        if !loaded {
            self.resume_requested = false;
            self.resume_attempts_left = 0;
            self.reload_pending = false;
            self.pending_request_generation = 0;
            self.gave_up = false;
            return;
        }
        if !was_loaded && self.current_output_is_null {
            self.arm_null_recovery(now);
        }
    }

    pub fn request_resume(&mut self) {
        if !self.file_loaded {
            self.resume_requested = false;
            self.resume_attempts_left = 0;
            return;
        }
        self.resume_requested = true;
    }

    pub fn set_current_output_null(
        &mut self,
        is_null: bool,
        now: Instant,
    ) -> AudioOutputTransition {
        if is_null == self.current_output_is_null {
            return AudioOutputTransition::None;
        }
        self.current_output_is_null = is_null;
        if is_null {
            if self.file_loaded {
                self.arm_null_recovery(now);
            }
            return AudioOutputTransition::FellBackToNull;
        }
        self.last_recovered_at = now;
        self.recovered_in_episode = true;
        AudioOutputTransition::Recovered
    }

    pub fn on_device_list_changed(&mut self, now: Instant) -> bool {
        if !self.file_loaded || !self.current_output_is_null {
            return false;
        }

        let candidate = now + DEVICE_LIST_DEBOUNCE;

        if self.null_attempts_left == 0 || candidate < self.null_next_attempt {
            self.null_next_attempt = candidate;
        }
        self.null_attempts_left = NULL_RETRY_BUDGET;
        self.null_backoff = NULL_FIRST_DELAY;
        self.episode_active = true;
        self.recovered_in_episode = false;
        self.gave_up = false;
        true
    }

    pub fn next_reload(&mut self, now: Instant) -> Option<AudioReloadAction> {
        if self.resume_requested && self.file_loaded {
            self.resume_requested = false;
            self.resume_attempts_left = RESUME_RELOAD_ATTEMPTS;
            self.resume_next_attempt = now + RESUME_FIRST_DELAY;
        }
        if self.reload_pending {
            return None;
        }

        if self.resume_attempts_left > 0 && now >= self.resume_next_attempt {
            let attempt = RESUME_RELOAD_ATTEMPTS - self.resume_attempts_left + 1;

            self.resume_attempts_left -= 1;
            self.resume_next_attempt = now + RESUME_RETRY_DELAY;
            return Some(self.issue(AudioReloadReason::Resume, attempt, false));
        }

        if !self.null_work_owed() {
            return None;
        }
        if self.null_attempts_left > 0 {
            if now < self.null_next_attempt {
                return None;
            }

            let attempt = NULL_RETRY_BUDGET - self.null_attempts_left + 1;

            self.null_attempts_left -= 1;
            self.null_next_attempt = now + self.null_backoff;
            self.null_backoff = (self.null_backoff * 2).min(NULL_BACKOFF_CAP);

            let exhausted = self.null_attempts_left == 0;

            return Some(self.issue(AudioReloadReason::NullFallback, attempt, exhausted));
        }
        if now < self.null_next_attempt {
            return None;
        }
        self.gave_up = true;
        self.episode_active = false;
        Some(AudioReloadAction {
            reason: AudioReloadReason::GiveUp,
            attempt: NULL_RETRY_BUDGET,
            exhausted: true,
            request_generation: 0,
        })
    }

    pub fn complete_reload(&mut self, request_generation: u64) -> bool {
        if !self.reload_pending || self.pending_request_generation != request_generation {
            return false;
        }
        self.reload_pending = false;
        self.pending_request_generation = 0;
        true
    }

    pub fn has_pending_work(&self) -> bool {
        self.file_loaded
            && (self.resume_requested
                || self.resume_attempts_left > 0
                || self.reload_pending
                || self.null_work_owed())
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if !self.has_pending_work() || self.reload_pending {
            return None;
        }

        let resume = (self.resume_attempts_left > 0).then_some(self.resume_next_attempt);
        let null = self.null_work_owed().then_some(self.null_next_attempt);
        resume.into_iter().chain(null).min()
    }

    fn issue(
        &mut self,
        reason: AudioReloadReason,
        attempt: u32,
        exhausted: bool,
    ) -> AudioReloadAction {
        self.reload_pending = true;
        self.next_request_generation += 1;
        self.pending_request_generation = self.next_request_generation;
        AudioReloadAction {
            reason,
            attempt,
            exhausted,
            request_generation: self.pending_request_generation,
        }
    }

    fn null_work_owed(&self) -> bool {
        self.file_loaded && self.current_output_is_null && self.episode_active && !self.gave_up
    }

    fn arm_null_recovery(&mut self, now: Instant) {
        let same_outage = self.episode_active
            && (!self.recovered_in_episode
                || now.saturating_duration_since(self.last_recovered_at) < STABLE_AUDIO_WINDOW);

        if same_outage {
            self.null_next_attempt = now + self.null_backoff;
            return;
        }
        self.null_attempts_left = NULL_RETRY_BUDGET;
        self.null_backoff = NULL_FIRST_DELAY;
        self.null_next_attempt = now + NULL_FIRST_DELAY;
        self.episode_active = true;
        self.recovered_in_episode = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_releases_held_messages_in_order_and_lets_logs_through() {
        let mut hold = ErrorEndFileHold::default();

        assert!(hold.begin());
        assert!(!hold.begin());
        assert!(hold.should_hold(false));
        assert!(!hold.should_hold(true));

        hold.hold("end-file");
        hold.hold("idle");

        assert_eq!(hold.release(), ["end-file", "idle"]);
        assert!(!hold.is_holding());
    }

    #[test]
    fn hold_gives_up_after_a_full_log_buffer() {
        let mut hold: ErrorEndFileHold<()> = ErrorEndFileHold::default();

        hold.begin();

        let released_at = (1..=ERROR_END_FILE_DRAIN_LIMIT + 5).find(|_| hold.count_dequeued());

        assert_eq!(released_at, Some(ERROR_END_FILE_DRAIN_LIMIT));
    }

    #[test]
    fn only_writes_condemn_a_session() {
        let start = Instant::now();
        let read_submitted = start;
        let write_submitted = start + Duration::from_secs(1);

        let before = hang_verdict(
            [
                (OperationKind::Read, &read_submitted),
                (OperationKind::Write, &write_submitted),
            ],
            start + Duration::from_secs(6),
        );
        let after = hang_verdict(
            [
                (OperationKind::Read, &read_submitted),
                (OperationKind::Write, &write_submitted),
            ],
            start + Duration::from_secs(8),
        );
        let deadline = next_hang_deadline([(OperationKind::Write, &write_submitted)]);

        assert_eq!(before, HangVerdict::Healthy);
        assert_eq!(
            after,
            HangVerdict::Condemned {
                waited: Duration::from_secs(7)
            }
        );
        assert_eq!(deadline, Some(write_submitted + WRITE_HANG_LIMIT));
    }

    #[test]
    fn only_a_silent_film_that_should_move_is_asked_for_a_sign() {
        let start = Instant::now();
        let mut signs = SignsOfLife::new(true, start);

        assert_eq!(signs.ask_at(true, false), Some(start + SILENCE_LIMIT));
        assert_eq!(signs.ask_at(false, false), None);
        assert_eq!(signs.ask_at(true, true), None);

        let later = start + Duration::from_secs(1);

        signs.heard(later);

        assert_eq!(signs.ask_at(true, false), Some(later + SILENCE_LIMIT));
        assert_eq!(SignsOfLife::new(false, start).ask_at(true, false), None);
    }

    fn loaded_null_state(now: Instant) -> AudioRecoveryState {
        let mut state = AudioRecoveryState::new(now);

        state.set_file_loaded(true, now);

        assert_eq!(
            state.set_current_output_null(true, now),
            AudioOutputTransition::FellBackToNull
        );
        state
    }

    #[test]
    fn null_fallback_backs_off_and_gives_up_once() {
        let start = Instant::now();
        let mut state = loaded_null_state(start);
        let mut now = start;
        let mut attempts = Vec::new();

        assert_eq!(state.next_reload(now), None);

        loop {
            now += Duration::from_millis(100);
            if let Some(action) = state.next_reload(now) {
                if action.reason == AudioReloadReason::GiveUp {
                    attempts.push((action.attempt, now.duration_since(start).as_millis()));
                    break;
                }
                attempts.push((action.attempt, now.duration_since(start).as_millis()));

                assert!(state.complete_reload(action.request_generation));
            }

            assert!(now.duration_since(start) < Duration::from_secs(60));
        }

        let schedule: Vec<u128> = attempts.iter().map(|(_, at)| *at).collect();

        assert_eq!(schedule, [500, 1000, 2000, 4000, 8000, 16000]);
        assert_eq!(state.next_reload(now + Duration::from_secs(30)), None);
        assert!(!state.has_pending_work());
    }

    #[test]
    fn a_flap_inside_the_stable_window_continues_the_same_budget() {
        let start = Instant::now();
        let mut state = loaded_null_state(start);

        let first = state
            .next_reload(start + Duration::from_millis(500))
            .unwrap();

        state.complete_reload(first.request_generation);
        state.set_current_output_null(false, start + Duration::from_millis(600));
        state.set_current_output_null(true, start + Duration::from_millis(700));

        let second = state
            .next_reload(start + Duration::from_millis(1700))
            .unwrap();

        assert_eq!(first.attempt, 1);
        assert_eq!(second.attempt, 2);
    }

    #[test]
    fn a_new_device_refills_the_budget_after_a_debounce() {
        let start = Instant::now();
        let mut state = loaded_null_state(start);

        let first = state
            .next_reload(start + Duration::from_millis(500))
            .unwrap();

        state.complete_reload(first.request_generation);

        assert!(state.on_device_list_changed(start + Duration::from_millis(600)));

        let refilled = state
            .next_reload(start + Duration::from_millis(1000))
            .unwrap();

        assert_eq!(refilled.attempt, 1);
        assert_eq!(refilled.reason, AudioReloadReason::NullFallback);
    }

    #[test]
    fn resume_reloads_twice_and_stale_completions_are_ignored() {
        let start = Instant::now();
        let mut state = AudioRecoveryState::new(start);

        state.set_file_loaded(true, start);
        state.request_resume();

        assert_eq!(state.next_reload(start), None);

        let first = state
            .next_reload(start + Duration::from_millis(1500))
            .unwrap();

        assert!(!state.complete_reload(first.request_generation + 1));
        assert!(state.complete_reload(first.request_generation));

        let second = state
            .next_reload(start + Duration::from_millis(6000))
            .unwrap();

        state.complete_reload(second.request_generation);

        assert_eq!(
            (first.reason, first.attempt),
            (AudioReloadReason::Resume, 1)
        );
        assert_eq!(
            (second.reason, second.attempt),
            (AudioReloadReason::Resume, 2)
        );
        assert_eq!(state.next_reload(start + Duration::from_secs(60)), None);
    }

    #[test]
    fn unloading_the_file_clears_pending_work() {
        let start = Instant::now();
        let mut state = loaded_null_state(start);

        state.set_file_loaded(false, start);

        assert!(!state.has_pending_work());
        assert_eq!(state.next_reload(start + Duration::from_secs(5)), None);
    }
}
