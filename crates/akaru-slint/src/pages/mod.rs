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
pub(crate) mod notice;
pub mod novels;
pub mod onboarding;
pub mod player;
pub mod plex_discover;
pub mod profiles;
pub(crate) mod read_aloud;
mod reading;
pub mod schedule;
pub mod search;
pub mod seerr;
pub mod settings;
mod shelves;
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
use slint::{ComponentHandle, Image, Timer};
use tokio::runtime::Handle;

use crate::{
    AppWindow, Episode, browser,
    cards::Cards,
    diff_model::DiffModel,
    focus::PageFocus,
    keys::Pressed,
    navigation::{Page, StreamTarget},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Saved {
    pub scroll: f32,
    pub focus: Option<Focus>,
}

pub trait Controller {
    fn stream_sources(
        &self,
        _episode: &akaru_app::EpisodeRef,
        _source: akaru_app::streaming::StreamingSource,
    ) -> bool {
        false
    }

    fn current_season(&self) -> Option<akaru_app::TitleKey> {
        None
    }

    fn card_destination(&self, _owner: i32, _id: i32) -> Option<Page> {
        None
    }

    fn focus(&self) -> &RefCell<PageFocus>;

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool;

    fn key(&self, _ui: &AppWindow, _pressed: &Pressed) -> Option<bool> {
        None
    }

    fn field(&self, _focus: Focus) -> bool {
        false
    }

    fn title_preview(&self, _id: akaru_app::AniListId) -> Option<akaru_app::Card> {
        None
    }

    fn artwork(&self, _url: &str, _image: &Image) {}

    fn artwork_absent(&self, _url: &str) {}

    fn concealed_changed(&self) {}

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
            scroll: self.scroll().min(0.0),
            focus: self.focus().borrow().focus(),
        }
    }

    fn back(&self) -> bool {
        false
    }

    fn retry(&self) -> bool {
        false
    }

    fn is_playing(
        &self,
        _title: &akaru_app::TitleKey,
        _version: Option<&akaru_app::VersionId>,
    ) -> bool {
        false
    }

    fn is_over(&self) -> bool {
        false
    }

    fn keep_watching(&self) {}

    fn hold(&self) -> Option<tokio::sync::oneshot::Receiver<()>> {
        None
    }

    fn stay(&self) {}

    fn leave(&self) {}

    fn current_page(&self, _ui: &AppWindow) -> Option<Page> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Sources(Page),
    StreamSources(StreamTarget),
    Open(Page),
    Back,
    BackOr(Page),
    Reset(Page),
    Replace(Page),
    PlayAgain,
    Reload,
    ToggleSpoilers,
    ConcealedChanged,
    #[cfg(target_os = "linux")]
    StopPlayback,
}

type Navigate = Rc<dyn Fn(Command)>;

pub struct Context {
    pub ui: slint::Weak<AppWindow>,
    pub app: Arc<App>,
    pub runtime: Handle,
    pub cards: Rc<Cards>,
    pub(crate) library_covers: RefCell<libraries::LibraryCoverCache>,
    manga_cache: RefCell<manga::Cache>,
    novel_cache: RefCell<novels::Cache>,
    left_catalog: RefCell<Option<books::CatalogPage>>,
    pub storyboards: Arc<StoryboardStore>,
    pub clip: Option<PathBuf>,
    pub sample: Cell<bool>,
    pub presence: crate::presence::DiscordPresence,
    pub power: crate::power::Power,
    pub failure: crate::playback_failure::State,
    pub rewatch: crate::rewatch::State,
    pub reminders: crate::reminders::Reminders,
    read_aloud: read_aloud::State,
    pub video_fit: Cell<akaru_player::VideoFit>,
    pub(crate) shelf: RefCell<Option<Rc<player::Shelf>>>,
    #[cfg(all(test, target_os = "linux"))]
    pub test_mpris_bus: RefCell<Option<zbus::Address>>,
    navigate: RefCell<Option<Navigate>>,
    pub notices: crate::notifications::Notifications,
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
        sample: bool,
    ) -> Rc<Self> {
        let ctx = Rc::new(Self {
            ui: ui.as_weak(),
            app,
            cards,
            library_covers: RefCell::default(),
            manga_cache: RefCell::default(),
            novel_cache: RefCell::default(),
            left_catalog: RefCell::default(),
            storyboards,
            clip,
            sample: Cell::new(sample),
            presence: crate::presence::DiscordPresence::new(runtime.clone()),
            power: crate::power::Power::new(&runtime, sample),
            failure: Default::default(),
            rewatch: Default::default(),
            reminders: Default::default(),
            read_aloud: Default::default(),
            video_fit: Cell::default(),
            shelf: RefCell::default(),
            runtime,
            #[cfg(all(test, target_os = "linux"))]
            test_mpris_bus: RefCell::default(),
            navigate: RefCell::new(None),
            notices: crate::notifications::Notifications::new(ui),
            reporters: RefCell::new(Vec::new()),
        });

        crate::notifications::Notifications::bind(&ctx, ui, !sample);
        crate::rewatch::bind(&ctx, ui);
        crate::mobile_data::bind(&ctx, ui);
        notice::bind(&ctx, ui);
        read_aloud::bind(&ctx, ui);
        downloads::live::bind(&ctx, ui);
        #[cfg(mobile)]
        if !sample {
            crate::motor::bind(ui, crate::mobile::tap);
            #[cfg(target_os = "ios")]
            follow_carried_downloads(&ctx);
            crate::reminders::bind(&ctx, ui, crate::mobile::reminders());
        }
        ctx
    }

    pub fn is_offline(&self) -> bool {
        self.sample.get() || self.app.is_offline_mode()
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

    pub fn replace(&self, page: Page) {
        self.command(Command::Replace(page));
    }

    pub fn back_or(&self, page: Page) {
        self.command(Command::BackOr(page));
    }

    pub fn play_again(&self) {
        self.command(Command::PlayAgain);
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
        self.notices.push(text, None, crate::NoticeTone::Info);
    }

    pub fn browse(self: &Rc<Self>, address: String, name: &'static str) {
        let ctx = self.clone();

        self.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&address)).await },
            move |opened| match opened {
                Ok(Ok(opened)) => {
                    if let Some(notice) = opened.notice(name) {
                        ctx.toast(&notice);
                    }
                }
                _ => ctx.toast("Couldn’t open the link. Try again."),
            },
        );
    }

    pub fn toast_success(&self, text: &str) {
        self.notices.push(text, None, crate::NoticeTone::Success);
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

#[cfg(target_os = "ios")]
fn follow_carried_downloads(ctx: &Rc<Context>) {
    let weak = Rc::downgrade(ctx);
    let mut carried = crate::mobile::downloads_carried();

    let _follows = slint::spawn_local(async move {
        while carried.changed().await.is_ok() {
            let Some(ctx) = weak.upgrade() else { return };

            ctx.power.downloads_carried(*carried.borrow_and_update());
        }
    });
}

pub fn logical_width(ui: &AppWindow) -> f32 {
    let window = ui.window();

    window.size().width as f32 / window.scale_factor()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Pulled {
        focus: RefCell<PageFocus>,
        scroll: f32,
    }

    impl Pulled {
        fn at(scroll: f32) -> Self {
            Self {
                focus: RefCell::new(PageFocus::bare(crate::focus::section(1))),
                scroll,
            }
        }
    }

    impl Controller for Pulled {
        fn focus(&self) -> &RefCell<PageFocus> {
            &self.focus
        }

        fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
            false
        }

        fn scroll(&self) -> f32 {
            self.scroll
        }
    }

    #[test]
    fn a_page_pulled_down_past_its_top_is_kept_at_its_top() {
        assert_eq!(Pulled::at(185.0).save().scroll, 0.0);
        assert_eq!(Pulled::at(0.0).save().scroll, 0.0);
        assert_eq!(Pulled::at(-640.0).save().scroll, -640.0);
    }
}
