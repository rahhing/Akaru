use std::time::Duration;

use super::{News, Playback};

const DRIFT: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Asked,
    WillStart,
    DidStart,
    Failed,
    GaveNoAnswer,
    WillReturn,
    Ended,
    DidStop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flight {
    #[default]
    Landed,
    Asked,
    Starting {
        asked: bool,
    },
    Floating,
    Returning,
    Ending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    GoHome,
    Stop,
}

impl Flight {
    pub fn is_landed(self) -> bool {
        self == Self::Landed
    }

    pub fn is_up(self) -> bool {
        !matches!(self, Self::Landed | Self::Asked)
    }

    pub fn take(&mut self, step: Step) -> (&'static [News], Then) {
        const BACK: News = News::Returned { in_one_move: false };

        let (next, news, then): (_, &[News], _) = match (*self, step) {
            (Self::Landed, Step::Asked) => (Self::Asked, &[], Then::Nothing),
            (Self::Landed, Step::DidStart) => (Self::Landed, &[], Then::Stop),
            (Self::Landed | Self::Asked, Step::WillStart) => (
                Self::Starting {
                    asked: *self == Self::Asked,
                },
                &[News::Opened],
                Then::Nothing,
            ),
            (Self::Asked, Step::DidStart) => (Self::Floating, &[News::Opened], Then::GoHome),
            (Self::Asked, Step::Failed) => (Self::Landed, &[News::Refused], Then::Nothing),
            (Self::Asked, Step::GaveNoAnswer) => (Self::Landed, &[News::Refused], Then::Stop),
            (Self::Starting { asked }, Step::DidStart) => (
                Self::Floating,
                &[],
                if asked { Then::GoHome } else { Then::Nothing },
            ),
            (Self::Starting { asked: true }, Step::Failed) => {
                (Self::Landed, &[BACK, News::Refused], Then::Nothing)
            }
            (Self::Starting { asked: true }, Step::GaveNoAnswer) => {
                (Self::Landed, &[BACK, News::Refused], Then::Stop)
            }
            (Self::Starting { asked: true } | Self::Returning, Step::DidStop) => {
                (Self::Landed, &[BACK], Then::Nothing)
            }
            (Self::Starting { asked: false } | Self::Ending, Step::Failed | Step::DidStop)
            | (Self::Floating, Step::DidStop) => (Self::Landed, &[News::Closed], Then::Nothing),
            (Self::Asked, Step::Ended) => (Self::Landed, &[], Then::Stop),
            (Self::Starting { .. } | Self::Floating | Self::Returning, Step::Ended)
            | (Self::Ending, Step::DidStart) => (Self::Ending, &[], Then::Stop),
            (Self::Starting { .. } | Self::Floating, Step::WillReturn) => {
                (Self::Returning, &[], Then::Nothing)
            }
            _ => (*self, &[], Then::Nothing),
        };

        *self = next;

        (news, then)
    }
}

impl Playback {
    pub fn after(self, passed: Duration) -> Self {
        if self.paused {
            self
        } else {
            Self {
                position: self.position + passed,
                ..self
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub length: f64,
    position: f64,
}

impl Span {
    pub fn of(playback: Playback, clock: f64) -> Option<Self> {
        let length = playback.duration.filter(|length| !length.is_zero())?;
        let position = playback.position.min(length).as_secs_f64();

        Some(Self {
            start: clock - position,
            length: length.as_secs_f64(),
            position,
        })
    }

    pub fn is_outdated(sent: Option<Self>, playback: Playback, clock: f64) -> bool {
        let (Some(sent), Some(now)) = (sent, Self::of(playback, clock)) else {
            return sent.is_some() != Self::of(playback, clock).is_some();
        };
        let shown = if playback.paused {
            sent.position
        } else {
            clock - sent.start
        };

        sent.length != now.length || (shown - now.position).abs() > DRIFT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flown(steps: &[Step]) -> (Vec<News>, Then, Flight) {
        let mut flight = Flight::default();
        let mut last = Then::Nothing;

        let news = steps
            .iter()
            .flat_map(|step| {
                let (news, then) = flight.take(*step);

                last = then;
                news
            })
            .copied()
            .collect();

        (news, last, flight)
    }

    const LANDED: News = News::Returned { in_one_move: false };

    #[test]
    fn leaving_opens_the_small_window_and_the_cross_closes_it() {
        let left = [Step::WillStart, Step::DidStart];

        assert_eq!(
            flown(&left),
            (vec![News::Opened], Then::Nothing, Flight::Floating)
        );
        assert_eq!(
            flown(&[&left[..], &[Step::DidStop]].concat()),
            (
                vec![News::Opened, News::Closed],
                Then::Nothing,
                Flight::Landed
            )
        );
    }

    #[test]
    fn the_button_opens_the_small_window_and_leaves_akaru() {
        let pressed = [Step::Asked, Step::WillStart, Step::DidStart];

        assert_eq!(
            flown(&pressed),
            (vec![News::Opened], Then::GoHome, Flight::Floating)
        );
        assert_eq!(
            flown(&[Step::Asked, Step::DidStart]),
            (vec![News::Opened], Then::GoHome, Flight::Floating)
        );
    }

    #[test]
    fn whoever_comes_back_goes_on_watching() {
        let steps = [
            Step::WillStart,
            Step::DidStart,
            Step::WillReturn,
            Step::DidStop,
        ];

        assert_eq!(
            flown(&steps),
            (vec![News::Opened, LANDED], Then::Nothing, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::WillStart, Step::WillReturn, Step::DidStop]),
            (vec![News::Opened, LANDED], Then::Nothing, Flight::Landed)
        );
    }

    #[test]
    fn a_film_that_is_over_closes_its_small_window_and_does_not_return_to_akaru() {
        let over = [
            Step::WillStart,
            Step::DidStart,
            Step::Ended,
            Step::WillReturn,
            Step::DidStop,
        ];

        assert_eq!(
            flown(&over),
            (
                vec![News::Opened, News::Closed],
                Then::Nothing,
                Flight::Landed
            )
        );
        assert_eq!(
            flown(&[Step::WillStart, Step::Ended, Step::DidStart]),
            (vec![News::Opened], Then::Stop, Flight::Ending)
        );
        assert_eq!(
            flown(&[Step::Asked, Step::Ended]),
            (Vec::new(), Then::Stop, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::Ended]),
            (Vec::new(), Then::Nothing, Flight::Landed)
        );
    }

    #[test]
    fn a_small_window_that_does_not_open_is_told_only_to_who_asked() {
        assert_eq!(
            flown(&[Step::Asked, Step::Failed]),
            (vec![News::Refused], Then::Nothing, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::Asked, Step::GaveNoAnswer]),
            (vec![News::Refused], Then::Stop, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::Asked, Step::WillStart, Step::Failed]),
            (
                vec![News::Opened, LANDED, News::Refused],
                Then::Nothing,
                Flight::Landed
            )
        );
        assert_eq!(
            flown(&[Step::WillStart, Step::Failed]),
            (
                vec![News::Opened, News::Closed],
                Then::Nothing,
                Flight::Landed
            )
        );
    }

    #[test]
    fn a_small_window_nobody_expects_is_closed_again() {
        assert_eq!(
            flown(&[Step::DidStart]),
            (Vec::new(), Then::Stop, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::Asked, Step::GaveNoAnswer, Step::DidStart]),
            (vec![News::Refused], Then::Stop, Flight::Landed)
        );
        assert_eq!(
            flown(&[Step::DidStop, Step::WillReturn, Step::Failed]),
            (Vec::new(), Then::Nothing, Flight::Landed)
        );
    }

    #[test]
    fn a_running_film_moves_on_between_two_looks_and_a_paused_one_does_not() {
        let later = Duration::from_secs(5);
        let paused = Playback {
            paused: true,
            ..FILM
        };

        assert_eq!(FILM.after(later).position, Duration::from_secs(95));
        assert_eq!(paused.after(later), paused);
    }

    const FILM: Playback = Playback {
        position: Duration::from_secs(90),
        duration: Some(Duration::from_secs(600)),
        paused: false,
    };

    #[test]
    fn a_film_begins_its_position_before_the_clock() {
        let past_the_end = Playback {
            position: Duration::from_secs(700),
            ..FILM
        };

        let span = Span::of(FILM, 1000.0).unwrap();
        let ended = Span::of(past_the_end, 1000.0).unwrap();

        assert_eq!((span.start, span.length), (910.0, 600.0));
        assert_eq!((ended.start, ended.length), (400.0, 600.0));
    }

    #[test]
    fn what_has_no_length_is_live_until_it_gets_one() {
        let sent = Span::of(FILM, 1000.0);

        for duration in [None, Some(Duration::ZERO)] {
            let live = Playback { duration, ..FILM };

            assert_eq!(Span::of(live, 1000.0), None);
            assert!(!Span::is_outdated(None, live, 1000.0));
            assert!(Span::is_outdated(sent, live, 1000.0));
        }

        assert!(Span::is_outdated(None, FILM, 1000.0));
    }

    #[test]
    fn a_running_film_is_only_told_again_when_the_clock_and_the_film_part() {
        let sent = Span::of(FILM, 1000.0);
        let later = Playback {
            position: Duration::from_secs(100),
            ..FILM
        };
        let longer = Playback {
            duration: Some(Duration::from_secs(1200)),
            ..FILM
        };

        assert!(!Span::is_outdated(sent, later, 1010.0));
        assert!(!Span::is_outdated(sent, later, 1010.2));
        assert!(Span::is_outdated(sent, later, 1012.0));
        assert!(Span::is_outdated(sent, FILM, 1010.0));
        assert!(Span::is_outdated(sent, longer, 1000.0));
    }

    #[test]
    fn a_paused_film_is_only_told_again_after_a_jump() {
        let paused = Playback {
            paused: true,
            ..FILM
        };
        let elsewhere = Playback {
            position: Duration::from_secs(30),
            ..paused
        };
        let sent = Span::of(paused, 1000.0);

        assert!(!Span::is_outdated(sent, paused, 1300.0));
        assert!(Span::is_outdated(sent, elsewhere, 1300.0));
    }
}
