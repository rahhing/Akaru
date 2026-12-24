use akaru_app::SettingsTab;
use akaru_stage::{
    Service,
    words::{ANIME, DEBRID_KEY},
};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone, track::connect_anilist, watch::press_control,
};
use crate::{PageKind, SettingsData, StreamingData, VideoData, navigation::Page};

const ALONE: &str = "stream";
const BESIDE_THE_SHEET: f32 = 12.0;

pub(super) fn add_extensions(live: &Live, names: &[&str]) {
    let extensions = live.app.extensions().unwrap();

    live.stage.welcome(&[Service::Market]);
    live.session.runtime.block_on(async {
        for name in names {
            let place = format!("{}/{name}.json", Service::Market.address());
            let added = extensions.add_repository(&place, None).await.unwrap();
            let offer = extensions
                .snapshot()
                .unwrap()
                .marketplace
                .into_iter()
                .find(|entry| entry.repository == added.id)
                .unwrap();

            let consent = extensions
                .prepare_install(&added.id, &offer.id)
                .await
                .unwrap();

            extensions.approve(consent).unwrap();
        }
    });
}

fn plays_and_returns(live: &Live, picture: &str) {
    let video = live.ui.global::<VideoData>();

    live.until("the film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.02
    });
    live.wait(super::SHORT_MOVEMENT);
    live.take("live", picture);
    press_control(live, "Back");
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
}

fn choose_from(live: &Live, tab: &str, index: i32) {
    let sources = live.ui.global::<StreamingData>();

    live.press_named(&live.containing("Choose source, "));
    live.until("the sources", || live.named(tab).is_some());
    live.wait(super::MOVEMENT);
    live.press_named(tab);
    live.until(tab, || {
        sources.get_tab() == index && !sources.get_busy() && sources.get_rows().row_count() > 0
    });
    live.wait(super::MOVEMENT);
    live.take("live", &format!("sources-{}", tab.to_lowercase()));
}

fn covered_place(live: &Live) -> LogicalPoint {
    if !live.lies() {
        return live.lowest("Play");
    }

    let episode = live.named(&live.starting("Play Episode")).unwrap();

    LogicalPoint::new(episode.min_x() + BESIDE_THE_SHEET, episode.center().y)
}

fn closes_beside_the_sheet(live: &Live) {
    let covered = covered_place(live);

    live.press_named(&live.containing("Choose source, "));
    live.until("the sources", || live.named("Close sources").is_some());
    live.rest();
    live.press(covered);
    live.until("the closed sheet", || live.named("Close sources").is_none());
    live.rest();

    assert_eq!(live.ui.get_page(), PageKind::Title);
}

fn plays_from_every_source(size: PhysicalSize) {
    let mut live = Live::new(size);

    let shared = live.folder.path().join("torrent");

    std::fs::create_dir_all(&shared).unwrap();
    live.walk
        .session
        .runtime
        .block_on(live.stage.share_a_torrent(&shared))
        .unwrap();
    live.stage.welcome(&[Service::Debrid, Service::Files]);

    let live = live;
    let settings = live.ui.global::<SettingsData>();

    add_extensions(&live, &["streams", "releases"]);

    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session
        .router
        .open(Page::Settings(SettingsTab::MediaSources));
    live.rest();
    live.open_named("Real-Debrid, Connect");
    live.until("the question for the key", || {
        settings.get_streaming_login()
    });
    live.write("API key", DEBRID_KEY);
    live.wait(super::MOVEMENT);
    live.take("live", "debrid-key");
    live.press(live.lowest("Connect"));
    live.until("the debrid account", || {
        live.app
            .has_debrid_key(akaru_app::DebridProvider::RealDebrid)
    });
    live.rest();
    live.take("live", "media-sources");

    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("My lists"));

    live.rest();
    live.press_named(ANIME[0]);
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.take("live", "anilist-title");

    closes_beside_the_sheet(&live);

    choose_from(&live, "Online", 1);
    live.press_topmost("Play");
    plays_and_returns(&live, "online-player");

    choose_from(&live, "Torrent", 2);
    live.press_topmost("Play");
    plays_and_returns(&live, "torrent-player");

    choose_from(&live, "Debrid", 3);
    live.press_topmost("Add and play");
    plays_and_returns(&live, "debrid-player");
}

#[test]
fn an_episode_plays_from_every_source_on_a_phone() {
    if runs_alone(ALONE, "an_episode_plays_from_every_source_on_a_phone") {
        plays_from_every_source(PHONE);
    }
}

#[test]
fn an_episode_plays_from_every_source_on_a_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_every_source_on_a_tablet") {
        plays_from_every_source(TABLET);
    }
}

#[test]
fn an_episode_plays_from_every_source_on_a_laid_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_every_source_on_a_laid_tablet") {
        plays_from_every_source(LAID_TABLET);
    }
}
