use akaru_stage::{
    Service,
    words::{LIGHT_NOVELS, WEB_NOVELS},
};
use i_slint_core::{input::TouchPhase, lengths::LogicalPoint};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, PRESS, TABLET, runs_alone, stream::add_extensions,
    track::connect_anilist, watch::sign_in,
};
use crate::{
    NavState, Navigation, NovelsData, PageKind, PagePlace, loader::Source, navigation::Page,
};

const ALONE: &str = "visit";
const EXTENSIONS: [&str; 3] = ["lantern", "manga", "streams"];
const HOME: &str = "Home";
const REFRESH: &str = "Refresh this page";
const TOO_SHORT: f32 = 70.0;
const FAR_ENOUGH: f32 = 200.0;
const BELOW_ITS_TOP: f32 = 185.0;

fn dashed(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

fn opens_every_place(size: PhysicalSize) {
    let live = Live::new(size);
    let navigation = live.ui.global::<Navigation>();
    let novels = live.ui.global::<NovelsData>();
    let refresh = navigation.get_refresh().key;
    let shelved = |name: &str| {
        novels
            .get_shelves()
            .iter()
            .any(|shelf| shelf.posters.iter().any(|poster| poster.title == name))
    };

    sign_in(&live, Service::Jellyfin);
    live.stage.welcome(&Service::ALL);
    live.session
        .shell
        .load_discover(live.session.runtime.handle(), Source::AniList, false);
    add_extensions(&live, &EXTENSIONS);
    connect_anilist(&live);

    let places: Vec<_> = navigation
        .get_places()
        .iter()
        .chain(navigation.get_others().iter())
        .filter(|place| !place.hidden && place.label != HOME && place.key != refresh)
        .collect();

    for place in places {
        live.session.router.open(Page::Home);
        live.rest();

        assert!(live.reach(&place.label), "{}", place.label);

        live.until(&place.label, || navigation.get_current() == place.key);
        live.rest();
        live.take("live", &format!("visit-{}", dashed(&place.label)));

        assert!(live.named("Try again").is_none(), "{}", place.label);
    }

    live.session.router.open(Page::Novels);
    live.rest();
    for (tab, titles) in [("Web novels", WEB_NOVELS), ("Light novels", LIGHT_NOVELS)] {
        live.press_named(tab);
        live.until(tab, || titles.iter().all(|title| shelved(title)));
        live.rest();
        live.take("live", &dashed(tab));
    }

    let unanswered = live.unanswered();

    assert!(unanswered.is_empty(), "{unanswered:#?}");
}

#[test]
fn every_place_opens_with_every_service_on_a_phone() {
    if runs_alone(ALONE, "every_place_opens_with_every_service_on_a_phone") {
        opens_every_place(PHONE);
    }
}

#[test]
fn every_place_opens_with_every_service_on_a_tablet() {
    if runs_alone(ALONE, "every_place_opens_with_every_service_on_a_tablet") {
        opens_every_place(TABLET);
    }
}

#[test]
fn every_place_opens_with_every_service_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "every_place_opens_with_every_service_on_a_laid_tablet",
    ) {
        opens_every_place(LAID_TABLET);
    }
}

fn pull_down(live: &Live, asked: impl Fn() -> bool) -> LogicalPoint {
    let high = LogicalPoint::new(live.size.width as f32 / 2.0, live.size.height as f32 * 0.3);
    let low = LogicalPoint::new(high.x, high.y + FAR_ENOUGH);

    live.drag(high, 0.0, TOO_SHORT);
    live.rest();

    assert!(!asked());

    live.touch(high, TouchPhase::Started);
    for step in 1..=20_u8 {
        let down = FAR_ENOUGH * f32::from(step) / 20.0;

        live.touch(LogicalPoint::new(high.x, high.y + down), TouchPhase::Moved);
    }
    live.wait(PRESS);
    live.take("live", "pulled");

    low
}

fn asked_again(live: &Live) -> bool {
    live.stage
        .heard(Service::Jellyfin)
        .iter()
        .any(|heard| heard.path.ends_with("/Resume"))
}

fn refreshes_the_page(size: PhysicalSize) {
    let live = Live::new(size);
    let asked = || asked_again(&live);

    sign_in(&live, Service::Jellyfin);
    live.stage.forget();

    if live.lies() {
        assert!(live.reach(REFRESH));
    } else {
        live.show_places(true);

        assert!(live.named(REFRESH).is_none());

        live.show_places(false);

        let low = pull_down(&live, asked);

        live.touch(low, TouchPhase::Ended);
    }

    live.until("a new answer", asked);
    live.rest();

    assert_eq!(live.ui.get_page(), PageKind::Home);
    assert!(!live.ui.global::<NavState>().get_more_open());
}

#[test]
fn a_pulled_page_comes_back_before_it_is_refreshed() {
    if !runs_alone(ALONE, "a_pulled_page_comes_back_before_it_is_refreshed") {
        return;
    }

    let live = Live::new(PHONE);
    let asked = || asked_again(&live);
    let place = live.ui.global::<PagePlace>();

    sign_in(&live, Service::Jellyfin);
    live.stage.forget();

    let low = pull_down(&live, asked);

    place.invoke_moved(BELOW_ITS_TOP);
    live.touch(low, TouchPhase::Ended);
    live.rest();

    assert!(!asked());

    place.invoke_moved(0.0);
    live.until("a new answer", asked);
}

#[test]
fn a_page_is_refreshed_on_a_phone() {
    if runs_alone(ALONE, "a_page_is_refreshed_on_a_phone") {
        refreshes_the_page(PHONE);
    }
}

#[test]
fn a_page_is_refreshed_on_a_tablet() {
    if runs_alone(ALONE, "a_page_is_refreshed_on_a_tablet") {
        refreshes_the_page(TABLET);
    }
}

#[test]
fn a_page_is_refreshed_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_page_is_refreshed_on_a_laid_tablet") {
        refreshes_the_page(LAID_TABLET);
    }
}
