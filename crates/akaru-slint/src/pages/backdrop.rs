use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    time::Duration,
};

use slint::{ComponentHandle, Image, Timer, TimerMode, Weak};

use crate::{AppWindow, PageBackdrop, artwork::Kind, artwork_store::ArtworkStore};

const ROTATION: Duration = Duration::from_secs(9);
const HOVER_SETTLE: Duration = Duration::from_millis(140);
const LEAVE_SETTLE: Duration = Duration::from_millis(700);

pub(super) struct Backdrop {
    ui: Weak<AppWindow>,
    artwork: Rc<ArtworkStore>,
    draw: fn(&AppWindow, Image),
    candidates: Box<dyn Fn() -> Vec<String>>,
    initial: RefCell<String>,
    shown: RefCell<String>,
    hovered: RefCell<String>,
    popup: RefCell<String>,
    focused: RefCell<String>,
    rotation: Cell<usize>,
    rotate: Timer,
    settle: Timer,
    settling_for: RefCell<Option<String>>,
}

impl Backdrop {
    pub(super) fn new(
        ui: &AppWindow,
        artwork: Rc<ArtworkStore>,
        draw: fn(&AppWindow, Image),
        candidates: impl Fn() -> Vec<String> + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            ui: ui.as_weak(),
            artwork,
            draw,
            candidates: Box::new(candidates),
            initial: RefCell::default(),
            shown: RefCell::default(),
            hovered: RefCell::default(),
            popup: RefCell::default(),
            focused: RefCell::default(),
            rotation: Cell::default(),
            rotate: Timer::default(),
            settle: Timer::default(),
            settling_for: RefCell::default(),
        })
    }

    pub(super) fn connect(self: &Rc<Self>, ui: &AppWindow, initial: String) {
        self.initial.replace(initial.clone());
        self.shown.replace(initial.clone());
        (self.draw)(ui, self.artwork.image(&initial, Kind::Banner));

        let backdrop = ui.global::<PageBackdrop>();
        let weak = Rc::downgrade(self);

        backdrop.on_hover(move |url| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.hovered.replace(url.to_string());
                backdrop.settle_target();
            }
        });

        let weak = Rc::downgrade(self);

        backdrop.on_leave(move || {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.hovered.take();
                backdrop.settle_target();
            }
        });

        let weak = Rc::downgrade(self);
        backdrop.on_popup(move |url| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.popup.replace(url.to_string());
                backdrop.settle_target();
            }
        });

        let weak = Rc::downgrade(self);

        self.rotate.start(TimerMode::Repeated, ROTATION, move || {
            if let Some(backdrop) = weak.upgrade()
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

    pub(super) fn focus(self: &Rc<Self>, url: &str) {
        self.focused.replace(url.to_owned());

        if self.hovered.borrow().is_empty() && self.popup.borrow().is_empty() {
            self.settle_target();
        }
    }

    fn target(&self) -> Option<String> {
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
                        backdrop.rotate.restart();
                        backdrop.show_rotation();
                    }
                });
        }
    }

    pub(super) fn refresh(&self) {
        if self.target().is_none() && !self.settle.running() {
            let candidates = self.rotation_candidates();

            if !candidates.iter().any(|url| *self.shown.borrow() == *url) {
                self.show_candidates(&candidates);
            }
        }
    }

    fn rotation_candidates(&self) -> Vec<String> {
        let mut candidates = (self.candidates)();
        let mut seen = HashSet::new();

        candidates.retain(|url| !url.is_empty() && seen.insert(url.clone()));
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
        if *self.shown.borrow() == url {
            return;
        }

        self.shown.replace(url.to_owned());

        if url.is_empty() {
            self.artwork(url, &Image::default());
        } else if let Some(image) = self.artwork.get(url) {
            self.artwork(url, &image);
        } else {
            self.artwork.request(url, Kind::Banner);
        }
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        if *self.shown.borrow() == url
            && let Some(ui) = self.ui.upgrade()
        {
            (self.draw)(&ui, image.clone());
        }
    }
}
