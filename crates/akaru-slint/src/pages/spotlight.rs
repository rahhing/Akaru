use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    DownloadsTab, ExtensionsTab, LiveTvTab, MyListsTab, SearchArea, SearchConditions, SearchHit,
    SearchScope, SearchSlot, SettingsTab, StageHit, TitleKey, TitleKind, arrange, seerr::MediaKind,
};
use akaru_focus::Key;
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, HomeData, HoverCard, SearchData, SpotlightCover, SpotlightData, SpotlightGroup,
    SpotlightRow,
    artwork::Kind,
    cards::{Fetch, kind_name},
    diff_model::sync_rows,
    keys::Pressed,
    latest::Latest,
    navigation::Page,
    pages::{
        Context,
        search::{Finder, query_page, remember, view},
        seerr,
    },
};

mod command;

use command::{COMMANDS, Command, Input, parse};

const DEBOUNCE: Duration = Duration::from_millis(250);
const COVERS: usize = 6;
const EXTENSIONS: usize = 4;
const PLACES: usize = 4;
const LOGS: usize = 40;

const PLACEHOLDER: &str = "Search, or type / for commands";
const OPEN_KEY: &str = "Enter";
const DETAILS_KEY: &str = "Shift Enter";
const SEARCH_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ Enter"
} else {
    "Ctrl Enter"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    All,
    Library,
    Anime,
    Manga,
    Music,
}

const REACHES: [Reach; 5] = [
    Reach::All,
    Reach::Library,
    Reach::Anime,
    Reach::Manga,
    Reach::Music,
];

impl Reach {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Library => "My library",
            Self::Anime => "Anime",
            Self::Manga => "Manga",
            Self::Music => "Music",
        }
    }

    fn conditions(self, query: &str) -> SearchConditions {
        let scope = match self {
            Self::All | Self::Music => SearchScope::All,
            Self::Library => SearchScope::Servers,
            Self::Anime => SearchScope::Anime,
            Self::Manga => SearchScope::Manga,
        };
        let mut conditions = SearchConditions::in_scope(query, &scope);

        if self == Self::Music {
            conditions.enter(SearchArea::Music);
        }
        conditions
    }
}

#[derive(Clone)]
enum Act {
    Open(Page),
    Play(TitleKey, String),
    Request(MediaKind, u32),
    Complete(String),
    Repeat(String),
    Everywhere,
    Advanced,
    Logs,
    Reload,
    Spoilers,
    SendMagnet,
    Nothing,
}

struct Choice {
    title: String,
    detail: String,
    kind: &'static str,
    key: &'static str,
    act: Act,
}

impl Choice {
    fn new(title: impl Into<String>, kind: &'static str, act: Act) -> Self {
        Self {
            title: title.into(),
            detail: String::new(),
            kind,
            key: "",
            act,
        }
    }

    fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    fn key(mut self, key: &'static str) -> Self {
        self.key = key;
        self
    }
}

struct Group {
    heading: &'static str,
    wide: bool,
    choices: Vec<Choice>,
}

impl Group {
    fn new(heading: &'static str, choices: Vec<Choice>) -> Self {
        Self {
            heading,
            wide: false,
            choices,
        }
    }
}

struct Cover {
    view: SpotlightCover,
    label: String,
    kind: &'static str,
    open: Act,
    details: Option<Act>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Up,
    Down,
    Left,
    Right,
}

fn step(lines: &[usize], line: usize, place: usize, way: Way) -> (usize, usize) {
    let last = lines
        .get(line)
        .copied()
        .unwrap_or_default()
        .saturating_sub(1);
    let across = |next: usize| {
        let from = lines[line].max(1);
        let to = lines[next];

        let place = if from == to { place } else { place * to / from };

        (next, place.min(to.saturating_sub(1)))
    };

    match way {
        Way::Left => (line, place.saturating_sub(1)),
        Way::Right => (line, (place + 1).min(last)),
        Way::Up if line > 0 => across(line - 1),
        Way::Down if line + 1 < lines.len() => across(line + 1),
        Way::Up | Way::Down => (line, place),
    }
}

pub struct Spotlight {
    ctx: Rc<Context>,
    current: RefCell<Page>,
    covers: RefCell<Vec<Cover>>,
    acts: RefCell<Vec<Act>>,
    cover_rows: Rc<VecModel<SpotlightCover>>,
    groups: Rc<VecModel<SpotlightGroup>>,
    rows: RefCell<Vec<Rc<VecModel<SpotlightRow>>>>,
    reaches: RefCell<Vec<Reach>>,
    asked: RefCell<SearchConditions>,
    answers: RefCell<Vec<(SearchSlot, Option<Vec<StageHit>>)>>,
    failures: RefCell<Vec<String>>,
    found: RefCell<Vec<StageHit>>,
    fresh: Cell<bool>,
    moved: Cell<bool>,
    finder: Finder,
    timer: Timer,
    magnet: Latest,
}

impl Spotlight {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            current: RefCell::new(Page::Home),
            covers: RefCell::default(),
            acts: RefCell::default(),
            cover_rows: Rc::default(),
            groups: Rc::default(),
            rows: RefCell::default(),
            reaches: RefCell::new(REACHES.to_vec()),
            asked: RefCell::default(),
            answers: RefCell::default(),
            failures: RefCell::default(),
            found: RefCell::default(),
            fresh: Cell::new(true),
            moved: Cell::new(false),
            finder: Finder::default(),
            timer: Timer::default(),
            magnet: Latest::default(),
        });
        let data = ui.global::<SpotlightData>();

        macro_rules! callback {
            ($name:ident, |$spotlight:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(&this);
                data.$name(move |$($arg),*| {
                    if let Some($spotlight) = weak.upgrade() { $body; }
                });
            }};
        }

        data.set_placeholder(PLACEHOLDER.into());
        data.set_covers(ModelRc::from(this.cover_rows.clone()));
        data.set_groups(ModelRc::from(this.groups.clone()));
        callback!(on_edited, |this| this.refresh());
        callback!(on_dismiss, |this| this.close());
        callback!(on_submitted, |this| this.submit());
        callback!(on_scope_picked, |this, index| this.pick_scope(index));
        callback!(on_cover_picked, |this, index| this.open_cover(index));
        callback!(on_row_picked, |this, index| this.open_row(index));

        let weak = Rc::downgrade(&this);

        data.on_steered(move |key, control, shift| {
            weak.upgrade()
                .is_some_and(|this| this.steer(&Pressed::plain(key.as_str()), control, shift))
        });

        this
    }

    pub fn toggle(self: &Rc<Self>, ui: &AppWindow, current: Page, stay: bool) {
        let data = ui.global::<SpotlightData>();

        if data.get_open() {
            if !stay {
                self.close();
            }
            return;
        }

        let music = self
            .ctx
            .app
            .search_facets()
            .areas
            .contains(&SearchArea::Music);
        let reaches = REACHES
            .into_iter()
            .filter(|reach| music || *reach != Reach::Music)
            .collect::<Vec<_>>();

        self.current.replace(current);
        self.covers.borrow_mut().clear();
        self.found.borrow_mut().clear();
        ui.global::<HoverCard>().set_open(false);
        data.set_scopes(view::texts(reaches.iter().map(|reach| reach.label())));
        data.set_scope(0);
        data.set_query("".into());
        data.set_scroll(0.0);
        self.reaches.replace(reaches);
        self.refresh();
        data.set_open(true);
        data.set_refocus(data.get_refocus() + 1);
    }

    pub fn close(&self) {
        self.cancel();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();

        if !data.get_open() {
            return;
        }

        data.set_open(false);
        ui.invoke_reclaim_keys();

        if matches!(*self.current.borrow(), Page::Search { .. }) {
            let search = ui.global::<SearchData>();

            search.set_refocus(search.get_refocus() + 1);
        }
    }

    pub fn advance(self: &Rc<Self>) -> bool {
        let asks = self.ctx.ui.upgrade().is_some_and(|ui| {
            let data = ui.global::<SpotlightData>();

            data.get_open() && !data.get_query().trim().is_empty()
        });

        if asks {
            self.perform(Act::Advanced);
        }

        asks
    }

    pub fn key(self: &Rc<Self>, ui: &AppWindow, pressed: &Pressed) -> bool {
        let data = ui.global::<SpotlightData>();

        match pressed.focus_key() {
            Key::Up => self.travel(&data, Way::Up),
            Key::Down => self.travel(&data, Way::Down),
            Key::Escape | Key::GoBack if data.get_query().is_empty() => self.close(),
            Key::Escape | Key::GoBack => {
                data.set_query("".into());
                self.refresh();
            }
            Key::Tab => self.pick_scope(data.get_scope() + 1),
            Key::Left | Key::Right | Key::Enter => {
                let modifiers = pressed.modifiers;
                let control = modifiers.control || modifiers.meta;

                if !self.steer(pressed, control, modifiers.shift) && !control {
                    self.submit();
                }
            }
            _ => return false,
        }
        true
    }

    pub fn artwork(&self, url: &str, image: &Image) {
        for index in 0..self.cover_rows.row_count() {
            if let Some(mut cover) = self.cover_rows.row_data(index)
                && cover.cover_url == url
                && cover.cover.size().width == 0
            {
                cover.cover = image.clone();
                if let Some(known) = self.covers.borrow_mut().get_mut(index) {
                    known.view.cover = image.clone();
                }
                self.cover_rows.set_row_data(index, cover);
            }
        }
    }

    fn data(&self, act: impl FnOnce(&AppWindow, &SpotlightData<'_>)) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            act(&ui, &ui.global::<SpotlightData>());
        }
    }

    fn cancel(&self) {
        self.timer.stop();
        self.finder.cancel();
        self.magnet.cancel();
    }

    fn steer(self: &Rc<Self>, pressed: &Pressed, control: bool, shift: bool) -> bool {
        match (pressed.focus_key(), control, shift) {
            (Key::Left, false, false) => self.data(|_, data| self.travel(data, Way::Left)),
            (Key::Right, false, false) => self.data(|_, data| self.travel(data, Way::Right)),
            (Key::Enter, true, _) => self.perform(Act::Everywhere),
            (Key::Enter, false, true) => {
                let details = self.chosen(|cover| cover.details.clone()).flatten();

                match details {
                    Some(details) => self.perform(details),
                    None => self.submit(),
                }
            }
            _ => return false,
        }
        true
    }

    fn chosen<T>(&self, read: impl FnOnce(&Cover) -> T) -> Option<T> {
        let ui = self.ctx.ui.upgrade()?;
        let index = ui.global::<SpotlightData>().get_cover();

        self.covers
            .borrow()
            .get(usize::try_from(index).ok()?)
            .map(read)
    }

    fn travel(&self, data: &SpotlightData<'_>, way: Way) {
        let covers = self
            .cover_rows
            .row_count()
            .min(usize::try_from(data.get_cover_room()).unwrap_or(1));
        let columns = usize::try_from(data.get_columns()).unwrap_or(1).max(1);
        let mut lines = Vec::new();
        let mut firsts = Vec::new();
        let mut first = 0;

        if covers > 0 {
            lines.push(covers);
        }
        for group in self.groups.iter() {
            let count = group.rows.row_count();
            let across = if group.wide { 1 } else { columns };

            for start in (0..count).step_by(across) {
                lines.push(across.min(count - start));
                firsts.push(first + start);
            }
            first += count;
        }

        if lines.is_empty() {
            return;
        }

        let above = usize::from(covers > 0);
        let (line, place) = match usize::try_from(data.get_row()) {
            Err(_) if covers == 0 => {
                data.set_row(0);
                return;
            }
            Err(_) => (0, usize::try_from(data.get_cover()).unwrap_or_default()),
            Ok(row) => {
                let line = firsts
                    .partition_point(|first| *first <= row)
                    .saturating_sub(1);

                (line + above, row - firsts[line])
            }
        };

        let (line, place) = step(&lines, line, place, way);

        self.moved.set(true);
        match line.checked_sub(above) {
            Some(line) => data.set_row((firsts[line] + place) as i32),
            None => {
                data.set_row(-1);
                data.set_cover(place as i32);
                self.show_actions(data);
            }
        }
    }

    fn pick_scope(self: &Rc<Self>, index: i32) {
        let count = self.reaches.borrow().len() as i32;

        self.data(|_, data| {
            data.set_scope(index.rem_euclid(count.max(1)));
            data.set_refocus(data.get_refocus() + 1);
        });
        self.refresh();
    }

    fn reach(&self, data: &SpotlightData<'_>) -> Reach {
        usize::try_from(data.get_scope())
            .ok()
            .and_then(|index| self.reaches.borrow().get(index).copied())
            .unwrap_or(Reach::All)
    }

    fn refresh(self: &Rc<Self>) {
        self.cancel();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();
        let query = data.get_query();

        self.moved.set(false);
        data.set_notice("".into());

        match parse(&query) {
            Input::Empty => self.welcome(&ui, &data),
            Input::Query(query) => self.search(&data, query, self.reach(&data)),
            Input::Commands(prefix) => {
                let prefix = prefix.to_ascii_lowercase();
                let choices = COMMANDS
                    .iter()
                    .filter(|item| item.name.starts_with(&prefix))
                    .map(|item| {
                        let name = format!("/{}", item.name);

                        Choice::new(
                            name.clone(),
                            "command",
                            Act::Complete(if item.command.takes_text() {
                                format!("{name} ")
                            } else {
                                name
                            }),
                        )
                        .detail(item.label)
                    })
                    .collect();

                self.list(&data, vec![Group::new("Commands", choices)], "");
            }
            Input::Command(command, value) => self.command(&data, command, value),
            Input::UnexpectedArgument(_) => {
                self.list(
                    &data,
                    Vec::new(),
                    "This command stands alone. Remove the text after it.",
                );
            }
            Input::UnknownCommand => {
                self.list(
                    &data,
                    Vec::new(),
                    "There is no such command. Type / to see them all.",
                );
            }
        }
    }

    fn command(self: &Rc<Self>, data: &SpotlightData<'_>, command: Command, value: &str) {
        let reach = match command {
            Command::Anime => Reach::Anime,
            Command::Manga => Reach::Manga,
            Command::Library => Reach::Library,
            Command::Search => Reach::All,
            Command::Magnet if value.is_empty() => {
                self.list(data, Vec::new(), "Paste a magnet link after /magnet.");
                return;
            }
            Command::Magnet => {
                self.single(
                    data,
                    Choice::new("Send magnet link", "downloads", Act::SendMagnet)
                        .detail("Your torrent app starts the download"),
                );
                return;
            }
            Command::Advanced => {
                self.single(
                    data,
                    Choice::new("Advanced search", "advanced", Act::Advanced),
                );
                return;
            }
            Command::Logs => {
                self.single(data, Choice::new("Show recent logs", "log", Act::Logs));
                return;
            }
            Command::Reload => {
                self.single(
                    data,
                    Choice::new("Reload this page", "command", Act::Reload),
                );
                return;
            }
            Command::Spoilers => {
                self.single(
                    data,
                    Choice::new(
                        "Turn spoiler protection on or off",
                        "command",
                        Act::Spoilers,
                    ),
                );
                return;
            }
        };

        self.search(data, value, reach);
    }

    fn single(&self, data: &SpotlightData<'_>, choice: Choice) {
        self.list(data, vec![Group::new("", vec![choice.key(OPEN_KEY)])], "");
    }

    fn list(&self, data: &SpotlightData<'_>, groups: Vec<Group>, status: &str) {
        self.covers.borrow_mut().clear();
        self.found.borrow_mut().clear();
        self.cover_rows.set_vec(Vec::new());
        data.set_cover(0);
        data.set_waiting(false);
        data.set_status(status.into());
        data.set_scroll(0.0);

        let row = if groups.iter().any(|group| !group.choices.is_empty()) {
            0
        } else {
            -1
        };

        self.show_groups(groups);
        data.set_row(row);
    }

    fn show_groups(&self, groups: Vec<Group>) {
        let mut acts = Vec::new();
        let mut rows = self.rows.borrow_mut();
        let mut shown = Vec::new();

        while rows.len() < groups.len() {
            rows.push(Rc::default());
        }

        for (group, model) in groups.into_iter().zip(rows.iter()) {
            let lines = group
                .choices
                .into_iter()
                .map(|choice| {
                    acts.push(choice.act);
                    SpotlightRow {
                        index: acts.len() as i32 - 1,
                        title: choice.title.into(),
                        detail: choice.detail.into(),
                        kind: choice.kind.into(),
                        key: choice.key.into(),
                    }
                })
                .collect::<Vec<_>>();

            sync_rows(model, &lines);
            shown.push(SpotlightGroup {
                heading: group.heading.into(),
                wide: group.wide,
                rows: ModelRc::from(model.clone()),
            });
        }

        self.acts.replace(acts);
        sync_rows(&self.groups, &shown);
    }

    fn show_covers(&self, covers: Vec<Cover>) {
        let shown = covers
            .iter()
            .map(|cover| {
                if cover.view.cover.size().width == 0 {
                    self.ctx
                        .cards
                        .artwork
                        .request(&cover.view.cover_url, Kind::Cover);
                }
                cover.view.clone()
            })
            .collect::<Vec<_>>();

        sync_rows(&self.cover_rows, &shown);
        self.covers.replace(covers);
    }

    fn show_actions(&self, data: &SpotlightData<'_>) {
        match parse(&data.get_query()) {
            Input::Empty => self.show_groups(self.welcome_groups()),
            _ => self.show_groups(self.result_groups()),
        }
    }

    fn cover_choices(&self) -> Vec<Choice> {
        let fresh = self.fresh.get();

        self.chosen(|cover| {
            let mut choices =
                vec![
                    Choice::new(cover.label.clone(), cover.kind, cover.open.clone())
                        .key(if fresh { OPEN_KEY } else { "" }),
                ];

            if let Some(details) = &cover.details {
                choices.push(
                    Choice::new("Details", "details", details.clone()).key(if fresh {
                        DETAILS_KEY
                    } else {
                        ""
                    }),
                );
            }
            choices
        })
        .unwrap_or_default()
    }

    fn welcome(&self, ui: &AppWindow, data: &SpotlightData<'_>) {
        self.fresh.set(true);
        self.found.borrow_mut().clear();
        self.show_covers(self.continue_watching(ui));
        data.set_waiting(false);
        data.set_status("".into());
        data.set_cover(0);
        self.show_groups(self.welcome_groups());
        data.set_scroll(0.0);
        data.set_row(if self.covers.borrow().is_empty() {
            0
        } else {
            -1
        });
    }

    fn continue_watching(&self, ui: &AppWindow) -> Vec<Cover> {
        let library = self.ctx.app.search_library();
        let mut keys = Vec::new();

        ui.global::<HomeData>()
            .get_continue_watching()
            .iter()
            .filter_map(|episode| {
                let key = self.ctx.cards.key(episode.id)?;

                if keys.contains(&key) {
                    return None;
                }
                keys.push(key.clone());

                let poster = library
                    .iter()
                    .find(|card| card.key == key)
                    .map(|card| self.ctx.cards.poster(card, Fetch::Later));
                let (cover, cover_url) = match poster {
                    Some(poster) if !poster.cover_url.is_empty() => {
                        (poster.cover, poster.cover_url)
                    }
                    _ => (episode.thumbnail.clone(), episode.thumbnail_url.clone()),
                };
                let detail = if episode.left.is_empty() {
                    episode.title.to_string()
                } else {
                    episode.left.to_string()
                };

                Some(Cover {
                    label: format!("Resume {}", episode.series),
                    kind: "play",
                    open: Act::Open(Page::resume(key.clone(), Some(episode.series.to_string()))),
                    details: Some(Act::Open(Page::Title(key))),
                    view: SpotlightCover {
                        id: episode.id,
                        title: episode.series.clone(),
                        detail: detail.into(),
                        cover,
                        cover_url,
                    },
                })
            })
            .take(COVERS)
            .collect()
    }

    fn welcome_groups(&self) -> Vec<Group> {
        let mut first = self.cover_choices();

        first.push(
            Choice::new("Advanced search", "advanced", Act::Advanced)
                .key(crate::shortcuts::ADVANCED_KEY),
        );

        let recents = self
            .ctx
            .app
            .search_memory()
            .unwrap_or_default()
            .recent
            .into_iter()
            .map(|query| Choice::new(query.clone(), "search", Act::Repeat(query)))
            .collect::<Vec<_>>();
        let mut groups = vec![Group::new("", first), Group::new("Go to", self.places())];

        if !recents.is_empty() {
            groups.push(Group::new("Recent searches", recents));
        }
        groups.push(Group::new("Settings", settings()));
        groups
    }

    fn places(&self) -> Vec<Choice> {
        [
            ("Home", "home", Page::Home),
            ("Libraries", "libraries", Page::Libraries),
            ("Discover", "discover", Page::Discover),
            ("Search", "search", query_page("", SearchScope::All)),
            ("Schedule", "schedule", Page::Schedule),
            ("Manga", "manga", Page::Manga),
            ("Novels", "novels", Page::Novels),
            ("Books", "books", Page::Books),
            (
                "Downloads",
                "downloads",
                Page::Downloads(DownloadsTab::Queue),
            ),
            ("My lists", "lists", Page::MyLists(MyListsTab::Anime)),
            ("Live TV", "live-tv", Page::LiveTv(LiveTvTab::Guide)),
            ("Music", "music", Page::Music),
            ("Stats", "stats", Page::Stats),
            (
                "Extensions",
                "extension",
                Page::Extensions(ExtensionsTab::Installed),
            ),
            (
                "Auto downloader",
                "rss",
                Page::AutoDownloader(Default::default()),
            ),
        ]
        .into_iter()
        .filter(|(_, _, page)| !matches!(page, Page::LiveTv(_)) || self.ctx.app.live_tv_enabled())
        .map(|(label, kind, page)| Choice::new(label, kind, Act::Open(page)))
        .collect()
    }

    fn result_groups(&self) -> Vec<Group> {
        let conditions = self.asked.borrow();
        let text = conditions.text();
        let mut first = self.cover_choices();

        let lead = first.is_empty() || !self.fresh.get();
        let library = conditions.library.is_some();

        first.push(
            Choice::new(
                if library {
                    format!("Search my library for “{text}”")
                } else {
                    format!("Search everywhere for “{text}”")
                },
                "search",
                Act::Everywhere,
            )
            .key(if lead { OPEN_KEY } else { SEARCH_KEY }),
        );
        first.push(
            Choice::new("Advanced search", "advanced", Act::Advanced)
                .key(crate::shortcuts::ADVANCED_KEY),
        );

        let wanted = text.to_lowercase();
        let fits = |choice: &Choice| {
            choice
                .title
                .to_lowercase()
                .split_whitespace()
                .any(|word| word.starts_with(&wanted))
                || choice.title.to_lowercase().starts_with(&wanted)
        };
        let mut places = self
            .places()
            .into_iter()
            .chain(settings())
            .filter(fits)
            .take(PLACES)
            .collect::<Vec<_>>();

        if places.is_empty() {
            places = self
                .places()
                .into_iter()
                .filter(|choice| matches!(choice.kind, "schedule" | "downloads"))
                .collect();
        }

        let extensions = self
            .found
            .borrow()
            .iter()
            .filter_map(|hit| match &hit.hit {
                SearchHit::Extension { id, name, kind } => Some(
                    Choice::new(
                        name.clone(),
                        "extension",
                        Act::Open(Page::InstalledExtension(id.clone())),
                    )
                    .detail(kind.clone()),
                ),
                _ => None,
            })
            .take(EXTENSIONS)
            .collect::<Vec<_>>();
        let mut groups = vec![Group::new("", first), Group::new("Go to", places)];

        if !extensions.is_empty() {
            groups.push(Group::new("Extensions", extensions));
        }
        groups
    }

    fn search(self: &Rc<Self>, data: &SpotlightData<'_>, query: &str, reach: Reach) {
        if query.is_empty() {
            self.list(data, Vec::new(), "Type a title to search for.");
            return;
        }

        let conditions = reach.conditions(query);
        let slots = self.ctx.app.search_slots(&conditions);

        self.asked.replace(conditions);
        self.fresh.set(false);
        self.failures.borrow_mut().clear();
        self.answers
            .replace(slots.iter().map(|slot| (*slot, None)).collect());
        data.set_status("".into());
        data.set_row(-1);
        data.set_waiting(self.covers.borrow().is_empty());
        self.show_groups(self.result_groups());

        if slots.is_empty() {
            self.settle(data);
            return;
        }

        let (near, far): (Vec<_>, Vec<_>) = slots
            .into_iter()
            .partition(|slot| *slot == SearchSlot::Library);
        let weak = Rc::downgrade(self);

        if !far.is_empty() {
            self.timer.start(TimerMode::SingleShot, DEBOUNCE, move || {
                if let Some(this) = weak.upgrade() {
                    this.ask(&far);
                }
            });
        }
        self.ask(&near);
    }

    fn ask(self: &Rc<Self>, slots: &[SearchSlot]) {
        let conditions = self.asked.borrow().clone();

        for slot in slots.iter().copied() {
            let weak = Rc::downgrade(self);

            self.finder
                .ask(&self.ctx, slot, &conditions, 1, move |answer| {
                    let Some(this) = weak.upgrade() else { return };

                    for name in answer.failures.iter().map(view::failure_name) {
                        let mut failures = this.failures.borrow_mut();

                        if !failures.contains(&name) {
                            failures.push(name);
                        }
                    }
                    for (other, place) in this.answers.borrow_mut().iter_mut() {
                        if *other == slot {
                            *place = Some(answer.hits.clone());
                        }
                    }
                    this.data(|_, data| this.settle(data));
                });
        }
    }

    fn settle(&self, data: &SpotlightData<'_>) {
        let conditions = self.asked.borrow().clone();
        let (answers, waiting) = {
            let answers = self.answers.borrow();
            let hits = answers
                .iter()
                .filter_map(|(_, hits)| hits.clone())
                .flatten()
                .collect::<Vec<_>>();

            (hits, answers.iter().any(|(_, hits)| hits.is_none()))
        };

        if answers.is_empty() && waiting {
            return;
        }

        let first = !self.fresh.replace(true);
        let ranked = arrange(&conditions, &[], answers.clone());
        let better = ranked.first().is_some_and(|best| {
            best.rank == 0
                && self
                    .found
                    .borrow()
                    .first()
                    .is_none_or(|shown| shown.rank > 0)
        });

        if first || (better && !self.moved.get()) {
            self.found.replace(ranked);
        } else {
            let more = arrange(&conditions, &self.found.borrow(), answers);

            self.found.borrow_mut().extend(more);
        }

        let covers = self
            .found
            .borrow()
            .iter()
            .filter_map(|hit| self.cover(hit))
            .take(COVERS)
            .collect::<Vec<_>>();
        let nothing = covers.is_empty() && !waiting;
        let failures = self.failures.borrow();

        data.set_waiting(covers.is_empty() && waiting);
        data.set_status(
            if nothing && failures.is_empty() {
                format!("Nothing found for “{}”.", conditions.text())
            } else {
                String::new()
            }
            .into(),
        );
        data.set_notice(view::notice(&failures, &[]).into());

        if first {
            data.set_cover(0);
        }
        self.show_covers(covers);
        self.show_groups(self.result_groups());
    }

    fn cover(&self, hit: &StageHit) -> Option<Cover> {
        let poster = view::poster(&self.ctx.cards, hit, 0);
        let mut view = SpotlightCover {
            id: 0,
            title: poster.title,
            detail: poster.format_line,
            cover: poster.cover,
            cover_url: poster.cover_url,
        };

        match &hit.hit {
            SearchHit::Title { card, route } => {
                let page = Page::from_route(route.clone()).ok()?;
                let title = card.title.clone();
                let playable = hit.owned && hit.credit.is_none() && card.kind != TitleKind::Manga;

                let (label, kind, open, details) = if playable {
                    let resumes = view::card_label(&self.ctx, card).starts_with("Resume");

                    (
                        format!("{} {title}", if resumes { "Resume" } else { "Play" }),
                        "play",
                        Act::Play(card.key.clone(), title),
                        Some(Act::Open(page)),
                    )
                } else if card.kind == TitleKind::Manga {
                    (format!("Read {title}"), "read", Act::Open(page), None)
                } else {
                    (format!("Open {title}"), "details", Act::Open(page), None)
                };

                if hit.credit.is_none() {
                    view.detail = if card.year > 0 {
                        format!("{} · {}", kind_name(card.kind), card.year)
                    } else {
                        kind_name(card.kind).to_owned()
                    }
                    .into();
                }

                Some(Cover {
                    view,
                    label,
                    kind,
                    open,
                    details,
                })
            }
            SearchHit::Request(summary) => Some(Cover {
                label: format!("Request {}", summary.title),
                kind: "details",
                open: Act::Request(summary.kind, summary.tmdb_id),
                details: None,
                view,
            }),
            SearchHit::Extension { .. } => None,
        }
    }

    fn submit(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();
        let row = data.get_row();

        if row >= 0 {
            self.open_row(row);
        } else if !self.covers.borrow().is_empty() && self.fresh.get() {
            self.open_cover(data.get_cover());
        } else if !matches!(parse(&data.get_query()), Input::Empty)
            && !self.acts.borrow().is_empty()
        {
            self.perform(Act::Everywhere);
        }
    }

    fn open_cover(self: &Rc<Self>, index: i32) {
        let open = usize::try_from(index).ok().and_then(|index| {
            self.covers
                .borrow()
                .get(index)
                .map(|cover| cover.open.clone())
        });

        if let Some(open) = open {
            self.perform(open);
        }
    }

    fn open_row(self: &Rc<Self>, index: i32) {
        let act = usize::try_from(index)
            .ok()
            .and_then(|index| self.acts.borrow().get(index).cloned());

        if let Some(act) = act {
            self.perform(act);
        }
    }

    fn perform(self: &Rc<Self>, act: Act) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();
        let searched = matches!(
            parse(&data.get_query()),
            Input::Query(_)
                | Input::Command(
                    Command::Anime | Command::Manga | Command::Library | Command::Search,
                    _
                )
        );
        let asked = if searched {
            self.asked.borrow().clone()
        } else {
            SearchConditions::default()
        };

        match act {
            Act::Open(page) => {
                self.leave_with(&asked);
                self.ctx.open(page);
            }
            Act::Play(key, title) => {
                self.leave_with(&asked);
                self.ctx.open(view::start_page(&self.ctx, key, title));
            }
            Act::Request(kind, id) => {
                self.leave_with(&asked);
                seerr::open_request(&ui, kind, id);
            }
            Act::Everywhere | Act::Advanced => {
                self.leave_with(&asked);
                self.ctx.open(Page::Search {
                    conditions: Box::new(asked),
                    advanced: matches!(act, Act::Advanced),
                });
            }
            Act::Complete(query) | Act::Repeat(query) => {
                data.set_query(query.into());
                data.set_refocus(data.get_refocus() + 1);
                self.refresh();
            }
            Act::Logs => self.logs(&data),
            Act::Reload => {
                self.close();
                self.ctx.reload();
            }
            Act::Spoilers => {
                self.close();
                self.ctx.toggle_spoilers();
            }
            Act::SendMagnet => {
                if let Input::Command(Command::Magnet, magnet) = parse(&data.get_query()) {
                    self.send_magnet(&data, magnet.to_owned());
                }
            }
            Act::Nothing => {}
        }
    }

    fn leave_with(&self, asked: &SearchConditions) {
        remember(&self.ctx, asked.text());
        self.close();
    }

    fn logs(&self, data: &SpotlightData<'_>) {
        let entries = self
            .ctx
            .app
            .diagnostics()
            .map(|diagnostics| {
                diagnostics
                    .recent_logs()
                    .into_iter()
                    .rev()
                    .take(LOGS)
                    .map(|entry| {
                        let message = entry.fields.get("message").map_or("", String::as_str);
                        let detail = entry.fields.get("error").map_or_else(
                            || message.to_owned(),
                            |error| format!("{message} · {error}"),
                        );

                        Choice::new(
                            format!("{} · {}", entry.level, entry.target),
                            "log",
                            Act::Nothing,
                        )
                        .detail(&detail)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        if entries.is_empty() {
            self.list(data, Vec::new(), "There are no recent logs.");
        } else {
            self.list(
                data,
                vec![Group {
                    wide: true,
                    ..Group::new("Recent logs", entries)
                }],
                "",
            );
        }
    }

    fn send_magnet(self: &Rc<Self>, data: &SpotlightData<'_>, magnet: String) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.list(data, Vec::new(), "Sending the magnet link…");
        self.magnet.run(
            &self.ctx,
            async move { app.submit_magnet(&magnet).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                match result {
                    Ok(()) => {
                        this.close();
                        this.ctx.toast("Magnet link sent to your torrent app");
                    }
                    Err(error) => {
                        this.refresh();
                        this.data(|_, data| data.set_notice(error.to_string().into()));
                    }
                }
            },
        );
    }
}

fn settings() -> Vec<Choice> {
    [
        ("Look and feel", SettingsTab::Appearance),
        ("Home settings", SettingsTab::Home),
        ("Library and servers", SettingsTab::LocalLibrary),
        ("Media sources", SettingsTab::MediaSources),
        ("Playback", SettingsTab::Player),
        ("Reading", SettingsTab::Manga),
        ("Streaming and downloads", SettingsTab::OnlineStreaming),
        ("Accounts and sharing", SettingsTab::Discord),
        ("Shortcuts and backup", SettingsTab::KeyboardShortcuts),
        ("About Akaru", SettingsTab::About),
        ("Profiles and accounts", SettingsTab::ProfilesAndAccounts),
        ("Media servers", SettingsTab::MediaServers),
        ("Live TV settings", SettingsTab::LiveTv),
        ("Requests", SettingsTab::Requests),
        ("Auto downloader settings", SettingsTab::AutoDownloader),
        ("Akaru Link", SettingsTab::AkaruLink),
    ]
    .into_iter()
    .map(|(label, tab)| Choice::new(label, "settings", Act::Open(Page::Settings(tab))))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{Way, step};

    #[test]
    fn arrows_walk_covers_and_rows_as_they_stand_on_screen() {
        let lines = [6, 2, 2, 1];

        assert_eq!(step(&lines, 0, 0, Way::Right), (0, 1));
        assert_eq!(step(&lines, 0, 5, Way::Right), (0, 5));
        assert_eq!(step(&lines, 0, 0, Way::Left), (0, 0));
        assert_eq!(step(&lines, 0, 1, Way::Down), (1, 0));
        assert_eq!(step(&lines, 0, 4, Way::Down), (1, 1));
        assert_eq!(step(&lines, 1, 1, Way::Down), (2, 1));
        assert_eq!(step(&lines, 2, 1, Way::Down), (3, 0));
        assert_eq!(step(&lines, 3, 0, Way::Down), (3, 0));
        assert_eq!(step(&lines, 1, 1, Way::Up), (0, 3));
        assert_eq!(step(&lines, 0, 3, Way::Up), (0, 3));
    }
}
