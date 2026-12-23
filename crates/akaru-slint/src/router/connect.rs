use std::rc::Rc;

use akaru_app::{AniListId, AniListKind, TitleKey};
use slint::{ComponentHandle, Image};

use super::Router;
use crate::{
    AppWindow, HoverCard, SpotlightData,
    artwork::Kind,
    keys::Pressed,
    navigation::{Page, PlayRequest},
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

    pub(super) fn connect(self: &Rc<Self>, ui: &AppWindow) {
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

    pub(super) fn artwork(&self, url: &str, image: &Image) {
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
