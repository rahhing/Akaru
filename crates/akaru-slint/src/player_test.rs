use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{
    App, MemorySecretStore, StartConfig,
    settings::{PlayerSettings, SubtitleMode},
};
use akaru_player::{StoryboardStore, storyboard};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, Rgb8Pixel,
    platform::{Key, WindowEvent},
};
use tempfile::TempDir;
use tokio::runtime::Runtime;

use crate::{
    AppWindow, FocusState, PageKind, PlayerStyle, TrackRow, VideoData, VideoMenuKind,
    artwork_store::ArtworkStore,
    cards::Cards,
    focus::{self, Step},
    frames::Frames,
    keys::Pressed,
    navigation::PlayRequest,
    pages::{
        Context, Controller,
        player::{PlayerController, Surface},
    },
    playback, prepare_profile,
    screenshot::{
        Pump,
        mpris_test::{CLIP, wait_for},
        small_window_test::software_window,
    },
    ui_runtime,
};

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;
const BUTTON_LINE: f32 = 840.0;
const FILM_WITH_SOUND: &[u8] = include_bytes!("../../../fixtures/player/two-languages.mkv");
const LONG_ENOUGH_TO_HIDE: Duration = Duration::from_millis(1600);

struct Stage {
    player: Rc<PlayerController>,
    ctx: Rc<Context>,
    dir: TempDir,
    ui: AppWindow,
    pump: Pump,
    runtime: Runtime,
}

impl Stage {
    fn open(style: PlayerStyle) -> Self {
        Self::play(style, "Orbit of Ash.mp4", CLIP)
    }

    fn play(style: PlayerStyle, name: &str, film: &[u8]) -> Self {
        let (mut pump, ui) = software_window();
        let runtime = ui_runtime().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join(name);

        pump.width = WIDTH as usize;
        pump.pixels
            .replace(vec![Rgb8Pixel::default(); (WIDTH * HEIGHT) as usize]);
        pump.window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
        std::fs::write(&clip, film).unwrap();

        let (app, prepared) = runtime.block_on(async {
            let app = App::start(
                StartConfig {
                    database_path: dir.path().join("test.redb"),
                    synthetic_catalog: false,
                },
                Arc::new(MemorySecretStore::default()),
            )
            .await
            .unwrap();

            prepare_profile(&app).await.unwrap();

            let prepared = playback::prepare(&app, PlayRequest::Local(clip), None)
                .await
                .unwrap();

            (Arc::new(app), prepared)
        });
        let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();

        let ctx = Context::new(
            &ui,
            app,
            runtime.handle().clone(),
            Cards::new(artwork, Frames::open(dir.path().join("frames"))),
            StoryboardStore::new(dir.path().join("storyboards"), storyboard::DEFAULT_BUDGET),
            None,
            true,
        );

        let player = PlayerController::open(&ctx, &ui, prepared, Surface::Headless).unwrap();
        let video = ui.global::<VideoData>();

        ui.set_page(PageKind::Player);
        video.set_style(style);

        let stage = Self {
            player,
            ctx,
            dir,
            ui,
            pump,
            runtime,
        };

        stage.wait_for_the_film();
        stage
    }

    fn change_settings(&self, change: impl FnOnce(&mut PlayerSettings)) {
        let app = &self.ctx.app;
        let mut settings = app.settings().unwrap();

        change(&mut settings.player);
        self.runtime.block_on(app.set_settings(settings)).unwrap();
    }

    fn play_again(&mut self, name: &str) {
        let film = self.dir.path().join(name);

        self.player.leave();

        let request = PlayRequest::Local(film);
        let prepared = self
            .runtime
            .block_on(playback::prepare(&self.ctx.app, request, None))
            .unwrap();

        self.player =
            PlayerController::open(&self.ctx, &self.ui, prepared, Surface::Headless).unwrap();
        self.wait_for_the_film();
    }

    fn wait_for_the_film(&self) {
        let video = self.video();

        wait_for(&self.pump, "the clip to load", || {
            video.get_status().is_empty() && video.get_can_seek() && video.get_progress() > 0.0
        });
    }

    fn chosen(&self) -> (String, String) {
        let name = |rows: ModelRc<TrackRow>| {
            rows.iter()
                .find(|row| row.chosen)
                .map(|row| row.name.to_string())
                .unwrap_or_default()
        };
        let video = self.video();

        (
            name(video.get_audio_tracks()),
            name(video.get_subtitle_tracks()),
        )
    }

    fn wait_for_tracks(&self, audio: &str, subtitles: &str) {
        wait_for(&self.pump, "the chosen tracks", || {
            self.chosen() == (audio.to_owned(), subtitles.to_owned())
        });
    }

    fn defaults_row(&self) -> Option<i32> {
        self.video()
            .get_menu_rows()
            .iter()
            .find(|row| row.label == "Audio and subtitles")
            .map(|row| row.key)
    }

    fn offers_the_defaults(&self) -> bool {
        self.defaults_row().is_some()
    }

    fn go_back_to_the_defaults(&self) {
        self.video().invoke_pick(self.defaults_row().unwrap());
    }

    fn video(&self) -> VideoData<'_> {
        self.ui.global::<VideoData>()
    }

    fn rewind(&self) {
        self.video().invoke_seek_to(0.0);
    }

    fn point(&self, x: f32, y: f32) {
        self.rewind();
        self.move_pointer(x, y);
    }

    fn move_pointer(&self, x: f32, y: f32) {
        self.pump.window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        self.pump.step();
    }

    fn lie_on_a_control(&self) -> i32 {
        (40..WIDTH as i32 - 40)
            .step_by(12)
            .find(|&x| {
                self.point(x as f32, BUTTON_LINE);
                self.pump.step();
                self.video().get_pointer_on_controls()
            })
            .expect("a control on the button line")
    }

    fn press(&self, pressed: &Pressed) {
        if self.player.key(&self.ui, pressed).is_none()
            && let Step::Activate(focus) = self.focus_step(pressed)
        {
            self.player.activate(&self.ui, focus);
        }
        self.pump.step();
    }

    fn focus_step(&self, pressed: &Pressed) -> Step {
        self.player.focus().borrow_mut().handle(&self.ui, pressed)
    }

    fn special(&self, key: Key) {
        self.press(&Pressed::plain(char::from(key)));
    }

    fn show_focus(&self) {
        self.ui.global::<FocusState>().set_visible(true);
    }

    fn row(&self, row: i32) -> bool {
        self.player
            .focus()
            .borrow()
            .focus()
            .is_some_and(|focus| focus.row == focus::row(row))
    }

    fn focused_item(&self) -> i32 {
        focus::item_value(self.player.focus().borrow().focus().unwrap())
    }

    fn settle(&self) {
        const STEPS: u32 = 8;

        for _ in 0..STEPS {
            self.rewind();
            self.pump
                .clock
                .set(self.pump.clock.get() + LONG_ENOUGH_TO_HIDE / STEPS);
            self.pump.step();
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.player.leave();
    }
}

fn controls_answer_the_pointer(style: PlayerStyle) {
    let stage = Stage::open(style);
    let video = stage.video();

    stage.point(600.0, 400.0);
    stage.settle();

    assert!(!video.get_controls_visible(), "{style:?} never hid");

    for step in 0..10 {
        stage.point(500.0 + 10.0 * step as f32, BUTTON_LINE);
    }

    assert!(
        video.get_controls_visible(),
        "{style:?} stayed hidden while the pointer moved along its buttons"
    );

    let on_a_control = stage.lie_on_a_control();

    stage.settle();
    stage.settle();

    assert!(
        video.get_controls_visible(),
        "{style:?} hid under a pointer resting at {on_a_control}"
    );

    stage.point(600.0, 400.0);
    stage.settle();

    assert!(!video.get_pointer_on_controls());
    assert!(!video.get_controls_visible(), "{style:?} stayed for ever");
}

#[test]
fn islands_answer_the_pointer() {
    controls_answer_the_pointer(PlayerStyle::Islands);
}

#[test]
fn floating_controls_answer_the_pointer() {
    controls_answer_the_pointer(PlayerStyle::Floating);
}

#[test]
fn big_type_controls_answer_the_pointer() {
    controls_answer_the_pointer(PlayerStyle::BigType);
}

fn every_button_opens_its_own_menu(style: PlayerStyle) {
    let stage = Stage::open(style);
    let video = stage.video();
    let kinds = [
        (5, VideoMenuKind::Subtitles),
        (6, VideoMenuKind::Audio),
        (8, VideoMenuKind::Settings),
    ];

    stage.show_focus();

    let mut opened = Vec::new();

    for _ in 0..16 {
        let item = stage.focused_item();

        if let Some((_, kind)) = kinds.iter().find(|(key, _)| *key == item) {
            stage.special(Key::Return);

            assert_eq!(video.get_menu(), *kind, "{style:?} button {item}");

            stage.player.back();
            stage.pump.step();

            assert_eq!(video.get_menu(), VideoMenuKind::None);

            opened.push(item);
        }
        stage.special(Key::RightArrow);
    }

    let expected: &[i32] = if style == PlayerStyle::BigType {
        &[5, 6, 8]
    } else {
        &[5, 8]
    };

    assert_eq!(opened, expected, "{style:?}");
}

#[test]
fn every_islands_button_opens_its_own_menu() {
    every_button_opens_its_own_menu(PlayerStyle::Islands);
}

#[test]
fn every_floating_button_opens_its_own_menu() {
    every_button_opens_its_own_menu(PlayerStyle::Floating);
}

#[test]
fn every_big_type_button_opens_its_own_menu() {
    every_button_opens_its_own_menu(PlayerStyle::BigType);
}

#[test]
fn a_film_without_sound_keeps_the_focus_on_the_subtitles() {
    let stage = Stage::open(PlayerStyle::Islands);
    let subtitles = stage.ui.global::<crate::Ids>().get_player_subtitles_row();

    stage.video().invoke_open_menu(VideoMenuKind::Audio);
    stage.pump.step();

    assert_eq!(stage.video().get_audio_tracks().row_count(), 0);
    assert!(stage.row(subtitles));

    stage.show_focus();

    stage.special(Key::LeftArrow);

    assert!(stage.row(subtitles));
}

#[test]
fn arrows_walk_between_sound_text_and_tuning() {
    let stage = Stage::play(PlayerStyle::Islands, "Two languages.mkv", FILM_WITH_SOUND);
    let ids = stage.ui.global::<crate::Ids>();

    stage.video().invoke_open_menu(VideoMenuKind::Subtitles);
    stage.pump.step();

    assert!(stage.row(ids.get_player_subtitles_row()));

    stage.special(Key::LeftArrow);

    assert!(stage.ui.global::<FocusState>().get_visible());
    assert!(stage.row(ids.get_player_subtitles_row()));

    stage.special(Key::LeftArrow);

    assert!(stage.row(ids.get_player_audio_row()));

    stage.special(Key::RightArrow);

    assert!(stage.row(ids.get_player_subtitles_row()));

    for _ in 0..stage.video().get_subtitle_tracks().row_count() {
        stage.special(Key::DownArrow);
    }

    assert!(stage.row(ids.get_player_tuning_row()));

    stage.special(Key::RightArrow);

    assert!(stage.row(ids.get_player_tuning_row()));
    assert_eq!(stage.focused_item(), 1);
}

const TWO_LANGUAGES: &str = "Two languages.mkv";

#[test]
fn a_film_starts_in_english_until_something_else_is_picked() {
    let mut stage = Stage::play(PlayerStyle::Islands, TWO_LANGUAGES, FILM_WITH_SOUND);

    stage.wait_for_tracks("English", "English");
    stage.video().invoke_open_menu(VideoMenuKind::Settings);

    assert!(!stage.offers_the_defaults());

    stage.video().invoke_open_menu(VideoMenuKind::Audio);
    stage.video().invoke_pick_audio(0);
    stage.wait_for_tracks("Japanese", "English");
    stage.video().invoke_pick_subtitle(0);
    stage.wait_for_tracks("Japanese", "Off");

    stage.play_again(TWO_LANGUAGES);
    stage.wait_for_tracks("Japanese", "Off");
    stage.video().invoke_open_menu(VideoMenuKind::Settings);

    assert!(stage.offers_the_defaults());

    stage.go_back_to_the_defaults();
    stage.wait_for_tracks("English", "English");

    assert!(!stage.offers_the_defaults());

    stage.play_again(TWO_LANGUAGES);
    stage.wait_for_tracks("English", "English");
}

#[test]
fn tracks_changed_with_the_keys_are_remembered_too() {
    let mut stage = Stage::play(PlayerStyle::Islands, TWO_LANGUAGES, FILM_WITH_SOUND);

    stage.wait_for_tracks("English", "English");
    stage.press(&Pressed::plain('k'));
    stage.wait_for_tracks("Japanese", "English");
    stage.press(&Pressed::plain('j'));
    stage.wait_for_tracks("Japanese", "Off");

    stage.play_again(TWO_LANGUAGES);
    stage.wait_for_tracks("Japanese", "Off");
}

#[test]
fn a_film_starts_the_way_the_settings_say() {
    let mut stage = Stage::play(PlayerStyle::Islands, TWO_LANGUAGES, FILM_WITH_SOUND);

    for (audio, mode, expected) in [
        ("ja", SubtitleMode::ForeignAudio, ("Japanese", "English")),
        ("en", SubtitleMode::ForeignAudio, ("English", "Off")),
        ("", SubtitleMode::Always, ("Japanese", "English")),
        ("en", SubtitleMode::Off, ("English", "Off")),
    ] {
        stage.change_settings(|player| {
            player.audio_language = audio.into();
            player.subtitle_mode = mode;
            player.subtitle_scale_percent = 125;
        });
        stage.play_again(TWO_LANGUAGES);
        stage.wait_for_tracks(expected.0, expected.1);

        assert_eq!(stage.video().get_subtitle_size(), "125 %");
    }
}

#[test]
fn a_pause_rests_after_a_moment_and_ends_with_any_key() {
    let stage = Stage::open(PlayerStyle::Islands);
    let video = stage.video();
    let paused = Instant::now();

    video.invoke_toggle_pause();
    wait_for(&stage.pump, "the pause screen", || video.get_resting());

    assert!(paused.elapsed() >= Duration::from_millis(1400));

    stage.special(Key::RightArrow);

    assert!(!video.get_resting());

    stage.ui.global::<FocusState>().set_visible(false);
    wait_for(&stage.pump, "the second pause screen", || {
        video.get_resting()
    });
    video.invoke_toggle_pause();
    stage.pump.step();

    assert!(!video.get_resting());
}

#[test]
fn a_pause_rests_under_a_still_pointer_until_it_moves_along_the_controls() {
    let stage = Stage::open(PlayerStyle::Islands);
    let video = stage.video();

    let at = stage.lie_on_a_control();

    video.invoke_toggle_pause();
    wait_for(&stage.pump, "the pause screen", || video.get_resting());

    assert!(video.get_pointer_on_controls());

    stage.move_pointer(at as f32 + 4.0, BUTTON_LINE);
    wait_for(&stage.pump, "the end of the pause screen", || {
        !video.get_resting()
    });
}

#[test]
fn the_seek_preview_writes_times_like_the_clock() {
    let stage = Stage::open(PlayerStyle::Islands);
    let video = stage.video();

    video.invoke_hover_at(0.5);

    assert_eq!(video.get_preview_time(), "0:03");
}

#[test]
fn a_held_key_stops_at_full_volume() {
    let stage = Stage::open(PlayerStyle::Islands);
    let video = stage.video();

    let reach = |volume: f32| {
        wait_for(&stage.pump, "the volume to change", || {
            (video.get_volume() - volume).abs() < 0.01
        });
    };
    let held = |repeat: bool| {
        stage.press(&Pressed {
            repeat,
            ..Pressed::plain(char::from(Key::UpArrow))
        });
    };

    assert_eq!(video.get_volume_limit(), 150.0);

    video.invoke_set_volume(95.0);
    reach(95.0);
    held(false);
    reach(100.0);

    for _ in 0..8 {
        held(true);
        stage.pump.run_for(Duration::from_millis(40));
    }

    assert_eq!(video.get_volume(), 100.0);

    stage.pump.run_for(Duration::from_millis(500));
    held(false);
    reach(105.0);

    video.invoke_toggle_mute();
    wait_for(&stage.pump, "the sound to stop", || video.get_muted());
    video.invoke_toggle_mute();
    wait_for(&stage.pump, "the sound to return", || !video.get_muted());

    assert_eq!(video.get_volume(), 105.0);

    video.invoke_set_volume(400.0);
    reach(150.0);
}

fn the_seek_bar_shows_pictures(style: PlayerStyle) {
    let stage = Stage::open(style);
    let video = stage.video();
    let across = WIDTH as f32 / 2.0;

    let line = (700..HEIGHT as i32)
        .step_by(4)
        .find(|&y| {
            stage.move_pointer(across, y as f32);
            stage.pump.step();
            !video.get_preview_time().is_empty()
        })
        .expect("a seek bar under the pointer");

    wait_for(&stage.pump, "the hovered picture", || {
        video.get_thumbnails_ready() && video.get_preview_image().size().width > 0
    });

    let size = video.get_preview_image().size();
    let ratio = size.width as f32 / size.height as f32;

    assert!((video.get_preview_ratio() - ratio).abs() < 0.01);

    stage.move_pointer(across, line as f32 - 400.0);
    wait_for(&stage.pump, "the picture to leave", || {
        !video.get_thumbnails_ready()
    });
}

#[test]
fn the_islands_seek_bar_shows_pictures() {
    the_seek_bar_shows_pictures(PlayerStyle::Islands);
}

#[test]
fn the_floating_seek_bar_shows_pictures() {
    the_seek_bar_shows_pictures(PlayerStyle::Floating);
}

#[test]
fn the_big_type_seek_bar_shows_pictures() {
    the_seek_bar_shows_pictures(PlayerStyle::BigType);
}
