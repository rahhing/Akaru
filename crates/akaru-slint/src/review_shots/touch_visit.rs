use akaru_stage::{
    Service,
    words::{LIGHT_NOVELS, WEB_NOVELS},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone, stream::add_extensions, track::connect_anilist, watch::sign_in,
};
use crate::{Navigation, NovelsData, loader::Source, navigation::Page};

const ALONE: &str = "visit";
const EXTENSIONS: [&str; 3] = ["lantern", "manga", "streams"];
const HOME: &str = "Home";

fn dashed(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

fn opens_every_place(size: PhysicalSize) {
    let live = Live::new(size);
    let navigation = live.ui.global::<Navigation>();
    let novels = live.ui.global::<NovelsData>();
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
        .filter(|place| !place.hidden && place.label != HOME)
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
