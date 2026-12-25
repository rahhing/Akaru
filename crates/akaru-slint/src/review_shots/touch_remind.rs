use std::{cell::RefCell, rc::Rc, time::Duration};

use akaru_app::{AniListId, Reminder, SettingsTab, TitleKey};
use akaru_stage::{Service, words::ANIME};
use i_slint_core::{input::TouchPhase, lengths::LogicalPoint};
use slint::{ComponentHandle, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone, track::connect_anilist, watch};
use crate::{
    MotorTap, PageKind, ReminderData, SettingsData, SettingsPanel,
    loader::Source,
    motor,
    navigation::Page,
    reminders,
    reminders::{Permission, REST_BEFORE_PLANNING, pretended::Phone},
};

const ALONE: &str = "remind";
const SMALL_PHONE: PhysicalSize = PhysicalSize::new(360, 740);
const REASON: &str = "This device doesn’t allow them yet, Open settings";
const APART: Duration = Duration::from_millis(120);
const LONG_ENOUGH: Duration = Duration::from_millis(700);
const STEPS: u8 = 10;
const BETWEEN_STEPS: Duration = Duration::from_millis(40);

fn is_told_about_episodes(size: PhysicalSize) {
    let live = Live::new(size);
    let ctx = live.session.router.context();
    let offer = live.ui.global::<ReminderData>();
    let felt = Rc::new(RefCell::new(Vec::new()));
    let (phone, seen, taps) = Phone::new(Permission::Refused);

    motor::bind(&live.ui, {
        let felt = felt.clone();

        move |tap| felt.borrow_mut().push(tap)
    });
    reminders::bind(ctx, &live.ui, Some(Box::new(phone)));

    live.stage.welcome(&[Service::AniList, Service::Dubs]);
    live.session
        .shell
        .load_discover(live.session.runtime.handle(), Source::AniList, false);
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();

    assert!(!offer.get_offered());
    assert!(live.reach("Schedule"));

    live.until("the offer", || offer.get_offered());
    live.rest();
    live.take("live", "reminder-offer");
    live.press_named("Turn on");
    live.until("the question of the system", || seen.borrow().asked == 1);
    live.rest();

    assert!(!offer.get_offered());
    assert!(seen.borrow().plans.is_empty());

    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Schedule"));

    live.rest();

    assert!(!offer.get_offered());

    live.session
        .router
        .open(Page::Settings(SettingsTab::ProfilesAndAccounts));
    live.rest();
    show_sharing(&live);
    live.until("the reason", || live.named(REASON).is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "reminders-refused");
    live.press_named(REASON);

    assert_eq!(seen.borrow().settings_opened, 1);

    seen.borrow_mut().permission = Permission::Granted;
    offer.invoke_seen();
    live.rest();
    live.wait(REST_BEFORE_PLANNING);
    live.until("the plan", || !seen.borrow().plans.is_empty());
    live.rest();
    live.take("live", "reminders-on");

    assert!(live.named(REASON).is_none());

    let planned: Vec<Reminder> = seen.borrow().plans[0].clone();
    let first = planned.first().unwrap();

    assert!(planned.is_sorted_by_key(|reminder| reminder.at));
    assert!(ANIME.contains(&first.heading.as_str()));
    assert!(first.text.starts_with("Episode "));

    felt.borrow_mut().clear();
    live.live(APART);
    live.press_named("New episodes");
    live.until("the empty plan", || {
        seen.borrow().plans.last().unwrap().is_empty()
    });
    live.live(APART);
    live.take("live", "reminders-off");

    assert_eq!(felt.borrow().as_slice(), [MotorTap::Step]);
    assert_eq!(seen.borrow().plans.len(), 2);
    assert_eq!(seen.borrow().asked, 1);

    taps.send(first.link.clone()).unwrap();
    live.until("the title page", || live.ui.get_page() == PageKind::Title);

    assert!(matches!(
        Reminder::title(&first.link),
        Some(TitleKey::AniList(_))
    ));

    live.was_understood_by(Service::AniList);
    live.was_understood_by(Service::Dubs);
}

fn begins_with_a_tap(size: PhysicalSize) {
    let live = Live::new(size);
    let ctx = live.session.router.context();
    let title = TitleKey::AniList(AniListId::new(1));
    let (phone, _, taps) = Phone::new(Permission::Granted);

    live.stage.welcome(&[Service::AniList, Service::Dubs]);
    taps.send(serde_json::to_string(&title).unwrap()).unwrap();
    reminders::bind(ctx, &live.ui, Some(Box::new(phone)));
    live.session.router.start(Page::Home);

    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();

    assert!(live.press_back());

    live.until("Home behind it", || live.ui.get_page() == PageKind::Home);
}

fn show_sharing(live: &Live) {
    let settings = live.ui.global::<SettingsData>();

    if settings.get_panel() != SettingsPanel::Sharing {
        settings.invoke_select(SettingsPanel::Sharing);
        live.rest();
    }
}

fn feels_a_held_card(size: PhysicalSize) {
    let live = Live::new(size);
    let felt = Rc::new(RefCell::new(Vec::new()));

    motor::bind(&live.ui, {
        let felt = felt.clone();

        move |tap| felt.borrow_mut().push(tap)
    });

    live.stage.welcome(&[Service::AniList, Service::Dubs]);
    live.session
        .shell
        .load_discover(live.session.runtime.handle(), Source::AniList, false);
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Discover);
    live.until("the feeds", || {
        live.offered().iter().any(|name| name.contains(ANIME[1]))
    });
    live.rest();
    felt.borrow_mut().clear();

    let card = live.containing(ANIME[1]);

    live.open_named(&card);
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();

    assert!(felt.borrow().is_empty());

    live.session.router.open(Page::Discover);
    live.rest();
    live.find_by_scrolling(&card);
    live.wait(super::MOVEMENT);
    live.hold(live.named(&card).unwrap().center(), LONG_ENOUGH);
    live.rest();
    live.take("live", "held-card");

    assert_eq!(felt.borrow().as_slice(), [MotorTap::Firm]);
}

fn feels_the_end_of_an_intro(size: PhysicalSize) {
    let live = Live::new(size);
    let felt = Rc::new(RefCell::new(Vec::new()));

    motor::bind(&live.ui, {
        let felt = felt.clone();

        move |tap| felt.borrow_mut().push(tap)
    });

    watch::sign_in(&live, Service::Jellyfin);
    watch::open_series(&live);
    watch::play(&live, 0);
    live.rest();
    felt.borrow_mut().clear();

    for (from, to, expected) in [
        (0.9, 0.5, [MotorTap::Step].as_slice()),
        (0.5, 0.7, &[]),
        (0.7, 0.1, &[MotorTap::Step]),
        (0.1, 0.2, &[]),
        (0.2, 0.6, &[MotorTap::Step]),
    ] {
        drags_the_line(&live, from, to);

        assert_eq!(felt.take(), expected, "from {from} to {to}");
    }
}

fn drags_the_line(live: &Live, from: f32, to: f32) {
    let line = live.placed_named("Seek").unwrap();
    let share = |at: f32| LogicalPoint::new(line.min_x() + line.width() * at, line.center().y);

    live.touch(share(from), TouchPhase::Started);
    for step in 1..=STEPS {
        let done = f32::from(step) / f32::from(STEPS);

        live.touch(share(from + (to - from) * done), TouchPhase::Moved);
        live.wait(BETWEEN_STEPS);
    }
    live.touch(share(to), TouchPhase::Ended);
    live.rest();
}

#[test]
fn a_phone_tells_about_new_episodes() {
    if runs_alone(ALONE, "a_phone_tells_about_new_episodes") {
        is_told_about_episodes(PHONE);
    }
}

#[test]
fn a_small_phone_tells_about_new_episodes() {
    if runs_alone(ALONE, "a_small_phone_tells_about_new_episodes") {
        is_told_about_episodes(SMALL_PHONE);
    }
}

#[test]
fn a_tablet_tells_about_new_episodes() {
    if runs_alone(ALONE, "a_tablet_tells_about_new_episodes") {
        is_told_about_episodes(TABLET);
    }
}

#[test]
fn a_laid_tablet_tells_about_new_episodes() {
    if runs_alone(ALONE, "a_laid_tablet_tells_about_new_episodes") {
        is_told_about_episodes(LAID_TABLET);
    }
}

#[test]
fn a_tap_that_starts_akaru_leaves_home_behind_the_title() {
    if runs_alone(
        ALONE,
        "a_tap_that_starts_akaru_leaves_home_behind_the_title",
    ) {
        begins_with_a_tap(PHONE);
    }
}

#[test]
fn a_held_card_is_felt_on_a_phone() {
    if runs_alone(ALONE, "a_held_card_is_felt_on_a_phone") {
        feels_a_held_card(PHONE);
    }
}

#[test]
fn the_end_of_an_intro_is_felt_on_a_phone() {
    if runs_alone(ALONE, "the_end_of_an_intro_is_felt_on_a_phone") {
        feels_the_end_of_an_intro(PHONE);
    }
}
