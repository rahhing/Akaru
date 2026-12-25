use std::time::Duration;

use akaru_stage::{
    Service,
    words::{ANIME, EPISODES, HERO, LATER_EPISODE, POPULAR_FILMS, POPULAR_SERIES},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, plex, runs_alone,
    track::connect_anilist,
    watch::{open_series, sign_in},
};
use crate::{PageKind, SpotlightData, TitleData, browser, loader::Source, navigation::Page};

const ALONE: &str = "browse";
const LINK: &str = "https://video.example/watch/42";

fn turns_the_seasons(size: PhysicalSize, server: Service) {
    let live = Live::new(size);
    let page = live.ui.global::<TitleData>();
    let first = || {
        page.get_episodes()
            .iter()
            .next()
            .map(|episode| episode.title.to_string())
            .unwrap_or_default()
    };

    live.stage.add_a_season();
    if server == Service::Plex {
        plex::sign_in(&live);
    } else {
        sign_in(&live, server);
    }
    open_series(&live);
    live.press_named(&live.starting("Season 2"));
    live.until("the second season", || first() == LATER_EPISODE);
    live.rest();
    live.take("live", "second-season");
    live.press_named(&live.starting("Season 1"));
    live.until("the first season", || first() == EPISODES[0]);

    live.was_understood_by(server);
}

fn follows_the_feeds(size: PhysicalSize) {
    let live = Live::new(size);
    let spotlight = live.ui.global::<SpotlightData>();
    let shown = |name: &str| live.offered().iter().any(|offer| offer.contains(name));

    live.stage
        .welcome(&[Service::AniList, Service::Dubs, Service::Popular]);
    live.session
        .shell
        .load_discover(live.session.runtime.handle(), Source::AniList, false);
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();
    live.take("live", "anilist-home");

    assert!(live.named("Connect a media server").is_some());
    assert!(live.named("Connect AniList").is_none());

    assert!(live.reach("Schedule"));

    live.until("the schedule", || live.ui.get_page() == PageKind::Schedule);
    live.rest();
    live.press_named("Popular");
    for name in [POPULAR_SERIES[0], POPULAR_FILMS[0]] {
        live.until(name, || shown(name));
    }
    live.rest();
    live.take("live", "schedule-popular");
    live.press_named("Following");
    live.until("the followed titles", || shown(ANIME[0]));
    live.rest();
    live.take("live", "schedule-following");
    live.press_named(&live.containing(ANIME[0]));
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.press_named("Related");
    live.until("the related titles", || shown(ANIME[1]));
    live.rest();
    live.take("live", "related");
    live.press_named("Characters");
    live.until("the characters", || live.placed_named(HERO).is_some());
    live.rest();
    live.take("live", "characters");

    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Discover"));

    live.until("the feeds", || shown(ANIME[1]));
    live.rest();
    live.take("live", "discover");
    live.press_named("Manga");
    live.rest();
    live.take("live", "discover-manga");
    live.press_named("Anime");
    live.rest();
    live.open_named(&live.containing(ANIME[1]));
    live.until("a title of Discover", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session.router.open(Page::Home);
    live.rest();

    live.press_named("Search");
    live.until("Spotlight", || spotlight.get_open());
    live.rest();
    live.write(&live.written_fields()[0], LINK);
    live.until("the answer", || live.named("Open in browser").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "pasted-link");
    live.press_named("Open in browser");
    live.live(Duration::from_millis(200));

    assert_eq!(browser::OPENED.lock().as_slice(), [LINK]);

    live.was_understood_by(Service::AniList);
    live.was_understood_by(Service::Dubs);
    live.was_understood_by(Service::Popular);
}

#[test]
fn seasons_answer_on_a_phone() {
    if runs_alone(ALONE, "seasons_answer_on_a_phone") {
        turns_the_seasons(PHONE, Service::Jellyfin);
    }
}

#[test]
fn seasons_answer_on_a_tablet() {
    if runs_alone(ALONE, "seasons_answer_on_a_tablet") {
        turns_the_seasons(TABLET, Service::Jellyfin);
    }
}

#[test]
fn seasons_answer_on_a_laid_tablet() {
    if runs_alone(ALONE, "seasons_answer_on_a_laid_tablet") {
        turns_the_seasons(LAID_TABLET, Service::Jellyfin);
    }
}

#[test]
fn seasons_of_plex_answer_on_a_phone() {
    if runs_alone(ALONE, "seasons_of_plex_answer_on_a_phone") {
        turns_the_seasons(PHONE, Service::Plex);
    }
}

#[test]
fn seasons_of_plex_answer_on_a_tablet() {
    if runs_alone(ALONE, "seasons_of_plex_answer_on_a_tablet") {
        turns_the_seasons(TABLET, Service::Plex);
    }
}

#[test]
fn seasons_of_plex_answer_on_a_laid_tablet() {
    if runs_alone(ALONE, "seasons_of_plex_answer_on_a_laid_tablet") {
        turns_the_seasons(LAID_TABLET, Service::Plex);
    }
}

#[test]
fn feeds_and_links_open_on_a_phone() {
    if runs_alone(ALONE, "feeds_and_links_open_on_a_phone") {
        follows_the_feeds(PHONE);
    }
}

#[test]
fn feeds_and_links_open_on_a_tablet() {
    if runs_alone(ALONE, "feeds_and_links_open_on_a_tablet") {
        follows_the_feeds(TABLET);
    }
}

#[test]
fn feeds_and_links_open_on_a_laid_tablet() {
    if runs_alone(ALONE, "feeds_and_links_open_on_a_laid_tablet") {
        follows_the_feeds(LAID_TABLET);
    }
}
