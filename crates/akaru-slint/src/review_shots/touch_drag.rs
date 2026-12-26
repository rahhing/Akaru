use std::time::Duration;

use akaru_app::SettingsTab;
use i_slint_core::{
    input::TouchPhase,
    items::{Flickable, ItemRc},
    lengths::{LogicalPoint, LogicalRect, LogicalVector},
};
use slint::{ComponentHandle, PhysicalSize};

use super::{
    Card, FRAME, LAID_TABLET, PHONE, TABLET, TALLEST_BUTTON, Walk, clickables, every_item,
    is_a_text, label, placed, scroll_of, shown, step,
};
use crate::{
    BackdropSpotlightData, HomeData, PageKind, PlaybackFailure, TitleMenu, navigation::Page,
};

const TAP_ROOM: f32 = 10.0;
const LENGTH: f32 = 130.0;
const SLANTS: [f32; 3] = [15.0, 30.0, 40.0];
const FAST: Duration = Duration::from_millis(96);
const SLOW: Duration = Duration::from_millis(480);
const SHORT_BREAK: Duration = Duration::from_millis(96);
const FINGER_RESTS: [Duration; 4] = [
    Duration::from_millis(200),
    Duration::from_millis(440),
    Duration::from_millis(600),
    Duration::from_millis(1500),
];
const LONGER_THAN_A_HOLD: Duration = Duration::from_millis(650);
const STILL_FRAMES: usize = 30;
const MOST_FRAMES: usize = 400;
const NEARLY: f32 = 0.6;
const LONGEST_STEP: f32 = 60.0;
const FLICKS: usize = 4;

#[derive(Clone, Copy, Debug)]
struct Pull {
    sideways: bool,
    slant: f32,
    ahead: f32,
    time: Duration,
}

impl Pull {
    fn way(self) -> LogicalVector {
        let (aside, ahead) = self.slant.to_radians().sin_cos();

        let (ahead, aside) = (ahead * self.ahead * LENGTH, aside * LENGTH);

        if self.sideways {
            LogicalVector::new(ahead, aside)
        } else {
            LogicalVector::new(aside, ahead)
        }
    }

    fn along(self, way: LogicalVector) -> f32 {
        if self.sideways { way.x } else { way.y }
    }
}

struct Seen {
    finger: f32,
    follower: f32,
    other: f32,
}

fn runs_alone(test: &str) -> bool {
    super::runs_alone(&format!("drag::{test}"))
}

fn slanted_pulls(sideways: bool) -> impl Iterator<Item = Pull> {
    [FAST, SLOW].into_iter().flat_map(move |time| {
        SLANTS.into_iter().flat_map(move |slant| {
            [(-1.0, slant), (1.0, slant), (-1.0, -slant), (1.0, -slant)].map(
                move |(ahead, slant)| Pull {
                    sideways,
                    slant,
                    ahead,
                    time,
                },
            )
        })
    })
}

fn furthest_apart(seen: &[Seen]) -> Option<f32> {
    let first = seen
        .iter()
        .position(|now| (now.follower - seen[0].follower).abs() > 0.01)?;
    let begun = &seen[first];

    seen[first..]
        .iter()
        .map(|now| ((now.follower - begun.follower) - (now.finger - begun.finger)).abs())
        .max_by(f32::total_cmp)
}

fn begins_after(seen: &[Seen]) -> f32 {
    seen.iter()
        .take_while(|now| (now.follower - seen[0].follower).abs() <= 0.01)
        .last()
        .map_or(0.0, |now| now.finger.abs())
}

impl Walk {
    fn pull(
        &self,
        from: LogicalPoint,
        way: LogicalVector,
        time: Duration,
        mut see: impl FnMut(LogicalVector),
    ) {
        let steps = (time.as_millis() / FRAME.as_millis()) as u16;

        self.touch(from, TouchPhase::Started);
        see(LogicalVector::zero());

        for step in 1..=steps {
            let along = way * (f32::from(step) / f32::from(steps));

            self.touch(from + along, TouchPhase::Moved);
            see(along);
        }

        self.touch(from + way, TouchPhase::Ended);
    }

    fn flick_aside(&self, from: LogicalPoint, across: f32) {
        self.pull(from, LogicalVector::new(across, across * 0.1), FAST, |_| {});
    }

    fn comes_to_rest(&self) -> bool {
        let mut still = 0;

        (0..MOST_FRAMES).any(|_| {
            still = if step(&self.pump, FRAME).redraws == 0 {
                still + 1
            } else {
                0
            };
            still == STILL_FRAMES
        })
    }

    fn opened_something(&self, page: PageKind) -> bool {
        self.ui.get_page() != page
            || self.ui.global::<TitleMenu>().get_open()
            || self.ui.global::<PlaybackFailure>().get_visible()
    }

    fn page(&self) -> f32 {
        scroll_of(&self.page_scroller().unwrap()).1
    }

    fn leave_the_top(&self) {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        let start = LogicalPoint::new(width * 0.51, height * 0.66);

        while self.page() > -LENGTH * 1.2 {
            self.drag(start, 0.0, -LENGTH);
        }
    }

    fn row(&self) -> f32 {
        self.pull_to_a_shelf().unwrap().at.y - self.page()
    }

    fn cards_in(&self, row: f32) -> Vec<Card> {
        let middle = row + self.page();

        self.cards()
            .into_iter()
            .filter(|card| {
                (card.at.y - middle).abs() < 1.0
                    && card.size.height > TALLEST_BUTTON
                    && !card.name.is_empty()
            })
            .collect()
    }

    fn middle_card(&self, row: f32) -> Card {
        let middle = self.size.width as f32 / 2.0;

        self.cards_in(row)
            .into_iter()
            .min_by(|a, b| {
                let aside = |card: &Card| (card.at.x - middle).abs();

                aside(a).total_cmp(&aside(b))
            })
            .unwrap()
    }

    fn item_of(&self, card: &Card) -> ItemRc {
        let away = |item: &ItemRc| (placed(item).center() - card.at).length();

        every_item(&self.ui)
            .into_iter()
            .filter(|item| label(item) == card.name)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
            .unwrap()
    }

    fn left_edge(&self, row: f32) -> f32 {
        clickables(&every_item(&self.ui))
            .iter()
            .map(|clickable| placed(&clickable.item))
            .filter(|place| {
                (place.center().y - row - self.page()).abs() < 1.0
                    && place.height() > TALLEST_BUTTON
            })
            .map(|place| place.origin.x)
            .filter(|left| *left > -1.0)
            .min_by(f32::total_cmp)
            .unwrap()
    }

    fn large_words(&self, words: &str) -> Option<LogicalRect> {
        every_item(&self.ui)
            .iter()
            .filter(|item| is_a_text(item) && item.is_visible() && label(item) == words)
            .map(placed)
            .max_by(|a, b| a.height().total_cmp(&b.height()))
    }

    fn strip(&self) -> Option<ItemRc> {
        self.flickables().find(|item| {
            let flick = item.downcast::<Flickable>().unwrap();
            let rect = shown(item);

            flick.as_pin_ref().content_width().get() > rect.width() + LENGTH
                && rect.height() < TALLEST_BUTTON
        })
    }
}

fn one_thing_follows(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut wrong = Vec::new();
    let mut furthest = 0.0_f32;

    walk.settle();
    walk.leave_the_top();

    let row = walk.row();
    let margin = walk.left_edge(row);

    walk.drag(walk.middle_card(row).at, -LENGTH * 2.0, 0.0);
    walk.drag(walk.middle_card(row).at, -LENGTH, 0.0);

    for pull in slanted_pulls(true).chain(slanted_pulls(false)) {
        let card = walk.middle_card(row);
        let item = walk.item_of(&card);
        let scroller = walk.page_scroller().unwrap();
        let mut seen = Vec::new();

        let look = |way: LogicalVector| {
            let (aside, page) = (placed(&item).origin.x, scroll_of(&scroller).1);

            let (follower, other) = if pull.sideways {
                (aside, page)
            } else {
                (page, aside)
            };

            Seen {
                finger: pull.along(way),
                follower,
                other,
            }
        };

        walk.pull(card.at, pull.way(), pull.time, |way| seen.push(look(way)));

        let rests = walk.comes_to_rest();
        let resting = walk.left_edge(row);
        let end = look(pull.way());

        let apart = furthest_apart(&seen);
        let begins = begins_after(&seen);
        let held_still = seen
            .iter()
            .chain([&end])
            .all(|now| (now.other - seen[0].other).abs() < 0.01);

        furthest = furthest.max(apart.unwrap_or_default());

        if apart.is_none_or(|apart| apart > NEARLY) || begins > TAP_ROOM + NEARLY {
            wrong.push(format!(
                "{pull:?} follows after {begins} and is {apart:?} apart"
            ));
        }

        if !held_still {
            wrong.push(format!("{pull:?} moves two things"));
        }

        if !rests {
            wrong.push(format!("{pull:?} never rests"));
        }

        if (resting - margin).abs() > NEARLY {
            wrong.push(format!("{pull:?} rests at {resting}, a card at {margin}"));
        }

        if walk.opened_something(PageKind::Home) {
            wrong.push(format!("{pull:?} opens something"));
            walk.go_home();
        }
    }

    println!("the content is at most {furthest} px away from the finger");

    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_slanted_finger_moves_one_thing_on_a_phone() {
    if runs_alone("a_slanted_finger_moves_one_thing_on_a_phone") {
        one_thing_follows(PHONE);
    }
}

#[test]
fn a_slanted_finger_moves_one_thing_on_a_tablet() {
    if runs_alone("a_slanted_finger_moves_one_thing_on_a_tablet") {
        one_thing_follows(TABLET);
    }
}

#[test]
fn a_slanted_finger_moves_one_thing_on_a_laid_tablet() {
    if runs_alone("a_slanted_finger_moves_one_thing_on_a_laid_tablet") {
        one_thing_follows(LAID_TABLET);
    }
}

#[test]
fn the_next_title_comes_along_with_its_words() {
    if !runs_alone("the_next_title_comes_along_with_its_words") {
        return;
    }

    let walk = Walk::new(PHONE);
    let spotlight = walk.ui.global::<BackdropSpotlightData>();
    let home = walk.ui.global::<HomeData>();
    let width = walk.size.width as f32;

    walk.settle();

    assert!(spotlight.get_count() > 1);

    for pull in slanted_pulls(true) {
        let title = spotlight.get_item().title;
        let page = walk.page();

        let next = if pull.ahead < 0.0 {
            home.get_after().title
        } else {
            home.get_before().title
        };

        let words = walk.large_words(&title).unwrap();
        let from = LogicalPoint::new(width / 2.0, words.origin.y - LENGTH);
        let mut seen = Vec::new();
        let mut last = 0.0;

        assert!(!next.is_empty() && next != title, "{title} and {next}");

        walk.pull(from, pull.way(), pull.time, |way| {
            let shown = walk.large_words(&title).unwrap().origin.x;
            let coming = walk.large_words(&next).unwrap();

            if pull.time == SLOW && pull.slant == SLANTS[1] {
                let at = from + way;

                walk.take(
                    "drag",
                    &format!("{:02}-{:.0}-{:.0}", seen.len(), at.x, at.y),
                );
            }

            last = coming.origin.x;
            seen.push(Seen {
                finger: way.x,
                follower: shown,
                other: coming.origin.x - shown,
            });
        });

        let apart = furthest_apart(&seen).unwrap();
        let pitch = seen[0].other;
        let mut jumps = 0.0_f32;

        assert!(apart < NEARLY, "{pull:?}: {apart} px apart");
        assert!(begins_after(&seen) < TAP_ROOM + NEARLY, "{pull:?}");
        assert!(
            pitch.abs() <= width + NEARLY && pitch * pull.ahead < 0.0,
            "{pull:?}: {pitch}"
        );
        assert!(
            seen.iter().all(|now| (now.other - pitch).abs() < NEARLY),
            "{pull:?}: the words of both titles move apart"
        );

        for _ in 0..STILL_FRAMES * 2 {
            let now = walk.large_words(&next).unwrap().origin.x;

            jumps = jumps.max((now - last).abs());
            last = now;
            step(&walk.pump, FRAME);
        }

        assert!(jumps < LONGEST_STEP, "{pull:?}: {next} jumps {jumps} px");
        assert!(walk.comes_to_rest(), "{pull:?}");
        assert_eq!(spotlight.get_item().title, next, "{pull:?}");
        assert_eq!(
            walk.large_words(&next).unwrap().origin.x,
            words.origin.x,
            "{pull:?}"
        );
        assert_eq!(walk.page(), page, "{pull:?}");
        assert!(!walk.opened_something(PageKind::Home), "{pull:?}");
    }
}

#[test]
fn quick_flicks_turn_one_title_each() {
    if !runs_alone("quick_flicks_turn_one_title_each") {
        return;
    }

    let walk = Walk::new(PHONE);
    let spotlight = walk.ui.global::<BackdropSpotlightData>();

    walk.settle();

    let count = spotlight.get_count() as usize;
    let words = walk.large_words(&spotlight.get_item().title).unwrap();
    let from = LogicalPoint::new(walk.size.width as f32 * 0.7, words.origin.y - LENGTH);
    let first = spotlight.get_index() as usize;

    for _ in 0..FLICKS {
        walk.flick_aside(from, -LENGTH);
        walk.wait(SHORT_BREAK);
    }

    assert!(walk.comes_to_rest());
    assert_eq!(
        spotlight.get_index() as usize,
        (first + FLICKS) % count,
        "{count} titles"
    );
    assert_eq!(
        walk.large_words(&spotlight.get_item().title)
            .unwrap()
            .origin
            .x,
        words.origin.x
    );
    assert!(!walk.opened_something(PageKind::Home));
}

fn a_touch_catches(size: PhysicalSize) {
    let walk = Walk::new(size);
    let height = size.height as f32;

    walk.settle();
    walk.leave_the_top();

    let row = walk.row();
    let margin = walk.left_edge(row);
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);

    walk.flick_aside(card.at, -LENGTH);
    walk.wait(SHORT_BREAK);

    let gliding = placed(&item).origin.x;

    walk.touch(card.at, TouchPhase::Started);

    let caught = placed(&item).origin.x;

    walk.wait(SHORT_BREAK);

    let resting = placed(&item).origin.x;

    walk.touch(card.at, TouchPhase::Ended);

    assert!(gliding < card.at.x - LENGTH, "{gliding} from {:?}", card.at);
    assert!((caught - gliding).abs() < LONGEST_STEP);
    assert_eq!(resting, caught, "the row runs on below the finger");
    assert!(walk.comes_to_rest());
    assert!((walk.left_edge(row) - margin).abs() < NEARLY);
    assert!(
        !walk.opened_something(PageKind::Home),
        "catching a row opens a card"
    );

    let start = LogicalPoint::new(size.width as f32 / 2.0, height * 0.7);
    let way = LogicalVector::new(4.0, -LENGTH);

    walk.pull(start, way, FAST, |_| {});
    walk.wait(Duration::from_millis(48));

    let gliding = walk.page();

    walk.touch(start, TouchPhase::Started);
    walk.wait(SHORT_BREAK);

    let caught = walk.page();

    walk.touch(start, TouchPhase::Ended);

    assert!(walk.comes_to_rest());
    assert!((caught - gliding).abs() < LONGEST_STEP);
    assert_eq!(walk.page(), caught, "the page runs on below the finger");
    assert!(
        !walk.opened_something(PageKind::Home),
        "catching a page opens a card"
    );

    walk.tap(walk.pull_to_a_shelf().unwrap().at);

    assert!(
        walk.opened_something(PageKind::Home),
        "the next tap is lost"
    );
}

#[test]
fn a_touch_catches_what_glides_on_a_phone_and_opens_nothing() {
    if runs_alone("a_touch_catches_what_glides_on_a_phone_and_opens_nothing") {
        a_touch_catches(PHONE);
    }
}

#[test]
fn a_touch_catches_what_glides_on_a_laid_tablet_and_opens_nothing() {
    if runs_alone("a_touch_catches_what_glides_on_a_laid_tablet_and_opens_nothing") {
        a_touch_catches(LAID_TABLET);
    }
}

#[test]
fn a_row_gives_way_at_its_ends_and_comes_back() {
    if !runs_alone("a_row_gives_way_at_its_ends_and_comes_back") {
        return;
    }

    let walk = Walk::new(PHONE);

    walk.settle();
    walk.leave_the_top();

    let row = walk.row();
    let margin = walk.left_edge(row);
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);
    let before = placed(&item).origin.x;
    let mut furthest = 0.0_f32;

    walk.pull(card.at, LogicalVector::new(LENGTH, 0.0), SLOW, |_| {
        furthest = furthest.max(placed(&item).origin.x - before);
    });

    assert!(
        (TAP_ROOM..LENGTH * 0.6).contains(&furthest),
        "{furthest} px"
    );
    assert!(walk.comes_to_rest());
    assert_eq!(placed(&item).origin.x, before);
    assert_eq!(walk.left_edge(row), margin);

    for _ in 0..FLICKS * 3 {
        walk.flick_aside(walk.middle_card(row).at, -LENGTH * 1.4);
        walk.wait(SHORT_BREAK);
    }

    assert!(walk.comes_to_rest());

    let last = walk.cards_in(row).pop().unwrap();
    let right = last.at.x + last.size.width / 2.0;

    assert!(
        (walk.size.width as f32 - margin - right).abs() < NEARLY,
        "the row ends at {right}"
    );
    assert!(!walk.opened_something(PageKind::Home));
}

#[test]
fn a_held_card_keeps_its_row_where_it_is() {
    if !runs_alone("a_held_card_keeps_its_row_where_it_is") {
        return;
    }

    let walk = Walk::new(PHONE);
    let menu = walk.ui.global::<TitleMenu>();

    walk.settle();
    walk.leave_the_top();

    let row = walk.row();
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);
    let place = || (placed(&item).origin.x, walk.page());
    let before = place();

    for aside in [
        LogicalVector::new(-LENGTH, 0.0),
        LogicalVector::new(0.0, -LENGTH),
    ] {
        walk.touch(card.at, TouchPhase::Started);
        walk.wait(LONGER_THAN_A_HOLD);

        assert!(menu.get_open());

        for step in 1..=10_u8 {
            walk.touch(
                card.at + aside * (f32::from(step) / 10.0),
                TouchPhase::Moved,
            );
        }

        assert_eq!(place(), before);

        walk.touch(card.at + aside, TouchPhase::Ended);

        assert!(menu.get_open());
        assert_eq!(place(), before);

        menu.set_open(false);

        assert!(walk.comes_to_rest());
    }

    walk.drag(card.at, -LENGTH, 0.0);

    assert!(before.0 - place().0 > LENGTH / 2.0);
}

#[test]
fn a_page_follows_a_finger_that_rested_on_it() {
    if !runs_alone("a_page_follows_a_finger_that_rested_on_it") {
        return;
    }

    let walk = Walk::new(PHONE);
    let mut stuck = Vec::new();

    walk.settle();
    walk.open(Page::Settings(SettingsTab::Player), PageKind::Settings);

    let height = walk.size.height as f32;

    for (rest, down) in FINGER_RESTS
        .into_iter()
        .flat_map(|rest| [(rest, -LENGTH), (rest, LENGTH)])
    {
        for control in clickables(&every_item(&walk.ui))
            .iter()
            .map(|control| control.rect.center())
            .filter(|at| (height * 0.35..height * 0.65).contains(&at.y))
            .take(2)
        {
            let before = walk.page();

            walk.touch(control, TouchPhase::Started);
            walk.wait(rest);

            for step in 1..=10_u8 {
                let along = LogicalVector::new(0.0, down * f32::from(step) / 10.0);

                walk.touch(control + along, TouchPhase::Moved);
            }

            let moved = walk.page() - before;
            let wanted = (before + down - TAP_ROOM * down.signum()).min(0.0) - before;

            walk.touch(control + LogicalVector::new(0.0, down), TouchPhase::Ended);

            if (moved - wanted).abs() > 3.0 {
                stuck.push(format!(
                    "after {rest:?} at {control:?} the page moves {moved} of {wanted}"
                ));
            }

            if !walk.comes_to_rest() || walk.ui.get_page() != PageKind::Settings {
                stuck.push(format!("after {rest:?} at {control:?} something opens"));
                walk.open(Page::Settings(SettingsTab::Player), PageKind::Settings);
            }
        }
    }

    assert!(stuck.is_empty(), "{stuck:#?}");
}

#[test]
fn a_second_finger_makes_no_row_jump() {
    if !runs_alone("a_second_finger_makes_no_row_jump") {
        return;
    }

    let walk = Walk::new(PHONE);

    walk.settle();
    walk.leave_the_top();

    let row = walk.row();
    let margin = walk.left_edge(row);
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);
    let place = || placed(&item).origin.x;
    let below = LogicalPoint::new(60.0, 160.0);
    let aside = |x: f32| LogicalPoint::new(card.at.x - x, card.at.y);

    walk.touch(card.at, TouchPhase::Started);

    for step in 1..=8_u8 {
        walk.touch(aside(f32::from(step) * TAP_ROOM), TouchPhase::Moved);
    }

    let mut last = place();

    let mut check = |what: &str| {
        let now = place();

        assert!((now - last).abs() < LONGEST_STEP, "{what}: {last} to {now}");

        last = now;
    };

    walk.finger(1, below, TouchPhase::Started);
    check("the second finger comes");

    for step in 9..=14_u8 {
        walk.touch(aside(f32::from(step) * TAP_ROOM), TouchPhase::Moved);
        check("both are there");
    }

    walk.touch(aside(14.0 * TAP_ROOM), TouchPhase::Ended);
    check("the first finger leaves");
    walk.finger(1, below, TouchPhase::Ended);
    check("the second finger leaves");

    assert!(walk.comes_to_rest());
    assert!((walk.left_edge(row) - margin).abs() < NEARLY);
    assert!(!walk.opened_something(PageKind::Home));

    let before = place();

    walk.drag(aside(0.0), -LENGTH, 0.0);

    assert!(before - place() > LENGTH / 2.0, "the next pull is lost");
}

#[test]
fn a_strip_of_choices_and_its_page_never_move_together() {
    if !runs_alone("a_strip_of_choices_and_its_page_never_move_together") {
        return;
    }

    let walk = Walk::new(PHONE);
    let mut wrong = Vec::new();

    walk.settle();
    walk.open(Page::Discover, PageKind::Discover);

    for pull in slanted_pulls(true).chain(slanted_pulls(false)) {
        if pull.ahead > 0.0 {
            continue;
        }

        walk.open(Page::Home, PageKind::Home);
        walk.open(Page::Discover, PageKind::Discover);

        let strip = walk.strip().expect("a strip of choices");
        let scroller = walk.page_scroller().unwrap();

        let place = || (scroll_of(&strip).0, scroll_of(&scroller).1);
        let before = place();
        let mut end = before;

        walk.pull(shown(&strip).center(), pull.way(), pull.time, |_| {
            end = place();
        });

        let (across, down) = (before.0 - end.0, before.1 - end.1);

        let (follower, other) = if pull.sideways {
            (across, down)
        } else {
            (down, across)
        };

        if follower < pull.along(pull.way()).abs() - TAP_ROOM - 2.0 || other.abs() > NEARLY {
            wrong.push(format!("{pull:?}: {across} across, {down} down"));
        }

        assert!(walk.comes_to_rest(), "{pull:?}");
    }

    assert!(wrong.is_empty(), "{wrong:#?}");
}
