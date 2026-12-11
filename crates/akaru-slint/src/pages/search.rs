use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    SearchFilters, SearchHit, SearchResponse, SearchScope, SearchSource, seerr::MediaKind,
};
use akaru_focus::{Flow, Focus, Key, Row, RowId};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, FieldFocus, Ids, SearchData, SearchRow,
    cards::kind_name,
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

#[derive(Clone)]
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

fn scopes(ctx: &Context, initial: &SearchScope) -> Vec<(SharedString, SearchScope)> {
    let mut scopes = [
        ("All sources", SearchScope::All),
        ("Local library", SearchScope::Library),
        ("Media servers", SearchScope::Servers),
        ("AniList anime", SearchScope::Anime),
        ("AniList manga", SearchScope::Manga),
        ("Installed extensions", SearchScope::Extensions),
    ]
    .into_iter()
    .map(|(label, scope)| (SharedString::from(label), scope))
    .collect::<Vec<_>>();

    if matches!(ctx.app.seerr_account(), Ok(Some(_))) {
        scopes.push(("Request with Seerr".into(), SearchScope::Requests));
    }

    if let Ok(servers) = ctx.app.servers() {
        scopes.extend(
            servers
                .into_iter()
                .map(|server| (server.name.into(), SearchScope::Server(server.id))),
        );
    }
    if let SearchScope::Server(id) = initial
        && !scopes.iter().any(|(_, scope)| scope == initial)
    {
        scopes.push((id.as_str().into(), initial.clone()));
    }

    scopes
}

pub struct SearchController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    initial: SearchFilters,
    scopes: Vec<(SharedString, SearchScope)>,
    entries: RefCell<Vec<Entry>>,
    timer: Timer,
    task: RefCell<Option<tokio::task::AbortHandle>>,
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
        let source = scopes
            .iter()
            .position(|(_, option)| option == scope)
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
            initial: filters.clone(),
            scopes,
            entries: RefCell::default(),
            timer: Timer::default(),
            task: RefCell::default(),
            restore: Cell::new(None),
            generation: Cell::new(0),
        });
        let data = ui.global::<SearchData>();
        let labels = this
            .scopes
            .iter()
            .map(|(label, _)| label.clone())
            .collect::<Vec<_>>();

        data.set_sources(ModelRc::new(VecModel::from(labels)));
        data.set_source(source as i32);
        data.set_query(filters.query.as_str().into());
        data.set_scroll(0.0);

        let weak = Rc::downgrade(&this);

        data.on_edited(move || {
            if let Some(this) = weak.upgrade() {
                this.begin(false);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_source_changed(move || {
            if let Some(this) = weak.upgrade() {
                this.begin(true);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_open_row(move |index| {
            if let Some(this) = weak.upgrade() {
                this.select(index);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_submitted(move || {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                let data = ui.global::<SearchData>();
                let selected = data.get_selected();

                if selected >= 0 {
                    this.select(selected);
                } else if this.timer.running() {
                    this.timer.stop();
                    this.run();
                }
            }
        });

        this.begin(true);

        this
    }

    fn query(&self, ui: &AppWindow) -> Query {
        let data = ui.global::<SearchData>();
        let mut filters = self.initial.clone();
        let index = data.get_source() as usize;
        let scope = self
            .scopes
            .get(index)
            .map(|(_, scope)| scope.clone())
            .unwrap_or_default();

        filters.query = data.get_query().to_string();

        Query { filters, scope }
    }

    fn begin(self: &Rc<Self>, immediate: bool) {
        self.cancel();
        self.entries.borrow_mut().clear();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SearchData>();
        let empty = data.get_query().trim().is_empty();

        data.set_rows(ModelRc::default());
        data.set_selected(-1);
        data.set_scroll(0.0);
        data.set_notice("".into());
        data.set_status(
            if empty {
                "Enter a title to search your sources."
            } else {
                "Searching…"
            }
            .into(),
        );

        if empty {
            return;
        }

        if immediate {
            self.run();
        } else {
            let weak = Rc::downgrade(self);

            self.timer.start(TimerMode::SingleShot, DEBOUNCE, move || {
                if let Some(this) = weak.upgrade() {
                    this.run();
                }
            });
        }
    }

    fn run(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let query = self.query(&ui);
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();

        let task = self.ctx.spawn(
            async move { app.search(query.filters, query.scope).await },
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
                let data = ui.global::<SearchData>();

                match result {
                    Ok(response) => {
                        let (entries, status, notice) = entries(response);
                        let model = rows(&entries);
                        let selected = move_selection(&model, -1, 1);

                        this.entries.replace(entries);
                        data.set_status(status.into());
                        data.set_notice(notice.into());
                        data.set_rows(model);
                        data.set_selected(selected);
                    }
                    Err(error) => data.set_status(error.to_string().into()),
                }

                if let Some(saved) = this.restore.take() {
                    data.set_scroll(saved.scroll);
                }
            },
        );

        self.task.replace(Some(task));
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

impl Controller for SearchController {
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
            data.set_selected(move_selection(
                &data.get_rows(),
                data.get_selected(),
                direction,
            ));
            return Some(true);
        }

        if data.get_field_active() && pressed.focus_key() == Key::Tab {
            ui.invoke_reclaim_keys();
            return None;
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
    }
}
