use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_stage::{
    Service, Stage,
    words::{EPISODES, PASSWORD, SERIES, USER},
};
use akaru_ui::EdgeGrip;
use i_slint_core::{
    input::TouchPhase,
    lengths::{LogicalPoint, LogicalRect, LogicalSize},
};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, SharedString};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone};
use crate::{
    PageKind, PlaybackFailure, PlayerStyle, PlayerTouch, SignInData, SignInStep, VideoData,
    VideoMenuKind, navigation::Page,
};

const ALONE: &str = "watch";
const ONLY_ON_A_COMPUTER: [&str; 2] = ["Picture in picture", "Save a picture of the video"];
const BARE: f32 = 90.0;
const NOT_THERE_YET: f32 = 0.8;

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

fn bare_place(live: &Live) -> LogicalPoint {
    LogicalPoint::new(live.size.width as f32 / 2.0, BARE)
}

pub(super) fn show_controls(live: &Live) {
    let shown = || live.ui.global::<VideoData>().get_controls_visible();

    if !shown() {
        live.press(bare_place(live));
        live.until("the controls", shown);
    }
    live.wait(Duration::from_millis(400));
}

pub(super) fn starts_over(live: &Live) {
    let video = live.ui.global::<VideoData>();

    video.invoke_seek_to(0.0);
    live.until("the start", || video.get_progress() < 0.1);
}

fn controls_answer_a_finger(live: &Live) {
    let video = live.ui.global::<VideoData>();
    let shown = || video.get_controls_visible();
    let nearly_gone = Duration::from_millis(3000);
    let past_the_first_rest = Duration::from_millis(2500);

    live.until("the controls to fade", || !shown());
    live.press(bare_place(live));

    assert!(shown());

    live.press(bare_place(live));

    assert!(!shown());

    live.press(bare_place(live));
    live.wait(nearly_gone);
    live.press(live.named("Forward 10 seconds").unwrap().center());
    live.wait(past_the_first_rest);

    assert!(shown());

    starts_over(live);
    drags_the_line_slowly(live);
    live.until("the controls to fade again", || !shown());
}

fn drags_the_line_slowly(live: &Live) {
    let video = live.ui.global::<VideoData>();
    let line = live.placed_named("Seek").unwrap();
    let share = |at: f32| LogicalPoint::new(line.min_x() + line.width() * at, line.center().y);

    live.touch(share(0.4), TouchPhase::Started);
    for step in 1..=10_u8 {
        live.touch(share(0.4 + f32::from(step) * 0.02), TouchPhase::Moved);
        live.wait(Duration::from_millis(500));
    }

    assert!(video.get_controls_visible());

    live.touch(share(0.6), TouchPhase::Ended);
    live.until("the place the finger chose", || {
        (video.get_progress() - 0.6).abs() < 0.06
    });
}

pub(super) fn press_control(live: &Live, name: &str) {
    let control = || live.named(name).map(|rect| rect.center());

    live.until(name, || {
        show_controls(live);
        control().is_some()
    });
    live.press(control().unwrap());
}

fn open_episodes(live: &Live) {
    let video = live.ui.global::<VideoData>();

    if live.lies() {
        press_control(live, "Episodes");
        live.until("the episode list", || video.get_episodes_open());
        live.wait(Duration::from_millis(700));
    }
    live.until("the episodes", || {
        video.get_episodes().row_count() == EPISODES.len()
    });
}

fn open_settings(live: &Live) {
    let video = live.ui.global::<VideoData>();

    press_control(live, "Settings");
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

fn watch_the_edge(live: &Live) -> Rc<Cell<LogicalRect>> {
    let held = Rc::new(Cell::new(LogicalRect::default()));
    let grip = live.ui.global::<EdgeGrip>();

    grip.on_hold({
        let held = Rc::clone(&held);

        move |x, y, width, height| {
            held.set(LogicalRect::new(
                LogicalPoint::new(x, y),
                LogicalSize::new(width, height),
            ));
        }
    });
    grip.on_let_go({
        let held = Rc::clone(&held);

        move || held.set(LogicalRect::default())
    });

    held
}

fn watches_an_episode(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();
    let held = watch_the_edge(&live);
    let outside = bare_place(&live);
    let subtitles = if live.lies() {
        "Audio and subtitles"
    } else {
        "Subtitles"
    };
    let german = || {
        video
            .get_subtitle_tracks()
            .iter()
            .any(|track| track.chosen && track.name.contains("German"))
    };

    let japanese = || {
        video
            .get_audio_tracks()
            .iter()
            .any(|track| track.chosen && track.name.contains("Japanese"))
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);
    live.wait(Duration::from_millis(900));
    live.take("live", "player");
    press_control(&live, "Pause");
    live.until("the pause", || video.get_paused());
    live.press_named("Skip intro");
    live.until("the end of the opening", || video.get_progress() > 0.28);

    show_controls(&live);

    let line = live.placed_named("Seek").unwrap();
    let share = |at: f32| LogicalPoint::new(line.min_x() + line.width() * at, line.center().y);

    assert!(held.get().contains(share(0.0)), "{:?}", held.get());

    live.drag(share(video.get_progress()), line.width() * 0.3, 0.0);
    live.until("the new place", || {
        (video.get_progress() - 0.6).abs() < 0.06
    });
    press_control(&live, "Play");
    live.until("the film to go on", || !video.get_paused());
    starts_over(&live);

    press_control(&live, subtitles);
    live.until("the subtitles", || {
        video.get_menu() == VideoMenuKind::Subtitles
    });
    live.wait(Duration::from_millis(700));
    live.take("live", "subtitles");
    live.press_named("Subtitles, German SRT");
    live.until("the German subtitles", german);
    if !live.lies() {
        live.press(outside);
        live.until("the closed subtitles", || {
            video.get_menu() == VideoMenuKind::None
        });
        press_control(&live, "Audio");
        live.until("the sound tracks", || {
            video.get_menu() == VideoMenuKind::Audio
        });
        live.wait(Duration::from_millis(700));
    }

    assert!(!japanese());

    live.press_named(&live.starting("Audio, Japanese"));
    live.until("the Japanese sound", japanese);
    live.take("live", "sound-tracks");
    live.press(outside);
    live.until("the closed menu", || {
        video.get_menu() == VideoMenuKind::None
    });

    video.invoke_seek_to(0.6);
    live.until("the new place again", || {
        (video.get_progress() - 0.6).abs() < 0.06
    });
    open_episodes(&live);
    live.press_named("Episode 2, Second Signal");
    live.until("the second episode", || {
        video.get_episode_title() == EPISODES[1] && video.get_progress() > 0.01
    });
    live.wait(Duration::from_millis(900));
    live.take("live", "second-episode");
    live.until("the kept subtitles and sound", || german() && japanese());
    open_settings(&live);
    live.take("live", "player-settings");

    let offers = |part: &str| live.offered().iter().any(|name| name.contains(part));

    for row in ONLY_ON_A_COMPUTER {
        assert!(!offers(row), "{row}");
    }

    assert!(!(live.lies() && offers("Full screen")));

    plays_faster(&live);
    live.press_named(&live.containing("Back to defaults"));
    live.until("the usual subtitles and sound", || !german() && !japanese());

    let speed = live.named(&live.containing("Speed")).unwrap().center();

    if live.lies() {
        live.press(outside);
    } else {
        live.drag(speed, 0.0, 40.0);

        assert_eq!(video.get_menu(), VideoMenuKind::Settings, "a short pull");

        live.drag(speed, 0.0, 180.0);
    }
    live.until("the closed settings", || {
        video.get_menu() == VideoMenuKind::None
    });
    press_control(&live, "Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
    live.until("the free edge", || held.get().is_empty());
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
    assert_eq!(stopped[0].body["AudioStreamIndex"], 1);
    assert!(stopped[0].body["PositionTicks"].as_u64().unwrap() > 200_000_000);

    live.was_understood_by(Service::Jellyfin);
}

fn keeps_the_page_when_the_player_starts_over(size: PhysicalSize) {
    let live = Live::new(size);
    let router = &live.session.router;
    let touch = live.ui.global::<PlayerTouch>();
    let video = live.ui.global::<VideoData>();
    let is_told = || {
        video.get_episodes().row_count() == EPISODES.len() && !video.get_about_story().is_empty()
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, EPISODES.len() - 1);
    live.until("the page below the film", is_told);
    video.invoke_seek_to(0.98);
    live.until("the end", || video.get_paused());

    let before = touch.get_opened();

    video.set_about_story(SharedString::new());
    video.set_episodes(ModelRc::default());
    router.start(router.current());
    live.until("the film once more", || touch.get_opened() != before);
    live.until("the page below the same film", is_told);
    live.until("the moving film", || !video.get_paused());
    live.take("live", "started-over");
}

fn watches_from_emby(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();

    sign_in(&live, Service::Emby);
    open_series(&live);
    play(&live, 0);
    press_control(&live, "Pause");
    live.until("the pause", || video.get_paused());
    press_control(&live, "Play");
    live.until("the film to go on", || !video.get_paused());
    press_control(&live, "Back");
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
fn an_episode_plays_from_emby_on_a_laid_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_emby_on_a_laid_tablet") {
        watches_from_emby(LAID_TABLET);
    }
}

fn every_look_plays(upright: PhysicalSize, laid: PhysicalSize) {
    let mut live = Live::new(upright);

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
        live.turn(laid);

        let video = live.ui.global::<VideoData>();

        video.set_style(look);
        starts_over(&live);
        controls_answer_a_finger(&live);
        starts_over(&live);
        show_controls(&live);
        live.take("live", &format!("sideways-{index}"));
        press_control(&live, "Pause");
        live.until("the pause", || video.get_paused());
        press_control(&live, "Forward 10 seconds");
        live.until("the jump", || video.get_progress() > 0.25);
        press_control(&live, "Play");
        live.until("the film to go on", || !video.get_paused());
        press_control(&live, "Episodes");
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
        live.turn(upright);
        press_control(&live, "Back");
        live.until("the title page again", || {
            live.ui.get_page() == PageKind::Title
        });
        live.rest();
    }

    live.was_understood_by(Service::Jellyfin);
}

fn no_button_covers(live: &Live, message: &str) {
    let words = live.placed_named(message).unwrap();

    for name in ["Play", "Pause", "Back 10 seconds", "Forward 10 seconds"] {
        if let Some(button) = live.placed_named(name) {
            assert!(!button.intersects(&words), "{name}");
        }
    }
}

fn goes_on_after_it_broke_off(
    size: PhysicalSize,
    name: &str,
    reason: &str,
    serve: impl Fn(&Stage, bool),
) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();
    let failure = live.ui.global::<PlaybackFailure>();

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    live.stage.send_slowly(true);
    play(&live, 0);
    serve(&live.stage, false);
    video.invoke_seek_to(NOT_THERE_YET);
    live.until("the note that the film is fetched again", || {
        video.get_status() == "Reconnecting…"
    });
    show_controls(&live);
    live.take("live", &format!("{name}-reconnecting"));
    no_button_covers(&live, "Reconnecting…");
    live.until("the reason", || failure.get_visible());
    live.wait(Duration::from_millis(700));
    live.take("live", &format!("{name}-reason"));

    assert_eq!(live.ui.get_page(), PageKind::Player);
    assert_eq!(failure.get_reason(), reason);

    live.stage.send_slowly(false);
    serve(&live.stage, true);
    live.press_named("Try again");
    live.until("the film at its place", || {
        !failure.get_visible()
            && video.get_status().is_empty()
            && (video.get_progress() - NOT_THERE_YET).abs() < 0.06
    });
    live.wait(Duration::from_millis(700));
    live.take("live", &format!("{name}-tried-again"));

    let place = video.get_progress();

    press_control(&live, "Play");
    live.until("the film to go on", || video.get_progress() > place + 0.02);
}

fn refuse_the_film(stage: &Stage, served: bool) {
    if served {
        stage.welcome(&[Service::Jellyfin]);
    } else {
        stage.close(Service::Jellyfin);
    }
}

#[test]
fn a_film_that_breaks_off_goes_on_where_it_was_on_a_phone() {
    if runs_alone(
        ALONE,
        "a_film_that_breaks_off_goes_on_where_it_was_on_a_phone",
    ) {
        goes_on_after_it_broke_off(
            PHONE,
            "refused",
            "The server didn’t send the film",
            refuse_the_film,
        );
    }
}

#[test]
fn a_film_goes_on_where_it_was_after_its_server_was_out_of_reach() {
    if runs_alone(
        ALONE,
        "a_film_goes_on_where_it_was_after_its_server_was_out_of_reach",
    ) {
        goes_on_after_it_broke_off(
            PHONE,
            "out-of-reach",
            "Can’t reach the server",
            |stage, served| stage.cut_the_line(!served),
        );
    }
}

#[test]
fn a_film_that_breaks_off_goes_on_where_it_was_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_film_that_breaks_off_goes_on_where_it_was_on_a_laid_tablet",
    ) {
        goes_on_after_it_broke_off(
            LAID_TABLET,
            "refused",
            "The server didn’t send the film",
            refuse_the_film,
        );
    }
}

#[test]
fn every_look_of_the_player_works_on_a_phone_on_its_side() {
    if runs_alone(
        ALONE,
        "every_look_of_the_player_works_on_a_phone_on_its_side",
    ) {
        every_look_plays(PHONE, PhysicalSize::new(PHONE.height, PHONE.width));
    }
}

#[test]
fn every_look_of_the_player_works_on_a_laid_tablet() {
    if runs_alone(ALONE, "every_look_of_the_player_works_on_a_laid_tablet") {
        every_look_plays(TABLET, LAID_TABLET);
    }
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

#[test]
fn the_page_below_a_film_stays_when_its_player_starts_over() {
    if runs_alone(
        ALONE,
        "the_page_below_a_film_stays_when_its_player_starts_over",
    ) {
        keeps_the_page_when_the_player_starts_over(PHONE);
    }
}

#[test]
fn an_episode_plays_from_a_server_on_a_laid_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_a_server_on_a_laid_tablet") {
        watches_an_episode(LAID_TABLET);
    }
}
