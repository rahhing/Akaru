use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::Arc,
    thread,
    time::Duration,
};

use satra_player::{
    PlayerCommand, PlayerSession, PlayerSnapshot, SeekMode, SeekTarget, ThumbnailRequest,
    Thumbnailer,
    keymap::{Key, KeyChord, Modifiers, PlayerAction, PlayerKeymap},
    markers::{self, SeekSegment as CoreSegment},
};
use satra_present::DesktopPresenter;
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel,
};

use crate::{PlayerWindow, SeekSegment, report::SpikeReport};

pub const HIDE_AFTER: Duration = Duration::from_secs(1);
pub const REVEAL_DISTANCE: f32 = 15.0;
const FLASH_FOR: Duration = Duration::from_millis(400);
const TOAST_FOR: Duration = Duration::from_millis(1500);
const TICK: Duration = Duration::from_millis(250);
const PREVIEW_SIZE: (u32, u32) = (200, 112);

const SPECIAL_KEYS: [(slint::platform::Key, Key); 9] = [
    (slint::platform::Key::LeftArrow, Key::Left),
    (slint::platform::Key::RightArrow, Key::Right),
    (slint::platform::Key::UpArrow, Key::Up),
    (slint::platform::Key::DownArrow, Key::Down),
    (slint::platform::Key::Home, Key::Home),
    (slint::platform::Key::End, Key::End),
    (slint::platform::Key::Escape, Key::Escape),
    (slint::platform::Key::Return, Key::Enter),
    (slint::platform::Key::Space, Key::Space),
];

pub fn chord_from_slint(text: &str, modifiers: Modifiers) -> Option<KeyChord> {
    let mut characters = text.chars();

    let character = characters.next()?;

    if characters.next().is_some() {
        return None;
    }

    let key = SPECIAL_KEYS
        .iter()
        .find(|(special, _)| char::from(*special) == character)
        .map_or(Key::Character(character), |(_, key)| *key);
    Some(KeyChord { key, modifiers })
}

pub fn format_time(time: Duration) -> String {
    let total = time.as_secs();
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn ui_segments(segments: &[CoreSegment], duration: Duration) -> Vec<SeekSegment> {
    segments
        .iter()
        .map(|segment| {
            let (start, end) = segment.fraction_of(duration);
            SeekSegment {
                start: start as f32,
                end: end as f32,
                title: segment.title.clone().unwrap_or_default().into(),
            }
        })
        .collect()
}

struct ChromeState {
    anchor: (f32, f32),
    pointer: (f32, f32),
    visible: bool,
    pinned: bool,
    stats_visible: bool,
    segments: Option<Arc<[CoreSegment]>>,
    screenshots: u32,
}

pub struct Chrome {
    me: Weak<Chrome>,
    window: slint::Weak<PlayerWindow>,
    session: Arc<PlayerSession>,
    presenter: Rc<DesktopPresenter>,
    thumbnailer: Arc<Thumbnailer>,
    report: Rc<RefCell<SpikeReport>>,
    keymap: PlayerKeymap,
    state: RefCell<ChromeState>,
    hide_timer: Timer,
    flash_timer: Timer,
    toast_timer: Timer,
    tick_timer: Timer,
}

impl Chrome {
    pub fn install(
        window: &PlayerWindow,
        session: Arc<PlayerSession>,
        presenter: Rc<DesktopPresenter>,
        thumbnailer: Arc<Thumbnailer>,
        report: Rc<RefCell<SpikeReport>>,
    ) -> Rc<Self> {
        let chrome = Rc::new_cyclic(|me| Self {
            me: Weak::clone(me),
            window: window.as_weak(),
            session,
            presenter,
            thumbnailer,
            report,
            keymap: PlayerKeymap::default(),
            state: RefCell::new(ChromeState {
                anchor: (0.0, 0.0),
                pointer: (0.0, 0.0),
                visible: true,
                pinned: false,
                stats_visible: false,
                segments: None,
                screenshots: 0,
            }),
            hide_timer: Timer::default(),
            flash_timer: Timer::default(),
            toast_timer: Timer::default(),
            tick_timer: Timer::default(),
        });

        Self::connect(&chrome, window);
        chrome.restart_hide_timer();

        let ticking = Rc::downgrade(&chrome);

        chrome.tick_timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(chrome) = ticking.upgrade() {
                chrome.tick();
            }
        });
        chrome
    }

    fn connect(chrome: &Rc<Self>, window: &PlayerWindow) {
        let weak = Rc::downgrade(chrome);
        let with = move |action: fn(&Chrome)| {
            let weak = Weak::clone(&weak);
            move || {
                if let Some(chrome) = weak.upgrade() {
                    action(&chrome);
                }
            }
        };

        let frame = Rc::downgrade(chrome);

        chrome.presenter.on_frame(move || {
            if let Some(chrome) = frame.upgrade() {
                chrome.sync();
            }
        });

        let keys = Rc::downgrade(chrome);

        window.on_key_pressed(move |text, shift, control, alt, meta| {
            let Some(chrome) = keys.upgrade() else {
                return false;
            };
            let modifiers = Modifiers {
                shift,
                control,
                alt,
                meta,
            };
            chord_from_slint(&text, modifiers).is_some_and(|chord| chrome.handle_chord(chord))
        });

        let pointer = Rc::downgrade(chrome);

        window.on_pointer_moved(move |x, y| {
            if let Some(chrome) = pointer.upgrade() {
                chrome.pointer_moved(x, y);
            }
        });

        let seek = Rc::downgrade(chrome);

        window.on_seek_to(move |fraction| {
            if let Some(chrome) = seek.upgrade() {
                chrome.send(PlayerCommand::Seek {
                    target: SeekTarget::Percent(f64::from(fraction) * 100.0),
                    mode: SeekMode::Exact,
                });
            }
        });

        let hover = Rc::downgrade(chrome);

        window.on_hover_at(move |fraction| {
            if let Some(chrome) = hover.upgrade() {
                chrome.hover(fraction);
            }
        });

        let menu = Rc::downgrade(chrome);

        window.on_menu(move |name| {
            if let Some(chrome) = menu.upgrade() {
                chrome.toast(&format!("{name}: menus arrive with satra-slint"));
            }
        });

        window.on_toggle_pause(with(|chrome| chrome.apply(PlayerAction::TogglePause)));
        window.on_toggle_mute(with(|chrome| chrome.apply(PlayerAction::ToggleMute)));
        window.on_toggle_fullscreen(with(|chrome| chrome.apply(PlayerAction::ToggleFullscreen)));
        window.on_previous_episode(with(|chrome| chrome.apply(PlayerAction::PreviousEpisode)));
        window.on_next_episode(with(|chrome| chrome.apply(PlayerAction::NextEpisode)));
        window.on_skip_marker(with(|chrome| chrome.send(PlayerCommand::SkipMarker)));
    }

    fn send(&self, command: PlayerCommand) {
        drop(self.session.send(command));
    }

    fn handle_chord(&self, chord: KeyChord) -> bool {
        let Some(action) = self.keymap.resolve(chord) else {
            return false;
        };

        self.apply(action);
        true
    }

    fn apply(&self, action: PlayerAction) {
        let snapshot = self.session.snapshot();

        if let Some(command) = action.player_command(&snapshot) {
            self.send(command);
        }

        let Some(window) = self.window.upgrade() else {
            return;
        };
        match action {
            PlayerAction::TogglePause => self.flash(&window),
            PlayerAction::ToggleFullscreen => window
                .window()
                .set_fullscreen(!window.window().is_fullscreen()),
            PlayerAction::Escape if window.window().is_fullscreen() => {
                window.window().set_fullscreen(false)
            }
            PlayerAction::Escape => self.toast("Esc: the mini-player arrives with satra-slint"),
            PlayerAction::Statistics => {
                let visible = !self.state.borrow().stats_visible;

                self.state.borrow_mut().stats_visible = visible;
                window.set_stats_visible(visible);
                self.tick();
            }
            PlayerAction::Screenshot => {
                let index = {
                    let mut state = self.state.borrow_mut();

                    state.screenshots += 1;
                    state.screenshots
                };
                let path = std::env::temp_dir().join(format!(
                    "satra-spike-shot-{}-{index}.png",
                    std::process::id()
                ));

                self.toast(&format!("Screenshot: {}", path.display()));
                self.send(PlayerCommand::Screenshot {
                    path,
                    include_subtitles: true,
                });
            }
            PlayerAction::PreviousEpisode | PlayerAction::NextEpisode => {
                self.toast("No other episode in the spike")
            }
            PlayerAction::TogglePictureInPicture => {
                self.toast("Picture in picture is not available on Linux")
            }
            PlayerAction::CharacterStrip => {
                self.toast("The character strip arrives with satra-slint")
            }
            PlayerAction::SeekBackwardShort
            | PlayerAction::SeekForwardShort
            | PlayerAction::SeekBackwardLong
            | PlayerAction::SeekForwardLongOrSkip
            | PlayerAction::PreviousChapter
            | PlayerAction::NextChapter
            | PlayerAction::SeekStart
            | PlayerAction::SeekEnd
            | PlayerAction::SeekPercent(_) => self.show_controls(),
            _ => {}
        }
    }

    fn flash(&self, window: &PlayerWindow) {
        window.set_flash_visible(true);

        let weak = self.window.clone();

        self.flash_timer
            .start(TimerMode::SingleShot, FLASH_FOR, move || {
                if let Some(window) = weak.upgrade() {
                    window.set_flash_visible(false);
                }
            });
    }

    fn toast(&self, text: &str) {
        let Some(window) = self.window.upgrade() else {
            return;
        };

        window.set_toast(text.into());

        let weak = self.window.clone();

        self.toast_timer
            .start(TimerMode::SingleShot, TOAST_FOR, move || {
                if let Some(window) = weak.upgrade() {
                    window.set_toast("".into());
                }
            });
    }

    fn pointer_moved(&self, x: f32, y: f32) {
        let reveal = {
            let mut state = self.state.borrow_mut();

            state.pointer = (x, y);

            let distance = ((x - state.anchor.0).powi(2) + (y - state.anchor.1).powi(2)).sqrt();
            if state.visible {
                state.anchor = (x, y);
                false
            } else {
                distance >= REVEAL_DISTANCE
            }
        };
        if reveal {
            self.show_controls();
        } else if self.state.borrow().visible {
            self.restart_hide_timer();
        }
    }

    pub fn show_controls(&self) {
        let changed = {
            let mut state = self.state.borrow_mut();

            state.anchor = state.pointer;
            !std::mem::replace(&mut state.visible, true)
        };

        if changed {
            if let Some(window) = self.window.upgrade() {
                window.set_controls_visible(true);
            }
            self.report.borrow_mut().controls_changed(true);
        }
        self.restart_hide_timer();
    }

    pub fn pin_controls(&self) {
        self.state.borrow_mut().pinned = true;
        self.show_controls();
    }

    fn restart_hide_timer(&self) {
        let me = Weak::clone(&self.me);

        self.hide_timer
            .start(TimerMode::SingleShot, HIDE_AFTER, move || {
                if let Some(chrome) = me.upgrade() {
                    chrome.hide_controls();
                }
            });
    }

    fn hide_controls(&self) {
        if self.session.snapshot().paused {
            self.restart_hide_timer();
            return;
        }
        {
            let mut state = self.state.borrow_mut();

            if state.pinned || !state.visible {
                return;
            }
            state.visible = false;
            state.anchor = state.pointer;
        }
        if let Some(window) = self.window.upgrade() {
            window.set_controls_visible(false);
        }
        self.report.borrow_mut().controls_changed(false);
    }

    fn hover(&self, fraction: f32) {
        let snapshot = self.session.snapshot();
        let Some(duration) = snapshot.duration else {
            return;
        };
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let at = duration.mul_f64(f64::from(fraction.clamp(0.0, 1.0)));

        window.set_preview_time(format_time(at).into());

        let ticket = self.thumbnailer.scrub(ThumbnailRequest {
            at,
            width: PREVIEW_SIZE.0,
            height: PREVIEW_SIZE.1,
        });
        let weak = self.window.clone();

        thread::spawn(move || {
            let Ok(frame) = ticket.completion.wait(Duration::from_secs(5)) else {
                return;
            };
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &frame.pixels,
                frame.width,
                frame.height,
            );
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    window.set_preview_image(Image::from_rgba8(buffer));
                }
            });
        });
    }

    fn sync(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let snapshot = self.session.snapshot();
        let duration = snapshot.duration.unwrap_or_default();
        let fraction = |time: Duration| {
            if duration.is_zero() {
                0.0
            } else {
                (time.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0) as f32
            }
        };

        window.set_paused(snapshot.paused);
        window.set_progress(fraction(snapshot.position));
        window.set_buffered(fraction(snapshot.buffered_until.unwrap_or_default()));
        window.set_time_text(
            format!(
                "{} / {}",
                format_time(snapshot.position),
                format_time(duration)
            )
            .into(),
        );
        window.set_muted(snapshot.muted);
        window.set_volume(snapshot.volume as f32);
        window.set_skip_label(
            markers::active_marker(&snapshot.markers, snapshot.position)
                .map(|marker| marker.kind.skip_label())
                .unwrap_or_default()
                .into(),
        );

        let unchanged = self
            .state
            .borrow()
            .segments
            .as_ref()
            .is_some_and(|segments| Arc::ptr_eq(segments, &snapshot.segments));
        if !unchanged {
            window.set_segments(ModelRc::new(VecModel::from(ui_segments(
                &snapshot.segments,
                duration,
            ))));
            self.state.borrow_mut().segments = Some(Arc::clone(&snapshot.segments));
        }
    }

    fn tick(&self) {
        let snapshot = self.session.snapshot();
        let statistics = self.presenter.statistics();

        if !self.state.borrow().stats_visible {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            window.set_stats_text(
                stats_text(&snapshot, statistics, self.presenter.renderer_name()).into(),
            );
        }
    }
}

fn stats_text(
    snapshot: &PlayerSnapshot,
    statistics: satra_present::PresenterStatistics,
    renderer: Option<String>,
) -> String {
    let video = snapshot
        .video
        .as_ref()
        .map_or("no video".to_owned(), |video| {
            format!("{}x{} {:?}", video.width, video.height, video.dynamic_range)
        });
    format!(
        "Renderer: {}\nVideo: {video}\nDecoder: {}\nFPS: {:?}\nVideo frames: {}  UI frames: {}\nDropped: vo {}  decoder {}  delayed {}\nSlowest render: {:.2} ms",
        renderer.unwrap_or_default(),
        snapshot.hardware_decoder.as_deref().unwrap_or("software"),
        snapshot.statistics.container_fps,
        statistics.video_frames,
        statistics.ui_frames,
        snapshot.statistics.dropped_frames,
        snapshot.statistics.decoder_dropped_frames,
        snapshot.statistics.delayed_frames,
        statistics.slowest_render.as_secs_f64() * 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_minutes_and_hours() {
        assert_eq!(format_time(Duration::from_secs(75)), "01:15");
        assert_eq!(format_time(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn maps_slint_special_keys() {
        let left = chord_from_slint(
            &String::from(char::from(slint::platform::Key::LeftArrow)),
            Modifiers::default(),
        );
        let space = chord_from_slint(" ", Modifiers::default());
        let letter = chord_from_slint("d", Modifiers::default());

        assert_eq!(left.map(|chord| chord.key), Some(Key::Left));
        assert_eq!(space.map(|chord| chord.key), Some(Key::Space));
        assert_eq!(letter.map(|chord| chord.key), Some(Key::Character('d')));
        assert_eq!(chord_from_slint("", Modifiers::default()), None);
    }
}
