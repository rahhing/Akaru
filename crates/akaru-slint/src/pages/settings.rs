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
    settings::{
        BingeSettings, CardSize, MotionPreference, NavigationPosition, PlayerSettings, PlayerStyle,
    },
    streaming::{StreamingSettings, StreamingSource, TorrentClient, TorrentClientEndpoint},
};
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tokio::task::JoinHandle;

use crate::{
    AppWindow, Motion, SettingControl, SettingRow, SettingsData, SettingsPanel, appearance,
    browser,
    keys::Pressed,
    navigation::Page,
    pages::Context,
    picker,
    shortcuts::{self, Action, Binding, GlobalAction, ShortcutError},
    styles,
};

mod controller;
#[cfg(test)]
mod inventory;
mod layout;
#[cfg(test)]
pub(crate) mod record;
mod sections;

pub use controller::SettingsController;
pub(crate) use layout::appearance_rows;
use layout::{home_choices, home_rows, stored_label};
use sections::{SECTION_ORDER, anchor, results, section};
pub(crate) use sections::{heading, present};
pub use sections::{panel, parse_tab, tab};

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
    home_slots: Vec<usize>,
    manga: MangaReaderSettings,
    books: BookSettings,
    expanded: Vec<String>,
    leaving: Option<String>,
    catalog: Vec<(SettingsPanel, Vec<SettingRow>)>,
    target: Option<(SettingsPanel, String)>,
    home_libraries: Vec<HomeLibraryChoice>,
    home_loading: bool,
    panel: Option<SettingsPanel>,
    streaming_account: Option<DebridProvider>,
    streaming_sections: [bool; 3],
    debrid_keys: Option<[bool; 4]>,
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
    controller: RefCell<std::rc::Weak<SettingsController>>,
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
            controller: RefCell::default(),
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
                state.debrid_keys = None;
                state.home_slots.clear();
                state.expanded.clear();
                state.catalog.clear();
                state.search.clear();
                state.target = None;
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

        self.clear_search(ui);
        self.stop_folding(ui);

        let target = {
            let mut state = self.state.borrow_mut();

            state.panel = Some(panel);

            let target = state
                .target
                .take()
                .filter(|(route, _)| *route == panel)
                .map_or_else(|| anchor(panel).to_owned(), |(_, id)| id);

            if matches!(
                panel,
                SettingsPanel::TorrentProvider
                    | SettingsPanel::TorrentClient
                    | SettingsPanel::Torrents
            ) {
                state.streaming_sections[1] = true;
            }
            target
        };

        self.stop_recording(ui);
        data.set_panel(panel);
        data.set_streaming_login(false);
        data.set_streaming_api_key("".into());
        self.cancel_link(ui);
        data.set_torrent_client_edit(false);
        data.set_torrent_client_password("".into());
        data.set_message(SharedString::new());

        match section(panel) {
            SettingsPanel::Appearance => self.refresh_palettes(ui),
            SettingsPanel::Home => self.refresh_home_libraries(),
            SettingsPanel::Library | SettingsPanel::Sharing => self.refresh_roots(),
            SettingsPanel::Reading => self.refresh_reading(),
            SettingsPanel::Streaming => {
                if self.state.borrow().streaming_sections[2] {
                    self.refresh_debrid_accounts();
                }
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
        data.set_highlight(target.into());
        data.set_revision(data.get_revision().wrapping_add(1));
    }

    fn select(self: &Rc<Self>, ui: &AppWindow, panel: SettingsPanel, target: &str) {
        let same = {
            let mut state = self.state.borrow_mut();

            state.target = Some((panel, target.to_owned()));
            state.panel == Some(panel)
        };

        self.clear_search(ui);
        ui.invoke_reclaim_keys();
        if same {
            self.show(ui, panel);
        } else {
            self.ctx.open(Page::Settings(tab(panel)));
        }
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
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.select(&ui, panel, anchor(panel));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_move_home(move |from, to| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
                && let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to))
            {
                hub.move_home(&ui, from, to);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_settled(move || {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
                && hub.state.borrow_mut().leaving.take().is_some()
            {
                hub.render(&ui);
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
                if ui.global::<SettingsData>().get_streaming_login() {
                    hub.cancel_link(&ui);
                } else {
                    hub.stop_link();
                }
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

        styles::offer(ui);
        ui.global::<crate::Styles>().on_choose(move |key| {
            if let Some(hub) = weak.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                hub.choose_style(&ui, styles::of(&key));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_edge(move |edge| {
            if let Some(hub) = weak.upgrade() {
                hub.place_navigation(appearance::position(edge));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_style_navigation(move || {
            if let Some(hub) = weak.upgrade() {
                hub.place_navigation(NavigationPosition::Style);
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

    fn place_navigation(&self, position: NavigationPosition) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        self.update(&ui, move |settings| {
            settings.appearance.navigation_position = position;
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

    fn choose_style(&self, ui: &AppWindow, style: &'static styles::Style) {
        self.update(ui, |settings| {
            settings.appearance.style = style.key.to_owned()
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

            if !self.home_save_busy.get() {
                state.home = layout;
                state.home_slots.clear();
            }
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
            if matches!(value, "Hidden" | "false" | "true") {
                layout.set_visible(index, value == "true");
            } else if let Some(position) = value
                .strip_prefix("Position ")
                .and_then(|value| value.parse::<usize>().ok())
            {
                drop(state);
                self.reorder(ui, index, position.saturating_sub(1), true);
                return;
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

    fn move_home(self: &Rc<Self>, ui: &AppWindow, from: usize, to: usize) {
        self.reorder(ui, from, to, false);
    }

    fn reorder(self: &Rc<Self>, ui: &AppWindow, from: usize, to: usize, show: bool) {
        let layout = {
            let mut state = self.state.borrow_mut();

            if !move_section(&mut state, from, to, show) {
                return;
            }
            state.home.clone()
        };

        self.save_home(ui, layout);
        if let Some(controller) = self.controller.borrow().upgrade() {
            controller.follow_home(ui, from, to);
        }
    }

    fn save_home(self: &Rc<Self>, ui: &AppWindow, layout: HomePageLayout) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile().map(|profile| profile.id) else {
            return;
        };

        {
            let mut state = self.state.borrow_mut();

            if state.home.items().len() != layout.items().len() {
                state.home_slots.clear();
            }
            state.home = layout.clone();
        }
        self.render(ui);
        if self.home_save_busy.replace(true) {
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
                    let current = hub.state.borrow().home.clone();
                    if current != layout {
                        hub.save_home(&ui, current);
                    } else if let Err(error) = result {
                        {
                            let mut state = hub.state.borrow_mut();

                            state.home = hub.ctx.app.home_page_layout().unwrap_or_default();
                            state.home_slots.clear();
                        }
                        hub.message(&ui, &error.to_string());
                        hub.render(&ui);
                    } else {
                        hub.message(&ui, "");
                        if ui.get_page() == crate::PageKind::Home {
                            hub.ctx.reload();
                        }
                    }
                }
            },
        );
    }

    fn message(&self, ui: &AppWindow, text: &str) {
        ui.global::<SettingsData>().set_message(text.into());
    }

    fn refresh_reading(&self) {
        let mut state = self.state.borrow_mut();

        state.manga = self.ctx.app.manga_reader_settings().unwrap_or_default();
        state.books = self.ctx.app.book_settings().unwrap_or_default();
    }

    fn search(self: &Rc<Self>, ui: &AppWindow, text: &str) {
        let query = text.trim().to_lowercase();
        let data = ui.global::<SettingsData>();

        if query.is_empty() {
            let panel = self.state.borrow().panel;

            self.clear_search(ui);
            if let Some(panel) = panel {
                self.show(ui, panel);
            }
            return;
        }

        self.stop_folding(ui);
        data.set_search(text.into());
        data.set_highlight("".into());
        if self.state.borrow().search.is_empty() {
            self.refresh_roots();
            self.refresh_reading();
            if !self.home_save_busy.get() {
                let mut state = self.state.borrow_mut();

                state.home = self.ctx.app.home_page_layout().unwrap_or_default();
                state.home_slots.clear();
            }
            if let Ok(settings) = self.ctx.app.settings() {
                self.state.borrow_mut().settings.streaming = settings.streaming;
            }

            let catalog = {
                let state = self.state.borrow();
                SECTION_ORDER
                    .into_iter()
                    .map(|panel| (panel, self.rows_for(&state, panel, true)))
                    .collect()
            };

            self.state.borrow_mut().catalog = catalog;
        }

        self.state.borrow_mut().search = query;
        self.render(ui);
        data.set_appearance_scroll(0.0);
    }

    fn clear_search(&self, ui: &AppWindow) {
        let mut state = self.state.borrow_mut();

        state.search.clear();
        state.catalog.clear();
        ui.global::<SettingsData>().set_search(SharedString::new());
    }

    fn render(&self, ui: &AppWindow) {
        let state = self.state.borrow();
        let Some(panel) = state.panel else { return };

        let rows = if state.search.is_empty() {
            self.rows_for(&state, panel, false)
        } else {
            let rows = results(&state.catalog, &state.search);
            let data = ui.global::<SettingsData>();
            let description = match rows.len() {
                0 => "No settings found. Try a different word.".to_owned(),
                1 => "1 setting found".to_owned(),
                count => format!("{count} settings found"),
            };

            data.set_heading("Search results".into());
            data.set_description(description.into());
            rows
        };

        drop(state);
        present(ui, panel, rows);
        if let Some(controller) = self.controller.borrow().upgrade() {
            controller.rebuild(ui);
        }
    }

    fn rows_for(&self, state: &State, panel: SettingsPanel, all: bool) -> Vec<SettingRow> {
        if matches!(
            panel,
            SettingsPanel::Accounts | SettingsPanel::Servers | SettingsPanel::Requests
        ) {
            return Vec::new();
        }

        let app = &self.ctx.app;
        let leaving = state.leaving.as_deref();
        let held = |id: &str| leaving == Some(id);

        let mut rows = match section(panel) {
            SettingsPanel::Appearance => appearance_rows(&state.settings),
            SettingsPanel::Home => home_rows(state),
            SettingsPanel::Player => {
                player_rows(&binge(state), force_opengl(state), &state.settings.player)
            }
            SettingsPanel::Library => {
                let mut rows = library_rows(&state.roots);

                rows.extend(live_tv_rows(
                    app.live_tv_enabled() || held("live-tv.enabled"),
                ));
                rows
            }
            SettingsPanel::Reading => reading_rows(state.manga, state.books),
            SettingsPanel::Streaming => {
                let mut rows = streaming_rows(
                    app,
                    &state.settings.streaming,
                    std::array::from_fn(|index| {
                        all || state.streaming_sections[index] || held(STREAMING_GROUPS[index].0)
                    }),
                    state.debrid_keys,
                );

                rows.extend(download_rows(&app.download_settings()));
                rows.extend(auto_download_rows(
                    &app.auto_download_snapshot()
                        .map(|snapshot| snapshot.settings)
                        .unwrap_or_default(),
                ));
                rows
            }
            SettingsPanel::Sharing => {
                let mut presence = state.presence;
                let mut link = app.link_preferences().unwrap_or_default();

                presence.discord |= held("discord");
                link.enabled |= held("link.enabled");

                let mut rows = app_rows(presence);

                rows.extend(link_rows(&link, &state.roots));
                rows
            }
            SettingsPanel::Shortcuts => {
                let mut rows = shortcut_rows(&self.bindings, &state.settings);

                rows.extend(transfer_rows());
                rows
            }
            SettingsPanel::About => about_rows(),
            _ => unreachable!(),
        };

        let expanded: Vec<&str> = state
            .expanded
            .iter()
            .map(String::as_str)
            .chain(leaving)
            .collect();

        arrange(&mut rows, &expanded, all);
        for row in &mut rows {
            if held(&row.id) {
                row.checked = false;
            }
        }
        rows
    }

    fn fold(&self, ui: &AppWindow, id: &str, open: bool) {
        if !ui.global::<Motion>().get_on() {
            return;
        }

        let data = ui.global::<SettingsData>();

        self.state.borrow_mut().leaving = (!open).then(|| id.to_owned());
        data.set_folding(data.get_folding().wrapping_add(1).max(1));
    }

    fn stop_folding(&self, ui: &AppWindow) {
        self.state.borrow_mut().leaving = None;
        ui.global::<SettingsData>().set_folding(0);
    }

    fn jump(self: &Rc<Self>, ui: &AppWindow, row: SettingRow) {
        if is_group(&row.disclosure) {
            self.expand(&row.disclosure, true);
        }
        self.select(ui, row.panel, &row.id);
    }

    fn expand(&self, id: &str, open: bool) {
        let mut state = self.state.borrow_mut();
        if let Some(index) = STREAMING_GROUPS.iter().position(|(key, _)| *key == id) {
            state.streaming_sections[index] = open;
        } else {
            state.expanded.retain(|key| key != id);
            if open {
                state.expanded.push(id.to_owned());
            }
        }
    }

    fn change(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        if id.starts_with("home.") {
            self.change_home(ui, id, value);
            return;
        }
        if is_group(id) {
            self.expand(id, value == "true");
            self.fold(ui, id, value == "true");
            if id == "streaming.show-debrid" && value == "true" {
                self.refresh_debrid_accounts();
            }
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
            "appearance.style" => {
                if let Some(style) = styles::by_name(value) {
                    self.choose_style(ui, style);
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
            "navigation.labels" => {
                let value = stored_label(value).to_owned();

                self.update(ui, move |settings| {
                    settings.interface.navigation.set_label_choice(&value);
                });
            }
            "navigation.expand" | "navigation.keep-expanded" => {
                let expand = id == "navigation.expand";

                self.update(ui, move |settings| {
                    let navigation = &mut settings.interface.navigation;

                    navigation.set_label_choice(match (expand, on, navigation.label_choice()) {
                        (true, false, _) => "Icons only",
                        (false, true, _) | (true, true, "Always") => "Always",
                        (false, false, "Icons only") => "Icons only",
                        _ => "On hover",
                    });
                });
            }
            "motion.reduce" => {
                let reduced = on || value == "Reduced";

                self.update(ui, move |settings| {
                    settings.interface.accessibility.motion = if reduced {
                        MotionPreference::Reduce
                    } else {
                        MotionPreference::System
                    };
                });
            }
            "read-aloud" => ui
                .global::<crate::TtsData>()
                .invoke_command("manage".into(), 0),
            "discord" => {
                self.fold(ui, id, on);
                self.set_presence(ui, |preferences| preferences.discord = on);
            }
            "discord.cover-art" => self.set_presence(ui, |preferences| preferences.cover_art = on),
            "discord.reading" => self.set_presence(ui, |preferences| preferences.reading = on),
            id if id.starts_with("manga.") => self.change_manga(ui, id, value),
            id if id.starts_with("books.") => self.change_books(ui, id, value),
            "player.style" => {
                if let Some(style) = style_named(&value) {
                    self.update(ui, move |settings| settings.player.style = style);
                }
            }
            "player.pause-screen" => self.update(ui, move |settings| {
                settings.player.pause_screen = on;
            }),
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
                let connected = self.state.borrow().debrid_keys.unwrap_or_default();
                if let Some((_, (account, _))) = DEBRID_ACCOUNTS
                    .into_iter()
                    .enumerate()
                    .find(|(index, (_, label))| *label == value && connected[*index])
                {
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

    fn stop_link(&self) {
        if let Some((task, _)) = self.state.borrow_mut().link.take() {
            task.abort();
        }
    }

    fn cancel_link(&self, ui: &AppWindow) {
        self.stop_link();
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

    fn refresh_debrid_accounts(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let profile = self.state.borrow().profile.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    DEBRID_ACCOUNTS.map(|(account, _)| app.has_debrid_key(account))
                })
                .await
            },
            move |result| {
                let Some(hub) = weak.upgrade() else { return };

                if hub.state.borrow().profile != profile {
                    return;
                }

                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };

                match result {
                    Ok(keys) => hub.state.borrow_mut().debrid_keys = Some(keys),
                    Err(_) => hub.message(&ui, "Could not check connected accounts."),
                }
                if hub
                    .state
                    .borrow()
                    .panel
                    .is_some_and(|panel| section(panel) == SettingsPanel::Streaming)
                {
                    hub.render(&ui);
                }
            },
        );
    }

    fn streaming_account_result(
        self: &Rc<Self>,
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

        self.state.borrow_mut().debrid_keys = None;
        self.refresh_debrid_accounts();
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
                hub.fold(&ui, "live-tv.enabled", hub.ctx.app.live_tv_enabled());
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
        let toggled = id == "link.enabled";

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
                if toggled {
                    let enabled = hub
                        .ctx
                        .app
                        .link_preferences()
                        .is_ok_and(|preferences| preferences.enabled);

                    hub.fold(&ui, "link.enabled", enabled);
                }
                hub.render(&ui);
            },
        );
    }

    fn change_manga(&self, ui: &AppWindow, id: &str, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = self.state.borrow().manga;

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

        self.state.borrow_mut().manga = settings;
        self.render(ui);

        let window = self.ctx.ui.clone();
        let previous = self.write.borrow_mut().take();
        let task = self.ctx.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Err(error) = app.set_manga_reader_settings(profile.id, settings).await {
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>()
                        .set_message(error.to_string().into());
                });
            }
        });

        *self.write.borrow_mut() = Some(task);
    }

    fn change_books(&self, ui: &AppWindow, id: &str, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = self.state.borrow().books;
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

        self.state.borrow_mut().books = settings;
        self.render(ui);

        let window = self.ctx.ui.clone();
        let previous = self.write.borrow_mut().take();
        let task = self.ctx.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Err(error) = app.set_book_settings(profile.id, settings).await {
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>()
                        .set_message(error.to_string().into());
                });
            }
        });

        *self.write.borrow_mut() = Some(task);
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
        if !self.state.borrow().search.is_empty() {
            if let Some(row) = ui
                .global::<SettingsData>()
                .get_rows()
                .iter()
                .find(|row| row.id == id)
            {
                self.jump(ui, row);
            }
            return;
        }
        if let Some(index) = id
            .strip_prefix("streaming.account:")
            .and_then(|index| index.parse::<usize>().ok())
            && let Some((provider, label)) = DEBRID_ACCOUNTS.get(index).copied()
        {
            let Some(keys) = self.state.borrow().debrid_keys else {
                return;
            };

            if keys[index] {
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
            "open.accounts" => self
                .ctx
                .open(Page::Settings(SettingsTab::ProfilesAndAccounts)),
            "open.requests" => self.ctx.open(Page::Settings(SettingsTab::Requests)),
            "open.servers" => self.ctx.open(Page::Settings(SettingsTab::MediaServers)),
            "read-aloud" => ui
                .global::<crate::TtsData>()
                .invoke_command("manage".into(), 0),
            "home.reset" => {
                self.state.borrow_mut().home_slots.clear();
                self.save_home(ui, HomePageLayout::default());
            }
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

fn move_section(state: &mut State, from: usize, to: usize, show: bool) -> bool {
    let count = state.home.items().len();

    if from >= count || to >= count || (from == to && !show) {
        return false;
    }
    if state.home_slots.len() != count {
        state.home_slots = (0..count).collect();
    }
    for position in &mut state.home_slots {
        if *position == from {
            *position = to;
        } else if from < *position && *position <= to {
            *position -= 1;
        } else if to <= *position && *position < from {
            *position += 1;
        }
    }
    if show {
        state.home.set_visible(from, true);
    }
    state.home.move_row(from, to);
    true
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
        ..Default::default()
    }
}

fn toggle(id: &str, section: &str, label: &str, detail: &str, checked: bool) -> SettingRow {
    SettingRow {
        checked,
        kind: SettingControl::Toggle,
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

    let selected = options
        .iter()
        .position(|option| option == value.as_str())
        .unwrap_or_default();
    let amount = matches!(
        id,
        "appearance.navigation-transparency"
            | "books.size"
            | "books.line"
            | "books.margins"
            | "books.width"
            | "manga.zoom"
            | "downloads.concurrency"
            | "downloads.per-server"
            | "downloads.free"
    );

    SettingRow {
        selected: selected as i32,
        value: value.into(),
        options: ModelRc::new(VecModel::from(options)),
        kind: if amount {
            SettingControl::Amount
        } else {
            SettingControl::Choice
        },
        ..row(id, section, label, detail)
    }
}

fn button(id: &str, section: &str, label: &str, detail: &str, action: &str) -> SettingRow {
    SettingRow {
        action: action.into(),
        kind: SettingControl::Button,
        ..row(id, section, label, detail)
    }
}

pub(crate) fn auto_download_rows(settings: &akaru_app::autodl::Settings) -> Vec<SettingRow> {
    vec![
        toggle(
            "autodl.enabled",
            "Auto Downloader",
            "Check for new episodes",
            "Check more often after a tracked show airs.",
            settings.enabled,
        ),
        choice(
            "autodl.target",
            "",
            "Send downloads to",
            "Use the accounts you connected above.",
            super::autodl::target_label(settings.target).to_owned(),
            super::autodl::TARGETS
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        button(
            "open.autodl",
            "",
            "RSS feeds and folders",
            "Choose where to look for releases and save files.",
            "Manage",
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

fn is_group(id: &str) -> bool {
    id.starts_with("more:") || STREAMING_GROUPS.iter().any(|(key, _)| *key == id)
}

fn parent(id: &str) -> Option<&'static str> {
    Some(match id {
        "discord.cover-art" | "discord.reading" => "discord",
        "live-tv.servers" | "live-tv.guide" => "live-tv.enabled",
        "link.open" => "link.enabled",
        _ => return None,
    })
}

fn arrange(rows: &mut Vec<SettingRow>, expanded: &[&str], all: bool) {
    let mut group = SharedString::new();
    let mut visible = true;
    let mut arranged = Vec::with_capacity(rows.len());

    for mut row in rows.drain(..) {
        if !row.section.is_empty() {
            group = SharedString::new();
            visible = true;
        }

        let extra = match row.id.as_str() {
            "appearance.themes" => Some("more:theme"),
            "player.opengl" => Some("more:video"),
            "manga.stretch" => Some("more:manga"),
            "books.line" => Some("more:books"),
            "downloads.per-server" => Some("more:downloads"),
            _ => None,
        };

        if let Some(id) = extra {
            let open = expanded.contains(&id);

            arranged.push(disclosure(id, &row.section, open));
            row.section = SharedString::new();
            group = id.into();
            visible = open;
        }
        if row.kind == SettingControl::Disclosure {
            group = row.id.clone();
            visible = row.checked;
            arranged.push(row);
        } else if all || visible {
            row.disclosure = parent(&row.id).map_or_else(|| group.clone(), Into::into);
            arranged.push(row);
        }
    }
    *rows = arranged;
}

fn disclosure(id: &str, section: &str, open: bool) -> SettingRow {
    SettingRow {
        kind: SettingControl::Disclosure,
        checked: open,
        ..row(id, section, "More options", "")
    }
}

fn live_tv_rows(enabled: bool) -> Vec<SettingRow> {
    let mut rows = vec![toggle(
        "live-tv.enabled",
        "Live TV",
        "Show Live TV",
        "Add Live TV to the bar for this profile.",
        enabled,
    )];

    if enabled {
        rows.extend([
            button(
                "live-tv.servers",
                "",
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
    keys: Option<[bool; 4]>,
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
        disclosure(key, name, visible[index])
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
                "Try matching releases first.",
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
                "Choose releases automatically",
                "Play the best match for each episode.",
                !settings.manual_torrent_selection,
            ),
            choice(
                "streaming.client",
                "",
                "Download app",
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
                "Set the address, username and password.",
                "Configure",
            ));
        }
    }

    rows.push(expand(2));
    if visible[2] {
        let accounts = DEBRID_ACCOUNTS
            .into_iter()
            .zip(keys.unwrap_or_default())
            .filter_map(|(account, connected)| connected.then_some(account))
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
                    let Some(keys) = keys else {
                        return row(
                            &format!("streaming.account:{index}"),
                            "",
                            label,
                            "Checking account…",
                        );
                    };
                    let connected = keys[index];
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

    rows.push(button(
        "streaming.extensions",
        "Providers",
        "Provider extensions",
        "Install torrent or online streaming providers.",
        "Open Extensions",
    ));
    rows
}

pub(crate) fn app_rows(presence: PresencePreferences) -> Vec<SettingRow> {
    let mut rows = vec![
        button(
            "open.accounts",
            "Profiles and trackers",
            "Profiles and accounts",
            "Connect AniList or check your other trackers.",
            "Manage",
        ),
        toggle(
            "discord",
            "Discord",
            "Share what I watch",
            "Show the title, episode and time in all running Discord apps.",
            presence.discord,
        ),
    ];

    if presence.discord {
        rows.push(toggle(
            "discord.cover-art",
            "",
            "Show cover art",
            "Use the Akaru icon when no cover is available.",
            presence.cover_art,
        ));
        rows.push(toggle(
            "discord.reading",
            "",
            "Share what I read",
            "Show the title, progress, narration and an AniList link when available.",
            presence.reading,
        ));
    }

    rows
}

pub(crate) fn reading_rows(manga: MangaReaderSettings, book: BookSettings) -> Vec<SettingRow> {
    let mut rows = vec![button(
        "read-aloud",
        "Read aloud",
        "Voices and highlighting",
        "Download voices and choose how words are highlighted.",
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
            "Show the cover on its own",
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

const PLAYER_STYLES: [(PlayerStyle, &str); 4] = [
    (PlayerStyle::Match, "Match the style"),
    (PlayerStyle::Islands, "Islands"),
    (PlayerStyle::Floating, "Floating"),
    (PlayerStyle::BigType, "Big type"),
];

fn style_label(style: PlayerStyle) -> &'static str {
    PLAYER_STYLES
        .into_iter()
        .find_map(|(known, label)| (known == style).then_some(label))
        .unwrap_or(PLAYER_STYLES[0].1)
}

fn style_named(label: &str) -> Option<PlayerStyle> {
    PLAYER_STYLES
        .into_iter()
        .find_map(|(style, known)| (known == label).then_some(style))
}

pub(crate) fn player_rows(
    binge: &BingeSettings,
    force_opengl: bool,
    player: &PlayerSettings,
) -> Vec<SettingRow> {
    vec![
        choice(
            "player.style",
            "Player look",
            "Controls",
            "How the buttons are laid out over the video.",
            style_label(player.style).to_owned(),
            PLAYER_STYLES.map(|(_, label)| label.to_owned()).to_vec(),
        ),
        toggle(
            "player.pause-screen",
            "",
            "Pause screen",
            "Show the story and the next episode when you pause.",
            player.pause_screen,
        ),
        toggle(
            "binge.intro",
            "Episode playback",
            "Skip intros",
            "",
            binge.auto_skip_intro,
        ),
        toggle("binge.recap", "", "Skip recaps", "", binge.auto_skip_recap),
        toggle(
            "binge.credits",
            "",
            "Skip credits",
            "",
            binge.auto_skip_credits,
        ),
        toggle(
            "binge.next",
            "",
            "Play the next episode automatically",
            "",
            binge.auto_play_next,
        ),
        toggle(
            "player.opengl",
            "Video output",
            "Force OpenGL output",
            "Try this if the next video stays black or stutters.",
            force_opengl,
        ),
        toggle(
            "player.details",
            "",
            "Show video output details",
            "Show how video is drawn in the player settings.",
            player.show_video_details,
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
        "Scan a folder for films, shows, anime and music.",
        "Add folder",
    ));
    rows.push(button(
        "open.inbox",
        "",
        "Unmatched files",
        "Review files Akaru could not identify.",
        "Open match inbox",
    ));
    rows.extend([
        button(
            "open.servers",
            "Media servers",
            "Plex, Jellyfin and Emby",
            "Sign in to a server to browse its libraries.",
            "Connect",
        ),
        button(
            "open.requests",
            "",
            "Requests",
            "Ask for films and shows through Overseerr or Jellyseerr.",
            "Manage",
        ),
    ]);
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
        "Downloads",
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
        "",
        "Simultaneous downloads",
        "Limit how many downloads run at once.",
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
        "",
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
        "Shortcuts",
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
            "Backup",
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
        "Akaru",
        "Version",
        env!("CARGO_PKG_VERSION"),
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
            "akaru Link",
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
            "",
            "Allow remote control",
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
            app_rows(preferences)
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

    #[test]
    fn player_rows_show_the_saved_look_and_every_style_can_be_chosen() {
        for (style, label) in super::PLAYER_STYLES {
            let player = super::PlayerSettings {
                style,
                pause_screen: false,
                ..Default::default()
            };

            let rows = super::player_rows(&Default::default(), false, &player);
            let look = rows.iter().find(|row| row.id == "player.style").unwrap();
            let pause = rows
                .iter()
                .find(|row| row.id == "player.pause-screen")
                .unwrap();

            assert_eq!(
                slint::Model::row_data(&look.options, look.selected as usize).unwrap(),
                label
            );
            assert_eq!(super::style_named(label), Some(style));
            assert!(!pause.checked);
        }

        assert_eq!(super::style_named("Unknown"), None);
    }

    #[test]
    fn label_choices_reflect_the_saved_navigation_setting() {
        let mut settings = ProfileSettings::default();

        for (choice, name) in [
            ("Icons only", "Icons only"),
            ("On hover", "Automatic"),
            ("Always", "Always"),
        ] {
            settings.interface.navigation.set_label_choice(choice);

            let row = super::appearance_rows(&settings)
                .into_iter()
                .find(|row| row.id == "navigation.labels")
                .unwrap();

            assert_eq!(row.value, name);
            assert_eq!(super::stored_label(name), choice);
        }
    }
}
