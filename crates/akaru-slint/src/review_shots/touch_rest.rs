use std::{
    fs,
    time::{Duration, Instant},
};

use akaru_app::{DownloadState, DownloadsTab, MobileData, SettingsTab, WaitReason};
use akaru_stage::Service;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, play, press_control, sign_in},
};
use crate::{
    DownloadsData, MobileDataQuestion, Motion, PageKind, VideoData, form, navigation::Page,
};

const A_BLINK: f32 = 0.005;
const ALONE: &str = "rest";
const A_SHORT_LOOK: Duration = Duration::from_millis(2900);
const GONE_FOR_GOOD: Duration = Duration::from_millis(3600);
const A_LITTLE_LATER: Duration = Duration::from_secs(20);
const BETWEEN_TWO_REPORTS: Duration = Duration::from_secs(22);
const LONG_ENOUGH_TO_LET_GO: Duration = Duration::from_secs(66);

fn decoders() -> usize {
    fs::read_dir("/proc/self/task").map_or(0, |threads| {
        threads
            .filter_map(Result::ok)
            .filter_map(|thread| fs::read_to_string(thread.path().join("comm")).ok())
            .filter(|name| name.starts_with("av:") || name.starts_with("dec/"))
            .count()
    })
}

fn leave(live: &Live) {
    form::show_seen(&live.ui, false);
    live.until("the absence", || live.app.device().condition().away);
}

fn return_to(live: &Live) {
    form::show_seen(&live.ui, true);
    live.live(Duration::from_millis(200));
}

fn lets_go_of_a_paused_film(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);
    live.live(Duration::from_secs(2));

    let watched_with = decoders();

    live.press_named("Pause");
    live.until("the pause", || video.get_paused());

    let place = video.get_progress();

    leave(&live);
    live.stage.forget();
    live.wait(A_LITTLE_LATER);

    assert_eq!(decoders(), watched_with);

    live.wait(LONG_ENOUGH_TO_LET_GO);
    live.live(Duration::from_secs(1));

    if cfg!(target_os = "linux") {
        assert!(watched_with > 0);
        assert_eq!(decoders(), 0);
    }

    let asked = live
        .stage
        .heard(Service::Jellyfin)
        .into_iter()
        .filter(|heard| heard.method == "GET")
        .collect::<Vec<_>>();

    assert!(asked.is_empty(), "{asked:#?}");

    return_to(&live);
    live.until("the film again", || {
        video.get_status() != "Loading…" && (video.get_progress() - place).abs() < A_BLINK
    });

    assert!(video.get_paused());
    assert_eq!(live.ui.get_page(), PageKind::Player);

    live.take("live", "back");
    press_control(&live, "Play");
    live.until("the film to go on", || {
        !video.get_paused() && video.get_progress() > place + 0.03
    });
}

fn a_short_look_elsewhere_changes_nothing(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);

    let left = Instant::now();

    form::show_seen(&live.ui, false);
    live.until("the pause", || video.get_paused());

    let watched_with = decoders();

    form::show_seen(&live.ui, true);

    let looked_elsewhere = left.elapsed();

    live.live(Duration::from_millis(200));

    assert_eq!(decoders(), watched_with);
    assert!(
        live.app.device().condition().visit == 0 || looked_elsewhere > A_SHORT_LOOK,
        "{looked_elsewhere:?}"
    );

    live.live(GONE_FOR_GOOD);

    assert!(!live.app.device().condition().away);
}

fn leaves_the_radio_alone_while_playing(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();
    let requests = || {
        live.stage
            .heard_by_anyone()
            .into_iter()
            .map(|heard| format!("{} {}", heard.method, heard.path))
            .collect::<Vec<_>>()
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);
    live.stage.forget();
    live.until("the first place in the film", || {
        requests()
            .iter()
            .any(|request| request == "POST /Sessions/Playing/Progress")
    });
    live.stage.forget();
    live.live(BETWEEN_TWO_REPORTS);

    let heard = requests();

    assert!(!video.get_paused());
    assert!(
        !heard.iter().any(|request| request.contains("/Sessions/")),
        "{heard:#?}"
    );
    assert!(
        heard
            .iter()
            .enumerate()
            .all(|(place, request)| !heard[..place].contains(request)),
        "{heard:#?}"
    );

    live.press_named("Pause");
    live.until("the pause on the server", || {
        requests()
            .iter()
            .any(|request| request.contains("/Sessions/"))
    });
}

fn asks_before_using_mobile_data(size: PhysicalSize) {
    let live = Live::new(size);
    let question = live.ui.global::<MobileDataQuestion>();
    let downloads = live.ui.global::<DownloadsData>();
    let waits = || {
        live.app.downloads().unwrap().iter().any(|job| {
            job.state
                == DownloadState::Waiting {
                    reason: WaitReason::NoWifi,
                }
        })
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    live.app.device().follow_network(true, false);
    live.find_by_scrolling("Download episode");
    live.press_named("Download episode");
    live.until("the question", || question.get_asked());
    live.rest();
    live.take("live", "question");
    live.press_named("Wait for Wi-Fi");
    live.until("the answer", || !question.get_asked());

    assert!(waits());
    assert_eq!(live.app.mobile_data(), MobileData::OnlyWifi);

    live.session
        .router
        .open(Page::Downloads(DownloadsTab::Queue));
    live.until("the waiting download", || {
        downloads.get_queue().row_count() == 1
    });
    live.rest();
    live.take("live", "waiting");

    assert_eq!(
        downloads.get_queue().row_data(0).unwrap().status,
        "Waiting for Wi-Fi"
    );

    live.session
        .router
        .open(Page::Settings(SettingsTab::DownloadsAndOffline));
    live.until("the settings", || live.ui.get_page() == PageKind::Settings);
    live.rest();
    live.find_by_scrolling("Download over mobile data");
    live.take("live", "switch");
    live.press_named("Download over mobile data");
    live.until("the change", || {
        live.app.mobile_data() == MobileData::Allowed
    });
    live.session
        .router
        .open(Page::Downloads(DownloadsTab::Queue));
    live.until("the saved episode", || {
        downloads.get_saved().row_count() == 1
    });
}

fn stands_still_while_saving_power(size: PhysicalSize) {
    let live = Live::new(size);
    let motion = live.ui.global::<Motion>();

    sign_in(&live, Service::Jellyfin);

    assert!(!motion.get_calm());

    live.app.device().save_power(true);
    live.until("the calm", || motion.get_calm());
    live.rest();
    live.take("live", "calm-home");
    open_series(&live);
    play(&live, 0);
    live.press_named("Pause");
    live.rest();
    live.take("live", "calm-player");
    live.app.device().save_power(false);
    live.until("the usual look", || !motion.get_calm());
}

#[test]
fn a_paused_film_is_let_go_and_comes_back_on_a_phone() {
    if runs_alone(ALONE, "a_paused_film_is_let_go_and_comes_back_on_a_phone") {
        lets_go_of_a_paused_film(PHONE);
    }
}

#[test]
fn a_paused_film_is_let_go_and_comes_back_on_a_tablet() {
    if runs_alone(ALONE, "a_paused_film_is_let_go_and_comes_back_on_a_tablet") {
        lets_go_of_a_paused_film(TABLET);
    }
}

#[test]
fn a_paused_film_is_let_go_and_comes_back_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_paused_film_is_let_go_and_comes_back_on_a_laid_tablet",
    ) {
        lets_go_of_a_paused_film(LAID_TABLET);
    }
}

#[test]
fn a_short_look_elsewhere_keeps_the_film_on_a_phone() {
    if runs_alone(ALONE, "a_short_look_elsewhere_keeps_the_film_on_a_phone") {
        a_short_look_elsewhere_changes_nothing(PHONE);
    }
}

#[test]
fn a_short_look_elsewhere_keeps_the_film_on_a_tablet() {
    if runs_alone(ALONE, "a_short_look_elsewhere_keeps_the_film_on_a_tablet") {
        a_short_look_elsewhere_changes_nothing(TABLET);
    }
}

#[test]
fn a_short_look_elsewhere_keeps_the_film_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_short_look_elsewhere_keeps_the_film_on_a_laid_tablet",
    ) {
        a_short_look_elsewhere_changes_nothing(LAID_TABLET);
    }
}

#[test]
fn a_film_that_plays_leaves_the_radio_alone_on_a_phone() {
    if runs_alone(ALONE, "a_film_that_plays_leaves_the_radio_alone_on_a_phone") {
        leaves_the_radio_alone_while_playing(PHONE);
    }
}

#[test]
fn mobile_data_is_asked_about_once_on_a_phone() {
    if runs_alone(ALONE, "mobile_data_is_asked_about_once_on_a_phone") {
        asks_before_using_mobile_data(PHONE);
    }
}

#[test]
fn mobile_data_is_asked_about_once_on_a_tablet() {
    if runs_alone(ALONE, "mobile_data_is_asked_about_once_on_a_tablet") {
        asks_before_using_mobile_data(TABLET);
    }
}

#[test]
fn mobile_data_is_asked_about_once_on_a_laid_tablet() {
    if runs_alone(ALONE, "mobile_data_is_asked_about_once_on_a_laid_tablet") {
        asks_before_using_mobile_data(LAID_TABLET);
    }
}

#[test]
fn saving_power_stands_still_on_a_phone() {
    if runs_alone(ALONE, "saving_power_stands_still_on_a_phone") {
        stands_still_while_saving_power(PHONE);
    }
}

#[test]
fn saving_power_stands_still_on_a_tablet() {
    if runs_alone(ALONE, "saving_power_stands_still_on_a_tablet") {
        stands_still_while_saving_power(TABLET);
    }
}

#[test]
fn saving_power_stands_still_on_a_laid_tablet() {
    if runs_alone(ALONE, "saving_power_stands_still_on_a_laid_tablet") {
        stands_still_while_saving_power(LAID_TABLET);
    }
}
