pub(crate) mod badge;
pub(crate) mod live;
mod saved;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    DownloadError, DownloadFilter, DownloadItemMetadata, DownloadJob, DownloadProgress,
    DownloadState, DownloadsTab, Payload, SyncRuleRecord, VectorDiff, ViewUpdate, WaitReason,
    format_download_state,
};
use akaru_focus::Focus;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use self::saved::{Label, SavedEntry};
use crate::{
    AppWindow, DownloadQueueRow, DownloadsData, Ids, Motion, SavedDownloadCard, SyncRuleDraft,
    SyncRuleRow,
    artwork::Kind,
    bind::{bind, bind_ui},
    diff_model::{DiffModel, sync_rows},
    focus::{self, Exit, PageFocus},
    navigation::{Page, PlayRequest},
    pages::{Context, Controller},
    text,
};

async fn refresh_signals<T: Clone>(
    mut rx: tokio::sync::broadcast::Receiver<T>,
    tx: tokio::sync::mpsc::Sender<()>,
) {
    use tokio::sync::{broadcast::error::RecvError, mpsc::error::TrySendError};
    while !matches!(rx.recv().await, Err(RecvError::Closed)) {
        if let Err(TrySendError::Closed(_)) = tx.try_send(()) {
            break;
        }
    }
}

#[tokio::test]
async fn download_bursts_coalesce_and_lag_does_not_detach_listener() {
    let (events, rx) = tokio::sync::broadcast::channel(2);
    let (tx, mut signals) = tokio::sync::mpsc::channel(1);

    for _ in 0..1000 {
        events.send(()).unwrap();
    }

    let task = tokio::spawn(refresh_signals(rx, tx));

    assert_eq!(signals.recv().await, Some(()));
    assert!(signals.try_recv().is_err());

    events.send(()).unwrap();
    drop(events);
    task.await.unwrap();

    assert_eq!(signals.recv().await, Some(()));
    assert_eq!(signals.recv().await, None);
}

pub struct DownloadsController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    rules: RefCell<Vec<SyncRuleRecord>>,
    saved_entries: RefCell<BTreeMap<String, SavedEntry>>,
    queue_model: Rc<DiffModel<DownloadQueueRow>>,
    saved_model: Rc<VecModel<SavedDownloadCard>>,
    rules_model: Rc<VecModel<SyncRuleRow>>,
    leaving_timer: RefCell<Option<Timer>>,
    listener: RefCell<Option<tokio::task::AbortHandle>>,
    trip: RefCell<Option<akaru_app::trip::Plan>>,
    planning: RefCell<Option<tokio::task::AbortHandle>>,
    checking: RefCell<Option<tokio::task::AbortHandle>>,
    check_generation: std::cell::Cell<u64>,
}

impl DownloadsController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, tab: DownloadsTab) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let queue_model = DiffModel::new();
        let saved_model = Rc::new(VecModel::default());
        let rules_model = Rc::new(VecModel::default());

        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::roaming(
                ui,
                focus::section(ids.get_downloads()),
                Exit::ToRail,
            )),
            rules: RefCell::new(Vec::new()),
            saved_entries: RefCell::default(),
            queue_model: queue_model.clone(),
            saved_model: saved_model.clone(),
            rules_model: rules_model.clone(),
            leaving_timer: RefCell::new(None),
            listener: RefCell::new(None),
            trip: RefCell::new(None),
            planning: RefCell::new(None),
            checking: RefCell::new(None),
            check_generation: Default::default(),
        });
        let data = ui.global::<DownloadsData>();

        data.set_queue(ModelRc::from(queue_model));
        data.set_saved(ModelRc::from(saved_model));
        data.set_rules(ModelRc::from(rules_model));

        data.set_tab(match tab {
            DownloadsTab::Queue => 0,
            DownloadsTab::Saved => 1,
            DownloadsTab::Rules => 2,
        });
        data.set_offline_mode(ctx.app.is_offline_mode());
        data.set_syncing(false);
        data.set_settings_open(false);
        data.set_trip_count(0);
        data.set_trip_cap(1);
        data.set_trip_busy(false);
        data.set_checking_connections(false);
        data.set_connection_lines(ModelRc::default());
        controller.reset_trip(ui);
        data.set_editing_rule(false);
        data.set_notice(SharedString::new());

        let settings = ctx.app.download_settings();
        let path_text = settings
            .custom_root
            .unwrap_or_else(|| ctx.app.downloads_engine().root())
            .display()
            .to_string();

        data.set_download_path(path_text.into());
        data.set_global_concurrency(settings.global_concurrency.to_string().into());
        data.set_host_concurrency(settings.host_concurrency.to_string().into());

        controller.connect(ui);
        controller.refresh();
        controller.subscribe_events();

        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<DownloadsData>();
        let weak = Rc::downgrade(self);

        bind_ui!(weak, data.on_tab_selected, |page, ui, tab| {
            page.select_tab(&ui, tab)
        });
        bind!(weak, data.on_check_connections, |page| {
            page.connections(true)
        });
        bind_ui!(weak, data.on_reset_trip, |page, ui| page.reset_trip(&ui));
        bind!(weak, data.on_preview_trip, |page| page.preview_trip());
        bind!(weak, data.on_start_trip, |page| page.start_trip());
        bind_ui!(weak, data.on_toggle_settings, |page, ui| {
            toggle_settings(&ui)
        });
        bind!(weak, data.on_pause_job, |page, key| {
            page.job_changed(page.ctx.app.pause_download(&key))
        });
        bind!(weak, data.on_resume_job, |page, key| {
            page.job_changed(page.ctx.app.resume_download(&key))
        });
        bind!(weak, data.on_cancel_job, |page, key| {
            page.job_changed(page.ctx.app.cancel_download(&key))
        });
        bind_ui!(weak, data.on_close_rule_editor, |page, ui| {
            ui.global::<DownloadsData>().set_editing_rule(false)
        });
        bind!(weak, data.on_browse_libraries, |page| {
            page.ctx.open(Page::Libraries)
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_offline(move || {
            if let Some(controller) = weak.upgrade() {
                let next = !controller.ctx.app.is_offline_mode();

                match controller.ctx.app.set_offline_mode(next) {
                    Ok(()) => {
                        if let Some(ui) = controller.ctx.ui.upgrade() {
                            ui.global::<DownloadsData>().set_offline_mode(next);
                            if let Some(task) = controller.planning.borrow_mut().take() {
                                task.abort();
                                ui.global::<DownloadsData>().set_trip_busy(false);
                            }
                            controller.reset_trip(&ui);
                            if ui.global::<DownloadsData>().get_tab() == 4 {
                                controller.connections(false);
                            }
                        }

                        controller.refresh();
                        controller.ctx.toast(if next {
                            "Offline mode is on"
                        } else {
                            "Offline mode is off"
                        });
                    }
                    Err(error) => controller.notice(&text::explain(&error)),
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sync_now(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                ui.global::<DownloadsData>().set_syncing(true);

                let app = controller.ctx.app.clone();
                let weak_inner = Rc::downgrade(&controller);

                controller
                    .ctx
                    .spawn(async move { app.sync_now().await }, move |result| {
                        let Some(controller) = weak_inner.upgrade() else {
                            return;
                        };

                        if let Some(ui) = controller.ctx.ui.upgrade() {
                            ui.global::<DownloadsData>().set_syncing(false);
                        }

                        match result {
                            Ok(report) => {
                                controller.refresh();

                                controller.ctx.toast(&format!(
                                    "Checked {}",
                                    text::count(report.rules.evaluated, "rule", "rules")
                                ));
                            }
                            Err(error) => controller.notice(&text::explain(&error)),
                        }
                    });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_settings(move |path, global, host| {
            if let Some(controller) = weak.upgrade() {
                let mut settings = controller.ctx.app.download_settings();
                let trimmed = path.trim();

                settings.custom_root = (!trimmed.is_empty()).then(|| PathBuf::from(trimmed));
                if let Ok(val) = global.trim().parse::<usize>()
                    && val > 0
                {
                    settings.global_concurrency = val;
                }
                if let Ok(val) = host.trim().parse::<usize>()
                    && val > 0
                {
                    settings.host_concurrency = val;
                }

                match controller.ctx.app.set_download_settings(settings) {
                    Ok(()) => {
                        controller.notice("");
                        controller.ctx.toast_success("Download settings saved");
                    }
                    Err(error) => controller.notice(&text::explain(&error)),
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_saved(move |key| {
            let Some(controller) = weak.upgrade() else {
                return;
            };

            let (is_web_video, title) = controller
                .saved_entries
                .borrow()
                .get(key.as_str())
                .map_or((false, None), |entry| {
                    (entry.is_web_video, entry.title.clone())
                });

            if is_web_video {
                controller
                    .ctx
                    .open(Page::Player(PlayRequest::SavedWebVideo(key.to_string())));
            } else if let Some((chapter, title, target)) =
                controller.ctx.app.saved_manga_chapter(key.as_str())
            {
                controller.ctx.open(Page::MangaReader(
                    crate::pages::manga_reader::ReaderRequest {
                        title,
                        cover: None,
                        target: target.map(|id| (id, None)),
                        chapters: vec![chapter].into(),
                        index: 0,
                        resume: true,
                    },
                ));
            } else if let Some(item) = controller.ctx.app.saved_book(key.as_str()) {
                controller.ctx.open(super::books::book_page(item));
            } else if let Some(title) = title {
                controller.ctx.open(Page::title(title));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_remove_saved(move |key| {
            if let Some(controller) = weak.upgrade() {
                let jobs = controller.ctx.app.downloads().unwrap_or_default();

                for job in jobs {
                    if saved::group_key(&job) == key.as_str() {
                        let _ = controller.ctx.app.remove_download(&job.global_key);
                    }
                }

                controller.refresh();
                controller.ctx.toast("Saved copy deleted");
            }
        });

        let weak = Rc::downgrade(self);

        data.on_edit_rule(move |id| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let rules = controller.rules.borrow();

                if let Some(rule) = rules
                    .iter()
                    .find(|r| r.id == u64::try_from(id).unwrap_or(0))
                {
                    let data = ui.global::<DownloadsData>();

                    data.set_rule_draft(SyncRuleDraft {
                        id: i32::try_from(rule.id).unwrap_or(0),
                        title: rule.title_name.as_str().into(),
                        episode_count: rule.episode_count.to_string().into(),
                        filter_index: if rule.download_filter == DownloadFilter::All {
                            1
                        } else {
                            0
                        },
                        include_specials: rule.include_specials,
                        enabled: rule.enabled,
                    });
                    data.set_editing_rule(true);
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_rule(move |draft| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let id = u64::try_from(draft.id).unwrap_or(0);
                let existing = controller
                    .rules
                    .borrow()
                    .iter()
                    .find(|r| r.id == id)
                    .cloned();

                if let Some(mut rule) = existing {
                    rule.episode_count = draft.episode_count.trim().parse::<u32>().unwrap_or(0);
                    rule.download_filter = if draft.filter_index == 1 {
                        DownloadFilter::All
                    } else {
                        DownloadFilter::Unwatched
                    };
                    rule.include_specials = draft.include_specials;
                    rule.enabled = draft.enabled;

                    if let Err(error) = controller.ctx.app.upsert_sync_rule(rule) {
                        controller.notice(&text::explain(&error));
                        return;
                    }

                    ui.global::<DownloadsData>().set_editing_rule(false);
                    controller.refresh();
                    controller.ctx.toast_success("Rule saved");
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_delete_rule(move |id| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let rule_id = u64::try_from(id).unwrap_or(0);

                if let Err(error) = controller.ctx.app.delete_sync_rule(rule_id) {
                    controller.notice(&text::explain(&error));
                    return;
                }

                ui.global::<DownloadsData>().set_editing_rule(false);
                controller.refresh();
                controller.ctx.toast_success("Rule deleted");
            }
        });
    }

    fn select_tab(self: &Rc<Self>, ui: &AppWindow, tab: i32) {
        ui.global::<DownloadsData>().set_tab(tab);

        if tab == 4 {
            self.connections(false);
        }

        self.refresh();
    }

    fn job_changed<T>(self: &Rc<Self>, result: Result<T, DownloadError>) {
        if let Err(error) = result {
            self.notice(&text::explain(&error));
        }

        self.refresh();
    }

    fn reset_trip(&self, ui: &AppWindow) {
        self.trip.borrow_mut().take();

        let data = ui.global::<DownloadsData>();

        data.set_trip_items(ModelRc::default());
        data.set_trip_ready(false);
        data.set_trip_summary(
            "You see the episodes and their sizes first. Nothing downloads until you say so."
                .into(),
        );
    }

    fn preview_trip(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<DownloadsData>();

        if data.get_trip_busy() || data.get_offline_mode() {
            return;
        }
        self.reset_trip(&ui);
        data.set_trip_busy(true);
        data.set_trip_summary("Looking for episodes that fit…".into());

        let count = match data.get_trip_count() {
            1 => 3,
            2 => 5,
            _ => 2,
        };
        let gb = match data.get_trip_cap() {
            1 => 5u64,
            2 => 10,
            3 => 20,
            _ => 2,
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(40),
                app.plan_trip(count, gb * 1_000_000_000)).await
        }, move |result| {
            let Some(controller) = weak.upgrade() else { return; };
            let Some(ui) = controller.ctx.ui.upgrade() else { return; };

            controller.planning.borrow_mut().take();

            let data = ui.global::<DownloadsData>();

            data.set_trip_busy(false);
            if data.get_offline_mode() { return; }

            let plan = match result {
                Ok(Ok(plan)) if plan.bytes() > 0 => plan,
                Ok(Ok(_)) => {
                    data.set_trip_summary("No new episodes fit. Choose a larger limit, or check your servers under Connections.".into());
                    return;
                }
                _ => {
                    data.set_trip_summary("Couldn’t look for episodes. Check your servers under Connections and try again.".into());
                    return;
                }
            };
            let rows: Vec<SharedString> = plan.episodes().map(|(item,bytes)| {
                let series = item.series_title.as_deref().unwrap_or(&item.title);
                format!("{} · {series} · S{} E{} · {}", text::size(bytes),
                    item.season.unwrap_or_default(), item.episode.unwrap_or_default(), item.title).into()
            }).collect();

            data.set_trip_summary(format!("{} · about {} of {gb} GB · Video files only", text::count(rows.len(), "episode", "episodes"), text::size(plan.bytes())).into());
            data.set_trip_items(ModelRc::new(VecModel::from(rows)));
            *controller.trip.borrow_mut() = Some(plan);
            data.set_trip_ready(true);
        });

        *self.planning.borrow_mut() = Some(task);
    }

    fn start_trip(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<DownloadsData>();

        if data.get_trip_busy() || data.get_offline_mode() {
            return;
        }

        let Some(plan) = self.trip.borrow_mut().take() else {
            return;
        };
        let count = plan.episodes().count();

        data.set_trip_ready(false);
        data.set_trip_busy(true);
        data.set_trip_summary("Adding episodes to your queue…".into());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || app.start_trip(plan)).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<DownloadsData>();

                data.set_trip_busy(false);
                data.set_trip_items(ModelRc::default());
                data.set_trip_summary(match result {
                    Ok(Ok(added)) => format!(
                        "Added {added} of {}. Follow them under Queue.",
                        text::count(count, "episode", "episodes")
                    )
                    .into(),
                    _ => "Couldn’t add these episodes. Show them again and retry.".into(),
                });
                controller.refresh();
            },
        );
    }

    fn connections(self: &Rc<Self>, check: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if let Some(task) = self.checking.borrow_mut().take() {
            task.abort();
        }

        let data = ui.global::<DownloadsData>();
        let generation = self.check_generation.get().wrapping_add(1);

        self.check_generation.set(generation);

        let owner = self.ctx.app.tracking().ok();

        data.set_checking_connections(true);
        data.set_connection_lines(ModelRc::default());

        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();

        let task = self.ctx.spawn(
            async move {
                tokio::time::timeout(
                    std::time::Duration::from_secs(25),
                    app.connection_report(check),
                )
                .await
                .unwrap_or_else(|_| {
                    vec!["The servers didn’t answer in time. Try again.".to_string()]
                })
            },
            move |lines| {
                if let Some(controller) = weak.upgrade()
                    && controller.check_generation.get() == generation
                    && owner.as_ref().is_some_and(|p| {
                        controller
                            .ctx
                            .app
                            .tracking()
                            .is_ok_and(|current| std::sync::Arc::ptr_eq(&current, p))
                    })
                    && let Some(ui) = controller.ctx.ui.upgrade()
                {
                    let data = ui.global::<DownloadsData>();

                    data.set_checking_connections(false);

                    let rows: Vec<SharedString> = lines.into_iter().map(Into::into).collect();

                    data.set_connection_lines(ModelRc::new(VecModel::from(rows)));
                }
            },
        );

        *self.checking.borrow_mut() = Some(task);
    }

    fn subscribe_events(self: &Rc<Self>) {
        let rx = self.ctx.app.subscribe_downloads();
        let (tx, mut local_rx) = tokio::sync::mpsc::channel::<()>(1);

        let task = self.ctx.runtime.spawn(refresh_signals(rx, tx));
        let weak = Rc::downgrade(self);

        let _ = slint::spawn_local(async move {
            while local_rx.recv().await.is_some() {
                if let Some(controller) = weak
                    .upgrade()
                    .filter(|page| page.listener.borrow().is_some())
                {
                    controller.refresh();
                } else {
                    break;
                }
            }
        });

        *self.listener.borrow_mut() = Some(task.abort_handle());
    }

    fn refresh(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let jobs = self.ctx.app.downloads().unwrap_or_default();
        let rules = self.ctx.app.sync_rules().unwrap_or_default();
        let waits_out_tunnels = self.ctx.app.device().is_handheld();
        let mut queue_rows = Vec::new();
        let mut completed_keys = BTreeSet::new();
        let mut saved_groups: BTreeMap<String, Vec<DownloadJob>> = BTreeMap::new();
        let mut total_saved_bytes = 0_u64;

        for job in jobs {
            if job.state == DownloadState::Completed {
                completed_keys.insert(job.global_key.clone());
                total_saved_bytes = total_saved_bytes.saturating_add(
                    job.progress
                        .total_bytes
                        .unwrap_or(job.progress.downloaded_bytes),
                );
                saved_groups
                    .entry(saved::group_key(&job))
                    .or_default()
                    .push(job);
            } else {
                queue_rows.push(queue_row(&job, waits_out_tunnels));
            }
        }

        let mut saved_cards = Vec::new();
        let mut saved_entries = BTreeMap::new();

        for (group_key, items) in saved_groups {
            let entry = SavedEntry::of(&items, &self.ctx.app);
            let label = Label::of(&items);
            let bytes: u64 = items
                .iter()
                .map(|j| {
                    j.progress
                        .total_bytes
                        .unwrap_or(j.progress.downloaded_bytes)
                })
                .sum();
            let cover = self
                .ctx
                .cards
                .artwork
                .image(entry.cover.as_deref().unwrap_or_default(), Kind::Cover);

            saved_cards.push(SavedDownloadCard {
                key: group_key.as_str().into(),
                title: label.title.into(),
                detail: label.detail.into(),
                size: text::size(bytes).into(),
                cover,
            });
            saved_entries.insert(group_key, entry);
        }

        let rule_rows: Vec<_> = rules
            .iter()
            .map(|rule| {
                let count_text = if rule.episode_count == 0 {
                    "Keep all".to_owned()
                } else {
                    format!("Keep {}", rule.episode_count)
                };
                let filter_text = match rule.download_filter {
                    DownloadFilter::Unwatched => "unwatched episodes",
                    DownloadFilter::All => "episodes",
                };
                let specials_text = if rule.include_specials {
                    "with specials"
                } else {
                    "without specials"
                };

                SyncRuleRow {
                    id: i32::try_from(rule.id).unwrap_or(0),
                    title: rule.title_name.as_str().into(),
                    summary: format!("{count_text} {filter_text} · {specials_text}").into(),
                    enabled: rule.enabled,
                }
            })
            .collect();

        *self.rules.borrow_mut() = rules;
        *self.saved_entries.borrow_mut() = saved_entries;

        let data = ui.global::<DownloadsData>();
        let offline = self.ctx.app.is_offline_mode();
        let summary = overview(queue_rows.len(), saved_cards.len(), total_saved_bytes);
        let storage_detail = if saved_cards.is_empty() {
            "Nothing saved offline yet".to_owned()
        } else {
            format!(
                "{} saved offline in {} {}",
                text::size(total_saved_bytes),
                saved_cards.len(),
                if saved_cards.len() == 1 {
                    "title"
                } else {
                    "titles"
                }
            )
        };

        if data.get_offline_mode() != offline {
            data.set_offline_mode(offline);
        }
        if data.get_summary().as_str() != summary {
            data.set_summary(summary.into());
        }
        if data.get_storage_detail().as_str() != storage_detail {
            data.set_storage_detail(storage_detail.into());
        }

        let animate_leaving = ui.global::<Motion>().get_on();
        let has_leaving = sync_queue_model(
            &self.queue_model,
            &queue_rows,
            &completed_keys,
            animate_leaving,
        );

        if has_leaving {
            self.schedule_leaving_cleanup();
        }

        sync_rows(&self.saved_model, &saved_cards);
        sync_rows(&self.rules_model, &rule_rows);
    }

    fn schedule_leaving_cleanup(self: &Rc<Self>) {
        let timer = Timer::default();
        let weak = Rc::downgrade(self);

        timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(520),
            move || {
                if let Some(controller) = weak.upgrade() {
                    let rows = controller.queue_model.rows().clone();
                    let diffs: Vec<_> = rows
                        .iter()
                        .enumerate()
                        .rev()
                        .filter(|(_, row)| row.leaving)
                        .map(|(index, _)| VectorDiff::Remove { index })
                        .collect();

                    if !diffs.is_empty() {
                        controller.queue_model.apply(ViewUpdate::Diffs(diffs));
                    }

                    controller.leaving_timer.borrow_mut().take();
                }
            },
        );

        *self.leaving_timer.borrow_mut() = Some(timer);
    }

    fn notice(&self, text: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<DownloadsData>().set_notice(text.into());
        }
    }
}

impl Controller for DownloadsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn artwork(&self, url: &str, image: &Image) {
        let entries = self.saved_entries.borrow();

        for (index, mut row) in self.saved_model.iter().enumerate() {
            let shows_it = entries
                .get(row.key.as_str())
                .is_some_and(|entry| entry.cover.as_deref() == Some(url));

            if shows_it {
                row.cover = image.clone();
                self.saved_model.set_row_data(index, row);
            }
        }
    }

    fn leave(&self) {
        self.check_generation
            .set(self.check_generation.get().wrapping_add(1));
        self.leaving_timer.borrow_mut().take();
        if let Some(task) = self.planning.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.checking.borrow_mut().take() {
            task.abort();
        }
        if let Some(handle) = self.listener.borrow_mut().take() {
            handle.abort();
        }
    }
}

fn sync_queue_model(
    model: &DiffModel<DownloadQueueRow>,
    desired: &[DownloadQueueRow],
    completed_keys: &BTreeSet<String>,
    animate_leaving: bool,
) -> bool {
    let desired_keys: BTreeSet<&str> = desired.iter().map(|row| row.key.as_str()).collect();
    let mut rows = model.rows().clone();
    let mut diffs = Vec::new();
    let mut has_leaving = false;
    let mut index = 0;

    while index < rows.len() {
        let key = rows[index].key.as_str();

        if desired_keys.contains(key) {
            index += 1;
            continue;
        }

        if animate_leaving && completed_keys.contains(key) {
            if !rows[index].leaving {
                let mut leaving = rows[index].clone();

                leaving.progress = 1.0;
                leaving.progress_text = "100% · Saved".into();
                leaving.speed = SharedString::new();
                leaving.status = "Saved".into();
                leaving.running = false;
                leaving.paused = false;
                leaving.failed = false;
                leaving.waiting = false;
                leaving.leaving = true;
                rows[index] = leaving.clone();
                diffs.push(VectorDiff::Set {
                    index,
                    value: leaving,
                });
                has_leaving = true;
            }

            index += 1;
        } else {
            rows.remove(index);
            diffs.push(VectorDiff::Remove { index });
        }
    }

    let mut insert_at = 0;

    for target in desired {
        while insert_at < rows.len()
            && rows[insert_at].leaving
            && !desired_keys.contains(rows[insert_at].key.as_str())
        {
            insert_at += 1;
        }

        let found = (insert_at..rows.len()).find(|&pos| rows[pos].key == target.key);

        match found {
            Some(pos) if pos == insert_at => {
                if &rows[pos] != target {
                    rows[pos] = target.clone();
                    diffs.push(VectorDiff::Set {
                        index: pos,
                        value: target.clone(),
                    });
                }
            }
            Some(pos) => {
                rows.remove(pos);
                rows.insert(insert_at, target.clone());
                diffs.push(VectorDiff::Remove { index: pos });
                diffs.push(VectorDiff::Insert {
                    index: insert_at,
                    value: target.clone(),
                });
            }
            None => {
                rows.insert(insert_at, target.clone());
                diffs.push(VectorDiff::Insert {
                    index: insert_at,
                    value: target.clone(),
                });
            }
        }

        insert_at += 1;
    }

    if !diffs.is_empty() {
        model.apply(ViewUpdate::Diffs(diffs));
    }

    has_leaving
}

fn toggle_settings(ui: &AppWindow) {
    let data = ui.global::<DownloadsData>();

    data.set_settings_open(!data.get_settings_open());
}

fn place(item: &DownloadItemMetadata) -> String {
    text::place_in_show(item.server_season(), item.episode)
}

pub(crate) fn title(job: &DownloadJob) -> String {
    match &job.metadata.series_title {
        Some(series) => format!("{series} · {}", job.metadata.title),
        None => job.metadata.title.clone(),
    }
}

pub(crate) fn amount(progress: &DownloadProgress) -> String {
    let percent = (progress.fraction() * 100.0).round() as u32;

    match (progress.total_units, progress.total_bytes) {
        (Some(units), _) if units > 1 => {
            format!("{percent}% · {} of {units} files", progress.completed_units)
        }
        (_, Some(total)) if total > 0 => format!(
            "{percent}% · {} of {}",
            text::size(progress.downloaded_bytes),
            text::size(total)
        ),
        _ => format!("{percent}% · {}", text::size(progress.downloaded_bytes)),
    }
}

fn next_try(job: &DownloadJob) -> Option<String> {
    match &job.state {
        DownloadState::Failed {
            error,
            next_retry_at: Some(_),
            ..
        } => Some(format!("Trying again: {error}")),
        _ => None,
    }
}

fn queue_row(job: &DownloadJob, waits_out_tunnels: bool) -> DownloadQueueRow {
    let subtitle = text::joined([
        Some(place(&job.metadata).as_str()),
        Some(&job.source.display_name()),
        job.metadata.quality(),
    ]);
    let progress = job.progress.fraction();
    let speed = if job.progress.speed_bytes_per_sec > 0 {
        format!("{}/s", text::size(job.progress.speed_bytes_per_sec))
    } else {
        String::new()
    };
    let running = job.state == DownloadState::Running;
    let paused = job.state == DownloadState::Paused;
    let failed = matches!(job.state, DownloadState::Failed { .. });
    let waiting = matches!(
        job.state,
        DownloadState::Queued | DownloadState::Waiting { .. }
    );
    let warning = failed
        || matches!(
            job.state,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull { .. }
            }
        );

    DownloadQueueRow {
        key: job.global_key.as_str().into(),
        title: title(job).into(),
        subtitle: subtitle.into(),
        status: web_step(job)
            .filter(|_| running)
            .or_else(|| next_try(job).filter(|_| waits_out_tunnels))
            .unwrap_or_else(|| format_download_state(&job.state))
            .into(),
        progress,
        progress_text: amount(&job.progress).into(),
        speed: speed.into(),
        running,
        paused,
        failed,
        waiting,
        leaving: false,
        warning,
    }
}

fn web_step(job: &DownloadJob) -> Option<String> {
    let Payload::WebVideo(web) = &job.payload else {
        return None;
    };

    if web.file().is_none() {
        Some("Looking up the video".to_owned())
    } else {
        web.joining.then(|| "Joining sound and picture".to_owned())
    }
}

fn overview(queued: usize, saved: usize, bytes: u64) -> String {
    let queued = (queued > 0).then(|| format!("{queued} in the queue"));
    let saved = (saved > 0).then(|| format!("{saved} saved · {} used", text::size(bytes)));

    text::joined([queued.as_deref(), saved.as_deref()])
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::diff_model::RowChange;

    fn sample_row(key: &str, progress: f32) -> DownloadQueueRow {
        DownloadQueueRow {
            key: key.into(),
            title: key.into(),
            subtitle: "Plex · 1080p".into(),
            status: "Downloading".into(),
            progress,
            progress_text: format!("{}%", (progress * 100.0).round() as u32).into(),
            speed: "10 MB/s".into(),
            running: true,
            paused: false,
            failed: false,
            waiting: false,
            leaving: false,
            warning: false,
        }
    }

    #[test]
    fn the_overview_leaves_out_what_there_is_none_of() {
        let bytes = 4_800_000_000;

        let used = text::size(bytes);

        assert_eq!(overview(0, 0, 0), "");
        assert_eq!(overview(3, 0, 0), "3 in the queue");
        assert_eq!(overview(0, 1, bytes), format!("1 saved · {used} used"));
        assert_eq!(
            overview(3, 1, bytes),
            format!("3 in the queue · 1 saved · {used} used")
        );
    }

    #[test]
    fn queue_diff_skips_unchanged_rows_and_marks_completed_leaving() {
        let model = DiffModel::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();

        model.apply(ViewUpdate::Snapshot(
            [sample_row("a", 0.25), sample_row("b", 0.5)]
                .into_iter()
                .collect(),
        ));
        model.observe(move |changes| log.borrow_mut().extend_from_slice(changes));

        let desired = vec![sample_row("a", 0.25), sample_row("b", 0.5)];
        let has_leaving = sync_queue_model(&model, &desired, &BTreeSet::new(), true);

        assert!(!has_leaving);
        assert!(seen.borrow().is_empty());

        let updated = vec![sample_row("a", 0.45)];
        let completed = BTreeSet::from(["b".to_owned()]);

        let has_leaving = sync_queue_model(&model, &updated, &completed, true);

        assert!(has_leaving);
        assert_eq!(
            *seen.borrow(),
            [RowChange::Changed { row: 1 }, RowChange::Changed { row: 0 }]
        );
        assert_eq!(model.row_count(), 2);
        assert!(!model.row_data(0).unwrap().leaving);
        assert!(model.row_data(1).unwrap().leaving);
        assert_eq!(model.row_data(1).unwrap().progress, 1.0);

        let later = vec![sample_row("a", 0.55)];

        let has_leaving = sync_queue_model(&model, &later, &completed, true);

        assert!(!has_leaving);
        assert!(model.row_data(1).unwrap().leaving);
    }
}
