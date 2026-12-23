use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use akaru_app::{ImageFit, ImageSize, MediaError, PlexDiscoverHub, ProfileId, ServerError};
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::{
    AppWindow, HoverCard, Notice, NoticeAct, NoticeKind, PlexDiscoverCard, PlexDiscoverData,
    PlexDiscoverRail, Poster, Slide, browser,
    pages::{Context, notice},
};

#[derive(Clone, Copy)]
enum ArtTarget {
    Cover { row: usize, col: usize },
    Hero { index: usize, banner: bool },
    Preview { row: usize, col: usize },
}

impl ArtTarget {
    fn is_banner(self) -> bool {
        matches!(self, Self::Hero { banner: true, .. } | Self::Preview { .. })
    }
}

type ArtJob = (ArtTarget, Vec<String>);
type ArtResult = (ArtTarget, Option<SharedPixelBuffer<Rgba8Pixel>>);

pub struct PlexDiscoverUi {
    ctx: Rc<Context>,
    profile: RefCell<Option<ProfileId>>,
    links: RefCell<Vec<String>>,
    rows: RefCell<Vec<Rc<VecModel<Poster>>>>,
    details: RefCell<Vec<PlexDiscoverCard>>,
    preview_jobs: RefCell<HashMap<i32, ArtJob>>,
    featured: Rc<VecModel<Slide>>,
    next_check: Cell<Option<Instant>>,
    generation: Cell<u64>,
    art_poll: slint::Timer,
    art_pending: RefCell<HashMap<(usize, usize), ArtJob>>,
    art_wanted: RefCell<HashSet<(usize, usize)>>,
    art_dispatch: RefCell<Option<tokio::sync::mpsc::UnboundedSender<ArtJob>>>,
    art_results: RefCell<Option<tokio::sync::mpsc::UnboundedReceiver<ArtResult>>>,
    art_inflight: Cell<usize>,
    ui_focus: Weak<crate::shell::Shell>,
    art_job: RefCell<Option<tokio::task::JoinHandle<()>>>,
}

impl PlexDiscoverUi {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow, ui_focus: Weak<crate::shell::Shell>) -> Rc<Self> {
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            profile: RefCell::default(),
            links: RefCell::default(),
            rows: RefCell::default(),
            details: RefCell::default(),
            preview_jobs: RefCell::default(),
            featured: Rc::new(VecModel::default()),
            next_check: Cell::default(),
            generation: Cell::default(),
            art_poll: slint::Timer::default(),
            art_pending: RefCell::default(),
            art_wanted: RefCell::default(),
            art_dispatch: RefCell::default(),
            art_results: RefCell::default(),
            art_inflight: Cell::default(),
            ui_focus,
            art_job: RefCell::default(),
        });
        let data = ui.global::<PlexDiscoverData>();

        data.set_featured(ModelRc::from(this.featured.clone()));

        let weak = Rc::downgrade(&this);

        data.on_refresh(move || {
            if let Some(this) = weak.upgrade() {
                this.load(true);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_request_art(move |row, col| {
            if let Some(this) = weak.upgrade()
                && let (Ok(row), Ok(col)) = (usize::try_from(row), usize::try_from(col))
            {
                this.request_art(row, col);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_preview(move |id| {
            if let Some(this) = weak.upgrade() {
                this.request_preview(id);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_select(move |id| {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let Some(mut card) = usize::try_from(id)
                .ok()
                .and_then(|index| this.details.borrow().get(index).cloned())
            else {
                return;
            };

            card.poster = this.poster(id);

            let data = ui.global::<PlexDiscoverData>();

            data.set_selected(card);
            data.set_details_open(true);
        });

        let weak = Rc::downgrade(&this);

        data.on_open_in_plex(move || {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<PlexDiscoverData>();
            let Ok(index) = usize::try_from(data.get_selected().id) else {
                return;
            };

            if let Some(link) = this.links.borrow().get(index) {
                if let Err(error) = browser::open(link) {
                    this.ctx.toast(&crate::text::explain(&error));
                } else {
                    data.set_details_open(false);
                }
            };
        });
        this
    }

    pub fn sync(&self) {
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);
        if *self.profile.borrow() != profile {
            self.profile.replace(profile);
            self.next_check.set(None);
            self.clear_art();
            self.generation.set(self.generation.get().wrapping_add(1));
            self.links.borrow_mut().clear();
            self.rows.borrow_mut().clear();
            self.details.borrow_mut().clear();
            if let Some(ui) = self.ctx.ui.upgrade() {
                let data = ui.global::<PlexDiscoverData>();

                self.featured.set_vec(Vec::new());
                data.set_featured_index(0);
                data.set_loading(false);
                data.set_details_open(false);
                data.set_rails(ModelRc::default());
                data.set_notice(Notice::default());
            }
        }
    }

    pub fn selected(self: &Rc<Self>, index: i32) {
        if let Some(ui) = self.ctx.ui.upgrade()
            && index >= 0
            && index == ui.global::<PlexDiscoverData>().get_tab_index()
            && self.next_check.get().is_none_or(|at| Instant::now() >= at)
        {
            self.load(false);
        }
    }

    fn load(self: &Rc<Self>, refresh: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<PlexDiscoverData>();

        if data.get_loading() {
            return;
        }

        let offline = self.ctx.offline.get();

        if refresh && offline {
            self.notify(&data, notice::offline("Plex Discover"));
            return;
        }

        let epoch = self.generation.get().wrapping_add(1);

        data.set_loading(true);
        self.notify(&data, notice::loading());

        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();

        self.ctx.spawn(
            async move {
                tokio::time::timeout(
                    Duration::from_secs(30),
                    app.load_plex_discover(refresh, offline),
                )
                .await
            },
            move |result| {
                let Some(this) = weak
                    .upgrade()
                    .filter(|this| this.generation.get().wrapping_add(1) == epoch)
                else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<PlexDiscoverData>();

                data.set_loading(false);
                this.next_check
                    .set(Some(Instant::now() + Duration::from_secs(60)));
                match result {
                    Ok(Ok(Some((hubs, stale)))) => {
                        if !stale {
                            this.next_check
                                .set(Some(Instant::now() + Duration::from_secs(30 * 60)));
                        }
                        this.generation.set(epoch);
                        this.clear_art();

                        let artwork = this.show(&data, hubs);

                        this.load_art(epoch, artwork);
                    }
                    Ok(Ok(None)) if offline => this.notify(&data, notice::offline("Plex Discover")),
                    Ok(Ok(None)) => this.notify(
                        &data,
                        notice::note(
                            NoticeKind::Setup,
                            "Plex isn’t connected",
                            "Sign in to Plex to see what is popular there.",
                            "Open media servers",
                            NoticeAct::Servers,
                        ),
                    ),
                    Ok(Err(MediaError::Server(ServerError::Status { code: 401 | 403 }))) => this
                        .notify(
                            &data,
                            notice::note(
                                NoticeKind::Setup,
                                "Plex needs you to sign in again",
                                "Your Plex account didn’t accept the saved sign-in.",
                                "Open media servers",
                                NoticeAct::Servers,
                            ),
                        ),
                    Ok(Err(error)) => this.notify(&data, notice::failure("Plex Discover", &error)),
                    Err(error) => this.notify(&data, notice::failure("Plex Discover", &error)),
                }
            },
        );
    }

    fn notify(&self, data: &PlexDiscoverData<'_>, notice: Notice) {
        data.set_notice(notice);
        if let Some(shell) = self.ui_focus.upgrade() {
            shell.refresh_discover();
        }
    }

    fn show(&self, data: &PlexDiscoverData<'_>, hubs: Vec<PlexDiscoverHub>) -> Vec<ArtJob> {
        let mut artwork = Vec::new();
        let mut models = self.rows.borrow_mut();
        let mut links = self.links.borrow_mut();

        models.clear();
        links.clear();

        let mut details = self.details.borrow_mut();

        details.clear();

        let mut previews = self.preview_jobs.borrow_mut();

        previews.clear();

        let mut rails = Vec::new();
        let mut slides = Vec::new();
        let mut featured_names = std::collections::BTreeSet::new();
        let mut featured_jobs = Vec::new();
        let mut covers = Vec::new();

        for (row, hub) in hubs.into_iter().enumerate() {
            let cards = hub
                .titles
                .into_iter()
                .enumerate()
                .map(|(col, item)| {
                    let id = links.len() as i32;

                    links.push(item.link.to_string());
                    if !item.posters.is_empty() || !item.backdrops.is_empty() {
                        covers.push((
                            ArtTarget::Cover { row, col },
                            if item.posters.is_empty() {
                                item.backdrops.clone()
                            } else {
                                item.posters.clone()
                            },
                        ));
                    }
                    if slides.len() < 7
                        && !item.backdrops.is_empty()
                        && (row != 0 || !hub.name.contains("Watchlist"))
                        && (slides.len() < 2 || col < 2)
                        && featured_names.insert(item.title.clone())
                    {
                        let slide = slides.len();

                        slides.push(Slide {
                            id,
                            title: item.title.as_str().into(),
                            episodes: item.detail.as_str().into(),
                            synopsis: item.summary.as_str().into(),
                            ..Default::default()
                        });
                        featured_jobs.push((
                            ArtTarget::Hero {
                                index: slide,
                                banner: true,
                            },
                            item.backdrops.clone(),
                        ));
                        if !item.posters.is_empty() {
                            featured_jobs.push((
                                ArtTarget::Hero {
                                    index: slide,
                                    banner: false,
                                },
                                item.posters.clone(),
                            ));
                        }
                    }
                    if !item.backdrops.is_empty() {
                        previews.insert(id, (ArtTarget::Preview { row, col }, item.backdrops));
                    }
                    details.push(PlexDiscoverCard {
                        id,
                        name: item.title.as_str().into(),
                        detail: item.detail.as_str().into(),
                        summary: item.summary.into(),
                        ..Default::default()
                    });
                    Poster {
                        id,
                        title: item.title.into(),
                        season: item.detail.as_str().into(),
                        format_line: item.detail.into(),
                        action: "Details".into(),
                        has_banner: previews.contains_key(&id),
                        ..Default::default()
                    }
                })
                .collect::<Vec<_>>();
            let model = Rc::new(VecModel::from(cards));

            rails.push(PlexDiscoverRail {
                name: hub.name.into(),
                entries: ModelRc::from(model.clone()),
            });
            models.push(model);
        }
        drop(previews);
        drop(details);
        drop(models);
        drop(links);
        data.set_featured_index(0);
        self.featured.set_vec(slides);
        data.set_rails(ModelRc::from(rails.as_slice()));
        artwork.extend(featured_jobs);
        artwork.extend(covers);
        if let Some(focus) = self.ui_focus.upgrade() {
            focus.refresh_discover();
        }
        self.notify(
            data,
            if rails.is_empty() {
                notice::empty(
                    "Plex has nothing to show right now",
                    "New movies and shows appear here when Plex lists them.",
                    "Try again",
                    NoticeAct::Retry,
                )
            } else {
                Notice::default()
            },
        );
        artwork
    }

    fn poster(&self, id: i32) -> Image {
        self.rows
            .borrow()
            .iter()
            .flat_map(|row| row.iter())
            .find(|poster| poster.id == id)
            .map(|poster| poster.cover)
            .unwrap_or_default()
    }

    fn clear_art(&self) {
        self.art_poll.stop();
        self.art_pending.borrow_mut().clear();
        self.preview_jobs.borrow_mut().clear();
        self.art_wanted.borrow_mut().clear();
        self.art_dispatch.borrow_mut().take();
        self.art_results.borrow_mut().take();
        self.art_inflight.set(0);
        if let Some(task) = self.art_job.borrow_mut().take() {
            task.abort();
        }
    }

    fn send_art(&self, job: ArtJob) {
        if self
            .art_dispatch
            .borrow()
            .as_ref()
            .is_some_and(|sender| sender.send(job).is_ok())
        {
            self.art_inflight.set(self.art_inflight.get() + 1);
        }
    }

    fn load_art(self: &Rc<Self>, epoch: u64, pending: Vec<ArtJob>) {
        let (send_jobs, recv_jobs) = tokio::sync::mpsc::unbounded_channel::<ArtJob>();
        let (send_results, recv_results) = tokio::sync::mpsc::unbounded_channel::<ArtResult>();

        self.art_dispatch.replace(Some(send_jobs));
        self.art_results.replace(Some(recv_results));

        let app = self.ctx.app.clone();
        let offline = self.ctx.offline.get();
        let job = self.ctx.runtime.spawn(async move {
            stream::unfold(recv_jobs, |mut recv| async {
                recv.recv().await.map(|job| (job, recv))
            })
            .for_each_concurrent(8, |(target, candidates)| {
                let app = app.clone();
                let send = send_results.clone();
                async move {
                    let (width, height) = if target.is_banner() {
                        (1600, 900)
                    } else {
                        (360, 540)
                    };

                    let size = ImageSize {
                        width,
                        height,
                        fit: ImageFit::Contain,
                        blurred: false,
                    };
                    let mut image = None;

                    for path in candidates {
                        if let Ok(Ok(Some(cached))) = tokio::time::timeout(
                            Duration::from_secs(8),
                            app.plex_discover_image(&path, size, offline),
                        )
                        .await
                        {
                            image = Some(SharedPixelBuffer::clone_from_slice(
                                cached.rgba(),
                                cached.width(),
                                cached.height(),
                            ));
                            break;
                        }
                    }

                    let _ = send.send((target, image));
                }
            })
            .await;
        });

        self.art_job.replace(Some(job));
        for item in pending {
            match item.0 {
                ArtTarget::Cover { row, col } => {
                    self.art_pending.borrow_mut().insert((row, col), item);
                }
                _ => self.send_art(item),
            }
        }

        let wanted = std::mem::take(&mut *self.art_wanted.borrow_mut());

        for (row, col) in wanted {
            self.request_art(row, col);
        }
        self.poll_art(epoch);
    }

    fn request_art(self: &Rc<Self>, row: usize, col: usize) {
        if self.art_dispatch.borrow().is_none() {
            self.art_wanted.borrow_mut().insert((row, col));
            return;
        }
        if let Some(job) = self.art_pending.borrow_mut().remove(&(row, col)) {
            self.send_art(job);
            self.poll_art(self.generation.get());
        }
    }

    fn request_preview(self: &Rc<Self>, id: i32) {
        if self.art_dispatch.borrow().is_none() {
            return;
        }

        let job = self.preview_jobs.borrow_mut().remove(&id);
        if let Some(job) = job {
            self.send_art(job);
            self.poll_art(self.generation.get());
        }
    }

    fn set_card_art(&self, row: usize, col: usize, banner: bool, image: Option<Image>) {
        let model = self.rows.borrow().get(row).cloned();
        let Some(model) = model else { return };
        let Some(mut item) = model.row_data(col) else {
            return;
        };

        if banner {
            item.has_banner = image.is_some();
            item.banner = image.unwrap_or_default();
        } else if let Some(image) = image {
            item.cover = image;
        } else {
            return;
        }
        model.set_row_data(col, item.clone());
        if let Some(ui) = self.ctx.ui.upgrade() {
            let hover = ui.global::<HoverCard>();
            if hover.get_open() && hover.get_owner() == 4 && hover.get_poster().id == item.id {
                hover.set_poster(item);
            }
        }
    }

    fn poll_art(self: &Rc<Self>, epoch: u64) {
        if self.art_inflight.get() == 0 || self.art_poll.running() {
            return;
        }

        let weak = Rc::downgrade(self);

        self.art_poll.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(32),
            move || {
                let Some(this) = weak.upgrade() else { return };

                if this.generation.get() != epoch {
                    this.art_poll.stop();
                    return;
                }

                let mut results = this.art_results.borrow_mut();

                let Some(results) = results.as_mut() else {
                    return;
                };

                while let Ok((target, pixels)) = results.try_recv() {
                    this.art_inflight
                        .set(this.art_inflight.get().saturating_sub(1));

                    let image = pixels.map(Image::from_rgba8);
                    match target {
                        ArtTarget::Hero { index, banner } => {
                            if let Some(mut item) = this.featured.row_data(index)
                                && let Some(image) = image
                            {
                                if banner {
                                    item.banner = image;
                                    item.has_banner = true;
                                } else {
                                    item.cover = image;
                                }
                                this.featured.set_row_data(index, item);
                            }
                        }
                        ArtTarget::Cover { row, col } => this.set_card_art(row, col, false, image),
                        ArtTarget::Preview { row, col, .. } => {
                            this.set_card_art(row, col, true, image)
                        }
                    }
                }
                if this.art_inflight.get() == 0 {
                    this.art_poll.stop();
                }
            },
        );
    }
}
