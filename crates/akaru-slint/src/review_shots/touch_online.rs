use akaru_stage::Service;
use slint::{ComponentHandle, Model};

use super::{LAID_TABLET, Live, PHONE, runs_alone, watch::sign_in};
use crate::{HomeData, MusicData, NoticeKind, PageKind, navigation::Page};

const ALONE: &str = "online";
const WAY_BACK: &str = "Go online";

fn lose_the_servers(live: &Live, page: Page, kind: PageKind) {
    live.app.set_offline_mode(true).unwrap();
    live.session.router.open(page);
    live.until("the page without its server", || live.ui.get_page() == kind);
    live.rest();
}

fn goes_online(live: &Live, kind: PageKind) {
    live.press_named(WAY_BACK);
    live.until("the way back online", || !live.app.is_offline_mode());
    live.rest();

    assert_eq!(live.ui.get_page(), kind);
    assert!(live.named(WAY_BACK).is_none());
}

fn music_comes_back(live: &Live) {
    let music = live.ui.global::<MusicData>();

    lose_the_servers(live, Page::Music, PageKind::Music);

    assert_eq!(music.get_notice().kind, NoticeKind::Offline);
    assert!(live.words("Open Downloads").is_none());

    live.take("live", "offline-music");
    goes_online(live, PageKind::Music);
    live.until("the music", || music.get_notice().kind == NoticeKind::None);
    live.take("live", "online-music");
}

fn home_comes_back(live: &Live) {
    let home = live.ui.global::<HomeData>();
    let styles: Vec<_> = live.looks().collect();

    for style in styles {
        live.session.router.reset(Page::Libraries);
        live.rest();
        live.wear(style);
        lose_the_servers(live, Page::Home, PageKind::Home);

        assert!(home.get_offline(), "{}", style.key);

        live.take("live", &format!("offline-home-{}", style.key));
        live.find_by_scrolling(WAY_BACK);
        goes_online(live, PageKind::Home);
        live.until("the lists of the server", || {
            home.get_rails().row_count() > 0
        });

        assert!(home.get_status().is_empty(), "{}", style.key);
    }
}

#[test]
fn offline_mode_ends_with_one_tap_on_a_phone() {
    if runs_alone(ALONE, "offline_mode_ends_with_one_tap_on_a_phone") {
        let live = Live::new(PHONE);

        sign_in(&live, Service::Jellyfin);
        music_comes_back(&live);
        home_comes_back(&live);
    }
}

#[test]
fn offline_mode_ends_with_one_tap_on_a_laid_tablet() {
    if runs_alone(ALONE, "offline_mode_ends_with_one_tap_on_a_laid_tablet") {
        let live = Live::new(LAID_TABLET);

        sign_in(&live, Service::Jellyfin);
        music_comes_back(&live);
    }
}
