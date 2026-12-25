use akaru_app::Timestamp;

use super::resting::Rest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Schedule(Rest),
    Reschedule(Rest),
    Cancel,
    Finish { again: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Unasked,
    Scheduled(Rest),
    Running(Rest),
}

#[derive(Clone, Copy, Debug)]
pub struct Situation {
    pub seen: bool,
    pub served: bool,
    pub moves: bool,
    pub rests: Option<Rest>,
    pub now: Timestamp,
}

impl Situation {
    fn is_left_alone(self) -> bool {
        !self.seen && !self.served
    }

    fn needs_a_job(self) -> bool {
        if self.seen {
            self.rests.is_some() && !self.moves
        } else {
            self.rests.is_some() || self.moves
        }
    }
}

#[derive(Debug, Default)]
pub struct WifiJob {
    stage: Stage,
}

impl WifiJob {
    pub fn is_asked_for(&self) -> bool {
        self.stage != Stage::Unasked
    }

    pub fn holds_for_nothing(&self, now: Situation) -> bool {
        matches!(self.stage, Stage::Running(_)) && !now.moves
    }

    pub fn schedule(&mut self, rest: Rest) -> Order {
        self.stage = Stage::Scheduled(rest);
        Order::Schedule(rest)
    }

    pub fn began(&mut self) {
        self.stage = match self.stage {
            Stage::Unasked => Stage::Running(Rest::UntilWifi),
            Stage::Scheduled(rest) | Stage::Running(rest) => Stage::Running(rest),
        };
    }

    pub fn was_stopped(&mut self) {
        if let Stage::Running(rest) = self.stage {
            self.stage = Stage::Scheduled(rest);
        }
    }

    pub fn try_later(&mut self) -> Option<Order> {
        let Stage::Running(rest) = self.stage else {
            return None;
        };

        self.stage = Stage::Scheduled(rest);
        Some(Order::Finish { again: true })
    }

    pub fn look_at(&mut self, now: Situation) -> Option<Order> {
        if !now.needs_a_job() {
            return match std::mem::take(&mut self.stage) {
                Stage::Unasked => None,
                Stage::Scheduled(_) => Some(Order::Cancel),
                Stage::Running(_) => Some(Order::Finish { again: false }),
            };
        }

        let rest = now.rests.filter(|_| !now.moves)?;
        let order = match self.stage {
            Stage::Unasked if now.is_left_alone() => Order::Schedule(rest),
            Stage::Scheduled(planned) if planned != rest => Order::Schedule(rest),
            Stage::Running(planned) if planned != rest && !rest.is_over(now.now) => {
                Order::Reschedule(rest)
            }
            _ => return None,
        };

        self.stage = Stage::Scheduled(rest);
        Some(order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: Timestamp = Timestamp::from_unix_millis(12 * 60 * 60 * 1000);
    const AT_ONE: Rest = Rest::Until(Timestamp::from_unix_millis(13 * 60 * 60 * 1000));
    const AT_ELEVEN: Rest = Rest::Until(Timestamp::from_unix_millis(11 * 60 * 60 * 1000));

    const NOTHING_LEFT: Situation = Situation {
        seen: false,
        served: false,
        moves: false,
        rests: None,
        now: NOON,
    };
    const WAITS: Situation = Situation {
        rests: Some(Rest::UntilWifi),
        ..NOTHING_LEFT
    };
    const MOVES: Situation = Situation {
        moves: true,
        ..NOTHING_LEFT
    };

    fn seen(situation: Situation) -> Situation {
        Situation {
            seen: true,
            ..situation
        }
    }

    fn served(situation: Situation) -> Situation {
        Situation {
            served: true,
            ..situation
        }
    }

    fn resting(rest: Rest) -> Situation {
        Situation {
            rests: Some(rest),
            ..NOTHING_LEFT
        }
    }

    fn scheduled(rest: Rest) -> WifiJob {
        let mut job = WifiJob::default();

        assert_eq!(job.schedule(rest), Order::Schedule(rest));

        job
    }

    fn running(rest: Rest) -> WifiJob {
        let mut job = scheduled(rest);

        job.began();
        job
    }

    #[test]
    fn nothing_is_asked_of_android_before_the_service_has_ended() {
        let mut job = WifiJob::default();

        for situation in [
            served(WAITS),
            served(MOVES),
            served(resting(AT_ONE)),
            seen(served(WAITS)),
            seen(WAITS),
            seen(MOVES),
            MOVES,
            NOTHING_LEFT,
        ] {
            assert_eq!(job.look_at(situation), None);
            assert!(!job.is_asked_for());
        }
    }

    #[test]
    fn what_never_began_gets_a_job_when_akaru_is_left() {
        for rest in [Rest::UntilWifi, Rest::UntilOnline, AT_ONE] {
            let mut job = WifiJob::default();

            assert_eq!(job.look_at(seen(resting(rest))), None);
            assert_eq!(job.look_at(resting(rest)), Some(Order::Schedule(rest)));
            assert_eq!(job.look_at(resting(rest)), None);
            assert_eq!(job.look_at(seen(resting(rest))), None);
            assert_eq!(job.look_at(seen(MOVES)), Some(Order::Cancel));
        }
    }

    #[test]
    fn a_job_is_held_while_downloads_move_and_finished_after_the_last() {
        let mut job = scheduled(Rest::UntilWifi);

        assert_eq!(job.look_at(WAITS), None);
        assert_eq!(job.look_at(MOVES), None);

        job.began();

        assert_eq!(job.look_at(MOVES), None);
        assert!(!job.holds_for_nothing(MOVES));
        assert_eq!(
            job.look_at(NOTHING_LEFT),
            Some(Order::Finish { again: false })
        );
        assert!(!job.is_asked_for());
        assert_eq!(job.look_at(NOTHING_LEFT), None);
    }

    #[test]
    fn paused_or_removed_downloads_cancel_the_job() {
        for rest in [Rest::UntilWifi, AT_ONE] {
            let mut job = scheduled(rest);

            assert_eq!(job.look_at(NOTHING_LEFT), Some(Order::Cancel));
            assert!(!job.is_asked_for());
        }
    }

    #[test]
    fn a_job_stays_while_akaru_is_open_until_the_service_takes_over() {
        let mut waiting = scheduled(Rest::UntilWifi);
        let mut held = running(Rest::UntilWifi);

        assert_eq!(waiting.look_at(seen(WAITS)), None);
        assert_eq!(waiting.look_at(seen(MOVES)), Some(Order::Cancel));
        assert_eq!(
            held.look_at(seen(MOVES)),
            Some(Order::Finish { again: false })
        );
    }

    #[test]
    fn a_job_android_stopped_is_still_asked_for() {
        let mut job = running(Rest::UntilWifi);

        job.was_stopped();

        assert!(job.is_asked_for());
        assert_eq!(job.look_at(WAITS), None);
        assert_eq!(job.look_at(NOTHING_LEFT), Some(Order::Cancel));

        job.was_stopped();

        assert!(!job.is_asked_for());
    }

    #[test]
    fn a_job_that_moves_nothing_is_tried_again_later() {
        let mut job = running(Rest::UntilWifi);

        assert!(job.holds_for_nothing(WAITS));
        assert_eq!(job.try_later(), Some(Order::Finish { again: true }));
        assert!(job.is_asked_for());
        assert!(!job.holds_for_nothing(WAITS));
        assert_eq!(job.try_later(), None);
    }

    #[test]
    fn a_job_is_planned_anew_when_something_else_is_waited_for() {
        let mut job = scheduled(AT_ONE);

        assert_eq!(job.look_at(resting(AT_ONE)), None);
        assert_eq!(job.look_at(WAITS), Some(Order::Schedule(Rest::UntilWifi)));
        assert_eq!(job.look_at(WAITS), None);
    }

    #[test]
    fn a_job_gives_way_to_a_later_one_and_waits_for_what_is_due() {
        let mut refused_again = running(AT_ELEVEN);
        let mut due = running(AT_ELEVEN);
        let mut without_wifi = running(AT_ELEVEN);

        assert_eq!(refused_again.look_at(MOVES), None);
        assert_eq!(
            refused_again.look_at(resting(AT_ONE)),
            Some(Order::Reschedule(AT_ONE))
        );
        assert!(!refused_again.holds_for_nothing(resting(AT_ONE)));

        assert_eq!(due.look_at(resting(AT_ELEVEN)), None);
        assert!(due.holds_for_nothing(resting(AT_ELEVEN)));

        assert_eq!(
            without_wifi.look_at(WAITS),
            Some(Order::Reschedule(Rest::UntilWifi))
        );
    }
}
