use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashSet,
    rc::Rc,
    time::Duration,
};

use slint::{ComponentHandle, Image, Timer, TimerMode, Weak};

use crate::{
    AppWindow, BackdropSpotlightData, Episode, Form, PageBackdrop, Poster, Slide, artwork::Kind,
    artwork_store::ArtworkStore,
};

const HOVER_SETTLE: Duration = Duration::from_millis(140);
const LEAVE_SETTLE: Duration = Duration::from_millis(700);

type Offer = Box<dyn Fn(&str)>;

pub(super) struct Backdrop {
    ui: Weak<AppWindow>,
    artwork: Rc<ArtworkStore>,
    draw: fn(&AppWindow, Image),
    candidates: Box<dyn Fn() -> Vec<String>>,
    subject: Box<dyn Fn(&str) -> Slide>,
    offer: OnceCell<Offer>,
    spotlight_hovered: Cell<bool>,
    initial: RefCell<String>,
    shown: RefCell<String>,
    published: RefCell<String>,
    hovered: RefCell<String>,
    popup: RefCell<String>,
    focused: RefCell<String>,
    rotation: Cell<usize>,
    home: Cell<bool>,
    following: Cell<bool>,
    chosen: Cell<bool>,
    neighbors: RefCell<[String; 2]>,
    settle: Timer,
    settling_for: RefCell<Option<String>>,
    requested_titles: RefCell<HashSet<akaru_app::TitleKey>>,
    resolved_titles:
        RefCell<std::collections::HashMap<akaru_app::TitleKey, (akaru_app::Card, String)>>,
}

impl Backdrop {
    pub(super) fn new(
        ui: &AppWindow,
        artwork: Rc<ArtworkStore>,
        draw: fn(&AppWindow, Image),
        candidates: impl Fn() -> Vec<String> + 'static,
        subject: impl Fn(&str) -> Slide + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            ui: ui.as_weak(),
            artwork,
            draw,
            candidates: Box::new(candidates),
            subject: Box::new(subject),
            offer: OnceCell::new(),
            spotlight_hovered: Cell::new(false),
            initial: RefCell::default(),
            shown: RefCell::default(),
            published: RefCell::default(),
            hovered: RefCell::default(),
            popup: RefCell::default(),
            focused: RefCell::default(),
            rotation: Cell::default(),
            home: Cell::default(),
            following: Cell::default(),
            chosen: Cell::default(),
            neighbors: RefCell::default(),
            settle: Timer::default(),
            settling_for: RefCell::default(),
            requested_titles: RefCell::default(),
            resolved_titles: RefCell::default(),
        })
    }

    pub(super) fn connect_home(
        self: &Rc<Self>,
        ui: &AppWindow,
        initial: String,
        offer: impl Fn(&str) + 'static,
    ) {
        self.home.set(true);
        self.offer.get_or_init(|| Box::new(offer));
        self.update_neighbors(ui, &[], 0);
        self.connect(ui, initial);
    }

    pub(super) fn connect(self: &Rc<Self>, ui: &AppWindow, initial: String) {
        self.initial.replace(initial.clone());
        self.shown.replace(initial.clone());
        (self.draw)(ui, self.artwork.image(&initial, Kind::Banner));

        let spotlight = ui.global::<BackdropSpotlightData>();

        spotlight.set_item(Slide::default());
        spotlight.set_count(0);
        spotlight.set_index(-1);

        let weak = Rc::downgrade(self);

        spotlight.on_choose(move |index| {
            let Some(backdrop) = weak.upgrade() else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let candidates = backdrop.rotation_candidates();
            if let Some(url) = candidates.get(index) {
                backdrop.rotation.set(index);
                backdrop.settle.stop();
                backdrop.show(url);
            }
        });

        let weak = Rc::downgrade(self);

        spotlight.on_hovering(move |hovered| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.spotlight_hovered.set(hovered);
            }
        });

        let backdrop = ui.global::<PageBackdrop>();
        let reset = Rc::downgrade(self);

        backdrop.on_reset_spoilers(move || {
            if let Some(backdrop) = reset.upgrade() {
                backdrop.start_over();
            }
        });

        let weak = Rc::downgrade(self);

        backdrop.on_hover(move |url| {
            if let Some(backdrop) = weak.upgrade()
                && !backdrop.touched()
            {
                backdrop.hovered.replace(url.to_string());
                backdrop.settle_target();
            }
        });

        let weak = Rc::downgrade(self);

        backdrop.on_leave(move || {
            if let Some(backdrop) = weak.upgrade()
                && !backdrop.touched()
            {
                let left = backdrop.hovered.take();

                if !backdrop.following.get() {
                    backdrop.settle_target();
                } else if !left.is_empty()
                    && backdrop.settling_for.borrow().as_deref() == Some(left.as_str())
                {
                    backdrop.settle.stop();
                }
            }
        });

        let weak = Rc::downgrade(self);

        backdrop.on_popup(move |url| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.popup.replace(url.to_string());
                if !(backdrop.following.get() && url.is_empty()) {
                    backdrop.settle_target();
                }
            }
        });

        let weak = Rc::downgrade(self);

        spotlight.on_advance(move || {
            if let Some(backdrop) = weak.upgrade()
                && !backdrop.following.get()
                && !backdrop.spotlight_hovered.get()
                && backdrop.target().is_none()
                && !backdrop.settle.running()
            {
                backdrop
                    .rotation
                    .set(backdrop.rotation.get().wrapping_add(1));
                backdrop.show_rotation();
            }
        });
    }

    fn start_over(&self) {
        self.settle.stop();
        self.hovered.take();
        self.focused.take();
        self.popup.take();
        self.settling_for.take();
        self.show("");
        self.show_rotation();
    }

    pub(super) fn reconsider(&self) {
        let shown = self.shown.borrow().clone();

        if self.rotation_candidates().contains(&shown) {
            self.refresh();
        } else {
            self.start_over();
        }
    }

    pub(super) fn following(&self) -> bool {
        self.following.get()
    }

    pub(super) fn set_following(&self, following: bool) {
        if self.following.replace(following) == following {
            return;
        }

        self.chosen.set(false);
        self.settle.stop();
        self.settling_for.take();
        self.hovered.take();
        self.popup.take();
        self.focused.take();
        self.refresh();
    }

    pub(super) fn follow(self: &Rc<Self>, url: &str) {
        self.chosen.set(true);
        self.hovered.take();
        self.popup.take();
        self.focused.replace(url.to_owned());
        self.settling_for.replace(Some(url.to_owned()));
        if !url.is_empty() {
            self.artwork.request(url, Kind::Banner);
        }

        let weak = Rc::downgrade(self);
        let url = url.to_owned();

        self.settle
            .start(TimerMode::SingleShot, HOVER_SETTLE, move || {
                if let Some(backdrop) = weak.upgrade() {
                    backdrop.show(&url);
                }
            });
    }

    pub(super) fn focus(self: &Rc<Self>, url: &str) {
        self.focused.replace(url.to_owned());

        if self.hovered.borrow().is_empty() && self.popup.borrow().is_empty() {
            self.settle_target();
        }
    }

    fn target(&self) -> Option<String> {
        if self.home.get() && !self.following.get() {
            return None;
        }

        let hovered = self.hovered.borrow();
        let popup = self.popup.borrow();
        let focused = self.focused.borrow();

        [popup.as_str(), hovered.as_str(), focused.as_str()]
            .into_iter()
            .find(|url| !url.is_empty())
            .map(str::to_owned)
    }

    fn settle_target(self: &Rc<Self>) {
        let target = self.target();

        if self.settle.running() && *self.settling_for.borrow() == target {
            return;
        }
        self.settling_for.replace(target.clone());

        let weak = Rc::downgrade(self);

        if let Some(url) = target {
            self.artwork.request(&url, Kind::Banner);
            self.settle
                .start(TimerMode::SingleShot, HOVER_SETTLE, move || {
                    if let Some(backdrop) = weak.upgrade() {
                        backdrop.show(&url);
                    }
                });
        } else {
            self.settle
                .start(TimerMode::SingleShot, LEAVE_SETTLE, move || {
                    if let Some(backdrop) = weak.upgrade() {
                        backdrop.show_rotation();
                    }
                });
        }
    }

    pub(super) fn refresh(&self) {
        if self.chosen.get() && self.focused.borrow().is_empty() {
            return;
        }
        if self.target().is_none() && !self.settle.running() {
            let candidates = self.rotation_candidates();

            let shown = self.shown.borrow().clone();
            if !candidates.contains(&shown) {
                self.show_candidates(&candidates);
            } else if let Some(image) = self.artwork.get(&shown) {
                self.publish_spotlight(&shown, &image);
            } else if self.names_first() {
                self.publish_spotlight(&shown, &Image::default());
            }
        }
    }

    fn touched(&self) -> bool {
        self.ui
            .upgrade()
            .is_some_and(|ui| ui.global::<Form>().get_touch())
    }

    fn names_first(&self) -> bool {
        self.home.get() || self.touched()
    }

    fn rotation_candidates(&self) -> Vec<String> {
        let mut candidates = (self.candidates)();
        let mut seen = HashSet::new();

        candidates.retain(|url| !url.is_empty() && seen.insert(url.clone()));
        candidates.truncate(12);
        candidates
    }

    fn show_rotation(&self) {
        self.show_candidates(&self.rotation_candidates());
    }

    fn show_candidates(&self, candidates: &[String]) {
        if candidates.is_empty() {
            self.show(&self.initial.borrow());
            return;
        }

        let index = self.rotation.get() % candidates.len();

        self.artwork
            .request(&candidates[(index + 1) % candidates.len()], Kind::Banner);
        self.show(&candidates[index]);
    }

    fn show(&self, url: &str) {
        if self.following.get() {
            self.focused.replace(url.to_owned());
        }
        if *self.shown.borrow() == url {
            if self.following.get() {
                let image = self.artwork.get(url).unwrap_or_default();

                self.published.take();
                self.publish_spotlight(url, &image);
            }
            return;
        }

        self.shown.replace(url.to_owned());

        if url.is_empty() {
            self.artwork(url, &Image::default());
        } else if let Some(image) = self.artwork.get(url) {
            self.artwork(url, &image);
        } else {
            self.artwork.request(url, Kind::Banner);
            if self.names_first()
                && let Some(ui) = self.ui.upgrade()
            {
                if !self.following.get() {
                    (self.draw)(&ui, Image::default());
                }
                self.publish_spotlight(url, &Image::default());
            }
        }
    }

    fn update_neighbors(&self, ui: &AppWindow, candidates: &[String], index: usize) {
        if !self.home.get() {
            return;
        }

        let count = candidates.len();
        let urls = if count > 1 {
            [
                candidates[(index + count - 1) % count].clone(),
                candidates[(index + 1) % count].clone(),
            ]
        } else {
            Default::default()
        };
        let cover = |url: &str| {
            if url.is_empty() {
                Image::default()
            } else {
                (self.subject)(url).cover
            }
        };
        let data = ui.global::<crate::HomeData>();

        data.set_previous_banner(self.artwork.image(&urls[0], Kind::Banner));
        data.set_next_banner(self.artwork.image(&urls[1], Kind::Banner));
        data.set_previous_cover(cover(&urls[0]));
        data.set_next_cover(cover(&urls[1]));
        self.neighbors.replace(urls);
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        if self.home.get()
            && !url.is_empty()
            && let Some(ui) = self.ui.upgrade()
        {
            let neighbors = self.neighbors.borrow();
            let data = ui.global::<crate::HomeData>();

            if neighbors[0] == url {
                data.set_previous_banner(image.clone());
            }
            if neighbors[1] == url {
                data.set_next_banner(image.clone());
            }
        }
        if *self.shown.borrow() == url
            && let Some(ui) = self.ui.upgrade()
        {
            (self.draw)(&ui, image.clone());
            self.publish_spotlight(url, image);
        } else if let Some(ui) = self.ui.upgrade()
            && ui
                .global::<BackdropSpotlightData>()
                .get_item()
                .cover
                .size()
                .width
                == 0
            && let Some(backdrop) = self.artwork.get(&self.shown.borrow())
        {
            self.publish_spotlight(&self.shown.borrow(), &backdrop);
        }
    }

    fn publish_spotlight(&self, url: &str, image: &Image) {
        let Some(ui) = self.ui.upgrade() else { return };
        let data = ui.global::<BackdropSpotlightData>();
        let candidates = self.rotation_candidates();
        let index = candidates.iter().position(|candidate| candidate == url);

        data.set_count(candidates.len() as i32);
        data.set_index(index.map_or(-1, |i| i as i32));
        self.update_neighbors(&ui, &candidates, index.unwrap_or(self.rotation.get()));
        if *self.published.borrow() == url
            && data.get_item().cover.size().width > 0
            && data.get_item().banner == *image
        {
            return;
        }

        let nothing_chosen = url.is_empty() && !self.following.get();

        let mut subject = if nothing_chosen || (!self.names_first() && image.size().width == 0) {
            Slide::default()
        } else {
            if let Some(offer) = self.offer.get() {
                offer(url);
            }
            (self.subject)(url)
        };

        subject.has_banner = image.size().width > 0;
        subject.banner = image.clone();
        self.published.replace(url.to_owned());
        data.set_item(subject);
    }

    pub(super) fn episode_subject(
        self: &Rc<Self>,
        ctx: &super::Context,
        episode: &Episode,
    ) -> Slide {
        if episode.unseen && protecting(ctx) {
            return Slide::default();
        }

        let key = ctx.cards.key(episode.id);
        let details = key.as_ref().and_then(|key| {
            self.resolved_titles
                .borrow()
                .get(key)
                .cloned()
                .or_else(|| ctx.app.cached_spotlight_title(key))
                .or_else(|| {
                    if matches!(key, akaru_app::TitleKey::Server { .. }) {
                        return None;
                    }
                    ctx.app.title(key).map(|view| (view.card, view.overview))
                })
        });

        if let Some((card, overview)) = details {
            let header = ctx.cards.header(&card, &overview);

            return Slide {
                id: header.id,
                title: header.title,
                cover: header.cover,
                synopsis: crate::text::strip_markup(&header.synopsis).into(),
                genres: header.genres,
                score: header.score,
                score_text: header.score_text,
                episodes: header.format_line,
                ..Slide::default()
            };
        }
        if let Some(key @ akaru_app::TitleKey::Server { .. }) = key
            && !self.following.get()
            && self.requested_titles.borrow_mut().insert(key.clone())
        {
            let app = ctx.app.clone();
            let lookup = key.clone();
            let weak = Rc::downgrade(self);
            let banner = episode.backdrop_url.to_string();

            ctx.spawn(
                async move { app.load_spotlight_title(lookup).await },
                move |details| {
                    let (Some(backdrop), Some(details)) = (weak.upgrade(), details) else {
                        return;
                    };

                    backdrop.resolved_titles.borrow_mut().insert(key, details);
                    if *backdrop.shown.borrow() == banner
                        && let Some(image) = backdrop.artwork.get(&banner)
                    {
                        backdrop.published.take();
                        backdrop.publish_spotlight(&banner, &image);
                    }
                },
            );
        }
        Slide {
            id: episode.id,
            title: episode.series.clone(),
            ..Slide::default()
        }
    }
}

pub(super) fn protecting(ctx: &super::Context) -> bool {
    ctx.ui
        .upgrade()
        .is_some_and(|ui| ui.global::<crate::SettingsData>().get_protecting())
}

pub(super) fn poster_subject(ctx: &super::Context, poster: &Poster) -> Slide {
    let details = ctx.cards.key(poster.id).and_then(|key| ctx.app.title(&key));
    Slide {
        id: poster.id,
        title: poster.title.clone(),
        cover: if poster.cover.size().width > 0 {
            poster.cover.clone()
        } else {
            ctx.cards
                .artwork
                .image(poster.cover_url.as_str(), Kind::Cover)
        },
        synopsis: details
            .as_ref()
            .map(|view| crate::text::strip_markup(&view.overview).into())
            .unwrap_or_default(),
        genres: details
            .map(|view| {
                slint::ModelRc::new(slint::VecModel::from(
                    view.card
                        .genres
                        .into_iter()
                        .take(4)
                        .map(slint::SharedString::from)
                        .collect::<Vec<_>>(),
                ))
            })
            .unwrap_or_default(),
        score: poster.score,
        score_text: poster.score_text.clone(),
        episodes: poster.format_line.clone(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_app::App;
    use slint::{Rgba8Pixel, SharedPixelBuffer};
    use tokio::runtime::Runtime;

    use super::*;
    use crate::screenshot::review_shots::review_window;

    const TURNING: &str = "https://images.test/turning.jpg";
    const FIRST: &str = "https://images.test/first.jpg";
    const SECOND: &str = "https://images.test/second.jpg";
    const LATE: &str = "https://images.test/late.jpg";

    fn picture(width: u32) -> Image {
        Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::new(width, 9))
    }

    fn stage(ui: &AppWindow, runtime: &Runtime, candidates: &'static [&str]) -> Rc<Backdrop> {
        let app = Arc::new(App::synthetic().unwrap());
        let artwork = ArtworkStore::install(runtime.handle().clone(), app).unwrap();

        for (url, width) in [(TURNING, 11), (FIRST, 12), (SECOND, 13)] {
            artwork.seed(url, &picture(width));
        }

        Backdrop::new(
            ui,
            artwork,
            |ui, image| ui.global::<crate::HomeData>().set_banner(image),
            move || candidates.iter().map(ToString::to_string).collect(),
            |url| Slide {
                title: url.into(),
                ..Slide::default()
            },
        )
    }

    fn runtime() -> Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn only_the_title_on_show_is_offered() {
        let (pump, ui, _context) = review_window(1024, 640);
        let runtime = runtime();

        let backdrop = stage(&ui, &runtime, &[TURNING, FIRST, SECOND]);
        let offered = Rc::new(RefCell::new(Vec::new()));
        let heard = offered.clone();

        backdrop.connect_home(&ui, TURNING.to_owned(), move |url| {
            heard.borrow_mut().push(url.to_owned());
        });
        backdrop.refresh();
        pump.pass(HOVER_SETTLE * 2);

        let shown = ui.global::<BackdropSpotlightData>().get_item().title;

        assert_eq!(shown, TURNING);
        assert!(!offered.borrow().is_empty());
        assert!(offered.borrow().iter().all(|url| url == TURNING));
    }

    #[test]
    fn a_touch_screen_names_the_title_before_its_picture_is_there() {
        let (_pump, ui, _context) = review_window(1024, 640);
        let runtime = runtime();

        let backdrop = stage(&ui, &runtime, &[LATE]);
        let title = || ui.global::<BackdropSpotlightData>().get_item().title;

        backdrop.connect(&ui, String::new());
        backdrop.refresh();

        assert_eq!(title(), "");

        ui.global::<Form>().set_touch(true);
        backdrop.refresh();

        assert_eq!(title(), LATE);

        backdrop.artwork(LATE, &picture(14));

        assert_eq!(title(), LATE);
        assert!(ui.global::<BackdropSpotlightData>().get_item().has_banner);
    }

    #[test]
    fn a_following_picture_settles_on_the_last_chosen_title_and_never_returns_to_the_rotation() {
        let (pump, ui, _context) = review_window(1024, 640);
        let runtime = runtime();

        let backdrop = stage(&ui, &runtime, &[TURNING]);
        let banner = || ui.global::<crate::HomeData>().get_banner().size().width;
        let title = || ui.global::<BackdropSpotlightData>().get_item().title;

        backdrop.connect_home(&ui, TURNING.to_owned(), |_| {});
        backdrop.set_following(true);

        backdrop.follow(FIRST);
        backdrop.follow(SECOND);

        assert_ne!(banner(), 13);

        pump.pass(HOVER_SETTLE * 2);

        assert_eq!(banner(), 13);
        assert_eq!(title(), SECOND);

        backdrop.follow("");
        pump.pass(HOVER_SETTLE * 2);
        backdrop.refresh();

        assert_ne!(title(), TURNING);
        assert_ne!(banner(), 11);
    }
}
