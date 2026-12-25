use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    Card, SearchArea, SearchConditions, SearchHit, SearchScope, SearchSlot, StageHit, TitleKind,
    arrange,
};
use akaru_focus::Key;
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, HomeData, HoverCard, SearchData, SpotlightCover, SpotlightData, SpotlightGroup,
    SpotlightRow, SpotlightTool,
    artwork::Kind,
    cards::Fetch,
    diff_model::sync_rows,
    form,
    keys::Pressed,
    latest::Latest,
    navigation::Page,
    pages::{
        Context,
        search::{Finder, remember, view},
        seerr,
    },
    shortcuts::ADVANCED_KEY,
};

mod choice;
mod command;
mod link;
mod places;
mod travel;

use choice::{Act, Choice, Cover, Group, Shape, Tool};
use command::{COMMANDS, Command, Input, parse};
use link::Links;
use travel::{Lines, Spot, Way};

const DEBOUNCE: Duration = Duration::from_millis(250);
const COVERS: usize = 5;
const EXTENSIONS: usize = 2;
const PLACES: usize = 4;
const RECENTS: usize = 5;
const FEW_RECENTS: usize = 3;
const LOGS: usize = 40;

const PLACEHOLDER: &str = "Search, paste a link, or type / for commands";
const HELP: &str = "Type a title, a page or a setting, or paste a link.";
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

pub struct Spotlight {
    ctx: Rc<Context>,
    current: RefCell<Page>,
    covers: RefCell<Vec<Cover>>,
    choices: RefCell<Vec<Choice>>,
    shapes: RefCell<Vec<(Shape, usize)>>,
    tools: RefCell<Vec<Tool>>,
    cover_rows: Rc<VecModel<SpotlightCover>>,
    groups: Rc<VecModel<SpotlightGroup>>,
    rows: RefCell<Vec<Rc<VecModel<SpotlightRow>>>>,
    tool_rows: Rc<VecModel<SpotlightTool>>,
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
    links: Links,
}

impl Spotlight {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            current: RefCell::new(Page::Home),
            covers: RefCell::default(),
            choices: RefCell::default(),
            shapes: RefCell::default(),
            tools: RefCell::default(),
            cover_rows: Rc::default(),
            groups: Rc::default(),
            rows: RefCell::default(),
            tool_rows: Rc::default(),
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
            links: Links::default(),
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
        data.set_tools(ModelRc::from(this.tool_rows.clone()));
        callback!(on_edited, |this| this.refresh());
        callback!(on_dismiss, |this| this.close());
        callback!(on_submitted, |this| this.submit());
        callback!(on_scope_picked, |this, index| this.pick_scope(index));
        callback!(on_cover_picked, |this, index| this.open_cover(index));
        callback!(on_row_picked, |this, index| this.open_row(index));
        callback!(on_tool_picked, |this, index| this.use_tool(index));
        callback!(on_cover_room_changed, |this| this
            .data(|_, data| this.fit_covers(data)));
        callback!(on_quality_picked, |this, index| this.data(|_, data| {
            this.pick_quality(data, index.max(0) as usize);
            data.set_refocus(data.get_refocus() + 1);
        }));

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

        let away = current != Page::Home;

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

        if away && !self.ctx.sample.get() {
            self.renew_covers();
        }
    }

    fn renew_covers(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.currently_watching().await },
            move |watching| {
                if let (Some(this), Ok(watching)) = (weak.upgrade(), watching) {
                    this.take_covers(&watching);
                }
            },
        );
    }

    fn take_covers(&self, watching: &[Card]) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();

        if !data.get_open() || *self.current.borrow() == Page::Home {
            return;
        }

        let episodes = watching
            .iter()
            .map(|card| self.ctx.cards.wide(card))
            .collect::<Vec<_>>();

        ui.global::<HomeData>()
            .set_continue_watching(ModelRc::new(VecModel::from(episodes)));

        if !self.moved.get() && matches!(parse(&data.get_query()), Input::Empty) {
            self.welcome(&ui, &data);
        }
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
            Key::Tab if data.get_scoped() => self.pick_scope(data.get_scope() + 1),
            Key::Tab => self.travel(&data, Way::Down),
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
        self.link_picture(url, image);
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
        self.links.clear();
    }

    fn steer(self: &Rc<Self>, pressed: &Pressed, control: bool, shift: bool) -> bool {
        match (pressed.focus_key(), control, shift) {
            (Key::Left, false, false) => self.data(|_, data| self.travel(data, Way::Left)),
            (Key::Right, false, false) => self.data(|_, data| self.travel(data, Way::Right)),
            (Key::Enter, true, _) => self.perform(Act::Everywhere),
            (Key::Enter, false, true) => match self.details() {
                Some(details) => self.perform(details),
                None => self.submit(),
            },
            _ => return false,
        }
        true
    }

    fn details(&self) -> Option<Act> {
        let ui = self.ctx.ui.upgrade()?;

        if matches!(self.spot(&ui.global::<SpotlightData>()), Spot::Tool(_)) {
            return None;
        }
        self.near(DETAILS_KEY)
    }

    fn near(&self, key: &str) -> Option<Act> {
        self.tools
            .borrow()
            .iter()
            .find(|tool| !tool.aside && tool.key == key)
            .map(|tool| tool.act.clone())
    }

    fn spot(&self, data: &SpotlightData<'_>) -> Spot {
        if let Ok(tool) = usize::try_from(data.get_tool()) {
            Spot::Tool(tool)
        } else if let Ok(row) = usize::try_from(data.get_row()) {
            Spot::Row(row)
        } else if self.links.open() {
            Spot::Card
        } else {
            Spot::Cover(usize::try_from(data.get_cover()).unwrap_or_default())
        }
    }

    fn covers_shown(&self, data: &SpotlightData<'_>) -> usize {
        let room = usize::try_from(data.get_cover_room()).unwrap_or(1);

        self.cover_rows.row_count().min(room)
    }

    fn fit_covers(&self, data: &SpotlightData<'_>) {
        let last = self.covers_shown(data).saturating_sub(1) as i32;

        if data.get_cover() > last {
            data.set_cover(last);
            self.show_tools(data);
        }
    }

    fn lines(&self, data: &SpotlightData<'_>) -> Lines {
        let columns = usize::try_from(data.get_columns()).unwrap_or(1);
        let mut lines = Lines::default();

        if self.links.open() {
            lines.card();
        } else {
            lines.covers(self.covers_shown(data));
        }
        for (shape, count) in self.shapes.borrow().iter().copied() {
            let across = match shape {
                Shape::Rows => 1,
                Shape::Pairs => columns,
                Shape::Words => count,
            };

            lines.rows(count, across);
        }
        lines.tools(self.tools.borrow().len());
        lines
    }

    fn travel(&self, data: &SpotlightData<'_>, way: Way) {
        if self.spot(data) == Spot::Card && self.turn_quality(data, way) {
            return;
        }

        let Some(spot) = self.lines(data).step(self.spot(data), way) else {
            return;
        };

        self.moved.set(true);
        self.stand(data, spot);
        if !matches!(spot, Spot::Tool(_)) {
            self.show_tools(data);
        }
    }

    fn stand(&self, data: &SpotlightData<'_>, spot: Spot) {
        let (row, tool) = match spot {
            Spot::Card => (-1, -1),
            Spot::Cover(index) => {
                data.set_cover(index as i32);
                (-1, -1)
            }
            Spot::Row(index) => (index as i32, -1),
            Spot::Tool(index) => (data.get_row(), index as i32),
        };

        data.set_row(row);
        data.set_tool(tool);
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

        let input = parse(&query);

        self.moved.set(false);
        data.set_linked(false);
        data.set_notice("".into());
        data.set_scoped(matches!(input, Input::Query(_)));

        match input {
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

                self.list(&data, vec![Group::new("", Shape::Pairs, choices)], "");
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
            Command::Go => {
                let groups = [
                    ("Pages", places::pages(self.ctx.app.live_tv_enabled())),
                    (
                        "Settings",
                        places::settings(!form::is_touched(&self.ctx.ui)),
                    ),
                ]
                .into_iter()
                .map(|(heading, places)| {
                    Group::new(heading, Shape::Pairs, places::fitting(places, value))
                })
                .filter(|group| !group.choices.is_empty())
                .collect::<Vec<_>>();
                let status = if groups.is_empty() {
                    "There is no such page or setting."
                } else {
                    ""
                };

                self.list(data, groups, status);
                return;
            }
            Command::Link => {
                self.look_up(data, value);
                return;
            }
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
        self.list(data, vec![Group::new("", Shape::Rows, vec![choice])], "");
    }

    fn list(&self, data: &SpotlightData<'_>, groups: Vec<Group>, status: &str) {
        self.covers.borrow_mut().clear();
        self.found.borrow_mut().clear();
        self.cover_rows.set_vec(Vec::new());
        data.set_waiting(false);
        data.set_status(status.into());
        data.set_scroll(0.0);
        self.show_groups(groups);
        self.begin(data, None);
    }

    fn begin(&self, data: &SpotlightData<'_>, wanted: Option<Spot>) {
        let first = wanted.unwrap_or_else(|| {
            if self.links.open() {
                Spot::Card
            } else if self.covers.borrow().is_empty() && !self.choices.borrow().is_empty() {
                Spot::Row(0)
            } else {
                Spot::Cover(0)
            }
        });

        self.stand(data, first);
        self.show_tools(data);
    }

    fn show_groups(&self, groups: Vec<Group>) {
        let mut choices = Vec::new();
        let mut shapes = Vec::new();
        let mut rows = self.rows.borrow_mut();
        let mut shown = Vec::new();

        while rows.len() < groups.len() {
            rows.push(Rc::default());
        }

        for (group, model) in groups.into_iter().zip(rows.iter()) {
            let lines = group
                .choices
                .iter()
                .enumerate()
                .map(|(place, choice)| SpotlightRow {
                    index: (choices.len() + place) as i32,
                    title: choice.title.as_str().into(),
                    detail: choice.detail.as_str().into(),
                    kind: choice.kind.into(),
                })
                .collect::<Vec<_>>();

            sync_rows(model, &lines);
            shapes.push((group.shape, lines.len()));
            shown.push(SpotlightGroup {
                heading: group.heading.into(),
                worded: group.shape == Shape::Words,
                across: if group.shape == Shape::Pairs { 2 } else { 1 },
                rows: ModelRc::from(model.clone()),
            });
            choices.extend(group.choices);
        }

        self.choices.replace(choices);
        self.shapes.replace(shapes);
        sync_rows(&self.groups, &shown);
    }

    fn show_tools(&self, data: &SpotlightData<'_>) {
        let query = data.get_query();
        let input = parse(&query);
        let searching = input.searches();
        let mut tools = self.near_tools(data, searching);

        if searching {
            if !tools.iter().any(|tool| matches!(tool.act, Act::Everywhere)) {
                tools.push(Tool::aside(
                    self.search_label(),
                    SEARCH_KEY,
                    Act::Everywhere,
                ));
            }
            tools.push(Tool::aside("Advanced search", ADVANCED_KEY, Act::Advanced));
        } else if input == Input::Empty {
            tools.push(Tool::aside("Commands", "/", Act::Complete("/".to_owned())));
            tools.push(Tool::aside("Advanced search", ADVANCED_KEY, Act::Advanced));
        }

        let shown = tools
            .iter()
            .map(|tool| SpotlightTool {
                label: tool.label.as_str().into(),
                key: tool.key.into(),
                aside: tool.aside,
            })
            .collect::<Vec<_>>();

        let before = self.tools.replace(tools);
        let chosen = usize::try_from(data.get_tool())
            .ok()
            .and_then(|index| before.get(index));

        sync_rows(&self.tool_rows, &shown);
        if let Some(chosen) = chosen {
            let place = shown
                .iter()
                .position(|tool| tool.label.as_str() == chosen.label);

            data.set_tool(place.map_or(-1, |place| place as i32));
        }
    }

    fn chosen_row(&self, data: &SpotlightData<'_>) -> Option<Choice> {
        let row = usize::try_from(data.get_row()).ok()?;

        self.choices.borrow().get(row).cloned()
    }

    fn follow_row(&self, data: &SpotlightData<'_>, chosen: &Choice) {
        let place = self
            .choices
            .borrow()
            .iter()
            .position(|choice| choice.kind == chosen.kind && choice.title == chosen.title);

        match place {
            Some(place) => data.set_row(place as i32),
            None => self.begin(data, None),
        }
    }

    fn near_tools(&self, data: &SpotlightData<'_>, searching: bool) -> Vec<Tool> {
        if let Ok(row) = usize::try_from(data.get_row()) {
            return self
                .choices
                .borrow()
                .get(row)
                .filter(|choice| !choice.act.verb().is_empty())
                .map(|choice| {
                    let further = match choice.act {
                        Act::PlayLink(index) => Some(Act::SaveLink(index)),
                        _ => None,
                    };

                    [(OPEN_KEY, Some(choice.act.clone())), (DETAILS_KEY, further)]
                        .into_iter()
                        .filter_map(|(key, act)| act.map(|act| Tool::near(act.verb(), key, act)))
                        .collect()
                })
                .unwrap_or_default();
        }
        if self.links.open() {
            return self.link_tools();
        }

        let covers = self.covers.borrow();
        let cover = usize::try_from(data.get_cover())
            .ok()
            .and_then(|index| covers.get(index))
            .filter(|_| self.fresh.get());

        match cover {
            Some(cover) => [
                Some(Tool::near(
                    cover.label.clone(),
                    OPEN_KEY,
                    cover.open.clone(),
                )),
                cover
                    .details
                    .clone()
                    .map(|details| Tool::near("Details", DETAILS_KEY, details)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            None if searching => vec![Tool::near(self.search_label(), OPEN_KEY, Act::Everywhere)],
            None => Vec::new(),
        }
    }

    fn search_label(&self) -> &'static str {
        if self.asked.borrow().library.is_some() {
            "Search my library"
        } else {
            "Search everywhere"
        }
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

    fn welcome(&self, ui: &AppWindow, data: &SpotlightData<'_>) {
        self.fresh.set(true);
        self.found.borrow_mut().clear();
        self.show_covers(self.continue_watching(ui));

        let room = if data.get_columns() > 1 {
            RECENTS
        } else {
            FEW_RECENTS
        };
        let recents = self
            .ctx
            .app
            .search_memory()
            .unwrap_or_default()
            .recent
            .into_iter()
            .take(room)
            .map(|query| Choice::new(query.clone(), "search", Act::Repeat(query)))
            .collect::<Vec<_>>();
        let status = if self.covers.borrow().is_empty() {
            HELP
        } else {
            ""
        };

        data.set_waiting(false);
        data.set_status(status.into());
        data.set_scroll(0.0);
        self.show_groups(if recents.is_empty() {
            Vec::new()
        } else {
            vec![Group::new("Recent", Shape::Words, recents)]
        });
        self.begin(data, None);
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
                    label: "Resume".to_owned(),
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

    fn found_places(&self, query: &str) -> Vec<Choice> {
        let named = |places: Vec<Choice>, name: &'static str| {
            places
                .into_iter()
                .map(move |place| place.detail(name))
                .collect::<Vec<_>>()
        };
        let mut places = named(places::pages(self.ctx.app.live_tv_enabled()), "Page");

        places.extend(named(
            places::settings(!form::is_touched(&self.ctx.ui)),
            "Settings",
        ));
        places::fitting(places, query)
            .into_iter()
            .take(PLACES)
            .collect()
    }

    fn result_groups(&self) -> Vec<Group> {
        let asked = self.asked.borrow();
        let query = asked.text().to_lowercase();
        let answers = |name: &str| self.fresh.get() || name.to_lowercase().contains(&query);

        let mut choices = self.found_places(asked.text());

        choices.extend(
            self.found
                .borrow()
                .iter()
                .filter_map(|hit| match &hit.hit {
                    SearchHit::Extension { id, name, kind } if answers(name) => Some(
                        Choice::new(
                            name.clone(),
                            "extension",
                            Act::Open(Page::InstalledExtension(id.clone())),
                        )
                        .detail(kind.clone()),
                    ),
                    _ => None,
                })
                .take(EXTENSIONS),
        );

        if choices.is_empty() {
            Vec::new()
        } else {
            vec![Group::new("", Shape::Pairs, choices)]
        }
    }

    fn named_place(&self, query: &str) -> Option<Spot> {
        self.choices
            .borrow()
            .iter()
            .position(|choice| choice.title.eq_ignore_ascii_case(query))
            .map(Spot::Row)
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
        data.set_waiting(self.covers.borrow().is_empty());
        self.show_groups(self.result_groups());
        self.begin(
            data,
            Some(self.named_place(query).unwrap_or(Spot::Cover(0))),
        );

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

        let chosen = self.chosen_row(data);

        if first {
            data.set_cover(0);
        }
        self.show_covers(covers);
        self.show_groups(self.result_groups());
        if let Some(chosen) = chosen {
            self.follow_row(data, &chosen);
        }
        self.show_tools(data);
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
            SearchHit::Title { card, .. } => {
                let page = view::destination(hit)?;
                let title = card.title.clone();
                let playable = hit.owned && hit.credit.is_none() && card.kind != TitleKind::Manga;

                let (label, open, details) = if playable {
                    let resumes = view::card_label(&self.ctx, card).starts_with("Resume");

                    (
                        if resumes { "Resume" } else { "Play" },
                        Act::Play {
                            title: card.key.clone(),
                            copy: card.server_copy.clone(),
                            name: title,
                        },
                        Some(Act::Open(page)),
                    )
                } else if card.kind == TitleKind::Manga {
                    ("Read", Act::Open(page), None)
                } else {
                    ("Open", Act::Open(page), None)
                };

                if hit.credit.is_none() {
                    view.detail = if card.year > 0 {
                        format!("{} · {}", view::format_name(hit, card), card.year)
                    } else {
                        view::format_name(hit, card).to_owned()
                    }
                    .into();
                }

                Some(Cover {
                    view,
                    label: label.to_owned(),
                    open,
                    details,
                })
            }
            SearchHit::Request(summary) => Some(Cover {
                label: "Request".to_owned(),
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

        match self.spot(&data) {
            Spot::Tool(index) => self.use_tool(index as i32),
            Spot::Row(index) => self.open_row(index as i32),
            Spot::Card => {
                if let Some(act) = self.near(OPEN_KEY) {
                    self.perform(act);
                }
            }
            Spot::Cover(index) if !self.covers.borrow().is_empty() && self.fresh.get() => {
                self.open_cover(index as i32);
            }
            Spot::Cover(_) if parse(&data.get_query()).searches() => {
                self.perform(Act::Everywhere);
            }
            Spot::Cover(_) => {}
        }
    }

    fn use_tool(self: &Rc<Self>, index: i32) {
        let act = usize::try_from(index)
            .ok()
            .and_then(|index| self.tools.borrow().get(index).map(|tool| tool.act.clone()));

        if let Some(act) = act {
            self.perform(act);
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
        let act = usize::try_from(index).ok().and_then(|index| {
            self.choices
                .borrow()
                .get(index)
                .map(|choice| choice.act.clone())
        });

        if let Some(act) = act {
            self.perform(act);
        }
    }

    fn perform(self: &Rc<Self>, act: Act) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();
        let searched = parse(&data.get_query()).searches();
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
            Act::Play { title, copy, name } => {
                self.leave_with(&asked);
                self.ctx
                    .open(view::start_page(&self.ctx, title, copy, name));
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
            Act::PlayLink(index) => self.play_link(index),
            Act::SaveLink(index) => self.save_link(index),
            Act::NextQuality => self.next_quality(&data),
            Act::Browse(address) => {
                self.close();
                self.ctx.browse(address, "link");
            }
            Act::Retry => self.refresh(),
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
                vec![Group::new("Recent logs", Shape::Rows, entries)],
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
