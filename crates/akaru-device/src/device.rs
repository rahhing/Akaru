use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

use crate::Condition;

pub const LEAVING: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
struct Moment {
    steady: Instant,
    of_day: SystemTime,
}

impl Moment {
    fn now() -> Self {
        Self {
            steady: Instant::now(),
            of_day: SystemTime::now(),
        }
    }

    fn is_long_ago(self) -> bool {
        let asleep_too = self.of_day.elapsed().unwrap_or_default();

        self.steady.elapsed().max(asleep_too) >= LEAVING
    }
}

#[derive(Default)]
struct State {
    handheld: bool,
    condition: watch::Sender<Condition>,
    hidden: Mutex<Option<Moment>>,
    squeezes: watch::Sender<u64>,
}

#[derive(Clone, Default)]
pub struct Device(Arc<State>);

impl Device {
    pub fn handheld() -> Self {
        Self(Arc::new(State {
            handheld: true,
            ..State::default()
        }))
    }

    pub fn is_handheld(&self) -> bool {
        self.0.handheld
    }

    pub fn condition(&self) -> Condition {
        *self.0.condition.borrow()
    }

    pub fn watch(&self) -> watch::Receiver<Condition> {
        self.0.condition.subscribe()
    }

    pub fn show(&self, shown: bool) {
        let mut hidden = self.0.hidden.lock();

        if !shown {
            if !self.condition().small_window {
                hidden.get_or_insert_with(Moment::now);
            }
            self.change(|condition| condition.shown = false);

            return;
        }

        let was_away = hidden.take().is_some_and(Moment::is_long_ago);

        self.change(|condition| {
            condition.shown = true;
            condition.away = false;
            condition.visit += u64::from(was_away);
        });
    }

    pub fn watch_in_small_window(&self, open: bool) {
        let mut hidden = self.0.hidden.lock();

        let was_away = open && hidden.take().is_some_and(Moment::is_long_ago);

        if !open && !self.condition().shown {
            hidden.get_or_insert_with(Moment::now);
        }

        self.change(|condition| {
            condition.small_window = open;
            condition.away &= !open;
            condition.visit += u64::from(was_away);
        });
    }

    pub fn save_power(&self, saving_power: bool) {
        self.change(|condition| condition.saving_power = saving_power);
    }

    pub fn heat(&self, hot: bool) {
        self.change(|condition| condition.hot = hot);
    }

    pub fn lose_network(&self) {
        self.change(|condition| condition.cut_off = true);
    }

    pub fn follow_network(&self, metered: bool, low_data: bool) {
        self.change(|condition| {
            condition.cut_off = false;
            condition.metered = metered;
            condition.low_data = low_data;
        });
    }

    pub fn run_short_of_memory(&self) {
        self.0.squeezes.send_modify(|times| *times += 1);
    }

    pub fn watch_memory(&self) -> watch::Receiver<u64> {
        self.0.squeezes.subscribe()
    }

    pub async fn until(&self, fits: impl Fn(Condition) -> bool) {
        let mut conditions = self.watch();

        let _condition = conditions.wait_for(|condition| fits(*condition)).await;
    }

    pub async fn until_shown(&self) {
        self.until(|condition| condition.shown).await;
    }

    pub async fn until_left(&self) {
        let visit = self.condition().visit;

        self.until(|condition| condition.away || condition.visit != visit)
            .await;
    }

    pub async fn until_back(&self) {
        let visit = self.condition().visit;

        self.until(|condition| condition.visit != visit).await;
    }

    pub async fn notice_absence(self) {
        loop {
            self.until(|condition| !condition.is_watched()).await;

            if timeout(LEAVING, self.until(Condition::is_watched))
                .await
                .is_err()
            {
                self.change(|condition| condition.away = !condition.is_watched());
                self.until(|condition| !condition.away).await;
            }
        }
    }

    pub async fn pause_between_refreshes(&self, usual: Duration) {
        sleep(self.condition().pause_between_refreshes(usual)).await;
        self.until_shown().await;
    }

    fn change(&self, change: impl FnOnce(&mut Condition)) {
        self.0.condition.send_if_modified(|condition| {
            let before = *condition;

            change(condition);

            *condition != before
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        join,
        time::{Instant, advance, sleep, timeout},
    };

    use super::{Device, LEAVING};
    use crate::Condition;

    const MINUTE: Duration = Duration::from_secs(60);

    fn watched_device() -> Device {
        let device = Device::default();

        tokio::spawn(device.clone().notice_absence());

        device
    }

    #[tokio::test]
    async fn the_same_state_told_twice_is_no_change() {
        let device = Device::default();

        let mut watched = device.watch();

        device.show(true);
        device.follow_network(false, false);

        assert!(!watched.has_changed().unwrap());

        device.follow_network(true, false);
        device.save_power(true);

        assert!(watched.has_changed().unwrap());
        assert_eq!(
            *watched.borrow_and_update(),
            Condition {
                metered: true,
                saving_power: true,
                ..Condition::default()
            }
        );
    }

    #[tokio::test]
    async fn a_device_is_cut_off_until_it_uses_a_network_again() {
        let device = Device::default();

        device.follow_network(true, false);
        device.lose_network();

        assert!(device.condition().cut_off);

        device.follow_network(false, false);

        assert_eq!(device.condition(), Condition::default());
    }

    #[tokio::test]
    async fn each_memory_warning_is_heard() {
        let device = Device::default();

        let mut warnings = device.watch_memory();

        assert!(!warnings.has_changed().unwrap());

        device.run_short_of_memory();

        assert!(warnings.has_changed().unwrap());

        warnings.mark_unchanged();
        device.run_short_of_memory();

        assert!(warnings.has_changed().unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn a_short_look_elsewhere_is_not_leaving() {
        let device = watched_device();
        let started = Instant::now();

        let glances = async {
            for _ in 0..3 {
                device.show(false);
                sleep(LEAVING / 2).await;
                device.show(true);
                sleep(LEAVING * 2).await;
            }

            device.show(false);
        };

        join!(device.until_left(), glances);

        assert_eq!(started.elapsed(), (LEAVING / 2 + LEAVING * 2) * 3 + LEAVING);
        assert_eq!(device.condition().visit, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn coming_back_is_a_new_visit() {
        let device = watched_device();

        device.show(false);
        sleep(MINUTE).await;

        assert!(device.condition().away);

        device.show(false);
        device.show(true);

        let back = device.condition();

        assert!(back.shown && !back.away);
        assert_eq!(back.visit, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_look_too_short_to_be_seen_is_followed_by_a_new_absence() {
        let device = watched_device();

        device.show(false);
        sleep(MINUTE).await;
        device.show(true);
        device.show(false);

        assert!(!device.condition().away);

        sleep(MINUTE).await;

        assert!(device.condition().away);
    }

    #[tokio::test(start_paused = true)]
    async fn a_film_in_the_small_window_is_not_left_until_the_window_closes() {
        let device = watched_device();

        device.show(false);
        device.watch_in_small_window(true);
        sleep(MINUTE * 30).await;

        assert!(!device.condition().away);

        device.watch_in_small_window(false);
        sleep(LEAVING / 2).await;

        assert!(!device.condition().away);

        sleep(LEAVING).await;

        assert!(device.condition().away);
    }

    #[tokio::test(start_paused = true)]
    async fn a_dark_screen_over_the_small_window_ends_with_a_new_visit() {
        let device = watched_device();

        device.show(false);
        device.watch_in_small_window(true);
        sleep(MINUTE).await;

        assert_eq!(device.condition().visit, 0);

        device.watch_in_small_window(false);
        sleep(MINUTE).await;

        assert!(device.condition().away);

        device.watch_in_small_window(true);

        let back = device.condition();

        assert!(back.is_watched() && !back.away);
        assert_eq!(back.visit, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn going_from_the_small_window_back_to_akaru_is_no_new_visit() {
        let device = watched_device();

        for closes_first in [true, false] {
            device.show(false);
            device.watch_in_small_window(true);
            sleep(MINUTE * 30).await;

            if closes_first {
                device.watch_in_small_window(false);
                device.show(true);
            } else {
                device.show(true);
                device.watch_in_small_window(false);
            }

            sleep(MINUTE).await;

            assert!(!device.condition().away);
            assert_eq!(device.condition().visit, 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_was_put_to_sleep_learns_that_it_was_left() {
        let device = Device::default();
        let left = device.until_left();

        let asleep = async {
            device.show(false);
            advance(MINUTE).await;
            device.show(true);
        };

        let (learnt, ()) = join!(timeout(MINUTE * 2, left), asleep);

        assert!(learnt.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_refresh_waits_until_akaru_is_on_show() {
        let device = Device::default();
        let started = Instant::now();

        device.show(false);

        let returning = async {
            sleep(MINUTE * 90).await;
            device.show(true);
        };

        join!(device.pause_between_refreshes(MINUTE), returning);

        assert_eq!(started.elapsed(), MINUTE * 90);
    }

    #[tokio::test(start_paused = true)]
    async fn refreshes_are_rarer_while_the_device_saves_power() {
        let device = Device::default();

        device.save_power(true);

        let early = timeout(MINUTE * 3, device.pause_between_refreshes(MINUTE)).await;
        let late = timeout(MINUTE * 5, device.pause_between_refreshes(MINUTE)).await;

        assert!(early.is_err());
        assert!(late.is_ok());
    }
}
