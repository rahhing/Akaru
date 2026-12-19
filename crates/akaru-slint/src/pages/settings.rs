use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use akaru_app::{
    BookMode, BookSettings, BookTheme, ConnectionStatus, DebridProvider, EngineSettings,
    HomeLibrary, HomePageLayout, LibraryRoot, MangaFit, MangaMode, MangaReaderSettings,
    PlaybackPreferences, PresencePreferences, ProfileId, ProfileSettings, SettingsTab,
    extensions::InstalledPalette,
    link::LinkPreferences,
    settings::{BingeSettings, CardSize, MotionPreference},
    streaming::{StreamingSettings, StreamingSource, TorrentClient, TorrentClientEndpoint},
};
use akaru_focus::Focus;
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio::task::JoinHandle;

use crate::{
    AppWindow, Ids, SettingRow, SettingsData, SettingsPanel, appearance, browser,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller},
    picker,
    shortcuts::{self, Action, Binding, GlobalAction, ShortcutError},
};

mod layout;
mod sections;

use layout::{appearance_rows, home_choices, home_rows};
pub(crate) use sections::heading;
use sections::{SECTION_ORDER, matches, section_keywords};
pub use sections::{panel, parse_tab, tab};

const TOGGLE: i32 = 0;
const CHOICE: i32 = 1;
const BUTTON: i32 = 3;
const INFORMATION: i32 = 4;

const EXPORT_NAME: &str = "akaru-settings.json";
const MEBIBYTE: u64 = 1024 * 1024;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;
const FREE_SPACE_CHOICES_GIB: [u64; 5] = [1, 5, 10, 20, 50];
const CONCURRENCY_CHOICES: [usize; 6] = [1, 2, 3, 4, 5, 6];
const SERVER_CONCURRENCY_CHOICES: [usize; 4] = [1, 2, 3, 4];

const LICENSES: [(&str, &str); 11] = [
    (
        "Anime4K",
        include_str!("../../../../assets/licenses/Anime4K-MIT.txt"),
    ),
    (
        "Anime4K AutoDownscalePre",
        include_str!("../../../../assets/licenses/Anime4K-AutoDownscalePre-Unlicense.txt"),
    ),
    (
        "ArtCNN",
        include_str!("../../../../assets/licenses/ArtCNN-MIT.txt"),
    ),
    (
        "NVIDIA Image Scaling",
        include_str!("../../../../assets/licenses/NVIDIA-Image-Scaling-MIT.txt"),
    ),
    (
        "Inter",
        include_str!("../../../../assets/licenses/inter-OFL-1.1.txt"),
    ),
    (
        "Lucide",
        include_str!("../../../../assets/licenses/lucide-ISC.txt"),
    ),
    (
        "Feather",
        include_str!("../../../../assets/licenses/feather-MIT.txt"),
    ),
    (
        "Boxicons",
        include_str!("../../../../assets/licenses/boxicons-MIT.txt"),
    ),
    (
        "Ionicons",
        include_str!("../../../../assets/licenses/ionicons-MIT.txt"),
    ),
    (
        "Material Design Icons",
        include_str!("../../../../assets/licenses/material-design-icons-Apache-2.0.txt"),
    ),
    (
        "Remix Icon",
        include_str!("../../../../assets/licenses/remixicon-1.0.txt"),
    ),
];

type Change = Arc<dyn Fn(&mut ProfileSettings) + Send + Sync>;

#[derive(Default)]
struct State {
    loaded: bool,
    profile: Option<ProfileId>,
    settings: ProfileSettings,
    playback: PlaybackPreferences,
    presence: PresencePreferences,
    palettes: Arc<Vec<InstalledPalette>>,
    roots: Vec<LibraryRoot>,
    home: HomePageLayout,
    home_libraries: Vec<HomeLibraryChoice>,
    home_loading: bool,
    panel: Option<SettingsPanel>,
    streaming_account: Option<DebridProvider>,
    streaming_sections: [bool; 3],
    recording: Option<String>,
    search: String,
    link: Option<(tokio::task::AbortHandle, String)>,
}

#[derive(Clone)]
struct HomeLibraryChoice {
    source: HomeLibrary,
    name: String,
    detail: String,
}

pub struct SettingsHub {
    ctx: Rc<Context>,
    bindings: Vec<Binding>,
    state: RefCell<State>,
    write: RefCell<Option<JoinHandle<()>>>,
    home_save_busy: Cell<bool>,
    home_lookup: RefCell<Option<tokio::task::AbortHandle>>,
}

impl SettingsHub {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let hub = Rc::new(Self {
            ctx: ctx.clone(),
            bindings: shortcuts::bindings().collect(),
            state: RefCell::new(State::default()),
            write: RefCell::new(None),
            home_save_busy: Cell::new(false),
            home_lookup: RefCell::new(None),
        });

        hub.bind(ui);
        hub.sync(ui);
        hub
    }

    pub fn sync(&self, ui: &AppWindow) {
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);

        {
            let state = self.state.borrow();

            if state.loaded && state.profile == profile {
                return;
            }
        }

        self.load(ui, profile);
    }

    fn load(&self, ui: &AppWindow, profile: Option<ProfileId>) {
        let settings = self.ctx.app.settings().unwrap_or_default();
        let playback = self.ctx.app.playback_preferences().unwrap_or_default();
        let presence = self.ctx.app.presence_preferences().unwrap_or_default();
        let palettes = Arc::new(appearance::extensions(&self.ctx.app));

        {
            let mut state = self.state.borrow_mut();

            if state.profile != profile {
                state.home_libraries.clear();
                state.home_loading = false;
                state.streaming_sections = [false; 3];
            }
            state.loaded = true;
            state.profile = profile;
            state.settings = settings;
            state.home = self.ctx.app.home_page_layout().unwrap_or_default();
            state.playback = playback;
            state.presence = presence;
            state.palettes = palettes;
            state.recording = None;
        }

        ui.set_live_tv_enabled(self.ctx.app.live_tv_enabled());
        self.ctx.load_presence(ui, presence);
        self.apply(ui);
    }

    pub fn global(&self, pressed: &Pressed) -> Option<GlobalAction> {
        let chord = pressed.chord()?;
        let state = self.state.borrow();

        match shortcuts::active(&self.bindings, &state.settings.shortcuts, chord, false)? {
            Action::Global(action) => Some(action),
            Action::Player(_) => None,
        }
    }

    pub fn show(self: &Rc<Self>, ui: &AppWindow, panel: SettingsPanel) {
        let data = ui.global::<SettingsData>();

        self.state.borrow_mut().panel = Some(panel);
        self.stop_recording(ui);
        data.set_panel(panel);
        data.set_streaming_login(false);
        data.set_streaming_api_key("".into());
        self.cancel_link(ui);
        data.set_torrent_client_edit(false);
        data.set_torrent_client_password("".into());
        data.set_message(SharedString::new());

        match panel {
            SettingsPanel::Appearance => self.refresh_palettes(ui),
            SettingsPanel::Home => self.refresh_home_libraries(),
            SettingsPanel::Library | SettingsPanel::Link => self.refresh_roots(),
            SettingsPanel::Streaming => {
                if let Ok(settings) = self.ctx.app.settings() {
                    self.state.borrow_mut().settings.streaming = settings.streaming;
                }
            }
            _ => {}
        }

        let (heading, description) = heading(panel);

        data.set_heading(heading.into());
        data.set_description(description.into());
        self.render(ui);
    }

    pub fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let id = self.state.borrow().recording.clone()?;

        if pressed.repeat {
            return Some(true);
        }

        if matches!(
            pressed.routed().intent,
            Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
        ) && pressed.modifiers == Default::default()
        {
            self.stop_recording(ui);
            return Some(true);
        }

        let chord = pressed.chord()?;
        let mut overrides = self.state.borrow().settings.shortcuts.clone();

        match shortcuts::rebind(&mut overrides, &id, chord) {
            Ok(()) => {
                self.stop_recording(ui);
                self.update(ui, move |settings| {
                    settings.shortcuts.clone_from(&overrides)
                });
            }
            Err(ShortcutError::UnsupportedKey) => {}
            Err(error) => {
                self.stop_recording(ui);
                self.message(ui, &error.to_string());
            }
        }

        Some(true)
    }

    fn stop_recording(&self, ui: &AppWindow) {
        self.state.borrow_mut().recording = None;
        ui.global::<SettingsData>()
            .set_recording(SharedString::new());
    }

    fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<SettingsData>();

        let weak = Rc::downgrade(self);

        data.on_select(move |panel| {
            if let Some(hub) = weak.upgrade() {
                if let Some(ui) = hub.ctx.ui.upgrade() {
                    hub.clear_search(&ui);
                }
                hub.ctx.open(Page::Settings(tab(panel)));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_start_streaming_link(move || {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.start_link(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_streaming_link(move || {
            if let Some(hub) = weak.upgrade() {
                let url = hub.state.borrow().link.as_ref().map(|(_, url)| url.clone());

                if let Some(url) = url {
                    hub.open_link_page(url);
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_cancel_streaming_link(move || {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.cancel_link(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search_changed(move |text| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.search(&ui, &text);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_theme(move |id| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                let palettes = hub.state.borrow().palettes.clone();

                hub.update(&ui, move |settings| {
                    appearance::choose_theme(settings, &id, &palettes);
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_edge(move |edge| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                let position = appearance::position(edge);

                hub.update(&ui, move |settings| {
                    settings.appearance.navigation_position = position;
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_accent(move |text| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.select_accent(&ui, text.trim());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_background(move |text| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                let Some(background) = appearance::parse_color(&text) else {
                    hub.message(&ui, "Enter a six-digit hex colour such as #101014");
                    return;
                };
                let palettes = hub.state.borrow().palettes.clone();

                hub.update(&ui, move |settings| {
                    appearance::choose_background(settings, background, &palettes);
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_change(move |id, value| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.change(&ui, &id, &value);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_action(move |id| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.action(&ui, &id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_streaming_key(move |key| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.connect_streaming_account(
                    &ui,
                    akaru_app::SecretValue::new(key.trim().as_bytes().to_vec()),
                );
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_torrent_client(move |url, user, password| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                let password = (!password.is_empty())
                    .then(|| akaru_app::SecretValue::new(password.as_bytes().to_vec()));
                let endpoint = TorrentClientEndpoint {
                    url: url.trim().to_owned(),
                    username: user.trim().to_owned(),
                };

                hub.save_torrent_client(&ui, endpoint, password);
            }
        });
    }

    fn select_accent(&self, ui: &AppWindow, text: &str) {
        if text.is_empty() {
            self.update(ui, |settings| settings.appearance.accent = None);
            return;
        }

        let Some(accent) = appearance::parse_color(text) else {
            self.message(ui, "Enter a six-digit hex colour such as #6152df");
            return;
        };

        self.update(ui, move |settings| {
            settings.appearance.accent = Some(accent)
        });
    }

    fn update(
        &self,
        ui: &AppWindow,
        change: impl Fn(&mut ProfileSettings) + Send + Sync + 'static,
    ) {
        let change: Change = Arc::new(change);
        let profile = {
            let mut state = self.state.borrow_mut();

            let mut next = state.settings.clone();

            change(&mut next);

            if let Err(error) = next.validate() {
                drop(state);
                self.message(ui, &error.to_string());
                return;
            }

            state.settings = next;
            state.profile.clone()
        };

        self.apply(ui);

        let Some(profile) = profile else {
            return;
        };
        let app = self.ctx.app.clone();
        let window = self.ctx.ui.clone();
        let previous = self.write.borrow_mut().take();

        let task = self.ctx.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }

            let saved = app
                .update_profile_settings(profile, move |mut settings| {
                    change(&mut settings);
                    settings
                })
                .await;

            if let Err(error) = saved {
                let text = format!("Could not save settings: {error}");
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>().set_message(text.into());
                });
            }
        });

        *self.write.borrow_mut() = Some(task);
    }

    pub fn toggle_spoilers(&self, ui: &AppWindow) {
        self.update(ui, |settings| {
            let content = &mut settings.interface.content;

            content.hide_spoilers = !content.hide_spoilers;
        });

        let enabled = self.state.borrow().settings.interface.content.hide_spoilers;

        if matches!(
            ui.get_page(),
            crate::PageKind::Home | crate::PageKind::Library
        ) {
            ui.global::<crate::PageBackdrop>().invoke_reset_spoilers();
        }

        self.ctx.toast(if enabled {
            "Spoiler protection enabled"
        } else {
            "Spoiler protection disabled"
        });
    }

    fn apply(&self, ui: &AppWindow) {
        {
            let state = self.state.borrow();

            appearance::apply(ui, &state.settings, &state.palettes);
            appearance::choices(ui, &state.settings, &state.palettes);
        }

        self.render(ui);
    }

    fn refresh_palettes(&self, ui: &AppWindow) {
        let palettes = Arc::new(appearance::extensions(&self.ctx.app));
        let changed = *self.state.borrow().palettes != *palettes;

        if changed {
            self.state.borrow_mut().palettes = palettes;
            self.apply(ui);
        }
    }

    fn refresh_roots(&self) {
        self.state.borrow_mut().roots = self.ctx.app.library_roots().unwrap_or_default();
    }

    fn refresh_home_libraries(self: &Rc<Self>) {
        if let Some(task) = self.home_lookup.borrow_mut().take() {
            task.abort();
        }

        let app = self.ctx.app.clone();
        let profile = app.active_profile().map(|profile| profile.id);
        let remote =
            !self.ctx.offline.get() && app.servers().is_ok_and(|servers| !servers.is_empty());
        let local = app.library_roots().is_ok_and(|roots| !roots.is_empty());
        let layout = app.home_page_layout().unwrap_or_default();
        let local_choices = super::libraries::SHELVES
            .iter()
            .filter(|_| local)
            .map(|shelf| HomeLibraryChoice {
                source: HomeLibrary::Local(shelf.id.to_owned()),
                name: shelf.name.to_owned(),
                detail: "On this device".to_owned(),
            })
            .collect::<Vec<_>>();

        {
            let mut state = self.state.borrow_mut();

            state.home = layout;
            state.home_libraries = local_choices;
            state.home_loading = remote;
        }
        if !remote {
            return;
        }

        let weak = Rc::downgrade(self);

        *self.home_lookup.borrow_mut() = Some(self.ctx.spawn(
            async move {
                let servers = app.restore_servers().await.unwrap_or_default();
                stream::iter(
                    servers
                        .into_iter()
                        .filter(|server| server.status == ConnectionStatus::Online),
                )
                .map(|server| {
                    let app = app.clone();
                    async move {
                        app.server_libraries(server.id)
                            .await
                            .unwrap_or_default()
                            .into_iter()
                            .map(|library| HomeLibraryChoice {
                                name: library.name,
                                detail: server.name.clone(),
                                source: HomeLibrary::Server {
                                    server: library.server,
                                    library: library.id,
                                },
                            })
                            .collect::<Vec<_>>()
                    }
                })
                .buffer_unordered(3)
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
            },
            move |mut libraries| {
                let Some(hub) = weak.upgrade() else { return };

                if hub.ctx.app.active_profile().map(|profile| profile.id) != profile {
                    return;
                }
                libraries.sort_by_key(|library| {
                    (library.detail.to_lowercase(), library.name.to_lowercase())
                });
                {
                    let mut state = hub.state.borrow_mut();

                    state.home_libraries.extend(libraries);
                    state.home_loading = false;
                }
                if let Some(ui) = hub.ctx.ui.upgrade() {
                    hub.render(&ui);
                }
            },
        ));
    }

    fn change_home(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        let state = self.state.borrow();
        let mut layout = state.home.clone();

        if id == "home.backdrop" {
            layout.backdrop = value == "true";
        } else if let Some(index) = id
            .strip_prefix("home.section:")
            .and_then(|index| index.parse::<usize>().ok())
        {
            if value == "Hidden" {
                layout.set_visible(index, false);
            } else if let Some(position) = value
                .strip_prefix("Position ")
                .and_then(|value| value.parse::<usize>().ok())
            {
                layout.set_visible(index, true);
                layout.move_row(index, position.saturating_sub(1));
            } else {
                return;
            }
        } else if let Some(index) = id
            .strip_prefix("home.pin:")
            .and_then(|index| index.parse::<usize>().ok())
        {
            let Some(library) = home_choices(&state).into_iter().nth(index) else {
                return;
            };
            if value == "true" {
                if !layout.pin_library(library.source.clone(), library.name.clone())
                    && !layout.is_pinned(&library.source)
                {
                    self.message(
                        ui,
                        "Too many libraries are pinned. Remove one before adding another.",
                    );
                    self.render(ui);
                    return;
                }
            } else {
                layout.unpin_library(&library.source);
            }
        } else {
            return;
        }
        drop(state);
        self.save_home(ui, layout);
    }

    fn save_home(self: &Rc<Self>, ui: &AppWindow, layout: HomePageLayout) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile().map(|profile| profile.id) else {
            return;
        };

        if self.home_save_busy.replace(true) {
            self.render(ui);
            return;
        }

        let persisted = layout.clone();
        let owner = profile.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.set_home_page_layout(owner, persisted).await },
            move |result| {
                let Some(hub) = weak.upgrade() else { return };

                hub.home_save_busy.set(false);
                if hub.ctx.app.active_profile().map(|profile| profile.id) != Some(profile) {
                    return;
                }
                if let Some(ui) = hub.ctx.ui.upgrade() {
                    match result {
                        Ok(()) => {
                            hub.state.borrow_mut().home = layout;
                            hub.message(&ui, "");
                        }
                        Err(error) => hub.message(&ui, &error.to_string()),
                    }
                    hub.render(&ui);
                }
            },
        );
    }

    fn message(&self, ui: &AppWindow, text: &str) {
        ui.global::<SettingsData>().set_message(text.into());
    }

    fn search(self: &Rc<Self>, ui: &AppWindow, text: &str) {
        let query = text.trim().to_lowercase();
        let starting = {
            let mut state = self.state.borrow_mut();

            let starting = state.search.is_empty() && !query.is_empty();

            state.search = query;
            starting
        };

        if starting {
            self.refresh_roots();
            self.state.borrow_mut().home = self.ctx.app.home_page_layout().unwrap_or_default();
            if let Ok(settings) = self.ctx.app.settings() {
                self.state.borrow_mut().settings.streaming = settings.streaming;
            }
        }

        if self.state.borrow().search.is_empty() {
            let panel = self.state.borrow().panel;

            if let Some(panel) = panel {
                self.show(ui, panel);
            }
            return;
        }

        self.render(ui);
    }

    fn clear_search(&self, ui: &AppWindow) {
        self.state.borrow_mut().search.clear();
        ui.global::<SettingsData>().set_search(SharedString::new());
    }

    fn render(&self, ui: &AppWindow) {
        let state = self.state.borrow();

        if !state.search.is_empty() {
            let (rows, hits) = self.search_results(&state);
            let data = ui.global::<SettingsData>();

            let description = if rows.is_empty() {
                if hits.iter().any(|hit| *hit) {
                    "Matching sections are listed on the left.".to_owned()
                } else {
                    format!("No settings match \"{}\".", state.search)
                }
            } else {
                format!(
                    "{} setting{} found.",
                    rows.len(),
                    if rows.len() == 1 { "" } else { "s" }
                )
            };

            data.set_heading("Search".into());
            data.set_description(description.into());
            data.set_section_hits(ModelRc::new(VecModel::from(hits)));
            data.set_rows(ModelRc::new(VecModel::from(rows)));
            return;
        }

        let Some(panel) = state.panel else {
            return;
        };

        ui.global::<SettingsData>()
            .set_rows(ModelRc::new(VecModel::from(self.rows_for(&state, panel))));
    }

    fn search_results(&self, state: &State) -> (Vec<SettingRow>, Vec<bool>) {
        let query = state.search.as_str();
        let mut results = Vec::new();
        let mut hits = Vec::with_capacity(SECTION_ORDER.len());

        for panel in SECTION_ORDER {
            let (name, description) = heading(panel);

            let mut hit = matches(query, &[name, description])
                || section_keywords(panel)
                    .iter()
                    .any(|keyword| keyword.contains(query) || query.contains(keyword));

            let mut group = SharedString::new();

            for mut row in self.rows_for(state, panel) {
                if !row.section.is_empty() {
                    group = row.section.clone();
                }

                if matches(
                    query,
                    &[&row.label, &row.detail, &group, &row.value, &row.action],
                ) {
                    hit = true;
                    row.section = if group.is_empty() {
                        name.into()
                    } else {
                        format!("{name} · {group}").into()
                    };
                    results.push(row);
                }
            }

            hits.push(hit);
        }

        let mut previous = SharedString::new();

        for row in &mut results {
            if row.section == previous {
                row.section = SharedString::new();
            } else {
                previous = row.section.clone();
            }
        }

        (results, hits)
    }

    fn rows_for(&self, state: &State, panel: SettingsPanel) -> Vec<SettingRow> {
        match panel {
            SettingsPanel::App => app_rows(&state.settings, state.presence),
            SettingsPanel::Player => player_rows(
                &binge(state),
                force_opengl(state),
                state.settings.player.show_video_details,
            ),
            SettingsPanel::Library => library_rows(&state.roots),
            SettingsPanel::Downloads => download_rows(&self.ctx.app.download_settings()),
            SettingsPanel::Reading => reading_rows(
                self.ctx.app.manga_reader_settings().unwrap_or_default(),
                self.ctx.app.book_settings().unwrap_or_default(),
            ),
            SettingsPanel::Streaming => streaming_rows(
                &self.ctx.app,
                &state.settings.streaming,
                state.streaming_sections,
            ),
            SettingsPanel::LiveTv => live_tv_rows(self.ctx.app.live_tv_enabled()),
            SettingsPanel::AutoDownloader => auto_download_rows(
                &self
                    .ctx
                    .app
                    .auto_download_snapshot()
                    .map(|snapshot| snapshot.settings)
                    .unwrap_or_default(),
            ),
            SettingsPanel::Shortcuts => shortcut_rows(&self.bindings, &state.settings),
            SettingsPanel::Transfer => transfer_rows(),
            SettingsPanel::About => about_rows(),
            SettingsPanel::Link => link_rows(
                &self.ctx.app.link_preferences().unwrap_or_default(),
                &state.roots,
            ),
            SettingsPanel::Appearance => appearance_rows(&state.settings),
            SettingsPanel::Home => home_rows(state),
            SettingsPanel::Accounts | SettingsPanel::Servers | SettingsPanel::Requests => {
                Vec::new()
            }
        }
    }

    fn change(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        if id.starts_with("home.") {
            self.change_home(ui, id, value);
            return;
        }
        if let Some(index) = STREAMING_GROUPS.iter().position(|(key, _)| *key == id) {
            self.state.borrow_mut().streaming_sections[index] = value == "true";
            self.render(ui);
            return;
        }
        if id == "live-tv.enabled" {
            self.change_live_tv(ui, value == "true");
            return;
        }
        if matches!(id, "autodl.enabled" | "autodl.target") {
            let app = self.ctx.app.clone();
            let Some(owner) = app.active_profile().map(|profile| profile.id) else {
                return;
            };
            let Ok(snapshot) = app.auto_download_snapshot() else {
                return;
            };
            let mut settings = snapshot.settings;
            let weak = Rc::downgrade(self);

            if id == "autodl.enabled" {
                settings.enabled = value == "true";
            } else {
                settings.target = super::autodl::target(value);
            }

            self.ctx.spawn(
                async move { app.set_auto_download_settings(owner, settings).await },
                move |result| {
                    if let Some(hub) = weak.upgrade()
                        && let Some(ui) = hub.ctx.ui.upgrade()
                    {
                        let message = result
                            .err()
                            .map_or_else(String::new, |error| error.to_string());

                        hub.message(&ui, &message);
                        hub.render(&ui);
                    }
                },
            );

            return;
        }

        let on = value == "true";

        match id {
            "appearance.hide-spoilers" => self.update(ui, move |settings| {
                settings.interface.content.hide_spoilers = on;
            }),
            "appearance.navigation-blur" => self.update(ui, move |settings| {
                settings.appearance.navigation_blur = on;
            }),
            "appearance.navigation-transparency" => {
                if let Ok(value) = value.parse::<u8>()
                    && value <= 100
                {
                    self.update(ui, move |settings| {
                        settings.appearance.navigation_transparency = value
                    });
                }
            }
            "appearance.navigation-style" => {
                if let Some((style, _, _)) = appearance::NAVIGATION_STYLES
                    .into_iter()
                    .find(|(_, label, _)| *label == value)
                {
                    self.update(ui, move |settings| {
                        settings.appearance.navigation_style = style
                    });
                }
            }
            "appearance.continue-card-size" | "appearance.media-card-size" => {
                let size = match value {
                    "Compact" => CardSize::Compact,
                    "Default" => CardSize::Default,
                    "Large" => CardSize::Large,
                    _ => return,
                };
                let resume = id == "appearance.continue-card-size";

                self.update(ui, move |settings| {
                    if resume {
                        settings.appearance.continue_watching_card_size = size;
                    } else {
                        settings.appearance.media_card_size = size;
                    }
                });
            }
            "link.enabled" | "link.library" | "link.remote" => self.change_link(ui, id, value),
            "navigation.expand" => self.update(ui, move |settings| {
                settings.interface.navigation.expand_sidebar_on_hover = on;
            }),
            "navigation.keep-expanded" => self.update(ui, move |settings| {
                settings.interface.navigation.keep_sidebar_expanded = on;
            }),
            "navigation.solid" => self.update(ui, move |settings| {
                settings.interface.navigation.disable_sidebar_transparency = on;
            }),
            "navigation.hide-menu" => self.update(ui, move |settings| {
                settings.interface.navigation.hide_top_navbar = Some(on);
            }),
            "motion.reduce" => self.update(ui, move |settings| {
                settings.interface.accessibility.motion = if on {
                    MotionPreference::Reduce
                } else {
                    MotionPreference::System
                };
            }),
            "read-aloud" => ui
                .global::<crate::TtsData>()
                .invoke_command("manage".into(), 0),
            "discord" => self.set_presence(ui, |preferences| preferences.discord = on),
            "discord.cover-art" => self.set_presence(ui, |preferences| preferences.cover_art = on),
            "discord.reading" => self.set_presence(ui, |preferences| preferences.reading = on),
            id if id.starts_with("manga.") => self.change_manga(id, value),
            id if id.starts_with("books.") => self.change_books(id, value),
            "player.opengl" => self.update(ui, move |settings| {
                settings.player.force_opengl = Some(on);
            }),
            "player.details" => self.update(ui, move |settings| {
                settings.player.show_video_details = on;
            }),
            "binge.intro" | "binge.recap" | "binge.credits" | "binge.next" => {
                let mut next = binge(&self.state.borrow());

                match id {
                    "binge.intro" => next.auto_skip_intro = on,
                    "binge.recap" => next.auto_skip_recap = on,
                    "binge.credits" => next.auto_skip_credits = on,
                    _ => next.auto_play_next = on,
                }

                self.update(ui, move |settings| settings.player.binge = Some(next));
            }
            "streaming.active-debrid" => {
                if let Some((account, _)) = DEBRID_ACCOUNTS.into_iter().find(|(account, label)| {
                    *label == value && self.ctx.app.has_debrid_key(*account)
                }) {
                    self.update(ui, move |settings| {
                        settings.streaming.debrid = Some(account)
                    });
                }
            }
            "streaming.client" => {
                let client = match value {
                    "qBittorrent" => TorrentClient::QBittorrent,
                    "Transmission" => TorrentClient::Transmission,
                    _ => TorrentClient::BuiltIn,
                };

                self.update(ui, move |settings| {
                    settings.streaming.torrent_client = client
                });
            }
            "streaming.dub" => self.update(ui, move |settings| settings.streaming.dub = on),
            "streaming.auto" => self.update(ui, move |settings| {
                settings.streaming.manual_torrent_selection = !on
            }),
            "streaming.resolution" => {
                let value = if value == "Any" {
                    String::new()
                } else {
                    value.to_owned()
                };

                self.update(ui, move |settings| {
                    settings.streaming.torrent_resolution.clone_from(&value)
                });
            }
            "streaming.online-provider" | "streaming.torrent-provider" => {
                let source = if id == "streaming.online-provider" {
                    StreamingSource::Online
                } else {
                    StreamingSource::Torrent
                };
                let provider = self
                    .ctx
                    .app
                    .streaming_providers(source)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|provider| provider_label(&provider.name, &provider.id) == value)
                    .map(|provider| provider.id)
                    .unwrap_or_default();

                self.update(ui, move |settings| match source {
                    StreamingSource::Online => {
                        settings.streaming.online_provider.clone_from(&provider)
                    }
                    _ => settings.streaming.torrent_provider.clone_from(&provider),
                });
            }
            "downloads.concurrency" | "downloads.per-server" | "downloads.free" => {
                self.change_downloads(ui, id, value);
            }
            _ => {}
        }
    }

    fn set_presence(&self, ui: &AppWindow, change: impl FnOnce(&mut PresencePreferences)) {
        let (preferences, profile) = {
            let mut state = self.state.borrow_mut();

            change(&mut state.presence);
            (state.presence, state.profile.clone())
        };

        self.ctx.configure_presence(ui, preferences);
        self.render(ui);

        let Some(profile) = profile else {
            return;
        };
        let app = self.ctx.app.clone();
        let window = self.ctx.ui.clone();

        self.ctx.runtime.spawn(async move {
            if let Err(error) = app.set_presence_preferences(profile, preferences).await {
                let text = format!("Could not save the Discord setting: {error}");
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>().set_message(text.into());
                });
            }
        });
    }

    fn edit_torrent_client(&self, ui: &AppWindow) {
        let data = ui.global::<SettingsData>();
        let state = self.state.borrow();
        let settings = &state.settings.streaming;
        let endpoint = match settings.torrent_client {
            TorrentClient::QBittorrent => settings.qbittorrent.as_ref(),
            TorrentClient::Transmission => settings.transmission.as_ref(),
            TorrentClient::BuiltIn => return,
        };

        data.set_torrent_client_label(client_label(settings.torrent_client).into());
        data.set_torrent_client_url(endpoint.map_or("", |endpoint| endpoint.url.as_str()).into());
        data.set_torrent_client_user(
            endpoint
                .map_or("", |endpoint| endpoint.username.as_str())
                .into(),
        );
        data.set_torrent_client_password("".into());
        data.set_torrent_client_edit(true);
    }

    fn save_torrent_client(
        self: &Rc<Self>,
        ui: &AppWindow,
        endpoint: TorrentClientEndpoint,
        password: Option<akaru_app::SecretValue>,
    ) {
        let client = self.state.borrow().settings.streaming.torrent_client;
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let previous = self.write.borrow_mut().take();
        let data = ui.global::<SettingsData>();

        data.set_torrent_client_edit(false);
        data.set_torrent_client_password("".into());

        self.ctx.spawn(
            async move {
                if let Some(previous) = previous {
                    let _ = previous.await;
                }

                app.configure_torrent_client(client, endpoint, password)
                    .await
            },
            move |result| {
                if let Some(hub) = weak.upgrade() {
                    hub.streaming_account_result(result, "Torrent client saved.");
                }
            },
        );
    }

    fn connect_streaming_account(self: &Rc<Self>, ui: &AppWindow, key: akaru_app::SecretValue) {
        let Some(provider) = self.state.borrow_mut().streaming_account.take() else {
            return;
        };
        let data = ui.global::<SettingsData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        data.set_streaming_login(false);
        self.working(ui, true, "Checking the debrid account…");

        self.ctx.spawn(
            async move { app.connect_debrid(provider, key).await.map(|_| ()) },
            move |result| {
                if let Some(hub) = weak.upgrade() {
                    hub.streaming_account_result(result, "Account connected.");
                }
            },
        );
    }

    fn start_link(self: &Rc<Self>, ui: &AppWindow) {
        self.cancel_link(ui);

        let data = ui.global::<SettingsData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        data.set_streaming_link_status("Asking TorBox for a link code…".into());

        let task = self.ctx.spawn(
            async move { app.start_torbox_link().await },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<SettingsData>();

                match result {
                    Ok(link) => {
                        data.set_streaming_link_code(link.code.clone().into());
                        data.set_streaming_link_address(link.short_url.clone().into());
                        data.set_streaming_link_status("Waiting for you to approve it…".into());
                        hub.open_link_page(link.url.clone());
                        hub.wait_for_link(link);
                    }
                    Err(error) => {
                        hub.state.borrow_mut().link = None;
                        data.set_streaming_link_status(error.to_string().into());
                    }
                }
            },
        );

        self.state.borrow_mut().link = Some((task, String::new()));
    }

    fn wait_for_link(self: &Rc<Self>, link: akaru_app::streaming::TorBoxLink) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let url = link.url.clone();

        let task = self.ctx.spawn(
            async move { app.finish_torbox_link(link).await.map(|_| ()) },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };

                hub.state.borrow_mut().link = None;

                if result.is_ok() {
                    let data = ui.global::<SettingsData>();

                    hub.state.borrow_mut().streaming_account = None;
                    data.set_streaming_login(false);
                    hub.clear_link_fields(&ui);
                } else {
                    ui.global::<SettingsData>()
                        .set_streaming_link_code("".into());
                }

                if let Err(error) = &result {
                    ui.global::<SettingsData>()
                        .set_streaming_link_status(error.to_string().into());
                }

                hub.streaming_account_result(result, "TorBox linked.");
            },
        );

        self.state.borrow_mut().link = Some((task, url));
    }

    fn open_link_page(self: &Rc<Self>, url: String) {
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&url)).await },
            move |result| {
                let notice = match result {
                    Ok(Ok(opened)) => opened.notice("TorBox link"),
                    _ => Some(
                        "Your browser didn't open. Go to the address below and enter the code."
                            .to_owned(),
                    ),
                };

                if let Some(notice) = notice
                    && let Some(hub) = weak.upgrade()
                    && let Some(ui) = hub.ctx.ui.upgrade()
                {
                    ui.global::<SettingsData>()
                        .set_streaming_link_status(notice.into());
                }
            },
        );
    }

    fn cancel_link(&self, ui: &AppWindow) {
        if let Some((task, _)) = self.state.borrow_mut().link.take() {
            task.abort();
        }

        self.clear_link_fields(ui);
    }

    fn clear_link_fields(&self, ui: &AppWindow) {
        let data = ui.global::<SettingsData>();

        data.set_streaming_link_code(SharedString::new());
        data.set_streaming_link_address(SharedString::new());
        data.set_streaming_link_status(SharedString::new());
    }

    fn disconnect_streaming_account(self: &Rc<Self>, ui: &AppWindow, provider: DebridProvider) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Disconnecting the debrid account…");
        self.ctx.spawn(
            async move { app.disconnect_debrid(provider).await },
            move |result| {
                if let Some(hub) = weak.upgrade() {
                    hub.streaming_account_result(result, "Account disconnected.");
                }
            },
        );
    }

    fn streaming_account_result(
        &self,
        result: Result<(), akaru_app::streaming::StreamingError>,
        message: &str,
    ) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let detail = result
            .err()
            .map_or_else(|| message.to_owned(), |error| error.to_string());

        if let Ok(settings) = self.ctx.app.settings() {
            self.state.borrow_mut().settings.streaming = settings.streaming;
        }

        self.working(&ui, false, &detail);
        self.render(&ui);
    }

    fn change_live_tv(self: &Rc<Self>, ui: &AppWindow, enabled: bool) {
        if ui.global::<SettingsData>().get_working() {
            return;
        }

        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let weak = Rc::downgrade(self);

        self.working(ui, true, "");
        self.ctx.spawn(
            async move { app.set_live_tv_enabled(profile.id, enabled).await },
            move |result| {
                let Some(hub) = weak.upgrade() else { return };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };

                ui.set_live_tv_enabled(hub.ctx.app.live_tv_enabled());

                let message = result
                    .err()
                    .map(|error| error.to_string())
                    .unwrap_or_default();

                hub.working(&ui, false, &message);
                hub.render(&ui);
            },
        );
    }

    fn change_link(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        if ui.global::<SettingsData>().get_working() {
            return;
        }

        let Some(profile) = self.ctx.app.active_profile() else {
            return;
        };
        let Ok(mut preferences) = self.ctx.app.link_preferences() else {
            return;
        };

        match id {
            "link.enabled" => preferences.enabled = value == "true",
            "link.remote" => preferences.companion_remote = value == "true",
            "link.library" => {
                preferences.shared_root = self
                    .state
                    .borrow()
                    .roots
                    .iter()
                    .find(|root| root.directory.to_string_lossy() == value)
                    .map(|root| root.id.clone());
            }
            _ => return,
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "");
        self.ctx.spawn(
            async move { app.set_link_preferences(profile.id, preferences).await },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let message = result
                    .err()
                    .map(|error| error.to_string())
                    .unwrap_or_default();

                hub.working(&ui, false, &message);

                if hub.state.borrow().panel == Some(SettingsPanel::Link) {
                    hub.render(&ui);
                }
            },
        );
    }

    fn change_manga(&self, id: &str, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = app.manga_reader_settings().unwrap_or_default();

        match id {
            "manga.mode" => {
                settings.mode = match value {
                    "Single page" => MangaMode::Single,
                    "Double page" => MangaMode::Double,
                    _ => MangaMode::Strip,
                }
            }
            "manga.fit" => {
                settings.fit = match value {
                    "Fit larger edge" => MangaFit::Larger,
                    "Cover" => MangaFit::Cover,
                    "True size" => MangaFit::TrueSize,
                    _ => MangaFit::Contain,
                }
            }
            "manga.rtl" => settings.rtl = value == "true",
            "manga.stretch" => settings.stretch = value == "true",
            "manga.gap" => settings.gap = value == "true",
            "manga.gap-shadow" => settings.gap_shadow = value == "true",
            "manga.progress" => settings.progress_bar = value == "true",
            "manga.offset" => settings.offset = value == "true",
            "manga.zoom" => settings.zoom = value.trim_end_matches('%').parse().unwrap_or(100),
            _ => return,
        }

        let ctx = self.ctx.clone();

        self.ctx.spawn(
            async move { app.set_manga_reader_settings(profile.id, settings).await },
            move |result| {
                if let Err(error) = result {
                    ctx.toast(&error.to_string());
                }
            },
        );
    }

    fn change_books(&self, id: &str, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = app.book_settings().unwrap_or_default();
        let amount = value.trim_end_matches('%').parse::<u16>();

        match id {
            "books.mode" => {
                settings.mode = if value == "Scroll" {
                    BookMode::Scroll
                } else {
                    BookMode::Paginated
                }
            }
            "books.theme" => {
                settings.theme = match value {
                    "Sepia" => BookTheme::Sepia,
                    "Light" => BookTheme::Light,
                    _ => BookTheme::Dark,
                }
            }
            "books.size" => settings.font_size = amount.unwrap_or(settings.font_size),
            "books.line" => settings.line_height = amount.unwrap_or(settings.line_height),
            "books.margins" => settings.margins = amount.unwrap_or(settings.margins),
            "books.width" => settings.width = amount.unwrap_or(settings.width),
            _ => return,
        }

        let ctx = self.ctx.clone();

        self.ctx.spawn(
            async move { app.set_book_settings(profile.id, settings).await },
            move |result| {
                if let Err(error) = result {
                    ctx.toast(&error.to_string());
                }
            },
        );
    }

    fn change_downloads(&self, ui: &AppWindow, id: &str, value: &str) {
        let mut settings = self.ctx.app.download_settings();

        match id {
            "downloads.concurrency" => {
                let Ok(number) = value.parse::<usize>() else {
                    return;
                };

                settings.global_concurrency = number;
            }
            "downloads.per-server" => {
                let Ok(number) = value.parse::<usize>() else {
                    return;
                };

                settings.server_concurrency = number;
                settings.plex_concurrency = settings.plex_concurrency.min(number);
            }
            "downloads.free" => {
                let Some(bytes) = parse_free_space(value) else {
                    return;
                };

                settings.min_free_bytes = bytes;
            }
            _ => return,
        }

        self.save_downloads(ui, settings);
    }

    fn save_downloads(&self, ui: &AppWindow, settings: EngineSettings) {
        if let Err(error) = self.ctx.app.set_download_settings(settings) {
            self.message(ui, &format!("Could not save download settings: {error}"));
        }

        self.render(ui);
    }

    fn action(self: &Rc<Self>, ui: &AppWindow, id: &str) {
        if let Some(index) = id
            .strip_prefix("streaming.account:")
            .and_then(|index| index.parse::<usize>().ok())
            && let Some((provider, label)) = DEBRID_ACCOUNTS.get(index).copied()
        {
            if self.ctx.app.has_debrid_key(provider) {
                self.disconnect_streaming_account(ui, provider);
            } else {
                let data = ui.global::<SettingsData>();

                self.cancel_link(ui);
                self.state.borrow_mut().streaming_account = Some(provider);
                data.set_streaming_api_key("".into());
                data.set_streaming_account_label(label.into());
                data.set_streaming_linkable(provider == DebridProvider::TorBox);
                data.set_streaming_use_key(false);
                data.set_streaming_login(true);
            }

            return;
        }

        if let Some(binding) = id.strip_prefix("shortcut:") {
            let recording = self.state.borrow().recording.as_deref() == Some(binding);

            if recording {
                self.stop_recording(ui);
            } else {
                self.state.borrow_mut().recording = Some(binding.to_owned());
                ui.global::<SettingsData>().set_recording(id.into());
                self.message(ui, "");
            }

            return;
        }

        if let Some(name) = id.strip_prefix("license:") {
            if let Some((title, text)) = LICENSES.iter().find(|(title, _)| *title == name) {
                let data = ui.global::<SettingsData>();

                data.set_license_title((*title).into());
                data.set_license(text.trim().into());
            }

            return;
        }

        if let Some(index) = id.strip_prefix("library.remove:") {
            self.remove_root(ui, index);
            return;
        }

        match id {
            "home.reset" => self.save_home(ui, HomePageLayout::default()),
            "home.refresh" => {
                self.refresh_home_libraries();
                self.render(ui);
            }
            "shortcuts.reset" => {
                self.stop_recording(ui);
                self.update(ui, |settings| settings.shortcuts.clear());
            }
            "live-tv.servers" => self.ctx.open(Page::Settings(SettingsTab::MediaServers)),
            "live-tv.guide" => self.ctx.open(Page::LiveTv(akaru_app::LiveTvTab::Guide)),
            "streaming.edit-client" => self.edit_torrent_client(ui),
            "link.open" => ui
                .global::<crate::LinkData>()
                .invoke_action("open".into(), 0),
            "streaming.extensions" => self
                .ctx
                .open(Page::Extensions(akaru_app::ExtensionsTab::Marketplace)),
            "open.appearance" => self.ctx.open(Page::Settings(SettingsTab::Appearance)),
            "open.autodl" => self
                .ctx
                .open(Page::AutoDownloader(akaru_app::AutoDownloaderTab::Settings)),
            "open.inbox" => self.ctx.open(Page::MatchInbox(Default::default())),
            "library.add" => self.add_root(ui),
            "downloads.folder" => self.choose_download_folder(ui),
            "downloads.folder-reset" => {
                let mut settings = self.ctx.app.download_settings();

                settings.custom_root = None;
                self.save_downloads(ui, settings);
            }
            "transfer.export" => self.export(ui),
            "transfer.import" => self.import(ui),
            _ => {}
        }
    }

    fn working(&self, ui: &AppWindow, working: bool, text: &str) {
        let data = ui.global::<SettingsData>();

        data.set_working(working);
        data.set_message(text.into());
    }

    fn add_root(self: &Rc<Self>, ui: &AppWindow) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Choose a folder to add");
        drop(self.ctx.spawn(
            async move {
                let Some(directory) = picker::folder().await? else {
                    return Ok(None);
                };

                Ok::<_, Failure>(Some(app.add_library_root(directory).await?))
            },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let text = match result {
                    Ok(Some((root, summary))) => format!(
                        "Added {} and found {} files",
                        root.directory.display(),
                        summary.discovered
                    ),
                    Ok(None) => String::new(),
                    Err(error) => error.to_string(),
                };

                hub.refresh_roots();
                hub.working(&ui, false, &text);
                hub.render(&ui);
            },
        ));
    }

    fn remove_root(self: &Rc<Self>, ui: &AppWindow, index: &str) {
        let root = index
            .parse::<usize>()
            .ok()
            .and_then(|index| self.state.borrow().roots.get(index).cloned());
        let Some(root) = root else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Removing the folder");
        drop(self.ctx.spawn(
            async move { app.remove_library_root(root.id).await },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let text = match result {
                    Ok(()) => String::new(),
                    Err(error) => format!("Could not remove the folder: {error}"),
                };

                hub.refresh_roots();
                hub.working(&ui, false, &text);
                hub.render(&ui);
            },
        ));
    }

    fn choose_download_folder(self: &Rc<Self>, ui: &AppWindow) {
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Choose where downloads are saved");
        drop(self.ctx.spawn(picker::folder(), move |result| {
            let Some(hub) = weak.upgrade() else {
                return;
            };
            let Some(ui) = hub.ctx.ui.upgrade() else {
                return;
            };

            hub.working(&ui, false, "");

            match result {
                Ok(Some(folder)) => {
                    let mut settings = hub.ctx.app.download_settings();

                    settings.custom_root = Some(folder);
                    hub.save_downloads(&ui, settings);
                }
                Ok(None) => {}
                Err(error) => hub.message(&ui, &error.to_string()),
            }
        }));
    }

    fn export(self: &Rc<Self>, ui: &AppWindow) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Choose where to save the settings");
        drop(self.ctx.spawn(
            async move {
                let document = app.export_profile_settings().await?;
                let Some(path) = picker::settings_destination(EXPORT_NAME).await? else {
                    return Ok(None);
                };

                tokio::fs::write(&path, document)
                    .await
                    .map_err(|source| Failure::Write {
                        path: path.clone(),
                        source,
                    })?;

                Ok::<_, Failure>(Some(path))
            },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let text = match result {
                    Ok(Some(path)) => format!("Saved the settings to {}", path.display()),
                    Ok(None) => String::new(),
                    Err(error) => error.to_string(),
                };

                hub.working(&ui, false, &text);
            },
        ));
    }

    fn import(self: &Rc<Self>, ui: &AppWindow) {
        let Some(profile) = self.state.borrow().profile.clone() else {
            self.message(ui, "Choose a profile before importing settings");
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.working(ui, true, "Choose a settings file");
        drop(self.ctx.spawn(
            async move {
                let Some(path) = picker::settings_file().await? else {
                    return Ok(None);
                };
                let document = read_document(&path).await?;

                Ok::<_, Failure>(Some(app.import_profile_settings(profile, &document).await?))
            },
            move |result| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };

                match result {
                    Ok(Some(_)) => {
                        let profile = hub.state.borrow().profile.clone();

                        hub.load(&ui, profile);
                        hub.working(&ui, false, "Imported the settings");
                    }
                    Ok(None) => hub.working(&ui, false, ""),
                    Err(error) => hub.working(&ui, false, &error.to_string()),
                }
            },
        ));
    }
}

async fn read_document(path: &Path) -> Result<Vec<u8>, Failure> {
    tokio::fs::read(path).await.map_err(|source| Failure::Read {
        path: path.to_owned(),
        source,
    })
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Picker(#[from] picker::PickerError),
    #[error("Could not add the folder: {0}")]
    Library(#[from] akaru_app::LocalLibraryError),
    #[error("Could not transfer the settings: {0}")]
    Transfer(#[from] akaru_app::SettingsTransferError),
    #[error("Could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("Could not write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

fn binge(state: &State) -> BingeSettings {
    state.settings.player.binge.unwrap_or(BingeSettings {
        auto_skip_intro: state.playback.auto_skip_intro,
        auto_skip_recap: state.playback.auto_skip_recap,
        auto_skip_credits: state.playback.auto_skip_credits,
        auto_play_next: state.playback.auto_play_next,
    })
}

fn force_opengl(state: &State) -> bool {
    state
        .settings
        .player
        .force_opengl
        .unwrap_or(state.playback.force_opengl)
}

fn row(id: &str, section: &str, label: &str, detail: &str) -> SettingRow {
    SettingRow {
        id: id.into(),
        section: section.into(),
        label: label.into(),
        detail: detail.into(),
        value: SharedString::new(),
        options: ModelRc::default(),
        checked: false,
        kind: INFORMATION,
        action: SharedString::new(),
    }
}

fn toggle(id: &str, section: &str, label: &str, detail: &str, checked: bool) -> SettingRow {
    SettingRow {
        checked,
        kind: TOGGLE,
        ..row(id, section, label, detail)
    }
}

fn choice(
    id: &str,
    section: &str,
    label: &str,
    detail: &str,
    value: String,
    options: Vec<String>,
) -> SettingRow {
    let options: Vec<SharedString> = options.into_iter().map(Into::into).collect();

    SettingRow {
        value: value.into(),
        options: ModelRc::new(VecModel::from(options)),
        kind: CHOICE,
        ..row(id, section, label, detail)
    }
}

fn button(id: &str, section: &str, label: &str, detail: &str, action: &str) -> SettingRow {
    SettingRow {
        action: action.into(),
        kind: BUTTON,
        ..row(id, section, label, detail)
    }
}

pub(crate) fn auto_download_rows(settings: &akaru_app::autodl::Settings) -> Vec<SettingRow> {
    vec![
        toggle(
            "autodl.enabled",
            "Polling",
            "Automatic polling",
            "Check more often after tracked titles air.",
            settings.enabled,
        ),
        choice(
            "autodl.target",
            "Destination",
            "Download target",
            "External clients and debrid use the credentials in Streaming settings.",
            super::autodl::target_label(settings.target).to_owned(),
            super::autodl::TARGETS
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        button(
            "open.autodl",
            "Sources",
            "RSS feeds and folders",
            "Manage feeds and map the external client's destination folder.",
            "Open Auto Downloader",
        ),
    ]
}

const DEBRID_ACCOUNTS: [(DebridProvider, &str); 4] = [
    (DebridProvider::TorBox, "TorBox"),
    (DebridProvider::RealDebrid, "Real-Debrid"),
    (DebridProvider::AllDebrid, "AllDebrid"),
    (DebridProvider::Premiumize, "Premiumize"),
];

fn client_label(client: TorrentClient) -> &'static str {
    match client {
        TorrentClient::BuiltIn => "Built-in",
        TorrentClient::QBittorrent => "qBittorrent",
        TorrentClient::Transmission => "Transmission",
    }
}

fn provider_label(name: &str, id: &str) -> String {
    format!("{name} · {id}")
}

const STREAMING_GROUPS: [(&str, &str); 3] = [
    ("streaming.show-online", "Online streaming"),
    ("streaming.show-torrents", "Torrent streaming"),
    ("streaming.show-debrid", "Debrid"),
];

fn live_tv_rows(enabled: bool) -> Vec<SettingRow> {
    let mut rows = vec![toggle(
        "live-tv.enabled",
        "Availability",
        "Enable Live TV",
        "Show Live TV in navigation for this profile. Off by default.",
        enabled,
    )];

    if enabled {
        rows.extend([
            button(
                "live-tv.servers",
                "Sources",
                "Media servers",
                "Add a server with Live TV configured.",
                "Manage servers",
            ),
            button(
                "live-tv.guide",
                "",
                "Programme guide",
                "Browse channels, recordings, and rules.",
                "Open Live TV",
            ),
        ]);
    }
    rows
}

pub(crate) fn streaming_rows(
    app: &akaru_app::App,
    settings: &StreamingSettings,
    visible: [bool; 3],
) -> Vec<SettingRow> {
    let provider = |source, selected: &str, id, label, section| {
        let mut options = vec!["Any provider".to_owned()];

        let mut value = options[0].clone();

        for provider in app.streaming_providers(source).unwrap_or_default() {
            let option = provider_label(&provider.name, &provider.id);

            if provider.id == selected {
                value.clone_from(&option);
            }

            options.push(option);
        }

        choice(id, section, label, "", value, options)
    };
    let expand = |index: usize| {
        let (key, name) = STREAMING_GROUPS[index];
        toggle(
            key,
            name,
            "Show settings",
            "Does not change playback or saved preferences.",
            visible[index],
        )
    };
    let mut rows = vec![expand(0)];

    if visible[0] {
        rows.extend([
            provider(
                StreamingSource::Online,
                &settings.online_provider,
                "streaming.online-provider",
                "Preferred online provider",
                "",
            ),
            toggle(
                "streaming.dub",
                "",
                "Prefer dubbed episodes",
                "Choose dubbed streams when starting a title.",
                settings.dub,
            ),
        ]);
    }
    rows.push(expand(1));
    if visible[1] {
        rows.extend([
            provider(
                StreamingSource::Torrent,
                &settings.torrent_provider,
                "streaming.torrent-provider",
                "Preferred torrent provider",
                "",
            ),
            choice(
                "streaming.resolution",
                "",
                "Preferred resolution",
                "Give matching releases priority during auto-selection.",
                if settings.torrent_resolution.is_empty() {
                    "Any".to_owned()
                } else {
                    settings.torrent_resolution.clone()
                },
                ["Any", "720p", "1080p", "2160p"]
                    .map(str::to_owned)
                    .to_vec(),
            ),
            toggle(
                "streaming.auto",
                "",
                "Auto-select torrent releases",
                "Play the highest-ranked release for an episode.",
                !settings.manual_torrent_selection,
            ),
            choice(
                "streaming.client",
                "",
                "Torrent download client",
                "",
                client_label(settings.torrent_client).to_owned(),
                [
                    TorrentClient::BuiltIn,
                    TorrentClient::QBittorrent,
                    TorrentClient::Transmission,
                ]
                .map(|client| client_label(client).to_owned())
                .to_vec(),
            ),
        ]);
        if settings.torrent_client != TorrentClient::BuiltIn {
            rows.push(button(
                "streaming.edit-client",
                "",
                client_label(settings.torrent_client),
                "Connection and credentials",
                "Configure",
            ));
        }
    }

    rows.push(expand(2));
    if visible[2] {
        let accounts = DEBRID_ACCOUNTS
            .into_iter()
            .filter(|(account, _)| app.has_debrid_key(*account))
            .collect::<Vec<_>>();
        let choose_account = accounts.len() > 1;

        if choose_account {
            let active = accounts
                .iter()
                .find(|(account, _)| settings.debrid == Some(*account))
                .map_or("", |(_, label)| *label);
            let options = accounts
                .into_iter()
                .map(|(_, label)| label.to_owned())
                .collect();

            rows.push(choice(
                "streaming.active-debrid",
                "",
                "Active account",
                "",
                active.to_owned(),
                options,
            ));
        }

        rows.extend(
            DEBRID_ACCOUNTS
                .into_iter()
                .enumerate()
                .map(|(index, (account, label))| {
                    let connected = app.has_debrid_key(account);
                    let detail = if settings.debrid == Some(account) && connected {
                        "Active account"
                    } else if connected {
                        "Connected"
                    } else {
                        ""
                    };

                    button(
                        &format!("streaming.account:{index}"),
                        "",
                        label,
                        detail,
                        if connected { "Disconnect" } else { "Connect" },
                    )
                }),
        );
    }

    if visible[0] || visible[1] {
        rows.push(button(
            "streaming.extensions",
            "Providers",
            "Provider extensions",
            "Install torrent or online streaming providers.",
            "Open Extensions",
        ));
    }
    rows
}

pub(crate) fn app_rows(
    settings: &ProfileSettings,
    presence: PresencePreferences,
) -> Vec<SettingRow> {
    let navigation = &settings.interface.navigation;
    let reduced = settings.interface.accessibility.motion == MotionPreference::Reduce;

    let mut rows = vec![toggle(
        "navigation.expand",
        "Navigation",
        "Expand the navigation on hover",
        "Shows labels beside the icons while the pointer rests on the bar.",
        navigation.expand_sidebar_on_hover,
    )];

    if navigation.expand_sidebar_on_hover {
        rows.push(toggle(
            "navigation.keep-expanded",
            "",
            "Keep the navigation expanded",
            "Always shows the labels and moves the page over to make room.",
            navigation.keep_sidebar_expanded,
        ));
    }

    rows.extend([
        toggle(
            "navigation.solid",
            "",
            "Solid navigation background",
            "Turns off the bar's transparency.",
            navigation.disable_sidebar_transparency,
        ),
        toggle(
            "navigation.hide-menu",
            "",
            "Hide the top menu",
            "Every page stays reachable from the navigation bar.",
            navigation.hides_top_navbar(false),
        ),
        toggle(
            "motion.reduce",
            "Motion",
            "Reduce motion",
            "Turns off hover tilts and fades.",
            reduced,
        ),
        toggle(
            "discord",
            "Discord",
            "Show what's playing on Discord",
            "Shares the title, episode and time with all running Discord apps on this computer.",
            presence.discord,
        ),
    ]);

    if presence.discord {
        rows.push(toggle(
            "discord.cover-art",
            "",
            "Show cover art",
            "Shows a public cover when available. Otherwise, Discord shows the Akaru icon.",
            presence.cover_art,
        ));
        rows.push(toggle(
            "discord.reading",
            "",
            "Show what I'm reading",
            "Shares your manga, novel or book, reading progress and narration, with a link to AniList when available. You can hide individual titles on their pages.",
            presence.reading,
        ));
    }

    rows.push(button(
        "open.appearance",
        "Look and layout",
        "Themes, accent colour and navigation position",
        "Choose them with live previews in Appearance.",
        "Open Appearance",
    ));

    rows
}

pub(crate) fn reading_rows(manga: MangaReaderSettings, book: BookSettings) -> Vec<SettingRow> {
    let mut rows = vec![button(
        "read-aloud",
        "Novels",
        "Read aloud",
        "Download speech models, choose a voice and change word highlighting.",
        "Manage",
    )];

    rows.extend(manga_rows(manga));
    rows.extend(book_rows(book));
    rows
}

fn manga_rows(settings: MangaReaderSettings) -> Vec<SettingRow> {
    let modes = ["Long strip", "Single page", "Double page"];
    let fits = ["Contain", "Fit larger edge", "Cover", "True size"];

    vec![
        choice(
            "manga.mode",
            "Manga",
            "Reading mode",
            "",
            modes[settings.mode as usize].into(),
            modes.map(String::from).to_vec(),
        ),
        choice(
            "manga.fit",
            "",
            "Page fit",
            "",
            fits[settings.fit as usize].into(),
            fits.map(String::from).to_vec(),
        ),
        toggle("manga.rtl", "", "Read right to left", "", settings.rtl),
        toggle("manga.stretch", "", "Stretch pages", "", settings.stretch),
        toggle("manga.gap", "", "Show page gaps", "", settings.gap),
        toggle(
            "manga.gap-shadow",
            "",
            "Shadow between pages",
            "",
            settings.gap_shadow,
        ),
        toggle(
            "manga.progress",
            "",
            "Show the page progress bar",
            "",
            settings.progress_bar,
        ),
        toggle(
            "manga.offset",
            "",
            "Start with a single cover in double page mode",
            "",
            settings.offset,
        ),
        choice(
            "manga.zoom",
            "",
            "Zoom",
            "",
            format!("{}%", settings.zoom),
            (50..=300)
                .step_by(10)
                .map(|zoom| format!("{zoom}%"))
                .collect(),
        ),
    ]
}

fn book_rows(settings: BookSettings) -> Vec<SettingRow> {
    let themes = ["Dark", "Sepia", "Light"];
    let modes = ["Paginated", "Scroll"];
    let numeric = |id, label, amount: u16, values: Vec<u16>, suffix| {
        let mut choices = values;

        if !choices.contains(&amount) {
            choices.push(amount);
            choices.sort_unstable();
        }

        choice(
            id,
            "",
            label,
            "",
            format!("{amount}{suffix}"),
            choices
                .into_iter()
                .map(|value| format!("{value}{suffix}"))
                .collect(),
        )
    };

    vec![
        choice(
            "books.mode",
            "Books",
            "Reading mode",
            "",
            modes[settings.mode as usize].into(),
            modes.map(String::from).to_vec(),
        ),
        choice(
            "books.theme",
            "",
            "Page theme",
            "",
            themes[settings.theme as usize].into(),
            themes.map(String::from).to_vec(),
        ),
        numeric(
            "books.size",
            "Font size",
            settings.font_size,
            (12..=48).step_by(2).collect(),
            "",
        ),
        numeric(
            "books.line",
            "Line height",
            settings.line_height,
            (100..=220).step_by(10).collect(),
            "%",
        ),
        numeric(
            "books.margins",
            "Margins",
            settings.margins,
            vec![12, 24, 40, 56, 72, 96],
            "",
        ),
        numeric(
            "books.width",
            "Text width",
            settings.width,
            vec![300, 480, 640, 720, 880, 1000, 1200],
            "",
        ),
    ]
}

pub(crate) fn player_rows(
    binge: &BingeSettings,
    force_opengl: bool,
    show_video_details: bool,
) -> Vec<SettingRow> {
    vec![
        toggle(
            "binge.intro",
            "Skipping",
            "Skip intros automatically",
            "Uses the intro markers your server or akaru found.",
            binge.auto_skip_intro,
        ),
        toggle(
            "binge.recap",
            "",
            "Skip recaps automatically",
            "",
            binge.auto_skip_recap,
        ),
        toggle(
            "binge.credits",
            "",
            "Skip credits automatically",
            "",
            binge.auto_skip_credits,
        ),
        toggle(
            "binge.next",
            "Autoplay",
            "Play the next episode automatically",
            "",
            binge.auto_play_next,
        ),
        toggle(
            "player.opengl",
            "Video output",
            "Force OpenGL output",
            "Use this when video stays black or stutters. It applies to the next video you open.",
            force_opengl,
        ),
        toggle(
            "player.details",
            "Advanced",
            "Show video output details",
            "Shows how video is drawn, such as OpenGL underlay, above the player's settings menu.",
            show_video_details,
        ),
    ]
}

fn library_rows(roots: &[LibraryRoot]) -> Vec<SettingRow> {
    let mut rows: Vec<SettingRow> = roots
        .iter()
        .enumerate()
        .map(|(index, root)| {
            button(
                &format!("library.remove:{index}"),
                if index == 0 { "Folders" } else { "" },
                &root.directory.display().to_string(),
                "Scanned for films, shows, anime and music.",
                "Remove",
            )
        })
        .collect();

    rows.push(button(
        "library.add",
        if roots.is_empty() { "Folders" } else { "" },
        "Add a folder",
        "akaru scans it now and watches it for changes.",
        "Add folder",
    ));
    rows.push(button(
        "open.inbox",
        "Matching",
        "Unmatched files",
        "Review files akaru could not identify on its own.",
        "Open match inbox",
    ));
    rows
}

fn free_space_label(bytes: u64) -> String {
    if bytes >= GIBIBYTE && bytes.is_multiple_of(GIBIBYTE) {
        format!("{} GiB", bytes / GIBIBYTE)
    } else if bytes >= MEBIBYTE && bytes.is_multiple_of(MEBIBYTE) {
        format!("{} MiB", bytes / MEBIBYTE)
    } else {
        format!("{bytes} B")
    }
}

fn parse_free_space(label: &str) -> Option<u64> {
    let (number, unit) = label.split_once(' ')?;
    let scale = match unit {
        "GiB" => GIBIBYTE,
        "MiB" => MEBIBYTE,
        "B" => 1,
        _ => return None,
    };
    number.parse::<u64>().ok()?.checked_mul(scale)
}

pub(crate) fn download_rows(settings: &EngineSettings) -> Vec<SettingRow> {
    let folder = settings.custom_root.as_ref().map_or_else(
        || "akaru's downloads folder".to_owned(),
        |root| root.display().to_string(),
    );
    let mut rows = vec![button(
        "downloads.folder",
        "Location",
        "Download folder",
        &folder,
        "Change",
    )];

    if settings.custom_root.is_some() {
        rows.push(button(
            "downloads.folder-reset",
            "",
            "Use the default folder",
            "",
            "Reset",
        ));
    }

    rows.push(choice(
        "downloads.concurrency",
        "Speed",
        "Simultaneous downloads",
        "How many downloads run at the same time.",
        settings.global_concurrency.to_string(),
        CONCURRENCY_CHOICES
            .iter()
            .map(ToString::to_string)
            .collect(),
    ));
    rows.push(choice(
        "downloads.per-server",
        "",
        "Per media server",
        "Keeps a single server from being overloaded.",
        settings.server_concurrency.to_string(),
        SERVER_CONCURRENCY_CHOICES
            .iter()
            .map(ToString::to_string)
            .collect(),
    ));

    let default_reserve = EngineSettings::default().min_free_bytes;
    let mut reserves = vec![default_reserve, settings.min_free_bytes];

    reserves.extend(FREE_SPACE_CHOICES_GIB.map(|size| size * GIBIBYTE));
    reserves.sort_unstable();
    reserves.dedup();

    rows.push(choice(
        "downloads.free",
        "Storage",
        "Keep free space",
        "Downloads pause before the disk drops below this.",
        free_space_label(settings.min_free_bytes),
        reserves.into_iter().map(free_space_label).collect(),
    ));
    rows
}

pub(crate) fn shortcut_rows(bindings: &[Binding], settings: &ProfileSettings) -> Vec<SettingRow> {
    let mut rows = vec![button(
        "shortcuts.reset",
        "",
        "Restore the default shortcuts",
        "Removes every change you made on this profile.",
        "Reset all",
    )];
    let mut section = "";

    for binding in bindings {
        let group = match binding.action {
            Action::Global(_) => "Everywhere",
            Action::Player(_) => "Player",
        };
        let heading = if group == section { "" } else { group };

        section = group;
        rows.push(button(
            &format!("shortcut:{}", binding.id),
            heading,
            &binding.label,
            "",
            &shortcuts::display(binding.chord(&settings.shortcuts)),
        ));
    }

    rows
}

pub(crate) fn transfer_rows() -> Vec<SettingRow> {
    vec![
        button(
            "transfer.export",
            "",
            "Export settings",
            "Saves this profile's settings, theme and shortcuts to a file.",
            "Export…",
        ),
        button(
            "transfer.import",
            "",
            "Import settings",
            "Replaces this profile's settings with the ones in a file.",
            "Import…",
        ),
    ]
}

pub(crate) fn about_rows() -> Vec<SettingRow> {
    let mut rows = vec![row(
        "about.version",
        "",
        "akaru",
        &format!("Version {}", env!("CARGO_PKG_VERSION")),
    )];

    for (index, (title, _)) in LICENSES.iter().enumerate() {
        rows.push(button(
            &format!("license:{title}"),
            if index == 0 {
                "Third-party licenses"
            } else {
                ""
            },
            title,
            "",
            "View",
        ));
    }

    rows
}

pub struct SettingsController {
    hub: Rc<SettingsHub>,
    focus: RefCell<PageFocus>,
}

impl SettingsController {
    pub fn open(ui: &AppWindow, hub: &Rc<SettingsHub>) -> Rc<Self> {
        Rc::new(Self {
            hub: hub.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_settings()),
                Exit::ToRail,
            )),
        })
    }
}

impl Controller for SettingsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        self.hub.key(ui, pressed)
    }

    fn leave(&self) {
        super::read_aloud::leave(&self.hub.ctx);
        if let Some(ui) = self.hub.ctx.ui.upgrade() {
            self.hub.stop_recording(&ui);
        }
    }
}

pub(crate) fn link_rows(preferences: &LinkPreferences, roots: &[LibraryRoot]) -> Vec<SettingRow> {
    let selected = roots
        .iter()
        .find(|root| Some(&root.id) == preferences.shared_root.as_ref())
        .map_or_else(
            || "None".to_owned(),
            |root| root.directory.to_string_lossy().into_owned(),
        );
    let options = std::iter::once("None".to_owned())
        .chain(
            roots
                .iter()
                .map(|root| root.directory.to_string_lossy().into_owned()),
        )
        .collect();

    let mut rows = vec![
        toggle(
            "link.enabled",
            "Device sharing",
            "Enable akaru Link",
            "Show akaru Link in the navigation bar.",
            preferences.enabled,
        ),
        choice(
            "link.library",
            "",
            "Shared local library",
            "Paired devices can browse and play files from this folder.",
            selected,
            options,
        ),
        toggle(
            "link.remote",
            "Companion Remote",
            "Enable Companion Remote",
            "Allow paired devices you approve to play and pause this device.",
            preferences.companion_remote,
        ),
    ];

    if preferences.enabled {
        rows.push(button(
            "link.open",
            "",
            "Paired devices",
            "Review devices and their remote permissions.",
            "Open akaru Link",
        ));
    }

    rows
}

#[cfg(test)]
mod tests {
    use akaru_app::{EngineSettings, PresencePreferences, ProfileSettings};
    use slint::Model;

    use super::{GIBIBYTE, MEBIBYTE, app_rows, download_rows, parse_free_space};

    #[test]
    fn download_disk_reserve_shows_and_preserves_exact_values() {
        let defaults = EngineSettings::default();

        for (bytes, label) in [
            (defaults.min_free_bytes, "64 MiB"),
            (3 * GIBIBYTE, "3 GiB"),
            (7 * MEBIBYTE + 1, "7340033 B"),
            (0, "0 B"),
        ] {
            let settings = EngineSettings {
                min_free_bytes: bytes,
                ..defaults.clone()
            };
            let row = download_rows(&settings)
                .into_iter()
                .find(|row| row.id == "downloads.free")
                .unwrap();

            assert_eq!(row.value.as_str(), label);
            assert!(row.options.iter().any(|option| option == row.value));
            assert_eq!(parse_free_space(label), Some(bytes));
        }

        assert_eq!(parse_free_space("18446744073709551615 GiB"), None);
        assert_eq!(parse_free_space("1 invalid"), None);
    }

    #[test]
    fn discord_cover_setting_follows_the_profile_and_requires_sharing() {
        let mut preferences = PresencePreferences::default();
        let cover = |preferences| {
            app_rows(&ProfileSettings::default(), preferences)
                .into_iter()
                .find(|row| row.id == "discord.cover-art")
                .map(|row| row.checked)
        };

        assert_eq!(cover(preferences), None);

        preferences.discord = true;

        assert_eq!(cover(preferences), Some(true));

        preferences.cover_art = false;

        assert_eq!(cover(preferences), Some(false));
    }

    fn keep_expanded(settings: &ProfileSettings) -> Option<bool> {
        app_rows(settings, PresencePreferences::default())
            .into_iter()
            .find(|row| row.id == "navigation.keep-expanded")
            .map(|row| row.checked)
    }

    #[test]
    fn keeping_the_navigation_expanded_is_offered_only_with_expand_on_hover() {
        let mut settings = ProfileSettings::default();

        settings.interface.navigation.keep_sidebar_expanded = true;

        assert_eq!(keep_expanded(&settings), None);

        settings.interface.navigation.expand_sidebar_on_hover = true;

        assert_eq!(keep_expanded(&settings), Some(true));
    }
}
