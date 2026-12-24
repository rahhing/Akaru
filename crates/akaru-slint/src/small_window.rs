use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::Device;
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, VideoData, form};

const WIDEST: (u32, u32) = (239, 100);
const TALLEST: (u32, u32) = (100, 239);
const USUAL: (u32, u32) = (16, 9);
const ONE_MOVE: Duration = Duration::from_millis(700);
const DRIFT: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Press {
    Previous,
    Back,
    Play,
    Pause,
    Forward,
    Next,
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    pub plays: bool,
    pub seeks: bool,
    pub live: bool,
    pub has_next: bool,
    pub has_previous: bool,
}

pub fn presses(can: Abilities, room: usize) -> Vec<Press> {
    let play = if can.plays { Press::Pause } else { Press::Play };
    let jumps = can.seeks && !can.live;

    let mut presses: Vec<_> = [
        (play, true),
        (Press::Back, jumps),
        (Press::Forward, jumps),
        (Press::Next, can.has_next),
        (Press::Previous, can.live && can.has_previous),
    ]
    .into_iter()
    .filter_map(|(press, offered)| offered.then_some(press))
    .take(room)
    .collect();

    presses.sort_unstable();
    presses
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Film {
    pub plays: bool,
    pub opens_by_itself: bool,
    pub shape: (u32, u32),
    pub picture: Area,
    pub presses: Vec<Press>,
}

fn is_wider((width, height): (u32, u32), than: (u32, u32)) -> bool {
    u64::from(width) * u64::from(than.1) > u64::from(than.0) * u64::from(height)
}

pub fn shape(size: (u32, u32)) -> (u32, u32) {
    if size.0 == 0 || size.1 == 0 {
        USUAL
    } else if is_wider(size, WIDEST) {
        WIDEST
    } else if is_wider(TALLEST, size) {
        TALLEST
    } else {
        size
    }
}

pub fn picture_in([x, y, width, height]: [f32; 4], size: (u32, u32), filled: bool) -> Area {
    let ratio = if size.0 == 0 || size.1 == 0 {
        USUAL.0 as f32 / USUAL.1 as f32
    } else {
        size.0 as f32 / size.1 as f32
    };
    let (shown_width, shown_height) = if filled {
        (width, height)
    } else {
        (width.min(height * ratio), height.min(width / ratio))
    };

    let left = x + (width - shown_width) / 2.0;
    let top = y + (height - shown_height) / 2.0;

    Area {
        left: left.round() as i32,
        top: top.round() as i32,
        right: (left + shown_width).round() as i32,
        bottom: (top + shown_height).round() as i32,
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
        Self::ALL
            .into_iter()
            .find(|sign| *sign as i32 == number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Opened,
    Covered,
    Uncovered,
    Returned { in_one_move: bool },
    Closed,
    Refused,
    Forbidden,
    Pressed(Press),
    Jumped { micros: i64 },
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Asked,
    WillStart,
    DidStart,
    Failed,
    GaveNoAnswer,
    WillReturn,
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
        matches!(
            self,
            Self::Starting { .. } | Self::Floating | Self::Returning
        )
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
            (Self::Starting { asked: false }, Step::Failed | Step::DidStop)
            | (Self::Floating, Step::DidStop) => (Self::Landed, &[News::Closed], Then::Nothing),
            (Self::Starting { .. } | Self::Floating, Step::WillReturn) => {
                (Self::Returning, &[], Then::Nothing)
            }
            _ => (*self, &[], Then::Nothing),
        };

        *self = next;

        (news, then)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interface {
    GivesWay,
    StaysBehind,
}

pub type Listener = Rc<dyn Fn(News)>;

#[derive(Default)]
pub struct Audience {
    window: RefCell<Option<(Weak<AppWindow>, Device)>>,
    player: RefCell<Option<Listener>>,
}

impl Audience {
    pub fn seat(&self, ui: &AppWindow, device: &Device) {
        self.window.replace(Some((ui.as_weak(), device.clone())));
    }

    pub fn listen(&self, player: Option<Listener>) {
        self.player.replace(player);
    }

    pub fn tell(&self, news: News, interface: Interface) {
        let window = self.window.borrow().clone();
        let player = self.player.borrow().clone();

        if let Some((ui, device)) = window
            && let Some(ui) = ui.upgrade()
        {
            settle(&ui, &device, news, interface);
        }
        if let Some(player) = player {
            player(news);
        }
    }
}

fn settle(ui: &AppWindow, device: &Device, news: News, interface: Interface) {
    let video = ui.global::<VideoData>();
    let gives_way = interface == Interface::GivesWay;

    match news {
        News::Opened => {
            video.set_small_window(true);
            device.watch_in_small_window(true);

            if gives_way {
                form::show_seen(ui, false);
            }
        }
        News::Covered => device.watch_in_small_window(false),
        News::Uncovered => device.watch_in_small_window(true),
        News::Returned { .. } => {
            video.set_small_window(false);

            if gives_way {
                form::show_seen(ui, true);
            }

            device.watch_in_small_window(false);
        }
        News::Closed => {
            video.set_small_window(false);
            device.watch_in_small_window(false);
        }
        News::Refused | News::Forbidden | News::Pressed(_) | News::Jumped { .. } => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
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

    const EPISODE: Abilities = Abilities {
        plays: true,
        seeks: true,
        live: false,
        has_next: true,
        has_previous: true,
    };
    const CHANNEL: Abilities = Abilities {
        live: true,
        ..EPISODE
    };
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
    fn the_buttons_that_matter_most_stay_when_there_is_little_room() {
        assert_eq!(
            presses(EPISODE, 5),
            [Press::Back, Press::Pause, Press::Forward, Press::Next]
        );
        assert_eq!(
            presses(EPISODE, 3),
            [Press::Back, Press::Pause, Press::Forward]
        );
        assert_eq!(presses(EPISODE, 1), [Press::Pause]);
        assert!(presses(EPISODE, 0).is_empty());
    }

    #[test]
    fn a_paused_film_without_a_next_one_offers_to_play() {
        let last = Abilities {
            plays: false,
            has_next: false,
            ..EPISODE
        };

        assert_eq!(
            presses(last, 5),
            [Press::Back, Press::Play, Press::Forward]
        );
    }

    #[test]
    fn live_television_changes_channels_and_never_jumps() {
        assert_eq!(
            presses(CHANNEL, 3),
            [Press::Previous, Press::Pause, Press::Next]
        );
        assert_eq!(
            presses(
                Abilities {
                    has_next: false,
                    has_previous: false,
                    ..CHANNEL
                },
                3
            ),
            [Press::Pause]
        );
    }

    #[test]
    fn a_stream_that_cannot_jump_offers_no_jumps() {
        let stream = Abilities {
            seeks: false,
            ..EPISODE
        };

        assert_eq!(presses(stream, 3), [Press::Pause, Press::Next]);
    }

    #[test]
    fn shapes_stay_within_what_android_accepts() {
        for size in [(1920, 1080), (640, 480), (1080, 1920), (2390, 1000)] {
            assert_eq!(shape(size), size);
        }

        assert_eq!(shape((2760, 1000)), WIDEST);
        assert_eq!(shape((1000, 2391)), TALLEST);
        assert_eq!(shape((u32::MAX, 1)), WIDEST);
        assert_eq!(shape((0, 1080)), USUAL);
        assert_eq!(shape((1920, 0)), USUAL);
    }

    #[test]
    fn the_picture_is_where_the_film_is_and_not_its_black_edges() {
        let screen = [0.0, 0.0, 2400.0, 1080.0];
        let hand = [0.0, 96.0, 1080.0, 608.0];

        assert_eq!(
            picture_in(screen, (1920, 1080), false),
            Area {
                left: 240,
                top: 0,
                right: 2160,
                bottom: 1080,
            }
        );
        assert_eq!(
            picture_in(hand, (2390, 1000), false),
            Area {
                left: 0,
                top: 174,
                right: 1080,
                bottom: 626,
            }
        );
        assert_eq!(
            picture_in(screen, (1920, 1080), true),
            Area {
                left: 0,
                top: 0,
                right: 2400,
                bottom: 1080,
            }
        );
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
