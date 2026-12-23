use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    io::Cursor,
    path::PathBuf,
    rc::Rc,
};

use akaru_app::{
    ExtensionsTab, ProfileId,
    extensions::{
        ConfigKind, ExtensionChange, ExtensionConsent, ExtensionError, ExtensionPreference,
        ExtensionProviderSettings, ExtensionSnapshot, ExtensionTrust, ExtensionsProfile,
        InstalledExtension, MarketplaceExtension, TrustedKey,
    },
};
use akaru_focus::{Flow, Focus, Intent, Row};
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use crate::{
    AppWindow, ExtensionCardData, ExtensionGroupData, ExtensionNote, ExtensionPreferenceData,
    ExtensionRepositoryData, ExtensionsData, Ids, browser,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::{ExtensionShelf, Page},
    pages::{Context, Controller, Saved},
};

const KINDS: [(&str, &str); 11] = [
    ("anime-torrent-provider", "Anime torrents"),
    ("onlinestream-provider", "Online streaming"),
    ("manga-provider", "Manga"),
    ("catalog-source", "Catalogs"),
    ("metadata-provider", "Metadata providers"),
    ("tracker", "Trackers"),
    ("release-feed", "RSS feeds"),
    ("plugin", "Plugins"),
    ("palette", "Themes"),
    ("novel-provider", "Novels"),
    ("", "Other"),
];
const GROUPS: [&str; 14] = [
    "Waiting for your permission",
    "Not working",
    "Off",
    "Plugins",
    "Catalogs",
    "Anime torrents",
    "Manga",
    "Online streaming",
    "Metadata providers",
    "Trackers",
    "RSS feeds",
    "Themes",
    "Novels",
    "Other",
];

#[derive(Default)]
pub struct ExtensionsBadge {
    profile: RefCell<Option<ProfileId>>,
}

impl ExtensionsBadge {
    pub fn show(&self, ctx: &Context, ui: &AppWindow, page: &Page) {
        let profile_id = ctx.app.active_profile().map(|profile| profile.id);

        if *self.profile.borrow() == profile_id {
            return;
        }

        self.profile.replace(profile_id);

        if matches!(page, Page::Extensions(_) | Page::Marketplace(_)) {
            return;
        }

        let profile = ctx.app.extensions().ok();
        let count = profile
            .as_ref()
            .and_then(|profile| profile.snapshot().ok())
            .map_or(0, |snapshot| snapshot.update_count());

        update_badge(ui, count);

        if let Some(profile) = profile
            && !ctx.offline.get()
        {
            let weak = ui.as_weak();
            let active = profile.clone();

            ctx.spawn(async move { profile.refresh().await }, move |result| {
                if active.is_active()
                    && let (Some(ui), Ok(snapshot)) = (weak.upgrade(), result)
                    && ui.get_page() != crate::PageKind::Extensions
                {
                    update_badge(&ui, snapshot.update_count());
                }
            });
        }
    }
}

pub struct ExtensionsController {
    ctx: Rc<Context>,
    profile: ExtensionsProfile,
    focus: RefCell<PageFocus>,
    snapshot: RefCell<ExtensionSnapshot>,
    rows: RefCell<Vec<Choice>>,
    selected: RefCell<Option<Choice>>,
    icon_cache: RefCell<BTreeMap<String, Option<Image>>>,
    consent: RefCell<Option<Box<ExtensionConsent>>>,
    updates: RefCell<VecDeque<String>>,
    detail_generation: Cell<u64>,
    pending_review: RefCell<Option<tokio::task::AbortHandle>>,
    me: std::rc::Weak<Self>,
}

#[derive(Clone, PartialEq, Eq)]
struct Choice {
    id: String,
    repository: String,
    installed: bool,
}

impl Choice {
    fn new(entry: &MarketplaceExtension, installed: bool) -> Self {
        Self {
            id: entry.id.clone(),
            repository: entry.repository.clone(),
            installed,
        }
    }
}

enum Work {
    Refresh,
    Install(Choice),
    Folder(PathBuf),
    Update(String),
    Enable(String),
    Disable(String),
    Approve(Box<ExtensionConsent>),
    Uninstall(String),
    Save(String, String, Option<String>),
    AddRepository(String, Option<TrustedKey>),
    RemoveRepository(String),
}

enum Done {
    Refreshed(ExtensionSnapshot),
    Consent(Box<ExtensionConsent>),
    Changed,
    Approved(ExtensionChange),
    Uninstalled,
    Saved,
    RepositoryAdded,
    RepositoryRemoved,
}

impl Work {
    async fn run(self, profile: ExtensionsProfile) -> Result<Done, ExtensionError> {
        match self {
            Self::Refresh => profile.refresh().await.map(Done::Refreshed),
            Self::Folder(path) => profile
                .prepare_folder(path)
                .await
                .map(|consent| Done::Consent(Box::new(consent))),
            Self::Install(choice) => profile
                .prepare_install(&choice.repository, &choice.id)
                .await
                .map(|consent| Done::Consent(Box::new(consent))),
            Self::Update(id) => profile
                .prepare_update(&id)
                .await
                .map(|consent| Done::Consent(Box::new(consent))),
            Self::Enable(id) => profile
                .prepare_enable(&id)
                .map(|consent| Done::Consent(Box::new(consent))),
            Self::Disable(id) => profile.disable(&id).map(|()| Done::Changed),
            Self::Approve(consent) => {
                let operation = consent.operation();

                profile
                    .approve(*consent)
                    .map(|()| Done::Approved(operation))
            }
            Self::Uninstall(id) => profile.uninstall(&id).map(|()| Done::Uninstalled),
            Self::Save(id, key, value) => profile
                .set_preference(&id, &key, value.as_deref())
                .map(|()| Done::Saved),
            Self::AddRepository(url, key) => profile
                .add_repository(&url, key)
                .await
                .map(|_| Done::RepositoryAdded),
            Self::RemoveRepository(id) => profile
                .remove_repository(&id)
                .map(|()| Done::RepositoryRemoved),
        }
    }
}

impl ExtensionsController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        tab: ExtensionsTab,
    ) -> Result<Rc<Self>, ExtensionError> {
        let profile = ctx.app.extensions()?;
        let snapshot = profile.snapshot()?;

        let controller = Rc::new_cyclic(|me| Self {
            ctx: ctx.clone(),
            profile,
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_extensions()),
                Exit::ToRail,
            )),
            snapshot: RefCell::new(snapshot),
            rows: RefCell::default(),
            selected: RefCell::default(),
            icon_cache: RefCell::default(),
            consent: RefCell::default(),
            updates: RefCell::default(),
            detail_generation: Cell::new(0),
            pending_review: RefCell::default(),
            me: me.clone(),
        });
        let data = ui.global::<ExtensionsData>();

        data.set_tab(i32::from(tab == ExtensionsTab::Marketplace));
        data.set_kind(0);
        data.set_search("".into());
        data.set_scroll(0.0);
        data.set_busy(false);
        data.set_detail_open(false);
        data.set_modal("".into());
        data.set_message("".into());

        controller.connect(ui);
        controller.render(ui);

        if !ctx.offline.get() && controller.snapshot.borrow().repositories.len() > 1 {
            controller.run(Work::Refresh);
        }

        Ok(controller)
    }

    pub fn open_shelf(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        shelf: ExtensionShelf,
    ) -> Result<Rc<Self>, ExtensionError> {
        let page = Self::open(ctx, ui, ExtensionsTab::Marketplace)?;

        page.set_filter(None, Some(kind_index(shelf.kind())), None);
        Ok(page)
    }

    pub fn open_installed(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        id: &str,
    ) -> Result<Rc<Self>, ExtensionError> {
        let page = Self::open(ctx, ui, ExtensionsTab::Installed)?;
        let index = page.rows.borrow().iter().position(|choice| choice.id == id);

        if let Some(index) = index {
            page.open_detail(index as i32, false);
        }

        Ok(page)
    }

    fn connect(&self, ui: &AppWindow) {
        let data = ui.global::<ExtensionsData>();

        macro_rules! callback {
            ($name:ident, |$this:ident $(, $arg:ident)*| $action:expr) => {{
                let weak = self.me.clone();

                data.$name(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $action;
                    }
                });
            }};
        }

        callback!(on_tab_selected, |this, tab| this.set_filter(
            Some(tab),
            None,
            None
        ));
        callback!(on_kind_selected, |this, kind| this.set_filter(
            None,
            Some(kind),
            None
        ));
        callback!(on_search_edited, |this, search| this.set_filter(
            None,
            None,
            Some(search)
        ));
        callback!(on_refresh, |this| this.run(Work::Refresh));
        callback!(on_update_all, |this| this.update_all());
        callback!(on_open_repositories, |this| this.open_repositories());
        callback!(on_open_detail, |this, index, preferences| this
            .open_detail(index, preferences));
        callback!(on_card_action, |this, index| this.card_action(index));
        callback!(on_clear_filters, |this| this.clear_filters());
        callback!(on_close_detail, |this| this.close_detail());
        callback!(on_install_folder, |this| this.install_folder());
        callback!(on_install, |this| this.install());
        callback!(on_update, |this| this.update());
        callback!(on_toggle, |this| this.toggle());
        callback!(on_uninstall, |this| this.uninstall());
        callback!(on_save_preference, |this, key, value, clear| this
            .save_preference(key, value, clear));
        callback!(on_add_repository, |this, url, key| this
            .add_repository(url, key));
        callback!(on_remove_repository, |this, id| this
            .run(Work::RemoveRepository(id.to_string())));
        callback!(on_close_modal, |this| this.close_modal());
        callback!(on_approve, |this| this.approve());
        callback!(on_open_link, |this, index, code| this
            .open_link(index, code));
    }

    fn clear_filters(&self) {
        self.set_filter(None, Some(0), Some("".into()));
    }

    fn card_action(&self, index: i32) {
        let Some(choice) = self.rows.borrow().get(index as usize).cloned() else {
            return;
        };
        let installed_update = self
            .snapshot
            .borrow()
            .installed
            .iter()
            .find(|item| item.entry.id == choice.id)
            .and_then(|item| item.update.as_ref().map(|_| item.entry.id.clone()));

        if let Some(id) = installed_update {
            self.selected.replace(Some(Choice {
                id: id.clone(),
                repository: choice.repository,
                installed: true,
            }));
            self.run(Work::Update(id));
        } else if !choice.installed {
            self.selected.replace(Some(choice.clone()));
            self.run(Work::Install(choice));
        } else {
            self.open_detail(index, true);
        }
    }

    fn set_filter(&self, tab: Option<i32>, kind: Option<i32>, search: Option<SharedString>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ExtensionsData>();

        if let Some(tab) = tab {
            data.set_tab(tab);
        }
        if let Some(kind) = kind {
            data.set_kind(kind);
        }
        if let Some(search) = search {
            data.set_search(search);
        }

        data.set_scroll(0.0);
        self.render(&ui);
    }

    fn render(&self, ui: &AppWindow) {
        let data = ui.global::<ExtensionsData>();
        let catalog = self.snapshot.borrow();
        let tab = data.get_tab();
        let kind = data.get_kind();
        let search = data.get_search().to_lowercase();
        let mut sections: BTreeMap<
            usize,
            Vec<(&MarketplaceExtension, Option<&InstalledExtension>)>,
        > = BTreeMap::new();

        if tab == 0 {
            for item in &catalog.installed {
                if matches_filter(&item.entry, kind, &search) {
                    sections
                        .entry(group(item))
                        .or_default()
                        .push((&item.entry, Some(item)));
                }
            }
        } else {
            for entry in &catalog.marketplace {
                if !entry.broken && !entry.deprecated && matches_filter(entry, kind, &search) {
                    sections.entry(0).or_default().push((entry, None));
                }
            }
        }

        let mut rows = Vec::new();
        let mut icons = Vec::new();

        let groups: Vec<_> = sections
            .into_iter()
            .map(|(section, mut cards)| {
                cards.sort_by_cached_key(|(entry, _)| entry.name.to_lowercase());

                let cards = cards
                    .into_iter()
                    .map(|(entry, installed)| {
                        let index = i32::try_from(rows.len()).unwrap_or(i32::MAX);

                        rows.push(Choice::new(entry, installed.is_some()));

                        if icons.len() < 12 && !entry.icon.is_empty() {
                            icons.push(entry.icon.clone());
                        }

                        self.card(index, entry, installed)
                    })
                    .collect::<Vec<_>>();

                ExtensionGroupData {
                    title: if tab == 0 {
                        GROUPS[section].into()
                    } else {
                        "".into()
                    },
                    cards: model(cards),
                }
            })
            .collect();

        let update_count = catalog.update_count();
        let mut controls = vec![0, 4, 2, 3];

        if tab == 0 && update_count > 0 {
            controls.insert(1, 1);
        }

        self.focus.borrow_mut().set_rows([
            Row::new(focus::row(1), Flow::Horizontal, focus::indexed(2)),
            Row::new(focus::row(2), Flow::Horizontal, focus::keyed(controls)),
            Row::new(focus::row(3), Flow::Vertical, focus::indexed(rows.len())),
        ]);
        self.rows.replace(rows);
        self.focus.borrow().sync(ui);
        update_badge(ui, update_count);
        data.set_groups(model(groups));
        data.set_repositories(model(
            catalog
                .repositories
                .iter()
                .map(|repository| ExtensionRepositoryData {
                    key: repository.id.as_str().into(),
                    name: repository.name.as_str().into(),
                    address: if repository.url.is_empty() {
                        "Included with Akaru".into()
                    } else {
                        repository.url.as_str().into()
                    },
                    trust: trust(repository.trust).into(),
                    removable: !repository.url.is_empty(),
                })
                .collect(),
        ));

        if !self.ctx.offline.get() {
            for url in icons {
                self.request_icon(&url);
            }
        }
    }

    fn card(
        &self,
        key: i32,
        entry: &MarketplaceExtension,
        installed: Option<&InstalledExtension>,
    ) -> ExtensionCardData {
        let image = self.icon_cache.borrow().get(&entry.icon).cloned().flatten();
        let (status, blocked) = card_status(entry, installed);

        ExtensionCardData {
            key,
            name: entry.name.as_str().into(),
            author: entry.authors.join(", ").into(),
            version: entry.version.as_str().into(),
            description: if entry.description.is_empty() {
                "No description".into()
            } else {
                entry.description.as_str().into()
            },
            kind: kind_label(&entry.kind).into(),
            icon_kind: kind_index(&entry.kind),
            has_icon: image.is_some(),
            icon: image.unwrap_or_default(),
            trust: trust(entry.trust).into(),
            status: status.into(),
            blocked,
            installed: installed.is_some(),
            update: installed.is_some_and(|item| item.update.is_some()),
            broken: installed.is_some_and(|item| item.broken),
            docs: !entry.homepage.is_empty(),
            code: !entry.source_link.is_empty(),
        }
    }

    fn request_icon(&self, url: &str) {
        if self.icon_cache.borrow().contains_key(url) {
            return;
        }

        self.icon_cache.borrow_mut().insert(url.to_owned(), None);

        let weak = self.me.clone();
        let profile = self.profile.clone();
        let url = url.to_owned();
        let request_url = url.clone();

        self.ctx.spawn(
            async move { decode_icon(profile.icon(&request_url).await.ok()?) },
            move |pixels| {
                if let Some(controller) = weak.upgrade()
                    && let Some(ui) = controller.ctx.ui.upgrade()
                    && let Some(pixels) = pixels
                {
                    controller
                        .icon_cache
                        .borrow_mut()
                        .insert(url, Some(Image::from_rgba8(pixels)));
                    controller.render(&ui);
                    controller.render_detail(&ui);
                }
            },
        );
    }

    fn resolve<'a>(
        &self,
        snapshot: &'a ExtensionSnapshot,
        choice: &Choice,
    ) -> Option<(&'a MarketplaceExtension, Option<&'a InstalledExtension>)> {
        let installed = snapshot
            .installed
            .iter()
            .find(|item| item.entry.id == choice.id);

        if choice.installed {
            installed.map(|item| (&item.entry, Some(item)))
        } else {
            let entry = snapshot
                .marketplace
                .iter()
                .find(|entry| entry.id == choice.id && entry.repository == choice.repository)?;

            Some((entry, installed))
        }
    }

    fn open_detail(&self, index: i32, preferences: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some(mut choice) = self.rows.borrow().get(index as usize).cloned() else {
            return;
        };

        if let Some(item) = self
            .snapshot
            .borrow()
            .installed
            .iter()
            .find(|item| item.entry.id == choice.id)
        {
            choice = Choice::new(&item.entry, true);
        }

        self.cancel_review(&ui);
        self.selected.replace(Some(choice));

        let data = ui.global::<ExtensionsData>();

        data.set_detail_notice("".into());
        data.set_provider_summary("".into());
        data.set_preferences(ModelRc::default());
        data.set_detail_open(true);
        self.render_detail(&ui);
        self.load_settings();

        if preferences {
            data.set_focus_preferences(true);
        }
    }

    fn render_detail(&self, ui: &AppWindow) {
        let data = ui.global::<ExtensionsData>();
        let selected = self.selected.borrow();
        let catalog = self.snapshot.borrow();

        let Some((entry, installed)) = selected
            .as_ref()
            .and_then(|choice| self.resolve(&catalog, choice))
        else {
            return;
        };

        data.set_detail(self.card(-1, entry, installed));
        data.set_permissions(model(permission_notes(entry)));
        data.set_language(entry.languages.join(", ").into());
        data.set_can_install(entry.available && installed.is_none());
        data.set_detail_installed(installed.is_some());
        data.set_detail_enabled(installed.is_some_and(|item| item.enabled));
        data.set_detail_updatable(installed.is_some_and(|item| item.update.is_some()));

        if !entry.icon.is_empty() && !self.ctx.offline.get() {
            self.request_icon(&entry.icon);
        }
    }

    fn load_settings(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let selected = self.selected.borrow().clone();
        let Some(choice) = selected.filter(|choice| choice.installed) else {
            return;
        };
        let data = ui.global::<ExtensionsData>();

        let generation = self.detail_generation.get().wrapping_add(1);

        self.detail_generation.set(generation);
        data.set_settings_loading(true);

        let profile = self.profile.clone();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move {
                let preferences = profile.preferences(&choice.id);
                let settings = profile.settings(&choice.id).await;

                (preferences, settings)
            },
            move |(preferences, settings)| {
                if let Some(this) = weak.upgrade()
                    && this.detail_generation.get() == generation
                    && let Some(ui) = this.ctx.ui.upgrade()
                {
                    let data = ui.global::<ExtensionsData>();

                    data.set_settings_loading(false);

                    if let Ok(preferences) = preferences {
                        data.set_preferences(model(
                            preferences.into_iter().map(preference_row).collect(),
                        ));
                    }

                    match settings {
                        Ok(settings) => data.set_provider_summary(
                            settings
                                .provider
                                .as_ref()
                                .map(provider_summary)
                                .unwrap_or_default()
                                .into(),
                        ),
                        Err(error) => {
                            data.set_detail_notice(crate::text::explain(&error).into());
                            this.sync_snapshot();
                        }
                    }
                }
            },
        );
    }

    fn cancel_review(&self, ui: &AppWindow) {
        self.detail_generation
            .set(self.detail_generation.get().wrapping_add(1));
        if let Some(task) = self.pending_review.take() {
            task.abort();
            ui.global::<ExtensionsData>().set_busy(false);
        }
    }

    fn close_detail(&self) {
        self.selected.replace(None);

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.cancel_review(&ui);

            let data = ui.global::<ExtensionsData>();

            data.set_detail_open(false);
            data.set_focus_preferences(false);
            ui.invoke_reclaim_keys();
        }
    }

    fn install_folder(&self) {
        let weak = self.me.clone();

        self.ctx.spawn(
            crate::picker::choose_folder("Choose a novel extension folder"),
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                match result {
                    Ok(Some(path)) => this.run(Work::Folder(path)),
                    Ok(None) => {}
                    Err(error) => this.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn install(&self) {
        if let Some(choice) = self.selected.borrow().clone() {
            self.run(Work::Install(choice));
        }
    }

    fn update(&self) {
        if let Some(choice) = self.selected.borrow().clone() {
            self.run(Work::Update(choice.id));
        }
    }

    fn toggle(&self) {
        let selected = self.selected.borrow();
        let catalog = self.snapshot.borrow();

        if let Some((_, Some(item))) = selected
            .as_ref()
            .and_then(|choice| self.resolve(&catalog, choice))
        {
            let id = item.entry.id.clone();

            self.run(if item.enabled {
                Work::Disable(id)
            } else {
                Work::Enable(id)
            });
        }
    }

    fn uninstall(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ExtensionsData>();

        data.set_modal_title(format!("Uninstall {}?", data.get_detail().name).into());
        data.set_modal_subtitle(
            "This removes the extension and its settings from this profile.".into(),
        );
        data.set_modal_action("Uninstall".into());
        data.set_modal_notice("".into());
        data.set_consent_notes(ModelRc::default());
        data.set_modal("uninstall".into());
    }

    fn save_preference(&self, key: SharedString, value: SharedString, clear: bool) {
        if let Some(choice) = self.selected.borrow().clone() {
            self.run(Work::Save(
                choice.id,
                key.to_string(),
                (!clear).then(|| value.to_string()),
            ));
        }
    }

    fn open_repositories(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<ExtensionsData>();

            data.set_repository_url("".into());
            data.set_repository_key("".into());
            data.set_modal_notice("".into());
            data.set_modal("repository".into());
        }
    }

    fn add_repository(&self, url: SharedString, key: SharedString) {
        let key = key.trim();
        let trusted = (!key.is_empty()).then(|| TrustedKey {
            name: "Configured repository".to_owned(),
            public_key: key.to_owned(),
        });

        self.run(Work::AddRepository(url.to_string(), trusted));
    }

    fn open_link(&self, index: i32, code: bool) {
        let choice = if index < 0 {
            self.selected.borrow().clone()
        } else {
            self.rows.borrow().get(index as usize).cloned()
        };
        let Some(choice) = choice else {
            return;
        };
        let catalog = self.snapshot.borrow();

        let Some((entry, _)) = self.resolve(&catalog, &choice) else {
            return;
        };
        let url = if code {
            &entry.source_link
        } else {
            &entry.homepage
        };

        if url.is_empty() {
            return;
        }

        let url = url.to_owned();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&url)).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(Ok(opened)) => {
                        if let Some(notice) = opened.notice("extension link") {
                            this.ctx.toast(&notice);
                        }
                    }
                    _ => this.ctx.toast("Couldn’t open the link. Try again."),
                }
            },
        );
    }

    fn update_all(&self) {
        let ids = self
            .snapshot
            .borrow()
            .installed
            .iter()
            .filter(|item| item.update.is_some())
            .map(|item| item.entry.id.clone())
            .collect();

        self.updates.replace(ids);
        self.next_update();
    }

    fn next_update(&self) {
        if let Some(id) = self.updates.borrow_mut().pop_front() {
            self.run(Work::Update(id));
        }
    }

    fn approve(&self) {
        let consent = self.consent.borrow_mut().take();

        if let Some(consent) = consent {
            self.run(Work::Approve(consent));
        } else if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<ExtensionsData>().get_modal() == "uninstall"
            && let Some(choice) = self.selected.borrow().clone()
        {
            self.run(Work::Uninstall(choice.id));
        }
    }

    fn close_modal(&self) {
        if self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<ExtensionsData>().get_busy())
        {
            return;
        }

        self.consent.replace(None);
        self.updates.borrow_mut().clear();
        self.hide_modal();
    }

    fn hide_modal(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<ExtensionsData>();

            data.set_modal("".into());
            ui.invoke_reclaim_keys();
        }
    }

    fn present_consent(&self, ui: &AppWindow, consent: Box<ExtensionConsent>) {
        let data = ui.global::<ExtensionsData>();
        let entry = consent.entry();
        let action = match consent.operation() {
            ExtensionChange::Install => "Install",
            ExtensionChange::Update => "Update",
            ExtensionChange::Enable => "Turn on",
        };
        let version = consent.previous_version().map_or_else(
            || entry.version.clone(),
            |previous| format!("{previous} → {}", entry.version),
        );
        let trust = trust(entry.trust);
        let remaining = self.updates.borrow().len();
        let text = if remaining > 0 {
            format!("{version} · {trust} · {remaining} more to review")
        } else {
            format!("{version} · {trust}")
        };

        data.set_modal_title(format!("{action} {}?", entry.name).into());
        data.set_modal_subtitle(text.into());
        data.set_modal_action(action.into());
        data.set_modal_notice("".into());
        data.set_consent_notes(model(consent_notes(&consent)));
        data.set_modal("consent".into());
        self.consent.replace(Some(consent));
    }

    fn run(&self, work: Work) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ExtensionsData>();

        if data.get_busy() {
            return;
        }

        data.set_busy(true);
        data.set_can_retry(matches!(work, Work::Refresh));
        data.set_modal_notice("".into());
        data.set_detail_notice("".into());

        if matches!(work, Work::Folder(_)) {
            data.set_message("".into());
            data.set_failed(false);
        }
        if matches!(work, Work::Refresh) {
            data.set_message("Checking for updates…".into());
            data.set_failed(false);
        }

        let weak = self.me.clone();
        let profile = self.profile.clone();

        let detail_review = match &work {
            Work::Install(_) | Work::Enable(_) => true,
            Work::Update(id) => self
                .selected
                .borrow()
                .as_ref()
                .is_some_and(|item| item.id == *id),
            _ => false,
        };
        let review = detail_review.then(|| self.detail_generation.get());
        let task = self.ctx.spawn(work.run(profile), move |result| {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                if let Some(generation) = review {
                    if this.detail_generation.get() != generation {
                        return;
                    }
                    this.pending_review.take();
                }
                this.finished(&ui, result);
            }
        });
        if review.is_some() {
            self.pending_review.replace(Some(task));
        }
    }

    fn finished(&self, ui: &AppWindow, result: Result<Done, ExtensionError>) {
        let data = ui.global::<ExtensionsData>();

        data.set_busy(false);

        match result {
            Ok(Done::Refreshed(snapshot)) => {
                let failed = !snapshot.failures.is_empty();
                let message = match snapshot.failures.as_slice() {
                    [] => String::new(),
                    [failure] => format!("{} couldn’t be checked", failure.name),
                    failures => format!("{} repositories couldn’t be checked", failures.len()),
                };

                for failure in &snapshot.failures {
                    tracing::warn!(error = %failure.error, "repository couldn’t be checked");
                }

                self.snapshot.replace(snapshot);
                data.set_failed(failed);
                data.set_message(message.into());
                self.render(ui);
                self.render_detail(ui);
            }
            Ok(Done::Consent(consent)) => self.present_consent(ui, consent),
            Ok(Done::Changed | Done::Saved) => {
                self.sync_snapshot();
                self.load_settings();
            }
            Ok(Done::Approved(operation)) => {
                if operation == ExtensionChange::Install
                    && let Some(choice) = self.selected.borrow_mut().as_mut()
                {
                    choice.installed = true;
                }

                self.hide_modal();
                self.sync_snapshot();
                self.load_settings();
                self.next_update();
            }
            Ok(Done::Uninstalled) => {
                self.hide_modal();
                self.close_detail();
                self.sync_snapshot();
            }
            Ok(Done::RepositoryAdded) => {
                self.hide_modal();
                data.set_tab(1);
                data.set_scroll(0.0);
                self.sync_snapshot();
            }
            Ok(Done::RepositoryRemoved) => self.sync_snapshot(),
            Err(error) => {
                let message = crate::text::explain(&error);

                match data.get_modal().as_str() {
                    "consent" => {
                        self.hide_modal();
                        self.show_error(ui, &message);
                    }
                    "" => self.show_error(ui, &message),
                    _ => data.set_modal_notice(message.into()),
                }

                self.updates.borrow_mut().clear();
            }
        }
    }

    fn show_error(&self, ui: &AppWindow, message: &str) {
        let data = ui.global::<ExtensionsData>();

        if data.get_detail_open() {
            data.set_detail_notice(message.into());
        } else {
            data.set_failed(true);
            data.set_message(message.into());
        }
    }

    fn sync_snapshot(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        match self.profile.snapshot() {
            Ok(snapshot) => {
                self.snapshot.replace(snapshot);
                self.render(&ui);
                self.render_detail(&ui);
            }
            Err(error) => self.show_error(&ui, &crate::text::explain(&error)),
        }
    }
}

impl Drop for ExtensionsController {
    fn drop(&mut self) {
        if let Some(task) = self.pending_review.take() {
            task.abort();
        }
    }
}

impl Controller for ExtensionsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, selected: Focus) -> bool {
        let item = focus::item_value(selected);

        match selected.row.0 {
            1 => self.set_filter(Some(item), None, None),
            2 => match item {
                0 => return true,
                1 => self.update_all(),
                2 => self.open_repositories(),
                3 => self.run(Work::Refresh),
                4 => self.install_folder(),
                _ => return false,
            },
            3 => self.open_detail(item, false),
            _ => return false,
        }

        true
    }

    fn field(&self, selected: Focus) -> bool {
        selected.section == self.focus.borrow().content()
            && selected.row.0 == 2
            && selected.item.0 == 0
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<ExtensionsData>();

        if data.get_modal().is_empty() && !data.get_detail_open() {
            return None;
        }

        match pressed.routed().intent {
            Some(Intent::Back | Intent::Dismiss) => Some(self.back()),
            _ => Some(false),
        }
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<ExtensionsData>();

        if !data.get_modal().is_empty() {
            self.close_modal();
        } else if data.get_detail_open() {
            self.close_detail();
        } else {
            return false;
        }

        true
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<ExtensionsData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<ExtensionsData>().set_scroll(saved.scroll);
        }
    }
}

fn update_badge(ui: &AppWindow, count: usize) {
    ui.global::<ExtensionsData>()
        .set_update_count(i32::try_from(count).unwrap_or(i32::MAX));
}

fn group(item: &InstalledExtension) -> usize {
    if item.update.as_ref().is_some_and(|update| {
        !akaru_app::extensions::PermissionDiff::between(
            &item.entry.permissions,
            &update.permissions,
        )
        .is_empty()
    }) {
        return 0;
    }
    if item.broken {
        return 1;
    }
    if !item.enabled {
        return 2;
    }

    match item.entry.kind.as_str() {
        "plugin" => 3,
        "catalog-source" => 4,
        "anime-torrent-provider" => 5,
        "manga-provider" => 6,
        "onlinestream-provider" => 7,
        "metadata-provider" => 8,
        "tracker" => 9,
        "release-feed" => 10,
        "palette" => 11,
        "novel-provider" => 12,
        _ => 13,
    }
}

fn kind_index(kind: &str) -> i32 {
    KINDS
        .iter()
        .position(|(id, _)| *id == kind)
        .map_or(KINDS.len() as i32, |index| index as i32 + 1)
}

fn kind_label(kind: &str) -> &str {
    KINDS
        .iter()
        .find(|(id, _)| *id == kind)
        .map_or("Other", |(_, label)| label)
}

fn matches_filter(entry: &MarketplaceExtension, kind: i32, search: &str) -> bool {
    (kind == 0 || kind_index(&entry.kind) == kind)
        && (search.is_empty()
            || [
                entry.name.as_str(),
                entry.description.as_str(),
                kind_label(&entry.kind),
            ]
            .into_iter()
            .chain(
                entry
                    .authors
                    .iter()
                    .chain(&entry.languages)
                    .map(String::as_str),
            )
            .any(|value| value.to_lowercase().contains(search)))
}

fn card_status(
    entry: &MarketplaceExtension,
    installed: Option<&InstalledExtension>,
) -> (&'static str, bool) {
    if let Some(item) = installed {
        if item.broken {
            return ("Not working", true);
        }
        if item.update.is_some() {
            return ("Update available", false);
        }
        if item.repository_removed {
            return ("No more updates", false);
        }
        if !item.enabled {
            return ("Off", false);
        }
        return ("On", false);
    }

    match entry.compatibility.as_str() {
        "requires-browser" => ("Doesn’t work here", true),
        "unsupported" => ("Doesn’t work here", true),
        _ if !entry.available => ("Not available", true),
        "native" => ("Works fully", false),
        "compatible" => ("Works", false),
        "partial" => ("Works partly", false),
        _ => ("Not tested", false),
    }
}

fn trust(trust: ExtensionTrust) -> &'static str {
    match trust {
        ExtensionTrust::Bundled => "Comes with Akaru",
        ExtensionTrust::TrustedRepository => "Trusted",
        ExtensionTrust::Unverified => "Not verified",
    }
}

fn permission_notes(entry: &MarketplaceExtension) -> Vec<ExtensionNote> {
    let mut notes = Vec::new();

    if entry.public_network {
        notes.push(note("Connect to websites", false));
    }

    if !entry.permissions.network_domains.is_empty() {
        notes.push(note(
            format!(
                "Websites it uses · {}",
                entry.permissions.network_domains.join(", ")
            ),
            false,
        ));
    }

    if !entry.network_reason.is_empty() {
        notes.push(note(&entry.network_reason, false));
    }

    notes.extend(entry.permissions.declared.iter().map(|scope| {
        let label = permission_label(scope);

        if sensitive(scope) {
            note(format!("Sensitive · {label}"), true)
        } else {
            note(label, false)
        }
    }));

    if notes.is_empty() {
        notes.push(note("Asks for no permissions", false));
    }

    notes
}

fn consent_notes(consent: &ExtensionConsent) -> Vec<ExtensionNote> {
    let mut notes = Vec::new();
    let entry = consent.entry();

    if entry.trust == ExtensionTrust::Unverified {
        notes.push(note(
            "Nobody has checked who made this extension. Install it only if you trust the source.",
            true,
        ));
    }

    if consent.operation() == ExtensionChange::Update {
        let diff = consent.permission_diff();

        if diff.is_empty() {
            notes.push(note("The permissions stay the same", false));
        }

        for domain in &diff.added_domains {
            notes.push(note(format!("New website · {domain}"), false));
        }
        for scope in &diff.added_scopes {
            let label = permission_label(scope);

            notes.push(if sensitive(scope) {
                note(format!("New sensitive permission · {label}"), true)
            } else {
                note(format!("New permission · {label}"), false)
            });
        }
        for domain in &diff.removed_domains {
            notes.push(note(format!("No longer uses · {domain}"), false));
        }
        for scope in &diff.removed_scopes {
            notes.push(note(
                format!("No longer needs · {}", permission_label(scope)),
                false,
            ));
        }

        notes.push(note("This version can", false));
    }

    notes.extend(permission_notes(entry));
    notes
}

fn sensitive(scope: &str) -> bool {
    matches!(
        scope,
        "anilist-token"
            | "system"
            | "browser"
            | "network.local"
            | "auth"
            | "settings"
            | "extensions"
    )
}

fn permission_label(scope: &str) -> &str {
    match scope {
        "storage" => "Save data for this extension",
        "database" => "Use the extension database",
        "playback" | "player.control" => "Control playback",
        "debrid" => "Use your debrid account",
        "anilist" => "See and change your AniList lists",
        "anilist-token" => "Use your AniList account",
        "system" => "Use system features, such as files and programs",
        "browser" => "Control a browser",
        "network.local" => "Connect to devices on your home network",
        "auth" => "Use sign-in features",
        "settings" => "See and change Akaru’s settings",
        "extensions" => "Manage other extensions",
        "library.read" => "Read your media library",
        "library.write" => "Change your media library",
        "ui.surfaces" => "Add things to Akaru’s pages",
        "notification" => "Send notifications",
        "torrent-client" => "Use your torrent app",
        "cron" => "Work in the background",
        "custom-client" => "Use its own way to connect",
        _ => scope,
    }
}

fn preference_row(preference: ExtensionPreference) -> ExtensionPreferenceData {
    let field = preference.field;
    let value = preference.value.unwrap_or_default();

    let selected = field
        .options
        .iter()
        .position(|option| option.value == value)
        .map_or(-1, |index| index as i32);
    let kind = match field.kind {
        ConfigKind::Text => 0,
        ConfigKind::Switch => 1,
        ConfigKind::Select => 2,
        ConfigKind::Secret => 3,
        ConfigKind::Number => 4,
        ConfigKind::Url => 5,
    };

    ExtensionPreferenceData {
        key: field.key.as_str().into(),
        label: if field.label.is_empty() {
            field.key.into()
        } else {
            field.label.into()
        },
        value: value.into(),
        kind,
        options: model(
            field
                .options
                .iter()
                .map(|option| option.label.as_str().into())
                .collect(),
        ),
        option_values: model(
            field
                .options
                .into_iter()
                .map(|option| option.value.into())
                .collect(),
        ),
        selected,
        has_secret: preference.has_secret,
    }
}

fn provider_summary(settings: &ExtensionProviderSettings) -> String {
    let mut labels = Vec::new();

    match settings {
        ExtensionProviderSettings::AnimeTorrentProvider(settings) => {
            if settings.can_smart_search {
                labels.push("Smart search");
            }
            if settings.supports_adult {
                labels.push("Adult results");
            }
        }
        ExtensionProviderSettings::OnlinestreamProvider(settings) => {
            if settings.supports_dub {
                labels.push("Dubbed episodes");
            }
            if !settings.episode_servers.is_empty() {
                labels.push("Several servers for each episode");
            }
        }
        ExtensionProviderSettings::MangaProvider(settings) => {
            if settings.supports_multi_scanlator {
                labels.push("Several scanlators");
            }
            if settings.supports_multi_language {
                labels.push("Several languages");
            }
        }
        ExtensionProviderSettings::CatalogSource(settings) => {
            if settings.supports_anime {
                labels.push("Anime catalogs");
            }
            if settings.supports_manga {
                labels.push("Manga catalogs");
            }
        }
    }

    if labels.is_empty() {
        "No extra features".to_owned()
    } else {
        labels.join(" · ")
    }
}

fn decode_icon(bytes: Vec<u8>) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();

    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);

    let image = reader.decode().ok()?.thumbnail(96, 96).into_rgba8();

    Some(SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        image.width(),
        image.height(),
    ))
}

fn note(text: impl Into<SharedString>, warning: bool) -> ExtensionNote {
    ExtensionNote {
        text: text.into(),
        warning,
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}
