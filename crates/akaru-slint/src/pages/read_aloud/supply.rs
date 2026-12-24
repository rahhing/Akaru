use std::{sync::Arc, time::Duration};

use parking_lot::Mutex;
use tokio::sync::Notify;

const PREPARED_CHARACTERS: usize = 240;
const FULL: Duration = Duration::from_secs(60);
const RUNNING_LOW: Duration = Duration::from_secs(20);
const LETTER: Duration = Duration::from_millis(70);
const SPARE: Duration = Duration::from_secs(3);
const SMALL_CORES_TAKE: f32 = 3.0;
const MARGIN: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Supply {
    Steady { sentences: usize },
    Batches,
}

#[derive(Default)]
struct Stock {
    sentences: usize,
    characters: usize,
    made: Duration,
    heard: Duration,
    resting: bool,
    hurried: Option<f32>,
    calm: Option<f32>,
}

impl Stock {
    fn left(&self) -> Duration {
        self.made.saturating_sub(self.heard)
    }

    fn has_room(&mut self, supply: Supply) -> bool {
        match supply {
            Supply::Steady { sentences } => {
                self.sentences < sentences || self.characters < PREPARED_CHARACTERS
            }
            Supply::Batches => {
                let left = self.left();

                if left >= FULL {
                    self.resting = true;
                } else if left <= RUNNING_LOW {
                    self.resting = false;
                }
                !self.resting
            }
        }
    }

    fn work_of_a_calm_second(&self) -> Option<f32> {
        self.calm
            .or_else(|| self.hurried.map(|pace| pace * SMALL_CORES_TAKE))
    }
}

pub(super) struct Ahead {
    stock: Mutex<Stock>,
    freed: Notify,
    supply: Supply,
}

pub(super) struct Place {
    ahead: Arc<Ahead>,
    characters: usize,
}

pub(super) struct Made {
    pub speech: Duration,
    pub pause: Duration,
    pub work: Duration,
    pub unhurried: bool,
}

impl Ahead {
    pub fn new(supply: Supply) -> Arc<Self> {
        Arc::new(Self {
            stock: Mutex::default(),
            freed: Notify::new(),
            supply,
        })
    }

    fn try_take(self: &Arc<Self>, characters: usize) -> Option<Place> {
        let mut stock = self.stock.lock();

        if !stock.has_room(self.supply) {
            return None;
        }
        stock.sentences += 1;
        stock.characters += characters;
        Some(Place {
            ahead: self.clone(),
            characters,
        })
    }

    pub async fn take(self: &Arc<Self>, characters: usize) -> Place {
        loop {
            if let Some(place) = self.try_take(characters) {
                return place;
            }
            self.freed.notified().await;
        }
    }

    pub fn can_take_its_time(&self, characters: usize, speed: f32) -> bool {
        let stock = self.stock.lock();
        let speech = LETTER.mul_f32(characters as f32 / speed);

        stock
            .work_of_a_calm_second()
            .is_some_and(|work| stock.left() >= SPARE + speech.mul_f32(work * MARGIN))
    }

    pub fn made(&self, line: &Made) {
        let mut stock = self.stock.lock();

        stock.made += line.speech + line.pause;

        if line.speech.is_zero() {
            return;
        }

        let pace = line.work.as_secs_f32() / line.speech.as_secs_f32();

        if line.unhurried {
            stock.calm = Some(pace);
        } else {
            stock.hurried = Some(pace);
        }
    }

    pub fn heard(&self, position: Duration) {
        let mut stock = self.stock.lock();

        stock.heard = position;

        if self.supply == Supply::Batches && stock.left() <= RUNNING_LOW {
            self.freed.notify_one();
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut stock = self.ahead.stock.lock();

        stock.sentences -= 1;
        stock.characters -= self.characters;
        self.ahead.freed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Ahead, Made, Supply};

    const LINE: Duration = Duration::from_secs(6);

    fn quick(unhurried: bool) -> Made {
        Made {
            speech: LINE,
            pause: Duration::ZERO,
            work: LINE.mul_f32(0.02),
            unhurried,
        }
    }

    #[test]
    fn a_good_minute_is_made_in_one_go_and_refilled_when_twenty_seconds_are_left() {
        let ahead = Ahead::new(Supply::Batches);
        let mut places = Vec::new();

        let mut fill = || {
            let before = places.len();

            while let Some(place) = ahead.try_take(90) {
                places.push(place);
                ahead.made(&quick(false));
            }
            places.len() - before
        };

        assert_eq!(fill(), 10);

        for second in 1..40 {
            ahead.heard(Duration::from_secs(second));

            assert_eq!(fill(), 0, "after {second} seconds");
        }

        ahead.heard(Duration::from_secs(40));

        assert_eq!(fill(), 7);
        assert_eq!(fill(), 0);
    }

    #[test]
    fn a_batch_does_not_wait_for_the_lines_that_were_heard() {
        let ahead = Ahead::new(Supply::Batches);
        let place = ahead.try_take(90).unwrap();

        ahead.made(&Made {
            speech: Duration::from_secs(61),
            ..quick(false)
        });
        drop(place);

        assert!(ahead.try_take(90).is_none());
    }

    #[test]
    fn the_other_voices_keep_a_steady_number_of_lines_ready() {
        let ahead = Ahead::new(Supply::Steady { sentences: 2 });

        let first = ahead.try_take(150).unwrap();
        let _second = ahead.try_take(150).unwrap();

        assert!(ahead.try_take(10).is_none());

        drop(first);

        assert!(ahead.try_take(10).is_some());
    }

    #[test]
    fn a_line_takes_its_time_only_when_the_speech_that_waits_outlasts_the_work() {
        let ahead = Ahead::new(Supply::Steady { sentences: 2 });
        let slow = |unhurried, work: f32| Made {
            work: LINE.mul_f32(work),
            ..quick(unhurried)
        };

        assert!(!ahead.can_take_its_time(80, 1.0));

        ahead.made(&slow(false, 0.3));

        assert!(!ahead.can_take_its_time(80, 1.0));

        ahead.made(&slow(false, 0.3));

        assert!(ahead.can_take_its_time(80, 1.0));
        assert!(!ahead.can_take_its_time(200, 1.0));

        ahead.made(&slow(true, 2.5));

        assert!(!ahead.can_take_its_time(80, 1.0));

        ahead.heard(Duration::from_secs(15));

        assert!(!ahead.can_take_its_time(10, 1.0));
    }
}
