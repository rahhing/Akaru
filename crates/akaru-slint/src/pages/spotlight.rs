use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    DownloadsTab, ExtensionsTab, LiveTvTab, MyListsTab, SearchFilters, SearchScope, SettingsTab,
};
use akaru_focus::Key;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode};

use crate::{
    AppWindow, HomeData, HoverCard, SearchData, SearchRow, SpotlightData,
    keys::Pressed,
    navigation::Page,
    pages::{
        Context,
        search::{Entry, entries, keyboard_step, move_selection, query_page, rows},
    },
};

const DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Anime,
    Manga,
    Library,
    Search,
    Magnet,
    Logs,
    Reload,
    Spoilers,
}

struct Definition {
    name: &'static str,
    label: &'static str,
    command: Command,
}

const COMMANDS: &[Definition] = &[
    Definition {
        name: "anime",
        label: "Search AniList anime",
        command: Command::Anime,
    },
    Definition {
        name: "manga",
        label: "Search AniList manga",
        command: Command::Manga,
    },
    Definition {
        name: "library",
        label: "Search the local library",
        command: Command::Library,
    },
    Definition {
        name: "search",
        label: "Search all sources",
        command: Command::Search,
    },
    Definition {
        name: "magnet",
        label: "Send a magnet link",
        command: Command::Magnet,
    },
    Definition {
        name: "logs",
        label: "Show recent logs",
        command: Command::Logs,
    },
    Definition {
        name: "reload",
        label: "Reload the current page",
        command: Command::Reload,
    },
    Definition {
        name: "spoilers",
        label: "Toggle spoiler protection",
        command: Command::Spoilers,
    },
];

#[derive(Debug, PartialEq, Eq)]
enum Input<'a> {
    Empty,
    Query(&'a str),
    Commands(&'a str),
    Command(Command, &'a str),
    UnexpectedArgument(Command),
    UnknownCommand,
}

fn parse(input: &str) -> Input<'_> {
    let input = input.trim_start();
    let Some(command) = input.strip_prefix('/') else {
        return if input.is_empty() {
            Input::Empty
        } else if input
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("magnet:?"))
        {
            Input::Command(Command::Magnet, input.trim())
        } else {
            Input::Query(input.trim())
        };
    };
    let (name, value) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let value = value.trim();

    if let Some(definition) = COMMANDS
        .iter()
        .find(|definition| definition.name.eq_ignore_ascii_case(name))
    {
        return if !value.is_empty()
            && matches!(
                definition.command,
                Command::Logs | Command::Reload | Command::Spoilers
            ) {
            Input::UnexpectedArgument(definition.command)
        } else {
            Input::Command(definition.command, value)
        };
    }

    if value.is_empty()
        && COMMANDS
            .iter()
            .any(|definition| definition.name.starts_with(&name.to_ascii_lowercase()))
    {
        Input::Commands(name)
    } else {
        Input::UnknownCommand
    }
}

impl Command {
    fn scope(self) -> Option<SearchScope> {
        match self {
            Self::Anime => Some(SearchScope::Anime),
            Self::Manga => Some(SearchScope::Manga),
            Self::Library => Some(SearchScope::Library),
            Self::Search => Some(SearchScope::All),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Action {
    Complete(String),
    Logs,
    Reload,
    Spoilers,
    SendMagnet,
}

pub struct Spotlight {
    ctx: Rc<Context>,
    current: RefCell<Page>,
    entries: RefCell<Vec<Entry>>,
    actions: RefCell<Vec<Option<Action>>>,
    timer: Timer,
    task: RefCell<Option<tokio::task::AbortHandle>>,
    generation: Cell<u64>,
}

impl Spotlight {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            current: RefCell::new(Page::Home),
            entries: RefCell::default(),
            actions: RefCell::default(),
            timer: Timer::default(),
            task: RefCell::default(),
            generation: Cell::new(0),
        });
        let data = ui.global::<SpotlightData>();

        let weak = Rc::downgrade(&this);

        data.on_edited(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_dismiss(move || {
            if let Some(this) = weak.upgrade() {
                this.close();
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_open_row(move |index| {
            if let Some(this) = weak.upgrade() {
                this.activate(index);
            }
        });

        let weak = Rc::downgrade(&this);

        data.on_submitted(move || {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                let selected = ui.global::<SpotlightData>().get_selected();

                this.activate(selected);
            }
        });

        this
    }

    pub fn toggle(self: &Rc<Self>, ui: &AppWindow, current: Page, search: bool) {
        let data = ui.global::<SpotlightData>();

        if data.get_open() && !search {
            self.close();
            return;
        }

        self.current.replace(current);
        ui.global::<HoverCard>().set_open(false);
        data.set_query(if search { "/search " } else { "" }.into());
        data.set_open(true);
        self.refresh();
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

        self.entries.borrow_mut().clear();
        self.actions.borrow_mut().clear();
        data.set_open(false);
        data.set_query("".into());
        data.set_rows(ModelRc::default());
        ui.invoke_reclaim_keys();

        if matches!(*self.current.borrow(), Page::Search { .. }) {
            let search = ui.global::<SearchData>();

            search.set_refocus(search.get_refocus() + 1);
        }
    }

    pub fn key(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let data = ui.global::<SpotlightData>();
        let key = pressed.focus_key();

        if let Some(direction) = keyboard_step(key) {
            data.set_selected(move_selection(
                &data.get_rows(),
                data.get_selected(),
                direction,
            ));
            return true;
        }

        match key {
            Key::Escape | Key::GoBack => {
                self.close();
                true
            }
            Key::Tab => true,
            _ => false,
        }
    }

    fn cancel(&self) {
        self.timer.stop();
        self.generation.set(self.generation.get().wrapping_add(1));

        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn refresh(self: &Rc<Self>) {
        self.cancel();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SpotlightData>();
        let query = data.get_query();

        match parse(&query) {
            Input::Empty => self.navigation(&ui),
            Input::Query(query) => self.search(&ui, query, SearchScope::All),
            Input::Commands(prefix) => {
                let prefix = prefix.to_ascii_lowercase();
                let mut choices = vec![(Entry::heading("Commands"), None)];

                choices.extend(
                    COMMANDS
                        .iter()
                        .filter(|item| item.name.starts_with(&prefix))
                        .map(|item| {
                            let name = format!("/{}", item.name);
                            let entry = action_entry(&name, item.label, "command");

                            (entry, Some(Action::Complete(format!("{name} "))))
                        }),
                );

                self.set(&ui, choices, "", "");
            }
            Input::Command(command, value) => {
                if let Some(scope) = command.scope() {
                    self.search(&ui, value, scope);
                    return;
                }

                match command {
                    Command::Magnet if value.is_empty() => {
                        self.set(&ui, Vec::new(), "Paste a magnet link after /magnet.", "")
                    }
                    Command::Magnet => self.set(
                        &ui,
                        vec![(
                            action_entry(
                                "Send magnet link",
                                "Use the configured torrent client",
                                "command",
                            ),
                            Some(Action::SendMagnet),
                        )],
                        "",
                        "",
                    ),
                    Command::Logs => self.set(
                        &ui,
                        vec![(
                            action_entry("Show recent logs", "", "command"),
                            Some(Action::Logs),
                        )],
                        "",
                        "",
                    ),
                    Command::Reload => self.set(
                        &ui,
                        vec![(
                            action_entry("Reload the current page", "", "command"),
                            Some(Action::Reload),
                        )],
                        "",
                        "",
                    ),
                    Command::Spoilers => self.set(
                        &ui,
                        vec![(
                            action_entry("Toggle spoiler protection", "", "command"),
                            Some(Action::Spoilers),
                        )],
                        "",
                        "",
                    ),
                    _ => unreachable!(),
                }
            }
            Input::UnexpectedArgument(_) => {
                self.set(&ui, Vec::new(), "This command takes no arguments.", "")
            }
            Input::UnknownCommand => self.set(
                &ui,
                Vec::new(),
                "Unknown command. Type / to see available commands.",
                "",
            ),
        }
    }

    fn set(
        &self,
        ui: &AppWindow,
        choices: Vec<(Entry, Option<Action>)>,
        status: &str,
        notice: &str,
    ) {
        let (entries, actions): (Vec<_>, Vec<_>) = choices.into_iter().unzip();
        let model = rows(&entries);
        let selected = move_selection(&model, -1, 1);
        let data = ui.global::<SpotlightData>();

        self.entries.replace(entries);
        self.actions.replace(actions);
        data.set_scroll(0.0);
        data.set_rows(model);
        data.set_selected(selected);
        data.set_status(status.into());
        data.set_notice(notice.into());
    }

    fn navigation(&self, ui: &AppWindow) {
        let current = self.current.borrow();
        let mut choices = Vec::new();

        if *current == Page::Home {
            let watching = ui.global::<HomeData>().get_continue_watching();
            let titles = watching
                .iter()
                .filter_map(|episode| {
                    let key = self.ctx.cards.key(episode.id)?;
                    let page = Page::resume(key, Some(episode.series.to_string()));

                    Some((
                        Entry::page(&episode.series, &episode.title, "title", page),
                        None,
                    ))
                })
                .take(3)
                .collect::<Vec<_>>();

            if !titles.is_empty() {
                choices.push((Entry::heading("Continue watching"), None));
                choices.extend(titles);
            }
        }

        choices.push((Entry::heading("Go to"), None));
        choices.extend(
            [
                ("Search", "search", query_page("", SearchScope::All)),
                ("Home", "home", Page::Home),
                ("Libraries", "libraries", Page::Libraries),
                ("Discover", "discover", Page::Discover),
                ("Live TV", "live-tv", Page::LiveTv(LiveTvTab::Guide)),
                ("My lists", "lists", Page::MyLists(MyListsTab::Anime)),
                ("Stats", "stats", Page::Stats),
                ("Schedule", "schedule", Page::Schedule),
                ("Music", "music", Page::Music),
                (
                    "Downloads",
                    "downloads",
                    Page::Downloads(DownloadsTab::Queue),
                ),
                (
                    "Extensions",
                    "extension",
                    Page::Extensions(ExtensionsTab::Installed),
                ),
            ]
            .into_iter()
            .filter(|(_, _, page)| {
                !matches!(page, Page::LiveTv(_)) || self.ctx.app.live_tv_enabled()
            })
            .map(|(label, icon, page)| (Entry::page(label, "", icon, page), None)),
        );
        choices.push((
            Entry::page(
                "Auto Downloader",
                "",
                "rss",
                Page::AutoDownloader(Default::default()),
            ),
            None,
        ));
        choices.push((Entry::heading("Settings"), None));
        choices.extend(
            [
                ("App", SettingsTab::App),
                ("Appearance", SettingsTab::Appearance),
                ("Profiles & accounts", SettingsTab::ProfilesAndAccounts),
                ("Media servers", SettingsTab::MediaServers),
                ("Live TV settings", SettingsTab::LiveTv),
                ("Local library", SettingsTab::LocalLibrary),
                ("Player", SettingsTab::Player),
                ("Keyboard shortcuts", SettingsTab::KeyboardShortcuts),
                ("Requests", SettingsTab::Requests),
                ("Auto Downloader", SettingsTab::AutoDownloader),
                ("Akaru Link", SettingsTab::AkaruLink),
            ]
            .into_iter()
            .map(|(label, tab)| {
                (
                    Entry::page(label, "", "settings", Page::Settings(tab)),
                    None,
                )
            }),
        );

        self.set(ui, choices, "", "");
    }

    fn search(self: &Rc<Self>, ui: &AppWindow, query: &str, scope: SearchScope) {
        if query.is_empty() {
            self.set(ui, Vec::new(), "Enter a title to search.", "");
            return;
        }

        let target = Entry::page(
            "Open in Search",
            query,
            "search",
            query_page(query, scope.clone()),
        );
        let filters = SearchFilters {
            query: query.to_owned(),
            ..Default::default()
        };
        let weak = Rc::downgrade(self);

        self.set(ui, vec![(target.clone(), None)], "Searching…", "");
        self.timer.start(TimerMode::SingleShot, DEBOUNCE, move || {
            if let Some(this) = weak.upgrade() {
                this.run(filters.clone(), scope.clone(), target.clone());
            }
        });
    }

    fn run(self: &Rc<Self>, filters: SearchFilters, scope: SearchScope, target: Entry) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();

        let task = self.ctx.spawn(
            async move { app.search(filters, scope).await },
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

                match result {
                    Ok(response) => {
                        let (entries, status, notice) = entries(response);
                        let mut choices = entries
                            .into_iter()
                            .map(|entry| (entry, None))
                            .collect::<Vec<_>>();

                        choices.push((target, None));
                        this.set(&ui, choices, &status, &notice);
                    }
                    Err(error) => this.set(&ui, vec![(target, None)], &error.to_string(), ""),
                }
            },
        );

        self.task.replace(Some(task));
    }

    fn activate(self: &Rc<Self>, index: i32) {
        let index = index as usize;
        let entry = self.entries.borrow().get(index).cloned();
        let action = self.actions.borrow().get(index).cloned().flatten();

        if let Some(page) = entry.as_ref().and_then(|entry| entry.page.clone()) {
            self.close();
            self.ctx.open(page);
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if let Some(entry) = entry
            && entry.request.is_some()
        {
            self.close();
            entry.open_request(&ui);
            return;
        }

        match action {
            Some(Action::Complete(query)) => {
                let data = ui.global::<SpotlightData>();

                data.set_query(query.into());
                data.set_refocus(data.get_refocus() + 1);
                self.refresh();
            }
            Some(Action::Logs) => self.logs(&ui),
            Some(Action::Reload) => {
                self.close();
                self.ctx.reload();
            }
            Some(Action::Spoilers) => {
                self.close();
                self.ctx.toggle_spoilers();
            }
            Some(Action::SendMagnet) => {
                let data = ui.global::<SpotlightData>();
                let query = data.get_query();

                if let Input::Command(Command::Magnet, magnet) = parse(&query) {
                    self.send_magnet(&ui, magnet.to_owned());
                }
            }
            None => {}
        }
    }

    fn logs(&self, ui: &AppWindow) {
        let mut choices = vec![(Entry::heading("Recent logs"), None)];

        if let Some(diagnostics) = self.ctx.app.diagnostics() {
            choices.extend(
                diagnostics
                    .recent_logs()
                    .into_iter()
                    .rev()
                    .take(40)
                    .map(|entry| {
                        let title = format!("{} · {}", entry.level, entry.target);
                        let message = entry.fields.get("message").map_or("", String::as_str);

                        (action_entry(&title, message, "log"), None)
                    }),
            );
        }

        let status = if choices.len() == 1 {
            "No recent logs."
        } else {
            ""
        };

        self.set(ui, choices, status, "");
    }

    fn send_magnet(self: &Rc<Self>, ui: &AppWindow, magnet: String) {
        let data = ui.global::<SpotlightData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();

        self.set(ui, Vec::new(), "Sending magnet link…", "");

        let task = self.ctx.spawn(
            async move { app.submit_magnet(&magnet).await },
            move |result| {
                let Some(this) = weak
                    .upgrade()
                    .filter(|this| this.generation.get() == generation)
                else {
                    return;
                };

                match result {
                    Ok(()) => {
                        this.close();
                        this.ctx.toast("Magnet sent to torrent client");
                    }
                    Err(error) => {
                        this.refresh();
                        if let Some(ui) = this.ctx.ui.upgrade() {
                            ui.global::<SpotlightData>()
                                .set_notice(error.to_string().into());
                        }
                    }
                }
            },
        );

        data.set_selected(-1);
        self.task.replace(Some(task));
    }
}

fn action_entry(title: &str, detail: &str, kind: &str) -> Entry {
    Entry {
        row: SearchRow {
            title: title.into(),
            detail: detail.into(),
            kind: kind.into(),
            ..Default::default()
        },
        page: None,
        request: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Input, parse};

    #[test]
    fn parses_queries_and_case_insensitive_scoped_commands() {
        assert_eq!(parse("  "), Input::Empty);
        assert_eq!(parse("  Space Brothers  "), Input::Query("Space Brothers"));
        assert_eq!(parse("/"), Input::Commands(""));
        assert_eq!(parse("/Ma"), Input::Commands("Ma"));
        assert_eq!(
            parse(" /ANIME   Space Brothers "),
            Input::Command(Command::Anime, "Space Brothers")
        );
        assert_eq!(
            parse("/manga\tBlue Period"),
            Input::Command(Command::Manga, "Blue Period")
        );
        assert_eq!(
            parse("/library library"),
            Input::Command(Command::Library, "library")
        );
        assert_eq!(parse("/search "), Input::Command(Command::Search, ""));
    }

    #[test]
    fn recognizes_actions_and_rejects_stray_arguments() {
        assert_eq!(parse("/logs"), Input::Command(Command::Logs, ""));
        assert_eq!(parse("/reload"), Input::Command(Command::Reload, ""));
        assert_eq!(
            parse("/spoilers off"),
            Input::UnexpectedArgument(Command::Spoilers)
        );
        assert_eq!(parse("/unknown"), Input::UnknownCommand);
        assert_eq!(parse("/se titles"), Input::UnknownCommand);
        assert_eq!(
            parse("/magnet magnet:?xt=urn:btih:example"),
            Input::Command(Command::Magnet, "magnet:?xt=urn:btih:example")
        );
        assert_eq!(
            parse("magnet:?xt=urn:btih:example"),
            Input::Command(Command::Magnet, "magnet:?xt=urn:btih:example")
        );
    }
}
