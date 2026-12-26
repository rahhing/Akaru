use std::{path::PathBuf, time::Duration};

use i_slint_core::{
    input::{TouchHistory, TouchPhase},
    lengths::LogicalPoint,
    platform::{InternalEvent, WindowEvent},
};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};

use super::{Pump, SlintContext, review_window, save};
use crate::{AppWindow, Form, Motion, SafeEdges, form};

pub(super) const UPRIGHT: PhysicalSize = PhysicalSize {
    width: 390,
    height: 844,
};
pub(super) const SIDEWAYS: PhysicalSize = PhysicalSize {
    width: 844,
    height: 390,
};
const SMALL_SIDEWAYS: PhysicalSize = PhysicalSize {
    width: 667,
    height: 375,
};
const LAID_TABLET: PhysicalSize = PhysicalSize {
    width: 1194,
    height: 834,
};
const LOW: u32 = 500;
const FRAME: Duration = Duration::from_millis(16);
const REST: usize = 90;

pub(super) struct Phone {
    pub ui: AppWindow,
    pub size: PhysicalSize,
    pump: Pump,
    _context: SlintContext,
}

impl Phone {
    pub fn new(size: PhysicalSize) -> Self {
        let (pump, ui, context) = review_window(size.width, size.height);

        form::connect(&ui, true);
        ui.global::<Form>().set_safe(if size.height > size.width {
            SafeEdges {
                top: 47.0,
                bottom: 34.0,
                ..Default::default()
            }
        } else if size.height > LOW {
            SafeEdges {
                top: 24.0,
                bottom: 20.0,
                ..Default::default()
            }
        } else {
            SafeEdges {
                left: 47.0,
                right: 47.0,
                bottom: 21.0,
                top: 0.0,
            }
        });
        ui.global::<Motion>().set_live(true);

        Self {
            ui,
            size,
            pump,
            _context: context,
        }
    }

    fn at(&self, across: f32, down: f32) -> (f32, f32) {
        (
            self.size.width as f32 * across,
            self.size.height as f32 * down,
        )
    }

    pub fn wait(&self, length: Duration) {
        self.frames((length.as_millis() / FRAME.as_millis()) as usize);
    }

    pub fn rest(&self) {
        self.frames(REST);
    }

    pub fn pixel(&self, (x, y): (usize, usize)) -> Rgb8Pixel {
        self.pump.pixels.borrow()[y * self.pump.width + x]
    }

    fn frames(&self, count: usize) {
        for _ in 0..count {
            self.pump.clock.set(self.pump.clock.get() + FRAME);
            while let Ok(event) = self.pump.events.try_recv() {
                event();
            }
            slint::platform::update_timers_and_animations();
            self.pump.window.draw_if_needed(|renderer| {
                renderer.render(&mut self.pump.pixels.borrow_mut(), self.pump.width);
            });
        }
    }

    fn touch(&self, id: i32, (x, y): (f32, f32), phase: TouchPhase) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                id,
                position: LogicalPoint::new(x, y),
                phase,
                event_time: None,
                history: TouchHistory::default(),
            }));
    }

    pub fn press(&self, at: (f32, f32)) {
        self.touch(0, at, TouchPhase::Started);
        self.frames(1);
    }

    pub fn lift(&self, at: (f32, f32)) {
        self.touch(0, at, TouchPhase::Ended);
        self.frames(1);
    }

    pub fn tap(&self, at: (f32, f32)) {
        self.press(at);
        self.frames(3);
        self.lift(at);
    }

    pub fn slide(&self, from: (f32, f32), to: (f32, f32)) {
        const STEPS: u8 = 12;

        for step in 1..=STEPS {
            let share = f32::from(step) / f32::from(STEPS);

            self.touch(
                0,
                (
                    from.0 + (to.0 - from.0) * share,
                    from.1 + (to.1 - from.1) * share,
                ),
                TouchPhase::Moved,
            );
            self.frames(1);
        }
    }

    pub fn swipe(&self, from: (f32, f32), to: (f32, f32)) {
        self.press(from);
        self.slide(from, to);
        self.lift(to);
    }

    pub fn pinch(&self, centre: (f32, f32), from: f32, to: f32) {
        const STEPS: u8 = 10;

        let fingers = |reach: f32| [(centre.0 - reach, centre.1), (centre.0 + reach, centre.1)];

        for (id, at) in (0..).zip(fingers(from)) {
            self.touch(id, at, TouchPhase::Started);
        }
        for step in 1..=STEPS {
            let reach = from + (to - from) * f32::from(step) / f32::from(STEPS);

            for (id, at) in (0..).zip(fingers(reach)) {
                self.touch(id, at, TouchPhase::Moved);
            }
            self.frames(1);
        }
        for (id, at) in (0..).zip(fingers(to)) {
            self.touch(id, at, TouchPhase::Ended);
        }
        self.frames(1);
    }

    pub fn take(&self, name: &str) {
        self.rest();

        let Some(folder) = std::env::var_os("AKARU_SHEETS").map(PathBuf::from) else {
            return;
        };
        let folder = folder.join("phone");

        std::fs::create_dir_all(&folder).unwrap();
        save(&folder.join(format!("{name}.png")), &self.pump, self.size).unwrap();
    }
}

mod watching {
    use std::{cell::RefCell, rc::Rc};

    use akaru_player::VideoFit;
    use slint::{ModelRc, VecModel};

    use super::{super::player::film, *};
    use crate::{MenuRow, PlayerStyle, PlayerTouch, TrackRow, VideoData, VideoMenuKind};

    const STYLES: [(PlayerStyle, &str); 3] = [
        (PlayerStyle::Islands, "islands"),
        (PlayerStyle::Floating, "floating"),
        (PlayerStyle::BigType, "big-type"),
    ];
    const PICTURE_MIDDLE: f32 = 47.0 + 110.0;

    fn playing(size: PhysicalSize) -> Phone {
        let phone = Phone::new(size);

        film(&phone.ui);
        phone.rest();
        phone
    }

    fn on_every_laid_screen(check: fn(PhysicalSize)) {
        std::thread::scope(|threads| {
            for size in [SIDEWAYS, LAID_TABLET] {
                threads.spawn(move || check(size));
            }
        });
    }

    type Log<T> = Rc<RefCell<Vec<T>>>;

    fn log<T: 'static>() -> (Log<T>, Log<T>) {
        let log = Rc::new(RefCell::new(Vec::new()));

        (log.clone(), log)
    }

    #[test]
    #[ignore = "renders the phone player into AKARU_SHEETS"]
    fn phone_player_sheets() {
        std::thread::scope(|threads| {
            for (size, held) in [
                (UPRIGHT, "upright"),
                (SIDEWAYS, "sideways"),
                (SMALL_SIDEWAYS, "small-sideways"),
            ] {
                threads.spawn(move || draw(size, held));
            }
        });
    }

    fn ways_to_fit() -> ModelRc<MenuRow> {
        let rows: Vec<_> = VideoFit::ALL
            .into_iter()
            .map(|fit| MenuRow {
                label: fit.label().into(),
                detail: fit.detail().into(),
                selected: fit == VideoFit::default(),
                ..Default::default()
            })
            .collect();

        ModelRc::new(VecModel::from(rows))
    }

    fn draw(size: PhysicalSize, held: &str) {
        let phone = playing(size);
        let video = phone.ui.global::<VideoData>();

        for (style, name) in STYLES {
            video.set_style(style);
            phone.take(&format!("player-{held}-{name}"));
        }

        video.set_style(PlayerStyle::Islands);
        for (menu, name) in [
            (VideoMenuKind::Subtitles, "subtitles"),
            (VideoMenuKind::Audio, "audio"),
            (VideoMenuKind::Settings, "settings"),
        ] {
            video.set_menu(menu);
            phone.take(&format!("player-{held}-{name}"));
        }
        video.set_menu_rows(ways_to_fit());
        phone.take(&format!("player-{held}-fits"));
        video.set_menu(VideoMenuKind::None);
        video.set_skip_label("Skip opening".into());
        phone.take(&format!("player-{held}-skip"));
        video.set_skip_label("".into());
        video.set_up_next("Next in 8 seconds".into());
        phone.take(&format!("player-{held}-next"));
        video.set_up_next("".into());

        if held != "upright" {
            video.set_episodes_open(true);
            phone.take(&format!("player-{held}-episodes"));
            video.set_episodes_open(false);
            video.set_paused(true);
            video.set_resting(true);
            video.set_controls_visible(false);
            phone.take(&format!("player-{held}-pause"));
            video.set_controls_visible(true);
            for (label, said) in [("", "signs"), ("Skip opening", "skip")] {
                video.set_skip_label(label.into());
                for (style, name) in STYLES {
                    video.set_style(style);
                    phone.take(&format!("player-{held}-pause-{said}-{name}"));
                }
            }
        }
    }

    fn taps_are_told_apart(size: PhysicalSize) {
        let phone = playing(size);
        let (toggles, seen_toggles) = log();
        let (jumps, seen_jumps) = log();

        phone
            .ui
            .global::<PlayerTouch>()
            .on_toggle_controls(move || toggles.borrow_mut().push(()));
        phone
            .ui
            .global::<VideoData>()
            .on_jump(move |seconds| jumps.borrow_mut().push(seconds));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();

        phone.tap(phone.at(0.5, 0.5));

        assert_eq!(seen_toggles.borrow().len(), 1);

        phone.tap(phone.at(0.12, 0.5));

        assert_eq!(seen_toggles.borrow().len(), 1);

        phone.wait(Duration::from_millis(400));

        assert_eq!(seen_toggles.borrow().len(), 2);

        for side in [0.9, 0.11] {
            phone.tap(phone.at(side, 0.5));
            phone.tap(phone.at(side, 0.5));
            phone.wait(Duration::from_millis(400));
        }

        assert_eq!(*seen_jumps.borrow(), [10, -10]);
        assert_eq!(seen_toggles.borrow().len(), 2);
    }

    #[test]
    fn one_tap_shows_or_hides_and_two_on_a_side_jump() {
        on_every_laid_screen(taps_are_told_apart);
    }

    fn a_resting_finger_hurries(size: PhysicalSize) {
        let phone = playing(size);
        let (speeds, seen) = log();
        let (toggles, seen_toggles) = log::<()>();

        phone
            .ui
            .global::<PlayerTouch>()
            .on_hurry(move |on| speeds.borrow_mut().push(on));
        phone
            .ui
            .global::<PlayerTouch>()
            .on_toggle_controls(move || toggles.borrow_mut().push(()));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();

        let place = phone.at(0.71, 0.51);

        phone.press(place);
        phone.wait(Duration::from_millis(700));

        assert_eq!(*seen.borrow(), [true]);

        phone.lift(place);

        assert_eq!(*seen.borrow(), [true, false]);

        phone.wait(Duration::from_millis(400));

        assert!(seen_toggles.borrow().is_empty());
    }

    #[test]
    fn holding_a_finger_down_hurries_until_it_lifts() {
        on_every_laid_screen(a_resting_finger_hurries);
    }

    fn drags_seek_and_change_the_volume(size: PhysicalSize) {
        let phone = playing(size);
        let (seeks, seen_seeks) = log();
        let (volumes, seen_volumes) = log();

        phone
            .ui
            .global::<VideoData>()
            .on_seek_to(move |fraction| seeks.borrow_mut().push(fraction));
        phone
            .ui
            .global::<VideoData>()
            .on_nudge_volume(move |change| volumes.borrow_mut().push(change));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();

        phone.swipe(phone.at(0.35, 0.51), phone.at(0.6, 0.52));

        assert_eq!(seen_seeks.borrow().len(), 1);
        assert!((seen_seeks.borrow()[0] - 0.48).abs() < 0.02);

        phone.swipe(phone.at(0.83, 0.77), phone.at(0.834, 0.31));

        assert_eq!(seen_seeks.borrow().len(), 1);
        assert!(seen_volumes.borrow().iter().sum::<f32>() > 30.0);
    }

    #[test]
    fn dragging_across_seeks_and_dragging_up_on_the_right_raises_the_volume() {
        on_every_laid_screen(drags_seek_and_change_the_volume);
    }

    fn drags_on_the_left_change_the_brightness(size: PhysicalSize) {
        let phone = playing(size);
        let touch = phone.ui.global::<PlayerTouch>();
        let (steps, seen) = log();
        let (low, high) = (phone.at(0.2, 0.77), phone.at(0.204, 0.31));

        touch.on_brighten(move |by| steps.borrow_mut().push(by));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();
        phone.swipe(low, high);

        assert!(seen.borrow().is_empty(), "a screen that cannot be dimmed");

        touch.set_dims(true);
        touch.set_light(0.6);
        phone.press(low);
        phone.slide(low, high);
        phone.take(&format!("player-{}-brightness", size.width));
        phone.lift(high);

        assert!(seen.borrow().iter().sum::<f32>() > 0.3, "{seen:?}");
    }

    #[test]
    fn dragging_up_on_the_left_brightens_the_screen() {
        on_every_laid_screen(drags_on_the_left_change_the_brightness);
    }

    fn a_pinch_fills(size: PhysicalSize) {
        let phone = playing(size);
        let (fills, seen) = log();

        phone
            .ui
            .global::<PlayerTouch>()
            .on_fill(move |on| fills.borrow_mut().push(on));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();

        let middle = phone.at(0.5, 0.5);

        phone.pinch(middle, 60.0, 160.0);
        phone.pinch(middle, 160.0, 60.0);

        assert_eq!(*seen.borrow(), [true, false]);
    }

    #[test]
    fn pinching_fills_the_screen_and_back() {
        on_every_laid_screen(a_pinch_fills);
    }

    #[test]
    fn a_locked_player_answers_only_to_its_lock() {
        let phone = playing(SIDEWAYS);
        let touch = phone.ui.global::<PlayerTouch>();
        let video = phone.ui.global::<VideoData>();
        let (answers, seen) = log();
        let unlock = (
            SIDEWAYS.width as f32 / 2.0,
            SIDEWAYS.height as f32 - 24.0 - 24.0,
        );

        video.on_jump({
            let answers = answers.clone();

            move |_| answers.borrow_mut().push("jump")
        });
        video.on_seek_to({
            let answers = answers.clone();

            move |_| answers.borrow_mut().push("seek")
        });
        touch.on_toggle_controls(move || answers.borrow_mut().push("controls"));

        phone.take("player-sideways-lock-offered");
        touch.set_locked(true);
        phone.take("player-sideways-locked");
        phone.swipe(phone.at(0.35, 0.5), phone.at(0.6, 0.5));
        phone.tap(phone.at(0.12, 0.5));
        phone.tap(phone.at(0.12, 0.5));
        phone.wait(Duration::from_millis(400));

        assert!(seen.borrow().is_empty(), "{seen:?}");
        assert!(touch.get_locked());

        phone.wait(Duration::from_secs(4));
        phone.tap(unlock);

        assert!(touch.get_locked(), "the first tap only shows the way out");

        phone.wait(Duration::from_millis(400));
        phone.tap(unlock);

        assert!(!touch.get_locked());
    }

    fn longest_light_run(phone: &Phone, row: usize) -> (usize, usize) {
        let is_light = |column| {
            let pixel = phone.pixel((column, row));

            pixel.r.min(pixel.g).min(pixel.b) > 240
        };
        let mut longest = (0, 0);
        let mut first = 0;

        for column in 0..=phone.size.width as usize {
            if column < phone.size.width as usize && is_light(column) {
                continue;
            }
            if column - first > longest.1 - longest.0 {
                longest = (first, column);
            }

            first = column + 1;
        }
        longest
    }

    #[test]
    fn a_long_name_ends_inside_its_chip() {
        const PADDING: usize = 14;

        let phone = playing(UPRIGHT);
        let video = phone.ui.global::<VideoData>();
        let names = [
            "Off",
            "English with every sign, song and remark of the crew",
        ];

        let tracks: Vec<_> = (0..)
            .zip(names)
            .map(|(id, name)| TrackRow {
                id,
                name: name.into(),
                chosen: id == 1,
                ..Default::default()
            })
            .collect();

        video.set_episodes(ModelRc::default());
        video.set_subtitle_tracks(ModelRc::new(VecModel::from(tracks)));
        phone.take("player-upright-long-name");

        let height = phone.size.height as usize;
        let below = PICTURE_MIDDLE as usize * 2;
        let bare: Vec<_> = (below..height)
            .map(|row| (row, longest_light_run(&phone, row)))
            .filter(|(_, (first, end))| end - first > 200)
            .collect();

        let (top, bottom) = (bare[0].0, bare[bare.len() - 1].0);
        let right = bare.iter().map(|(_, (_, end))| *end).max().unwrap();

        for row in top + 10..bottom - 10 {
            for column in right - PADDING..right - 2 {
                let pixel = phone.pixel((column, row));

                assert!(
                    pixel.r > 240,
                    "{pixel:?} at {column}, {row}, the chip ends at {right}"
                );
            }
        }
    }

    #[test]
    fn pulling_the_upright_picture_down_leaves_the_player() {
        let phone = playing(UPRIGHT);
        let (leaves, seen) = log();

        phone
            .ui
            .global::<VideoData>()
            .on_back(move || leaves.borrow_mut().push(()));
        phone.ui.global::<VideoData>().set_controls_visible(false);
        phone.rest();

        phone.swipe((120.0, PICTURE_MIDDLE), (126.0, PICTURE_MIDDLE + 40.0));

        assert!(seen.borrow().is_empty());

        phone.swipe((120.0, PICTURE_MIDDLE), (126.0, PICTURE_MIDDLE + 220.0));

        assert_eq!(seen.borrow().len(), 1);
    }
}
