pub mod accounts;
pub mod autodl;
mod backdrop;
pub mod book_reader;
pub mod books;
pub mod downloads;
pub mod extensions;
pub mod home;
pub mod libraries;
pub mod library;
pub mod link;
pub mod live_tv;
pub mod manga;
pub mod manga_reader;
pub mod match_inbox;
pub mod metadata;
pub mod music;
pub mod my_lists;
pub mod onboarding;
pub mod player;
pub mod plex_discover;
pub mod profiles;
pub mod schedule;
pub mod search;
pub mod seerr;
pub mod settings;
pub mod sign_in;
pub mod spotlight;
pub mod stats;
pub mod title;

use std::{
    cell::{Cell, RefCell},
    future::Future,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use akaru_app::App;
use akaru_focus::{Focus, Target};
use akaru_player::StoryboardStore;
use slint::{ComponentHandle, Image, Timer, TimerMode};
use tokio::runtime::Handle;

use crate::{
    AppWindow, Episode, Toast, cards::Cards, diff_model::DiffModel, focus::PageFocus,
    keys::Pressed, navigation::Page,
};

const TOAST_FOR: std::time::Duration = std::time::Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Saved {
    pub scroll: f32,
    pub focus: Option<Focus>,
}

pub trait Controller {
    fn focus(&self) -> &RefCell<PageFocus>;

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool;

    fn key(&self, _ui: &AppWindow, _pressed: &Pressed) -> Option<bool> {
        None
    }

    fn field(&self, _focus: Focus) -> bool {
        false
    }

    fn artwork(&self, _url: &str, _image: &Image) {}

    fn scroll(&self) -> f32 {
        0.0
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus()
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }
    }

    fn save(&self) -> Saved {
        Saved {
            scroll: self.scroll(),
            focus: self.focus().borrow().focus(),
        }
    }

    fn back(&self) -> bool {
        false
    }

    fn leave(&self) {}

    fn current_page(&self, _ui: &AppWindow) -> Option<Page> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Open(Page),
    Back,
    BackOr(Page),
    Reset(Page),
    Reload,
    ToggleSpoilers,
    #[cfg(target_os = "linux")]
    StopPlayback,
}

type Navigate = Rc<dyn Fn(Command)>;

pub struct Context {
    pub ui: slint::Weak<AppWindow>,
    pub app: Arc<App>,
    pub runtime: Handle,
    pub cards: Rc<Cards>,
    pub storyboards: Arc<StoryboardStore>,
    pub clip: Option<PathBuf>,
    pub offline: Cell<bool>,
    pub presence: crate::presence::DiscordPresence,
    pub power: crate::power::Power,
    #[cfg(all(test, target_os = "linux"))]
    pub test_mpris_bus: RefCell<Option<zbus::Address>>,
    navigate: RefCell<Option<Navigate>>,
    toast_timer: Timer,
    reporters: RefCell<Vec<tokio::task::JoinHandle<()>>>,
}

impl Context {
    pub fn new(
        ui: &AppWindow,
        app: Arc<App>,
        runtime: Handle,
        cards: Rc<Cards>,
        storyboards: Arc<StoryboardStore>,
        clip: Option<PathBuf>,
        offline: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            ui: ui.as_weak(),
            app,
            cards,
            storyboards,
            clip,
            offline: Cell::new(offline),
            presence: crate::presence::DiscordPresence::new(runtime.clone()),
            power: crate::power::Power::new(&runtime, offline),
            runtime,
            #[cfg(all(test, target_os = "linux"))]
            test_mpris_bus: RefCell::default(),
            navigate: RefCell::new(None),
            toast_timer: Timer::default(),
            reporters: RefCell::new(Vec::new()),
        })
    }

    pub fn set_navigator(&self, navigate: impl Fn(Command) + 'static) {
        *self.navigate.borrow_mut() = Some(Rc::new(navigate));
    }

    fn command(&self, command: Command) {
        let navigate = self.navigate.borrow().clone();

        if let Some(navigate) = navigate {
            Timer::single_shot(std::time::Duration::ZERO, move || navigate(command));
        }
    }

    pub fn open(&self, page: Page) {
        self.command(Command::Open(page));
    }

    pub fn resume(&self, id: i32, episodes: &DiffModel<Episode>) -> bool {
        let Some(key) = self.cards.key(id) else {
            return false;
        };
        let rows = episodes.rows();
        let Some(episode) = rows.iter().find(|episode| episode.id == id) else {
            return false;
        };

        self.open(Page::resume(key, Some(episode.series.to_string())));
        true
    }

    pub fn back(&self) {
        self.command(Command::Back);
    }

    pub fn back_or(&self, page: Page) {
        self.command(Command::BackOr(page));
    }

    pub fn reload(&self) {
        self.command(Command::Reload);
    }

    pub fn toggle_spoilers(&self) {
        self.command(Command::ToggleSpoilers);
    }

    pub fn reset(&self, page: Page) {
        self.command(Command::Reset(page));
    }

    #[cfg(target_os = "linux")]
    pub fn stop_playback(&self) {
        self.command(Command::StopPlayback);
    }

    pub fn toast(&self, text: &str) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };

        ui.global::<Toast>().set_text(text.into());
        ui.global::<Toast>().set_has_link(false);

        let weak = self.ui.clone();

        self.toast_timer
            .start(TimerMode::SingleShot, TOAST_FOR, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<Toast>().set_text("".into());
                }
            });
    }

    pub fn toast_title(self: &Rc<Self>, text: &str, title: Option<akaru_app::TitleKey>) {
        self.toast(text);

        if let (Some(ui), Some(title)) = (self.ui.upgrade(), title) {
            let toast = ui.global::<Toast>();
            let weak = Rc::downgrade(self);

            toast.set_has_link(true);
            toast.on_open_link(move || {
                if let Some(ctx) = weak.upgrade() {
                    ctx.open(Page::Title(title.clone()));
                    ctx.toast("");
                }
            });
        }
    }

    pub fn track_reporter(&self, task: tokio::task::JoinHandle<()>) {
        let mut reporters = self.reporters.borrow_mut();

        reporters.retain(|reporter| !reporter.is_finished());
        reporters.push(task);
    }

    pub fn take_reporters(&self) -> Vec<tokio::task::JoinHandle<()>> {
        std::mem::take(&mut *self.reporters.borrow_mut())
    }

    pub fn spawn<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(T) + 'static,
    ) -> tokio::task::AbortHandle {
        let task = self.runtime.spawn(work);
        let abort = task.abort_handle();

        let _local = slint::spawn_local(async move {
            if let Ok(value) = task.await {
                then(value);
            }
        });

        abort
    }
}

pub fn logical_width(ui: &AppWindow) -> f32 {
    let window = ui.window();

    window.size().width as f32 / window.scale_factor()
}
