use std::time::Duration;

use akaru_stage::{
    Service,
    words::{EPISODES, PASSWORD, SERIES, USER},
};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, TABLET, runs_alone};
use crate::{
    PageKind, PlayerStyle, SignInData, SignInStep, VideoData, VideoMenuKind, navigation::Page,
};

const ALONE: &str = "watch";
const ONLY_ON_A_COMPUTER: [&str; 2] = ["Picture in picture", "Save a picture of the video"];

pub(super) fn connect(live: &Live, server: Service) {
    let sign_in = || live.ui.global::<SignInData>().get_step();
    let brand = if server == Service::Emby {
        "Emby"
    } else {
        "Jellyfin"
    };

    live.press_named(brand);
    live.until("the server form", || sign_in() == SignInStep::Server);
    live.write("Server address", &server.address());
    live.write("Username", USER);
    live.write("Password", PASSWORD);
    live.take("live", "sign-in");
    live.press_named("Sign in");
    live.until("the connection", || sign_in() == SignInStep::Connected);
    live.press_named("Continue");
}

pub(super) fn sign_in(live: &Live, server: Service) {
    live.stage.welcome(&[server]);
    live.start(Page::SignIn, PageKind::SignIn);
    connect(live, server);
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();
    live.take("live", "home");
}

pub(super) fn play(live: &Live, episode: usize) {
    let video = live.ui.global::<VideoData>();
    let name = format!("Play Episode {}, {}", episode + 1, EPISODES[episode]);

    live.find_by_scrolling(&name);
    live.press_named(&name);
    live.until("the film", || {
        live.ui.get_page() == PageKind::Player
            && video.get_episode_title() == EPISODES[episode]
            && video.get_progress() > 0.01
    });
}

pub(super) fn open_series(live: &Live) {
    assert!(live.reach("Libraries"));

    live.rest();
    live.take("live", "libraries");
    live.open_named("Series");
    live.rest();
    live.open_named(SERIES);
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.take("live", "title");
}

fn open_settings(live: &Live) {
    let video = live.ui.global::<VideoData>();

    live.press_named("Settings");
    live.until("the settings", || {
        video.get_menu() == VideoMenuKind::Settings
    });
    live.wait(Duration::from_millis(700));
}

fn plays_faster(live: &Live) {
    let video = live.ui.global::<VideoData>();

    live.press_named("Speed 1×");
    live.until("the speeds", || video.get_menu() == VideoMenuKind::Speed);
    live.wait(Duration::from_millis(700));
    live.take("live", "player-speeds");
    live.press_named(&live.containing("1.5×"));
    live.until("the film again", || video.get_menu() == VideoMenuKind::None);
    live.wait(Duration::from_millis(700));
    open_settings(live);

    assert_eq!(live.containing("Speed"), "Speed 1.5×");
}

fn watches_an_episode(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();
    let outside = LogicalPoint::new(size.width as f32 / 2.0, 90.0);
    let german = || {
        video
            .get_subtitle_tracks()
            .iter()
            .any(|track| track.chosen && track.name.contains("German"))
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);

    assert_eq!(video.get_episodes().row_count(), EPISODES.len());

    live.wait(Duration::from_millis(900));
    live.take("live", "player");
    live.press_named("Pause");
    live.until("the pause", || video.get_paused());
    live.press_named("Skip intro");
    live.until("the end of the opening", || video.get_progress() > 0.28);

    let line = live.placed_named("Seek").unwrap();
    let share = |at: f32| LogicalPoint::new(line.min_x() + line.width() * at, line.center().y);

    live.drag(share(video.get_progress()), line.width() * 0.3, 0.0);
    live.until("the new place", || {
        (video.get_progress() - 0.6).abs() < 0.06
    });
    live.press_named("Play");
    live.until("the film to go on", || !video.get_paused());

    live.press_named("Subtitles");
    live.until("the subtitles", || {
        video.get_menu() == VideoMenuKind::Subtitles
    });
    live.wait(Duration::from_millis(700));
    live.take("live", "subtitles");
    live.press_named("Subtitles, German SRT");
    live.until("the German subtitles", german);
    live.press(outside);
    live.until("the closed menu", || {
        video.get_menu() == VideoMenuKind::None
    });

    live.press_named("Episode 2, Second Signal");
    live.until("the second episode", || {
        video.get_episode_title() == EPISODES[1] && video.get_progress() > 0.01
    });
    live.wait(Duration::from_millis(900));
    live.take("live", "second-episode");
    live.until("the kept subtitles", german);
    open_settings(&live);
    live.take("live", "player-settings");

    for row in ONLY_ON_A_COMPUTER {
        assert!(!live.offered().iter().any(|name| name.contains(row)));
    }

    plays_faster(&live);
    live.press_named(&live.containing("Audio and subtitles"));
    live.until("the usual subtitles", || !german());
    live.press(outside);
    live.until("the closed settings", || {
        video.get_menu() == VideoMenuKind::None
    });
    live.press_named("Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session
        .runtime
        .block_on(live.session.router.flush_reports());

    let started: Vec<_> = live
        .told(Service::Jellyfin, "/Sessions/Playing")
        .iter()
        .map(|report| report.body["ItemId"].to_string())
        .collect();
    let stopped = live.told(Service::Jellyfin, "/Sessions/Playing/Stopped");

    assert_eq!(started, ["\"episode-0\"", "\"episode-1\""]);
    assert_eq!(stopped.len(), 2);
    assert!(stopped[0].body["PositionTicks"].as_u64().unwrap() > 200_000_000);

    live.was_understood_by(Service::Jellyfin);
}

fn watches_from_emby(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();

    sign_in(&live, Service::Emby);
    open_series(&live);
    play(&live, 0);
    live.press_named("Pause");
    live.until("the pause", || video.get_paused());
    live.press_named("Play");
    live.until("the film to go on", || !video.get_paused());
    live.press_named("Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session
        .runtime
        .block_on(live.session.router.flush_reports());

    let stopped = live.told(Service::Emby, "/Sessions/Playing/Stopped");

    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].body["ItemId"], "episode-0");

    live.was_understood_by(Service::Emby);
}

#[test]
fn an_episode_plays_from_emby_on_a_phone() {
    if runs_alone(ALONE, "an_episode_plays_from_emby_on_a_phone") {
        watches_from_emby(PHONE);
    }
}

#[test]
fn an_episode_plays_from_emby_on_a_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_emby_on_a_tablet") {
        watches_from_emby(TABLET);
    }
}

#[test]
fn every_look_of_the_player_works_on_a_phone_on_its_side() {
    if !runs_alone(
        ALONE,
        "every_look_of_the_player_works_on_a_phone_on_its_side",
    ) {
        return;
    }

    let mut live = Live::new(PHONE);

    let sideways = PhysicalSize::new(PHONE.height, PHONE.width);
    let bare = LogicalPoint::new(PHONE.height as f32 / 2.0, 90.0);

    sign_in(&live, Service::Jellyfin);
    open_series(&live);

    for (index, look) in [
        PlayerStyle::Islands,
        PlayerStyle::Floating,
        PlayerStyle::BigType,
    ]
    .into_iter()
    .enumerate()
    {
        play(&live, 0);
        live.turn(sideways);

        let shown = || live.ui.global::<VideoData>().get_controls_visible();
        let video = live.ui.global::<VideoData>();
        let show = || {
            if !shown() {
                live.press(bare);
                live.until("the controls", shown);
            }
            live.wait(Duration::from_millis(400));
        };

        video.set_style(look);
        video.invoke_seek_to(0.0);
        live.until("the start", || video.get_progress() < 0.1);
        show();
        live.take("live", &format!("sideways-{index}"));
        live.press_named("Pause");
        live.until("the pause", || video.get_paused());
        show();
        live.press_named("Forward 10 seconds");
        live.until("the jump", || video.get_progress() > 0.25);
        show();
        live.press_named("Play");
        live.until("the film to go on", || !video.get_paused());
        show();
        live.press_named("Episodes");
        live.until("the episode list", || video.get_episodes_open());
        live.wait(Duration::from_millis(700));
        live.take("live", &format!("sideways-{index}-episodes"));
        live.press_named(if index == 0 {
            "Episode 3, The Long Pier"
        } else {
            "Episode 3, The Long Pier, watched"
        });
        live.until("the third episode", || {
            video.get_episode_title() == EPISODES[2] && video.get_progress() > 0.01
        });
        video.invoke_seek_to(0.87);
        live.until("the next episode card", || !video.get_up_next().is_empty());
        live.wait(Duration::from_millis(700));
        live.take("live", &format!("sideways-{index}-next"));
        live.press_named("Play now");
        live.until("the next episode", || {
            video.get_episode_title() == EPISODES[3] && video.get_progress() > 0.01
        });
        live.turn(PHONE);
        live.press_named("Back");
        live.until("the title page again", || {
            live.ui.get_page() == PageKind::Title
        });
        live.rest();
    }

    live.was_understood_by(Service::Jellyfin);
}

#[test]
fn an_episode_plays_from_a_server_on_a_phone() {
    if runs_alone(ALONE, "an_episode_plays_from_a_server_on_a_phone") {
        watches_an_episode(PHONE);
    }
}

#[test]
fn an_episode_plays_from_a_server_on_a_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_a_server_on_a_tablet") {
        watches_an_episode(TABLET);
    }
}
