use akaru_app::SettingsTab;
use akaru_stage::{
    Service,
    words::{EPISODES, FILM},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, sign_in},
};
use crate::{PageKind, SearchData, SearchMode, SettingsData, SpotlightData, navigation::Page};

const ALONE: &str = "find";

fn finds_a_film(size: PhysicalSize) {
    let live = Live::new(size);
    let search = live.ui.global::<SearchData>();
    let spotlight = live.ui.global::<SpotlightData>();

    sign_in(&live, Service::Jellyfin);
    live.press_named("Search");
    live.until("a place to write", || {
        spotlight.get_open() || live.ui.get_page() == PageKind::Search
    });
    live.rest();
    live.take("live", "find-start");
    live.session.router.open(Page::Search {
        conditions: Default::default(),
        advanced: false,
    });
    live.until("Search", || live.ui.get_page() == PageKind::Search);
    live.rest();
    live.take("live", "search");

    let field = live.written_fields().first().cloned().unwrap();

    live.write(&field, "signal");
    live.until("the film", || {
        search.get_has_best() || search.get_cards().row_count() > 0
    });
    live.rest();
    live.take("live", "search-results");
    live.press_named("My library");
    live.press_named("Clear search");
    live.until("the whole library in rows", || {
        search.get_mode() == SearchMode::Grid && search.get_cards().row_count() > 0
    });
    live.rest();
    live.take("live", "search-grid");

    assert!(search.get_columns() > 1);

    live.press_named("Filters");
    live.until("the filters", || search.get_filters_open());
    live.wait(super::MOVEMENT);
    live.take("live", "search-filters");

    assert!(search.get_filters().row_count() > 0);

    live.press_named("Close filters");
    live.until("the closed filters", || !search.get_filters_open());
    live.wait(super::MOVEMENT);
    live.press_named(&live.containing(FILM));
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
}

fn hides_what_was_not_watched(size: PhysicalSize) {
    let live = Live::new(size);
    let settings = live.ui.global::<SettingsData>();
    let hidden = "Play Episode 2, spoilers hidden";

    sign_in(&live, Service::Jellyfin);
    live.session
        .router
        .open(Page::Settings(SettingsTab::Appearance));
    live.rest();
    live.open_named("Hide spoilers");
    live.until("the switch", || settings.get_hide_spoiler_titles());
    live.session.router.open(Page::Home);
    live.rest();
    open_series(&live);
    live.find_by_scrolling(hidden);
    live.take("live", "spoilers");

    assert!(
        live.offered()
            .iter()
            .all(|name| !name.contains(EPISODES[1])),
        "{:?}",
        live.offered()
    );
}

#[test]
fn a_film_is_found_on_a_phone() {
    if runs_alone(ALONE, "a_film_is_found_on_a_phone") {
        finds_a_film(PHONE);
    }
}

#[test]
fn a_film_is_found_on_a_tablet() {
    if runs_alone(ALONE, "a_film_is_found_on_a_tablet") {
        finds_a_film(TABLET);
    }
}

#[test]
fn a_film_is_found_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_film_is_found_on_a_laid_tablet") {
        finds_a_film(LAID_TABLET);
    }
}

#[test]
fn spoilers_stay_hidden_on_a_phone() {
    if runs_alone(ALONE, "spoilers_stay_hidden_on_a_phone") {
        hides_what_was_not_watched(PHONE);
    }
}

#[test]
fn spoilers_stay_hidden_on_a_tablet() {
    if runs_alone(ALONE, "spoilers_stay_hidden_on_a_tablet") {
        hides_what_was_not_watched(TABLET);
    }
}

#[test]
fn spoilers_stay_hidden_on_a_laid_tablet() {
    if runs_alone(ALONE, "spoilers_stay_hidden_on_a_laid_tablet") {
        hides_what_was_not_watched(LAID_TABLET);
    }
}
