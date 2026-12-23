use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::{Rc, Weak},
};

use akaru_app::{
    ProfileId,
    seerr::{
        Coverage, Destination, Feed, ImageSize, MediaKind, MediaServerKind, MediaSummary,
        NewRequest, RequestOptions, RequestStatus, SeasonSelection, SeerrAccount, SeerrAppError,
        SeerrProbe, SeerrSignIn, Service, ServiceDetails, SignInMethod, UserRequest, badge,
        movie_coverage, season_choices, tmdb_image,
    },
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, Notice, NoticeAct, PlexDiscoverData, Poster, SeerrData, SeerrRail, SeerrRequestRow,
    SeerrSeason, Slide,
    artwork::Kind,
    pages::{Context, notice},
    shell::Shell,
};

const FEEDS: [(Feed, &str); 5] = [
    (Feed::Trending, "Trending"),
    (Feed::PopularMovies, "Popular films"),
    (Feed::PopularShows, "Popular shows"),
    (Feed::UpcomingMovies, "Upcoming films"),
    (Feed::UpcomingShows, "Upcoming shows"),
];
const DISCOVER_TABS: [&str; 3] = ["Anime", "Schedule", "Manga"];
const MOVIES_TAB: &str = "Movies & TV";
const TITLED_REQUESTS: usize = 12;
const RAIL_STRIDE: i32 = 1024;
pub const REQUEST_MOVIE: i32 = 0;
pub const REQUEST_SHOW: i32 = 1;

pub fn open_request(ui: &AppWindow, kind: MediaKind, tmdb_id: u32) {
    let kind = match kind {
        MediaKind::Movie => REQUEST_MOVIE,
        MediaKind::Show => REQUEST_SHOW,
    };

    if let Ok(id) = i32::try_from(tmdb_id) {
        ui.global::<SeerrData>().invoke_request_title(kind, id);
    }
}

pub fn request_detail(summary: &MediaSummary) -> String {
    let mut parts = vec![subtitle(summary.kind, summary.year)];

    if let Some(badge) = badge(summary.kind, summary.media.as_ref(), None) {
        parts.push(badge.label());
    }

    parts.join(" · ")
}

struct Listed {
    request: UserRequest,
    title: Option<String>,
    poster: Option<String>,
}

struct Sheet {
    kind: MediaKind,
    tmdb_id: u32,
    poster: Option<String>,
    options: Option<RequestOptions>,
    is_4k: bool,
    selected: BTreeSet<u32>,
    service: Option<ServiceDetails>,
    server: Option<u32>,
    profile: Option<u32>,
    folder: Option<String>,
}

#[derive(Default)]
struct State {
    profile: Option<Option<ProfileId>>,
    account: Option<SeerrAccount>,
    probe: Option<SeerrProbe>,
    rails: Vec<Vec<MediaSummary>>,
    rail_models: Vec<Rc<VecModel<Poster>>>,
    featured_art: Vec<(String, String)>,
    requests: Vec<Listed>,
    sheet: Option<Sheet>,
}

pub struct SeerrUi {
    ctx: Rc<Context>,
    discover: Weak<Shell>,
    state: RefCell<State>,
    request_rows: Rc<VecModel<SeerrRequestRow>>,
    featured: Rc<VecModel<Slide>>,
    generation: Cell<u64>,
    rails_loading: Cell<bool>,
}

impl SeerrUi {
    pub fn new(ctx: Rc<Context>, discover: Weak<Shell>) -> Rc<Self> {
        Rc::new(Self {
            ctx,
            discover,
            state: RefCell::default(),
            request_rows: Rc::new(VecModel::default()),
            featured: Rc::new(VecModel::default()),
            generation: Cell::new(0),
            rails_loading: Cell::new(false),
        })
    }

    pub fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<SeerrData>();

        data.set_requests(ModelRc::from(self.request_rows.clone()));
        data.set_featured(ModelRc::from(self.featured.clone()));

        macro_rules! on {
            ($method:ident, |$this:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(self);

                data.$method(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $body;
                    }
                });
            }};
        }

        on!(on_check, |this, address| this.check(address.to_string()));
        on!(on_method_selected, |this, index| this.choose_method(index));
        on!(on_connect, |this, identity, password| this
            .connect(identity.to_string(), password.to_string()));
        on!(on_disconnect, |this| this.disconnect());
        on!(on_refresh_requests, |this| this.load_requests());
        on!(on_cancel, |this, index| this.cancel(index));
        on!(on_open_request, |this, index| this.open_request(index));
        on!(on_open_card, |this, rail, card| this.open_card(rail, card));
        on!(on_open_preview, |this, id| {
            if id >= 0 {
                this.open_card(id / RAIL_STRIDE, id % RAIL_STRIDE);
            }
        });
        on!(on_request_art, |this, rail, card| this
            .request_art(rail, card));
        on!(on_request_title, |this, kind, id| this
            .request_title(kind, id));
        on!(on_toggle_season, |this, index| this.toggle_season(index));
        on!(on_toggle_all, |this| this.toggle_all());
        on!(on_set_4k, |this, on| this.set_4k(on));
        on!(on_select_server, |this, name| this.select_server(&name));
        on!(on_select_profile, |this, name| this.select_profile(&name));
        on!(on_select_folder, |this, name| this.select_folder(&name));
        on!(on_submit, |this| this.submit());
        on!(on_close_sheet, |this| this.close_sheet());
    }

    fn ui(&self) -> Option<AppWindow> {
        self.ctx.ui.upgrade()
    }

    fn data<R>(&self, apply: impl FnOnce(&SeerrData<'_>) -> R) -> Option<R> {
        self.ui().map(|ui| apply(&ui.global::<SeerrData>()))
    }

    fn refresh_discover_focus(&self) {
        if let Some(discover) = self.discover.upgrade() {
            discover.refresh_discover();
        }
    }

    pub fn sync(self: &Rc<Self>) {
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);

        if self.state.borrow().profile.as_ref() == Some(&profile) {
            return;
        }

        let account = self.ctx.app.seerr_account().ok().flatten();

        {
            let mut state = self.state.borrow_mut();

            state.profile = Some(profile);
            state.account = account;
            state.probe = None;
            state.rails.clear();
            state.rail_models.clear();
            state.featured_art.clear();
            state.requests.clear();
            state.sheet = None;
        }

        self.featured.clear();
        self.data(|data| {
            data.set_rails(ModelRc::default());
            data.set_featured_index(0);
        });
        self.apply_account();

        if self.state.borrow().account.is_some() {
            self.load_rails();
        }
    }

    pub fn show_settings(self: &Rc<Self>) {
        self.sync();
        self.data(|data| data.set_message(SharedString::new()));

        if self.state.borrow().account.is_some() {
            self.load_requests();
        }
    }

    fn apply_account(&self) {
        let Some(ui) = self.ui() else {
            return;
        };
        let data = ui.global::<SeerrData>();
        let state = self.state.borrow();
        let was_plex = ui.get_tab() == ui.global::<PlexDiscoverData>().get_tab_index();
        let mut tabs = DISCOVER_TABS.map(SharedString::from).to_vec();

        data.set_connected(state.account.is_some());
        data.set_working(false);

        match &state.account {
            Some(account) => {
                tabs.push(MOVIES_TAB.into());
                data.set_discover_tab(DISCOVER_TABS.len() as i32);
                data.set_account_line(account_line(account).into());
                data.set_server_line(account.server.clone().into());
                data.set_abilities_line(abilities(account).into());
            }
            None => {
                data.set_discover_tab(-1);
                data.set_rails(ModelRc::default());
                self.featured.clear();
                data.set_featured_index(0);
                self.request_rows.clear();

                if ui.get_tab() >= DISCOVER_TABS.len() as i32 {
                    ui.set_tab(0);
                }
            }
        }

        let plex_index = tabs.len() as i32;

        ui.global::<PlexDiscoverData>().set_tab_index(plex_index);
        tabs.push("Plex Discover".into());
        ui.set_tabs(ModelRc::new(VecModel::from(tabs)));
        if was_plex {
            ui.set_tab(plex_index);
        }
        drop(state);
        self.refresh_discover_focus();
    }

    fn check(self: &Rc<Self>, address: String) {
        let address = address.trim().to_owned();

        if address.is_empty() {
            return;
        }

        self.data(|data| {
            data.set_working(true);
            data.set_message("Looking for Seerr at that address…".into());
            data.set_methods(ModelRc::default());
        });

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.seerr_probe(&address).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(probe) => this.found(probe),
                    Err(error) => this.fail(&error),
                }
            },
        );
    }

    fn found(&self, probe: SeerrProbe) {
        let product = match probe.product {
            akaru_app::seerr::Product::Overseerr => "Overseerr",
            akaru_app::seerr::Product::Jellyseerr => "Jellyseerr",
        };
        let message = if probe.methods.is_empty() {
            format!(
                "{} ({product}) allows no sign-in Akaru can use.",
                probe.title
            )
        } else {
            format!("Found {} ({product}). Choose how to sign in.", probe.title)
        };
        let labels = probe
            .methods
            .iter()
            .map(|method| SharedString::from(method_label(*method)))
            .collect::<Vec<_>>();

        self.data(|data| {
            data.set_working(false);
            data.set_message(message.into());
            data.set_address(probe.server.clone().into());
            data.set_methods(ModelRc::new(VecModel::from(labels)));
            data.set_method(0);
        });
        self.state.borrow_mut().probe = Some(probe);
        self.choose_method(0);
    }

    fn choose_method(&self, index: i32) {
        let method = self.method(index);
        let label = match method {
            Some(SignInMethod::Plex) | None => "",
            Some(SignInMethod::Jellyfin | SignInMethod::Emby) => "Username",
            Some(SignInMethod::Local) => "Email",
        };

        self.data(|data| data.set_identity_label(label.into()));
    }

    fn method(&self, index: i32) -> Option<SignInMethod> {
        let state = self.state.borrow();
        let probe = state.probe.as_ref()?;

        usize::try_from(index)
            .ok()
            .and_then(|index| probe.methods.get(index))
            .copied()
    }

    fn connect(self: &Rc<Self>, identity: String, password: String) {
        let Some(index) = self.data(|data| data.get_method()) else {
            return;
        };
        let Some(method) = self.method(index) else {
            self.data(|data| data.set_message("Check the server address first.".into()));
            return;
        };
        let Some(profile) = self.ctx.app.active_profile().map(|profile| profile.id) else {
            return;
        };
        let address = self
            .state
            .borrow()
            .probe
            .as_ref()
            .map(|probe| probe.server.clone())
            .unwrap_or_default();
        let identity = identity.trim().to_owned();

        if method != SignInMethod::Plex && (identity.is_empty() || password.is_empty()) {
            self.data(|data| data.set_message("Enter both fields to sign in.".into()));
            return;
        }

        let sign_in = match method {
            SignInMethod::Plex => SeerrSignIn::Plex,
            SignInMethod::Jellyfin => SeerrSignIn::MediaServer {
                kind: MediaServerKind::Jellyfin,
                username: identity,
                password,
            },
            SignInMethod::Emby => SeerrSignIn::MediaServer {
                kind: MediaServerKind::Emby,
                username: identity,
                password,
            },
            SignInMethod::Local => SeerrSignIn::Local {
                email: identity,
                password,
            },
        };

        self.data(|data| {
            data.set_working(true);
            data.set_message("Signing in…".into());
        });

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.seerr_connect(profile, &address, sign_in).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(account) => {
                        let message = format!("Connected as {}.", account_line(&account));

                        this.state.borrow_mut().account = Some(account);
                        this.apply_account();
                        this.data(|data| data.set_message(message.into()));
                        this.load_rails();
                        this.load_requests();
                    }
                    Err(error) => this.fail(&error),
                }
            },
        );
    }

    fn disconnect(self: &Rc<Self>) {
        let Some(profile) = self.ctx.app.active_profile().map(|profile| profile.id) else {
            return;
        };

        self.data(|data| data.set_working(true));

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.seerr_disconnect(profile).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                if let Err(error) = result {
                    this.fail(&error);
                    return;
                }

                {
                    let mut state = this.state.borrow_mut();

                    state.account = None;
                    state.probe = None;
                    state.rails.clear();
                    state.rail_models.clear();
                    state.requests.clear();
                }

                this.apply_account();
                this.data(|data| {
                    data.set_methods(ModelRc::default());
                    data.set_message("Disconnected. Akaru forgot this Seerr session.".into());
                });
            },
        );
    }

    fn fail(&self, error: &SeerrAppError) {
        let text = sentence(&error.to_string());

        self.data(|data| {
            data.set_working(false);
            data.set_message(text.into());
        });
    }

    pub(crate) fn load_rails(self: &Rc<Self>) {
        if self.rails_loading.replace(true) {
            return;
        }

        let profile = self.state.borrow().profile.clone();

        self.data(|data| data.set_rails_notice(notice::loading()));

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                let (trending, movies, shows, upcoming_movies, upcoming_shows) = tokio::join!(
                    app.seerr_discover(FEEDS[0].0),
                    app.seerr_discover(FEEDS[1].0),
                    app.seerr_discover(FEEDS[2].0),
                    app.seerr_discover(FEEDS[3].0),
                    app.seerr_discover(FEEDS[4].0),
                );

                [trending, movies, shows, upcoming_movies, upcoming_shows]
            },
            move |results| {
                if let Some(this) = weak.upgrade() {
                    this.rails_loading.set(false);
                    if this.state.borrow().profile != profile {
                        if this.state.borrow().account.is_some() {
                            this.load_rails();
                        }
                        return;
                    }

                    this.show_rails(results);
                }
            },
        );
    }

    fn show_rails(&self, results: [Result<Vec<MediaSummary>, SeerrAppError>; 5]) {
        let mut failed = false;
        let mut rails = Vec::new();

        for result in results {
            match result {
                Ok(items) => rails.push(items),
                Err(error) => {
                    notice::report("Movies & TV", &error);
                    failed = true;
                    rails.push(Vec::new());
                }
            }
        }

        let mut kept = Vec::new();
        let mut models = Vec::new();
        let mut shown = Vec::new();
        let mut featured = Vec::new();
        let mut featured_art = Vec::new();
        let mut featured_ids = BTreeSet::new();

        for ((_, title), items) in FEEDS.iter().zip(rails) {
            if items.is_empty() {
                continue;
            }

            let row = models.len() as i32;
            let cards = items
                .iter()
                .take(RAIL_STRIDE as usize)
                .enumerate()
                .map(|(index, item)| {
                    let id = row * RAIL_STRIDE + index as i32;
                    let card = self.card(id, item);

                    if featured.len() < 5
                        && !card.banner_url.is_empty()
                        && (row == 0 || index < 3)
                        && featured_ids.insert((item.kind == MediaKind::Movie, item.tmdb_id))
                    {
                        let cover = card.cover_url.to_string();
                        let backdrop = card.banner_url.to_string();

                        featured.push(Slide {
                            id,
                            title: card.title.clone(),
                            episodes: card.format_line.clone(),
                            synopsis: item.overview.as_str().into(),
                            cover: self.ctx.cards.artwork.image(&cover, Kind::Cover),
                            banner: self.ctx.cards.artwork.image(&backdrop, Kind::Banner),
                            has_banner: true,
                            ..Default::default()
                        });
                        featured_art.push((cover, backdrop));
                    }
                    card
                })
                .collect::<Vec<_>>();
            let model = Rc::new(VecModel::from(cards));

            shown.push(SeerrRail {
                title: (*title).into(),
                cards: ModelRc::from(model.clone()),
            });
            models.push(model);
            kept.push(items);
        }

        let notice = match (failed, shown.is_empty()) {
            (true, true) => notice::failed("Movies & TV"),
            (true, false) => {
                let mut notice = notice::failed("Movies & TV");

                notice.title = "Some rows could not be loaded".into();
                notice
            }
            (false, true) => notice::empty(
                "Seerr has nothing to show right now",
                "Popular films and shows appear here when Seerr lists them.",
                "Try again",
                NoticeAct::Retry,
            ),
            (false, false) => Notice::default(),
        };

        {
            let mut state = self.state.borrow_mut();

            state.rail_models = models;
            state.rails = kept;
            state.featured_art = featured_art;
        }
        self.featured.set_vec(featured);
        self.data(|data| {
            data.set_featured_index(0);
            data.set_rails(ModelRc::new(VecModel::from(shown)));
            data.set_rails_notice(notice);
        });
        self.refresh_discover_focus();
    }

    fn card(&self, id: i32, item: &MediaSummary) -> Poster {
        let cover = poster_url(item.poster_path.as_deref());
        let banner = item
            .backdrop_path
            .as_deref()
            .and_then(|path| tmdb_image(path, ImageSize::Backdrop))
            .unwrap_or_default();
        let badge = badge(item.kind, item.media.as_ref(), None);
        let detail = subtitle(item.kind, item.year);
        Poster {
            id,
            title: item.title.as_str().into(),
            season: detail.as_str().into(),
            format_line: detail.into(),
            status_label: badge.map(|badge| badge.label()).unwrap_or_default().into(),
            cover: self.ctx.cards.artwork.cached(&cover),
            banner: self.ctx.cards.artwork.cached(&banner),
            has_banner: !banner.is_empty(),
            cover_url: cover.into(),
            banner_url: banner.into(),
            action: if badge.is_some() {
                "Details"
            } else {
                "Request"
            }
            .into(),
            ..Default::default()
        }
    }

    fn request_art(&self, rail: i32, card: i32) {
        let item = self
            .state
            .borrow()
            .rail_models
            .get(rail as usize)
            .and_then(|model| model.row_data(card as usize));
        if let Some(item) = item {
            self.ctx.cards.artwork.request(&item.cover_url, Kind::Cover);
        }
    }

    fn image(&self, url: &str) -> Image {
        self.ctx.cards.artwork.image(url, Kind::Cover)
    }

    pub fn artwork(&self, url: &str, image: &Image) {
        let state = self.state.borrow();

        for model in &state.rail_models {
            for index in 0..model.row_count() {
                if let Some(mut card) = model.row_data(index)
                    && card.cover_url == url
                {
                    card.cover = image.clone();
                    model.set_row_data(index, card);
                }
            }
        }

        for (index, (cover, banner)) in state.featured_art.iter().enumerate() {
            if (cover == url || banner == url)
                && let Some(mut slide) = self.featured.row_data(index)
            {
                if cover == url {
                    slide.cover = image.clone();
                }
                if banner == url {
                    slide.banner = image.clone();
                }
                self.featured.set_row_data(index, slide);
            }
        }

        for index in 0..self.request_rows.row_count() {
            if let Some(mut row) = self.request_rows.row_data(index)
                && row.poster_url == url
            {
                row.poster = image.clone();
                self.request_rows.set_row_data(index, row);
            }
        }

        drop(state);

        self.data(|data| {
            if data.get_sheet_poster_url() == url {
                data.set_sheet_poster(image.clone());
            }
        });
    }

    fn load_requests(self: &Rc<Self>) {
        self.data(|data| {
            data.set_requests_loading(true);
            data.set_requests_failed(false);
        });

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                let requests = app.seerr_my_requests().await?;
                let mut listed = Vec::new();

                for (index, request) in requests.into_iter().enumerate() {
                    let details = if index < TITLED_REQUESTS {
                        app.seerr_title(request.kind, request.tmdb_id).await.ok()
                    } else {
                        None
                    };

                    listed.push(Listed {
                        title: details
                            .as_ref()
                            .map(|details| details.summary.title.clone()),
                        poster: details.and_then(|details| details.summary.poster_path),
                        request,
                    });
                }

                Ok::<_, SeerrAppError>(listed)
            },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                this.data(|data| data.set_requests_loading(false));

                match result {
                    Ok(listed) => this.show_requests(listed),
                    Err(error) => {
                        notice::report("Seerr requests", &error);
                        this.data(|data| data.set_requests_failed(true));
                    }
                }
            },
        );
    }

    fn show_requests(&self, listed: Vec<Listed>) {
        let rows = listed
            .iter()
            .map(|listed| {
                let request = &listed.request;
                let poster = poster_url(listed.poster.as_deref());
                let kind = match request.kind {
                    MediaKind::Movie => "Film",
                    MediaKind::Show => "Show",
                };
                let mut detail = vec![kind.to_owned()];

                if !request.seasons.is_empty() {
                    detail.push(seasons_text(&request.seasons));
                }

                if request.is_4k {
                    detail.push("4K".to_owned());
                }

                if let Some(date) = request
                    .created_at
                    .as_deref()
                    .and_then(|date| date.get(..10))
                {
                    detail.push(format!("asked {date}"));
                }

                SeerrRequestRow {
                    title: listed
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("TMDB {}", request.tmdb_id))
                        .into(),
                    detail: detail.join(" · ").into(),
                    status: request_status(request).into(),
                    cancellable: request.status == RequestStatus::Pending,
                    poster: self.image(&poster),
                    poster_url: poster.into(),
                }
            })
            .collect::<Vec<_>>();

        self.request_rows.set_vec(rows);
        self.state.borrow_mut().requests = listed;
    }

    fn cancel(self: &Rc<Self>, index: i32) {
        let Some(id) = usize::try_from(index).ok().and_then(|index| {
            self.state
                .borrow()
                .requests
                .get(index)
                .map(|listed| listed.request.id)
        }) else {
            return;
        };

        self.data(|data| data.set_working(true));

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx
            .spawn(async move { app.seerr_cancel(id).await }, move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                this.data(|data| data.set_working(false));

                match result {
                    Ok(()) => {
                        this.data(|data| data.set_message("Request cancelled.".into()));
                        this.load_requests();
                    }
                    Err(error) => this.fail(&error),
                }
            });
    }

    fn open_request(self: &Rc<Self>, index: i32) {
        let target = usize::try_from(index).ok().and_then(|index| {
            let state = self.state.borrow();
            let listed = state.requests.get(index)?;

            Some((
                listed.request.kind,
                listed.request.tmdb_id,
                listed.poster.clone(),
            ))
        });

        if let Some((kind, tmdb_id, poster)) = target {
            self.open(kind, tmdb_id, poster);
        }
    }

    fn request_title(self: &Rc<Self>, kind: i32, id: i32) {
        let kind = if kind == REQUEST_SHOW {
            MediaKind::Show
        } else {
            MediaKind::Movie
        };

        if let Ok(id) = u32::try_from(id) {
            self.open(kind, id, None);
        }
    }

    fn open_card(self: &Rc<Self>, rail: i32, card: i32) {
        let target = usize::try_from(rail)
            .ok()
            .zip(usize::try_from(card).ok())
            .and_then(|(rail, card)| {
                let state = self.state.borrow();
                let item = state.rails.get(rail)?.get(card)?;

                Some((item.kind, item.tmdb_id, item.poster_path.clone()))
            });

        if let Some((kind, tmdb_id, poster)) = target {
            self.open(kind, tmdb_id, poster);
        }
    }

    fn open(self: &Rc<Self>, kind: MediaKind, tmdb_id: u32, poster: Option<String>) {
        if self.state.borrow().account.is_none() {
            self.ctx.toast("Connect Seerr in Settings → Requests first");
            return;
        }

        let generation = self.generation.get() + 1;
        let poster_url = poster_url(poster.as_deref());

        self.generation.set(generation);
        self.state.borrow_mut().sheet = Some(Sheet {
            kind,
            tmdb_id,
            poster,
            options: None,
            is_4k: false,
            selected: BTreeSet::new(),
            service: None,
            server: None,
            profile: None,
            folder: None,
        });
        self.data(|data| {
            data.set_sheet_open(true);
            data.set_sheet_loading(true);
            data.set_sheet_title("".into());
            data.set_sheet_subtitle("".into());
            data.set_sheet_overview("".into());
            data.set_sheet_status("".into());
            data.set_sheet_message("".into());
            data.set_sheet_requestable(false);
            data.set_sheet_pick_seasons(false);
            data.set_sheet_can_4k(false);
            data.set_sheet_4k(false);
            data.set_sheet_advanced(false);
            data.set_sheet_poster(self.image(&poster_url));
            data.set_sheet_poster_url(poster_url.into());
        });

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.seerr_request_options(kind, tmdb_id).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                if this.generation.get() != generation {
                    return;
                }

                match result {
                    Ok(options) => this.loaded(options),
                    Err(error) => {
                        this.data(|data| {
                            data.set_sheet_loading(false);
                            data.set_sheet_message(sentence(&error.to_string()).into());
                        });
                    }
                }
            },
        );
    }

    fn loaded(self: &Rc<Self>, options: RequestOptions) {
        let poster = options.details.summary.poster_path.clone();
        let fetch_service = {
            let mut state = self.state.borrow_mut();

            let Some(sheet) = state.sheet.as_mut() else {
                return;
            };

            if sheet.poster.is_none() {
                sheet.poster = poster;
            }

            sheet.server = default_server(&options.servers, false).map(|server| server.id);
            sheet.options = Some(options);
            sheet.server
        };

        self.render_sheet();

        if let Some(server) = fetch_service {
            self.load_service(server);
        }
    }

    fn load_service(self: &Rc<Self>, server: u32) {
        let Some(kind) = self.state.borrow().sheet.as_ref().map(|sheet| sheet.kind) else {
            return;
        };
        let generation = self.generation.get();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.seerr_service(kind, server).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                if this.generation.get() != generation {
                    return;
                }

                {
                    let mut state = this.state.borrow_mut();

                    let Some(sheet) = state.sheet.as_mut() else {
                        return;
                    };
                    let anime = sheet
                        .options
                        .as_ref()
                        .is_some_and(|options| options.details.anime);

                    if let Ok(service) = result {
                        let listed = sheet
                            .options
                            .as_ref()
                            .and_then(|options| {
                                options
                                    .servers
                                    .iter()
                                    .find(|candidate| candidate.id == server)
                            })
                            .cloned()
                            .unwrap_or_else(|| service.server.clone());

                        sheet.profile = if anime {
                            listed.active_anime_profile_id.or(listed.active_profile_id)
                        } else {
                            listed.active_profile_id
                        };
                        sheet.folder = if anime {
                            listed.active_anime_directory.or(listed.active_directory)
                        } else {
                            listed.active_directory
                        };
                        sheet.service = Some(service);
                    }
                }

                this.render_sheet();
            },
        );
    }

    fn render_sheet(&self) {
        let state = self.state.borrow();
        let Some(sheet) = state.sheet.as_ref() else {
            return;
        };
        let Some(options) = sheet.options.as_ref() else {
            return;
        };
        let details = &options.details;
        let summary = &details.summary;
        let media = summary.media.as_ref();

        let pick = sheet.kind == MediaKind::Show
            && options.partial_requests
            && !details.seasons.is_empty();
        let choices = season_choices(details, sheet.is_4k);
        let any_season = choices
            .iter()
            .any(|choice| choice.coverage.is_requestable());
        let coverage = movie_coverage(media, sheet.is_4k);

        let requestable = options.can_request
            && match sheet.kind {
                MediaKind::Movie => coverage.is_requestable(),
                MediaKind::Show => any_season,
            }
            && (!pick || !sheet.selected.is_empty());
        let status = match sheet.kind {
            MediaKind::Movie if !coverage.is_requestable() => coverage_label(coverage).to_owned(),
            _ => badge(sheet.kind, media, Some(details.seasons.len() as u32))
                .map(|badge| badge.label())
                .unwrap_or_default(),
        };
        let mut subtitle = vec![subtitle(sheet.kind, summary.year)];

        if sheet.kind == MediaKind::Show && !details.seasons.is_empty() {
            subtitle.push(match details.seasons.len() {
                1 => "1 season".to_owned(),
                count => format!("{count} seasons"),
            });
        }

        if !details.genres.is_empty() {
            subtitle.push(
                details
                    .genres
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }

        let seasons = choices
            .iter()
            .map(|choice| SeerrSeason {
                label: choice.name.clone().into(),
                detail: match choice.coverage {
                    Coverage::Requestable => format!("{} episodes", choice.episode_count),
                    coverage => coverage_label(coverage).to_owned(),
                }
                .into(),
                selectable: choice.coverage.is_requestable() && options.can_request,
                selected: sheet.selected.contains(&choice.number),
            })
            .collect::<Vec<_>>();
        let servers = options
            .servers
            .iter()
            .filter(|server| server.is_4k == sheet.is_4k)
            .collect::<Vec<_>>();
        let server_name = servers
            .iter()
            .find(|server| Some(server.id) == sheet.server)
            .map(|server| server.name.clone())
            .unwrap_or_default();
        let profiles = sheet
            .service
            .iter()
            .flat_map(|service| &service.profiles)
            .collect::<Vec<_>>();
        let folders = sheet
            .service
            .iter()
            .flat_map(|service| &service.root_folders)
            .collect::<Vec<_>>();
        let submit = match (sheet.kind, pick, sheet.selected.len()) {
            (MediaKind::Show, true, 0) => "Choose seasons".to_owned(),
            (MediaKind::Show, true, 1) => "Request 1 season".to_owned(),
            (MediaKind::Show, true, count) => format!("Request {count} seasons"),
            _ => "Request".to_owned(),
        };
        let message = if options.can_request {
            String::new()
        } else {
            match sheet.kind {
                MediaKind::Movie => "This Seerr account may not request films.".to_owned(),
                MediaKind::Show => "This Seerr account may not request shows.".to_owned(),
            }
        };
        let poster = poster_url(sheet.poster.as_deref());
        let title = summary_title(details);
        let overview = details
            .tagline
            .iter()
            .chain(std::iter::once(&summary.overview))
            .filter(|text| !text.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n");
        let can_4k = options.can_request_4k;
        let advanced = !servers.is_empty();
        let servers = names(servers.iter().map(|server| server.name.as_str()));
        let profiles = names(profiles.iter().map(|profile| profile.name.as_str()));
        let folders = names(folders.iter().map(|folder| folder.path.as_str()));

        drop(state);

        self.data(|data| {
            data.set_sheet_loading(false);
            data.set_sheet_title(title.into());
            data.set_sheet_subtitle(subtitle.join(" · ").into());
            data.set_sheet_overview(overview.into());
            data.set_sheet_status(status.into());
            data.set_sheet_requestable(requestable);
            data.set_sheet_pick_seasons(pick);
            data.set_sheet_seasons(ModelRc::new(VecModel::from(seasons)));
            data.set_sheet_can_4k(can_4k);
            data.set_sheet_advanced(advanced);
            data.set_sheet_servers(servers);
            data.set_sheet_server(server_name.into());
            data.set_sheet_profiles(profiles);
            data.set_sheet_folders(folders);
            data.set_sheet_submit_label(submit.into());

            if data.get_sheet_poster_url() != poster.as_str() {
                data.set_sheet_poster(self.image(&poster));
                data.set_sheet_poster_url(poster.into());
            }

            if !message.is_empty() {
                data.set_sheet_message(message.into());
            }
        });
        self.render_destination();
    }

    fn render_destination(&self) {
        let state = self.state.borrow();
        let Some(sheet) = state.sheet.as_ref() else {
            return;
        };
        let profile = sheet
            .service
            .iter()
            .flat_map(|service| &service.profiles)
            .find(|profile| Some(profile.id) == sheet.profile)
            .map(|profile| profile.name.clone())
            .unwrap_or_default();
        let folder = sheet.folder.clone().unwrap_or_default();

        drop(state);

        self.data(|data| {
            data.set_sheet_profile(profile.into());
            data.set_sheet_folder(folder.into());
        });
    }

    fn with_sheet(&self, change: impl FnOnce(&mut Sheet)) {
        if let Some(sheet) = self.state.borrow_mut().sheet.as_mut() {
            change(sheet);
        }
    }

    fn toggle_season(&self, index: i32) {
        let number = {
            let state = self.state.borrow();
            let Some(sheet) = state.sheet.as_ref() else {
                return;
            };
            let Some(options) = sheet.options.as_ref() else {
                return;
            };

            usize::try_from(index)
                .ok()
                .and_then(|index| {
                    season_choices(&options.details, sheet.is_4k)
                        .into_iter()
                        .nth(index)
                })
                .filter(|choice| choice.coverage.is_requestable())
                .map(|choice| choice.number)
        };

        if let Some(number) = number {
            self.with_sheet(|sheet| {
                if !sheet.selected.remove(&number) {
                    sheet.selected.insert(number);
                }
            });
            self.render_sheet();
        }
    }

    fn toggle_all(&self) {
        let requestable = {
            let state = self.state.borrow();
            let Some(sheet) = state.sheet.as_ref() else {
                return;
            };
            let Some(options) = sheet.options.as_ref() else {
                return;
            };

            season_choices(&options.details, sheet.is_4k)
                .into_iter()
                .filter(|choice| choice.coverage.is_requestable())
                .map(|choice| choice.number)
                .collect::<BTreeSet<_>>()
        };

        self.with_sheet(|sheet| {
            sheet.selected = if sheet.selected == requestable {
                BTreeSet::new()
            } else {
                requestable
            };
        });
        self.render_sheet();
    }

    fn set_4k(self: &Rc<Self>, on: bool) {
        let server = {
            let mut state = self.state.borrow_mut();

            let Some(sheet) = state.sheet.as_mut() else {
                return;
            };

            sheet.is_4k = on;
            sheet.selected.clear();
            sheet.service = None;
            sheet.profile = None;
            sheet.folder = None;
            sheet.server = sheet
                .options
                .as_ref()
                .and_then(|options| default_server(&options.servers, on))
                .map(|server| server.id);
            sheet.server
        };

        self.data(|data| data.set_sheet_4k(on));
        self.render_sheet();

        if let Some(server) = server {
            self.load_service(server);
        }
    }

    fn select_server(self: &Rc<Self>, name: &str) {
        let server = {
            let mut state = self.state.borrow_mut();

            let Some(sheet) = state.sheet.as_mut() else {
                return;
            };
            let is_4k = sheet.is_4k;

            let found = sheet.options.as_ref().and_then(|options| {
                options
                    .servers
                    .iter()
                    .find(|server| server.is_4k == is_4k && server.name == name)
                    .map(|server| server.id)
            });

            if found.is_some() && found != sheet.server {
                sheet.server = found;
                sheet.service = None;
                sheet.profile = None;
                sheet.folder = None;
                found
            } else {
                None
            }
        };

        if let Some(server) = server {
            self.render_sheet();
            self.load_service(server);
        }
    }

    fn select_profile(&self, name: &str) {
        self.with_sheet(|sheet| {
            sheet.profile = sheet
                .service
                .iter()
                .flat_map(|service| &service.profiles)
                .find(|profile| profile.name == name)
                .map(|profile| profile.id)
                .or(sheet.profile);
        });
        self.render_destination();
    }

    fn select_folder(&self, path: &str) {
        self.with_sheet(|sheet| {
            if sheet
                .service
                .iter()
                .flat_map(|service| &service.root_folders)
                .any(|folder| folder.path == path)
            {
                sheet.folder = Some(path.to_owned());
            }
        });
        self.render_destination();
    }

    fn submit(self: &Rc<Self>) {
        let request = {
            let state = self.state.borrow();
            let Some(sheet) = state.sheet.as_ref() else {
                return;
            };
            let Some(options) = sheet.options.as_ref() else {
                return;
            };

            let pick = sheet.kind == MediaKind::Show && options.partial_requests;

            if pick && sheet.selected.is_empty() {
                return;
            }

            let destination =
                sheet
                    .server
                    .filter(|_| !options.servers.is_empty())
                    .map(|server_id| {
                        let anime = options.details.anime;
                        let service = sheet.service.as_ref().map(|service| &service.server);

                        Destination {
                            server_id,
                            profile_id: sheet.profile,
                            root_folder: sheet.folder.clone(),
                            tags: service.map(|service| {
                                if anime {
                                    service.active_anime_tags.clone()
                                } else {
                                    service.active_tags.clone()
                                }
                            }),
                        }
                    });

            NewRequest {
                kind: sheet.kind,
                tmdb_id: sheet.tmdb_id,
                seasons: if pick {
                    SeasonSelection::Only(sheet.selected.iter().copied().collect())
                } else {
                    SeasonSelection::All
                },
                is_4k: sheet.is_4k,
                destination,
            }
        };
        let generation = self.generation.get();

        self.data(|data| {
            data.set_sheet_working(true);
            data.set_sheet_message("".into());
        });

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let (kind, tmdb_id) = (request.kind, request.tmdb_id);

        self.ctx.spawn(
            async move {
                let created = app.seerr_request(request).await?;
                let options = app.seerr_request_options(kind, tmdb_id).await?;

                Ok::<_, SeerrAppError>((created, options))
            },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                this.data(|data| data.set_sheet_working(false));

                if this.generation.get() != generation {
                    return;
                }

                match result {
                    Ok((created, options)) => {
                        this.with_sheet(|sheet| {
                            sheet.selected.clear();
                            sheet.options = Some(options);
                        });
                        this.render_sheet();
                        this.data(|data| {
                            data.set_sheet_message(
                                match created.status {
                                    RequestStatus::Approved => {
                                        "Requested and approved. Your server will fetch it."
                                    }
                                    _ => {
                                        "Requested. It now waits for approval on the Seerr server."
                                    }
                                }
                                .into(),
                            );
                        });
                        this.load_rails();
                        this.load_requests();
                    }
                    Err(error) => {
                        this.data(|data| {
                            data.set_sheet_message(sentence(&error.to_string()).into());
                        });
                    }
                }
            },
        );
    }

    fn close_sheet(&self) {
        self.generation.set(self.generation.get() + 1);
        self.state.borrow_mut().sheet = None;
        self.data(|data| data.set_sheet_open(false));
    }

    pub fn close(&self) -> bool {
        let open = self.data(|data| data.get_sheet_open()).unwrap_or(false);

        if open {
            self.close_sheet();
        }

        open
    }
}

fn default_server(servers: &[Service], is_4k: bool) -> Option<&Service> {
    let matching = servers.iter().filter(|server| server.is_4k == is_4k);

    matching
        .clone()
        .find(|server| server.is_default)
        .or_else(|| matching.clone().next())
}

fn names<'a>(items: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

pub(super) fn poster_url(path: Option<&str>) -> String {
    path.and_then(|path| tmdb_image(path, ImageSize::Poster))
        .unwrap_or_default()
}

fn subtitle(kind: MediaKind, year: Option<u16>) -> String {
    let kind = match kind {
        MediaKind::Movie => "Film",
        MediaKind::Show => "Show",
    };

    match year {
        Some(year) => format!("{kind} · {year}"),
        None => kind.to_owned(),
    }
}

fn summary_title(details: &akaru_app::seerr::MediaDetails) -> String {
    details.summary.title.clone()
}

fn coverage_label(coverage: Coverage) -> &'static str {
    match coverage {
        Coverage::Requestable => "Not requested",
        Coverage::Available => "Available",
        Coverage::Partial => "Partly available",
        Coverage::Requested => "Requested",
        Coverage::Blocklisted => "Blocked on this server",
    }
}

fn request_status(request: &UserRequest) -> &'static str {
    if request.media_status == akaru_app::seerr::Availability::Available {
        return "Available";
    }

    match request.status {
        RequestStatus::Pending => "Pending approval",
        RequestStatus::Approved => "Approved",
        RequestStatus::Declined => "Declined",
        RequestStatus::Failed => "Failed",
        RequestStatus::Completed => "Completed",
    }
}

fn seasons_text(seasons: &[u32]) -> String {
    let numbers = seasons
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");

    if seasons.len() == 1 {
        format!("Season {numbers}")
    } else {
        format!("Seasons {numbers}")
    }
}

fn method_label(method: SignInMethod) -> &'static str {
    match method {
        SignInMethod::Plex => "Plex",
        SignInMethod::Jellyfin => "Jellyfin account",
        SignInMethod::Emby => "Emby account",
        SignInMethod::Local => "Seerr account",
    }
}

fn account_line(account: &SeerrAccount) -> String {
    let name = account
        .display_name
        .clone()
        .unwrap_or_else(|| format!("user {}", account.user_id));

    format!("{name} on {}", account.title)
}

fn abilities(account: &SeerrAccount) -> String {
    let films = account.can_request(MediaKind::Movie);
    let shows = account.can_request(MediaKind::Show);

    let mut parts = vec![
        match (films, shows) {
            (true, true) => "Can request films and shows",
            (true, false) => "Can request films",
            (false, true) => "Can request shows",
            (false, false) => "Cannot make requests",
        }
        .to_owned(),
    ];

    match (
        account.can_request_4k(MediaKind::Movie),
        account.can_request_4k(MediaKind::Show),
    ) {
        (true, true) => parts.push("4K".to_owned()),
        (true, false) => parts.push("4K films".to_owned()),
        (false, true) => parts.push("4K shows".to_owned()),
        (false, false) => {}
    }

    if account.advanced() {
        parts.push("chooses server, quality and folder".to_owned());
    }

    parts.join(" · ")
}

fn sentence(text: &str) -> String {
    let mut characters = text.chars();

    let mut sentence = characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect::<String>())
        .unwrap_or_default();

    if !sentence.ends_with('.') {
        sentence.push('.');
    }

    sentence
}

#[cfg(test)]
mod tests {
    use akaru_app::seerr::{Permissions, Product, SeerrAccount, SignInMethod};

    use super::{abilities, seasons_text, sentence};

    #[test]
    fn abilities_read_like_a_sentence() {
        let account = SeerrAccount {
            server: "https://requests.example.invalid/".into(),
            title: "Requests".into(),
            product: Product::Jellyseerr,
            method: SignInMethod::Local,
            user_id: 3,
            display_name: Some("Ana".into()),
            permissions: Permissions(32 + 4096 + 8192),
            movie_4k: false,
            series_4k: true,
            partial_requests: true,
        };

        assert_eq!(
            abilities(&account),
            "Can request films and shows · 4K shows · chooses server, quality and folder"
        );
        assert_eq!(seasons_text(&[2]), "Season 2");
        assert_eq!(seasons_text(&[1, 3]), "Seasons 1, 3");
        assert_eq!(
            sentence("the server answered HTTP 500"),
            "The server answered HTTP 500."
        );
    }
}
