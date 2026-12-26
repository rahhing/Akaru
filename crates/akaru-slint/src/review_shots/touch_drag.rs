use std::time::Duration;

use akaru_app::SettingsTab;
use i_slint_core::{
    input::TouchPhase,
    items::{Flickable, ItemRc},
    lengths::{LogicalPoint, LogicalRect, LogicalVector},
};
use slint::{ComponentHandle, PhysicalSize};

use super::{
    BAR, Card, FRAME, LAID_TABLET, PHONE, PULLS_TO_A_SHELF, STATUS_BAR, TABLET, TALLEST_BUTTON,
    Walk, clickables, every_item, is_a_text, label, placed, scroll_of, step, synthetic_key,
};
use crate::{
    BackdropSpotlightData, HomeData, PageKind, PagePlace, PlaybackFailure, TitleMenu,
    navigation::Page,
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
const TURNS_ALONE: f32 = 122.0;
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

    fn creep(&self, down: f32) {
        let from = LogicalPoint::new(
            self.size.width as f32 * 0.51,
            self.size.height as f32 * 0.66,
        );
        let way = LogicalVector::new(0.0, down);

        self.touch(from, TouchPhase::Started);

        for step in 1..=10_u8 {
            self.touch(from + way * (f32::from(step) / 10.0), TouchPhase::Moved);
        }

        self.wait(SHORT_BREAK);
        self.touch(from + way, TouchPhase::Ended);

        assert!(self.comes_to_rest());
    }

    fn rest_at_a_shelf(&self) -> f32 {
        let height = self.size.height as f32;
        let widest = self.size.width as f32 * 0.7;

        for _ in 0..PULLS_TO_A_SHELF * 2 {
            let page = self.page();
            let cards = self.cards();

            let card = cards.iter().find(|card| {
                page < -LENGTH * 1.5
                    && (height * 0.3..height * 0.7).contains(&card.at.y)
                    && !card.name.is_empty()
                    && card.size.height > TALLEST_BUTTON
                    && card.size.width < widest
                    && cards.iter().any(|next| {
                        next.at.x > card.at.x + card.size.width * 0.8
                            && (next.at.y - card.at.y).abs() < 1.0
                            && !next.name.is_empty()
                    })
            });

            if let Some(card) = card {
                return card.at.y - page;
            }

            self.creep(-LENGTH);
        }

        let cards: Vec<_> = self
            .cards()
            .into_iter()
            .map(|card| (card.name, card.at, card.size))
            .collect();

        panic!("no shelf in the middle at {}: {cards:#?}", self.page());
    }

    fn middle_of(&self, row: f32) -> LogicalPoint {
        LogicalPoint::new(self.size.width as f32 / 2.0, row + self.page())
    }

    fn back_to_the_top(&self) {
        self.ui.global::<PagePlace>().invoke_return_to_top();

        assert!(self.comes_to_rest());
        assert_eq!(self.page(), 0.0);
    }

    fn bare_spot(&self) -> LogicalPoint {
        let taken: Vec<_> = clickables(&every_item(&self.ui))
            .iter()
            .map(|clickable| clickable.rect.inflate(TAP_ROOM, TAP_ROOM))
            .collect();

        (STATUS_BAR as u16..self.size.height as u16 - BAR as u16)
            .step_by(5)
            .flat_map(|down| {
                (5..self.size.width as u16)
                    .step_by(10)
                    .map(move |across| LogicalPoint::new(f32::from(across), f32::from(down)))
            })
            .find(|spot| !taken.iter().any(|rect| rect.contains(*spot)))
            .expect("a spot without a control")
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
            .filter(|item| is_a_text(item) && label(item) == words)
            .map(placed)
            .max_by(|a, b| a.height().total_cmp(&b.height()))
    }
}

fn one_thing_follows(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut wrong = Vec::new();
    let mut furthest = 0.0_f32;

    walk.settle();

    let mut row = walk.rest_at_a_shelf();

    let margin = walk.left_edge(row);

    walk.drag(walk.middle_of(row), -LENGTH * 2.0, 0.0);
    walk.drag(walk.middle_of(row), -LENGTH, 0.0);

    assert!(walk.comes_to_rest());

    for pull in slanted_pulls(true).chain(slanted_pulls(false)) {
        if !pull.sideways {
            walk.back_to_the_top();
            row = walk.rest_at_a_shelf();
        }

        let margin = if pull.sideways {
            margin
        } else {
            walk.left_edge(row)
        };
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
        let end = look(pull.way());

        let resting = if pull.sideways {
            walk.left_edge(row)
        } else {
            margin
        };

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

        let stays = pull.time == SLOW && pull.way().x.abs() < TURNS_ALONE;
        let rests = if stays { &title } else { &next };

        assert_eq!(spotlight.get_item().title, *rests, "{pull:?}");
        assert_eq!(
            walk.large_words(rests).unwrap().origin.x,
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

    let row = walk.rest_at_a_shelf();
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

    let row = walk.rest_at_a_shelf();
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
        walk.flick_aside(walk.middle_of(row), -LENGTH * 1.4);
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

    let row = walk.rest_at_a_shelf();
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);
    let scroller = walk.page_scroller().unwrap();

    let place = || (placed(&item).origin.x, scroll_of(&scroller).1);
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
    let menu = walk.ui.global::<TitleMenu>();
    let height = walk.size.height as f32;
    let mut stuck = Vec::new();
    let mut followed = 0;

    walk.settle();

    for (page, kind) in [
        (Page::title(synthetic_key("1")), PageKind::Title),
        (Page::Settings(SettingsTab::Player), PageKind::Settings),
        (Page::Extensions(Default::default()), PageKind::Extensions),
        (Page::Stats, PageKind::Stats),
        (Page::Schedule, PageKind::Schedule),
        (
            Page::Search {
                conditions: Box::default(),
                advanced: false,
            },
            PageKind::Search,
        ),
    ] {
        walk.open(page.clone(), kind);

        for (rest, way) in FINGER_RESTS
            .into_iter()
            .flat_map(|rest| [(rest, -1.0), (rest, 1.0)])
        {
            let Some(scroller) = walk.page_scroller() else {
                println!("{kind:?} does not scroll");
                break;
            };
            let place = || scroll_of(&scroller).1;
            let from = place();
            let furthest = placed(&scroller).size.height
                - scroller
                    .downcast::<Flickable>()
                    .unwrap()
                    .as_pin_ref()
                    .content_height()
                    .get();

            let goal = (from + way * (LENGTH - TAP_ROOM)).clamp(furthest, 0.0) - from;

            let (name, control) = clickables(&every_item(&walk.ui))
                .iter()
                .map(|control| (label(&control.control), control.rect.center()))
                .find(|(name, at)| {
                    (height * 0.35..height * 0.65).contains(&at.y)
                        && !name.is_empty()
                        && !name.contains("Episode")
                })
                .unwrap_or_else(|| ("the bare page".into(), walk.middle_of(height / 2.0 - from)));

            walk.touch(control, TouchPhase::Started);
            walk.wait(rest);

            if menu.get_open() {
                println!("{name} on {kind:?} opens its menu after {rest:?}");
                walk.touch(control, TouchPhase::Ended);
                menu.set_open(false);

                assert!(walk.comes_to_rest());

                continue;
            }

            for step in 1..=10_u8 {
                let along = LogicalVector::new(0.0, way * LENGTH * f32::from(step) / 10.0);

                walk.touch(control + along, TouchPhase::Moved);
            }

            let moved = place() - from;

            walk.touch(
                control + LogicalVector::new(0.0, way * LENGTH),
                TouchPhase::Ended,
            );

            followed += 1;

            if (moved - goal).abs() > 3.0 {
                stuck.push(format!(
                    "after {rest:?} on {name} {kind:?} moves {moved} of {goal}"
                ));
            }

            if !walk.comes_to_rest() || walk.opened_something(kind) {
                stuck.push(format!("after {rest:?} on {name} {kind:?} opens something"));
                menu.set_open(false);
                walk.open(page.clone(), kind);
            }
        }
    }

    println!("{followed} pulls after a rest");

    assert!(stuck.is_empty(), "{stuck:#?}");
    assert!(followed >= FINGER_RESTS.len() * 5, "{followed} pulls");
}

#[test]
fn a_second_finger_makes_no_row_jump() {
    if !runs_alone("a_second_finger_makes_no_row_jump") {
        return;
    }

    let walk = Walk::new(PHONE);

    walk.settle();

    let row = walk.rest_at_a_shelf();
    let margin = walk.left_edge(row);
    let card = walk.middle_card(row);
    let item = walk.item_of(&card);
    let place = || placed(&item).origin.x;
    let bare = walk.bare_spot();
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

    walk.finger(1, bare, TouchPhase::Started);
    check("the second finger comes");

    for step in 9..=14_u8 {
        walk.touch(aside(f32::from(step) * TAP_ROOM), TouchPhase::Moved);
        check("both are there");
    }

    walk.touch(aside(14.0 * TAP_ROOM), TouchPhase::Ended);
    check("the first finger leaves");
    walk.finger(1, bare, TouchPhase::Ended);
    check("the second finger leaves");

    assert!(walk.comes_to_rest());
    assert!((walk.left_edge(row) - margin).abs() < NEARLY);
    assert!(!walk.opened_something(PageKind::Home));

    let before = place();

    walk.drag(aside(0.0), -LENGTH, 0.0);

    assert!(before - place() > LENGTH / 2.0, "the next pull is lost");
}
