use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::{
    AniListFormat, AniListKind, AniListReleaseStatus, AniListSeason, BrowseSearchPage,
    SearchFilters, SearchHit, SearchOrder, SearchResponse, SearchScope, SearchSource,
    ServerBackend, TitleKind, seerr::MediaKind,
};
use akaru_focus::{Flow, Focus, Key, Row, RowId};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, FieldFocus, HoverCard, Ids, Poster, SearchCard, SearchData, SearchFacet, SearchRow,
    artwork::Kind,
    cards::{Fetch, kind_name},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, Saved, seerr},
};

const FIELD_ROW: RowId = RowId(1);
const DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub(crate) struct Entry {
    pub row: SearchRow,
    pub page: Option<Page>,
    pub request: Option<(MediaKind, u32)>,
}

impl Entry {
    pub fn heading(title: &str) -> Self {
        Self {
            row: SearchRow {
                title: title.into(),
                kind: "group".into(),
                ..Default::default()
            },
            page: None,
            request: None,
        }
    }

    pub fn page(title: &str, detail: &str, kind: &str, page: Page) -> Self {
        Self {
            row: SearchRow {
                title: title.into(),
                detail: detail.into(),
                kind: kind.into(),
                ..Default::default()
            },
            page: Some(page),
            request: None,
        }
    }

    pub fn request(title: &str, detail: &str, kind: MediaKind, tmdb_id: u32) -> Self {
        Self {
            row: SearchRow {
                title: title.into(),
                detail: detail.into(),
                kind: "request".into(),
                ..Default::default()
            },
            page: None,
            request: Some((kind, tmdb_id)),
        }
    }

    pub fn open_request(&self, ui: &AppWindow) -> bool {
        let Some((kind, tmdb_id)) = self.request else {
            return false;
        };

        seerr::open_request(ui, kind, tmdb_id);
        true
    }
}

pub(crate) fn entries(response: SearchResponse) -> (Vec<Entry>, String, String) {
    let count: usize = response.groups.iter().map(|group| group.hits.len()).sum();
    let groups = response
        .groups
        .into_iter()
        .flat_map(|group| {
            let heading = Entry::heading(&source_name(&group.source));

            std::iter::once(heading).chain(group.hits.into_iter().filter_map(|hit| match hit {
                SearchHit::Title { card, route } => {
                    let kind = kind_name(card.kind);
                    let detail = if card.year == 0 {
                        kind.to_owned()
                    } else {
                        format!("{kind} · {}", card.year)
                    };
                    let page = Page::from_route(route).ok()?;

                    Some(Entry::page(
                        &card.title,
                        &detail,
                        if kind == "Manga" { "manga" } else { "title" },
                        page,
                    ))
                }
                SearchHit::Extension { id, name, kind } => Some(Entry::page(
                    &name,
                    &kind,
                    "extension",
                    Page::InstalledExtension(id),
                )),
                SearchHit::Request(summary) => Some(Entry::request(
                    &summary.title,
                    &seerr::request_detail(&summary),
                    summary.kind,
                    summary.tmdb_id,
                )),
            }))
        })
        .collect();
    let unavailable = response
        .failures
        .iter()
        .map(|failure| source_name(&failure.source))
        .collect::<Vec<_>>();
    let status = match (count, unavailable.is_empty()) {
        (0, true) => "No titles or extensions match your search.".to_owned(),
        (0, false) => "No results from the available sources.".to_owned(),
        (1, _) => "1 result".to_owned(),
        (count, _) => format!("{count} results"),
    };
    let notice = if unavailable.is_empty() {
        String::new()
    } else {
        format!("Unavailable: {}", unavailable.join(", "))
    };

    (groups, status, notice)
}

fn source_name(source: &SearchSource) -> String {
    match source {
        SearchSource::LocalLibrary => "Local library".to_owned(),
        SearchSource::Server { name, .. } => name.clone(),
        SearchSource::AniListAnime => "AniList · Anime".to_owned(),
        SearchSource::AniListManga => "AniList · Manga".to_owned(),
        SearchSource::InstalledExtensions => "Installed extensions".to_owned(),
        SearchSource::MediaServers => "Media servers".to_owned(),
        SearchSource::Requests => "Request with Seerr".to_owned(),
    }
}

pub(crate) fn rows(entries: &[Entry]) -> ModelRc<SearchRow> {
    let mut offset = 0;

    let rows = entries
        .iter()
        .map(|entry| {
            let mut row = entry.row.clone();

            let height = if row.kind == "group" { 34 } else { 58 };

            row.offset = offset;
            offset += height;
            row
        })
        .collect::<Vec<_>>();

    ModelRc::new(VecModel::from(rows))
}

pub(crate) fn move_selection(model: &ModelRc<SearchRow>, selected: i32, direction: i32) -> i32 {
    let count = model.row_count() as i32;
    let first = if selected < 0 && direction < 0 {
        count - 1
    } else {
        selected + direction
    };
    let candidates = std::iter::successors(Some(first), |index| Some(index + direction));

    candidates
        .take_while(|index| (0..count).contains(index))
        .find(|index| {
            model
                .row_data(*index as usize)
                .is_some_and(|row| row.kind != "group")
        })
        .unwrap_or(selected)
}

pub(crate) fn keyboard_step(key: Key) -> Option<i32> {
    match key {
        Key::Up => Some(-1),
        Key::Down => Some(1),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Query {
    filters: SearchFilters,
    scope: SearchScope,
}

impl Query {
    fn page(self) -> Page {
        Page::Search {
            filters: self.filters,
            scope: self.scope,
        }
    }
}

pub(crate) fn query_page(query: &str, scope: SearchScope) -> Page {
    Query {
        filters: SearchFilters {
            query: query.to_owned(),
            ..Default::default()
        },
        scope,
    }
    .page()
}

fn starting_scope(scope: &SearchScope, query: &str, has_server: bool) -> SearchScope {
    match scope {
        SearchScope::All if query.trim().is_empty() && has_server => SearchScope::Servers,
        SearchScope::All if query.trim().is_empty() => SearchScope::Anime,
        _ => scope.clone(),
    }
}

fn scopes(ctx: &Context, initial: &SearchScope) -> Vec<(SharedString, SearchScope)> {
    let mut scopes = [
        ("AniList · Anime", SearchScope::Anime),
        ("AniList · Manga", SearchScope::Manga),
        ("All sources", SearchScope::All),
        ("Local library", SearchScope::Library),
        ("Media servers", SearchScope::Servers),
        ("Installed extensions", SearchScope::Extensions),
    ]
    .into_iter()
    .map(|(label, scope)| (SharedString::from(label), scope))
    .collect::<Vec<_>>();

    if matches!(ctx.app.seerr_account(), Ok(Some(_))) {
        scopes.push(("Request with Seerr".into(), SearchScope::Requests));
    }

    if let Ok(servers) = ctx.app.servers() {
        scopes.extend(servers.into_iter().map(|server| {
            let provider = match server.backend {
                ServerBackend::Plex => "Plex",
                ServerBackend::Jellyfin => "Jellyfin",
                ServerBackend::Emby => "Emby",
            };
            (
                format!("{provider} · {}", server.name).into(),
                SearchScope::Server(server.id),
            )
        }));
    }
    if let SearchScope::Server(id) = initial
        && !scopes.iter().any(|(_, scope)| scope == initial)
    {
        scopes.push((id.as_str().into(), initial.clone()));
    }

    scopes
}

const GENRES: &[&str] = &[
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Fantasy",
    "Horror",
    "Mystery",
    "Romance",
    "Sci-Fi",
    "Slice of Life",
    "Sports",
    "Supernatural",
    "Thriller",
];
const BROWSE_TTL: Duration = Duration::from_secs(300);
const BROWSE_CACHE_SIZE: usize = 16;

#[derive(Clone, Copy)]
enum Facet {
    Order,
    Genre,
    Tag,
    Format,
    Kind,
    Season,
    Year,
    Release,
    Score,
}

fn options(values: impl IntoIterator<Item = impl Into<SharedString>>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values.into_iter().map(Into::into).collect::<Vec<_>>(),
    ))
}

const ANIME_FORMATS: &[(&str, AniListFormat)] = &[
    ("TV", AniListFormat::Tv),
    ("TV Short", AniListFormat::TvShort),
    ("Movie", AniListFormat::Movie),
    ("Special", AniListFormat::Special),
    ("OVA", AniListFormat::Ova),
    ("ONA", AniListFormat::Ona),
    ("Music", AniListFormat::Music),
];
const MANGA_FORMATS: &[(&str, AniListFormat)] = &[
    ("Manga", AniListFormat::Manga),
    ("Novel", AniListFormat::Novel),
    ("One-shot", AniListFormat::OneShot),
];
const ORDERS: &[(&str, SearchOrder)] = &[
    ("Highest score", SearchOrder::Score),
    ("Popularity", SearchOrder::Popular),
    ("Trending", SearchOrder::Trending),
    ("Newest", SearchOrder::Newest),
    ("Title A–Z", SearchOrder::Title),
];
const SEASONS: &[(&str, AniListSeason)] = &[
    ("Winter", AniListSeason::Winter),
    ("Spring", AniListSeason::Spring),
    ("Summer", AniListSeason::Summer),
    ("Fall", AniListSeason::Fall),
];
const RELEASES: &[(&str, AniListReleaseStatus)] = &[
    ("Releasing", AniListReleaseStatus::Releasing),
    ("Finished", AniListReleaseStatus::Finished),
    ("Not yet released", AniListReleaseStatus::NotYetReleased),
    ("Hiatus", AniListReleaseStatus::Hiatus),
    ("Cancelled", AniListReleaseStatus::Cancelled),
];
const KINDS: &[(&str, TitleKind)] = &[
    ("Movies", TitleKind::Movie),
    ("TV shows", TitleKind::Show),
    ("Anime", TitleKind::Anime),
    ("Manga", TitleKind::Manga),
];

struct CachedBrowse {
    query: Query,
    page: u16,
    at: Instant,
    found: BrowseSearchPage,
}

enum Found {
    Browse(BrowseSearchPage),
    Search(SearchResponse),
}

pub struct SearchController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    filters: RefCell<SearchFilters>,
    scopes: Vec<(SharedString, SearchScope)>,
    facets: RefCell<Vec<Facet>>,
    genres: RefCell<Vec<String>>,
    tags: RefCell<Vec<String>>,
    entries: RefCell<Vec<Entry>>,
    cards: Rc<VecModel<SearchCard>>,
    previews: RefCell<HashMap<akaru_app::AniListId, akaru_app::Card>>,
    cache: RefCell<VecDeque<CachedBrowse>>,
    next: Cell<u16>,
    timer: Timer,
    task: RefCell<Option<tokio::task::AbortHandle>>,
    facet_task: RefCell<Option<tokio::task::AbortHandle>>,
    facets_started: Cell<bool>,
    restore: Cell<Option<Saved>>,
    generation: Cell<u64>,
}

impl SearchController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        filters: &SearchFilters,
        scope: &SearchScope,
    ) -> Rc<Self> {
        let scopes = scopes(ctx, scope);
        let has_server = ctx.app.servers().is_ok_and(|servers| !servers.is_empty());
        let scope = if ctx.app.is_offline_mode() {
            scope.clone()
        } else {
            starting_scope(scope, &filters.query, has_server)
        };

        let source = scopes
            .iter()
            .position(|(_, option)| *option == scope)
            .unwrap_or_default();
        let mut focus = PageFocus::with_chrome(
            ui,
            focus::section(ui.global::<Ids>().get_search()),
            Exit::ToRail,
        );

        focus.set_rows([Row::new(FIELD_ROW, Flow::Horizontal, focus::indexed(1))]);

        let this = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(focus),
            filters: RefCell::new(filters.clone()),
            scopes,
            facets: RefCell::default(),
            genres: RefCell::new(GENRES.iter().map(|genre| (*genre).to_owned()).collect()),
            tags: RefCell::default(),
            entries: RefCell::default(),
            cards: Rc::new(VecModel::default()),
            previews: RefCell::default(),
            cache: RefCell::default(),
            next: Cell::new(1),
            timer: Timer::default(),
            task: RefCell::default(),
            facet_task: RefCell::default(),
            facets_started: Cell::new(false),
            restore: Cell::new(None),
            generation: Cell::new(0),
        });
        let data = ui.global::<SearchData>();

        data.set_sources(options(this.scopes.iter().map(|(label, _)| label.clone())));
        data.set_source(source as i32);
        data.set_query(filters.query.as_str().into());
        data.set_cards(ModelRc::from(this.cards.clone()));
        data.set_scroll(0.0);

        macro_rules! callback {
            ($name:ident, |$controller:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(&this);
                data.$name(move |$($arg),*| {
                    if let Some($controller) = weak.upgrade() { $body; }
                });
            }};
        }

        callback!(on_edited, |this| this.begin(false));
        callback!(on_source_changed, |this| this.change_source());
        callback!(on_facet_changed, |this, index, option| this
            .change_facet(index, option));
        callback!(on_adult_changed, |this, adult| {
            this.filters.borrow_mut().include_adult = Some(adult);
            this.begin(false);
        });
        callback!(on_reset, |this| {
            this.filters.replace(SearchFilters::default());
            this.begin(false);
        });
        callback!(on_more, |this| {
            if let Some(ui) = this.ctx.ui.upgrade() {
                let data = ui.global::<SearchData>();
                if data.get_has_more() && !data.get_busy() {
                    this.run(this.next.get());
                }
            }
        });
        callback!(on_visible_cards, |this, start, end| this.warm(start, end));
        callback!(on_discover, |this| this.ctx.open(Page::Discover));
        callback!(on_manage_sources, |this| {
            this.ctx
                .open(Page::Settings(akaru_app::SettingsTab::MediaServers));
        });
        callback!(on_open_row, |this, index| this.select(index));
        callback!(on_submitted, |this| {
            if let Some(ui) = this.ctx.ui.upgrade() {
                let data = ui.global::<SearchData>();
                if this.timer.running() {
                    this.timer.stop();
                    this.run(1);
                } else if data.get_selected() >= 0 {
                    this.select(data.get_selected());
                } else if this.cards.row_count() > 0 {
                    this.select(0);
                }
            }
        });

        this.begin(true);
        this
    }

    fn query(&self, ui: &AppWindow) -> Query {
        let data = ui.global::<SearchData>();
        let mut filters = self.filters.borrow().clone();
        let scope = self
            .scopes
            .get(data.get_source() as usize)
            .map(|(_, scope)| scope.clone())
            .unwrap_or_default();

        filters.query = data.get_query().to_string();
        Query { filters, scope }
    }

    fn change_source(self: &Rc<Self>) {
        let mut filters = self.filters.borrow_mut();

        filters.kinds.clear();
        filters.format = None;
        filters.tag = None;
        filters.season = None;
        filters.release = None;
        filters.order = SearchOrder::Relevant;
        filters.minimum_score = None;
        drop(filters);
        self.begin(false);
    }

    fn render_facets(&self, ui: &AppWindow, query: &Query) {
        let data = ui.global::<SearchData>();
        let filters = &query.filters;
        let ani = anilist_kind(&query.scope);
        let extensions = query.scope == SearchScope::Extensions;

        data.set_ani_filters(ani.is_some());
        data.set_adult(filters.include_adult.unwrap_or(false));

        let mut kinds = Vec::new();
        let mut visible = Vec::new();

        let mut add = |facet, icon: &str, values, selection| {
            kinds.push(facet);
            visible.push(SearchFacet {
                options: values,
                icon: icon.into(),
                selection,
            });
        };

        if !extensions {
            let empty = query.filters.query.trim().is_empty();
            let order = available_orders(&query.scope, empty);
            let default = if ani.is_some() && empty {
                "Highest score"
            } else {
                "Best match"
            };

            add(
                Facet::Order,
                "sort",
                choices(default, &order),
                index_of(&order, Some(filters.order)),
            );
            if query.scope != SearchScope::Requests {
                let genres = self.available_genres(ani.is_some());

                add(
                    Facet::Genre,
                    "genre",
                    names("All genres", &genres),
                    string_index(&genres, filters.genres.first()),
                );
            }
            if let Some(ani) = ani {
                let tags = self.tags.borrow();

                add(
                    Facet::Tag,
                    "tag",
                    names("All tags", &tags),
                    string_index(&tags, filters.tag.as_ref()),
                );

                let formats = formats(ani);

                add(
                    Facet::Format,
                    "format",
                    choices("All formats", formats),
                    index_of(formats, filters.format),
                );
                if ani == AniListKind::Anime {
                    add(
                        Facet::Season,
                        "season",
                        choices("All seasons", SEASONS),
                        index_of(SEASONS, filters.season),
                    );
                }
            } else {
                let kinds = title_kinds(&query.scope);

                add(
                    Facet::Kind,
                    "format",
                    choices("All formats", &kinds),
                    index_of(&kinds, filters.kinds.first().copied()),
                );
            }

            let years = years(filters.year);

            add(
                Facet::Year,
                "year",
                names(
                    "Any year",
                    &years.iter().map(u16::to_string).collect::<Vec<_>>(),
                ),
                years
                    .iter()
                    .position(|year| Some(*year) == filters.year)
                    .map_or(0, |i| i as i32 + 1),
            );
            if ani.is_some() {
                add(
                    Facet::Release,
                    "release",
                    choices("All statuses", RELEASES),
                    index_of(RELEASES, filters.release),
                );
            }
            if supports_score(&query.scope) {
                add(
                    Facet::Score,
                    "score",
                    choices("All scores", SCORES),
                    index_of(SCORES, filters.minimum_score),
                );
            }
        }

        let selected = visible.iter().filter(|facet| facet.selection > 0).count() as i32;

        data.set_active_filters(selected + i32::from(data.get_ani_filters() && data.get_adult()));
        self.facets.replace(kinds);
        data.set_facets(ModelRc::new(VecModel::from(visible)));
    }

    fn available_genres(&self, catalog: bool) -> Vec<String> {
        let mut genres = self.genres.borrow().clone();

        if !catalog {
            genres.extend(
                [
                    "Animation",
                    "Crime",
                    "Documentary",
                    "Family",
                    "History",
                    "Reality",
                    "War",
                    "Western",
                ]
                .map(str::to_owned),
            );
        }
        genres.sort_unstable();
        genres.dedup();
        genres
    }

    fn change_facet(self: &Rc<Self>, index: i32, option: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some(facet) = self.facets.borrow().get(index as usize).copied() else {
            return;
        };
        let scope = self.query(&ui).scope;
        let selection = usize::try_from(option - 1).unwrap_or(usize::MAX);
        let mut filters = self.filters.borrow_mut();
        let ani = anilist_kind(&scope);

        match facet {
            Facet::Order => {
                let empty = ui.global::<SearchData>().get_query().trim().is_empty();

                filters.order =
                    pick(&available_orders(&scope, empty), selection).unwrap_or_default();
            }
            Facet::Genre => {
                filters.genres = self
                    .available_genres(ani.is_some())
                    .get(selection)
                    .cloned()
                    .into_iter()
                    .collect()
            }
            Facet::Tag => filters.tag = self.tags.borrow().get(selection).cloned(),
            Facet::Format => filters.format = ani.and_then(|kind| pick(formats(kind), selection)),
            Facet::Kind => {
                filters.kinds = pick(&title_kinds(&scope), selection).into_iter().collect()
            }
            Facet::Season => filters.season = pick(SEASONS, selection),
            Facet::Year => filters.year = years(filters.year).get(selection).copied(),
            Facet::Release => filters.release = pick(RELEASES, selection),
            Facet::Score => filters.minimum_score = pick(SCORES, selection),
        }
        drop(filters);
        self.begin(false);
    }

    fn load_facets(self: &Rc<Self>) {
        if self.facets_started.replace(true) || self.ctx.app.is_offline_mode() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move { app.anilist_search_facets().await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Ok((genres, mut tags)) = result else {
                    return;
                };

                tags.sort_unstable_by_key(|tag| tag.to_lowercase());
                tags.dedup();
                this.tags.replace(tags);
                if !genres.is_empty() {
                    this.genres.replace(genres);
                }
                if let Some(ui) = this.ctx.ui.upgrade() {
                    this.render_facets(&ui, &this.query(&ui));
                }
            },
        );

        self.facet_task.replace(Some(task));
    }

    fn begin(self: &Rc<Self>, immediate: bool) {
        self.cancel();
        self.entries.borrow_mut().clear();
        self.cards.set_vec(Vec::new());
        self.previews.borrow_mut().clear();
        self.next.set(2);

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        ui.global::<HoverCard>().set_open(false);

        let data = ui.global::<SearchData>();
        let query = self.query(&ui);
        let has_text = !query.filters.query.trim().is_empty();
        let ani = anilist_kind(&query.scope);

        data.set_rows(ModelRc::default());
        data.set_selected(-1);
        data.set_selected_card(-1);
        data.set_scroll(0.0);
        data.set_has_more(false);
        data.set_busy(false);
        data.set_notice("".into());
        data.set_heading(heading(&query).into());
        self.render_facets(&ui, &query);

        if ani.is_some() && self.ctx.app.is_offline_mode() {
            data.set_status("Go online to search AniList, or choose Local library.".into());
            return;
        }
        if ani.is_none() && !has_text {
            data.set_status(
                if query.scope == SearchScope::Servers {
                    "Enter a title to search your libraries."
                } else {
                    "Enter a title to search this source."
                }
                .into(),
            );
            return;
        }
        data.set_busy(true);
        data.set_status(
            if has_text {
                "Searching…"
            } else {
                "Finding titles…"
            }
            .into(),
        );
        if immediate {
            self.run(1);
        } else {
            let weak = Rc::downgrade(self);

            self.timer.start(TimerMode::SingleShot, DEBOUNCE, move || {
                if let Some(this) = weak.upgrade() {
                    this.run(1);
                }
            });
        }
    }

    fn run(self: &Rc<Self>, page: u16) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SearchData>();
        let query = self.query(&ui);
        let mode = anilist_kind(&query.scope);
        let cached = self
            .cache
            .borrow()
            .iter()
            .find(|saved| {
                saved.query == query && saved.page == page && saved.at.elapsed() < BROWSE_TTL
            })
            .map(|saved| saved.found.clone());

        if let Some(found) = cached {
            self.receive(&ui, query, page, Ok(Found::Browse(found)), false);
            return;
        }
        data.set_busy(true);
        data.set_notice("".into());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();
        let searched = query.clone();

        let task = self.ctx.spawn(
            async move {
                if let Some(kind) = mode {
                    app.browse_search_anilist(&searched.filters, kind, page)
                        .await
                        .map(Found::Browse)
                        .map_err(|_| {
                            "AniList couldn’t load results. Try again in a moment.".to_owned()
                        })
                } else {
                    app.search(searched.filters, searched.scope)
                        .await
                        .map(Found::Search)
                        .map_err(|error| error.to_string())
                }
            },
            move |result| {
                let Some(this) = weak
                    .upgrade()
                    .filter(|this| this.generation.get() == generation)
                else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };

                this.receive(&ui, query, page, result, true);
                if mode.is_some() {
                    this.load_facets();
                }
            },
        );

        self.task.replace(Some(task));
    }

    fn receive(
        &self,
        ui: &AppWindow,
        query: Query,
        page: u16,
        result: Result<Found, String>,
        store: bool,
    ) {
        let data = ui.global::<SearchData>();

        data.set_busy(false);
        match result {
            Ok(Found::Browse(found)) => {
                if store {
                    let mut cache = self.cache.borrow_mut();

                    if cache.len() >= BROWSE_CACHE_SIZE {
                        cache.pop_front();
                    }
                    cache.push_back(CachedBrowse {
                        query,
                        page,
                        at: Instant::now(),
                        found: found.clone(),
                    });
                }

                let mut seen = self
                    .entries
                    .borrow()
                    .iter()
                    .filter_map(|entry| entry.page.clone())
                    .collect::<Vec<_>>();

                for hit in found.hits {
                    let Ok(target) = Page::from_route(hit.route) else {
                        continue;
                    };

                    if seen.contains(&target) {
                        continue;
                    }
                    seen.push(target.clone());
                    if let Page::Title(akaru_app::TitleKey::AniList(id)) = &target {
                        self.previews.borrow_mut().insert(*id, hit.card.clone());
                    }

                    let mut poster = self.ctx.cards.poster(&hit.card, Fetch::Later);

                    poster.releasing = hit.releasing;
                    poster.alt_title = hit.alternate_title.unwrap_or_default().into();
                    poster.season = caption(hit.season, &hit.card);
                    poster.action = if hit.card.kind == TitleKind::Manga {
                        "Read"
                    } else {
                        "Watch"
                    }
                    .into();
                    if let Some(progress) = hit.tracked_progress {
                        poster.progress_text = if hit.card.episode_count > 0 {
                            format!("{progress}/{}", hit.card.episode_count)
                        } else {
                            progress.to_string()
                        }
                        .into();
                        if hit.card.episode_count > 0 {
                            poster.progress =
                                (progress as f32 / hit.card.episode_count as f32).min(1.0);
                        }
                    }

                    let entry = Entry::page(&hit.card.title, &poster.season, "title", target);

                    self.push(entry, poster);
                }
                self.next.set(page.saturating_add(1));
                data.set_has_more(found.has_more && page < u16::MAX);
                data.set_status(
                    if self.cards.row_count() == 0 {
                        "No titles match these filters."
                    } else {
                        ""
                    }
                    .into(),
                );
            }
            Ok(Found::Search(mut response)) => {
                sort_hits(&mut response, query.filters.order);

                let notice = entries_notice(&response);

                for group in response.groups {
                    let source = source_name(&group.source);
                    for hit in group.hits {
                        match hit {
                            SearchHit::Title { card, route } => {
                                let Ok(target) = Page::from_route(route) else {
                                    continue;
                                };

                                if let Page::Title(akaru_app::TitleKey::AniList(id)) = &target {
                                    self.previews.borrow_mut().insert(*id, (*card).clone());
                                }

                                let mut poster = self.ctx.cards.poster(&card, Fetch::Later);
                                let year = if card.year == 0 {
                                    "".to_owned()
                                } else {
                                    format!("{} · ", card.year)
                                };

                                poster.season = format!("{year}{source}").into();
                                poster.action = "Open".into();

                                let entry =
                                    Entry::page(&card.title, &poster.season, "title", target);

                                self.push(entry, poster);
                            }
                            SearchHit::Extension { id, name, kind } => {
                                let entry = Entry::page(
                                    &name,
                                    &kind,
                                    "extension",
                                    Page::InstalledExtension(id),
                                );

                                self.push(
                                    entry,
                                    Poster {
                                        title: name.into(),
                                        season: kind.into(),
                                        action: "Open".into(),
                                        ..Default::default()
                                    },
                                );
                            }
                            SearchHit::Request(summary) => {
                                let detail = seerr::request_detail(&summary);
                                let entry = Entry::request(
                                    &summary.title,
                                    &detail,
                                    summary.kind,
                                    summary.tmdb_id,
                                );
                                let url = seerr::poster_url(summary.poster_path.as_deref());
                                let cover = self.ctx.cards.artwork.cached(&url);

                                self.push(
                                    entry,
                                    Poster {
                                        title: summary.title.into(),
                                        season: detail.into(),
                                        cover_url: url.into(),
                                        cover,
                                        action: "View request".into(),
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                    }
                }

                let count = self.cards.row_count();

                data.set_status(
                    match count {
                        0 => "No results match this search.".to_owned(),
                        1 => "1 result".to_owned(),
                        _ => format!("{count} results"),
                    }
                    .into(),
                );
                data.set_notice(notice.into());
            }
            Err(error) if page > 1 => data.set_notice(error.into()),
            Err(error) => data.set_status(error.into()),
        }
        data.set_rows(rows(&self.entries.borrow()));
        if page == 1 {
            if self.cards.row_count() > 0 {
                data.set_result_revision(data.get_result_revision().wrapping_add(1));
            }
            self.warm(0, 24);
            if data.get_query().trim() != "" && self.cards.row_count() > 0 {
                data.set_selected(0);
            }
        }
        if let Some(saved) = self.restore.take() {
            data.set_scroll(saved.scroll);
        }
    }

    fn push(&self, entry: Entry, mut poster: Poster) {
        let row = self.entries.borrow().len() as i32;

        poster.id = row;
        self.entries.borrow_mut().push(entry);
        self.cards.push(SearchCard { row, poster });
    }

    fn warm(&self, start: i32, end: i32) {
        for index in start.max(0)..end.min(self.cards.row_count() as i32) {
            if let Some(card) = self.cards.row_data(index as usize)
                && card.poster.cover.size().width == 0
            {
                self.ctx
                    .cards
                    .artwork
                    .request(&card.poster.cover_url, Kind::Cover);
            }
        }
    }

    fn cancel(&self) {
        self.timer.stop();
        self.generation.set(self.generation.get().wrapping_add(1));
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn select(&self, index: i32) {
        let Some(entry) = self.entries.borrow().get(index as usize).cloned() else {
            return;
        };
        if let Some(page) = entry.page {
            self.ctx.open(page);
        } else if let Some(ui) = self.ctx.ui.upgrade() {
            entry.open_request(&ui);
        }
    }
}

const SCORES: &[(&str, u8)] = &[("9.0+", 90), ("8.0+", 80), ("7.0+", 70), ("6.0+", 60)];

fn formats(kind: AniListKind) -> &'static [(&'static str, AniListFormat)] {
    if kind == AniListKind::Anime {
        ANIME_FORMATS
    } else {
        MANGA_FORMATS
    }
}

fn anilist_kind(scope: &SearchScope) -> Option<AniListKind> {
    match scope {
        SearchScope::Anime => Some(AniListKind::Anime),
        SearchScope::Manga => Some(AniListKind::Manga),
        _ => None,
    }
}

fn supports_score(scope: &SearchScope) -> bool {
    !matches!(
        scope,
        SearchScope::Servers | SearchScope::Server(_) | SearchScope::Extensions
    )
}

fn available_orders(scope: &SearchScope, empty: bool) -> Vec<(&'static str, SearchOrder)> {
    let is_ani = anilist_kind(scope).is_some();
    ORDERS
        .iter()
        .copied()
        .filter(|(_, order)| match order {
            SearchOrder::Score => supports_score(scope) && !(empty && is_ani),
            SearchOrder::Popular | SearchOrder::Trending => is_ani,
            _ => true,
        })
        .collect()
}

fn title_kinds(scope: &SearchScope) -> Vec<(&'static str, TitleKind)> {
    KINDS
        .iter()
        .copied()
        .filter(|(_, kind)| match scope {
            SearchScope::Server(_) | SearchScope::Servers | SearchScope::Requests => {
                matches!(kind, TitleKind::Movie | TitleKind::Show)
            }
            _ => true,
        })
        .collect()
}

fn years(selected: Option<u16>) -> Vec<u16> {
    let current = jiff::ZonedDateTime::now().year() as u16;
    (1900..=selected.unwrap_or(0).max(current + 5))
        .rev()
        .collect()
}

fn choices<T>(label: &str, values: &[(&str, T)]) -> ModelRc<SharedString> {
    options(std::iter::once(label).chain(values.iter().map(|(name, _)| *name)))
}

fn names(label: &str, values: &[String]) -> ModelRc<SharedString> {
    options(std::iter::once(label).chain(values.iter().map(String::as_str)))
}

fn index_of<T: PartialEq>(values: &[(&str, T)], value: Option<T>) -> i32 {
    values
        .iter()
        .position(|(_, v)| Some(v) == value.as_ref())
        .map_or(0, |index| index as i32 + 1)
}

fn string_index(values: &[String], value: Option<&String>) -> i32 {
    values
        .iter()
        .position(|v| Some(v) == value)
        .map_or(0, |index| index as i32 + 1)
}

fn pick<T: Copy>(values: &[(&str, T)], index: usize) -> Option<T> {
    values.get(index).map(|(_, value)| *value)
}

fn heading(query: &Query) -> String {
    if !query.filters.query.trim().is_empty() || anilist_kind(&query.scope).is_none() {
        return "Search".to_owned();
    }

    let kind = if query.scope == SearchScope::Manga {
        "manga"
    } else {
        "anime"
    };
    match query.filters.order {
        SearchOrder::Popular => format!("Popular {kind}"),
        SearchOrder::Trending => format!("Trending {kind}"),
        SearchOrder::Newest => format!("Newest {kind}"),
        SearchOrder::Title => format!("Browse {kind}"),
        _ => format!("Highest rated {kind}"),
    }
}

fn caption(season: Option<AniListSeason>, card: &akaru_app::Card) -> SharedString {
    match (season, card.year) {
        (_, 0) => kind_name(card.kind).into(),
        (Some(season), year) => format!("{season:?} {year}").into(),
        (_, year) => year.to_string().into(),
    }
}

fn entries_notice(response: &SearchResponse) -> String {
    let unavailable = response
        .failures
        .iter()
        .map(|failure| source_name(&failure.source))
        .collect::<Vec<_>>();
    if unavailable.is_empty() {
        String::new()
    } else {
        format!("Couldn’t search: {}", unavailable.join(", "))
    }
}

fn sort_hits(response: &mut SearchResponse, order: SearchOrder) {
    for group in &mut response.groups {
        match order {
            SearchOrder::Score => group.hits.sort_by_key(|hit| {
                std::cmp::Reverse(match hit {
                    SearchHit::Title { card, .. } => card.score,
                    SearchHit::Request(item) => Some((item.vote_average * 10.0) as u8),
                    _ => None,
                })
            }),
            SearchOrder::Newest => group.hits.sort_by_key(|hit| {
                std::cmp::Reverse(match hit {
                    SearchHit::Title { card, .. } => card.year,
                    SearchHit::Request(item) => item.year.unwrap_or_default(),
                    _ => 0,
                })
            }),
            SearchOrder::Title => group
                .hits
                .sort_by_cached_key(|hit| hit.title().to_lowercase()),
            _ => {}
        }
    }
}

impl Controller for SearchController {
    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner != 3 {
            return None;
        }
        self.entries
            .borrow()
            .get(usize::try_from(id).ok()?)?
            .page
            .clone()
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, target: Focus) -> bool {
        if self.field(target) {
            let data = ui.global::<SearchData>();

            data.set_refocus(data.get_refocus() + 1);
            return true;
        }
        false
    }

    fn field(&self, target: Focus) -> bool {
        target.section == self.focus.borrow().content() && target.row == FIELD_ROW
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<SearchData>();

        if let Some(direction) = keyboard_step(pressed.focus_key())
            && data.get_field_active()
        {
            let selected = move_selection(&data.get_rows(), data.get_selected(), direction);

            data.set_selected(selected);
            data.set_selected_card(selected);
            return Some(true);
        }
        if data.get_field_active() && pressed.focus_key() == Key::Tab {
            return Some(false);
        }
        if ui.global::<FieldFocus>().get_editing()
            && data.get_field_active()
            && matches!(pressed.focus_key(), Key::Escape | Key::GoBack)
        {
            ui.invoke_reclaim_keys();
            self.ctx.back();
            return Some(true);
        }
        data.get_field_active().then_some(false)
    }

    fn title_preview(&self, id: akaru_app::AniListId) -> Option<akaru_app::Card> {
        self.previews.borrow().get(&id).cloned()
    }

    fn artwork(&self, url: &str, image: &Image) {
        for index in 0..self.cards.row_count() {
            if let Some(mut item) = self.cards.row_data(index)
                && item.poster.cover_url == url
                && item.poster.cover.size().width == 0
            {
                item.poster.cover = image.clone();
                self.cards.set_row_data(index, item);
            }
        }
    }

    fn current_page(&self, ui: &AppWindow) -> Option<Page> {
        Some(self.query(ui).page())
    }
    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<SearchData>().get_scroll())
    }
    fn restore(&self, saved: Saved) {
        self.restore.set(Some(saved));
    }

    fn leave(&self) {
        self.cancel();
        if let Some(task) = self.facet_task.borrow_mut().take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_search_starts_on_media_servers_when_one_is_connected() {
        let chosen = [SearchScope::Library, SearchScope::Manga];

        assert_eq!(
            starting_scope(&SearchScope::All, " ", true),
            SearchScope::Servers
        );
        assert_eq!(
            starting_scope(&SearchScope::All, "", false),
            SearchScope::Anime
        );
        assert_eq!(
            starting_scope(&SearchScope::All, "orbit", true),
            SearchScope::All
        );
        for scope in chosen {
            assert_eq!(starting_scope(&scope, "", true), scope);
        }
    }
}
