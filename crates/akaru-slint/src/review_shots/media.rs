use std::{cell::RefCell, rc::Rc, time::Duration};

use akaru_app::{
    LiveTvTab,
    live_tv::{Guide, GuideRange, live_timestamp},
};
use slint::{
    ComponentHandle, Model, ModelRc, PhysicalSize, VecModel,
    platform::{Key, WindowEvent},
};

use super::{
    Pump, Shots, StoryboardStore, hover_seek_bar,
    live_tv_shots::{live_channels, live_programmes},
    motion::motion_shots,
    music_card, music_cards, review_live_tv, review_music, review_window, still,
};
use crate::{
    AppWindow, FocusState, LiveTvData, MenuRow, Motion, MusicData, PageKind, ShellLayout,
    VideoData, VideoMenuKind,
    focus::Step,
    keys::Pressed,
    pages::{Context, Controller, live_tv::LiveTvController},
};

const FRAME: Duration = Duration::from_millis(16);

fn frames(pump: &Pump, count: usize, mut before: impl FnMut(usize)) -> usize {
    (0..count)
        .filter(|&index| {
            before(index);
            pump.clock.set(pump.clock.get() + FRAME);
            slint::platform::update_timers_and_animations();
            pump.window.draw_if_needed(|renderer| {
                renderer.render(&mut pump.pixels.borrow_mut(), pump.width);
            })
        })
        .count()
}

#[test]
fn hidden_video_controls_never_redraw_while_a_film_plays() {
    let (pump, ui, _context) = review_window(1024, 640);
    let video = ui.global::<VideoData>();

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Player);
    video.set_can_seek(true);
    video.set_controls_visible(true);
    pump.run_for(Duration::from_millis(100));
    frames(&pump, 90, |_| {});
    video.set_controls_visible(false);

    let fading = frames(&pump, 60, |_| {});
    let playing = frames(&pump, 60, |index| {
        video.set_progress(index as f32 / 60.0);
        video.set_buffered(0.5 + index as f32 / 120.0);
        video.set_time_text(format!("{index:02}:00").into());
    });

    assert!(fading > 2);
    assert_eq!(playing, 0);
}

#[test]
fn music_rests_once_its_player_has_opened() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();
    let songs = ["First", "Second", "Third"].map(|title| music_card(title, "", 1));

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Music);
    data.set_tracks(music_cards(&songs));
    data.set_queue(music_cards(&songs));
    data.set_queue_index(1);
    data.set_playing_track(1);
    data.set_current(songs[1].clone());
    data.set_visible(true);
    pump.run_for(Duration::from_millis(100));
    frames(&pump, 120, |_| {});

    assert_eq!(frames(&pump, 60, |_| {}), 0);

    data.set_expanded(true);

    assert!(frames(&pump, 60, |_| {}) > 2);
    assert_eq!(frames(&pump, 60, |_| {}), 0);

    data.set_queue_open(true);

    assert!(frames(&pump, 60, |_| {}) > 2);
    assert_eq!(frames(&pump, 60, |_| {}), 0);

    data.set_expanded(false);
    data.set_queue_open(false);

    assert!(frames(&pump, 60, |_| {}) > 2);
    assert_eq!(frames(&pump, 60, |_| {}), 0);
}

fn press(ui: &AppWindow, controller: &LiveTvController, key: Key) {
    let pressed = Pressed::plain(String::from(char::from(key)));

    if controller.key(ui, &pressed).is_some() {
        return;
    }

    let step = controller.focus().borrow_mut().handle(ui, &pressed);

    if let Step::Activate(focus) = step {
        controller.activate(ui, focus);
    }
}

#[test]
fn guide_keyboard_focus_stays_in_view_and_returns_after_a_sheet() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let app = std::sync::Arc::new(akaru_app::App::synthetic().unwrap());

    let artwork =
        crate::artwork_store::ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let cards = crate::cards::Cards::new(
        artwork,
        crate::frames::Frames::open(directory.path().join("frames")),
    );
    let context = Context::new(
        &ui,
        app,
        runtime.handle().clone(),
        cards,
        StoryboardStore::new(directory.path().join("storyboards"), 0),
        None,
        true,
    );

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::LiveTv);

    let controller = LiveTvController::open(&context, &ui, LiveTvTab::Guide);
    let start = live_timestamp() - 20 * 3_600;
    let channels = live_channels();

    let programmes = live_programmes(start, &channels);
    let range = GuideRange {
        start,
        end: start + 7 * 86_400,
    };

    controller.show_guide(Guide::new(range, channels, programmes, Vec::new()));
    pump.run_for(Duration::from_millis(100));
    frames(&pump, 120, |_| {});

    let data = ui.global::<LiveTvData>();
    let state = ui.global::<FocusState>();

    data.set_time_offset(-19.5 * 480.0);
    frames(&pump, 10, |_| {});

    let settle = || frames(&pump, 60, |_| {});
    let go = |key: Key, times: usize| {
        for _ in 0..times {
            press(&ui, &controller, key);
            frames(&pump, 3, |_| {});
        }
        settle();
    };
    let in_view = || {
        let spot = data.get_guide_focus();
        let view = controller.guide_viewport();
        let (x, y) = (view.x as f32, view.y as f32);
        let (width, height) = (view.width as f32, view.height as f32);

        let shown = (spot.x + spot.width).min(x + width) - spot.x.max(x);
        let whole_row = spot.y > y - 1.0 && spot.y + 60.0 < y + height + 1.0;

        spot.active && shown > spot.width.min(60.0) - 1.0 && whole_row
    };

    go(Key::Tab, 1);

    assert_eq!((state.get_row(), state.get_item()), (0, 0));

    for _ in 0..4 {
        if state.get_row() < 10 {
            go(Key::DownArrow, 1);
        }
    }

    assert!(state.get_row() >= 10);

    let entered = data.get_guide_focus();

    assert!(in_view());
    assert_eq!(entered.y, 0.0);

    go(Key::RightArrow, 6);

    let later = data.get_guide_focus();

    assert!(later.x > entered.x);
    assert!(in_view());

    go(Key::DownArrow, 12);

    assert_eq!(data.get_guide_focus().y, 12.0 * 60.0);
    assert!(in_view());

    press(&ui, &controller, Key::DownArrow);
    frames(&pump, 1, |_| {});
    press(&ui, &controller, Key::LeftArrow);
    settle();

    assert_eq!(data.get_guide_focus().y, 13.0 * 60.0);
    assert!(in_view());

    let below = data.get_guide_focus();

    go(Key::UpArrow, 13);

    let chosen = data.get_guide_focus();

    assert_eq!(chosen.y, 0.0);
    assert!(chosen.x < below.x + below.width && below.x < chosen.x + chosen.width);
    assert!(in_view());

    press(&ui, &controller, Key::Return);

    assert_eq!(data.get_dialog(), 1);
    assert_eq!(state.get_row(), 5);

    press(&ui, &controller, Key::Escape);

    let pumped = std::time::Instant::now();

    while data.get_dialog() > 0 && pumped.elapsed() < Duration::from_secs(5) {
        pump.step();
        press(&ui, &controller, Key::Escape);
    }

    assert_eq!(data.get_dialog(), 0);
    assert_eq!(state.get_row(), 10);
    assert_eq!(data.get_guide_focus(), chosen);

    settle();

    assert_eq!(settle(), 0);

    go(Key::UpArrow, 1);

    assert_eq!(state.get_row(), 3);

    go(Key::LeftArrow, 1);

    assert_eq!(state.get_section(), ui.global::<crate::Ids>().get_live_tv());
    assert_eq!(state.get_row(), 2);

    controller.leave();
}

#[test]
fn frost_tracks_the_menu_only_while_moving() {
    let (pump, ui, _context) = review_window(1024, 640);
    let video = ui.global::<VideoData>();
    let history = Rc::new(RefCell::new(Vec::new()));
    let reported = history.clone();

    video.on_frost_changed(move |regions| {
        reported
            .borrow_mut()
            .push(regions.iter().filter(|r| r.width > 0.0).collect::<Vec<_>>());
    });

    let advance = |ms| {
        pump.clock.set(pump.clock.get() + Duration::from_millis(ms));
        pump.step();
    };

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Player);
    video.set_diagnostics("Software video".into());
    video.set_menu_rows(ModelRc::new(VecModel::from(vec![MenuRow::default(); 5])));
    pump.run_for(Duration::from_secs(2));
    video.set_menu(VideoMenuKind::Settings);
    advance(1);
    advance(45);

    let opening = history.borrow().last().unwrap().clone();

    assert_eq!(opening.len(), 2);
    assert!((307.0..320.0).contains(&opening[1].width));

    advance(500);
    advance(20);

    let open = history.borrow().last().unwrap().clone();

    assert_eq!(open[1].width, 320.0);
    assert_eq!(open[0].x, open[1].x);
    assert_eq!(open[0].y + open[0].height + 6.0, open[1].y);

    let count = history.borrow().len();

    video.set_progress(0.7);
    video.set_time_text("00:07".into());
    advance(200);

    assert_eq!(history.borrow().len(), count);

    video.set_menu(VideoMenuKind::None);
    advance(1);
    advance(40);

    let closing = history.borrow().last().unwrap().clone();

    assert_eq!(closing.len(), 2);
    assert!(closing[1].width < open[1].width);

    advance(200);

    assert!(history.borrow().last().unwrap().is_empty());

    ui.global::<ShellLayout>().set_reduced_motion(true);
    video.set_menu(VideoMenuKind::Audio);
    advance(1);

    let audio = history.borrow().last().unwrap().clone();

    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].width, 320.0);

    video.set_menu(VideoMenuKind::None);
    advance(1);

    assert!(history.borrow().last().unwrap().is_empty());
}

fn player(shots: &Shots, strips: bool) {
    let video = shots.ui.global::<VideoData>();

    shots.ui.set_page(PageKind::Player);
    video.set_controls_visible(true);
    video.set_episode_title("Second Signal".into());
    video.set_series_title("Orbit of Ash · S1 E2".into());
    video.set_still(still(130));
    video.set_time_text("08:12 / 24:00".into());
    video.set_progress(0.34);
    video.set_buffered(0.65);
    video.set_menu_rows(ModelRc::new(VecModel::from(
        [
            "Skip intros",
            "Skip recaps",
            "Skip credits",
            "Play next episode",
            "Shaders",
            "Picture",
            "Chapters",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, label)| MenuRow {
            key: index as i32,
            label: label.into(),
            detail: ["On", "Off", "Off", "On", "Off", "Fit", "3"][index].into(),
            selected: index == 0 || index == 3,
            heading: false,
        })
        .collect::<Vec<_>>(),
    )));
    video.set_diagnostics("Software video".into());
    shots.take("controls.png");
    video.set_menu(VideoMenuKind::Settings);
    if strips {
        shots.strip("menu-in", 12);
    }
    shots.take("settings.png");
    video.set_menu(VideoMenuKind::None);
    if strips {
        shots.strip("menu-out", 6);
    }
    video.set_preview_image(still(210));
    video.set_thumbnails_ready(true);
    video.set_preview_time("12:00".into());
    video.set_preview_chapter("Chapter 2".into());
    hover_seek_bar(shots, 0.5);
    shots.take("preview.png");
    if strips {
        hover_seek_bar(shots, 0.75);
        shots.strip("seek", 6);
    }
    shots.ui.window().dispatch_event(WindowEvent::PointerExited);
    video.set_skip_label("Skip credits".into());
    video.set_up_next("S01 E03".into());
    video.set_next_title("A quiet morning".into());
    video.set_next_art(still(200));
    video.set_countdown(7);
    if strips {
        shots.strip("next", 12);
    }
    shots.take("next.png");
    video.set_skip_label("".into());
    video.set_up_next("".into());
    video.set_next_art(Default::default());
    video.set_controls_visible(false);
    if strips {
        shots.strip("hide", 6);
    }
    shots.take("hidden.png");
    video.set_controls_visible(true);
    video.set_flash_visible(true);
    if strips {
        shots.strip("show", 12);
    }
    video.set_flash_visible(false);
    video.set_compact(true);
    shots.take("compact.png");
    video.set_compact(false);
}

fn render(width: u32, height: u32) {
    let shots = motion_shots(&format!("media-{width}"), PhysicalSize::new(width, height)).unwrap();
    let strips = width == 1024;

    player(&shots, strips);
    review_music(&shots);
    if strips {
        let data = shots.ui.global::<MusicData>();

        data.set_visible(true);
        shots.take("mini.png");
        data.set_expanded(true);
        shots.strip("expand", 15);
        data.set_current(music_card("Passenger Lights", "Soft Weather", 3));
        shots.strip("cover", 13);
        data.set_queue_open(true);
        shots.strip("queue", 12);
        data.set_queue_open(false);
        data.set_expanded(false);
        shots.strip("minimize", 7);
        data.set_visible(false);
    }
    review_live_tv(&shots);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_compact() {
    render(1024, 640);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_regular() {
    render(1440, 900);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_wide() {
    render(1920, 1080);
}
