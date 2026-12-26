mod connect;
mod desktop;
mod keys;
mod open;
mod position;
mod roaming;
mod step;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{AniListId, AniListKind, TitleKey, VersionId, link::InviteText};
use akaru_focus::Target;
use slint::ComponentHandle;

pub(crate) use self::open::anilist_preview;
use self::{
    keys::open_more,
    open::{Content, PageError, load, requires_load},
    position::{Checkpoint, RouteHistory},
    step::{Pending, Step},
};
#[cfg(test)]
use crate::playback::Prepared;
use crate::{
    AppWindow, FocusState, HoverCard, Ids, PagePlace, ProfilesData, SearchData, SpotlightData,
    focus::{self, Chrome},
    navigation::{History, Opens, Page, Place, PlayRequest, StreamTarget},
    pages::{
        Context, Controller, autodl::bind_auto_downloads, downloads::badge::DownloadsBadge,
        extensions::ExtensionsBadge, link::LinkUi, metadata::MetadataUi, music::MusicPlayback,
        player::PlayerHost, plex_discover::PlexDiscoverUi, seerr::SeerrUi, settings::SettingsHub,
        spotlight::Spotlight,
    },
    profiles::Profiles,
    roam::Roam,
    shell::Shell,
};

const LONGEST_SAVE: Duration = Duration::from_secs(2);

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
    pending: RefCell<Option<Pending>>,
    lacks_its_server: Cell<bool>,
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
    waiting_invite: RefCell<Option<InviteText>>,
    roam: Rc<Roam>,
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
            lacks_its_server: Cell::new(false),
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
            waiting_invite: RefCell::default(),
            roam: Rc::default(),
        });

        bind_auto_downloads(&ctx, ui);

        discover.conceal_with(router.ctx.cards.concealed.clone());
        router.connect(ui);
        router.roam.bind(ui);
        router
    }

    #[cfg(test)]
    pub(crate) fn open_prepared(&self, request: PlayRequest, prepared: Prepared) {
        let page = Page::Player(request);
        let mut history = self.history.borrow().clone();

        history.push(page.clone(), Rc::new(self.save()));
        self.finish_navigation(history, None, page, Content::Player(prepared));
    }

    #[cfg(any(mobile, test))]
    pub(crate) fn context(&self) -> &Rc<Context> {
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
        if self.loading() || self.ctx.is_offline() || !target.available(&self.ctx.app) {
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
        if !self.ctx.is_offline()
            && target.available(&self.ctx.app)
            && !self
                .active
                .borrow()
                .as_ref()
                .is_some_and(|controller| controller.stream_sources(&target.episode, target.source))
        {
            self.ctx.toast("That episode is no longer available.");
        }
    }

    fn shows(&self, page: &Page) -> bool {
        self.history.borrow().current() == page
            && self.active.borrow().is_some()
            && self.pending.borrow().is_none()
    }

    fn returns_to_the_film(&self, page: &Page) -> bool {
        let Page::Player(request) = page else {
            return false;
        };
        let Some((title, version)) = request.server_item() else {
            return false;
        };

        self.keeps_the_film(&title, version)
    }

    fn keeps_the_film(&self, title: &TitleKey, version: Option<&VersionId>) -> bool {
        let player = self
            .active
            .borrow()
            .clone()
            .filter(|player| player.is_playing(title, version));

        let Some(player) = player else {
            return false;
        };

        self.cancel_navigation();
        self.ctx.failure.clear(&self.ctx);
        self.spotlight.close();
        player.keep_watching();

        true
    }

    pub fn open(&self, page: Page) {
        if self.returns_to_the_film(&page) {
            return;
        }
        if self.shows(&page) {
            let is_over = self
                .active
                .borrow()
                .as_ref()
                .is_some_and(|controller| controller.is_over());
            let has_moved_on = matches!(
                &page,
                Page::Player(request)
                    if matches!(request.server_item(), Some((TitleKey::Server { .. }, _)))
            );

            if is_over || has_moved_on {
                self.start(page);
            }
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
                } else if self.ctx.is_offline() {
                    self.discover.set_notice(crate::pages::notice::offline());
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

        if self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|controller| controller.retry())
        {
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
        self.drop_navigation();
        if let Some(controller) = self.active.borrow().as_ref() {
            controller.stay();
        }
    }

    fn drop_navigation(&self) {
        self.source_destination.borrow_mut().take();
        if let Some(pending) = self.pending.borrow_mut().take() {
            pending.task.abort();
        }

        self.generation.set(self.generation.get() + 1);
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.set_route_loading(false);
        }
    }

    fn navigate(&self, mut history: RouteHistory, mut saved: Option<Checkpoint>) {
        self.ctx.failure.clear(&self.ctx);
        self.drop_navigation();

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

        if !requires_load(&page, preview.is_some(), self.ctx.sample.get()) {
            self.finish_navigation(history, saved, page, Content::Immediate);
            return;
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.set_route_loading(true);
        }

        let step = saved.clone().map(|saved| Step {
            history: history.clone(),
            saved: Rc::new(saved),
        });
        let generation = self.generation.get();
        let weak = self.me.clone();
        let app = self.ctx.app.clone();
        let clip = self.ctx.clip.clone();
        let first = self.active.borrow().is_none() && !self.on_discover.get();
        let requested_page = page.clone();
        let playback_owner = matches!(page, Page::Player(_))
            .then(|| app.tracking().ok())
            .flatten();

        let saved_position = self
            .active
            .borrow()
            .as_ref()
            .and_then(|controller| controller.hold());

        let task = self.ctx.spawn(
            async move {
                if let Some(saved) = saved_position {
                    let _ = tokio::time::timeout(LONGEST_SAVE, saved).await;
                }

                load(&app, page, clip, first, preview).await
            },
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
                    Ok((_, Content::Player(prepared)))
                        if prepared.remote.as_ref().is_some_and(|remote| {
                            router.keeps_the_film(
                                remote.key(),
                                Some(&remote.session().source.version),
                            )
                        }) => {}
                    Ok((page, content)) => router.finish_navigation(history, saved, page, content),
                    Err(error) => {
                        if let Some(controller) = router.active.borrow().as_ref() {
                            controller.stay();
                        }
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

                        let reason = crate::text::explain(&error);
                        let opened = if first {
                            Some(Page::Home)
                        } else {
                            router.opens_without_its_server(requested_page)
                        };

                        let told_by_page = opened == Some(Page::Home);

                        if let Some(page) = opened {
                            router.finish_navigation(
                                history,
                                saved,
                                page,
                                Content::Unanswered(reason.clone()),
                            );
                        }
                        if !told_by_page {
                            router.ctx.toast(&reason);
                        }
                    }
                }
            },
        );

        *self.pending.borrow_mut() = Some(Pending { task, step });
    }

    fn opens_without_its_server(&self, page: Page) -> Option<Page> {
        (matches!(page, Page::Home | Page::Libraries) && !self.shows(&page)).then_some(page)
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

        let lacks_its_server = matches!(content, Content::Unanswered(_));

        if self.show(&page, history.place(), saved, content) {
            self.link.route_changed(&self.current(), &page);
            self.lacks_its_server.set(lacks_its_server);
            *self.history.borrow_mut() = history;
            self.show_the_waiting_invite();
        }
    }

    fn fill_with_its_server(&self) {
        let is_searching = self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<SpotlightData>().get_open());

        if self.lacks_its_server.get() && !is_searching {
            self.reload();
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

        match Place::from_key(key).map(Place::opens) {
            Some(Opens::Page(page)) if self.stays_on(&page) => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    ui.global::<PagePlace>().invoke_return_to_top();
                }
            }
            Some(Opens::Page(page)) => self.open(page),
            Some(Opens::Spotlight) => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    self.spotlight.toggle(&ui, self.current(), false);
                }
            }
            Some(Opens::Reload) => self.reload(),
            Some(Opens::Notices) => self.ctx.notices.toggle(),
            Some(Opens::Link) => self.link.open(),
            None => self.ctx.toast("this page isn’t available"),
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
                .toast("This title is no longer available. Refresh the page."),
        }
    }

    pub fn host(&self) -> Option<Rc<PlayerHost>> {
        self.host.borrow().clone()
    }

    fn show(&self, page: &Page, place: Place, saved: Option<Checkpoint>, content: Content) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let video = matches!(page, Page::Player(_));

        if video && !self.music.video(true) {
            self.music.video(matches!(self.current(), Page::Player(_)));
            self.ctx.toast("Couldn’t pause the music.");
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
        if *page != self.current() || !self.link.is_written_to(&ui) {
            ui.invoke_reclaim_keys();
        }

        let page_state = saved.as_ref().map(|s| s.page);

        if let Some(s) = &saved {
            ui.global::<FocusState>().set_visible(s.visible);
        }

        let checkpoint = saved.unwrap_or_else(|| Checkpoint {
            tab: ui.get_tab(),
            ..Default::default()
        });

        self.install_position(&ui, checkpoint, controller.is_none());
        self.roam.leave(&ui);
        ui.global::<FocusState>().set_roaming(
            controller
                .as_ref()
                .is_some_and(|controller| controller.focus().borrow().roams()),
        );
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

        ui.set_rail_current(place.key());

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
        self.drop_navigation();
        self.spotlight.close();

        let controller = self.active.borrow_mut().take();

        if let Some(controller) = controller {
            controller.leave();
        }
    }
}
