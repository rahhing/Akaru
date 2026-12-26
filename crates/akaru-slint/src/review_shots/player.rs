use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use slint::{
    ComponentHandle, Image, LogicalPosition, Model, ModelRc, PhysicalSize, SharedString, VecModel,
    platform::{PointerEventButton, WindowEvent},
};

use super::{Pump, SlintContext, hover_seek_bar, motion::motion_shots, review_window, still};
use crate::{
    AppWindow, MenuRow, Motion, PageKind, PlayerEpisode, PlayerFact, PlayerStyle, SeekSegment,
    ShellLayout, TitlePersonRow, TrackRow, VideoData, VideoFrostRect, VideoMenuKind,
};

pub(super) const TITLE_PILL: usize = 0;
pub(super) const MOVES_PILL: usize = 1;
pub(super) const LINE_PILL: usize = 2;
pub(super) const TOOLS_PILL: usize = 3;
pub(super) const VOLUME_CAPSULE: usize = 4;
pub(super) const FACTS: usize = 6;
pub(super) const ROWS: usize = 7;
pub(super) const TRACKS: usize = 8;
pub(super) const UP_NEXT: usize = 9;
pub(super) const VOLUME_HINT: usize = 12;
pub(super) const EPISODES: usize = 13;
pub(super) const CAST: usize = 14;

const FRAME: Duration = Duration::from_millis(16);
const STYLES: [(PlayerStyle, &str); 3] = [
    (PlayerStyle::Islands, "islands"),
    (PlayerStyle::Floating, "floating"),
    (PlayerStyle::BigType, "big-type"),
];

pub(super) fn region(ui: &AppWindow, index: usize) -> VideoFrostRect {
    ui.global::<VideoData>()
        .get_frost_regions()
        .row_data(index)
        .unwrap()
}

pub(super) fn shown(region: &VideoFrostRect) -> bool {
    region.width > 0.0 && region.height > 0.0
}

fn glass(ui: &AppWindow) -> Vec<usize> {
    ui.global::<VideoData>()
        .get_frost_regions()
        .iter()
        .enumerate()
        .filter(|(_, region)| shown(region))
        .map(|(index, _)| index)
        .collect()
}

fn frames(pump: &Pump, count: usize) -> usize {
    (0..count)
        .filter(|_| {
            pump.clock.set(pump.clock.get() + FRAME);
            slint::platform::update_timers_and_animations();
            pump.window.draw_if_needed(|renderer| {
                renderer.render(&mut pump.pixels.borrow_mut(), pump.width);
            })
        })
        .count()
}

pub(super) fn come_to_rest(pump: &Pump) {
    frames(pump, 90);
}

fn list<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<_>>()))
}

fn track(id: i32, name: &str, detail: &str, chosen: bool) -> TrackRow {
    TrackRow {
        id,
        name: name.into(),
        detail: detail.into(),
        chosen,
    }
}

pub(super) fn film(ui: &AppWindow) {
    let video = ui.global::<VideoData>();
    let segments = [
        (0.0, 0.06, "Opening", true),
        (0.06, 0.48, "Part A", false),
        (0.48, 0.92, "Part B", false),
        (0.92, 1.0, "Ending", true),
    ];
    let rows = [
        ("Skip intros", "On", true),
        ("Skip recaps", "Off", false),
        ("Skip credits", "Off", false),
        ("Play next episode", "On", true),
        ("Shaders", "Off", false),
        ("Picture", "Fit", false),
        ("Chapters", "4", false),
        ("Characters", "", false),
        ("Save a picture of the video", "", false),
        ("Playback details", "", false),
    ];
    let facts = [
        ("Video", "H.265 · 3840 × 2160 · 23.976 fps"),
        ("Colours", "Dolby Vision, profile 8 · yuv420p10"),
        ("Decoded by", "Graphics card (vulkan)"),
        ("Shown by", "The desktop (Wayland)"),
        ("Sound", "Dolby Digital Plus · 5.1"),
        ("Video data", "14.2 Mbit/s"),
        ("Sound data", "640 kbit/s"),
        ("Loaded ahead", "48 seconds"),
        ("Frames lost", "0"),
    ];
    let people = [
        ("Ash Verren", "Main"),
        ("Mira of the Long Harbour", "Main"),
        ("Tomas", "Supporting"),
        ("Keeper", "Supporting"),
        ("Ilse Marrow", "Supporting"),
        ("Old Dace", "Supporting"),
        ("The Signalman", ""),
        ("Nim", "Supporting"),
    ];
    let titles = [
        "The Beginning of Night",
        "Second Signal",
        "The Return",
        "",
        "A much longer title that needs two lines to fit in here",
        "Those Who Wait",
        "Harbour",
        "Last Train",
    ];

    ui.set_page(PageKind::Player);
    video.set_series_title("Orbit of Ash · S2 E2".into());
    video.set_episode_title("Second Signal".into());
    video.set_still(still(130));
    video.set_progress(0.38);
    video.set_buffered(0.62);
    video.set_can_seek(true);
    video.set_can_advance(true);
    video.set_controls_visible(true);
    video.set_volume(70.0);
    video.set_volume_limit(150.0);
    video.set_time_text("09:07 / 24:00".into());
    video.set_time_elapsed("9:07".into());
    video.set_time_total("24:00".into());
    video.set_time_left("−14:53".into());
    video.set_remaining("15 min left".into());
    video.set_ends_at("22:41".into());
    video.set_story(
        "Two old friends meet on the bridge while the city sleeps. One of them has already \
         decided how the night will end."
            .into(),
    );
    video.set_next_title("The Return".into());
    video.set_next_number("S2 E3".into());
    video.set_next_detail("24m".into());
    video.set_next_art(still(200));
    video.set_segments(list(segments.map(|(start, end, title, cue)| SeekSegment {
        cue,
        start,
        end,
        title: title.into(),
    })));
    video.set_audio_tracks(list([
        track(1, "Japanese", "FLAC · Stereo", true),
        track(2, "English", "AAC · Stereo", false),
        track(3, "Commentary", "AAC · Stereo", false),
    ]));
    video.set_subtitle_tracks(list([
        track(0, "Off", "", false),
        track(1, "English", "Full · ASS", true),
        track(2, "English", "Signs and songs", false),
        track(3, "Swedish", "SRT", false),
    ]));
    video.set_subtitle_size("100 %".into());
    video.set_subtitle_delay("0.0 s".into());
    video.set_audio_delay("0.0 s".into());
    video.set_menu_rows(list(rows.into_iter().enumerate().map(
        |(index, (label, detail, selected))| MenuRow {
            key: index as i32,
            label: label.into(),
            detail: detail.into(),
            selected,
            heading: false,
        },
    )));
    video.set_facts(list(facts.map(|(label, value)| PlayerFact {
        label: label.into(),
        value: value.into(),
    })));
    video.set_cast(list(people.into_iter().enumerate().map(
        |(index, (name, detail))| TitlePersonRow {
            name: name.into(),
            detail: detail.into(),
            portrait: if index == 3 {
                Image::default()
            } else {
                still(90 + index as u8 * 14)
            },
            portrait_url: SharedString::default(),
        },
    )));
    video.set_episodes_available(true);
    video.set_seasons(list(["Season 1", "Season 2"].map(SharedString::from)));
    video.set_season(1);
    video.set_current_episode(1);
    video.set_episodes(list(titles.into_iter().enumerate().map(
        |(index, title)| PlayerEpisode {
            key: (index + 1).to_string().into(),
            number: format!("Episode {}", index + 1).into(),
            title: title.into(),
            detail: "24m".into(),
            art: still(110 + index as u8 * 12),
            progress: [1.0, 0.38].get(index).copied().unwrap_or_default(),
            watched: index == 0,
            current: index == 1,
            hidden: index == 3,
            savable: index > 1,
            ..PlayerEpisode::default()
        },
    )));
}

fn opened(width: u32, height: u32) -> (Pump, AppWindow, SlintContext) {
    let (pump, ui, context) = review_window(width, height);

    ui.global::<Motion>().set_live(true);
    film(&ui);
    pump.run_for(Duration::from_millis(100));
    frames(&pump, 90);

    (pump, ui, context)
}

#[test]
fn compact_player_clears_all_glass_even_during_a_hint() {
    let (pump, ui, _context) = opened(1160, 720);
    let video = ui.global::<VideoData>();

    video.set_toast("Saved".into());
    frames(&pump, 10);

    assert!(!glass(&ui).is_empty());

    video.set_compact(true);
    ui.window().set_size(PhysicalSize::new(320, 180));
    frames(&pump, 2);

    assert!(glass(&ui).is_empty());

    video.set_status("Waiting".into());
    video.set_up_next("Next".into());
    frames(&pump, 20);

    assert!(glass(&ui).is_empty());

    video.set_compact(false);
    frames(&pump, 20);

    assert!(!glass(&ui).is_empty());
}

#[test]
fn compact_player_at_320_pixels_keeps_the_buttons_and_line_apart() {
    let (pump, ui, _context) = opened(1160, 720);
    let video = ui.global::<VideoData>();
    let action = Rc::new(Cell::new(""));
    let report = |name| {
        let action = action.clone();

        move || action.set(name)
    };

    video.on_back(report("close"));
    video.on_toggle_pip(report("restore"));
    video.on_toggle_pause(report("pause"));
    video.on_skip_marker(report("skip"));
    video.on_play_next(report("next"));
    video.on_cancel_next(report("cancel"));

    let seek = report("seek");

    video.on_seek_to(move |fraction| {
        if (fraction - 0.5).abs() < 0.01 {
            seek();
        }
    });
    video.set_skip_label("Skip credits".into());
    video.set_compact(true);
    ui.window().set_size(PhysicalSize::new(320, 180));
    frames(&pump, 20);

    let check = |x, y, expected| {
        point(&ui, x, y);
        frames(&pump, 2);

        assert!(video.get_pointer_on_controls(), "{expected}");

        click(&ui, x, y);

        assert_eq!(action.replace(""), expected);
    };

    check(28.0, 28.0, "close");
    check(292.0, 28.0, "restore");
    check(160.0, 90.0, "pause");
    check(252.0, 90.0, "skip");
    check(160.0, 160.0, "seek");

    video.set_up_next("Next".into());
    frames(&pump, 20);

    check(48.0, 90.0, "cancel");
    check(252.0, 90.0, "next");
}

fn point(ui: &AppWindow, x: f32, y: f32) {
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
}

fn press(ui: &AppWindow, x: f32, y: f32) {
    point(ui, x, y);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}

fn click(ui: &AppWindow, x: f32, y: f32) {
    press(ui, x, y);
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}

fn pill_button(pill: &VideoFrostRect, index: usize) -> (f32, f32) {
    (
        pill.x + 33.0 + index as f32 * 48.0,
        pill.y + pill.height / 2.0,
    )
}

#[test]
fn every_style_rests_whether_its_controls_show_or_hide() {
    let (pump, ui, _context) = opened(1024, 640);
    let video = ui.global::<VideoData>();

    for (style, name) in STYLES {
        video.set_style(style);
        video.set_controls_visible(true);
        frames(&pump, 90);

        assert_eq!(frames(&pump, 60), 0, "{name} never settles");

        video.set_controls_visible(false);

        assert!(frames(&pump, 60) > 2, "{name} leaves without moving");

        let playing = (0..60)
            .map(|index| {
                video.set_progress(index as f32 / 60.0);
                video.set_buffered(0.5 + index as f32 / 120.0);
                video.set_time_text(format!("{index:02}:00").into());
                video.set_time_elapsed(format!("{index}:00").into());
                video.set_time_left(format!("−{index}:00").into());
                frames(&pump, 1)
            })
            .sum::<usize>();

        assert_eq!(playing, 0, "{name} draws while hidden");
    }
}

#[test]
fn menus_pause_screen_and_episode_list_come_to_rest() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let settles = |what: &str| {
        assert!(frames(&pump, 90) > 2, "{what} does not move");
        assert_eq!(frames(&pump, 60), 0, "{what} never settles");
    };

    for (style, name) in STYLES {
        video.set_style(style);
        frames(&pump, 90);

        for menu in [VideoMenuKind::Subtitles, VideoMenuKind::Settings] {
            video.set_menu(menu);
            settles(name);
            video.set_menu(VideoMenuKind::None);
            settles(name);
        }

        video.set_episodes_open(true);
        settles("the episode list");
        video.set_episodes_open(false);
        settles("the episode list");
        video.set_paused(true);
        video.set_resting(true);
        settles("the pause screen");
        video.set_paused(false);
        video.set_resting(false);
        settles("the pause screen");
        video.set_up_next("S2 E3".into());
        video.set_countdown(7);
        settles("up next");
        video.set_up_next("".into());
        settles("up next");
        video.set_facts_open(true);
        settles("the playback details");
        video.set_facts_open(false);
        settles("the playback details");
        video.set_cast_open(true);
        settles("the characters");
        video.set_cast_open(false);
        settles("the characters");
    }
}

#[test]
fn reduced_motion_only_shows_end_states() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let jumps_there = |what: &str| {
        assert!(frames(&pump, 3) > 0, "{what} is not drawn");
        assert_eq!(frames(&pump, 30), 0, "{what} still moves");
    };

    ui.global::<ShellLayout>().set_reduced_motion(true);
    video.set_style(PlayerStyle::BigType);
    frames(&pump, 30);

    for (style, name) in STYLES {
        video.set_style(style);
        jumps_there(name);
        video.set_controls_visible(false);
        jumps_there(name);
        video.set_controls_visible(true);
        jumps_there(name);
        video.set_menu(VideoMenuKind::Subtitles);
        jumps_there("the track menu");
        video.set_menu(VideoMenuKind::None);
        jumps_there("the track menu");
        video.set_episodes_open(true);
        jumps_there("the episode list");
        video.set_episodes_open(false);
        jumps_there("the episode list");
        video.set_resting(true);
        jumps_there("the pause screen");
        video.set_resting(false);
        jumps_there("the pause screen");
        video.set_facts_open(true);
        jumps_there("the playback details");
        video.set_facts_open(false);
        jumps_there("the playback details");
        video.set_cast_open(true);
        jumps_there("the characters");
        video.set_cast_open(false);
        jumps_there("the characters");
    }
}

#[test]
fn each_style_blurs_only_the_glass_it_shows() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let expected = [
        vec![TITLE_PILL, MOVES_PILL, LINE_PILL, TOOLS_PILL],
        vec![0, 1],
        vec![],
    ];

    for ((style, name), pieces) in STYLES.into_iter().zip(expected) {
        video.set_style(style);
        video.set_controls_visible(true);
        frames(&pump, 60);

        assert_eq!(glass(&ui), pieces, "{name}");

        video.set_menu(VideoMenuKind::Audio);
        frames(&pump, 60);

        assert!(shown(&region(&ui, TRACKS)), "{name}");

        video.set_menu(VideoMenuKind::None);
        video.set_episodes_open(true);
        frames(&pump, 60);

        assert!(shown(&region(&ui, EPISODES)), "{name}");

        video.set_episodes_open(false);
        video.set_controls_visible(false);
        frames(&pump, 60);

        assert_eq!(glass(&ui), Vec::<usize>::new(), "{name}");
    }
}

fn details_and_characters_fit(width: u32, height: u32) {
    let (pump, ui, _context) = opened(width, height);
    let video = ui.global::<VideoData>();
    let inside = |panel: &VideoFrostRect, what: &str| {
        assert!(shown(panel), "{what} is not blurred at {width}");
        assert!(
            panel.x >= 0.0 && panel.x + panel.width <= width as f32,
            "{what} leaves the window at {width}: {panel:?}"
        );
        assert!(
            panel.y >= 0.0 && panel.y + panel.height <= height as f32,
            "{what} leaves the window at {width}: {panel:?}"
        );
    };

    for (style, name) in STYLES {
        video.set_style(style);

        for controls in [true, false] {
            video.set_controls_visible(controls);
            video.set_facts_open(true);
            come_to_rest(&pump);
            inside(&region(&ui, FACTS), name);

            video.set_facts_open(false);
            video.set_cast_open(true);
            come_to_rest(&pump);

            let cast = region(&ui, CAST);

            inside(&cast, name);

            assert!(!shown(&region(&ui, FACTS)), "{name}");
            assert!(
                (cast.x + cast.width / 2.0 - width as f32 / 2.0).abs() < 1.0,
                "{name} does not centre the characters at {width}: {cast:?}"
            );

            video.set_volume(video.get_volume() + 5.0);
            frames(&pump, 20);

            let hint = region(&ui, VOLUME_HINT);

            assert!(shown(&hint), "{name}");
            assert!(hint.y >= cast.y + cast.height, "{name}: {hint:?} {cast:?}");

            video.set_cast_open(false);
            come_to_rest(&pump);

            assert!(!shown(&region(&ui, CAST)), "{name}");
        }

        video.set_volume(70.0);
        video.set_controls_visible(true);
        come_to_rest(&pump);
    }
}

#[test]
fn playback_details_and_characters_fit_a_small_window() {
    details_and_characters_fit(1024, 640);
}

#[test]
fn playback_details_and_characters_fit_a_regular_window() {
    details_and_characters_fit(1440, 900);
}

#[test]
fn playback_details_and_characters_fit_a_large_window() {
    details_and_characters_fit(2000, 1125);
}

#[test]
fn a_title_without_characters_says_so_in_one_line() {
    let (pump, ui, _context) = opened(1024, 640);
    let video = ui.global::<VideoData>();

    video.set_cast(ModelRc::default());
    video.set_cast_note("There is no character list for this title.".into());
    video.set_cast_open(true);
    come_to_rest(&pump);

    let note = region(&ui, CAST);

    assert_eq!(note.height, 56.0);
    assert!(note.width > 200.0 && note.width < 500.0, "{note:?}");
}

#[test]
fn the_pointer_keeps_the_controls_only_while_it_is_on_them() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let moved = Rc::new(Cell::new(0));
    let counted = moved.clone();

    video.on_pointer_moved(move |_, _| counted.set(counted.get() + 1));

    let spots = [(80.0, 840.0), (720.0, 840.0), (67.0, 845.0)];

    for ((style, name), (x, y)) in STYLES.into_iter().zip(spots) {
        video.set_style(style);
        point(&ui, 720.0, 400.0);
        frames(&pump, 60);

        assert!(!video.get_pointer_on_controls(), "{name}");

        let before = moved.get();

        point(&ui, x, y);
        frames(&pump, 4);

        assert!(video.get_pointer_on_controls(), "{name}");
        assert!(moved.get() > before, "{name}");
    }

    point(&ui, 720.0, 400.0);
    frames(&pump, 60);

    assert!(!video.get_pointer_on_controls());
}

#[test]
fn island_buttons_answer_at_their_centres() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let calls = Rc::new(RefCell::new(Vec::new()));

    let note = |name: &'static str| {
        let calls = calls.clone();

        move || calls.borrow_mut().push(name.to_owned())
    };

    video.on_toggle_pause(note("pause"));
    video.on_play_next(note("next"));
    video.on_toggle_mute(note("mute"));
    video.on_toggle_episodes(note("episodes"));
    video.on_toggle_pip(note("pip"));
    video.on_toggle_fullscreen(note("fullscreen"));

    let jumps = calls.clone();
    let menus = calls.clone();

    video.on_jump(move |seconds| jumps.borrow_mut().push(format!("jump {seconds}")));
    video.on_open_menu(move |menu| menus.borrow_mut().push(format!("{menu:?}")));

    let press_all = |pill: VideoFrostRect, count: usize| {
        for index in 0..count {
            let (x, y) = pill_button(&pill, index);

            click(&ui, x, y);
            frames(&pump, 40);
        }
    };

    press_all(region(&ui, MOVES_PILL), 4);
    press_all(region(&ui, TOOLS_PILL), 6);

    assert_eq!(
        *calls.borrow(),
        [
            "jump -10",
            "pause",
            "jump 10",
            "next",
            "mute",
            "Subtitles",
            "episodes",
            "Settings",
            "pip",
            "fullscreen",
        ]
    );
}

#[test]
fn a_click_on_the_film_pauses_and_a_click_beside_a_menu_closes_it() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let pauses = calls.clone();
    let menus = calls.clone();
    let wheel = calls.clone();

    video.on_toggle_pause(move || pauses.borrow_mut().push("pause".to_owned()));
    video.on_open_menu(move |menu| menus.borrow_mut().push(format!("{menu:?}")));
    video.on_nudge_volume(move |change| wheel.borrow_mut().push(format!("volume {change}")));

    click(&ui, 500.0, 400.0);
    frames(&pump, 60);
    video.set_menu(VideoMenuKind::Settings);
    frames(&pump, 60);
    click(&ui, 500.0, 400.0);
    frames(&pump, 60);
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(500.0, 400.0),
        delta_x: 0.0,
        delta_y: 60.0,
    });

    assert_eq!(*calls.borrow(), ["pause", "None", "volume 5"]);
}

#[test]
fn the_volume_slider_rests_at_a_hundred_and_ends_at_its_limit() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let chosen = Rc::new(Cell::new(0.0));
    let heard = chosen.clone();

    video.on_set_volume(move |volume| heard.set(volume));

    let (x, y) = pill_button(&region(&ui, TOOLS_PILL), 0);

    point(&ui, x, y);
    frames(&pump, 60);

    let capsule = region(&ui, VOLUME_CAPSULE);

    assert!(shown(&capsule));

    let middle = capsule.x + capsule.width / 2.0;
    let level = |share: f32| capsule.y + capsule.height - 33.0 - share * 164.0;

    let drag = |share: f32| {
        press(&ui, middle, level(share));
        point(&ui, middle, level(share) - 0.5);
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(middle, level(share) - 0.5),
            button: PointerEventButton::Left,
        });
        frames(&pump, 4);
        chosen.get()
    };

    assert_eq!(drag(0.68), 100.0);
    assert_eq!(drag(0.65), 100.0);
    assert!((drag(0.9) - 135.0).abs() < 2.0);
    assert_eq!(drag(1.05), 150.0);

    video.set_volume_limit(100.0);
    frames(&pump, 4);

    assert!((drag(0.9) - 90.0).abs() < 2.0);
    assert_eq!(drag(1.05), 100.0);

    point(&ui, 500.0, 300.0);
    frames(&pump, 60);

    assert!(!shown(&region(&ui, VOLUME_CAPSULE)));
}

#[test]
fn the_volume_slider_makes_room_for_a_panel() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let (x, y) = pill_button(&region(&ui, TOOLS_PILL), 0);
    let panels: [(&str, &dyn Fn(bool)); 3] = [
        ("tracks", &|open| {
            video.set_menu(if open {
                VideoMenuKind::Subtitles
            } else {
                VideoMenuKind::None
            });
        }),
        ("settings", &|open| {
            video.set_menu(if open {
                VideoMenuKind::Settings
            } else {
                VideoMenuKind::None
            });
        }),
        ("episodes", &|open| video.set_episodes_open(open)),
    ];

    for (name, show) in panels {
        point(&ui, x, y);
        frames(&pump, 60);

        assert!(shown(&region(&ui, VOLUME_CAPSULE)), "{name}");

        show(true);
        frames(&pump, 20);

        assert!(!shown(&region(&ui, VOLUME_CAPSULE)), "{name}");

        point(&ui, x + 1.0, y - 90.0);
        point(&ui, x + 1.0, y);
        frames(&pump, 60);

        assert!(!shown(&region(&ui, VOLUME_CAPSULE)), "{name}");

        show(false);
        frames(&pump, 60);

        assert!(shown(&region(&ui, VOLUME_CAPSULE)), "{name}");
    }
}

#[test]
fn only_the_part_above_a_hundred_turns_red() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();

    video.set_volume(90.0);

    let (x, y) = pill_button(&region(&ui, TOOLS_PILL), 0);

    point(&ui, x, y);
    frames(&pump, 60);

    let capsule = region(&ui, VOLUME_CAPSULE);
    let column = (capsule.x + capsule.width / 2.0) as usize;
    let row = (capsule.y + capsule.height - 60.0) as usize;

    video.set_volume(150.0);

    for frame in 0..30 {
        frames(&pump, 1);

        let pixel = pump.pixels.borrow()[row * pump.width + column];

        assert!(
            pixel.g > 200 && pixel.b > 200,
            "the part below 100 is {pixel:?} on frame {frame}"
        );
    }
}

#[test]
fn a_volume_change_from_the_keys_shows_and_leaves() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();

    video.set_controls_visible(false);
    frames(&pump, 90);

    assert!(!shown(&region(&ui, VOLUME_HINT)));

    video.set_volume(120.0);
    frames(&pump, 20);

    assert!(shown(&region(&ui, VOLUME_HINT)));

    frames(&pump, 120);

    assert!(!shown(&region(&ui, VOLUME_HINT)));
    assert_eq!(frames(&pump, 60), 0);
}

#[test]
fn the_film_moves_aside_for_the_episode_list_and_comes_back() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let placed = Rc::new(Cell::new([0.0_f32; 5]));
    let told = placed.clone();

    video.on_video_frame_changed(move |x, y, width, height, corner| {
        told.set([x, y, width, height, corner]);
    });

    for (style, name) in STYLES {
        video.set_style(style);
        video.set_episodes_open(true);
        frames(&pump, 90);

        let [x, y, width, height, corner] = placed.get();
        let list = region(&ui, EPISODES);

        assert!(x > 0.0 && y > 0.0, "{name}");
        assert!(x + width < list.x, "{name}");
        assert!((width / height - 16.0 / 9.0).abs() < 0.01, "{name}");
        assert_eq!(corner, 28.0, "{name}");

        video.set_episodes_open(false);
        frames(&pump, 90);

        assert_eq!(placed.get(), [0.0, 0.0, 1440.0, 900.0, 0.0], "{name}");
    }

    video.set_video_moves(false);
    video.set_episodes_open(true);
    frames(&pump, 90);

    assert_eq!(placed.get(), [0.0, 0.0, 1440.0, 900.0, 0.0]);
    assert!(shown(&region(&ui, EPISODES)));
}

#[test]
fn a_small_window_keeps_the_film_whole_under_the_episode_list() {
    let (pump, ui, _context) = opened(800, 600);
    let video = ui.global::<VideoData>();
    let placed = Rc::new(Cell::new(0));
    let told = placed.clone();

    video.on_video_frame_changed(move |_, _, _, _, _| told.set(told.get() + 1));

    assert!(video.get_tight());

    video.set_episodes_open(true);
    frames(&pump, 90);

    let list = region(&ui, EPISODES);

    assert_eq!(placed.get(), 0);
    assert!(list.x >= 0.0 && list.x + list.width <= 800.0);
    assert!(list.y >= 0.0 && list.y + list.height <= 600.0);
}

#[test]
fn an_episode_in_the_list_plays_when_clicked() {
    let (pump, ui, _context) = opened(1440, 900);
    let video = ui.global::<VideoData>();
    let played = Rc::new(RefCell::new(String::new()));
    let told = played.clone();

    video.on_play_episode(move |key| *told.borrow_mut() = key.into());
    video.set_episodes_open(true);
    frames(&pump, 90);

    assert!(!video.get_tight());

    let list = region(&ui, EPISODES);

    click(&ui, list.x + 100.0, list.y + 111.0 + 2.0 * 101.0);

    assert_eq!(*played.borrow(), "3");
}

fn render(width: u32, height: u32) {
    let size = PhysicalSize::new(width, height);

    let shots = motion_shots(&format!("player-{width}"), size).unwrap();
    let video = shots.ui.global::<VideoData>();
    let leave = || shots.ui.window().dispatch_event(WindowEvent::PointerExited);

    film(&shots.ui);

    for (style, name) in STYLES {
        let take = |state: &str| shots.take(&format!("{name}-{state}.png"));

        video.set_style(style);
        take("playing");

        video.set_menu(VideoMenuKind::Subtitles);
        take("tracks");
        video.set_menu(VideoMenuKind::Settings);
        take("settings");
        video.set_menu(VideoMenuKind::None);

        video.set_paused(true);
        video.set_resting(true);
        take("paused");
        video.set_resting(false);
        video.set_paused(false);

        video.set_episodes_open(true);
        take("episodes");
        video.set_episodes_open(false);

        video.set_facts_open(true);
        take("facts");
        video.set_facts_open(false);

        video.set_cast_open(true);
        take("cast");
        video.set_cast_open(false);

        video.set_skip_label("Skip intro".into());
        take("skip");
        video.set_skip_label("".into());

        video.set_up_next("S2 E3".into());
        video.set_countdown(7);
        take("up-next");
        video.set_up_next("".into());
        video.set_countdown(0);

        video.set_live(true);
        video.set_can_seek(false);
        video.set_can_go_back(true);
        video.set_episodes_available(false);
        video.set_time_text("Live".into());
        take("live");
        video.set_live(false);
        video.set_can_seek(true);
        video.set_can_go_back(false);
        video.set_episodes_available(true);
        video.set_time_text("09:07 / 24:00".into());
    }

    video.set_style(PlayerStyle::Islands);
    video.set_preview_image(still(210));
    video.set_thumbnails_ready(true);
    video.set_preview_time("12:00".into());
    video.set_preview_chapter("Part B".into());
    shots.take("islands-playing.png");
    hover_seek_bar(&shots, 0.5);
    shots.take("islands-seek.png");
    leave();

    let (x, y) = pill_button(&region(&shots.ui, TOOLS_PILL), 0);

    video.set_volume(135.0);
    point(&shots.ui, x, y);
    shots.take("islands-volume.png");
    leave();
    video.set_volume(70.0);

    video.set_controls_visible(false);
    shots.take("hidden.png");
    video.set_compact(true);
    video.set_controls_visible(true);
    shots.take("compact.png");
    video.set_compact(false);

    if width == 1440 {
        shots.take("islands-playing.png");
        video.set_menu(VideoMenuKind::Subtitles);
        shots.strip("menu-in", 10);
        video.set_menu(VideoMenuKind::None);
        shots.strip("menu-out", 6);
        video.set_episodes_open(true);
        shots.strip("episodes-in", 14);
        video.set_episodes_open(false);
        shots.strip("episodes-out", 14);
        video.set_paused(true);
        video.set_resting(true);
        shots.strip("pause-in", 12);
        video.set_resting(false);
        video.set_paused(false);
        shots.strip("pause-out", 6);
        video.set_jump_amount(10);
        video.set_jump_count(1);
        shots.strip("jump", 16);
        video.set_controls_visible(false);
        shots.strip("leave", 6);
        video.set_controls_visible(true);
        shots.strip("arrive", 8);
    }
}

#[test]
#[ignore = "renders the player into AKARU_REVIEW_SHOTS"]
fn player_compact() {
    render(1024, 640);
}

#[test]
#[ignore = "renders the player into AKARU_REVIEW_SHOTS"]
fn player_regular() {
    render(1440, 900);
}

#[test]
#[ignore = "renders the player into AKARU_REVIEW_SHOTS"]
fn player_wide() {
    render(1920, 1080);
}
