use super::Transfers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Schedule,
    Cancel,
    Finish { again: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Unasked,
    Scheduled,
    Running,
}

#[derive(Clone, Copy, Debug)]
pub struct Situation {
    pub seen: bool,
    pub moves: bool,
    pub waits: bool,
}

impl Situation {
    pub fn of(transfers: &Transfers, seen: bool) -> Self {
        Self {
            seen,
            moves: transfers.notice().is_some(),
            waits: transfers.waits_for_wifi(),
        }
    }

    fn needs_a_job(self) -> bool {
        if self.seen {
            self.waits && !self.moves
        } else {
            self.waits || self.moves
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
        self.stage == Stage::Running && !now.moves
    }

    pub fn schedule(&mut self) -> Order {
        self.stage = Stage::Scheduled;
        Order::Schedule
    }

    pub fn began(&mut self) {
        self.stage = Stage::Running;
    }

    pub fn was_stopped(&mut self) {
        if self.stage == Stage::Running {
            self.stage = Stage::Scheduled;
        }
    }

    pub fn try_later(&mut self) -> Option<Order> {
        (self.stage == Stage::Running).then(|| {
            self.stage = Stage::Scheduled;
            Order::Finish { again: true }
        })
    }

    pub fn look_at(&mut self, now: Situation) -> Option<Order> {
        if now.needs_a_job() {
            return None;
        }

        match std::mem::take(&mut self.stage) {
            Stage::Unasked => None,
            Stage::Scheduled => Some(Order::Cancel),
            Stage::Running => Some(Order::Finish { again: false }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAITS: Situation = Situation {
        seen: false,
        moves: false,
        waits: true,
    };
    const MOVES: Situation = Situation {
        seen: false,
        moves: true,
        waits: false,
    };
    const NOTHING_LEFT: Situation = Situation {
        seen: false,
        moves: false,
        waits: false,
    };

    fn seen(situation: Situation) -> Situation {
        Situation {
            seen: true,
            ..situation
        }
    }

    fn scheduled() -> WifiJob {
        let mut job = WifiJob::default();

        assert_eq!(job.schedule(), Order::Schedule);

        job
    }

    fn running() -> WifiJob {
        let mut job = scheduled();

        job.began();
        job
    }

    #[test]
    fn nothing_is_asked_of_android_before_the_service_has_ended() {
        let mut job = WifiJob::default();

        for situation in [WAITS, MOVES, NOTHING_LEFT, seen(WAITS), seen(MOVES)] {
            assert_eq!(job.look_at(situation), None);
            assert!(!job.is_asked_for());
        }
    }

    #[test]
    fn a_job_is_held_while_downloads_move_and_finished_after_the_last() {
        let mut job = scheduled();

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
        let mut job = scheduled();

        assert_eq!(job.look_at(NOTHING_LEFT), Some(Order::Cancel));
        assert!(!job.is_asked_for());
    }

    #[test]
    fn a_job_stays_while_akaru_is_open_until_the_service_takes_over() {
        let mut waiting = scheduled();
        let mut held = running();

        assert_eq!(waiting.look_at(seen(WAITS)), None);
        assert_eq!(waiting.look_at(seen(MOVES)), Some(Order::Cancel));
        assert_eq!(
            held.look_at(seen(MOVES)),
            Some(Order::Finish { again: false })
        );
    }

    #[test]
    fn a_job_android_stopped_is_still_asked_for() {
        let mut job = running();

        job.was_stopped();

        assert!(job.is_asked_for());
        assert_eq!(job.look_at(WAITS), None);
        assert_eq!(job.look_at(NOTHING_LEFT), Some(Order::Cancel));

        job.was_stopped();

        assert!(!job.is_asked_for());
    }

    #[test]
    fn a_job_that_moves_nothing_is_tried_again_later() {
        let mut job = running();

        assert!(job.holds_for_nothing(WAITS));
        assert_eq!(job.try_later(), Some(Order::Finish { again: true }));
        assert!(job.is_asked_for());
        assert!(!job.holds_for_nothing(WAITS));
        assert_eq!(job.try_later(), None);
    }
}
