use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{
    App, EngineSettings, HomePageLayout, LibraryRoot, PresencePreferences, ProfileSettings, autodl,
    link::LinkPreferences,
};
use akaru_player::StoryboardStore;
use serde::Serialize;
use serde_json::Value;
use slint::{ComponentHandle, Model};
use tokio::runtime::Runtime;

use super::{SECTION_ORDER, SettingsHub, heading, is_group};
use crate::{
    AppWindow, NavigationEdge, SettingControl, SettingRow, SettingsData, SettingsPanel,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    pages::{Command, Context},
};

const REFUSED: [&str; 7] = ["", "abc", "101", "999", "-1", "true", "false"];
const QUIET: Duration = Duration::from_millis(300);
const PATIENCE: Duration = Duration::from_secs(20);

const QUERIES: [&str; 24] = [
    "advanced",
    "accessibility",
    "anilist",
    "autoplay",
    "books width",
    "colour",
    "concurrent",
    "disk",
    "download",
    "dubbed",
    "episode",
    "guide",
    "hotkey",
    "json",
    "manga zoom",
    "nothing matches this",
    "opacity",
    "plex",
    "privacy",
    "qbittorrent",
    "reading",
    "sidebar",
    "tts",
    "visibility",
];

#[derive(Clone, Serialize)]
struct Stored {
    profile: ProfileSettings,
    presence: PresencePreferences,
    manga: akaru_app::MangaReaderSettings,
    books: akaru_app::BookSettings,
    downloads: EngineSettings,
    autodl: autodl::Settings,
    link: LinkPreferences,
    live_tv: bool,
    home: HomePageLayout,
}

pub(crate) struct Recorder<'a> {
    ui: &'a AppWindow,
    step: &'a dyn Fn() -> bool,
    runtime: Runtime,
    hub: Rc<SettingsHub>,
    commands: Rc<RefCell<Vec<Command>>>,
    root: LibraryRoot,
    idle_tasks: usize,
}

const LONGEST_LIST_TRIED_WHOLE: usize = 24;

fn known_values(row: &SettingRow) -> Vec<String> {
    match row.kind {
        SettingControl::Toggle => vec!["true".into(), "false".into()],
        SettingControl::Choice | SettingControl::Styles
            if row.options.row_count() <= LONGEST_LIST_TRIED_WHOLE =>
        {
            row.options.iter().map(Into::into).collect()
        }
        SettingControl::Choice | SettingControl::Styles | SettingControl::Amount => {
            let last = row.options.row_count().saturating_sub(1);

            BTreeSet::from([0, last / 2, last])
                .into_iter()
                .filter_map(|index| row.options.row_data(index))
                .map(Into::into)
                .collect()
        }
        SettingControl::HomeItem => ["true", "false", "Hidden", "Position 1", "Position 3"]
            .map(str::to_owned)
            .to_vec(),
        _ => Vec::new(),
    }
}

fn shown_value(row: &SettingRow) -> String {
    match row.kind {
        SettingControl::Toggle => row.checked.to_string(),
        SettingControl::HomeItem => format!("{} {}", row.value, row.checked),
        _ => format!("{} (option {})", row.value, row.selected),
    }
}

fn flatten(path: &str, value: &Value, leaves: &mut BTreeMap<String, String>) {
    let join = |key: &str| {
        if path.is_empty() {
            key.to_owned()
        } else {
            format!("{path}.{key}")
        }
    };

    match value {
        Value::Object(entries) if !entries.is_empty() => {
            for (key, value) in entries {
                flatten(&join(key), value, leaves);
            }
        }
        Value::Array(entries) if !entries.is_empty() => {
            for (index, value) in entries.iter().enumerate() {
                flatten(&join(&index.to_string()), value, leaves);
            }
        }
        value => {
            leaves.insert(path.to_owned(), value.to_string());
        }
    }
}

fn difference(before: &Stored, after: &Stored) -> String {
    let leaves = |stored: &Stored| {
        let mut leaves = BTreeMap::new();

        flatten("", &serde_json::to_value(stored).unwrap(), &mut leaves);
        leaves
    };
    let (before, after) = (leaves(before), leaves(after));

    let paths: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    let changes = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .map(|path| {
            let shown = |leaves: &BTreeMap<String, String>| {
                leaves.get(path).map_or("absent", String::as_str).to_owned()
            };

            format!("{path} {} → {}", shown(&before), shown(&after))
        })
        .collect::<Vec<_>>();

    if changes.is_empty() {
        "nothing".into()
    } else {
        changes.join(", ")
    }
}

impl<'a> Recorder<'a> {
    pub(crate) fn new(ui: &'a AppWindow, step: &'a dyn Fn() -> bool, directory: &Path) -> Self {
        let runtime = Runtime::new().unwrap();
        let app = Arc::new(App::synthetic().unwrap());
        let films = directory.join("films");

        std::fs::create_dir_all(&films).unwrap();

        let profile = runtime
            .block_on(app.create_profile("Record".into(), None))
            .unwrap();

        runtime
            .block_on(app.switch_profile(profile.id, None))
            .unwrap();

        let (root, _) = runtime.block_on(app.add_library_root(films)).unwrap();
        let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
        let ctx = Context::new(
            ui,
            app,
            runtime.handle().clone(),
            Cards::new(artwork, Frames::open(directory.join("frames"))),
            StoryboardStore::new(directory.join("storyboards"), 0),
            None,
            true,
        );
        let commands = Rc::new(RefCell::new(Vec::new()));
        let received = commands.clone();

        ctx.set_navigator(move |command| received.borrow_mut().push(command));

        let hub = SettingsHub::new(&ctx, ui);
        let mut recorder = Self {
            ui,
            step,
            runtime,
            hub,
            commands,
            root,
            idle_tasks: usize::MAX,
        };

        recorder.hub.change(ui, "discord", "true");
        recorder.rest();
        recorder.hub.change(ui, "discord", "false");
        recorder.idle_tasks = recorder.rest();
        recorder.reload();
        recorder
    }

    fn alive(&self) -> usize {
        self.runtime.metrics().num_alive_tasks()
    }

    fn rest(&self) -> usize {
        let mut count = self.alive();
        let mut since = Instant::now();

        while since.elapsed() < QUIET {
            let current = self.alive();

            if (self.step)() || current != count {
                count = current;
                since = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        count
    }

    fn settle(&self) {
        let deadline = Instant::now() + PATIENCE;

        loop {
            let ran = (self.step)();
            let waiting = self.alive() > self.idle_tasks;

            if !ran && !waiting && !(self.step)() && self.alive() <= self.idle_tasks {
                return;
            }

            assert!(Instant::now() < deadline, "settings kept working");

            std::thread::sleep(Duration::from_micros(100));
        }
    }

    fn reload(&self) {
        let profile = self.hub.ctx.app.active_profile().unwrap().id;

        self.hub.clear_search(self.ui);
        self.hub.stop_folding(self.ui);
        self.hub.load(self.ui, Some(profile));
        self.hub.refresh_reading();
        self.hub.refresh_roots();
        self.hub.refresh_home_libraries();
        {
            let mut state = self.hub.state.borrow_mut();

            state.home_slots.clear();
            state.expanded.clear();
            state.debrid_keys = Some([true; 4]);
        }
        self.ui.global::<SettingsData>().set_message("".into());
    }

    fn stored(&self) -> Stored {
        let app = &self.hub.ctx.app;

        Stored {
            profile: app.settings().unwrap(),
            presence: app.presence_preferences().unwrap(),
            manga: app.manga_reader_settings().unwrap(),
            books: app.book_settings().unwrap(),
            downloads: app.download_settings(),
            autodl: app.auto_download_snapshot().unwrap().settings,
            link: app.link_preferences().unwrap(),
            live_tv: app.live_tv_enabled(),
            home: app.home_page_layout().unwrap(),
        }
    }

    fn restore(&self, stored: &Stored) {
        let app = &self.hub.ctx.app;
        let profile = app.active_profile().unwrap().id;
        let settings = stored.clone();

        self.runtime.block_on(async {
            app.update_profile_settings(profile.clone(), move |_| settings.profile)
                .await
                .unwrap();
            app.set_presence_preferences(profile.clone(), stored.presence)
                .await
                .unwrap();
            app.set_manga_reader_settings(profile.clone(), stored.manga)
                .await
                .unwrap();
            app.set_book_settings(profile.clone(), stored.books)
                .await
                .unwrap();
            app.set_auto_download_settings(profile.clone(), stored.autodl.clone())
                .await
                .unwrap();
            app.set_link_preferences(profile.clone(), stored.link.clone())
                .await
                .unwrap();
            app.set_live_tv_enabled(profile.clone(), stored.live_tv)
                .await
                .unwrap();
            app.set_home_page_layout(profile, stored.home.clone())
                .await
                .unwrap();
        });
        app.set_download_settings(stored.downloads.clone()).unwrap();
        self.reload();
    }

    fn rows(&self, all: bool) -> Vec<(SettingsPanel, Vec<SettingRow>)> {
        let state = self.hub.state.borrow();

        SECTION_ORDER
            .into_iter()
            .map(|panel| (panel, self.hub.rows_for(&state, panel, all)))
            .collect()
    }

    fn row(&self, id: &str) -> Option<SettingRow> {
        self.rows(true)
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .find(|row| row.id == id)
    }

    fn clean(&self, text: &str) -> String {
        text.replace(self.root.directory.to_str().unwrap(), "/films")
            .replace(self.root.id.as_str(), "films-root")
    }

    pub(crate) fn alter(&self) {
        let mut done = BTreeSet::new();

        while let Some(row) = self
            .rows(true)
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .find(|row| {
                !is_group(&row.id)
                    && row.kind != SettingControl::HomeItem
                    && !known_values(row).is_empty()
                    && !done.contains(row.id.as_str())
            })
        {
            let current = match row.kind {
                SettingControl::Toggle => row.checked.to_string(),
                _ => row.value.to_string(),
            };

            if let Some(value) = known_values(&row)
                .into_iter()
                .rev()
                .find(|value| *value != current)
            {
                self.hub.change(self.ui, &row.id, &value);
                self.settle();
            }
            done.insert(row.id.to_string());
        }

        self.hub.change(self.ui, "home.section:1", "false");
        self.settle();

        let mut downloads = self.hub.ctx.app.download_settings();

        downloads.custom_root = Some("/downloads".into());
        self.hub.ctx.app.set_download_settings(downloads).unwrap();
        self.reload();
    }

    pub(crate) fn record_rows(&self, title: &str, all: bool) -> String {
        let mut text = format!("# {title}\n");

        for (panel, rows) in self.rows(all) {
            writeln!(text, "\n## {}\n", heading(panel).0).unwrap();

            for row in rows {
                let detail = if row.id == "about.version" {
                    "the version"
                } else {
                    &row.detail
                };
                let options = row
                    .options
                    .iter()
                    .map(|option| option.to_string())
                    .collect::<Vec<_>>();

                writeln!(
                    text,
                    "{} | {} | {} | {detail} | {:?} | {} | {} | {} | {} | {} | {} | {} | {}",
                    row.id,
                    row.section,
                    row.label,
                    row.kind,
                    row.checked,
                    row.value,
                    row.selected,
                    row.slot,
                    options.join(", "),
                    row.disclosure,
                    row.action,
                    row.words,
                )
                .unwrap();
            }
        }
        self.clean(&text)
    }

    fn attempt(&self, base: &Stored, name: &str, id: &str, act: impl FnOnce()) -> String {
        act();
        self.settle();

        let after = self.stored();
        let changes = difference(base, &after);
        let shown = self
            .row(id)
            .map_or_else(|| "no row".into(), |row| shown_value(&row));
        let message = self.ui.global::<SettingsData>().get_message();
        let commands = std::mem::take(&mut *self.commands.borrow_mut());
        let mut line = format!("{name}: {changes}; shows {shown}");

        if !message.is_empty() {
            write!(line, "; says {message}").unwrap();
        }
        for command in commands {
            write!(line, "; sends {command:?}").unwrap();
        }
        self.restore(base);
        self.clean(&line) + "\n"
    }

    pub(crate) fn record_changes(&self, title: &str) -> String {
        let base = self.stored();
        let mut text = format!("# {title}\n\n");

        let mut change = |id: &str, value: &str| {
            text += &self.attempt(&base, &format!("{id} = {value:?}"), id, || {
                self.hub.change(self.ui, id, value)
            });
        };

        for (_, rows) in self.rows(true) {
            for row in rows {
                let known = known_values(&row);

                if is_group(&row.id) || known.is_empty() {
                    continue;
                }
                for value in &known {
                    change(&row.id, value);
                }
                for value in REFUSED {
                    if !known.iter().any(|known| known == value) {
                        change(&row.id, value);
                    }
                }
            }
        }
        text
    }

    pub(crate) fn record_retired_names(&self) -> String {
        let start = self.stored();
        let mut text = "# Names kept from earlier versions\n\n".to_owned();

        for labels in ["Icons only", "Automatic", "Always"] {
            self.hub.change(self.ui, "navigation.labels", labels);
            self.settle();

            let base = self.stored();

            for id in ["navigation.expand", "navigation.keep-expanded"] {
                for value in ["true", "false"] {
                    text += &self.attempt(
                        &base,
                        &format!("{labels}, {id} = {value:?}"),
                        "navigation.labels",
                        || self.hub.change(self.ui, id, value),
                    );
                }
            }
            self.restore(&start);
        }
        text
    }

    pub(crate) fn record_actions(&self) -> String {
        let base = self.stored();
        let data = self.ui.global::<SettingsData>();
        let mut text = "# Buttons and pickers\n\n".to_owned();

        for id in [
            "open.accounts",
            "open.requests",
            "open.servers",
            "open.appearance",
            "open.autodl",
            "open.inbox",
            "live-tv.servers",
            "live-tv.guide",
            "streaming.extensions",
            "sources.torrents",
            "sources.online",
            "sources.manga",
            "sources.catalogs",
            "home.reset",
            "home.refresh",
            "shortcuts.reset",
            "downloads.folder-reset",
        ] {
            text += &self.attempt(&base, id, id, || self.hub.action(self.ui, id));
        }
        for (name, edge) in [
            ("left", NavigationEdge::Left),
            ("right", NavigationEdge::Right),
            ("top", NavigationEdge::Top),
            ("bottom", NavigationEdge::Bottom),
        ] {
            text += &self.attempt(
                &base,
                &format!("edge {name}"),
                "navigation.position",
                || data.invoke_select_edge(edge),
            );
        }
        for colour in ["", "#112233", "112233", "blue"] {
            text += &self.attempt(
                &base,
                &format!("accent {colour:?}"),
                "appearance.accent",
                || data.invoke_select_accent(colour.into()),
            );
            text += &self.attempt(
                &base,
                &format!("background {colour:?}"),
                "appearance.background",
                || data.invoke_select_background(colour.into()),
            );
        }
        text
    }

    pub(crate) fn record_searches(&self) -> String {
        let data = self.ui.global::<SettingsData>();
        let mut text = "# Searches\n\n".to_owned();

        self.hub.state.borrow_mut().panel = Some(SettingsPanel::Appearance);
        for query in QUERIES {
            self.hub.clear_search(self.ui);
            self.hub.search(self.ui, query);

            let found = data
                .get_rows()
                .iter()
                .map(|row| format!("{} ({}, {})", row.id, row.label, row.detail))
                .collect::<Vec<_>>();

            writeln!(
                text,
                "{query}: {}: {}",
                data.get_description(),
                found.join("; ")
            )
            .unwrap();
        }
        self.reload();
        self.clean(&text)
    }
}
