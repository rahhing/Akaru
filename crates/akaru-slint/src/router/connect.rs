use std::rc::Rc;

use akaru_app::{AniListId, AniListKind, DomainEvent, TitleKey};
use akaru_player::keymap::Modifiers;
use slint::{ComponentHandle, Image, SharedString};
use tokio::sync::broadcast::error::RecvError;

use super::Router;
use crate::{
    AppWindow, BrowseMemory, HoverCard, PlaybackFailure, SpotlightData, TitleData, TitleMenu,
    artwork::Kind,
    artwork_store::ArtworkStore,
    bind::{bind, bind_ui},
    keys::Pressed,
    motor,
    navigation::{Page, PlayRequest},
    pages::Command,
    shell::MANGA_TAB,
};

impl Router {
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

    fn follow_servers(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let mut events = self.ctx.app.subscribe_events();

        let _listener = slint::spawn_local(async move {
            loop {
                let may_answer = match events.recv().await {
                    Ok(event) => matches!(event, DomainEvent::ServerConnected { .. }),
                    Err(RecvError::Lagged(_)) => true,
                    Err(RecvError::Closed) => break,
                };
                let Some(router) = weak.upgrade() else {
                    break;
                };

                if may_answer {
                    router.fill_with_its_server();
                }
            }
        });
    }

    pub(super) fn connect(self: &Rc<Self>, ui: &AppWindow) {
        self.follow_servers();

        let weak = Rc::downgrade(self);
        let failure = ui.global::<PlaybackFailure>();
        let menu = ui.global::<TitleMenu>();
        let memory = ui.global::<BrowseMemory>();

        bind!(weak, failure.on_dismiss, |router| {
            router.ctx.failure.clear(&router.ctx)
        });
        bind!(weak, failure.on_retry, |router| router.retry_playback());
        bind!(weak, failure.on_try_again, |router| {
            router.ctx.failure.try_again(&router.ctx)
        });

        menu.set_quick_enabled(true);
        bind!(weak, menu.on_quick, |router, owner, id, title, x, y| {
            let destination = router.card_destination(owner, id);

            if let Some(ui) = router.ctx.ui.upgrade() {
                motor::menu_opens(&ui);
            }

            router
                .metadata
                .quick(owner, id, title.as_str(), (x, y), destination);
        });

        bind!(weak, memory.on_remember, |router, section, row, x| {
            router
                .browse
                .borrow_mut()
                .position
                .rails
                .insert((section, row), x)
        });

        bind!(weak, ui.on_navigate, |router, key| router.rail(key));
        bind!(weak, ui.on_open_title, |router, id| router.open_title(id));
        bind_ui!(weak, ui.on_navigation_changed, |router, ui| {
            router.refresh_navigation(&ui)
        });
        bind_ui!(weak, ui.on_tab_selected, |router, ui, index| {
            router.select_tab(&ui, index)
        });

        self.connect_answers(ui);
        self.connect_context(ui);
    }

    fn connect_answers(self: &Rc<Self>, ui: &AppWindow) {
        let weak = Rc::downgrade(self);

        ui.global::<TitleMenu>()
            .on_hidden(move |owner, id, title, _| {
                weak.upgrade().is_some_and(|router| {
                    router.metadata.hidden(owner, id, title.as_str(), || {
                        router.card_destination(owner, id)
                    })
                })
            });

        let weak = Rc::downgrade(self);

        ui.global::<BrowseMemory>().on_recall(move |section, row| {
            weak.upgrade()
                .and_then(|router| {
                    router
                        .browse
                        .borrow()
                        .position
                        .rails
                        .get(&(section, row))
                        .copied()
                })
                .unwrap_or_default()
        });

        let weak = Rc::downgrade(self);

        ui.on_key(move |text, repeat, shift, control, alt, meta| {
            let modifiers = Modifiers {
                shift,
                control,
                alt,
                meta,
            };

            weak.upgrade()
                .is_some_and(|router| router.key(&pressed(&text, repeat, modifiers)))
        });

        let weak = Rc::downgrade(self);

        ui.on_spotlight_shortcut(move |text, repeat, shift, control, alt, meta| {
            let modifiers = Modifiers {
                shift,
                control,
                alt,
                meta,
            };

            weak.upgrade()
                .is_some_and(|router| router.spotlight_shortcut(&pressed(&text, repeat, modifiers)))
        });
    }

    fn connect_context(self: &Rc<Self>, ui: &AppWindow) {
        let weak = Rc::downgrade(self);

        self.ctx.set_navigator(move |command| {
            if let Some(router) = weak.upgrade() {
                router.follow(command);
            }
        });

        let weak = Rc::downgrade(self);

        self.ctx.cards.artwork.set_sink(move |url, image| {
            if let Some(router) = weak.upgrade() {
                router.artwork(url, image);
            }
        });

        let weak = Rc::downgrade(self);

        self.ctx.cards.artwork.set_absent_sink(move |url| {
            if let Some(router) = weak.upgrade() {
                router.artwork_absent(url);
            }
        });

        let artwork = &self.ctx.cards.artwork;
        let hover = ui.global::<HoverCard>();

        hover.on_load_banner(load_hover_art(artwork, ui, Kind::Banner));
        hover.on_load_cover(load_hover_art(artwork, ui, Kind::Cover));
    }

    fn follow(&self, command: Command) {
        match command {
            Command::Sources(page) => {
                self.open(page.clone());
                if self.loading() {
                    *self.source_destination.borrow_mut() = Some((page, None));
                } else if self.history.borrow().current() == &page
                    && let Some(ui) = self.ctx.ui.upgrade()
                {
                    ui.global::<TitleData>().invoke_play_from(-1);
                }
            }
            Command::StreamSources(target) => self.stream_sources(target),
            Command::Open(page) => self.open(page),
            Command::Back => {
                self.back();
            }
            Command::BackOr(page) => {
                if !self.back() {
                    self.open(page);
                }
            }
            Command::Reset(page) => self.reset(page),
            Command::Replace(page) => self.start(page),
            Command::PlayAgain => self.play_again(),
            Command::Reload => self.reload(),
            Command::ToggleSpoilers => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    self.settings.toggle_spoilers(&ui);
                }
            }
            Command::ConcealedChanged => {
                let controller = self.active.borrow().clone();

                self.discover.show_slides();
                if let Some(controller) = controller {
                    controller.concealed_changed();
                }
            }
            #[cfg(target_os = "linux")]
            Command::StopPlayback => {
                if matches!(self.current(), Page::Player(_)) {
                    self.leave();
                    if !self.back() {
                        self.start(Page::Home);
                    }
                }
            }
        }
    }

    fn retry_playback(&self) {
        if let Some(target) = self.ctx.failure.take_stream() {
            self.ctx.failure.clear(&self.ctx);
            self.stream_sources(target);
            return;
        }

        let offer = self.ctx.failure.take(&self.ctx);

        self.ctx.failure.clear(&self.ctx);

        let Some(offer) = offer else {
            self.ctx
                .toast("Open the title again to see what you can play.");
            return;
        };
        let page = Page::Player(PlayRequest::AnotherEdition(offer));

        if matches!(self.current(), Page::Player(_)) {
            self.start(page);
        } else {
            self.open(page);
        }
    }

    fn refresh_navigation(&self, ui: &AppWindow) {
        if self.on_discover.get() {
            self.discover.refresh_navigation(ui);
        } else if let Some(controller) = self.active.borrow().as_ref() {
            controller.focus().borrow_mut().refresh_chrome(ui);
        }
    }

    fn select_tab(&self, ui: &AppWindow, index: i32) {
        if index < 0 || index == ui.get_tab() {
            return;
        }

        let mut checkpoint = self.save();

        checkpoint.switch_provider(index);
        self.install_position(ui, checkpoint, true);
        ui.set_tab(index);
        self.discover.refresh_discover();

        match index {
            0 => {}
            MANGA_TAB => self.discover.warm_discover_tab(),
            provider => self.plex_discover.selected(provider),
        }

        self.restore_provider(ui);
    }

    fn spotlight_shortcut(&self, pressed: &Pressed) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let global = self.settings.global(pressed);
        let open = ui.global::<SpotlightData>().get_open();

        self.handle_spotlight_shortcut(&ui, pressed, global, open)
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

    fn artwork_absent(&self, url: &str) {
        let controller = self.active.borrow().clone();

        if let Some(controller) = controller {
            controller.artwork_absent(url);
        }
    }
}

fn pressed(text: &str, repeat: bool, modifiers: Modifiers) -> Pressed {
    Pressed {
        text: text.to_owned(),
        repeat,
        modifiers,
    }
}

fn load_hover_art(
    artwork: &Rc<ArtworkStore>,
    ui: &AppWindow,
    kind: Kind,
) -> impl Fn(SharedString) + 'static + use<> {
    let artwork = Rc::downgrade(artwork);
    let ui = ui.as_weak();

    move |url| {
        let Some(artwork) = artwork.upgrade() else {
            return;
        };

        match artwork.get(&url) {
            Some(image) => {
                if let Some(ui) = ui.upgrade() {
                    show_hover_art(&ui, &url, &image);
                }
            }
            None => artwork.request(&url, kind),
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
