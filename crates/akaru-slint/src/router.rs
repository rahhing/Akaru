mod connect;
mod desktop;
mod keys;
mod open;
mod position;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use akaru_app::{AniListId, AniListKind, TitleKey};
use akaru_focus::Target;
use slint::ComponentHandle;

pub(crate) use self::open::anilist_preview;
use self::{
    keys::open_more,
    open::{Content, PageError, load},
    position::{Checkpoint, RouteHistory},
};
#[cfg(test)]
use crate::playback::Prepared;
use crate::{
    AppWindow, FocusState, HomeData, HoverCard, Ids, NavState, ProfilesData, SearchData,
    focus::{self, Chrome},
    navigation::{History, Page, PlayRequest, SYNTHETIC_SERVER, StreamTarget},
    pages::{
        Command, Context, Controller, autodl::bind_auto_downloads,
        downloads::badge::DownloadsBadge, extensions::ExtensionsBadge, link::LinkUi,
        metadata::MetadataUi, music::MusicPlayback, player::PlayerHost,
        plex_discover::PlexDiscoverUi, seerr::SeerrUi, settings::SettingsHub, spotlight::Spotlight,
        title::capitalized,
    },
    profiles::Profiles,
    shell::Shell,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Video {
    Live,
    Still,
    #[cfg(test)]
    Headless,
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
