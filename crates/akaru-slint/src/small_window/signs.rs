use std::time::{Duration, Instant};

use super::{News, Press};

const ONE_MOVE: Duration = Duration::from_millis(700);

impl Press {
    const ALL: [Self; 6] = [
        Self::Previous,
        Self::Back,
        Self::Play,
        Self::Pause,
        Self::Forward,
        Self::Next,
    ];

    pub fn number(self) -> i32 {
        self as i32
    }

    pub fn of(number: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|press| press.number() == number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Shrinking,
    Small,
    Large,
    Started,
    Resumed,
    Paused,
    Stopped,
    Refused,
    Forbidden,
}

impl Sign {
    const ALL: [Self; 9] = [
        Self::Shrinking,
        Self::Small,
        Self::Large,
        Self::Started,
        Self::Resumed,
        Self::Paused,
        Self::Stopped,
        Self::Refused,
        Self::Forbidden,
    ];

    pub fn of(number: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|sign| *sign as i32 == number)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Large,
    Shrinking,
    Small,
    Undecided,
}

#[derive(Debug, Default)]
pub struct Switch {
    place: Place,
    resumed: bool,
    stopped: bool,
    hidden: bool,
    covered: Option<Instant>,
}

impl Switch {
    pub fn hear(&mut self, sign: Sign, now: Instant) -> Option<News> {
        match sign {
            Sign::Started => self.stopped = false,
            Sign::Resumed => {
                self.resumed = true;
                self.stopped = false;
            }
            Sign::Paused => self.resumed = false,
            Sign::Stopped => {
                self.resumed = false;
                self.stopped = true;
            }
            _ => {}
        }

        match (self.place, sign) {
            (_, Sign::Refused) => Some(News::Refused),
            (_, Sign::Forbidden) => Some(News::Forbidden),
            (Place::Large, Sign::Shrinking | Sign::Small) => {
                self.place = if sign == Sign::Small {
                    Place::Small
                } else {
                    Place::Shrinking
                };
                self.covered = None;

                Some(News::Opened)
            }
            (Place::Shrinking | Place::Undecided, Sign::Small) => {
                self.place = Place::Small;

                None
            }
            (Place::Small, Sign::Stopped) => {
                self.hidden = true;
                self.covered = Some(now);

                Some(News::Covered)
            }
            (Place::Small, Sign::Started) if self.hidden => {
                self.hidden = false;

                Some(News::Uncovered)
            }
            (Place::Shrinking | Place::Small, Sign::Large) => {
                if self.stopped {
                    Some(self.close(now))
                } else if self.resumed {
                    Some(self.grow(now))
                } else {
                    self.place = Place::Undecided;

                    None
                }
            }
            (Place::Shrinking | Place::Undecided, Sign::Resumed) => Some(self.grow(now)),
            (Place::Shrinking | Place::Undecided, Sign::Stopped) => Some(self.close(now)),
            (Place::Large, Sign::Resumed) if self.was_covered_just_before(now) => {
                Some(self.grow(now))
            }
            _ => None,
        }
    }

    fn was_covered_just_before(&self, now: Instant) -> bool {
        self.covered
            .is_some_and(|covered| now.saturating_duration_since(covered) < ONE_MOVE)
    }

    fn close(&mut self, now: Instant) -> News {
        self.place = Place::Large;
        self.hidden = false;
        self.covered.get_or_insert(now);

        News::Closed
    }

    fn grow(&mut self, now: Instant) -> News {
        let in_one_move = self.was_covered_just_before(now);

        self.place = Place::Large;
        self.hidden = false;
        self.covered = None;

        News::Returned { in_one_move }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN_BETWEEN: Duration = Duration::from_millis(50);

    fn story(signs: &[Sign], pause: Duration) -> Vec<News> {
        let mut switch = Switch::default();
        let mut now = Instant::now();

        signs
            .iter()
            .filter_map(|sign| {
                now += pause;
                switch.hear(*sign, now)
            })
            .collect()
    }

    fn left_and_then(signs: &[Sign], pause: Duration) -> Vec<News> {
        let start = [Sign::Started, Sign::Resumed, Sign::Paused, Sign::Small];

        story(&[&start, signs].concat(), pause)
    }

    #[test]
    fn every_button_keeps_its_number() {
        for press in Press::ALL {
            assert_eq!(Press::of(press.number()), Some(press));
        }

        assert_eq!(Press::of(-1), None);
        assert_eq!(Press::of(6), None);
    }

    #[test]
    fn every_sign_has_the_number_java_gives_it() {
        let java = include_str!(
            "../../../../packaging/android/java/app/akaru/mobile/PictureInPicture.java"
        );

        for sign in Sign::ALL {
            let number = sign as i32;
            let name = format!("{sign:?}").to_uppercase();

            assert!(
                java.contains(&format!(" int {name} = {number};")),
                "{name} is not {number}"
            );
            assert_eq!(Sign::of(number), Some(sign));
        }

        assert_eq!(Sign::of(-1), None);
        assert_eq!(Sign::of(9), None);
    }

    #[test]
    fn every_button_has_the_place_java_gives_it() {
        let java =
            include_str!("../../../../packaging/android/java/app/akaru/mobile/PictureButton.java");

        let places: Vec<_> = Press::ALL
            .into_iter()
            .map(|press| {
                let name = format!("{press:?}").to_uppercase();

                java.find(&format!(" {name}(R.drawable"))
            })
            .collect();

        assert!(places.iter().all(Option::is_some));
        assert!(places.is_sorted());
    }

    #[test]
    fn the_cross_closes_the_film_in_whichever_order_a_maker_says_so() {
        assert_eq!(
            left_and_then(&[Sign::Stopped, Sign::Large], IN_BETWEEN),
            [News::Opened, News::Covered, News::Closed]
        );
        assert_eq!(
            left_and_then(&[Sign::Large, Sign::Stopped], IN_BETWEEN),
            [News::Opened, News::Closed]
        );
    }

    #[test]
    fn akaru_comes_back_in_whichever_order_a_maker_says_so() {
        let back = [News::Opened, News::Returned { in_one_move: false }];

        assert_eq!(
            left_and_then(&[Sign::Large, Sign::Resumed], IN_BETWEEN),
            back
        );
        assert_eq!(
            left_and_then(&[Sign::Resumed, Sign::Large], IN_BETWEEN),
            back
        );
    }

    #[test]
    fn a_stop_in_the_middle_of_growing_is_no_reason_to_stay_silent() {
        let signs = [Sign::Stopped, Sign::Large, Sign::Started, Sign::Resumed];

        assert_eq!(
            left_and_then(&signs, IN_BETWEEN),
            [
                News::Opened,
                News::Covered,
                News::Closed,
                News::Returned { in_one_move: true },
            ]
        );
        assert_eq!(
            left_and_then(&signs, ONE_MOVE),
            [News::Opened, News::Covered, News::Closed]
        );
    }

    #[test]
    fn the_small_window_outlasts_a_dark_screen() {
        let night = [Sign::Stopped, Sign::Started];

        assert_eq!(
            left_and_then(&[&night[..], &night].concat(), ONE_MOVE),
            [
                News::Opened,
                News::Covered,
                News::Uncovered,
                News::Covered,
                News::Uncovered,
            ]
        );
        assert_eq!(
            left_and_then(
                &[&night[..], &[Sign::Large, Sign::Resumed]].concat(),
                ONE_MOVE
            ),
            [
                News::Opened,
                News::Covered,
                News::Uncovered,
                News::Returned { in_one_move: false },
            ]
        );
    }

    #[test]
    fn a_window_that_only_began_to_shrink_grows_again() {
        let begun = [Sign::Resumed, Sign::Paused, Sign::Shrinking];

        assert_eq!(
            story(&[&begun[..], &[Sign::Resumed]].concat(), IN_BETWEEN),
            [News::Opened, News::Returned { in_one_move: false }]
        );
        assert_eq!(
            story(
                &[&begun[..], &[Sign::Small, Sign::Stopped, Sign::Large]].concat(),
                IN_BETWEEN
            ),
            [News::Opened, News::Covered, News::Closed]
        );
    }

    #[test]
    fn leaving_and_coming_back_without_a_small_window_is_no_news() {
        let signs = [
            Sign::Started,
            Sign::Resumed,
            Sign::Paused,
            Sign::Stopped,
            Sign::Started,
            Sign::Resumed,
        ];

        assert!(story(&signs, IN_BETWEEN).is_empty());
    }
}
