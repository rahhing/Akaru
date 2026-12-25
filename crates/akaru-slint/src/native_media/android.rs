use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
    sync::atomic::{AtomicI64, Ordering},
    time::{Duration, Instant},
};

use jni::{
    Env,
    errors::Error,
    objects::{JClass, JString},
    refs::Global,
};
use slint::{ComponentHandle, Timer, TimerMode};

use super::Dispatch;
use crate::{
    AppWindow, Motion, VideoData,
    media_controls::{
        Command, Metadata, Properties, Status,
        attention::{Attention, Sound},
        micros,
    },
    mobile::java::{self, JavaError, MediaControls, PlaybackService, SoundWatch},
};

pub type ControlsError = JavaError;

const KEPT_WHILE_PAUSED: Duration = Duration::from_secs(10 * 60);
const UNTIL_MORE_COMES: Duration = Duration::from_secs(20);
const DRIFT: Duration = Duration::from_secs(1);
const SKIP: Duration = Duration::from_secs(10);

const CAN_STOP: i64 = 1;
const CAN_PAUSE: i64 = 1 << 1;
const CAN_PLAY: i64 = 1 << 2;
const CAN_REWIND: i64 = 1 << 3;
const CAN_GO_BACK: i64 = 1 << 4;
const CAN_GO_ON: i64 = 1 << 5;
const CAN_FORWARD: i64 = 1 << 6;
const CAN_SEEK: i64 = 1 << 8;
const CAN_TOGGLE: i64 = 1 << 9;

const FOCUS_GRANTED: i32 = 1;
const FOCUS_LATER: i32 = 2;

static NEXT_OWNER: AtomicI64 = AtomicI64::new(1);

thread_local! {
    static STAGE: Stage = Stage::default();
}

#[derive(Default)]
struct Stage {
    sound: RefCell<Option<Global<SoundWatch<'static>>>>,
    speech: Cell<Option<bool>>,
    players: RefCell<Vec<Weak<Player>>>,
    shown: Cell<Option<i64>>,
    ending: Timer,
}

impl Stage {
    fn player(&self, owner: i64) -> Option<Rc<Player>> {
        self.players
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find(|player| player.owner == owner)
    }

    fn players(&self) -> Vec<Rc<Player>> {
        self.players
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect()
    }

    fn take_sound(&self, speech: bool) -> Option<Sound> {
        if self.speech.replace(Some(speech)) == Some(speech) {
            return None;
        }

        let answer = java::call(|env, context| {
            let mut sound = self.sound.borrow_mut();

            if sound.is_none() {
                let watch = SoundWatch::new(env, context)?;

                *sound = Some(env.new_global_ref(watch)?);
            }

            sound
                .as_ref()
                .map_or(Ok(FOCUS_GRANTED), |sound| sound.take(env, speech))
        });

        match answer {
            Ok(FOCUS_GRANTED) | Err(_) => None,
            Ok(FOCUS_LATER) => Some(Sound::GoneForNow),
            Ok(_) => Some(Sound::Gone),
        }
    }

    fn leave_sound(&self) {
        self.speech.set(None);

        if let Some(sound) = self.sound.borrow().as_ref() {
            java::tell(|env, _| sound.leave(env));
        }
    }

    fn leave_sound_if_quiet(&self) {
        let quiet = self
            .players()
            .iter()
            .all(|player| !player.is_playing() && !player.attention.borrow().is_interrupted());

        if quiet {
            self.leave_sound();
        }
    }

    fn leave_service(&self) {
        self.shown.set(None);
        self.ending.stop();

        java::tell(|env, _| PlaybackService::leave(env));
    }

    fn wait_for_more(&self, title: &str) {
        java::tell(|env, context| {
            let title = JString::new(env, title)?;

            PlaybackService::wait_for_more(env, context, &title)
        });

        self.shown.set(None);
        self.ending
            .start(TimerMode::SingleShot, UNTIL_MORE_COMES, || {
                STAGE.with(|stage| {
                    stage.leave_service();
                    stage.leave_sound_if_quiet();
                });
            });
    }

    fn hear(&self, sound: Sound) {
        match sound {
            Sound::Gone => self.leave_sound(),
            Sound::GoneForNow | Sound::Quieter => self.speech.set(None),
            Sound::Back | Sound::Unplugged => {}
        }

        for player in self.players() {
            player.hear(sound);
        }
    }
}

struct Published {
    properties: Properties,
    position: Duration,
    at: Instant,
}

impl Published {
    fn position_now(&self) -> Duration {
        if self.properties.status == Status::Playing {
            self.position + self.at.elapsed().mul_f64(self.properties.rate.max(0.0))
        } else {
            self.position
        }
    }
}

struct Player {
    owner: i64,
    session: Global<MediaControls<'static>>,
    dispatch: Dispatch,
    ui: slint::Weak<AppWindow>,
    attention: RefCell<Attention>,
    published: RefCell<Option<Published>>,
    resting: Timer,
}

impl Player {
    fn is_playing(&self) -> bool {
        self.published
            .borrow()
            .as_ref()
            .is_some_and(|published| published.properties.status == Status::Playing)
    }

    fn is_shown(&self) -> bool {
        STAGE.with(|stage| stage.shown.get()) == Some(self.owner)
    }

    fn is_audio(&self) -> bool {
        self.published
            .borrow()
            .as_ref()
            .is_some_and(|published| published.properties.audio)
    }

    fn is_akaru_seen(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| {
            ui.global::<Motion>().get_seen() || ui.global::<VideoData>().get_small_window()
        })
    }

    fn answer(&self, active: bool) {
        java::tell(|env, _| self.session.answer(env, active));
    }

    fn describe(&self, metadata: &Metadata) {
        let file = metadata.artwork.as_deref().and_then(Path::to_str);
        let length = metadata.length.map_or(-1, |length| micros(length) / 1000);

        java::tell(|env, _| {
            let title = JString::new(env, &metadata.title)?;
            let artist = JString::new(env, metadata.artist.as_deref().unwrap_or_default())?;
            let album = JString::new(env, metadata.album.as_deref().unwrap_or_default())?;
            let file = JString::new(env, file.unwrap_or_default())?;

            self.session
                .describe(env, &title, &artist, &album, &file, length)
        });
    }

    fn tell(&self, properties: &Properties, position: Duration) {
        java::tell(|env, _| {
            self.session.tell(
                env,
                properties.status == Status::Playing,
                actions(properties),
                micros(position) / 1000,
                properties.rate as f32,
            )
        });
    }

    fn hear(self: &Rc<Self>, sound: Sound) {
        let command = self.attention.borrow_mut().hear(sound);
        let may_begin = self.is_audio() || self.is_akaru_seen();

        if let Some(command) = command
            && (may_begin || !matches!(command, Command::Play))
        {
            self.dispatch.send(command);
        }

        self.rest();
    }

    fn stay(&self) {
        STAGE.with(|stage| {
            stage.shown.set(Some(self.owner));
            stage.ending.stop();
        });

        java::tell(|env, _| self.session.stay(env));
    }

    fn place(self: &Rc<Self>, audio: bool, status: Status) {
        if !audio {
            self.answer(status == Status::Playing || self.is_akaru_seen());
            return;
        }

        if status == Status::Playing {
            self.answer(true);
        }
        if status == Status::Playing || self.is_shown() {
            self.stay();
        }

        self.rest();
    }

    fn rest(self: &Rc<Self>) {
        let waits_for = self
            .published
            .borrow()
            .as_ref()
            .map(|published| match published.properties.status {
                Status::Playing => None,
                Status::Paused if self.attention.borrow().is_interrupted() => None,
                Status::Paused => Some(KEPT_WHILE_PAUSED),
                Status::Stopped => Some(UNTIL_MORE_COMES),
            })
            .filter(|_| self.is_shown())
            .flatten();
        let Some(length) = waits_for else {
            self.resting.stop();
            return;
        };

        if self.resting.running() && self.resting.interval() == length {
            return;
        }

        let weak = Rc::downgrade(self);

        self.resting.start(TimerMode::SingleShot, length, move || {
            if let Some(player) = weak.upgrade() {
                player.leave();
            }
        });
    }

    fn leave(&self) {
        self.resting.stop();
        self.answer(false);

        STAGE.with(|stage| {
            if self.is_shown() {
                stage.leave_service();
            }
            stage.leave_sound_if_quiet();
        });
    }

    fn press(self: &Rc<Self>, button: Button) {
        let command = match button {
            Button::Play => Command::Play,
            Button::Pause => Command::Pause,
            Button::Stop => Command::Stop,
            Button::Next => Command::Next,
            Button::Previous => Command::Previous,
            Button::Forward => Command::Seek(micros(SKIP)),
            Button::Rewind => Command::Seek(-micros(SKIP)),
            Button::Dismiss => {
                self.leave();
                return;
            }
        };

        if matches!(command, Command::Pause | Command::Stop) {
            self.attention.borrow_mut().decided_by_hand();
        }

        self.dispatch.send(command);
        self.rest();
    }
}

fn actions(properties: &Properties) -> i64 {
    [
        (
            properties.can_play,
            CAN_PLAY | CAN_PAUSE | CAN_TOGGLE | CAN_STOP,
        ),
        (properties.can_next, CAN_GO_ON),
        (properties.can_previous, CAN_GO_BACK),
        (properties.can_seek, CAN_SEEK | CAN_FORWARD | CAN_REWIND),
    ]
    .into_iter()
    .filter(|(can, _)| *can)
    .fold(0, |all, (_, action)| all | action)
}

pub struct Controls {
    player: Rc<Player>,
}

impl Controls {
    pub fn new(ui: &slint::Weak<AppWindow>, dispatch: Dispatch) -> Result<Self, ControlsError> {
        let owner = NEXT_OWNER.fetch_add(1, Ordering::Relaxed);
        let session = java::call(|env, context| {
            let session = MediaControls::new(env, context, owner)?;

            env.new_global_ref(session)
        })?;

        let player = Rc::new(Player {
            owner,
            session,
            dispatch,
            ui: ui.clone(),
            attention: RefCell::default(),
            published: RefCell::default(),
            resting: Timer::default(),
        });

        STAGE.with(|stage| {
            let mut players = stage.players.borrow_mut();

            players.retain(|player| player.strong_count() > 0);
            players.push(Rc::downgrade(&player));
        });

        Ok(Self { player })
    }

    pub fn update(&self, properties: Properties, position: Duration, seeked: bool) {
        let player = &self.player;
        let audio = properties.audio;
        let status = properties.status;
        let playing = status == Status::Playing;

        let (described, told, began) = {
            let published = player.published.borrow();
            let before = published.as_ref();

            (
                before.is_none_or(|before| before.properties.metadata != properties.metadata),
                seeked
                    || before.is_none_or(|before| {
                        before.properties != properties
                            || before.position_now().abs_diff(position) >= DRIFT
                    }),
                playing && before.is_none_or(|before| before.properties.status != status),
            )
        };

        if !told {
            return;
        }
        if described {
            player.describe(&properties.metadata);
        }

        player.tell(&properties, position);
        player.attention.borrow_mut().set_playing(playing);

        let speech = properties.speech;

        player.published.replace(Some(Published {
            properties,
            position,
            at: Instant::now(),
        }));

        let denied = began
            .then(|| STAGE.with(|stage| stage.take_sound(speech)))
            .flatten();

        player.place(audio, status);

        if let Some(sound) = denied {
            STAGE.with(|stage| stage.hear(sound));
        }
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        let player = &self.player;
        let title = player
            .published
            .borrow_mut()
            .take()
            .filter(|published| published.properties.status == Status::Playing)
            .map(|published| published.properties.metadata.title.clone())
            .filter(|_| !player.is_akaru_seen());

        STAGE.with(|stage| {
            match title {
                _ if !player.is_shown() => {}
                Some(title) => {
                    stage.wait_for_more(&title);
                    return;
                }
                None => stage.leave_service(),
            }

            player.attention.borrow_mut().decided_by_hand();
            stage.leave_sound_if_quiet();
        });

        java::tell(|env, _| player.session.close(env));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Dismiss,
    Forward,
    Rewind,
}

impl Button {
    fn of(number: i32) -> Option<Self> {
        match number {
            0 => Some(Self::Play),
            1 => Some(Self::Pause),
            2 => Some(Self::Stop),
            3 => Some(Self::Next),
            4 => Some(Self::Previous),
            5 => Some(Self::Dismiss),
            6 => Some(Self::Forward),
            7 => Some(Self::Rewind),
            _ => None,
        }
    }
}

fn on_stage(act: impl FnOnce(&Stage) + Send + 'static) -> Result<(), Error> {
    let _akaru_ends = slint::invoke_from_event_loop(move || STAGE.with(act));

    Ok(())
}

pub fn heard_button(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    owner: i64,
    number: i32,
) -> Result<(), Error> {
    let Some(button) = Button::of(number) else {
        return Ok(());
    };

    on_stage(move |stage| {
        if let Some(player) = stage.player(owner) {
            player.press(button);
        }
    })
}

pub fn heard_place(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    owner: i64,
    milliseconds: i64,
) -> Result<(), Error> {
    on_stage(move |stage| {
        if let Some(player) = stage.player(owner) {
            player.dispatch.seek_to(milliseconds.saturating_mul(1000));
        }
    })
}

pub fn heard_focus(_env: &mut Env<'_>, _class: JClass<'_>, change: i32) -> Result<(), Error> {
    let sound = match change {
        1 => Sound::Back,
        -1 => Sound::Gone,
        -2 => Sound::GoneForNow,
        -3 => Sound::Quieter,
        _ => return Ok(()),
    };

    on_stage(move |stage| stage.hear(sound))
}

pub fn heard_unplugging(_env: &mut Env<'_>, _class: JClass<'_>) -> Result<(), Error> {
    on_stage(|stage| stage.hear(Sound::Unplugged))
}
