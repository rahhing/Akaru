use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use akaru_app::{
    BookSettings, ConnectionStatus, DebridProvider, EngineSettings, HomeLibrary, HomePageLayout,
    LibraryRoot, MangaReaderSettings, PlaybackPreferences, PresencePreferences, ProfileId,
    ProfileSettings, SettingsTab,
    extensions::InstalledPalette,
    settings::NavigationPosition,
    streaming::{StreamingSource, TorrentClient, TorrentClientEndpoint},
};
use akaru_player::keymap::PlayerAction;
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tokio::task::JoinHandle;

use crate::{
    AppWindow, Motion, ReminderData, SettingControl, SettingRow, SettingsData, SettingsPanel,
    appearance,
    bind::bind_ui,
    browser,
    keys::Pressed,
    navigation::Page,
    pages::Context,
    picker,
    shortcuts::{self, Action, Binding, GlobalAction, ShortcutError},
    styles,
};

mod autodl;
mod controller;
mod device;
mod downloads;
#[cfg(test)]
mod inventory;
mod layout;
mod look;
mod playback;
mod reading;
#[cfg(test)]
pub(crate) mod record;
mod reminders;
mod search;
mod sections;
mod sharing;
#[cfg(mobile)]
mod small_window;
mod sources;
mod streaming;
mod table;

pub(crate) use autodl::auto_download_rows;
pub use controller::SettingsController;
use device::Device;
pub(crate) use downloads::download_rows;
use layout::{home_choices, home_rows};
pub(crate) use look::appearance_rows;
use playback::playback;
pub(crate) use playback::player_rows;
pub(crate) use reading::reading_rows;
use reminders::reminder_rows;
use search::results;
use sections::{SECTION_ORDER, anchor, section};
pub(crate) use sections::{heading, present};
pub use sections::{panel, parse_tab, tab};
pub(crate) use sharing::{app_rows, link_rows};
pub(crate) use sources::{Sources, source_rows};
use streaming::client_label;
pub(crate) use streaming::streaming_rows;
use table::{Described, Setting, find};

const MORE: &str = "more:";
const EXPORT_NAME: &str = "akaru-settings.json";
const LICENSES: &[(&str, &str)] = &[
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
    #[cfg(target_os = "ios")]
    (
        "Noto Sans SC",
        include_str!("../mobile/ios/subtitles/OFL.txt"),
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
    (
        "yt-dlp-rs and EJS",
        include_str!("../../../../assets/licenses/yt-dlp-rs-Unlicense.txt"),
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
    sources: Sources,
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
    chosen: Cell<bool>,
    from_list: Cell<bool>,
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
            chosen: Cell::default(),
            from_list: Cell::default(),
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
                state.sources = Sources::default();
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
        if let Some(action) = pressed.mouse_history() {
            return Some(action);
        }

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
            state
                .target
                .take()
                .filter(|(route, _)| *route == panel)
                .map_or_else(|| anchor(panel).to_owned(), |(_, id)| id)
        };

        self.stop_recording(ui);
        self.refresh_stored();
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
            SettingsPanel::Sources => {
                self.refresh_sources();
                self.refresh_debrid_accounts();
            }
            _ => {}
        }

        let (heading, description) = heading(panel);

        data.set_heading(heading.into());
        data.set_description(description.into());
        self.render(ui);
        data.set_highlight(self.reachable(ui, panel, &target));
        data.set_revision(data.get_revision().wrapping_add(1));
        if let Some(controller) = self.controller.borrow().upgrade() {
            controller.arrive(ui);
        }
    }

    fn reachable(&self, ui: &AppWindow, panel: SettingsPanel, target: &str) -> SharedString {
        let shown = ui
            .global::<SettingsData>()
            .get_rows()
            .iter()
            .any(|row| row.id == target);

        if shown {
            return target.into();
        }

        self.rows_for(&self.state.borrow(), section(panel), true)
            .into_iter()
            .find(|row| row.id == target)
            .map(|row| row.belongs_to)
            .filter(|parent| !parent.is_empty() && !parent.starts_with(MORE))
            .unwrap_or_else(|| target.into())
    }

    fn select(self: &Rc<Self>, ui: &AppWindow, panel: SettingsPanel, target: &str) {
        let same = {
            let mut state = self.state.borrow_mut();

            state.target = Some((panel, target.to_owned()));
            state.panel == Some(panel)
        };

        self.clear_search(ui);
        ui.invoke_reclaim_keys();
        self.chosen.set(true);
        if same {
            self.show(ui, panel);
            self.enter(ui, tab(panel));
        } else {
            self.ctx.open(Page::Settings(tab(panel)));
        }
    }

    pub fn enter(&self, ui: &AppWindow, tab: SettingsTab) {
        let data = ui.global::<SettingsData>();
        let chosen = self.chosen.take();
        let was_in_settings = matches!(
            ui.get_page(),
            crate::PageKind::Settings
                | crate::PageKind::Accounts
                | crate::PageKind::SettingsServerSignIn
        );

        if chosen && !data.get_inside() {
            self.from_list.set(true);
        } else if !was_in_settings {
            self.from_list.set(false);
        }
        data.set_inside(chosen || tab != SettingsTab::App);
    }

    pub fn return_to_list(&self, ui: &AppWindow) -> bool {
        let data = ui.global::<SettingsData>();
        let returns =
            ui.global::<crate::Form>().get_slim() && data.get_inside() && self.from_list.get();

        if returns {
            data.set_inside(false);
        }

        returns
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
        let reminders = ui.global::<ReminderData>();

        bind_ui!(weak, reminders.on_changed, |hub, ui| hub.render(&ui));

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

        let weak_hub = Rc::downgrade(self);

        ui.global::<crate::Form>().on_changed_form(move || {
            if let Some(hub) = weak_hub.upgrade()
                && let Some(ui) = hub.ctx.ui.upgrade()
            {
                styles::list(&ui);
                hub.apply(&ui);
            }
        });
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
        let previous = self.state.borrow().settings.appearance.navigation_position;
        let on_a_side = look::on_a_side(position);

        if look::on_a_side(previous) != on_a_side {
            self.fold(&ui, look::POSITION, on_a_side);
        }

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

    fn refresh_stored(&self) {
        let saving = self
            .write
            .borrow()
            .as_ref()
            .is_some_and(|write| !write.is_finished());

        if saving {
            return;
        }

        let mut state = self.state.borrow_mut();

        if let Ok(settings) = self.ctx.app.settings() {
            state.settings = settings;
        }
        if let Ok(playback) = self.ctx.app.playback_preferences() {
            state.playback = playback;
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
            !self.ctx.is_offline() && app.servers().is_ok_and(|servers| !servers.is_empty());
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
            self.refresh_sources();
            if !self.home_save_busy.get() {
                let mut state = self.state.borrow_mut();

                state.home = self.ctx.app.home_page_layout().unwrap_or_default();
                state.home_slots.clear();
            }
            self.refresh_stored();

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
            SettingsPanel::Appearance => {
                let position = state.settings.appearance.navigation_position;
                let mut rows = appearance_rows(&state.settings);

                if !(all || look::on_a_side(position) || held(look::POSITION)) {
                    rows.retain(|row| row.belongs_to != look::POSITION);
                }
                rows
            }
            SettingsPanel::Home => home_rows(state),
            SettingsPanel::Player => {
                let (binge, settings) = playback(state);

                let rows = player_rows(&binge, &settings);

                #[cfg(mobile)]
                let rows = small_window::offered_among(rows, app);

                rows
            }
            SettingsPanel::Library => {
                let connected = app.servers().is_ok_and(|servers| !servers.is_empty());
                let mut rows = library_rows(&state.roots, connected);

                rows.extend(live_tv_rows(
                    all || app.live_tv_enabled() || held("live-tv.enabled"),
                ));
                rows
            }
            SettingsPanel::Reading => reading_rows(state.manga, state.books),
            SettingsPanel::Sources => {
                source_rows(&state.sources, &state.settings.streaming, state.debrid_keys)
            }
            SettingsPanel::Streaming => {
                let mut rows = streaming_rows(&state.settings.streaming);

                rows.extend(download_rows(
                    &app.download_settings(),
                    app.device().is_handheld().then(|| app.mobile_data()),
                ));
                rows.extend(auto_download_rows(
                    &app.auto_download_snapshot()
                        .map(|snapshot| snapshot.settings)
                        .unwrap_or_default(),
                    &state.settings.streaming,
                ));
                rows
            }
            SettingsPanel::Sharing => {
                let mut presence = state.presence;
                let mut link = app.link_preferences().unwrap_or_default();

                presence.discord |= all || held("discord");
                link.enabled |= all || held("link.enabled");

                let mut rows = app_rows(presence);
                let after_the_accounts = 1;

                rows.splice(
                    after_the_accounts..after_the_accounts,
                    reminder_rows(self.ctx.reminders.standing(&self.ctx)),
                );
                rows.extend(link_rows(&link, &state.roots));
                rows
            }
            SettingsPanel::Shortcuts => {
                let mut rows = transfer_rows();

                rows.extend(shortcut_rows(&self.bindings, &state.settings));
                rows
            }
            SettingsPanel::About => about_rows(),
            _ => unreachable!(),
        };

        if let Some(ui) = self.ctx.ui.upgrade() {
            Device::of(&ui).keep(&mut rows);
        }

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

        state.expanded.retain(|key| key != id);
        if open {
            state.expanded.push(id.to_owned());
        }
    }

    fn change_table(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        #[cfg(mobile)]
        if self.change_small_window(ui, id, value) {
            return true;
        }

        self.change_playback(ui, id, value)
            || self.change_look(ui, id, value)
            || self.change_reading(ui, id, value)
            || self.change_downloads(ui, id, value)
            || self.change_auto_downloads(id, value)
            || self.change_streaming(ui, id, value)
            || self.change_sharing(ui, id, value)
            || self.change_reminders(id, value)
    }

    fn change_profile<S>(
        &self,
        ui: &AppWindow,
        table: &'static [Setting<S>],
        id: &str,
        value: &str,
        part: fn(&mut ProfileSettings) -> &mut S,
    ) -> bool {
        let Some(setting) = find(table, id) else {
            return false;
        };
        let mut trial = self.state.borrow().settings.clone();

        if setting.write(part(&mut trial), value) {
            let value = value.to_owned();

            self.update(ui, move |settings| {
                setting.write(part(settings), &value);
            });
        }
        true
    }

    fn change(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        if id.starts_with("home.") {
            self.change_home(ui, id, value);
            return;
        }
        if is_group(id) {
            self.expand(id, value == "true");
            self.fold(ui, id, value == "true");
            self.render(ui);
            return;
        }
        if self.change_table(ui, id, value) {
            return;
        }
        if id == "live-tv.enabled" {
            self.change_live_tv(ui, value == "true");
            return;
        }

        let on = value == "true";

        match id {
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
            "read-aloud" => ui
                .global::<crate::TtsData>()
                .invoke_command("manage".into(), 0),
            "streaming.active-debrid" => self.choose_debrid(ui, value),
            "streaming.online-provider" => {
                self.choose_provider(ui, StreamingSource::Online, value);
            }
            "streaming.torrent-provider" => {
                self.choose_provider(ui, StreamingSource::Torrent, value);
            }
            _ => {}
        }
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
                    .is_some_and(|panel| section(panel) == SettingsPanel::Sources)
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

        if let Some(shelf) = sources::shelf(id) {
            self.ctx.open(Page::Marketplace(shelf));
            return;
        }

        match id {
            "open.accounts" => self
                .ctx
                .open(Page::Settings(SettingsTab::ProfilesAndAccounts)),
            "link.library" => self.ctx.open(Page::Settings(SettingsTab::LocalLibrary)),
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
                .open(Page::Extensions(akaru_app::ExtensionsTab::Installed)),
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
            reminders::OPEN_SETTINGS => self.ctx.reminders.open_settings(),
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

    SettingRow {
        selected: selected as i32,
        value: value.into(),
        options: ModelRc::new(VecModel::from(options)),
        kind: SettingControl::Choice,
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

const DEBRID_ACCOUNTS: [(DebridProvider, &str); 4] = [
    (DebridProvider::TorBox, "TorBox"),
    (DebridProvider::RealDebrid, "Real-Debrid"),
    (DebridProvider::AllDebrid, "AllDebrid"),
    (DebridProvider::Premiumize, "Premiumize"),
];

fn is_group(id: &str) -> bool {
    id.starts_with(MORE)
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

        if row.belongs_to.starts_with(MORE) {
            let open = expanded.contains(&row.belongs_to.as_str());

            arranged.push(disclosure(&row.belongs_to, &row.section, open));
            group = row.belongs_to.clone();
            row.section = SharedString::new();
            visible = open;
        }
        if row.kind == SettingControl::Disclosure {
            group = row.id.clone();
            visible = row.checked;
            arranged.push(row);
        } else if all || visible {
            row.disclosure = if row.belongs_to.is_empty() {
                group.clone()
            } else {
                row.belongs_to.clone()
            };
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
    let mut rows = vec![
        toggle(
            "live-tv.enabled",
            "Live TV",
            "Show Live TV",
            "Adds Live TV to the menu for this profile.",
            enabled,
        )
        .words("tv guide channels tuner dvr recordings iptv"),
    ];

    if enabled {
        rows.extend([
            button(
                "live-tv.servers",
                "",
                "Media servers",
                "Connect a server that has Live TV set up.",
                "Manage servers",
            )
            .belongs_to("live-tv.enabled"),
            button(
                "live-tv.guide",
                "",
                "Programme guide",
                "Browse channels, recordings and rules.",
                "Open Live TV",
            )
            .belongs_to("live-tv.enabled")
            .words("tv guide epg channels recordings"),
        ]);
    }
    rows
}

fn library_rows(roots: &[LibraryRoot], connected: bool) -> Vec<SettingRow> {
    let mut rows: Vec<SettingRow> = roots
        .iter()
        .enumerate()
        .map(|(index, root)| {
            button(
                &format!("library.remove:{index}"),
                if index == 0 { "Folders" } else { "" },
                &root.directory.display().to_string(),
                "Scanned for movies, shows, anime and music.",
                "Remove",
            )
        })
        .collect();

    rows.push(
        button(
            "library.add",
            if roots.is_empty() { "Folders" } else { "" },
            "Add a folder",
            "Scan a folder for movies, shows, anime and music.",
            "Add folder",
        )
        .words("local files media library scan movies"),
    );
    rows.push(
        button(
            "open.inbox",
            "",
            "Unmatched files",
            "Review files Akaru could not identify.",
            "Open match inbox",
        )
        .words("match inbox wrong missing unknown"),
    );
    rows.extend([
        button(
            "open.servers",
            "Media servers",
            "Plex, Jellyfin and Emby",
            if connected {
                "Add a server or sign out of one."
            } else {
                "Sign in to a server to browse its libraries."
            },
            if connected { "Manage" } else { "Connect" },
        )
        .words("plex jellyfin emby sign in log in login password server account"),
        button(
            "open.requests",
            "",
            "Requests",
            "Ask for movies and shows through Overseerr or Jellyseerr.",
            "Manage",
        )
        .words("overseerr jellyseerr seerr requests server sign in"),
    ]);
    rows
}

pub(crate) fn shortcut_rows(bindings: &[Binding], settings: &ProfileSettings) -> Vec<SettingRow> {
    let mut rows = vec![
        button(
            "shortcuts.reset",
            "Shortcuts",
            "Restore the default shortcuts",
            "Removes every change you made on this profile.",
            "Reset all",
        )
        .words("default keyboard keys key bindings hotkeys"),
    ];
    let mut section = "";

    for binding in bindings {
        let group = match binding.action {
            Action::Global(_) => "Everywhere",
            Action::Player(_) => "Player",
        };
        let heading = if group == section { "" } else { group };

        let row = button(
            &format!("shortcut:{}", binding.id),
            heading,
            &binding.label,
            "",
            &shortcuts::display(binding.chord(&settings.shortcuts)),
        )
        .words("keyboard key binding shortcut hotkey");

        section = group;
        rows.push(match binding.action {
            Action::Player(PlayerAction::SeekPercent(0)) => row.belongs_to("more:shortcuts"),
            _ => row,
        });
    }

    rows
}

pub(crate) fn transfer_rows() -> Vec<SettingRow> {
    vec![
        button(
            "transfer.export",
            "Backup",
            "Export settings",
            "Saves look, playback, streaming and shortcut settings. Home, reading, sharing and downloads are not included.",
            "Export…",
        )
        .words("backup save move json"),
        button(
            "transfer.import",
            "",
            "Import settings",
            "Replaces those settings on this profile with the ones in a file.",
            "Import…",
        )
        .words("restore backup load move json"),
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
