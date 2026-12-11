use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::Duration,
};

use akaru_app::{MediaError, PlexDiscoverHub, ProfileId, ServerError};
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::{
    AppWindow, PlexDiscoverCard, PlexDiscoverData, PlexDiscoverRail, Slide, artwork, browser,
    pages::Context,
};

type ArtJob = (usize, usize, bool, Vec<String>);
type ArtResult = (usize, usize, bool, Option<SharedPixelBuffer<Rgba8Pixel>>);

pub struct PlexDiscoverUi {
    ctx: Rc<Context>,
    profile: RefCell<Option<ProfileId>>,
    links: RefCell<Vec<String>>,
    rows: RefCell<Vec<Rc<VecModel<PlexDiscoverCard>>>>,
    featured: Rc<VecModel<Slide>>,
    loaded: Cell<bool>,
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
            featured: Rc::new(VecModel::default()),
            loaded: Cell::default(),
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
                this.load();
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
        data.on_select(move |id| {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let Some(card) = this
                .rows
                .borrow()
                .iter()
                .flat_map(|rows| rows.iter())
                .find(|card| card.id == id)
            else {
                return;
            };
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
                    this.ctx.toast(&error.to_string());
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
            self.loaded.set(false);
            self.clear_art();
            self.generation.set(self.generation.get().wrapping_add(1));
            self.links.borrow_mut().clear();
            self.rows.borrow_mut().clear();
            if let Some(ui) = self.ctx.ui.upgrade() {
                let data = ui.global::<PlexDiscoverData>();
                self.featured.set_vec(Vec::new());
                data.set_featured_index(0);
                data.set_loading(false);
                data.set_details_open(false);
                data.set_rails(ModelRc::default());
                data.set_status("".into());
            }
        }
    }

    pub fn selected(self: &Rc<Self>, index: i32) {
        if let Some(ui) = self.ctx.ui.upgrade()
            && index >= 0
            && index == ui.global::<PlexDiscoverData>().get_tab_index()
            && !self.loaded.get()
        {
            self.load();
        }
    }

    fn load(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<PlexDiscoverData>();
        if data.get_loading() {
            return;
        }
        if self.ctx.offline.get() {
            data.set_status("Connect to Plex to browse its Discover feed.".into());
            self.loaded.set(true);
            return;
        }
        self.clear_art();
        let epoch = self.generation.get().wrapping_add(1);
        self.generation.set(epoch);
        data.set_loading(true);
        data.set_status("Loading Plex Discover…".into());
        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();
        self.ctx.spawn(async move { tokio::time::timeout(Duration::from_secs(30), app.plex_discover_feed()).await }, move |result| {
            let Some(this) = weak.upgrade().filter(|this| this.generation.get() == epoch) else { return };
            let Some(ui) = this.ctx.ui.upgrade() else { return };
            let data = ui.global::<PlexDiscoverData>();
            data.set_loading(false);
            this.loaded.set(true);
            match result {
                Ok(Ok(Some(hubs))) => {
                    this.clear_art();
                    let artwork = this.show(&data, hubs);
                    this.load_art(epoch, artwork);
                }
                Ok(Ok(None)) => data.set_status("Sign into Plex under Settings → Media servers to browse Discover.".into()),
                Ok(Err(MediaError::Server(ServerError::Status { code: 401 | 403 }))) => data.set_status("Plex didn't authorize Discover for this account. Sign in again under Settings → Media servers.".into()),
                Ok(Err(error)) => data.set_status(format!("Could not load Plex Discover: {error}. Use Refresh to try again.").into()),
                Err(_) => data.set_status("Plex Discover timed out. Use Refresh to try again.".into()),
            }
        });
    }

    fn show(&self, data: &PlexDiscoverData<'_>, hubs: Vec<PlexDiscoverHub>) -> Vec<ArtJob> {
        let mut artwork = Vec::new();
        let mut models = self.rows.borrow_mut();
        let mut links = self.links.borrow_mut();
        models.clear();
        links.clear();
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
                            row,
                            col,
                            false,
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
                        featured_jobs.push((slide, 0, true, item.backdrops.clone()));
                        if !item.posters.is_empty() {
                            featured_jobs.push((slide, 1, true, item.posters.clone()));
                        }
                    }
                    PlexDiscoverCard {
                        id,
                        name: item.title.into(),
                        detail: item.detail.into(),
                        summary: item.summary.into(),
                        poster: Image::default(),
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
        data.set_featured_index(0);
        self.featured.set_vec(slides);
        data.set_rails(ModelRc::from(rails.as_slice()));
        artwork.extend(featured_jobs);
        artwork.extend(covers);
        if let Some(focus) = self.ui_focus.upgrade() {
            focus.refresh_discover();
        }
        data.set_status(if rails.is_empty() {
            "Plex returned no Discover items.".into()
        } else {
            "".into()
        });
        artwork
    }

    fn clear_art(&self) {
        self.art_poll.stop();
        self.art_pending.borrow_mut().clear();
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
        let job = self.ctx.runtime.spawn(async move {
            stream::unfold(recv_jobs, |mut recv| async {
                recv.recv().await.map(|job| (job, recv))
            })
            .for_each_concurrent(8, |(row, col, featured, candidates)| {
                let app = app.clone();
                let send = send_results.clone();
                async move {
                    let width = if featured && col == 0 { 1600 } else { 360 };
                    let mut image = None;
                    for path in candidates {
                        if let Ok(Ok(Some(bytes))) = tokio::time::timeout(
                            Duration::from_secs(8),
                            app.plex_discover_artwork(&path),
                        )
                        .await
                            && let Ok(Ok(pixels)) =
                                tokio::task::spawn_blocking(move || artwork::decode(&bytes, width))
                                    .await
                        {
                            image = Some(pixels);
                            break;
                        }
                    }
                    let _ = send.send((row, col, featured, image));
                }
            })
            .await;
        });
        self.art_job.replace(Some(job));
        for item in pending {
            if item.2 {
                self.send_art(item);
            } else {
                self.art_pending.borrow_mut().insert((item.0, item.1), item);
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
                while let Ok((row, col, featured, pixels)) = results.try_recv() {
                    this.art_inflight
                        .set(this.art_inflight.get().saturating_sub(1));
                    let Some(pixels) = pixels else { continue };
                    let image = Image::from_rgba8(pixels);
                    if featured {
                        if let Some(mut item) = this.featured.row_data(row) {
                            if col == 0 {
                                item.banner = image;
                                item.has_banner = true;
                            } else {
                                item.cover = image;
                            }
                            this.featured.set_row_data(row, item);
                        }
                    } else if let Some(rows) = this.rows.borrow().get(row)
                        && let Some(mut item) = rows.row_data(col)
                    {
                        item.poster = image;
                        rows.set_row_data(col, item);
                    }
                }
                if this.art_inflight.get() == 0 {
                    this.art_poll.stop();
                }
            },
        );
    }
}
