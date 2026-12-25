#[cfg(any(target_os = "ios", test))]
pub mod flight;
#[cfg(any(target_os = "android", test))]
pub mod signs;

use std::{cell::RefCell, rc::Rc, time::Duration};

use akaru_app::Device;
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, VideoData, form};

const WIDEST: (u32, u32) = (239, 100);
const TALLEST: (u32, u32) = (100, 239);
const USUAL: (u32, u32) = (16, 9);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Press {
    Previous,
    Back,
    Play,
    Pause,
    Forward,
    Next,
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

#[cfg_attr(mobile, expect(dead_code))]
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

#[cfg_attr(target_os = "android", expect(dead_code))]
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

    #[cfg(any(target_os = "ios", test))]
    pub fn say_where_the_film_is(&self, elsewhere: bool) {
        let window = self.window.borrow().clone();

        if let Some(ui) = window.and_then(|(ui, _)| ui.upgrade()) {
            ui.global::<VideoData>().set_pip_active(elsewhere);
        }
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

        assert_eq!(presses(last, 5), [Press::Back, Press::Play, Press::Forward]);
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
}
