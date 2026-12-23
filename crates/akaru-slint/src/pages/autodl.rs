use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    rc::Rc,
};

use akaru_app::{
    AniListId, AutoDownloaderTab, DomainEvent, SettingsTab, Timestamp, TitleKey,
    autodl::{
        AutoDownloadError, AutoDownloadEvent, AutoDownloadEventKind, AutoDownloadSnapshot,
        Condition, ConditionMode, Decision, EpisodeSelection, Filters, ProfileCondition, QueueItem,
        QueueState, Rule, ScoringProfile, Settings, Target, TitleComparison,
    },
};
use akaru_focus::Focus;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use tokio::sync::{
    broadcast::{self, error::RecvError},
    watch,
};

use crate::{
    AppWindow, AutoDownloaderData, AutoField, AutoListRow, AutoRuleRow, Ids,
    artwork::Kind,
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller},
};

const TABS: [AutoDownloaderTab; 4] = [
    AutoDownloaderTab::Rules,
    AutoDownloaderTab::Profiles,
    AutoDownloaderTab::Queue,
    AutoDownloaderTab::Settings,
];
const EPISODES: [&str; 6] = [
    "All episodes and batches",
    "Next missing episode",
    "One episode",
    "Episode range",
    "Batches only",
    "Movie",
];
const COMPARISON: [&str; 2] = ["Likely match", "Contains the title"];
const YES_NO: [&str; 2] = ["On", "Off"];
pub(super) const TARGETS: [&str; 4] = ["Built-in", "qBittorrent", "Transmission", "Debrid"];
const ROOT_DEFAULT: &str = "First folder in the library";
const PROFILE_DEFAULT: &str = "No scoring profile";
const MODES: [&str; 3] = ["Adds points", "Required", "Blocked"];
const CONDITIONS: [&str; 8] = [
    "Release group",
    "Resolution",
    "Word in the name",
    "Seeders",
    "Minimum size (MB)",
    "Maximum size (MB)",
    "Provider",
    "Batch",
];

pub struct AutoDownloaderController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    snapshot: RefCell<Option<AutoDownloadSnapshot>>,
    draft: RefCell<HashMap<String, String>>,
    editor: Cell<u64>,
    conditions: Cell<usize>,
    listener: RefCell<Option<slint::JoinHandle<()>>>,
}

impl AutoDownloaderController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        tab: AutoDownloaderTab,
        title: Option<(TitleKey, String, Option<String>)>,
    ) -> Rc<Self> {
        let section = focus::section(ui.global::<Ids>().get_auto_downloader());
        let focus = PageFocus::roaming(ui, section, Exit::ToRail);

        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(focus),
            snapshot: RefCell::new(None),
            draft: RefCell::new(HashMap::new()),
            editor: Cell::new(0),
            conditions: Cell::new(0),
            listener: RefCell::new(None),
        });
        let data = ui.global::<AutoDownloaderData>();

        data.set_tab(
            TABS.iter()
                .position(|choice| *choice == tab)
                .unwrap_or_default() as i32,
        );
        data.set_busy(false);
        data.set_notice("".into());
        data.set_editor(0);
        data.set_simulation_summary("".into());
        controller.refresh(ui, true);
        controller.bind(ui);

        if let Some((key, name, cover)) = title {
            let rule = controller
                .snapshot
                .borrow()
                .as_ref()
                .and_then(|snapshot| {
                    snapshot
                        .configuration
                        .rules
                        .iter()
                        .find(|rule| rule.title == key)
                        .cloned()
                })
                .unwrap_or_else(|| Rule {
                    title: key,
                    name,
                    cover,
                    ..new_rule()
                });

            controller.rule_editor(ui, rule);
        }

        controller
    }

    fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<AutoDownloaderData>();
        let weak = Rc::downgrade(self);

        data.on_select_tab(move |tab| {
            if let Some(controller) = weak.upgrade()
                && let Some(tab) = TABS.get(tab as usize)
            {
                controller.ctx.open(Page::AutoDownloader(*tab));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_field(move |id, value| {
            if let Some(controller) = weak.upgrade() {
                controller
                    .draft
                    .borrow_mut()
                    .insert(id.to_string(), value.to_string());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_action(move |action, id| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                controller.dispatch(&ui, action.as_str(), id.as_str());
            }
        });

        let weak = Rc::downgrade(self);
        let mut events = self.ctx.app.subscribe_auto_downloads();

        let listener = slint::spawn_local(async move {
            loop {
                match events.recv().await {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }

                let Some(controller) = weak.upgrade() else {
                    break;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    break;
                };

                controller.refresh(&ui, false);
            }
        });

        *self.listener.borrow_mut() = listener.ok();
    }

    fn refresh(&self, ui: &AppWindow, reset_settings: bool) {
        let data = ui.global::<AutoDownloaderData>();

        match self.ctx.app.auto_download_snapshot() {
            Ok(snapshot) => {
                let artwork = &self.ctx.cards.artwork;

                data.set_available(snapshot.available());
                data.set_pending(snapshot.pending().try_into().unwrap_or(i32::MAX));
                data.set_rules(model(snapshot.configuration.rules.iter().map(|rule| {
                    let cover = rule
                        .cover
                        .as_ref()
                        .map(|url| artwork.image(url, Kind::Cover))
                        .unwrap_or_default();

                    rule_row(rule, cover)
                })));
                data.set_profiles(model(
                    snapshot.configuration.profiles.iter().map(profile_row),
                ));
                data.set_queue(model(snapshot.queue.iter().map(queue_row)));
                data.set_feeds(model(snapshot.settings.feeds.iter().map(|feed| {
                    AutoListRow {
                        id: feed.id.to_string().into(),
                        title: feed.name.clone().into(),
                        detail: feed.provider().into(),
                        state: "RSS feed".into(),
                        ..Default::default()
                    }
                })));
                data.set_providers(
                    snapshot
                        .providers
                        .iter()
                        .map(|(id, name)| format!("{name} ({id})"))
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                        .into(),
                );

                if reset_settings {
                    let fields = settings_fields(&snapshot);
                    let feed = feed_fields();

                    self.set_fields(fields.iter().chain(&feed));
                    data.set_settings(model(fields));
                    data.set_feed_form(model(feed));
                }

                *self.snapshot.borrow_mut() = Some(snapshot);
            }
            Err(error) => {
                data.set_notice(crate::text::explain(&error).into());
            }
        }
    }

    fn dispatch(self: &Rc<Self>, ui: &AppWindow, action: &str, id: &str) {
        let data = ui.global::<AutoDownloaderData>();
        let id = id.parse::<u64>().unwrap_or_default();
        let app = self.ctx.app.clone();
        let Some(owner) = app.active_profile().map(|profile| profile.id) else {
            return;
        };
        let snapshot = self.snapshot.borrow();

        match action {
            "edit-rule" | "toggle-rule" => {
                let mut rule = snapshot
                    .as_ref()
                    .and_then(|snapshot| {
                        snapshot
                            .configuration
                            .rules
                            .iter()
                            .find(|rule| rule.id == id)
                    })
                    .cloned()
                    .unwrap_or_else(new_rule);

                drop(snapshot);

                if action == "edit-rule" {
                    self.rule_editor(ui, rule);
                } else {
                    rule.enabled = !rule.enabled;

                    self.work(
                        ui,
                        async move { app.save_auto_download_rule(owner, rule).await.map(|_| ()) },
                        false,
                    );
                }
            }
            "edit-profile" => {
                let profile = snapshot
                    .as_ref()
                    .and_then(|snapshot| {
                        snapshot
                            .configuration
                            .profiles
                            .iter()
                            .find(|profile| profile.id == id)
                    })
                    .cloned()
                    .unwrap_or_default();

                self.profile_editor(ui, profile);
            }
            "add-condition" | "remove-condition" => {
                let mut conditions = match self.profile_conditions() {
                    Ok(conditions) => conditions,
                    Err(error) => return data.set_notice(crate::text::explain(&error).into()),
                };

                if action == "add-condition" {
                    conditions.push(ProfileCondition {
                        condition: Condition::Resolution(1080),
                        mode: ConditionMode::Score,
                        points: 10,
                    });
                } else if (id as usize) < conditions.len() {
                    conditions.remove(id as usize);
                }

                self.render_conditions(ui, &conditions);
            }
            "close-editor" => self.close(ui),
            "delete-editor" => {
                let id = self.editor.get();
                let rule = data.get_editor() == 1;

                self.work(
                    ui,
                    async move {
                        if rule {
                            app.delete_auto_download_rule(owner, id).await
                        } else {
                            app.delete_auto_download_profile(owner, id).await
                        }
                    },
                    true,
                );
            }
            "simulate" | "save-editor" if data.get_editor() == 1 => {
                let Some(snapshot) = snapshot.as_ref() else {
                    return;
                };
                let rule = match self.read_rule(snapshot) {
                    Ok(rule) => rule,
                    Err(error) => return data.set_notice(crate::text::explain(&error).into()),
                };

                if action == "simulate" {
                    self.simulate(ui, rule);
                } else {
                    self.work(
                        ui,
                        async move { app.save_auto_download_rule(owner, rule).await.map(|_| ()) },
                        true,
                    );
                }
            }
            "save-editor" => {
                let result = self.read_profile();

                match result {
                    Ok(profile) => self.work(
                        ui,
                        async move {
                            app.save_auto_download_profile(owner, profile)
                                .await
                                .map(|_| ())
                        },
                        true,
                    ),
                    Err(error) => data.set_notice(crate::text::explain(&error).into()),
                }
            }
            "check-now" => self.work(
                ui,
                async move { app.run_auto_downloader_now().await },
                false,
            ),
            "retry" => self.work(
                ui,
                async move { app.retry_auto_download(owner, id).await },
                false,
            ),
            "open-title" => {
                if let Some(item) = snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.queue.iter().find(|item| item.id == id))
                {
                    self.ctx.open(Page::Title(item.hint.title.clone()));
                }
            }
            "save-settings" => {
                let Some(snapshot) = snapshot.as_ref() else {
                    return;
                };
                let choice = self.value("root");

                let settings = Settings {
                    enabled: self.value("polling") == "On",
                    target: target(&self.value("target")),
                    library_root: snapshot
                        .library_folders
                        .iter()
                        .find(|(_, path)| *path == choice)
                        .map(|(id, _)| id.clone()),
                    client_directory: self.value("client-directory"),
                    feeds: Vec::new(),
                };

                self.work(
                    ui,
                    async move { app.set_auto_download_settings(owner, settings).await },
                    false,
                );
            }
            "add-feed" => {
                let name = self.value("feed-name");
                let url = self.value("feed-url");

                self.work(
                    ui,
                    async move {
                        app.save_auto_download_feed(owner, name, url)
                            .await
                            .map(|_| ())
                    },
                    false,
                );
            }
            "delete-feed" => self.work(
                ui,
                async move { app.delete_auto_download_feed(owner, id).await },
                false,
            ),
            "streaming-settings" => self.ctx.open(Page::Settings(SettingsTab::TorrentClient)),
            "library-settings" => self.ctx.open(Page::Settings(SettingsTab::LocalLibrary)),
            _ => {}
        }
    }

    fn work(
        self: &Rc<Self>,
        ui: &AppWindow,
        work: impl Future<Output = Result<(), AutoDownloadError>> + Send + 'static,
        close: bool,
    ) {
        let weak = Rc::downgrade(self);
        let data = ui.global::<AutoDownloaderData>();

        if data.get_busy() {
            return;
        }

        data.set_busy(true);
        data.set_notice("".into());

        self.ctx.spawn(work, move |result| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            let Some(ui) = controller.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<AutoDownloaderData>();

            data.set_busy(false);

            match result {
                Ok(()) => {
                    if close {
                        controller.close(&ui);
                    }

                    controller.refresh(&ui, data.get_tab() == 3);
                }
                Err(error) => data.set_notice(crate::text::explain(&error).into()),
            }
        });
    }

    fn simulate(self: &Rc<Self>, ui: &AppWindow, rule: Rule) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let data = ui.global::<AutoDownloaderData>();

        data.set_busy(true);
        data.set_simulation_summary("".into());
        data.set_notice("".into());

        self.ctx.spawn(
            async move { app.simulate_auto_download_rule(&rule).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<AutoDownloaderData>();

                data.set_busy(false);

                match result {
                    Ok(results) => show_simulation(&data, &results),
                    Err(error) => data.set_notice(crate::text::explain(&error).into()),
                }
            },
        );
    }

    fn rule_editor(&self, ui: &AppWindow, rule: Rule) {
        let data = ui.global::<AutoDownloaderData>();
        let snapshot = self.snapshot.borrow();
        let profiles = snapshot
            .as_ref()
            .map_or(&[] as &[ScoringProfile], |snapshot| {
                &snapshot.configuration.profiles
            });
        let fields = rule_fields(&rule, profiles);

        self.set_fields(fields.iter().flatten());
        self.draft
            .borrow_mut()
            .insert("cover".to_owned(), rule.cover.clone().unwrap_or_default());
        self.editor.set(rule.id);
        data.set_identity(model(fields[0].clone()));
        data.set_episodes(model(fields[1].clone()));
        data.set_filters(model(fields[2].clone()));
        data.set_sources(model(fields[3].clone()));
        data.set_editor_title(if rule.id == 0 {
            "New rule".into()
        } else {
            format!("Edit {}", rule.name).into()
        });
        data.set_editing_existing(rule.id != 0);
        data.set_editor(1);
        data.set_notice("".into());
        data.set_simulation_summary("".into());
    }

    fn profile_editor(&self, ui: &AppWindow, profile: ScoringProfile) {
        let data = ui.global::<AutoDownloaderData>();
        let fields = scoring_fields(&profile);

        self.set_fields(&fields);
        self.editor.set(profile.id);
        self.render_conditions(ui, &profile.conditions);
        data.set_scoring(model(fields));
        data.set_editor_title(if profile.id == 0 {
            "New scoring profile".into()
        } else {
            format!("Edit {}", profile.name).into()
        });
        data.set_editing_existing(profile.id != 0);
        data.set_editor(2);
        data.set_notice("".into());
        data.set_simulation_summary("".into());
    }

    fn render_conditions(&self, ui: &AppWindow, conditions: &[ProfileCondition]) {
        let data = ui.global::<AutoDownloaderData>();
        let fields = condition_fields(conditions);

        self.set_fields(&fields);
        self.conditions.set(conditions.len());
        data.set_conditions(model(fields));
        data.set_condition_count(conditions.len().try_into().unwrap_or(i32::MAX));
    }

    fn set_fields<'a>(&self, fields: impl IntoIterator<Item = &'a AutoField>) {
        self.draft.borrow_mut().extend(
            fields
                .into_iter()
                .map(|field| (field.id.to_string(), field.value.to_string())),
        );
    }

    fn value(&self, id: &str) -> String {
        self.draft.borrow().get(id).cloned().unwrap_or_default()
    }

    fn read_rule(&self, snapshot: &AutoDownloadSnapshot) -> Result<Rule, DraftError> {
        let id: u32 = number(&self.value("anilist"), "AniList ID")?
            .filter(|id| *id != 0)
            .ok_or(DraftError::Field("AniList ID"))?;
        let title = TitleKey::AniList(AniListId::new(id));
        let episode = self.value("episodes");
        let value = self.value("episode-number");

        let episodes = match episode.as_str() {
            "Next missing episode" => EpisodeSelection::Next,
            "One episode" => EpisodeSelection::Exact(
                number(&value, "Episode number")?.ok_or(DraftError::Field("Episode number"))?,
            ),
            "Episode range" => {
                let (first, last) = value
                    .split_once('-')
                    .ok_or(DraftError::Field("Episode range"))?;
                let first =
                    number(first, "Episode range")?.ok_or(DraftError::Field("Episode range"))?;
                let last =
                    number(last, "Episode range")?.ok_or(DraftError::Field("Episode range"))?;

                EpisodeSelection::Range { first, last }
            }
            "Movie" => EpisodeSelection::Movie,
            "Batches only" => EpisodeSelection::Batches,
            _ => EpisodeSelection::Any,
        };
        let selected = self.value("profile");
        let profiles = &snapshot.configuration.profiles;
        let cover = snapshot
            .configuration
            .rules
            .iter()
            .find(|rule| rule.id == self.editor.get() && rule.title == title)
            .and_then(|rule| rule.cover.clone())
            .or_else(|| {
                self.ctx
                    .app
                    .title(&title)
                    .and_then(|view| view.card.artwork.poster)
            })
            .or_else(|| (!self.value("cover").is_empty()).then(|| self.value("cover")));

        Ok(Rule {
            id: self.editor.get(),
            title,
            name: self.value("name").trim().to_owned(),
            cover,
            aliases: list(&self.value("aliases")),
            comparison: if self.value("comparison") == "Contains the title" {
                TitleComparison::Contains
            } else {
                TitleComparison::Likely
            },
            episodes,
            offset: number(&self.value("offset"), "Offset")?.unwrap_or_default(),
            filters: Filters {
                groups: list(&self.value("groups")),
                resolutions: list(&self.value("resolutions"))
                    .iter()
                    .map(|value| {
                        number(value.trim_end_matches('p'), "Resolutions")?
                            .ok_or(DraftError::Field("Resolutions"))
                    })
                    .collect::<Result<_, _>>()?,
                terms: list(&self.value("terms")),
                excluded_terms: list(&self.value("excluded")),
                min_seeders: number(&self.value("seeders"), "Fewest seeders")?,
                min_bytes: megabytes(&self.value("min-size"), "Smallest size in bytes")?,
                max_bytes: megabytes(&self.value("max-size"), "Largest size in bytes")?,
            },
            providers: list(&self.value("providers")),
            profile: profiles
                .iter()
                .find(|profile| profile_choice(profile) == selected)
                .map(|profile| profile.id),
            enabled: self.value("rule-enabled") == "On",
        })
    }

    fn read_profile(&self) -> Result<ScoringProfile, DraftError> {
        Ok(ScoringProfile {
            id: self.editor.get(),
            name: self.value("profile-name"),
            minimum_score: number(&self.value("minimum-score"), "Lowest score")?
                .unwrap_or_default(),
            delay_minutes: number(&self.value("delay"), "Delay in minutes")?.unwrap_or_default(),
            conditions: self.profile_conditions()?,
        })
    }

    fn profile_conditions(&self) -> Result<Vec<ProfileCondition>, DraftError> {
        (0..self.conditions.get())
            .map(|index| {
                let kind = self.value(&format!("condition-kind-{index}"));
                let value = self.value(&format!("condition-value-{index}"));
                let mode = match self.value(&format!("condition-mode-{index}")).as_str() {
                    "Required" => ConditionMode::Required,
                    "Blocked" => ConditionMode::Blocking,
                    _ => ConditionMode::Score,
                };

                let condition = match kind.as_str() {
                    "Resolution" => Condition::Resolution(
                        number(&value, "Resolution")?.ok_or(DraftError::Field("Resolution"))?,
                    ),
                    "Seeders" => Condition::Seeders(
                        number(&value, "Seeders")?.ok_or(DraftError::Field("Seeders"))?,
                    ),
                    "Minimum size (MB)" => Condition::MinBytes(
                        megabytes(&value, "Smallest size in bytes")?
                            .ok_or(DraftError::Field("Smallest size in bytes"))?,
                    ),
                    "Maximum size (MB)" => Condition::MaxBytes(
                        megabytes(&value, "Largest size in bytes")?
                            .ok_or(DraftError::Field("Largest size in bytes"))?,
                    ),
                    "Word in the name" if !value.is_empty() => Condition::Term(value),
                    "Release group" if !value.is_empty() => Condition::Group(value),
                    "Provider" if !value.is_empty() => Condition::Provider(value),
                    "Batch" => Condition::Batch,
                    _ => return Err(DraftError::Field("Condition value")),
                };

                Ok(ProfileCondition {
                    condition,
                    mode,
                    points: number(&self.value(&format!("condition-points-{index}")), "Points")?
                        .unwrap_or_default(),
                })
            })
            .collect()
    }

    fn close(&self, ui: &AppWindow) {
        let data = ui.global::<AutoDownloaderData>();

        data.set_editor(0);
        data.set_simulation_summary("".into());
        data.set_notice("".into());
    }
}

impl Controller for AutoDownloaderController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn current_page(&self, ui: &AppWindow) -> Option<Page> {
        TABS.get(ui.global::<AutoDownloaderData>().get_tab() as usize)
            .copied()
            .map(Page::AutoDownloader)
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };

        if ui.global::<AutoDownloaderData>().get_editor() == 0 {
            return false;
        }

        self.close(&ui);

        true
    }

    fn leave(&self) {
        if let Some(listener) = self.listener.borrow_mut().take() {
            listener.abort();
        }
    }
}

enum DownloaderNews {
    Event(AutoDownloadEvent),
    Refresh,
    Closed,
}

struct DownloaderFeed {
    events: broadcast::Receiver<AutoDownloadEvent>,
    domain: broadcast::Receiver<DomainEvent>,
    extensions: watch::Receiver<u64>,
}

impl DownloaderFeed {
    fn new(app: &akaru_app::App) -> Self {
        Self {
            events: app.subscribe_auto_downloads(),
            domain: app.subscribe_events(),
            extensions: app.subscribe_extension_changes(),
        }
    }

    async fn next(&mut self) -> DownloaderNews {
        loop {
            tokio::select! {
                event = self.events.recv() => return match event {
                    Ok(event) => DownloaderNews::Event(event),
                    Err(RecvError::Lagged(_)) => DownloaderNews::Refresh,
                    Err(RecvError::Closed) => DownloaderNews::Closed,
                },
                event = self.domain.recv() => match event {
                    Ok(
                        DomainEvent::ProfileSwitched { .. } | DomainEvent::ProfileDeleted { .. },
                    )
                    | Err(RecvError::Lagged(_)) => return DownloaderNews::Refresh,
                    Ok(_) => {}
                    Err(RecvError::Closed) => return DownloaderNews::Closed,
                },
                changed = self.extensions.changed() => return match changed {
                    Ok(()) => DownloaderNews::Refresh,
                    Err(_) => DownloaderNews::Closed,
                },
            }
        }
    }
}

pub fn bind_auto_downloads(ctx: &Rc<Context>, ui: &AppWindow) {
    let refresh = |ctx: &Context, ui: &AppWindow| {
        let data = ui.global::<AutoDownloaderData>();
        let snapshot = ctx.app.auto_download_snapshot().ok();

        data.set_available(
            snapshot
                .as_ref()
                .is_some_and(AutoDownloadSnapshot::available),
        );
        data.set_pending(snapshot.as_ref().map_or(0, |snapshot| {
            snapshot.pending().try_into().unwrap_or(i32::MAX)
        }));
    };
    let weak = Rc::downgrade(ctx);
    let mut feed = DownloaderFeed::new(&ctx.app);

    let _listener = slint::spawn_local(async move {
        loop {
            let news = feed.next().await;
            let Some(ctx) = weak.upgrade() else { break };
            let Some(ui) = ctx.ui.upgrade() else { break };

            let event = match news {
                DownloaderNews::Event(event) => event,
                DownloaderNews::Refresh => {
                    refresh(&ctx, &ui);
                    continue;
                }
                DownloaderNews::Closed => break,
            };

            if ctx
                .app
                .active_profile()
                .is_none_or(|profile| profile.id != event.profile)
            {
                continue;
            }

            refresh(&ctx, &ui);

            let (message, tone) = match event.kind {
                AutoDownloadEventKind::Queued => (
                    format!("Waiting to download · {}", event.name),
                    crate::NoticeTone::Info,
                ),
                AutoDownloadEventKind::Started => (
                    format!("Downloading · {}", event.name),
                    crate::NoticeTone::Info,
                ),
                AutoDownloadEventKind::Finished => (
                    format!("Downloaded · {}", event.name),
                    crate::NoticeTone::Success,
                ),
                AutoDownloadEventKind::Failed(error) => (
                    format!("{} · {error}", event.name),
                    crate::NoticeTone::Error,
                ),
                AutoDownloadEventKind::Changed => continue,
            };

            ctx.notices.push(&message, event.title, tone);
        }
    });

    refresh(ctx, ui);
}

#[derive(Debug, thiserror::Error)]
enum DraftError {
    #[error("check what you typed for “{0}”")]
    Field(&'static str),
}

fn number<T: std::str::FromStr>(value: &str, field: &'static str) -> Result<Option<T>, DraftError> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(None);
    }

    value
        .parse()
        .map(Some)
        .map_err(|_| DraftError::Field(field))
}

const MEGABYTE: u64 = 1_000_000;

fn megabytes(value: &str, field: &'static str) -> Result<Option<u64>, DraftError> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(None);
    }

    let (whole, part) = value.split_once(['.', ',']).unwrap_or((value, "0"));
    let whole = number::<u64>(whole, field)?.ok_or(DraftError::Field(field))?;

    if part.len() > 6 || !part.bytes().all(|digit| digit.is_ascii_digit()) {
        return Err(DraftError::Field(field));
    }

    let part = number::<u64>(&format!("{part:0<6}"), field)?.unwrap_or_default();

    whole
        .checked_mul(MEGABYTE)
        .and_then(|bytes| bytes.checked_add(part))
        .map(Some)
        .ok_or(DraftError::Field(field))
}

fn megabyte_text(bytes: u64) -> String {
    let text = format!("{}.{:06}", bytes / MEGABYTE, bytes % MEGABYTE);

    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(str::to_owned)
        .collect()
}

fn new_rule() -> Rule {
    Rule {
        id: 0,
        title: TitleKey::AniList(AniListId::new(0)),
        name: String::new(),
        cover: None,
        aliases: Vec::new(),
        comparison: TitleComparison::Likely,
        episodes: EpisodeSelection::Next,
        offset: 0,
        filters: Filters::default(),
        providers: Vec::new(),
        profile: None,
        enabled: true,
    }
}

pub(crate) fn model<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<_>>()))
}

pub(crate) fn rule_row(rule: &Rule, cover: Image) -> AutoRuleRow {
    let (mode, number) = episode_fields(rule.episodes);
    let mut detail = vec![mode.to_owned()];

    detail.extend((!number.is_empty()).then_some(number));
    detail.extend((!rule.filters.groups.is_empty()).then(|| rule.filters.groups.join(", ")));
    detail.extend(
        rule.filters
            .resolutions
            .iter()
            .map(|resolution| format!("{resolution}p")),
    );

    AutoRuleRow {
        id: rule.id.to_string().into(),
        title: rule.name.clone().into(),
        detail: detail.join("  ·  ").into(),
        cover,
        enabled: rule.enabled,
    }
}

pub(crate) fn profile_row(profile: &ScoringProfile) -> AutoListRow {
    AutoListRow {
        id: profile.id.to_string().into(),
        title: profile.name.clone().into(),
        detail: format!(
            "{} · Minimum score {} · Waits {}",
            match profile.conditions.len() {
                1 => "1 condition".to_owned(),
                count => format!("{count} conditions"),
            },
            profile.minimum_score,
            crate::text::length(profile.delay_minutes.into())
        )
        .into(),
        ..Default::default()
    }
}

pub(crate) fn queue_row(item: &QueueItem) -> AutoListRow {
    let now = Timestamp::now();
    let (state, tone, retry, detail) = match item.state {
        QueueState::Queued if item.ready_at > now => (
            "Waiting for a better release",
            0,
            false,
            format!(
                "{} · {} left",
                item.release,
                crate::text::length(
                    (item.ready_at.unix_millis() - now.unix_millis())
                        .unsigned_abs()
                        .div_ceil(60_000)
                )
            ),
        ),
        QueueState::Queued => ("Queued", 0, false, item.release.clone()),
        QueueState::Preparing => ("Getting ready", 1, false, item.release.clone()),
        QueueState::Running(_) => ("Downloading", 1, false, item.release.clone()),
        QueueState::Finished => ("Finished", 2, false, item.release.clone()),
        QueueState::Failed { reason, .. } => {
            ("Failed", 3, true, format!("{} · {reason}", item.release))
        }
    };

    AutoListRow {
        id: item.id.to_string().into(),
        title: item.title.clone().into(),
        detail: detail.into(),
        state: state.into(),
        tone,
        retry,
    }
}

pub(crate) fn show_simulation(data: &AutoDownloaderData, results: &[Decision]) {
    data.set_simulation_summary(match results.len() {
        0 => "No release matches".into(),
        1 => "1 release matches".into(),
        count => format!("{count} releases match").into(),
    });
    data.set_simulation(model(results.iter().take(6).map(|decision| {
        AutoListRow {
            title: decision.release.name.clone().into(),
            detail: format!(
                "{}   ·   {}",
                decision.release.provider,
                match decision.release.seeders {
                    None => "Seeders unknown".to_owned(),
                    Some(1) => "1 seeder".to_owned(),
                    Some(count) => format!("{count} seeders"),
                }
            )
            .into(),
            state: format!("Score {}", decision.score).into(),
            tone: 1,
            ..Default::default()
        }
    })));
}

fn text(id: &str, label: &str, value: impl Into<SharedString>, hint: &str) -> AutoField {
    AutoField {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        hint: hint.into(),
        ..Default::default()
    }
}

fn choice<'a>(
    id: &str,
    label: &str,
    value: &str,
    choices: impl IntoIterator<Item = &'a str>,
) -> AutoField {
    let choices: Vec<SharedString> = choices.into_iter().map(Into::into).collect();
    let selected = choices
        .iter()
        .position(|item| item.as_str() == value)
        .unwrap_or_default();

    let value = choices.get(selected).cloned().unwrap_or_default();

    AutoField {
        id: id.into(),
        label: label.into(),
        value,
        choices: model(choices),
        selected: selected as i32,
        ..Default::default()
    }
}

fn episode_fields(episodes: EpisodeSelection) -> (&'static str, String) {
    match episodes {
        EpisodeSelection::Any => (EPISODES[0], String::new()),
        EpisodeSelection::Next => (EPISODES[1], String::new()),
        EpisodeSelection::Exact(number) => (EPISODES[2], number.to_string()),
        EpisodeSelection::Range { first, last } => (EPISODES[3], format!("{first}-{last}")),
        EpisodeSelection::Batches => (EPISODES[4], String::new()),
        EpisodeSelection::Movie => (EPISODES[5], String::new()),
    }
}

fn profile_choice(profile: &ScoringProfile) -> String {
    format!("{} · {}", profile.name, profile.id)
}

pub(crate) fn rule_fields(rule: &Rule, profiles: &[ScoringProfile]) -> [Vec<AutoField>; 4] {
    let id = match &rule.title {
        TitleKey::AniList(id) if id.get() != 0 => id.get().to_string(),
        _ => String::new(),
    };
    let (episodes, episode_number) = episode_fields(rule.episodes);
    let compare = if rule.comparison == TitleComparison::Likely {
        COMPARISON[0]
    } else {
        COMPARISON[1]
    };
    let enabled = if rule.enabled { YES_NO[0] } else { YES_NO[1] };
    let profile_choices: Vec<_> = profiles.iter().map(profile_choice).collect();
    let profile = profiles
        .iter()
        .position(|profile| Some(profile.id) == rule.profile)
        .map_or(PROFILE_DEFAULT, |index| &profile_choices[index]);
    let sizes = |value: Option<u64>| value.map(megabyte_text).unwrap_or_default();
    let resolutions = rule
        .filters
        .resolutions
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ");

    [
        vec![
            text("anilist", "AniList ID", id, "e.g. 12345"),
            text("name", "Title", rule.name.as_str(), ""),
            text(
                "aliases",
                "Other titles",
                rule.aliases.join(", "),
                "Separate with commas",
            ),
            choice("comparison", "Compare titles", compare, COMPARISON),
        ],
        vec![
            choice("episodes", "Download", episodes, EPISODES),
            text(
                "episode-number",
                "Episode number or range",
                episode_number,
                "For one episode or a range",
            ),
            text(
                "offset",
                "Episode number offset",
                rule.offset.to_string(),
                "e.g. -12",
            ),
        ],
        vec![
            text(
                "groups",
                "Release groups",
                rule.filters.groups.join(", "),
                "Any group",
            ),
            text("resolutions", "Resolutions", resolutions, "e.g. 1080, 720"),
            text(
                "terms",
                "Words that must be in the name",
                rule.filters.terms.join(", "),
                "Separate with commas",
            ),
            text(
                "excluded",
                "Words that must not be in the name",
                rule.filters.excluded_terms.join(", "),
                "Separate with commas",
            ),
            text(
                "seeders",
                "Fewest seeders",
                rule.filters
                    .min_seeders
                    .map(|seeders| seeders.to_string())
                    .unwrap_or_default(),
                "Any",
            ),
            text(
                "min-size",
                "Minimum size (MB)",
                sizes(rule.filters.min_bytes),
                "Any",
            ),
            text(
                "max-size",
                "Maximum size (MB)",
                sizes(rule.filters.max_bytes),
                "Any",
            ),
        ],
        vec![
            text(
                "providers",
                "Only these sources",
                rule.providers.join(", "),
                "All sources",
            ),
            choice(
                "profile",
                "Scoring profile",
                profile,
                std::iter::once(PROFILE_DEFAULT).chain(profile_choices.iter().map(String::as_str)),
            ),
            choice("rule-enabled", "Use this rule", enabled, YES_NO),
        ],
    ]
}

pub(crate) fn scoring_fields(profile: &ScoringProfile) -> Vec<AutoField> {
    vec![
        text("profile-name", "Name", profile.name.as_str(), ""),
        text(
            "minimum-score",
            "Lowest score",
            profile.minimum_score.to_string(),
            "0",
        ),
        text(
            "delay",
            "Delay in minutes",
            profile.delay_minutes.to_string(),
            "0",
        ),
    ]
}

pub(crate) fn condition_fields(conditions: &[ProfileCondition]) -> Vec<AutoField> {
    conditions
        .iter()
        .enumerate()
        .flat_map(|(index, condition)| {
            let mode = match condition.mode {
                ConditionMode::Score => MODES[0],
                ConditionMode::Required => MODES[1],
                ConditionMode::Blocking => MODES[2],
            };
            let (kind, value) = match &condition.condition {
                Condition::Group(value) => (CONDITIONS[0], value.clone()),
                Condition::Resolution(value) => (CONDITIONS[1], value.to_string()),
                Condition::Term(value) => (CONDITIONS[2], value.clone()),
                Condition::Seeders(value) => (CONDITIONS[3], value.to_string()),
                Condition::MinBytes(value) => (CONDITIONS[4], megabyte_text(*value)),
                Condition::MaxBytes(value) => (CONDITIONS[5], megabyte_text(*value)),
                Condition::Provider(value) => (CONDITIONS[6], value.clone()),
                Condition::Batch => (CONDITIONS[7], String::new()),
            };

            [
                choice(
                    &format!("condition-mode-{index}"),
                    &format!("Condition {}", index + 1),
                    mode,
                    MODES,
                ),
                choice(
                    &format!("condition-kind-{index}"),
                    "Match on",
                    kind,
                    CONDITIONS,
                ),
                text(
                    &format!("condition-value-{index}"),
                    "Value",
                    value,
                    "Leave empty for a batch",
                ),
                text(
                    &format!("condition-points-{index}"),
                    "Points",
                    condition.points.to_string(),
                    "0",
                ),
            ]
        })
        .collect()
}

pub(crate) fn target(label: &str) -> Target {
    match label {
        "qBittorrent" => Target::QBittorrent,
        "Transmission" => Target::Transmission,
        "Debrid" => Target::Debrid,
        _ => Target::BuiltIn,
    }
}

pub(crate) fn target_label(target: Target) -> &'static str {
    match target {
        Target::BuiltIn => TARGETS[0],
        Target::QBittorrent => TARGETS[1],
        Target::Transmission => TARGETS[2],
        Target::Debrid => TARGETS[3],
    }
}

pub(crate) fn settings_fields(snapshot: &AutoDownloadSnapshot) -> Vec<AutoField> {
    let settings = &snapshot.settings;
    let root = settings
        .library_root
        .as_ref()
        .and_then(|selected| {
            snapshot
                .library_folders
                .iter()
                .find(|(id, _)| id == selected)
                .map(|(_, path)| path.as_str())
        })
        .unwrap_or(ROOT_DEFAULT);

    vec![
        choice(
            "polling",
            "Look for new episodes automatically",
            if settings.enabled { "On" } else { "Off" },
            YES_NO,
        ),
        choice(
            "target",
            "Download with",
            target_label(settings.target),
            TARGETS,
        ),
        choice(
            "root",
            "Library folder",
            root,
            std::iter::once(ROOT_DEFAULT).chain(
                snapshot
                    .library_folders
                    .iter()
                    .map(|(_, path)| path.as_str()),
            ),
        ),
        text(
            "client-directory",
            "This folder, as your torrent app sees it",
            settings.client_directory.as_str(),
            "Same path as in Akaru",
        ),
    ]
}

pub(crate) fn feed_fields() -> Vec<AutoField> {
    vec![
        text("feed-name", "Name", "", ""),
        AutoField {
            secret: true,
            ..text("feed-url", "Feed address", "", "https://…")
        },
    ]
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn sizes_survive_the_trip_through_megabytes_to_the_byte() {
        for (bytes, text) in [
            (0, "0"),
            (700_000_000, "700"),
            (1_500_000, "1.5"),
            (734_003_201, "734.003201"),
        ] {
            assert_eq!(megabyte_text(bytes), text);
            assert_eq!(
                megabytes(text, "Smallest size in bytes").unwrap(),
                Some(bytes)
            );
        }

        assert_eq!(
            megabytes(" 1,5 ", "Smallest size in bytes").unwrap(),
            Some(1_500_000)
        );
        assert_eq!(megabytes("", "Smallest size in bytes").unwrap(), None);

        for wrong in ["-1", "1.2345678", "1.x", "large", "99999999999999999999"] {
            assert!(
                megabytes(wrong, "Smallest size in bytes").is_err(),
                "{wrong}"
            );
        }
    }
}
