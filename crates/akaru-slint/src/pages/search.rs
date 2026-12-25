use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    AniListId, Card, FILTERS, FilterView, HitIdentity, LibraryChoice, SearchArea, SearchConditions,
    SearchFacets, SearchHit, SearchMemory, SearchScope, SearchShelf, SearchSlot, SearchSort,
    SlotAnswer, Stage, StageHit, TitleKey, TitleKind, Wish, arrange,
};
use akaru_focus::{Flow, Focus, Key, Row, RowId, Target};
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, DiscordData, FieldFocus, FocusState, HoverCard, Ids, Poster, SearchData, SearchMode,
    SearchMood, SearchShelfRow, SearchSide,
    artwork::Kind,
    diff_model::sync_rows,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, Saved, seerr},
};

mod finder;
pub(crate) mod view;

pub(crate) use finder::Finder;

const FIELD: RowId = RowId(1);
const AREAS: RowId = RowId(2);
const ACTIVE: RowId = RowId(3);
const SAVED: RowId = RowId(4);
const RECENT: RowId = RowId(5);
const MOODS: RowId = RowId(6);
const BEST: RowId = RowId(7);
const SIDES: RowId = RowId(8);
const GRID: RowId = RowId(9);
const EMPTY: RowId = RowId(10);
const WORDS: RowId = RowId(11);
const TOP: RowId = RowId(12);
const TOOLBAR: RowId = RowId(13);
const SHELVES: u64 = 20;
const PANEL: u64 = 100;
const SAVE_BUTTON: i32 = 100;

const DEBOUNCE: Duration = Duration::from_millis(250);
const TOP_SAVED: usize = 3;
const FIRST_COVERS: usize = 12;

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
const MOOD_LABELS: [&str; 8] = [
    "Action",
    "Romance",
    "Fantasy",
    "Mystery",
    "Slice of Life",
    "Horror",
    "Sci-Fi",
    "Comedy",
];

pub(crate) fn query_page(query: &str, scope: SearchScope) -> Page {
    Page::Search {
        conditions: Box::new(SearchConditions::in_scope(query, &scope)),
        advanced: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Everything,
    Library,
    Only(SearchArea),
}

impl Way {
    fn label(self) -> &'static str {
        match self {
            Self::Everything => "Everything",
            Self::Library => "My library",
            Self::Only(area) => area.label(),
        }
    }

    fn of(conditions: &SearchConditions) -> Self {
        match (conditions.area, &conditions.library) {
            (SearchArea::Everything, Some(LibraryChoice::Owned)) => Self::Library,
            (SearchArea::Everything, _) => Self::Everything,
            (area, _) => Self::Only(area),
        }
    }

    fn enter(self, conditions: &mut SearchConditions) {
        if conditions.library == Some(LibraryChoice::Owned) {
            conditions.library = None;
        }

        match self {
            Self::Everything => conditions.enter(SearchArea::Everything),
            Self::Library => {
                conditions.enter(SearchArea::Everything);
                conditions.library = Some(LibraryChoice::Owned);
            }
            Self::Only(area) => conditions.enter(area),
        }
    }
}

fn ways(facets: &SearchFacets, chosen: Way) -> Vec<Way> {
    let mut ways = vec![Way::Everything, Way::Library];

    ways.extend(
        [
            SearchArea::Anime,
            SearchArea::Manga,
            SearchArea::Novels,
            SearchArea::Music,
        ]
        .into_iter()
        .filter(|area| facets.areas.contains(area))
        .map(Way::Only),
    );

    if !ways.contains(&chosen) {
        ways.push(chosen);
    }
    ways
}

fn mode(conditions: &SearchConditions, facets: &SearchFacets, advanced: bool) -> SearchMode {
    let typed = !conditions.text().is_empty();
    let broad =
        conditions.area == SearchArea::Everything && conditions.sort == SearchSort::Relevant;

    if advanced {
        SearchMode::Grid
    } else if typed && broad {
        SearchMode::Stage
    } else if typed
        || conditions.area != SearchArea::Everything
        || !conditions.active(facets).is_empty()
        || conditions.sort != SearchSort::Relevant
    {
        SearchMode::Grid
    } else {
        SearchMode::Idle
    }
}

fn sorts(slots: &[SearchSlot]) -> Vec<(SearchSort, bool)> {
    let anilist = slots
        .iter()
        .any(|slot| matches!(slot, SearchSlot::Anime | SearchSlot::Manga));

    SearchSort::ALL
        .iter()
        .filter(|sort| anilist || !matches!(sort, SearchSort::Popular | SearchSort::Trending))
        .flat_map(|sort| {
            let both = !matches!(sort, SearchSort::Relevant | SearchSort::Trending);

            std::iter::once((*sort, false)).chain(both.then_some((*sort, true)))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Help {
    #[default]
    Nothing,
    Retry,
    Reset,
    Widen,
    Clear,
}

#[derive(Default)]
struct Hits {
    all: Vec<StageHit>,
    places: BTreeMap<HitIdentity, usize>,
}

impl Hits {
    fn keep(&mut self, hit: &StageHit) -> i32 {
        let place = match self.places.get(&hit.identity) {
            Some(place) => {
                self.all[*place] = hit.clone();
                *place
            }
            None => {
                self.places.insert(hit.identity.clone(), self.all.len());
                self.all.push(hit.clone());
                self.all.len() - 1
            }
        };

        place as i32
    }

    fn get(&self, id: i32) -> Option<&StageHit> {
        self.all.get(usize::try_from(id).ok()?)
    }
}

pub struct SearchController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    conditions: RefCell<SearchConditions>,
    facets: RefCell<SearchFacets>,
    memory: RefCell<SearchMemory>,
    ways: RefCell<Vec<Way>>,
    sorts: RefCell<Vec<(SearchSort, bool)>>,
    hits: RefCell<Hits>,
    answers: RefCell<Vec<(SearchSlot, Option<Vec<StageHit>>)>>,
    more: RefCell<BTreeSet<SearchSlot>>,
    failures: RefCell<Vec<String>>,
    stage: RefCell<Stage>,
    grid: RefCell<Vec<StageHit>>,
    page: Cell<u16>,
    fresh: Cell<bool>,
    help: Cell<Help>,
    shelves: Rc<VecModel<SearchShelfRow>>,
    posters: RefCell<BTreeMap<SearchShelf, Rc<VecModel<Poster>>>>,
    cards: Rc<VecModel<Poster>>,
    sides: Rc<VecModel<SearchSide>>,
    moods: Rc<VecModel<SearchMood>>,
    finder: Finder,
    timer: Timer,
    facet_task: RefCell<Option<tokio::task::AbortHandle>>,
    restore: Cell<Option<Saved>>,
}

impl SearchController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        conditions: &SearchConditions,
        advanced: bool,
    ) -> Rc<Self> {
        let mut facets = ctx.app.search_facets();

        if facets.genres.is_empty() {
            facets.genres = GENRES.iter().map(|genre| (*genre).to_owned()).collect();
        }

        let focus = PageFocus::with_chrome(
            ui,
            focus::section(ui.global::<Ids>().get_search()),
            Exit::ToRail,
        );
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(focus),
            conditions: RefCell::new(conditions.clone()),
            facets: RefCell::new(facets),
            memory: RefCell::new(ctx.app.search_memory().unwrap_or_default()),
            ways: RefCell::default(),
            sorts: RefCell::default(),
            hits: RefCell::default(),
            answers: RefCell::default(),
            more: RefCell::default(),
            failures: RefCell::default(),
            stage: RefCell::default(),
            grid: RefCell::default(),
            page: Cell::new(1),
            fresh: Cell::new(true),
            help: Cell::default(),
            shelves: Rc::default(),
            posters: RefCell::default(),
            cards: Rc::default(),
            sides: Rc::default(),
            moods: Rc::default(),
            finder: Finder::default(),
            timer: Timer::default(),
            facet_task: RefCell::default(),
            restore: Cell::new(None),
        });
        let data = ui.global::<SearchData>();

        data.set_query(conditions.query.as_str().into());
        data.set_advanced(advanced);
        data.set_filters_open(false);
        data.set_naming(false);
        data.set_tag_query("".into());
        data.set_cards(ModelRc::from(this.cards.clone()));
        data.set_sides(ModelRc::from(this.sides.clone()));
        data.set_shelves(ModelRc::from(this.shelves.clone()));
        data.set_moods(ModelRc::from(this.moods.clone()));
        data.set_has_best(false);
        data.set_scroll(0.0);
        data.set_jump(-1);
        data.set_grabbed(-1);
        data.set_advanced_key(crate::shortcuts::ADVANCED_KEY.into());

        this.connect(&data);
        this.show_memory(ui);
        this.show_moods(ui);
        this.begin(Duration::ZERO);
        this
    }

    fn connect(self: &Rc<Self>, data: &SearchData<'_>) {
        macro_rules! callback {
            ($name:ident, |$controller:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(self);
                data.$name(move |$($arg),*| {
                    if let Some($controller) = weak.upgrade() { $body; }
                });
            }};
        }

        callback!(on_edited, |this| this.edited());
        callback!(on_submitted, |this| this.submit());
        callback!(on_area_picked, |this, index| this.pick_way(index));
        callback!(on_open_row, |this, id| this.open_hit(id));
        callback!(on_play_row, |this, id| this.play_hit(id));
        callback!(on_open_shelf, |this, shelf| this.open_shelf(shelf));
        callback!(on_recent_picked, |this, index| this.pick_recent(index));
        callback!(on_recent_removed, |this, index| this.forget(Some(index)));
        callback!(on_recents_cleared, |this| this.forget(None));
        callback!(on_saved_picked, |this, index| this.pick_saved(index));
        callback!(on_saved_removed, |this, index| this.discard_saved(index));
        callback!(on_mood_picked, |this, index| this.pick_mood(index));
        callback!(on_filter_picked, |this, group, option| this
            .pick_filter(group, option));
        callback!(on_filter_stretched, |this, group, low, high| this
            .stretch_filter(group, low, high));
        callback!(on_filter_nudged, |this, forward| this.nudge(forward));
        callback!(on_active_removed, |this, index| this.remove_active(index));
        callback!(on_reset, |this| this.change(SearchConditions::reset));
        callback!(on_sorted, |this, index| this.pick_sort(index));
        callback!(on_tag_edited, |this| this.show_filters());
        callback!(on_word_picked, |this, filter| this.jump_to(filter));
        callback!(on_advance, |this, on| this.advance(on));
        callback!(on_name_search, |this| this.name_search());
        callback!(on_save_search, |this| this.save_search());
        callback!(on_empty_acted, |this| this.act_on_empty());
        callback!(on_more, |this| this.load_more());
        callback!(on_need_shelf_art, |this, shelf, index| this
            .warm_shelf(shelf, index));
        callback!(on_visible_cards, |this, start, end| this
            .warm_cards(start, end));
    }

    fn data(&self, act: impl FnOnce(&AppWindow, &SearchData<'_>)) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            act(&ui, &ui.global::<SearchData>());
        }
    }

    fn change(self: &Rc<Self>, edit: impl FnOnce(&mut SearchConditions)) {
        edit(&mut self.conditions.borrow_mut());
        self.data(|_, data| {
            let query = self.conditions.borrow().query.clone();

            if data.get_query() != query.as_str() {
                data.set_query(query.into());
            }
        });
        self.begin(DEBOUNCE);
    }

    fn edited(self: &Rc<Self>) {
        self.data(|_, data| {
            self.conditions.borrow_mut().query = data.get_query().to_string();
        });
        self.begin(DEBOUNCE);
    }

    fn submit(self: &Rc<Self>) {
        let first = match self.shown_mode() {
            SearchMode::Stage => self.stage.borrow().best.clone(),
            SearchMode::Grid => self.grid.borrow().first().cloned(),
            SearchMode::Idle => None,
        };

        self.remember();

        if self.timer.running() {
            self.timer.stop();
            self.run();
        } else if let Some(hit) = first.filter(|_| !self.fresh.get()) {
            let id = self.hits.borrow_mut().keep(&hit);

            self.open_hit(id);
        }
    }

    fn shown_mode(&self) -> SearchMode {
        let advanced = self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<SearchData>().get_advanced());

        mode(&self.conditions.borrow(), &self.facets.borrow(), advanced)
    }

    fn pick_way(self: &Rc<Self>, index: i32) {
        let way = self.ways.borrow().get(index as usize).copied();

        if let Some(way) = way {
            self.change(|conditions| way.enter(conditions));
        }
    }

    fn pick_filter(self: &Rc<Self>, group: i32, option: i32) {
        let Some(spec) = FILTERS.get(group as usize) else {
            return;
        };
        let facets = self.facets.borrow().clone();

        self.change(|conditions| spec.pick(conditions, &facets, option as usize));
    }

    fn stretch_filter(self: &Rc<Self>, group: i32, low: i32, high: i32) {
        let (Some(spec), Ok(low), Ok(high)) = (
            FILTERS.get(group as usize),
            u16::try_from(low),
            u16::try_from(high),
        ) else {
            return;
        };
        let facets = self.facets.borrow().clone();

        self.change(|conditions| spec.stretch(conditions, &facets, low, high));
    }

    fn remove_active(self: &Rc<Self>, index: i32) {
        let chip = self
            .conditions
            .borrow()
            .active(&self.facets.borrow())
            .into_iter()
            .nth(index as usize);

        if let Some(chip) = chip {
            self.change(|conditions| conditions.remove(chip.id, &chip.key));
        }
    }

    fn pick_sort(self: &Rc<Self>, index: i32) {
        let chosen = self.sorts.borrow().get(index as usize).copied();

        if let Some((sort, reversed)) = chosen {
            self.change(|conditions| {
                conditions.sort = sort;
                conditions.reversed = reversed;
            });
        }
    }

    fn pick_recent(self: &Rc<Self>, index: i32) {
        let query = self.memory.borrow().recent.get(index as usize).cloned();

        if let Some(query) = query {
            self.change(|conditions| conditions.query = query);
            self.data(|_, data| data.set_refocus(data.get_refocus() + 1));
        }
    }

    fn pick_saved(self: &Rc<Self>, index: i32) {
        let saved = self
            .memory
            .borrow()
            .saved
            .get(index as usize)
            .map(|saved| saved.conditions.clone());

        if let Some(saved) = saved {
            self.change(|conditions| *conditions = saved);
        }
    }

    fn pick_mood(self: &Rc<Self>, index: i32) {
        let Some(genre) = MOOD_LABELS.get(index as usize) else {
            return;
        };

        self.change(|conditions| conditions.genres.set(genre, Wish::With));
    }

    fn open_shelf(self: &Rc<Self>, shelf: i32) {
        if let Some(shelf) = SearchShelf::ALL.get(shelf as usize) {
            self.remember();
            self.change(|conditions| conditions.enter(shelf.area()));
            self.data(|_, data| data.set_scroll(0.0));
        }
    }

    fn jump_to(&self, filter: i32) {
        self.data(|ui, data| {
            if crate::pages::logical_width(ui) < 1100.0 {
                data.set_filters_open(true);
            }
            data.set_jump(-1);
            data.set_jump(filter);

            let content = self.focus.borrow().content();
            let row = RowId(PANEL + u64::from(filter.unsigned_abs()));

            self.focus.borrow_mut().focus_on(Target::row(content, row));
            self.focus.borrow().sync(ui);
        });
    }

    fn advance(self: &Rc<Self>, on: bool) {
        self.data(|ui, data| {
            if data.get_advanced() == on {
                return;
            }

            data.set_filters_open(false);
            data.set_naming(false);
            data.set_advanced(on);
            data.set_scroll(0.0);
            data.set_refocus(data.get_refocus() + 1);
            ui.global::<HoverCard>().set_open(false);
        });
        self.begin(Duration::ZERO);
    }

    fn name_search(&self) {
        self.data(|_, data| {
            let suggestion = self.conditions.borrow().text().to_owned();

            data.set_save_name(suggestion.into());
            data.set_naming(true);
        });
    }

    fn save_search(self: &Rc<Self>) {
        self.data(|_, data| {
            let name = data.get_save_name().to_string();
            let conditions = self.conditions.borrow().clone();

            if self.memory.borrow_mut().save(&name, conditions) {
                self.store_memory();
            }
            data.set_naming(false);
            data.set_refocus(data.get_refocus() + 1);
        });
        self.refresh_memory();
    }

    fn discard_saved(self: &Rc<Self>, index: i32) {
        let name = self
            .memory
            .borrow()
            .saved
            .get(index as usize)
            .map(|saved| saved.name.clone());

        if let Some(name) = name {
            self.memory.borrow_mut().discard(&name);
            self.store_memory();
            self.refresh_memory();
        }
    }

    fn forget(self: &Rc<Self>, index: Option<i32>) {
        {
            let mut memory = self.memory.borrow_mut();

            match index.map(|index| memory.recent.get(index as usize).cloned()) {
                Some(Some(query)) => memory.forget(&query),
                Some(None) => return,
                None => memory.recent.clear(),
            }
        }
        self.store_memory();
        self.refresh_memory();
    }

    fn remember(&self) {
        let query = self.conditions.borrow().text().to_owned();

        if !incognito(&self.ctx) && self.memory.borrow_mut().remember(&query) {
            self.store_memory();
            self.data(|ui, _| self.show_memory(ui));
        }
    }

    fn store_memory(&self) {
        store_memory(&self.ctx, self.memory.borrow().clone());
    }

    fn refresh_memory(&self) {
        self.data(|ui, _| {
            self.show_memory(ui);
            self.rebuild_focus(ui);
        });
    }

    fn show_memory(&self, ui: &AppWindow) {
        let data = ui.global::<SearchData>();
        let memory = self.memory.borrow();

        data.set_recents(view::texts(memory.recent.iter().map(String::as_str)));
        data.set_saved(view::texts(
            memory.saved.iter().map(|saved| saved.name.as_str()),
        ));
    }

    fn show_moods(&self, ui: &AppWindow) {
        let artwork = &self.ctx.cards.artwork;
        let library = self.ctx.app.search_library();
        let slides = ui.get_slides();
        let mut used = BTreeSet::new();

        let moods = MOOD_LABELS.map(|label| {
            let genre = |name: &str| name.eq_ignore_ascii_case(label);
            let own = library
                .iter()
                .filter(|card| card.genres.iter().any(|name| genre(name)))
                .map(|card| self.ctx.cards.banner(card))
                .find(|url| {
                    !url.is_empty() && !used.contains(url) && artwork.recall(url, Kind::Banner)
                });

            if let Some(url) = own {
                used.insert(url.clone());
                return SearchMood {
                    label: label.into(),
                    art: artwork.cached(&url),
                    art_url: url.into(),
                };
            }

            let slide = slides.iter().find(|slide| {
                slide.banner.size().width > 0
                    && !used.contains(slide.title.as_str())
                    && slide.genres.iter().any(|name| genre(&name))
            });

            if let Some(slide) = &slide {
                used.insert(slide.title.to_string());
            }
            SearchMood {
                label: label.into(),
                art: slide.map(|slide| slide.banner).unwrap_or_default(),
                ..Default::default()
            }
        });

        self.moods.set_vec(moods.to_vec());
    }

    fn show_filters(&self) {
        self.data(|_, data| {
            let conditions = self.conditions.borrow();
            let facets = self.facets.borrow();

            let groups = view::filter_groups(&conditions, &facets, &data.get_tag_query());
            let shown = data.get_filters();

            if shown.row_count() == groups.len() {
                for (index, group) in groups.into_iter().enumerate() {
                    let old = shown.row_data(index).unwrap_or_default();

                    if !same_group(&old, &group) {
                        shown.set_row_data(index, group);
                    }
                }
            } else {
                data.set_filters(view::model(groups));
            }
        });
    }

    fn show_conditions(&self, ui: &AppWindow) {
        let data = ui.global::<SearchData>();
        let conditions = self.conditions.borrow();
        let facets = self.facets.borrow();
        let way = Way::of(&conditions);

        let ways = ways(&facets, way);
        let slots = self.ctx.app.search_slots(&conditions);
        let sorts = sorts(&slots);
        let active = conditions
            .active(&facets)
            .iter()
            .enumerate()
            .map(|(index, chip)| view::chip(index, &chip.label, Wish::With))
            .collect::<Vec<_>>();
        let sort = sorts
            .iter()
            .position(|choice| *choice == (conditions.sort, conditions.reversed));

        data.set_areas(view::model(
            ways.iter()
                .enumerate()
                .map(|(index, way)| view::chip(index, way.label(), Wish::Any))
                .collect(),
        ));
        data.set_area(
            ways.iter()
                .position(|other| *other == way)
                .map_or(-1, |index| index as i32),
        );
        data.set_active(view::model(active));
        data.set_sorts(view::texts(
            sorts.iter().map(|(sort, reversed)| sort.label(*reversed)),
        ));
        data.set_sort(sort.unwrap_or_default() as i32);
        data.set_sentence(view::model(view::sentence(&conditions, &facets)));
        data.set_area_heading(way.label().into());
        self.ways.replace(ways);
        self.sorts.replace(sorts);
    }

    fn begin(self: &Rc<Self>, wait: Duration) {
        self.cancel();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SearchData>();
        let mode = self.shown_mode();

        let changed = data.get_mode() != mode;

        ui.global::<HoverCard>().set_open(false);
        self.show_conditions(&ui);
        self.show_filters();

        if changed && mode != SearchMode::Idle {
            self.clear_results(&data);
        }
        data.set_mode(mode);
        data.set_completion("".into());
        data.set_has_more(false);
        self.fresh.set(true);
        self.page.set(1);

        if mode == SearchMode::Idle {
            data.set_busy(false);
            data.set_dimmed(false);
            data.set_empty_title("".into());
            data.set_total("".into());
            self.rebuild_focus(&ui);
            return;
        }

        let shown = self.shows_results();

        data.set_busy(!shown);
        data.set_dimmed(shown);
        if !shown {
            data.set_empty_title("".into());
        }

        let restored = self.restore.take();

        if restored.is_none() {
            data.set_scroll(0.0);
        }
        self.restore.set(restored);
        self.rebuild_focus(&ui);

        if wait.is_zero() {
            self.run();
            return;
        }

        let weak = Rc::downgrade(self);

        self.timer.start(TimerMode::SingleShot, wait, move || {
            if let Some(this) = weak.upgrade() {
                this.run();
            }
        });
    }

    fn shows_results(&self) -> bool {
        match self.shown_mode() {
            SearchMode::Stage => !self.stage.borrow().is_empty(),
            SearchMode::Grid => !self.grid.borrow().is_empty(),
            SearchMode::Idle => false,
        }
    }

    fn clear_results(&self, data: &SearchData<'_>) {
        self.stage.take();
        self.grid.take();
        self.cards.set_vec(Vec::new());
        self.sides.set_vec(Vec::new());
        self.shelves.set_vec(Vec::new());
        self.posters.borrow_mut().clear();
        data.set_has_best(false);
        data.set_notice("".into());
    }

    fn run(self: &Rc<Self>) {
        let conditions = self.conditions.borrow().clone();
        let slots = self.ctx.app.search_slots(&conditions);

        self.failures.borrow_mut().clear();
        self.more.borrow_mut().clear();
        self.answers
            .replace(slots.iter().map(|slot| (*slot, None)).collect());

        if slots.is_empty() {
            self.finish();
            return;
        }
        for slot in slots {
            self.ask(slot, &conditions, 1);
        }
        self.load_facets();
    }

    fn ask(self: &Rc<Self>, slot: SearchSlot, conditions: &SearchConditions, page: u16) {
        let weak = Rc::downgrade(self);

        self.finder
            .ask(&self.ctx, slot, conditions, page, move |answer| {
                if let Some(this) = weak.upgrade() {
                    this.receive(slot, answer);
                }
            });
    }

    fn receive(self: &Rc<Self>, slot: SearchSlot, answer: SlotAnswer) {
        let mut names = self.failures.borrow_mut();

        for name in answer.failures.iter().map(view::failure_name) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        drop(names);

        if answer.has_more {
            self.more.borrow_mut().insert(slot);
        } else {
            self.more.borrow_mut().remove(&slot);
        }

        let mut late = None;

        for (other, place) in self.answers.borrow_mut().iter_mut() {
            if *other == slot {
                *place = Some(answer.hits.clone());
                late = Some(());
            }
        }
        if late.is_none() {
            return;
        }

        match self.shown_mode() {
            SearchMode::Idle => {}
            SearchMode::Stage => self.show_stage(),
            SearchMode::Grid => self.show_grid(),
        }
    }

    fn waiting(&self) -> bool {
        self.answers
            .borrow()
            .iter()
            .any(|(_, answer)| answer.is_none())
    }

    fn show_stage(self: &Rc<Self>) {
        let held = if self.fresh.get() {
            Stage::default()
        } else {
            self.stage.borrow().clone()
        };
        let stage = Stage::compose(&self.answers.borrow(), &held);

        if stage.is_empty() && stage.waiting {
            return;
        }

        self.fresh.set(false);
        self.data(|_, data| self.render_stage(data, &stage));
        self.stage.replace(stage);
        self.finish();
    }

    fn render_stage(&self, data: &SearchData<'_>, stage: &Stage) {
        let cards = &self.ctx.cards;
        let mut hits = self.hits.borrow_mut();

        if let Some(hit) = &stage.best {
            let best = view::best(&self.ctx, hit, hits.keep(hit));

            cards.artwork.request(&best.wide_url, Kind::Banner);
            cards.artwork.request(&best.cover_url, Kind::Cover);
            data.set_best(best);
        }
        data.set_has_best(stage.best.is_some());

        let sides = stage
            .library
            .iter()
            .map(|hit| {
                let side = view::side(cards, hit, hits.keep(hit));

                cards.artwork.request(&side.cover_url, Kind::Cover);
                side
            })
            .collect::<Vec<_>>();

        sync_rows(&self.sides, &sides);

        let mut models = self.posters.borrow_mut();

        let shelves = stage
            .shelves
            .iter()
            .map(|shelf| {
                let posters = shelf
                    .hits
                    .iter()
                    .map(|hit| view::poster(cards, hit, hits.keep(hit)))
                    .collect::<Vec<_>>();
                let shown = models.entry(shelf.shelf).or_default();

                sync_rows(shown, &posters);
                SearchShelfRow {
                    row: shelf_row(shelf.shelf),
                    heading: shelf.shelf.label().into(),
                    posters: ModelRc::from(shown.clone()),
                }
            })
            .collect::<Vec<_>>();

        sync_rows(&self.shelves, &shelves);
    }

    fn show_grid(self: &Rc<Self>) {
        let late = self
            .answers
            .borrow()
            .iter()
            .any(|(slot, answer)| *slot != SearchSlot::Servers && answer.is_none());

        if late {
            return;
        }

        let conditions = self.conditions.borrow().clone();
        let answers = self
            .answers
            .borrow()
            .iter()
            .filter_map(|(_, hits)| hits.clone())
            .flatten()
            .collect::<Vec<_>>();
        let first = self.fresh.replace(false);

        if first {
            self.grid.take();
        }

        let found = arrange(&conditions, &self.grid.borrow(), answers);

        self.grid.borrow_mut().extend(found);

        let posters = {
            let mut hits = self.hits.borrow_mut();

            self.grid
                .borrow()
                .iter()
                .map(|hit| view::poster(&self.ctx.cards, hit, hits.keep(hit)))
                .collect::<Vec<_>>()
        };

        sync_rows(&self.cards, &posters);
        if first {
            self.data(|_, data| {
                data.set_result_revision(data.get_result_revision().wrapping_add(1));
            });
        }
        self.warm_cards(0, FIRST_COVERS as i32);
        self.finish();
    }

    fn finish(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SearchData>();
        let waiting = self.waiting();
        let shown = self.shows_results() && !self.fresh.get();
        let conditions = self.conditions.borrow().clone();
        let skips = self.ctx.app.search_skips(&conditions);
        let failures = self.failures.borrow().clone();

        if !waiting && !shown {
            self.clear_results(&data);
        }
        data.set_busy(waiting);
        data.set_dimmed(false);
        data.set_has_more(!waiting && shown && !self.more.borrow().is_empty());
        data.set_notice(view::notice(&failures, &skips).into());

        let (help, title, text, action) = if waiting || shown {
            Default::default()
        } else {
            self.explain(&conditions, &failures)
        };

        self.help.set(help);
        data.set_empty_offline(self.ctx.app.is_offline_mode());
        data.set_empty_title(title.into());
        data.set_empty_help(text.into());
        data.set_empty_action(action.into());

        let count = match self.shown_mode() {
            SearchMode::Grid => self.grid.borrow().len(),
            _ => 0,
        };

        data.set_total(
            match (waiting && count == 0, count, data.get_has_more()) {
                (true, ..) => String::new(),
                (_, 0, _) => "No results".to_owned(),
                (_, 1, false) => "1 result".to_owned(),
                (_, count, false) => format!("{count} results"),
                (_, count, true) => format!("{count}+ results"),
            }
            .into(),
        );

        if data.get_advanced() {
            let grid = self.grid.borrow();
            let titles = grid.iter().map(|hit| hit.hit.title());

            data.set_completion(view::completion(&conditions.query, titles).into());
        }
        if let Some(saved) = self.restore.take() {
            data.set_scroll(saved.scroll);
        }
        self.rebuild_focus(&ui);
    }

    fn explain(
        &self,
        conditions: &SearchConditions,
        failures: &[String],
    ) -> (Help, String, String, String) {
        let typed = conditions.text();
        let filtered = !conditions.active(&self.facets.borrow()).is_empty();
        let offline = self.ctx.app.is_offline_mode();
        let narrowed = conditions.area != SearchArea::Everything;

        let (help, title, text, action) =
            if offline && !failures.is_empty() || offline && self.answers.borrow().is_empty() {
                (
                    Help::Widen,
                    "You are offline".to_owned(),
                    "Only titles saved on this device can be found right now.",
                    if narrowed { "Search my library" } else { "" },
                )
            } else if !failures.is_empty() {
                (
                    Help::Retry,
                    "The search did not get through".to_owned(),
                    "Nothing answered in time. It may work in a moment.",
                    "Try again",
                )
            } else if filtered {
                (
                    Help::Reset,
                    "Nothing fits these filters".to_owned(),
                    "Remove one or two of them to see more.",
                    "Remove all filters",
                )
            } else if typed.is_empty() {
                (
                    Help::Nothing,
                    "Type a title to start".to_owned(),
                    "This kind can only be searched by name.",
                    "",
                )
            } else if offline {
                (
                    Help::Clear,
                    format!("Nothing found for “{typed}”"),
                    "You are offline, so only this device was searched.",
                    "Clear search",
                )
            } else {
                (
                    if narrowed { Help::Widen } else { Help::Clear },
                    format!("Nothing found for “{typed}”"),
                    "Check the spelling or try fewer words.",
                    if narrowed {
                        "Search everything"
                    } else {
                        "Clear search"
                    },
                )
            };

        (help, title, text.to_owned(), action.to_owned())
    }

    fn act_on_empty(self: &Rc<Self>) {
        match self.help.get() {
            Help::Nothing => {}
            Help::Retry => self.begin(Duration::ZERO),
            Help::Reset => self.change(SearchConditions::reset),
            Help::Widen => self.change(|conditions| Way::Everything.enter(conditions)),
            Help::Clear => {
                self.change(|conditions| conditions.query.clear());
                self.data(|_, data| data.set_refocus(data.get_refocus() + 1));
            }
        }
    }

    fn load_more(self: &Rc<Self>) {
        if self.waiting() || self.timer.running() || self.fresh.get() {
            return;
        }

        let slots = self.more.borrow().iter().copied().collect::<Vec<_>>();
        let Some(page) = self.page.get().checked_add(1) else {
            return;
        };

        if slots.is_empty() || self.shown_mode() != SearchMode::Grid {
            return;
        }

        let conditions = self.conditions.borrow().clone();

        self.page.set(page);
        self.answers
            .replace(slots.iter().map(|slot| (*slot, None)).collect());
        self.data(|_, data| data.set_busy(true));

        for slot in slots {
            self.ask(slot, &conditions, page);
        }
    }

    fn load_facets(self: &Rc<Self>) {
        if self.facet_task.borrow().is_some() || self.ctx.app.is_offline_mode() {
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
                this.facets.borrow_mut().tags = tags;

                if !genres.is_empty() {
                    let mut facets = this.facets.borrow_mut();

                    if !facets.adult {
                        facets.genres = genres
                            .into_iter()
                            .filter(|genre| genre != "Hentai")
                            .collect();
                    } else {
                        facets.genres = genres;
                    }
                }
                this.data(|ui, _| {
                    this.show_filters();
                    this.rebuild_focus(ui);
                });
            },
        );

        self.facet_task.replace(Some(task));
    }

    fn rebuild_focus(&self, ui: &AppWindow) {
        let data = ui.global::<SearchData>();
        let advanced = data.get_advanced();
        let mode = data.get_mode();
        let active = data.get_active().row_count();
        let mut rows = Vec::new();
        let line = |id, count| Row::new(id, Flow::Horizontal, focus::indexed(count));
        let mut push = |row: Row| {
            if !row.items.is_empty() {
                rows.push(row);
            }
        };

        if advanced {
            let saved = self.memory.borrow().saved.len().min(TOP_SAVED);
            let keys = (0..=saved as i32).chain([SAVE_BUTTON]);

            push(Row::new(TOP, Flow::Horizontal, focus::keyed(keys)));
        }
        push(line(FIELD, 1));

        if advanced {
            push(line(WORDS, active));
        } else {
            push(line(AREAS, data.get_areas().row_count() + 2));
            push(line(ACTIVE, if active > 0 { active + 1 } else { 0 }));
        }

        if data.get_filters_open() || (advanced && crate::pages::logical_width(ui) >= 1100.0) {
            for group in data.get_filters().iter().filter(|group| group.shown) {
                let count = if group.span {
                    2
                } else {
                    group.options.row_count()
                };

                push(line(
                    RowId(PANEL + u64::from(group.id.unsigned_abs())),
                    count,
                ));
            }
        }

        if !data.get_empty_title().is_empty() && !data.get_empty_action().is_empty() {
            push(line(EMPTY, 1));
        }

        match mode {
            SearchMode::Idle => {
                let memory = self.memory.borrow();
                let recent = memory.recent.len();

                push(line(SAVED, memory.saved.len()));
                push(line(RECENT, if recent > 0 { recent + 1 } else { 0 }));
                push(line(MOODS, self.moods.row_count()));
            }
            SearchMode::Stage => {
                if data.get_has_best() {
                    let plays = !data.get_best().action.is_empty();

                    push(line(BEST, 1 + usize::from(plays)));
                }
                push(Row::new(
                    SIDES,
                    Flow::Vertical,
                    focus::indexed(self.sides.row_count()),
                ));
                for shelf in self.shelves.iter() {
                    let id = RowId(SHELVES + u64::from(shelf.row.unsigned_abs()));

                    push(line(id, shelf.posters.row_count()));
                }
            }
            SearchMode::Grid => {
                let columns = usize::try_from(data.get_columns())
                    .ok()
                    .and_then(NonZeroUsize::new)
                    .unwrap_or(NonZeroUsize::MIN);

                push(Row::new(
                    GRID,
                    Flow::Grid { columns },
                    focus::indexed(self.cards.row_count()),
                ));
            }
        }

        self.focus.borrow_mut().set_rows(rows);
        self.focus.borrow().sync(ui);
    }

    fn enter_results(&self, ui: &AppWindow) -> bool {
        let content = self.focus.borrow().content();
        let target = self
            .focus
            .borrow()
            .rows()
            .iter()
            .map(|row| row.id)
            .find(|id| match self.shown_mode() {
                SearchMode::Idle => *id == AREAS,
                _ => matches!(*id, BEST | GRID | EMPTY) || (SHELVES..PANEL).contains(&id.0),
            })
            .or_else(|| {
                self.focus
                    .borrow()
                    .rows()
                    .iter()
                    .map(|row| row.id)
                    .find(|id| *id != FIELD && *id != TOP)
            });
        let Some(target) = target else {
            return false;
        };

        ui.invoke_reclaim_keys();
        ui.global::<FocusState>().set_visible(true);
        self.focus
            .borrow_mut()
            .focus_on(Target::row(content, target));
        self.focus.borrow().sync(ui);
        true
    }

    fn enter_field(&self, ui: &AppWindow) {
        let data = ui.global::<SearchData>();
        let content = self.focus.borrow().content();

        self.focus
            .borrow_mut()
            .focus_on(Target::row(content, FIELD));
        self.focus.borrow().sync(ui);
        data.set_refocus(data.get_refocus() + 1);
    }

    fn slide(self: &Rc<Self>, data: &SearchData<'_>, focus: Focus, forward: bool) -> bool {
        let filter = focus.row.0.checked_sub(PANEL).map(|filter| filter as i32);
        let Some(group) = filter
            .and_then(|filter| FILTERS.get(filter as usize).map(|spec| (filter, spec)))
            .and_then(|(filter, spec)| {
                match spec.view(&self.conditions.borrow(), &self.facets.borrow()) {
                    FilterView::Span(view) => Some((filter, view)),
                    FilterView::Options(_) => None,
                }
            })
        else {
            return false;
        };
        let (filter, view) = group;
        let mut low = view.span.from.unwrap_or(view.least);
        let mut high = view.span.to.unwrap_or(view.most);
        let step = |value: u16| {
            if forward {
                value.saturating_add(view.step)
            } else {
                value.saturating_sub(view.step)
            }
        };

        if data.get_grabbed() == 0 {
            low = step(low).clamp(view.least, high);
        } else {
            high = step(high).clamp(low, view.most);
        }
        self.stretch_filter(filter, low.into(), high.into());
        true
    }

    fn warm_shelf(&self, shelf: i32, index: i32) {
        let models = self.posters.borrow();
        let model = SearchShelf::ALL
            .get(shelf as usize)
            .and_then(|shelf| models.get(shelf));

        if let Some(poster) = model.and_then(|model| model.row_data(index as usize)) {
            self.warm(&poster);
        }
    }

    fn warm_cards(&self, start: i32, end: i32) {
        for index in start.max(0)..end.min(self.cards.row_count() as i32) {
            if let Some(poster) = self.cards.row_data(index as usize) {
                self.warm(&poster);
            }
        }
    }

    fn warm(&self, poster: &Poster) {
        if poster.cover.size().width == 0 {
            self.ctx
                .cards
                .artwork
                .request(&poster.cover_url, Kind::Cover);
        }
    }

    fn cancel(&self) {
        self.timer.stop();
        self.finder.cancel();
    }

    fn open_hit(&self, id: i32) {
        let hit = self.hits.borrow().get(id).cloned();
        let Some(hit) = hit else { return };

        self.remember();

        match hit.hit {
            SearchHit::Title { .. } => {
                if let Some(page) = view::destination(&hit) {
                    self.ctx.open(page);
                }
            }
            SearchHit::Extension { id, .. } => self.ctx.open(Page::InstalledExtension(id)),
            SearchHit::Request(summary) => {
                self.data(|ui, _| seerr::open_request(ui, summary.kind, summary.tmdb_id));
            }
        }
    }

    fn play_hit(&self, id: i32) {
        let page = self.hits.borrow().get(id).and_then(|hit| {
            let card = hit.card()?;

            (hit.owned && hit.credit.is_none() && card.kind != TitleKind::Manga).then(|| {
                view::start_page(
                    &self.ctx,
                    card.key.clone(),
                    card.server_copy.clone(),
                    card.title.clone(),
                )
            })
        });

        match page {
            Some(page) => {
                self.remember();
                self.ctx.open(page);
            }
            None => self.open_hit(id),
        }
    }
}

fn incognito(ctx: &Context) -> bool {
    ctx.ui.upgrade().is_some_and(|ui| {
        let discord = ui.global::<DiscordData>();

        discord.get_enabled() && discord.get_hidden()
    })
}

fn store_memory(ctx: &Context, memory: SearchMemory) {
    let Some(profile) = ctx.app.active_profile() else {
        return;
    };
    let app = ctx.app.clone();

    ctx.runtime.spawn(async move {
        if app.set_search_memory(profile.id, memory).await.is_err() {
            tracing::warn!("could not keep the search memory of this profile");
        }
    });
}

pub(crate) fn remember(ctx: &Context, query: &str) {
    let mut memory = ctx.app.search_memory().unwrap_or_default();

    if !incognito(ctx) && memory.remember(query) {
        store_memory(ctx, memory);
    }
}

fn shelf_row(shelf: SearchShelf) -> i32 {
    SearchShelf::ALL
        .iter()
        .position(|other| *other == shelf)
        .unwrap_or_default() as i32
}

fn same_group(old: &crate::SearchFilterGroup, new: &crate::SearchFilterGroup) -> bool {
    let plain = |group: &crate::SearchFilterGroup| {
        (
            (group.id, group.shown, group.span, group.summary.clone()),
            (group.least, group.most, group.step, group.low, group.high),
        )
    };

    plain(old) == plain(new)
        && old.options.row_count() == new.options.row_count()
        && old.options.iter().eq(new.options.iter())
}

impl Controller for SearchController {
    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner != 3 {
            return None;
        }

        let hits = self.hits.borrow();
        let hit = hits.get(id)?;

        match &hit.hit {
            SearchHit::Title { .. } => view::destination(hit),
            SearchHit::Extension { id, .. } => Some(Page::InstalledExtension(id.clone())),
            SearchHit::Request(_) => None,
        }
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, target: Focus) -> bool {
        if target.section != self.focus.borrow().content() {
            return false;
        }

        let data = ui.global::<SearchData>();
        let index = focus::item_index(target);
        let place = index as i32;
        let areas = data.get_areas().row_count();
        let card = |model: &Rc<VecModel<Poster>>| model.row_data(index).map(|poster| poster.id);

        match target.row {
            FIELD => data.set_refocus(data.get_refocus() + 1),
            AREAS if index == areas => {
                data.set_filters_open(!data.get_filters_open());
                self.rebuild_focus(ui);
            }
            AREAS if index == areas + 1 => data.invoke_advance(true),
            AREAS => data.invoke_area_picked(place),
            ACTIVE | WORDS if index == data.get_active().row_count() => data.invoke_reset(),
            WORDS => {
                let filter = data
                    .get_sentence()
                    .iter()
                    .find(|word| word.active == place)
                    .map(|word| word.filter);

                if let Some(filter) = filter {
                    data.invoke_word_picked(filter);
                }
            }
            ACTIVE => data.invoke_active_removed(place),
            SAVED => data.invoke_saved_picked(place),
            RECENT if index == data.get_recents().row_count() => data.invoke_recents_cleared(),
            RECENT => data.invoke_recent_picked(place),
            MOODS => data.invoke_mood_picked(place),
            TOP => match focus::item_value(target) {
                0 => data.invoke_advance(false),
                SAVE_BUTTON => data.invoke_name_search(),
                saved => data.invoke_saved_picked(saved - 1),
            },
            TOOLBAR => {}
            EMPTY => data.invoke_empty_acted(),
            BEST => {
                let best = data.get_best();

                if index == 0 && !best.action.is_empty() {
                    data.invoke_play_row(best.id);
                } else {
                    data.invoke_open_row(best.id);
                }
            }
            SIDES => {
                if let Some(side) = self.sides.row_data(index) {
                    data.invoke_open_row(side.id);
                }
            }
            GRID => {
                if let Some(id) = card(&self.cards) {
                    data.invoke_open_row(id);
                }
            }
            RowId(row) if row >= PANEL => {
                let filter = (row - PANEL) as i32;
                let group = data.get_filters().iter().find(|group| group.id == filter);

                if let Some(group) = group {
                    if group.span {
                        data.set_grabbed(if data.get_grabbed() == place {
                            -1
                        } else {
                            place
                        });
                    } else if let Some(option) = group.options.row_data(index) {
                        data.invoke_filter_picked(filter, option.id);
                    }
                }
            }
            RowId(row) => {
                let shelf = SearchShelf::ALL.get((row - SHELVES) as usize);
                let id = shelf
                    .and_then(|shelf| self.posters.borrow().get(shelf).cloned())
                    .and_then(|model| card(&model));

                if let Some(id) = id {
                    data.invoke_open_row(id);
                }
            }
        }
        true
    }

    fn field(&self, target: Focus) -> bool {
        target.section == self.focus.borrow().content() && target.row == FIELD
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<SearchData>();
        let key = pressed.focus_key();
        let editing = ui.global::<FieldFocus>().get_editing();

        if editing {
            return match key {
                Key::Down if data.get_field_active() => Some(self.enter_results(ui)),
                Key::Tab if data.get_field_active() && !data.get_completion().is_empty() => {
                    let whole = format!("{}{}", data.get_query(), data.get_completion());

                    data.set_query(whole.into());
                    data.set_refocus(data.get_refocus() + 1);
                    data.invoke_edited();
                    Some(true)
                }
                Key::Escape | Key::GoBack => {
                    if data.get_naming() {
                        data.set_naming(false);
                        self.enter_field(ui);
                    } else if !self.back() {
                        ui.invoke_reclaim_keys();
                        self.ctx.back();
                    }
                    Some(true)
                }
                _ => Some(false),
            };
        }

        let focused = self.focus.borrow().focus()?;

        if focused.section != self.focus.borrow().content() {
            return None;
        }

        if data.get_grabbed() >= 0 && focused.row.0 >= PANEL {
            match key {
                Key::Left | Key::Right => {
                    data.invoke_filter_nudged(key == Key::Right);
                    return Some(true);
                }
                Key::Escape | Key::GoBack | Key::Up | Key::Down => {
                    data.set_grabbed(-1);
                    return Some(true);
                }
                _ => {}
            }
        }

        let removes = matches!(pressed.text.as_str(), "\u{8}" | "\u{7f}");

        if removes {
            let place = focus::item_index(focused) as i32;

            match focused.row {
                WORDS | ACTIVE => data.invoke_active_removed(place),
                RECENT => data.invoke_recent_removed(place),
                SAVED => data.invoke_saved_removed(place),
                _ => return None,
            }
            return Some(true);
        }

        if key == Key::Up && focused.row == if data.get_advanced() { WORDS } else { AREAS } {
            self.enter_field(ui);
            return Some(true);
        }

        self.rebuild_grid(ui, &data);
        None
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<SearchData>();

        if data.get_filters_open() {
            data.set_filters_open(false);
            self.rebuild_focus(&ui);
            return true;
        }
        if data.get_advanced() {
            data.invoke_advance(false);
            return true;
        }
        false
    }

    fn title_preview(&self, id: AniListId) -> Option<Card> {
        self.hits
            .borrow()
            .all
            .iter()
            .filter_map(StageHit::card)
            .find(|card| card.key == TitleKey::AniList(id) && card.kind != TitleKind::Manga)
            .cloned()
    }

    fn artwork(&self, url: &str, image: &Image) {
        self.data(|_, data| {
            let mut best = data.get_best();

            let wide = best.wide_url == url;
            let cover = best.cover_url == url;

            if wide {
                best.wide = image.clone();
            }
            if cover {
                best.cover = image.clone();
            }
            if wide || cover {
                data.set_best(best);
            }
        });

        let shown = std::iter::once(self.cards.clone())
            .chain(self.posters.borrow().values().cloned())
            .collect::<Vec<_>>();

        for model in shown {
            patch(&model, |poster: &mut Poster| {
                if poster.cover_url == url && poster.cover.size().width == 0 {
                    poster.cover = image.clone();
                    return true;
                }
                false
            });
        }
        patch(&self.sides, |side: &mut SearchSide| {
            if side.cover_url == url && side.cover.size().width == 0 {
                side.cover = image.clone();
                return true;
            }
            false
        });
        patch(&self.moods, |mood: &mut SearchMood| {
            if mood.art_url == url && mood.art.size().width == 0 {
                mood.art = image.clone();
                return true;
            }
            false
        });
    }

    fn current_page(&self, ui: &AppWindow) -> Option<Page> {
        Some(Page::Search {
            conditions: Box::new(self.conditions.borrow().clone()),
            advanced: ui.global::<SearchData>().get_advanced(),
        })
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
        self.data(|_, data| {
            data.set_advanced(false);
            data.set_filters_open(false);
        });
    }
}

impl SearchController {
    fn rebuild_grid(&self, ui: &AppWindow, data: &SearchData<'_>) {
        let columns = usize::try_from(data.get_columns()).unwrap_or(1);
        let stale =
            self.focus.borrow().rows().iter().any(
                |row| matches!(row.flow, Flow::Grid { columns: known } if known.get() != columns),
            );

        if stale {
            self.rebuild_focus(ui);
        }
    }

    fn nudge(self: &Rc<Self>, forward: bool) {
        let focused = self.focus.borrow().focus();

        if let Some(focused) = focused {
            self.data(|_, data| {
                self.slide(data, focused, forward);
            });
        }
    }
}

fn patch<T: Clone + 'static>(model: &VecModel<T>, mut edit: impl FnMut(&mut T) -> bool) {
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index)
            && edit(&mut row)
        {
            model.set_row_data(index, row);
        }
    }
}

#[cfg(test)]
mod tests;
