use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use akaru_app::{
    AniListId, AniListKind, App, Card, CatalogError, CollectionView, ConnectionStatus, HomeView,
    LibraryId, MediaError, SearchTitleError, ServerId, ServerItemId, ServerLibrary,
    ServerTitleView, TitleKey, TitleView,
};
use akaru_focus::{Direction, Focus, Intent, Target};
use slint::{ComponentHandle, Image};

use crate::{
    AppWindow, FieldFocus, FocusState, HomeData, HoverCard, Ids, NavState, Navigation,
    NavigationEdge, ProfilesData, SearchData, SettingsPanel, ShellLayout, SpotlightData,
    artwork::Kind,
    focus::{self, Chrome},
    keys::Pressed,
    navigation::{History, Page, PlayRequest, SYNTHETIC_SERVER, StreamTarget},
    navigation_look::{self, Links},
    pages::{
        Command, Context, Controller, Saved,
        accounts::AccountsController,
        autodl::{AutoDownloaderController, bind_auto_downloads},
        book_reader::BookReader,
        books::BooksController,
        downloads::{DownloadsController, badge::DownloadsBadge},
        extensions::{ExtensionsBadge, ExtensionsController},
        home::HomeController,
        libraries::{LibrariesController, Shelf},
        library::{LibraryController, Source as LibrarySource},
        link::LinkUi,
        live_tv::LiveTvController,
        manga::MangaController,
        manga_reader::MangaReader,
        match_inbox::MatchInboxController,
        metadata::MetadataUi,
        music::{MusicController, MusicPlayback},
        my_lists::MyListsController,
        novels::NovelsController,
        onboarding::OnboardingController,
        player::{PlayerController, PlayerHost, Surface},
        plex_discover::PlexDiscoverUi,
        profiles::ProfilePickerController,
        schedule::ScheduleController,
        search::SearchController,
        seerr::SeerrUi,
        settings::{SettingsController, SettingsHub},
        sign_in::SignInController,
        spotlight::Spotlight,
        stats::StatsController,
        title::{TitleController, capitalized},
    },
    playback::{self, PlayError, Prepared},
    profiles::Profiles,
    shell::Shell,
    shortcuts::GlobalAction,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Video {
    Live,
    Still,
    #[cfg(test)]
    Headless,
}

#[derive(Clone, Debug, Default)]
struct BrowsePosition {
    rails: std::collections::HashMap<(i32, i32), f32>,
    focus: Option<Focus>,
    y: f32,
    slide: i32,
}

#[derive(Clone, Debug, Default)]
struct Checkpoint {
    season: Option<TitleKey>,
    page: Saved,
    visible: bool,
    tab: i32,
    position: BrowsePosition,
    providers: std::collections::HashMap<i32, BrowsePosition>,
}

type RouteHistory = History<Rc<Checkpoint>>;

impl Checkpoint {
    fn switch_provider(&mut self, next: i32) {
        let target = self.providers.remove(&next).unwrap_or_default();

        self.providers
            .insert(self.tab, std::mem::replace(&mut self.position, target));
        self.tab = next;
    }
}

#[cfg(test)]
#[test]
fn history_restores_distinct_discover_providers_and_rail_offsets() {
    let mut history = RouteHistory::new(Page::Discover);
    let mut state = Checkpoint::default();

    state.position.y = -720.0;
    state.position.slide = 2;
    state.position.rails.insert((1, 2), -418.0);
    state.switch_provider(4);

    assert!(state.position.rails.is_empty());

    state.position.y = -210.0;

    let saved = Rc::new(state);

    history.push(Page::Home, saved.clone());

    let mut pending = history.clone();

    let snapshot = pending.back(Rc::default()).unwrap();

    assert!(Rc::ptr_eq(&snapshot, &saved));

    let mut restored = Rc::unwrap_or_clone(snapshot);

    assert_eq!(restored.tab, 4);
    assert_eq!(restored.position.y, -210.0);

    restored.switch_provider(0);

    assert_eq!(restored.position.y, -720.0);
    assert_eq!(restored.position.slide, 2);
    assert_eq!(restored.position.rails[&(1, 2)], -418.0);
    assert_eq!(history.back(Rc::default()).unwrap().tab, 4);

    restored.switch_provider(4);

    assert_eq!(restored.position.y, -210.0);
}

pub struct Router {
    browse: RefCell<Checkpoint>,
    ctx: Rc<Context>,
    discover: Rc<Shell>,
    history: RefCell<RouteHistory>,
    active: RefCell<Option<Rc<dyn Controller>>>,
    host: RefCell<Option<Rc<PlayerHost>>>,
    video: Video,
    chrome: Chrome,
    on_discover: Cell<bool>,
    me: std::rc::Weak<Self>,
    pending: RefCell<Option<tokio::task::AbortHandle>>,
    generation: Cell<u64>,
    source_destination: RefCell<Option<(Page, Option<StreamTarget>)>>,
    profiles: Rc<Profiles>,
    extensions_badge: ExtensionsBadge,
    downloads_badge: DownloadsBadge,
    visits: Cell<i32>,
    music: Rc<MusicPlayback>,
    settings: Rc<SettingsHub>,
    spotlight: Rc<Spotlight>,
    seerr: Rc<SeerrUi>,
    plex_discover: Rc<PlexDiscoverUi>,
    metadata: Rc<MetadataUi>,
    link: Rc<LinkUi>,
}

#[derive(Debug, thiserror::Error)]
enum PageError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Play(#[from] PlayError),
    #[error("there are no connected media servers")]
    NoServer,
    #[error(transparent)]
    Profile(#[from] akaru_app::ProfileError),
    #[error("this library does not exist")]
    NoLibrary,
    #[error("this title is not in the catalog")]
    NoTitle,
    #[error(transparent)]
    SearchTitle(#[from] SearchTitleError),
}

enum Content {
    Immediate,
    Home(Box<HomeView>),
    Libraries(Vec<ServerLibrary>),
    Library(ServerLibrary, CollectionView),
    Title(Box<ServerTitleView>),
    Player(Prepared),
}

fn more_keys(ui: &AppWindow) -> Vec<i32> {
    (navigation_look::in_use(ui).menu)(&Links::read(ui))
}

fn open_more(ui: &AppWindow) {
    let nav = ui.global::<NavState>();
    let keys = more_keys(ui);
    let entry = if ui.global::<ShellLayout>().get_edge() == NavigationEdge::Bottom {
        keys.last()
    } else {
        keys.first()
    };
    if let Some(key) = entry {
        nav.set_more_focus(*key);
        nav.set_more_open(true);
    }
}

fn more_key(ui: &AppWindow, intent: Option<Intent>) -> Option<i32> {
    let nav = ui.global::<NavState>();
    let keys = more_keys(ui);

    let index = keys.iter().position(|&key| key == nav.get_more_focus());
    let covers_the_window = ui.global::<Navigation>().get_own_menu();
    let bottom = ui.global::<ShellLayout>().get_edge() == NavigationEdge::Bottom;

    match intent {
        Some(Intent::Activate) => {
            if let Some(index) = index {
                nav.set_more_open(false);
                return Some(keys[index]);
            }
            open_more(ui);
        }
        Some(Intent::Move(Direction::Up | Direction::Down)) => {
            let down = intent == Some(Intent::Move(Direction::Down));
            let next = match index {
                None if down => Some(0),
                None => keys.len().checked_sub(1),
                Some(i) if down => Some(i + 1),
                Some(i) => i.checked_sub(1),
            };
            if let Some(key) = next.and_then(|index| keys.get(index)) {
                nav.set_more_focus(*key);
            } else if down == bottom && !covers_the_window {
                nav.set_more_open(false);
            }
        }
        Some(Intent::Move(direction)) if covers_the_window => {
            let aside_from = ui.global::<Navigation>().get_aside_from();
            let next = index
                .and_then(|index| navigation_look::beside(&keys, index, aside_from, direction));

            if let Some(next) = next {
                nav.set_more_focus(keys[next]);
            }
        }
        Some(Intent::Move(_) | Intent::Back | Intent::Dismiss | Intent::Menu) => {
            nav.set_more_open(false)
        }
        None => {}
    }
    None
}

impl Router {
    pub fn new(ctx: Rc<Context>, ui: &AppWindow, discover: Rc<Shell>, video: Video) -> Rc<Self> {
        let seerr = SeerrUi::new(ctx.clone(), Rc::downgrade(&discover));

        seerr.bind(ui);

        let router = Rc::new_cyclic(|me| Self {
            ctx: ctx.clone(),
            discover: discover.clone(),
            browse: RefCell::default(),
            history: RefCell::new(History::new(Page::Home)),
            active: RefCell::new(None),
            host: RefCell::new(None),
            video,
            chrome: Chrome::read(ui),
            on_discover: Cell::new(false),
            me: me.clone(),
            pending: RefCell::new(None),
            generation: Cell::new(0),
            source_destination: RefCell::default(),
            profiles: Profiles::connect(&ctx, ui),
            extensions_badge: ExtensionsBadge::default(),
            downloads_badge: DownloadsBadge::default(),
            visits: Cell::new(0),
            music: MusicPlayback::new(&ctx, ui),
            settings: SettingsHub::new(&ctx, ui),
            spotlight: Spotlight::new(&ctx, ui),
            seerr,
            plex_discover: PlexDiscoverUi::new(&ctx, ui, Rc::downgrade(&discover)),
            metadata: MetadataUi::new(&ctx, ui),
            link: LinkUi::new(&ctx, ui, me.clone()),
        });

        bind_auto_downloads(&ctx, ui);

        let weak = Rc::downgrade(&router);

        ctx.set_navigator(move |command| {
            if let Some(router) = weak.upgrade() {
                match command {
                    Command::Sources(page) => {
                        router.open(page.clone());
                        if router.loading() {
                            *router.source_destination.borrow_mut() = Some((page, None));
                        } else if router.history.borrow().current() == &page
                            && let Some(ui) = router.ctx.ui.upgrade()
                        {
                            ui.global::<crate::TitleData>().invoke_play_from(-1);
                        }
                    }
                    Command::StreamSources(target) => router.stream_sources(target),
                    Command::Open(page) => router.open(page),
                    Command::Back => {
                        router.back();
                    }
                    Command::BackOr(page) => {
                        if !router.back() {
                            router.open(page);
                        }
                    }
                    Command::Reset(page) => router.reset(page),
                    Command::Replace(page) => router.start(page),
                    Command::Reload => router.reload(),
                    Command::ToggleSpoilers => {
                        if let Some(ui) = router.ctx.ui.upgrade() {
                            router.settings.toggle_spoilers(&ui);
                        }
                    }
                    #[cfg(target_os = "linux")]
                    Command::StopPlayback => {
                        if matches!(router.current(), Page::Player(_)) {
                            router.leave();
                            if !router.back() {
                                router.start(Page::Home);
                            }
                        }
                    }
                }
            }
        });

        let artwork_router = Rc::downgrade(&router);

        ctx.cards.artwork.set_sink(move |url, image| {
            if let Some(router) = artwork_router.upgrade() {
                router.artwork(url, image);
            }
        });

        router.connect(ui);
        router
    }

    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner == 0 {
            self.ctx.cards.key(id).map(Page::title).or_else(|| {
                if !self.on_discover.get() || id <= 0 {
                    return None;
                }

                let kind = self.discover.title_kind(id)?;
                let key = AniListId::new(id as u32);
                Some(match kind {
                    AniListKind::Anime => Page::Title(TitleKey::AniList(key)),
                    AniListKind::Manga => Page::MangaTitle(key),
                })
            })
        } else {
            self.active
                .borrow()
                .as_ref()
                .and_then(|c| c.card_destination(owner, id))
        }
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let weak = Rc::downgrade(self);

        ui.global::<crate::PlaybackFailure>().on_dismiss(move || {
            if let Some(router) = weak.upgrade() {
                router.ctx.failure.clear(&router.ctx);
            }
        });

        let weak = Rc::downgrade(self);

        ui.global::<crate::PlaybackFailure>().on_retry(move || {
            let Some(router) = weak.upgrade() else { return };

            if let Some(target) = router.ctx.failure.take_stream() {
                router.ctx.failure.clear(&router.ctx);
                router.stream_sources(target);
                return;
            }

            let offer = router.ctx.failure.take(&router.ctx);

            router.ctx.failure.clear(&router.ctx);

            let Some(offer) = offer else {
                router
                    .ctx
                    .toast("Reopen the title to refresh the available copies.");
                return;
            };
            let page = Page::Player(PlayRequest::AnotherEdition(offer));
            if matches!(router.current(), Page::Player(_)) {
                let mut history = router.history.borrow().clone();

                history.replace(page);
                router.navigate(history, None);
            } else {
                router.open(page);
            }
        });

        let weak = Rc::downgrade(self);

        ui.global::<crate::TitleMenu>()
            .on_hidden(move |owner, id, title, _| {
                weak.upgrade().is_some_and(|router| {
                    router.metadata.hidden(owner, id, title.as_str(), || {
                        router.card_destination(owner, id)
                    })
                })
            });

        let weak = Rc::downgrade(self);

        ui.global::<crate::TitleMenu>().set_quick_enabled(true);
        ui.global::<crate::TitleMenu>()
            .on_quick(move |owner, id, title, x, y| {
                let Some(router) = weak.upgrade() else { return };
                let destination = router.card_destination(owner, id);

                router
                    .metadata
                    .quick(owner, id, title.as_str(), (x, y), destination);
            });

        let artwork = Rc::downgrade(&self.ctx.cards.artwork);
        let hover_ui = ui.as_weak();

        ui.global::<HoverCard>().on_load_banner(move |url| {
            let Some(artwork) = artwork.upgrade() else {
                return;
            };

            match artwork.get(&url) {
                Some(image) => {
                    if let Some(ui) = hover_ui.upgrade() {
                        show_hover_art(&ui, &url, &image);
                    }
                }
                None => artwork.request(&url, Kind::Banner),
            }
        });

        let weak = Rc::downgrade(self);

        ui.on_key(move |text, repeat, shift, control, alt, meta| {
            let Some(router) = weak.upgrade() else {
                return false;
            };
            let pressed = Pressed {
                text: text.to_string(),
                repeat,
                modifiers: akaru_player::keymap::Modifiers {
                    shift,
                    control,
                    alt,
                    meta,
                },
            };

            router.key(&pressed)
        });

        let weak = Rc::downgrade(self);

        ui.on_spotlight_shortcut(move |text, repeat, shift, control, alt, meta| {
            let Some(router) = weak.upgrade() else {
                return false;
            };
            let Some(ui) = router.ctx.ui.upgrade() else {
                return false;
            };
            let pressed = Pressed {
                text: text.to_string(),
                repeat,
                modifiers: akaru_player::keymap::Modifiers {
                    shift,
                    control,
                    alt,
                    meta,
                },
            };

            let global = router.settings.global(&pressed);
            let open = ui.global::<SpotlightData>().get_open();

            router.handle_spotlight_shortcut(&ui, &pressed, global, open)
        });

        let weak = Rc::downgrade(self);

        ui.on_navigate(move |key| {
            if let Some(router) = weak.upgrade() {
                router.rail(key);
            }
        });

        let weak = Rc::downgrade(self);

        ui.on_navigation_changed(move || {
            if let Some(router) = weak.upgrade()
                && let Some(ui) = router.ctx.ui.upgrade()
            {
                if router.on_discover.get() {
                    router.discover.refresh_navigation(&ui);
                } else if let Some(controller) = router.active.borrow().as_ref() {
                    controller.focus().borrow_mut().refresh_chrome(&ui);
                }
            }
        });

        let weak = Rc::downgrade(self);

        ui.global::<crate::BrowseMemory>()
            .on_recall(move |section, row| {
                weak.upgrade()
                    .and_then(|r| {
                        r.browse
                            .borrow()
                            .position
                            .rails
                            .get(&(section, row))
                            .copied()
                    })
                    .unwrap_or_default()
            });

        let weak = Rc::downgrade(self);

        ui.global::<crate::BrowseMemory>()
            .on_remember(move |section, row, x| {
                if let Some(r) = weak.upgrade() {
                    r.browse
                        .borrow_mut()
                        .position
                        .rails
                        .insert((section, row), x);
                }
            });

        let weak = Rc::downgrade(self);

        ui.on_tab_selected(move |index| {
            if let Some(router) = weak.upgrade()
                && let Some(ui) = router.ctx.ui.upgrade()
            {
                if index < 0 || index == ui.get_tab() {
                    return;
                }

                let mut checkpoint = router.save();

                checkpoint.switch_provider(index);
                router.install_position(&ui, checkpoint, true);
                match index {
                    1 | 2 => {
                        ui.set_tab(index);
                        router.discover.refresh_discover();
                        router.discover.warm_discover_tab();
                    }
                    0 => {
                        ui.set_tab(0);
                        router.discover.refresh_discover();
                    }
                    other if other >= 0 => {
                        ui.set_tab(other);
                        router.discover.refresh_discover();
                        router.plex_discover.selected(other);
                    }
                    _ => {}
                }
                router.restore_provider(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        ui.on_open_title(move |id| {
            if let Some(router) = weak.upgrade() {
                router.open_title(id);
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn open_prepared(&self, request: PlayRequest, prepared: Prepared) {
        let page = Page::Player(request);
        let mut history = self.history.borrow().clone();

        history.push(page.clone(), Rc::new(self.save()));
        self.finish_navigation(history, None, page, Content::Player(prepared));
    }

    #[cfg(test)]
    pub(crate) fn context(&self) -> &Context {
        &self.ctx
    }

    pub fn current(&self) -> Page {
        self.history.borrow().current().clone()
    }

    pub fn start(&self, page: Page) {
        let mut history = self.history.borrow().clone();

        history.replace(page);
        self.navigate(history, None);
    }

    fn stream_sources(&self, target: StreamTarget) {
        if self.loading() || self.ctx.offline.get() || !target.available(&self.ctx.app) {
            return;
        }

        let page = Page::Title(TitleKey::AniList(target.title));
        let mut history = self.history.borrow().clone();

        if history.current() != &page {
            if !matches!(
                history.current(),
                Page::Player(PlayRequest::Streaming { episode, .. })
                    if episode.title_key == TitleKey::AniList(target.title)
            ) {
                return;
            }

            let saved = history
                .return_to_title(page.clone())
                .map(Rc::unwrap_or_clone);

            self.navigate(history, saved);
            if self.loading() {
                self.source_destination.replace(Some((page, Some(target))));
                return;
            }
        }
        if self.history.borrow().current() == &page {
            self.reveal_stream_sources(target);
        }
    }

    fn reveal_stream_sources(&self, target: StreamTarget) {
        if !self.ctx.offline.get()
            && target.available(&self.ctx.app)
            && !self
                .active
                .borrow()
                .as_ref()
                .is_some_and(|controller| controller.stream_sources(&target.episode, target.source))
        {
            self.ctx
                .toast("That episode is no longer available on this title.");
        }
    }

    fn shows(&self, page: &Page) -> bool {
        self.history.borrow().current() == page
            && self.active.borrow().is_some()
            && self.pending.borrow().is_none()
    }

    pub fn open(&self, page: Page) {
        if self.shows(&page) {
            return;
        }

        let mut history = self.history.borrow().clone();

        self.checkpoint_search(&mut history);
        history.push(page, Rc::new(self.save()));
        self.navigate(history, None);
    }

    pub fn open_desktop_route(self: &Rc<Self>, mut route: akaru_app::Route) {
        let reference = match &route {
            akaru_app::Route::Open { profile } => profile.clone(),
            akaru_app::Route::Play { link } => link.profile.clone(),
            _ => None,
        };
        let Some(reference) = reference else {
            self.show_desktop_page(route, false);
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                let profiles = app.list_profiles().await?;
                let Some(profile) = akaru_app::resolve_link_profile(&profiles, &reference) else {
                    return Ok(None);
                };
                let active = app
                    .active_profile()
                    .is_some_and(|active| active.id == profile.id);

                if !active {
                    app.switch_profile(profile.id.clone(), None).await?;
                }

                Ok::<_, akaru_app::ProfileError>(Some((profile.id.clone(), !active)))
            },
            move |result| {
                let Some(router) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(Some((profile, switched))) => {
                        if let akaru_app::Route::Play { link } = &mut route {
                            link.profile = Some(profile.to_string());
                        }

                        router.show_desktop_page(route, switched);
                    }
                    Ok(None) => router
                        .ctx
                        .toast("That link is for a profile that is not on this device."),
                    Err(akaru_app::ProfileError::PinRequired(_)) => {
                        router.open(Page::Profiles);
                        router
                            .ctx
                            .toast("Open that profile first, then use the link again.");
                    }
                    Err(error) => router.ctx.toast(&error.to_string()),
                }
            },
        );
    }

    fn show_desktop_page(&self, route: akaru_app::Route, switched: bool) {
        match Page::from_route(route) {
            Ok(page) if switched => self.reset(page),
            Ok(page) => self.open(page),
            Err(error) => self.ctx.toast(&error.to_string()),
        }
    }

    pub fn reset(&self, page: Page) {
        self.navigate(History::new(page), None);
    }

    pub fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<NavState>().get_more_open()
        {
            ui.global::<NavState>().set_more_open(false);
            self.focus_bar(&ui, ui.global::<Ids>().get_more());
            return true;
        }

        if self.pending.borrow().is_some() {
            self.cancel_navigation();
            return true;
        }

        let mut history = self.history.borrow().clone();

        self.checkpoint_search(&mut history);
        if let Some(saved) = history.back(Rc::new(self.save())) {
            self.navigate(history, Some(Rc::unwrap_or_clone(saved)));
            return true;
        }

        false
    }

    fn forward(&self) -> bool {
        let mut history = self.history.borrow().clone();

        self.checkpoint_search(&mut history);
        if let Some(saved) = history.forward(Rc::new(self.save())) {
            self.navigate(history, Some(Rc::unwrap_or_clone(saved)));
            return true;
        }

        false
    }

    fn checkpoint_search(&self, history: &mut RouteHistory) {
        if let Some(ui) = self.ctx.ui.upgrade()
            && let Some(page) = self
                .active
                .borrow()
                .as_ref()
                .and_then(|controller| controller.current_page(&ui))
        {
            history.replace(page);
        }
    }

    fn reload(&self) {
        if self.loading() || matches!(self.current(), Page::Player(PlayRequest::Streaming { .. })) {
            return;
        }

        if self.current() == Page::Discover {
            if let Some(ui) = self.ctx.ui.upgrade() {
                let tab = ui.get_tab();
                let plex = ui.global::<crate::PlexDiscoverData>();
                let seerr = ui.global::<crate::SeerrData>();
                if tab >= 0 && tab == plex.get_tab_index() {
                    plex.invoke_refresh();
                } else if tab >= 0 && tab == seerr.get_discover_tab() {
                    self.seerr.load_rails();
                } else if self.ctx.offline.get() {
                    self.discover
                        .set_notice(crate::pages::notice::offline("Discover"));
                } else {
                    self.discover.load_discover(
                        &self.ctx.runtime,
                        crate::loader::Source::AniList,
                        true,
                    );
                }
            }
            return;
        }

        let mut history = self.history.borrow().clone();

        self.checkpoint_search(&mut history);
        self.navigate(history, Some(self.save()));
    }

    pub fn loading(&self) -> bool {
        self.pending.borrow().is_some()
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn set_test_mpris_bus(&self, address: zbus::Address) {
        self.ctx.test_mpris_bus.replace(Some(address));
    }

    fn cancel_navigation(&self) {
        self.source_destination.borrow_mut().take();
        if let Some(task) = self.pending.borrow_mut().take() {
            task.abort();
        }

        self.generation.set(self.generation.get() + 1);
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.set_route_loading(false);
        }
    }

    fn navigate(&self, mut history: RouteHistory, mut saved: Option<Checkpoint>) {
        self.ctx.failure.clear(&self.ctx);
        self.cancel_navigation();

        if matches!(
            history.current(),
            Page::LiveTv(_) | Page::Player(PlayRequest::Live(_))
        ) && !self.ctx.app.live_tv_enabled()
        {
            history.replace(Page::Settings(akaru_app::SettingsTab::LiveTv));
            saved = None;
        }

        let page = history.current().clone();
        let preview = match &page {
            Page::Title(TitleKey::AniList(id)) => self
                .active
                .borrow()
                .as_ref()
                .and_then(|controller| controller.title_preview(*id))
                .map(|card| (card, String::new()))
                .or_else(|| {
                    i32::try_from(id.get())
                        .ok()
                        .and_then(|id| self.discover.title_for_id(id))
                        .filter(|(_, kind)| *kind == AniListKind::Anime)
                        .map(|(title, _)| anilist_preview(title, *id))
                }),
            _ => None,
        };

        let requires_load = match &page {
            Page::Home | Page::Libraries => !self.ctx.offline.get(),
            Page::Library { server, .. } => server.as_str() != SYNTHETIC_SERVER,
            Page::Title(_) => preview.is_some() || !self.ctx.offline.get(),
            Page::FirstLibrary(_) | Page::ServerTitle(_) | Page::Player(_) => true,
            _ => false,
        };

        if !requires_load {
            self.finish_navigation(history, saved, page, Content::Immediate);
            return;
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.set_route_loading(true);
        }

        let generation = self.generation.get();
        let weak = self.me.clone();
        let app = self.ctx.app.clone();
        let clip = self.ctx.clip.clone();
        let first = self.active.borrow().is_none() && !self.on_discover.get();
        let requested_page = page.clone();
        let playback_owner = matches!(page, Page::Player(_))
            .then(|| app.tracking().ok())
            .flatten();

        let task = self.ctx.spawn(
            async move { load(&app, page, clip, first, preview).await },
            move |result| {
                let Some(router) = weak
                    .upgrade()
                    .filter(|router| router.generation.get() == generation)
                else {
                    return;
                };

                router.pending.borrow_mut().take();
                if let Some(ui) = router.ctx.ui.upgrade() {
                    ui.set_route_loading(false);
                }

                match result {
                    Ok((page, content)) => router.finish_navigation(history, saved, page, content),
                    Err(error) => {
                        router.link.route_failed(&requested_page);
                        if let (Page::Player(request), PageError::Play(problem)) =
                            (&requested_page, &error)
                        {
                            if let Some(owner) = playback_owner
                                && !router
                                    .ctx
                                    .app
                                    .tracking()
                                    .is_ok_and(|p| std::sync::Arc::ptr_eq(&p, &owner))
                            {
                                return;
                            }
                            if first {
                                router.finish_navigation(
                                    history,
                                    saved,
                                    Page::Home,
                                    Content::Immediate,
                                );
                            }
                            crate::playback_failure::preparation(&router.ctx, request, problem);
                            return;
                        }

                        if first {
                            router.finish_navigation(
                                history,
                                saved,
                                Page::Home,
                                Content::Immediate,
                            );

                            if let Some(ui) = router.ctx.ui.upgrade() {
                                ui.global::<HomeData>()
                                    .set_status(capitalized(&error.to_string()).into());
                            }
                        } else {
                            router.ctx.toast(&capitalized(&error.to_string()));
                        }
                    }
                }
            },
        );

        *self.pending.borrow_mut() = Some(task);
    }

    fn finish_navigation(
        &self,
        mut history: RouteHistory,
        saved: Option<Checkpoint>,
        page: Page,
        content: Content,
    ) {
        self.ctx.cards.artwork.prefer_new_requests();
        if *history.current() != page {
            history.replace(page.clone());
        }
        if self.show(&page, saved, content) {
            self.link.route_changed(&self.current(), &page);
            *self.history.borrow_mut() = history;
        }
    }

    fn install_position(&self, ui: &AppWindow, state: Checkpoint, discover: bool) {
        let tab = state.tab;

        *self.browse.borrow_mut() = state;
        if discover {
            ui.set_tab(tab);
        }

        let memory = ui.global::<crate::BrowseMemory>();

        memory.set_revision(memory.get_revision().wrapping_add(1));
    }

    fn restore_provider(&self, ui: &AppWindow) {
        let (focus, slide, y) = {
            let state = self.browse.borrow();
            (state.position.focus, state.position.slide, state.position.y)
        };

        if let Some(focus) = focus {
            self.discover.restore_browse_focus(ui, focus);
        }
        self.discover.restore_slide(ui, slide);
        ui.global::<crate::BrowseMemory>().set_discover_y(y);
    }

    fn save(&self) -> Checkpoint {
        let mut state = self.browse.borrow().clone();

        if let Some(ui) = self.ctx.ui.upgrade() {
            state.visible = ui.global::<FocusState>().get_visible();
            if self.on_discover.get() {
                state.tab = ui.get_tab();
                state.position.focus = self.discover.browse_focus();
                state.position.slide = ui.get_slide_index();
                state.position.y = ui.global::<crate::BrowseMemory>().get_discover_y();
            }
        }
        if let Some(controller) = self.active.borrow().as_ref() {
            state.page = controller.save();
            state.season = controller.current_season();
        }
        state
    }

    fn focus_bar(&self, ui: &AppWindow, key: i32) {
        let target = Target::item(self.chrome.rail, self.chrome.rail_row, focus::key_of(key));

        if self.on_discover.get() {
            self.discover.focus_on(ui, target);
        } else if let Some(controller) = self.active.borrow().as_ref() {
            let mut graph = controller.focus().borrow_mut();

            graph.focus_on(target);
            graph.sync(ui);
        }
    }

    fn rail(&self, key: i32) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let ids = ui.global::<Ids>();

            if key == ids.get_more() {
                open_more(&ui);
                return;
            }
            if key == ids.get_avatar() {
                let profiles = ui.global::<ProfilesData>();

                profiles.set_menu_open(!profiles.get_menu_open());
                return;
            }
        }
        if key == crate::navigation::RAIL_REFRESH {
            self.reload();
            return;
        }
        if key == crate::navigation::RAIL_SEARCH {
            if let Some(ui) = self.ctx.ui.upgrade() {
                self.spotlight.toggle(&ui, self.current(), false);
            }
            return;
        }
        if key == crate::notifications::RAIL_NOTICES {
            self.ctx.notices.toggle();
            return;
        }
        if key == crate::navigation::RAIL_LINK {
            self.link.open();
            return;
        }

        match Page::from_rail(key) {
            Ok(page) if self.shows(&page) || (self.on_discover.get() && self.current() == page) => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    ui.global::<crate::PagePlace>().invoke_return_to_top();
                }
            }
            Ok(page) => self.open(page),
            Err(reason) => self.ctx.toast(&capitalized(&reason.to_string())),
        }
    }

    fn open_title(&self, id: i32) {
        if self.on_discover.get()
            && let Some(kind) = self.discover.title_kind(id)
            && let Ok(id) = u32::try_from(id)
            && id > 0
        {
            let id = AniListId::new(id);

            self.open(match kind {
                AniListKind::Anime => Page::Title(TitleKey::AniList(id)),
                AniListKind::Manga => Page::MangaTitle(id),
            });
            return;
        }
        match self.ctx.cards.key(id) {
            Some(key) => self.open(Page::title(key)),
            None => self
                .ctx
                .toast("This title is no longer available. Try refreshing the page."),
        }
    }

    fn controller(
        &self,
        ui: &AppWindow,
        page: &Page,
        content: Content,
        season: Option<&TitleKey>,
    ) -> Result<Option<Rc<dyn Controller>>, String> {
        let controller: Rc<dyn Controller> = match (page, content) {
            (_, Content::Home(view)) => HomeController::open(&self.ctx, ui, *view, &self.discover),
            (_, Content::Libraries(libraries)) => {
                LibrariesController::open(&self.ctx, ui, Some(libraries))
            }
            (_, Content::Library(library, collection)) => LibraryController::open(
                &self.ctx,
                ui,
                LibrarySource::Server(library),
                Some(collection),
            ),
            (_, Content::Title(view)) => TitleController::open(
                &self.ctx,
                ui,
                view.title,
                view.seasons.snapshot().iter().cloned().collect(),
                season,
            ),
            (_, Content::Player(prepared)) => {
                let surface = match self.video {
                    Video::Still => Surface::Still,
                    #[cfg(test)]
                    Video::Headless => Surface::Headless,
                    Video::Live if prepared.trailer.is_some() => Surface::Live(
                        PlayerHost::start(ui).map_err(|error| capitalized(&error.to_string()))?,
                    ),
                    Video::Live => Surface::Live(self.player_host(ui)?),
                };

                PlayerController::open(&self.ctx, ui, prepared, surface)
                    .map_err(|error| capitalized(&error.to_string()))?
            }
            (Page::Discover, _) => return Ok(None),
            (Page::Home, _) => {
                let view = if self.ctx.offline.get() {
                    self.ctx.app.home()
                } else {
                    let mut view = self.ctx.app.home();

                    view.rails.clear();
                    view
                };

                HomeController::open(&self.ctx, ui, view, &self.discover)
            }
            (Page::Libraries, _) => LibrariesController::open(&self.ctx, ui, None),
            (Page::Library { library, .. }, _) => {
                let shelf =
                    Shelf::find(library.as_str()).ok_or(PageError::NoLibrary.to_string())?;

                LibraryController::open(&self.ctx, ui, LibrarySource::Offline(shelf), None)
            }
            (Page::Title(key), _) => {
                let view: TitleView = self
                    .ctx
                    .app
                    .title(key)
                    .ok_or(PageError::NoTitle.to_string())?;

                TitleController::open(&self.ctx, ui, view, Vec::new(), None)
            }
            (Page::MatchInbox(tab), _) => MatchInboxController::open(&self.ctx, ui, *tab),
            (Page::SignIn, _) => SignInController::open(&self.ctx, ui),
            (Page::Profiles, _) => ProfilePickerController::open(&self.ctx, ui, &self.profiles),
            (Page::Onboarding, _) => {
                OnboardingController::open(&self.ctx, ui, self.profiles.clone())
            }
            (Page::Accounts, _) => {
                AccountsController::open(&self.ctx, ui).map_err(|error| error.to_string())?
            }
            (Page::Manga, _) => {
                MangaController::open(&self.ctx, ui, None).map_err(|error| error.to_string())?
            }
            (Page::MangaTitle(id), _) => MangaController::open(&self.ctx, ui, Some(*id))
                .map_err(|error| error.to_string())?,
            (Page::MangaReader(request), _) => MangaReader::open(&self.ctx, ui, request.clone())
                .map_err(|error| error.to_string())?,
            (Page::Novels, _) => NovelsController::open(&self.ctx, ui, Default::default())
                .map_err(|error| error.to_string())?,
            (Page::Novel(request), _) => NovelsController::open(&self.ctx, ui, *request.clone())
                .map_err(|error| error.to_string())?,
            (Page::Books, _) => {
                BooksController::open(&self.ctx, ui).map_err(|error| error.to_string())?
            }
            (Page::BookReader(request), _) => BookReader::open(&self.ctx, ui, (**request).clone())
                .map_err(|error| error.to_string())?,
            (Page::MyLists(tab), _) => {
                MyListsController::open(&self.ctx, ui, *tab).map_err(|error| error.to_string())?
            }
            (Page::Stats, _) => StatsController::open(&self.ctx, ui),
            (Page::Schedule, _) => ScheduleController::open(&self.ctx, ui),
            (Page::LiveTv(tab), _) => LiveTvController::open(&self.ctx, ui, *tab),
            (Page::Downloads(tab), _) => DownloadsController::open(&self.ctx, ui, *tab),
            (Page::AutoDownloader(tab), _) => {
                AutoDownloaderController::open(&self.ctx, ui, *tab, None)
            }
            (Page::AutoDownloadRule(key, title, cover), _) => AutoDownloaderController::open(
                &self.ctx,
                ui,
                Default::default(),
                Some((key.clone(), title.clone(), cover.clone())),
            ),
            (Page::Extensions(tab), _) => ExtensionsController::open(&self.ctx, ui, *tab)
                .map_err(|error| error.to_string())?,
            (Page::Music, _) => MusicController::open(&self.ctx, ui, &self.music, None),
            (Page::MusicDetail { key, kind }, _) => {
                MusicController::open(&self.ctx, ui, &self.music, Some((key.clone(), *kind)))
            }
            (Page::Settings(tab), _) => {
                let panel =
                    crate::pages::settings::panel(*tab).ok_or(PageError::NoTitle.to_string())?;

                self.settings.show(ui, panel);

                if panel == SettingsPanel::Requests {
                    self.seerr.show_settings();
                }

                match panel {
                    SettingsPanel::Accounts => AccountsController::open(&self.ctx, ui)
                        .map_err(|error| error.to_string())?,
                    SettingsPanel::Servers => SignInController::open(&self.ctx, ui),
                    _ => SettingsController::open(ui, &self.settings),
                }
            }
            (
                Page::Search {
                    conditions,
                    advanced,
                },
                _,
            ) => SearchController::open(&self.ctx, ui, conditions, *advanced),
            (Page::InstalledExtension(id), _) => {
                ExtensionsController::open_installed(&self.ctx, ui, id)
                    .map_err(|error| error.to_string())?
            }
            _ => return Err(PageError::NoTitle.to_string()),
        };

        Ok(Some(controller))
    }

    fn player_host(&self, ui: &AppWindow) -> Result<Rc<PlayerHost>, String> {
        if let Some(host) = self.host.borrow().clone() {
            return Ok(host);
        }

        let host = PlayerHost::start(ui).map_err(|error| capitalized(&error.to_string()))?;

        *self.host.borrow_mut() = Some(host.clone());
        Ok(host)
    }

    pub fn host(&self) -> Option<Rc<PlayerHost>> {
        self.host.borrow().clone()
    }

    fn show(&self, page: &Page, saved: Option<Checkpoint>, content: Content) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let video = matches!(page, Page::Player(_));

        if video && !self.music.video(true) {
            self.music.video(matches!(self.current(), Page::Player(_)));
            self.ctx.toast("Could not pause music playback");
            return false;
        }

        self.settings.sync(&ui);
        self.spotlight.close();
        self.seerr.sync();
        self.plex_discover.sync();
        self.link.sync();
        self.metadata.sync();
        ui.global::<crate::TitleMenu>().set_open(false);

        let previous = self.active.borrow_mut().take();

        if let Some(previous) = &previous {
            previous.leave();
        }

        let season = saved.as_ref().and_then(|state| state.season.as_ref());
        let controller = match self.controller(&ui, page, content, season) {
            Ok(controller) => controller,
            Err(reason) => {
                self.ctx.toast(&reason);
                *self.active.borrow_mut() = previous;
                self.music.video(matches!(self.current(), Page::Player(_)));

                return false;
            }
        };

        drop(previous);
        if !video {
            self.music.video(false);
        }

        ui.global::<HoverCard>().set_open(false);
        ui.invoke_reclaim_keys();

        let page_state = saved.as_ref().map(|s| s.page);

        if let Some(s) = &saved {
            ui.global::<FocusState>().set_visible(s.visible);
        }

        let checkpoint = saved.unwrap_or_else(|| Checkpoint {
            tab: ui.get_tab(),
            ..Default::default()
        });

        self.install_position(&ui, checkpoint, controller.is_none());
        ui.set_page(page.kind());
        if page.is_another_item_like(&self.current()) {
            self.visits.set(self.visits.get().wrapping_add(1));
            ui.set_page_visit(self.visits.get());
        }
        if matches!(page, Page::Search { .. }) {
            let data = ui.global::<SearchData>();

            data.set_refocus(data.get_refocus() + 1);
        }
        self.extensions_badge.show(&self.ctx, &ui, page);
        self.downloads_badge.show(&self.ctx, &ui);

        let rail = page.rail_key();

        if rail >= 0 {
            ui.set_rail_current(rail);
        }

        self.on_discover.set(controller.is_none());
        self.discover.set_active(controller.is_none());

        match &controller {
            Some(controller) => {
                if let Some(saved) = page_state {
                    controller.restore(saved);
                }

                controller.focus().borrow().sync(&ui);
            }
            None => {
                self.discover.resume();
                self.plex_discover.selected(ui.get_tab());
                self.restore_provider(&ui);
            }
        }

        *self.active.borrow_mut() = controller;

        let menu = ui.global::<crate::TitleMenu>();

        menu.set_revision(menu.get_revision().wrapping_add(1));

        let destination = self.source_destination.borrow_mut().take();

        if let Some((expected, target)) = destination
            && &expected == page
        {
            if let Some(target) = target {
                self.reveal_stream_sources(target);
            } else {
                ui.global::<crate::TitleData>().invoke_play_from(-1);
            }
        }
        true
    }

    fn key(&self, pressed: &Pressed) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };

        let nav = ui.global::<NavState>();
        let state = ui.global::<FocusState>();
        let ids = ui.global::<Ids>();
        let intent = pressed.routed().intent;

        if nav.get_more_open() {
            if self.settings.global(pressed) == Some(GlobalAction::HistoryBack) {
                nav.set_more_open(false);
            } else if let Some(key) = more_key(&ui, intent) {
                self.rail(key);
                return true;
            }
            if !nav.get_more_open() {
                state.set_visible(true);
                self.focus_bar(&ui, ids.get_more());
            }
            return true;
        }

        if ui.global::<ProfilesData>().get_menu_open()
            && matches!(intent, Some(Intent::Back | Intent::Dismiss))
        {
            ui.global::<ProfilesData>().set_menu_open(false);
            state.set_visible(true);
            self.focus_bar(&ui, ids.get_avatar());
            return true;
        }

        if ui.get_chrome()
            && state.get_visible()
            && state.get_section() == ids.get_rail()
            && state.get_item() == ids.get_more()
            && intent == Some(Intent::Move(Chrome::read(&ui).to_content()))
        {
            open_more(&ui);
            return true;
        }

        let speech = ui.global::<crate::TtsData>();

        if speech.get_panel() != crate::TtsPanel::Closed {
            if !pressed.repeat
                && matches!(
                    pressed.routed().intent,
                    Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
                )
            {
                speech.invoke_dismiss();
            }
            return true;
        }

        if crate::rewatch::key(&ui, pressed) {
            return true;
        }

        let failure = ui.global::<crate::PlaybackFailure>();

        if failure.get_visible() {
            use akaru_focus::Intent;

            if !pressed.repeat {
                match pressed.routed().intent {
                    Some(Intent::Back | Intent::Dismiss) => failure.invoke_dismiss(),
                    Some(Intent::Activate)
                        if failure.get_choose_source() || !failure.get_alternative().is_empty() =>
                    {
                        failure.invoke_retry()
                    }
                    Some(Intent::Activate) => failure.invoke_dismiss(),
                    _ => {}
                }
            }
            return true;
        }

        let notices = ui.global::<crate::NoticeData>();
        let m = pressed.modifiers;

        if ui.get_chrome()
            && !pressed.repeat
            && m.alt
            && !m.control
            && !m.shift
            && !m.meta
            && pressed.text.eq_ignore_ascii_case("n")
        {
            self.ctx.notices.toggle();
            return true;
        }
        if notices.get_open()
            && matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss),
            )
        {
            return self.ctx.notices.close();
        }

        if ui.global::<crate::LinkData>().get_open() {
            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.link.close();
        }
        if ui.global::<crate::LinkData>().get_chat_open() && ui.global::<FieldFocus>().get_editing()
        {
            return false;
        }
        if self.metadata.open() {
            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.metadata.close();
        }

        let global = self.settings.global(pressed);
        let spotlight_open = ui.global::<SpotlightData>().get_open();

        if self.handle_spotlight_shortcut(&ui, pressed, global, spotlight_open) {
            return true;
        }

        if spotlight_open {
            return self.spotlight.key(&ui, pressed);
        }

        if let Some(handled) = self.music.key(pressed) {
            return handled;
        }

        if matches!(
            pressed.routed().intent,
            Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
        ) && self.seerr.close()
        {
            return true;
        }

        if let Some(controller) = self.active.borrow().clone()
            && matches!(self.current(), Page::Settings(_))
            && let Some(handled) = controller.key(&ui, pressed)
        {
            return handled;
        }

        let editing = ui.global::<FieldFocus>().get_editing();

        match self.settings.global(pressed) {
            Some(GlobalAction::HistoryBack) if !editing => return self.back(),
            Some(GlobalAction::HistoryForward) if !editing => return self.forward(),
            _ => {}
        }

        if self.on_discover.get() {
            if self.discover.handle_key(&pressed.text, pressed.repeat) {
                return true;
            }

            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.back();
        }

        let Some(controller) = self.active.borrow().clone() else {
            return false;
        };

        if let Some(handled) = controller.key(&ui, pressed) {
            return handled;
        }

        let step = controller.focus().borrow_mut().handle(&ui, pressed);
        let handled = match step {
            focus::Step::Handled => true,
            focus::Step::Activate(focus) => self.activate(&ui, &controller, focus),
            focus::Step::Back => controller.back() || self.back(),
            focus::Step::Menu | focus::Step::Unhandled => false,
        };

        if step != focus::Step::Unhandled {
            self.settle_field(&ui, &controller);
        }
        handled
    }

    fn advanced_search(&self, ui: &AppWindow, current: &Page) {
        if matches!(current, Page::Search { .. }) {
            let data = ui.global::<SearchData>();

            self.spotlight.close();
            data.invoke_advance(!data.get_advanced());
        } else {
            self.spotlight.close();
            self.open(Page::Search {
                conditions: Box::default(),
                advanced: true,
            });
        }
    }

    fn handle_spotlight_shortcut(
        &self,
        ui: &AppWindow,
        pressed: &Pressed,
        global: Option<GlobalAction>,
        open: bool,
    ) -> bool {
        let current = self.current();
        let editing = ui.global::<FieldFocus>().get_editing();
        let modified = pressed.modifiers.control || pressed.modifiers.alt || pressed.modifiers.meta;

        if (editing && !modified)
            || matches!(current, Page::Profiles | Page::Onboarding | Page::SignIn)
            || (matches!(current, Page::Settings(_))
                && ui.global::<crate::SettingsData>().get_recording() != "")
        {
            return false;
        }

        let search = match global {
            Some(GlobalAction::AdvancedSearch) if !matches!(current, Page::Player(_)) => {
                if !pressed.repeat {
                    self.advanced_search(ui, &current);
                }
                return true;
            }
            Some(GlobalAction::SpotlightSearch)
                if !open && matches!(current, Page::Search { .. }) =>
            {
                let data = ui.global::<SearchData>();

                data.set_refocus(data.get_refocus() + 1);
                return true;
            }
            Some(GlobalAction::Spotlight) => false,
            Some(GlobalAction::SpotlightAlternate) if !matches!(current, Page::Player(_)) => false,
            Some(GlobalAction::SpotlightSearch) if !matches!(current, Page::Player(_)) => true,
            _ => return false,
        };

        if !pressed.repeat && (!search || !open) {
            self.spotlight.toggle(ui, current, search);
        }

        true
    }

    fn settle_field(&self, ui: &AppWindow, controller: &Rc<dyn Controller>) {
        let editing = ui.global::<FieldFocus>().get_editing();
        let on_field = controller
            .focus()
            .borrow()
            .focus()
            .is_some_and(|focus| controller.field(focus))
            && ui.global::<FocusState>().get_visible();

        if editing && !on_field {
            ui.invoke_reclaim_keys();
        }
    }

    fn activate(&self, ui: &AppWindow, controller: &Rc<dyn Controller>, focus: Focus) -> bool {
        if focus.section == self.chrome.rail {
            self.rail(focus::item_value(focus));
            return true;
        }

        controller.activate(ui, focus)
    }

    fn artwork(&self, url: &str, image: &Image) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            show_hover_art(&ui, url, image);
        }

        self.seerr.artwork(url, image);
        self.metadata.artwork(url, image);
        self.spotlight.artwork(url, image);

        let controller = self.active.borrow().clone();

        if let Some(controller) = controller {
            controller.artwork(url, image);
        }
    }

    pub fn shutdown_services(&self) {
        self.music.shutdown();
        self.ctx.presence.shutdown();
    }

    pub async fn flush_reports(&self) {
        for reporter in self.ctx.take_reporters() {
            let _ = reporter.await;
        }
    }

    pub fn leave(&self) {
        self.cancel_navigation();
        self.spotlight.close();

        let controller = self.active.borrow_mut().take();

        if let Some(controller) = controller {
            controller.leave();
        }
    }
}

fn show_hover_art(ui: &AppWindow, url: &str, image: &Image) {
    let hover = ui.global::<HoverCard>();

    if !hover.get_open() || url.is_empty() {
        return;
    }

    let mut poster = hover.get_poster();

    let banner = poster.banner_url == url;
    let cover = poster.cover_url == url;

    if banner {
        poster.banner = image.clone();
    }
    if cover {
        poster.cover = image.clone();
    }
    if banner || cover {
        hover.set_poster(poster);
    }
}

pub(crate) fn anilist_preview(title: crate::catalog::Title, id: AniListId) -> (Card, String) {
    let kind = if title.format.as_deref() == Some("MOVIE") {
        akaru_app::TitleKind::Movie
    } else {
        akaru_app::TitleKind::Anime
    };
    (
        Card {
            key: TitleKey::AniList(id),
            title: title.title,
            kind,
            year: title
                .year
                .and_then(|year| year.try_into().ok())
                .unwrap_or_default(),
            score: title.score,
            artwork: akaru_app::ArtworkSet {
                poster: title.cover,
                backdrop: title.banner,
                logo: None,
            },
            genres: title.genres,
            episode_count: title.episodes.unwrap_or_default(),
            watched: false,
            progress: None,
            playable_sources: Vec::new(),
            episode: None,
        },
        title.synopsis,
    )
}

async fn load(
    app: &App,
    page: Page,
    clip: Option<std::path::PathBuf>,
    first: bool,
    preview: Option<(Card, String)>,
) -> Result<(Page, Content), PageError> {
    let (page, content) = match page {
        Page::Home => {
            if first && let Some(entry) = entry(app).await? {
                return Ok((entry, Content::Immediate));
            }

            let servers = app.restore_servers().await?;

            if servers.is_empty() {
                (
                    Page::Home,
                    Content::Home(Box::new(app.server_home(None).await?)),
                )
            } else if !servers
                .iter()
                .any(|server| server.status == ConnectionStatus::Online)
            {
                return Err(PageError::NoServer);
            } else {
                (
                    Page::Home,
                    Content::Home(Box::new(app.server_home(None).await?)),
                )
            }
        }
        Page::Libraries => (Page::Libraries, Content::Libraries(libraries(app).await?)),
        Page::FirstLibrary(id) => {
            let libraries = libraries(app).await?;
            let library = if id.as_str() == "all" {
                libraries.into_iter().next()
            } else {
                libraries.into_iter().find(|library| library.id == id)
            }
            .ok_or(PageError::NoLibrary)?;

            load_library(app, library).await?
        }
        Page::Library { server, library } => {
            let library = one_library(app, server, library).await?;

            load_library(app, library).await?
        }
        Page::Title(TitleKey::AniList(id)) => {
            let mut view = app
                .anilist_search_title_with_preview(id, AniListKind::Anime, preview)
                .await?;

            view.title.overview = crate::text::strip_markup(&view.title.overview);

            (
                Page::Title(TitleKey::AniList(id)),
                Content::Title(Box::new(view)),
            )
        }
        Page::Title(key) => {
            let view = app.catalog_title(key.clone()).await?;

            let key = if app.server_episode_has_parent(&key).is_some() {
                view.title.card.key.clone()
            } else {
                key
            };
            (Page::Title(key), Content::Title(Box::new(view)))
        }
        Page::ServerTitle(item) => {
            let server = app
                .restore_servers()
                .await?
                .into_iter()
                .find(|server| server.status == ConnectionStatus::Online)
                .ok_or(PageError::NoServer)?;
            let key = TitleKey::Server {
                server: server.id,
                item: ServerItemId::new(item),
            };
            let view = app.catalog_title(key.clone()).await?;

            let key = if app.server_episode_has_parent(&key).is_some() {
                view.title.card.key.clone()
            } else {
                key
            };
            (Page::Title(key), Content::Title(Box::new(view)))
        }
        Page::Player(request) => {
            let prepared = playback::prepare(app, request.clone(), clip).await?;

            (Page::Player(request), Content::Player(prepared))
        }
        page => (page, Content::Immediate),
    };

    Ok((page, content))
}

async fn entry(app: &App) -> Result<Option<Page>, PageError> {
    let profiles = app.list_profiles().await?;

    Ok(match app.active_profile() {
        None => Some(Page::Profiles),
        Some(_) if profiles.len() > 1 => Some(Page::Profiles),
        Some(profile) if !profile.set_up => Some(Page::Onboarding),
        Some(_) => None,
    })
}

async fn libraries(app: &App) -> Result<Vec<ServerLibrary>, PageError> {
    let servers = app.restore_servers().await?;
    let mut libraries = Vec::new();
    let mut failure = None;
    let mut loaded = false;

    for server in servers
        .into_iter()
        .filter(|server| server.status == ConnectionStatus::Online)
    {
        match app.server_libraries(server.id).await {
            Ok(items) => {
                loaded = true;
                libraries.extend(items);
            }
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }

    if loaded {
        Ok(libraries)
    } else {
        Err(failure.map_or(PageError::NoServer, PageError::from))
    }
}

async fn one_library(
    app: &App,
    server: ServerId,
    id: LibraryId,
) -> Result<ServerLibrary, PageError> {
    app.server_libraries(server)
        .await?
        .into_iter()
        .find(|library| library.id == id)
        .ok_or(PageError::NoLibrary)
}

async fn load_library(app: &App, library: ServerLibrary) -> Result<(Page, Content), PageError> {
    let page = Page::Library {
        server: library.server.clone(),
        library: library.id.clone(),
    };
    let collection = app
        .server_library(
            library.server.clone(),
            library.id.clone(),
            Default::default(),
        )
        .await?;

    Ok((page, Content::Library(library, collection)))
}
