use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    rc::Rc,
};

use akaru_app::{
    AniListId, HintSource, InboxGroup, LibraryEvent, LibraryRootId, LocalFileId, MatchDecision,
    MatchInboxSnapshot, MatchInboxTab, ReviewReason, ScanMode, ScanProgress, Subscription,
    TitleKey, TmdbKey, TmdbKind, UnmatchedReason, ViewUpdate,
};
use akaru_focus::{Flow, Focus, Row, RowId};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Context, Controller};
use crate::{
    AppWindow, FieldFocus, Ids, InboxFileRow, InboxGroupRow, InboxRootRow, InboxScanRow,
    InboxSuggestion, MatchInboxData,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::title::capitalized,
};

use crate::InboxPreview;

const TABS: RowId = RowId(1);

pub struct MatchInboxController {
    pending: RefCell<Vec<(LocalFileId, MatchDecision)>>,
    issue_ids: RefCell<Vec<Option<LocalFileId>>>,
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    snapshot: RefCell<MatchInboxSnapshot>,
    tab: Cell<MatchInboxTab>,
    group: Cell<usize>,
    selected: RefCell<BTreeSet<LocalFileId>>,
    groups: RefCell<Vec<InboxGroup>>,
    roots: RefCell<Vec<LibraryRootId>>,
    loading: Cell<bool>,
    dirty: Cell<bool>,
    events: RefCell<Option<Subscription<LibraryEvent>>>,
    scans: RefCell<Option<Subscription<ScanProgress>>>,
}

impl MatchInboxController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, tab: MatchInboxTab) -> Rc<Self> {
        let controller = Rc::new(Self {
            pending: RefCell::default(),
            issue_ids: RefCell::default(),
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_match_inbox()),
                Exit::ToHistory,
            )),
            snapshot: RefCell::new(MatchInboxSnapshot::default()),
            tab: Cell::new(tab),
            group: Cell::new(0),
            selected: RefCell::new(BTreeSet::new()),
            groups: RefCell::new(Vec::new()),
            roots: RefCell::new(Vec::new()),
            loading: Cell::new(false),
            dirty: Cell::new(false),
            events: RefCell::new(None),
            scans: RefCell::new(None),
        });
        let data = ui.global::<MatchInboxData>();

        ui.global::<InboxPreview>().set_changes(ModelRc::default());
        data.set_search("".into());
        data.set_search_focus(false);
        data.set_target("".into());
        data.set_status("".into());
        data.set_directory("".into());
        data.set_manage_roots(false);
        data.set_confirm_remove(-1);
        data.set_tab(tab_index(tab));
        data.set_scroll(0.0);

        controller.focus.borrow_mut().set_rows([Row::new(
            TABS,
            Flow::Horizontal,
            focus::indexed(5),
        )]);
        controller.connect(ui);
        controller.refresh();

        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<MatchInboxData>();
        let weak = Rc::downgrade(self);

        ui.global::<InboxPreview>().on_hide_copy(move |index| {
            let Some(owner) = weak.upgrade() else { return };
            let id = owner
                .issue_ids
                .borrow()
                .get(index as usize)
                .cloned()
                .flatten();
            if let Some(id) = id {
                owner.preview(vec![(id, MatchDecision::Hide)]);
            }
        });
        let weak = Rc::downgrade(self);
        data.on_select_tab(move |index| {
            if let Some(owner) = weak.upgrade() {
                owner.select_tab(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_filter(move || {
            if let Some(owner) = weak.upgrade() {
                owner.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_file(move |group, file| {
            if let Some(owner) = weak.upgrade() {
                owner.toggle_file(group, file);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_accept_guess(move |group, file, guess| {
            let Some(owner) = weak.upgrade() else { return };
            let decision = owner.groups.borrow().get(group as usize).and_then(|group| {
                let item = group.items.get(file as usize)?;
                let candidate = item.candidates.get(guess as usize)?;

                Some((
                    item.file.id.clone(),
                    MatchDecision::Accept(candidate.title.clone()),
                ))
            });

            if let Some(decision) = decision {
                owner.preview(vec![decision]);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_decide(move |action| {
            if let Some(owner) = weak.upgrade() {
                owner.decide(action);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_browse(move || {
            if let Some(owner) = weak.upgrade() {
                owner.ctx.open(Page::library("all"));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_add_root(move |path| {
            if let Some(owner) = weak.upgrade() {
                owner.add_root(path);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_remove_root(move |index| {
            if let Some(owner) = weak.upgrade() {
                owner.change_root(index, true);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_scan_root(move |index| {
            if let Some(owner) = weak.upgrade() {
                owner.change_root(index, false);
            }
        });

        if let Ok(view) = self.ctx.app.library_events() {
            let ui = self.ctx.ui.clone();

            *self.events.borrow_mut() = view
                .subscribe_with(move |update| {
                    if matches!(update, ViewUpdate::Diffs(_)) {
                        let _ = ui.upgrade_in_event_loop(|ui| {
                            ui.global::<MatchInboxData>().invoke_refresh()
                        });
                    }
                })
                .ok();
        }

        if let Ok(view) = self.ctx.app.library_scan_progress() {
            let ui = self.ctx.ui.clone();

            *self.scans.borrow_mut() = view
                .subscribe_with(move |update| {
                    if matches!(update, ViewUpdate::Diffs(_)) {
                        let _ = ui.upgrade_in_event_loop(|ui| {
                            ui.global::<MatchInboxData>().invoke_refresh()
                        });
                    }
                })
                .ok();
        }

        let weak = Rc::downgrade(self);

        data.on_refresh(move || {
            if let Some(owner) = weak.upgrade() {
                owner.refresh();
            }
        });
    }

    fn refresh(self: &Rc<Self>) {
        if self.loading.replace(true) {
            self.dirty.set(true);
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                let snapshot = app.match_inbox().await?;
                let roots = app.library_roots()?;
                let progress = app.library_scan_progress()?.snapshot();

                Ok::<_, akaru_app::LocalLibraryError>((snapshot, roots, progress))
            },
            move |result| {
                let Some(owner) = weak.upgrade() else { return };

                owner.loading.set(false);

                match result {
                    Ok((snapshot, roots, progress)) => {
                        let Some(ui) = owner.ctx.ui.upgrade() else {
                            return;
                        };
                        let data = ui.global::<MatchInboxData>();
                        let rows: Vec<_> = roots
                            .iter()
                            .map(|root| {
                                let status = progress.iter().find_map(|entry| match entry {
                                    ScanProgress::Scanning { root: id, .. } if id == &root.id => {
                                        Some("Scanning…".to_owned())
                                    }
                                    ScanProgress::Failed {
                                        root: id, error, ..
                                    } if id == &root.id => Some(capitalized(&error.to_string())),
                                    ScanProgress::Finished(summary)
                                        if summary.root == root.id && summary.offline =>
                                    {
                                        Some("Folder unavailable".to_owned())
                                    }
                                    _ => None,
                                });

                                InboxRootRow {
                                    path: root.directory.to_string_lossy().as_ref().into(),
                                    status: status.unwrap_or_default().into(),
                                }
                            })
                            .collect();

                        data.set_roots(model(rows));
                        *owner.roots.borrow_mut() = roots.into_iter().map(|root| root.id).collect();
                        if !owner.pending.borrow().is_empty() {
                            owner.pending.borrow_mut().clear();
                            ui.global::<InboxPreview>().set_changes(ModelRc::default());
                            owner.status("Library changed. Review your selection again.");
                        }
                        *owner.snapshot.borrow_mut() = snapshot;

                        owner.render();
                    }
                    Err(error) => owner.status(&capitalized(&error.to_string())),
                }

                if owner.dirty.replace(false) {
                    owner.refresh();
                }
            },
        );
    }

    fn status(&self, message: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MatchInboxData>().set_status(message.into());
        }
    }

    fn select_tab(&self, index: i32) {
        let Some(tab) = [
            MatchInboxTab::ToReview,
            MatchInboxTab::ScanSummaries,
            MatchInboxTab::Ignored,
            MatchInboxTab::Hidden,
            MatchInboxTab::ScanSummaries,
        ]
        .get(index as usize) else {
            return;
        };

        self.tab.set(*tab);
        self.group.set(0);
        self.selected.borrow_mut().clear();
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MatchInboxData>();

            data.set_tab(index);
            data.set_scroll(0.0);
        }

        self.render();
    }

    fn render(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MatchInboxData>();
        let snapshot = self.snapshot.borrow();
        let needle = data.get_search().trim().to_lowercase();
        let groups = match self.tab.get() {
            MatchInboxTab::ToReview => snapshot.to_review.clone(),
            MatchInboxTab::Ignored => snapshot.ignored.clone(),
            MatchInboxTab::Hidden => snapshot.hidden.clone(),
            MatchInboxTab::ScanSummaries => Vec::new(),
        };

        let groups: Vec<_> = groups
            .into_iter()
            .filter_map(|mut group| {
                if !group
                    .folder
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
                {
                    group.items.retain(|item| {
                        item.file
                            .path
                            .as_path()
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&needle)
                    });
                }

                (!group.items.is_empty()).then_some(group)
            })
            .collect();

        self.group
            .set(self.group.get().min(groups.len().saturating_sub(1)));

        let selected = self.selected.borrow();
        let rows: Vec<_> = groups.iter().enumerate().map(|(index, group)| {
            let files: Vec<_> = group.items.iter().map(|item| {
                let name = item.file.path.as_path().file_name().unwrap_or_default().to_string_lossy();
                let suggestions: Vec<_> = item.candidates.iter().map(|candidate| {
                    let score = &candidate.breakdown;

                    InboxSuggestion {
                        name: score.matched_alias.as_str().into(),
                        id: title_id(&candidate.title).into(),
                        reason: format!(
                            "Score {} · title {:+} · season {:+} · year {:+} · format {:+} · part {:+} · folder {:+}",
                            candidate.score, score.title, score.season, score.year, score.format, score.part, score.folder_consensus
                        ).into(),
                    }
                }).collect();

                InboxFileRow {
                    name: name.as_ref().into(),
                    detail: file_reason(&item.file.assignment).into(),
                    selected: selected.contains(&item.file.id),
                    suggestions: model(suggestions),
                }
            }).collect();

            InboxGroupRow {
                folder: group.folder.file_name().unwrap_or_default().to_string_lossy().as_ref().into(),
                path: group.folder.to_string_lossy().as_ref().into(),
                active: index == self.group.get(),
                files: model(files),
            }
        }).collect();
        let mut scan_rows: Vec<_> = snapshot
            .scans
            .iter()
            .map(|scan| {
                let time = scan_time(scan.finished);
                let info = format!(
                    "{} files discovered · {} checked · {} unchanged · {} updated · {} ms",
                    scan.discovered, scan.evaluated, scan.unchanged, scan.updated, scan.elapsed_ms
                );
                let root = self
                    .roots
                    .borrow()
                    .iter()
                    .position(|id| id == &scan.root)
                    .and_then(|index| slint::Model::row_data(&data.get_roots(), index))
                    .map_or_else(
                        || SharedString::from("Removed library root"),
                        |row| row.path,
                    );

                InboxScanRow {
                    time: time.into(),
                    info: info.into(),
                    root,
                    warning: if scan.offline {
                        "Folder unavailable".into()
                    } else if scan.newly_missing > 0 {
                        format!("{} files became unavailable", scan.newly_missing).into()
                    } else {
                        "".into()
                    },
                }
            })
            .filter(|row| {
                row.root.to_lowercase().contains(&needle)
                    || row.time.to_lowercase().contains(&needle)
            })
            .collect();
        let count = snapshot
            .to_review
            .iter()
            .map(|group| group.items.len())
            .sum::<usize>();

        self.issue_ids.borrow_mut().clear();
        if data.get_tab() == 4 {
            scan_rows = snapshot
                .issues
                .iter()
                .filter(|issue| {
                    issue.title.to_lowercase().contains(&needle)
                        || issue.detail.to_lowercase().contains(&needle)
                })
                .map(|issue| {
                    self.issue_ids.borrow_mut().push(issue.duplicate.clone());
                    InboxScanRow {
                        time: issue.title.as_str().into(),
                        root: "".into(),
                        info: issue.detail.as_str().into(),
                        warning: issue.advice.as_str().into(),
                    }
                })
                .collect();
        } else if data.get_tab() != 1 {
            scan_rows.clear();
        }
        data.set_tabs(model(vec![
            format!("To review ({count})").into(),
            "Scans".into(),
            "Ignored".into(),
            "Hidden".into(),
            format!("Issues ({})", snapshot.issues.len()).into(),
        ]));
        data.set_groups(model(rows));
        data.set_scan_rows(model(scan_rows));
        data.set_selected(i32::try_from(selected.len()).unwrap_or(i32::MAX));
        *self.groups.borrow_mut() = groups;
    }

    fn toggle_file(&self, group: i32, index: i32) {
        let file = self
            .groups
            .borrow()
            .get(group as usize)
            .and_then(|group| group.items.get(index as usize))
            .map(|item| item.file.id.clone());

        if let Some(file) = file {
            let mut selected = self.selected.borrow_mut();

            if !selected.remove(&file) {
                selected.insert(file);
            }

            drop(selected);
            self.group.set(group as usize);
            self.render();
        }
    }

    fn decide(self: &Rc<Self>, action: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MatchInboxData>();
        if matches!(action, 90 | 91) {
            let decisions = self.pending.take();
            ui.global::<InboxPreview>().set_changes(ModelRc::default());
            if action == 91 && !decisions.is_empty() {
                self.apply(decisions);
            }
            return;
        }
        let target = if action == 1 {
            let value = data.get_target();

            match title_key(value.trim()) {
                Some(title) => Some(title),
                None => {
                    self.status("Enter an AniList ID, tmdb:ID, or tmdb-movie:ID.");
                    return;
                }
            }
        } else {
            None
        };
        let groups = self.groups.borrow();
        let selected = self.selected.borrow();

        let rows: Vec<_> = if selected.is_empty() {
            groups
                .get(self.group.get())
                .and_then(|group| group.items.first())
                .into_iter()
                .collect()
        } else {
            groups
                .iter()
                .flat_map(|group| &group.items)
                .filter(|item| selected.contains(&item.file.id))
                .collect()
        };
        let decisions: Vec<_> = rows
            .into_iter()
            .filter_map(|item| {
                let decision = match action {
                    0 => MatchDecision::Accept(item.candidates.first()?.title.clone()),
                    1 => MatchDecision::Fix {
                        title: target.clone()?,
                        episodes: None,
                    },
                    2 => MatchDecision::Ignore,
                    3 => MatchDecision::Hide,
                    4 => MatchDecision::Unhide,
                    5 => MatchDecision::Reopen,
                    6 => MatchDecision::Lock,
                    _ => return None,
                };

                Some((item.file.id.clone(), decision))
            })
            .collect();

        drop(selected);
        drop(groups);
        self.preview(decisions);
    }

    fn preview(&self, decisions: Vec<(LocalFileId, MatchDecision)>) {
        if decisions.is_empty() {
            self.status("No selected files have a suggestion for this action.");
            return;
        }
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let groups = self.groups.borrow();
        let snapshot = self.snapshot.borrow();
        let changes = decisions
            .iter()
            .map(|(id, decision)| {
                let source = groups
                    .iter()
                    .find_map(|group| {
                        let item = group.items.iter().find(|i| &i.file.id == id)?;
                        let name = item.file.path.as_path().file_name()?;
                        Some(format!(
                            "{} · {}",
                            group.folder.join(name).display(),
                            file_reason(&item.file.assignment)
                        ))
                    })
                    .or_else(|| {
                        snapshot
                            .issues
                            .iter()
                            .find(|issue| issue.duplicate.as_ref() == Some(id))
                            .map(|issue| issue.detail.lines().last().unwrap_or_default().to_owned())
                    })
                    .unwrap_or_else(|| id.to_string());
                let effect = match decision {
                    MatchDecision::Accept(title) | MatchDecision::Fix { title, .. } => {
                        format!("Match to {}", title_id(title))
                    }
                    MatchDecision::Ignore => "Ignore in future scans".to_owned(),
                    MatchDecision::Hide => "Hide from this profile (undo in Hidden)".to_owned(),
                    MatchDecision::Unhide => "Show on this profile".to_owned(),
                    MatchDecision::Reopen => "Return to matching".to_owned(),
                    MatchDecision::Lock => "Keep this match during scans".to_owned(),
                };
                SharedString::from(format!("{source}\n→ {effect}"))
            })
            .collect();
        self.pending.replace(decisions);
        ui.global::<InboxPreview>().set_changes(model(changes));
    }

    fn apply(self: &Rc<Self>, decisions: Vec<(LocalFileId, MatchDecision)>) {
        if decisions.is_empty() {
            self.status("No selected files have a suggestion for this action.");
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let profile = app.active_profile().map(|p| p.id);

        self.ctx.spawn(
            async move {
                let mut updated = Vec::new();

                let mut failures = Vec::new();

                for (file, decision) in decisions {
                    if app.active_profile().map(|p| p.id) != profile {
                        break;
                    }
                    match app.review_match(file.clone(), decision).await {
                        Ok(_) => updated.push(file),
                        Err(error) => failures.push(error),
                    }
                }

                (updated, failures)
            },
            move |(updated, failures)| {
                let Some(owner) = weak.upgrade() else { return };

                {
                    let mut selected = owner.selected.borrow_mut();

                    for file in &updated {
                        selected.remove(file);
                    }
                }
                if let Some(error) = failures.first() {
                    owner.status(&format!(
                        "Updated {} files. {} failed. {}",
                        updated.len(),
                        failures.len(),
                        capitalized(&error.to_string())
                    ));
                } else {
                    owner.status(&format!(
                        "Updated {} {}",
                        updated.len(),
                        if updated.len() == 1 { "file" } else { "files" }
                    ));
                }

                owner.refresh();
            },
        );
    }

    fn add_root(self: &Rc<Self>, path: SharedString) {
        let app = self.ctx.app.clone();
        let path = PathBuf::from(path.trim());
        let weak = Rc::downgrade(self);

        self.status("Scanning folder…");
        self.ctx.spawn(
            async move { app.add_library_root(path).await },
            move |result| {
                let Some(owner) = weak.upgrade() else { return };

                match result {
                    Ok((_, summary)) => {
                        if let Some(ui) = owner.ctx.ui.upgrade() {
                            ui.global::<MatchInboxData>().set_directory("".into());
                        }

                        owner.status(&format!("Scanned {} files", summary.discovered));
                    }
                    Err(error) => owner.status(&capitalized(&error.to_string())),
                }

                owner.refresh();
            },
        );
    }

    fn change_root(self: &Rc<Self>, index: i32, remove: bool) {
        let Some(root) = self.roots.borrow().get(index as usize).cloned() else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.status(if remove {
            "Removing folder…"
        } else {
            "Scanning folder…"
        });
        self.ctx.spawn(
            async move {
                if remove {
                    app.remove_library_root(root).await
                } else {
                    app.scan_library_root(root, ScanMode::Reevaluate)
                        .await
                        .map(|_| ())
                }
            },
            move |result| {
                let Some(owner) = weak.upgrade() else { return };

                match result {
                    Ok(()) => owner.status(if remove {
                        "Folder removed"
                    } else {
                        "Scan complete"
                    }),
                    Err(error) => owner.status(&capitalized(&error.to_string())),
                }

                owner.refresh();
            },
        );
    }
}

impl Controller for MatchInboxController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        if focus.row == TABS {
            self.select_tab(focus::item_value(focus));
            return true;
        }

        false
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        if !self.pending.borrow().is_empty() {
            if pressed.focus_key() == akaru_focus::Key::Escape {
                ui.global::<MatchInboxData>().invoke_decide(90);
            }
            return Some(true);
        }
        if ui.global::<FieldFocus>().get_editing() {
            if pressed.focus_key() == akaru_focus::Key::Escape {
                ui.global::<MatchInboxData>().set_search_focus(false);
                ui.invoke_reclaim_keys();
                return Some(true);
            }

            return None;
        }

        let data = ui.global::<MatchInboxData>();

        if pressed.focus_key() == akaru_focus::Key::Enter
            && self.tab.get() == MatchInboxTab::ToReview
            && ui.global::<crate::FocusState>().get_row() != 1
        {
            data.invoke_decide(0);
            return Some(true);
        }

        match pressed.character()?.to_ascii_lowercase() {
            'f' => data.set_search_focus(true),
            'i' if self.tab.get() == MatchInboxTab::ToReview => data.invoke_decide(2),
            'j' | 'k' => {
                let next = if pressed.character()?.eq_ignore_ascii_case(&'j') {
                    self.group.get().saturating_add(1)
                } else {
                    self.group.get().saturating_sub(1)
                };

                self.group.set(next);
                self.render();
            }
            _ => return None,
        }

        Some(true)
    }
}

fn scan_time(timestamp: akaru_app::Timestamp) -> String {
    let minutes = timestamp.unix_millis().div_euclid(60_000);
    let elapsed_days = akaru_app::Timestamp::now()
        .unix_millis()
        .div_euclid(86_400_000)
        - timestamp.unix_millis().div_euclid(86_400_000);
    let day = match elapsed_days {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        days => format!("{days} days ago"),
    };

    format!(
        "{day} at {:02}:{:02} UTC",
        minutes.div_euclid(60).rem_euclid(24),
        minutes.rem_euclid(60)
    )
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn tab_index(tab: MatchInboxTab) -> i32 {
    match tab {
        MatchInboxTab::ToReview => 0,
        MatchInboxTab::ScanSummaries => 1,
        MatchInboxTab::Ignored => 2,
        MatchInboxTab::Hidden => 3,
    }
}

fn file_reason(assignment: &akaru_app::Assignment) -> String {
    match assignment {
        akaru_app::Assignment::Unmatched { reason } => {
            format!("Unmatched · {}", unmatched_reason(*reason))
        }
        akaru_app::Assignment::NeedsReview { reason, .. } => {
            format!("Needs review · {}", review_reason(reason))
        }
        akaru_app::Assignment::Matched { title, .. } => format!("Matched · {}", title_id(title)),
    }
}

fn unmatched_reason(reason: UnmatchedReason) -> &'static str {
    match reason {
        UnmatchedReason::NoTitle => "no title in the file name",
        UnmatchedReason::NoCandidates => "no title matches",
        UnmatchedReason::BelowThreshold => "best guess too uncertain",
        UnmatchedReason::Ignored => "ignored",
    }
}

fn review_reason(reason: &ReviewReason) -> String {
    match reason {
        ReviewReason::LowConfidence => "low confidence".to_owned(),
        ReviewReason::ConflictingEvidence => "conflicting evidence".to_owned(),
        ReviewReason::FolderConflict => "other files in this folder match another title".to_owned(),
        ReviewReason::MissingEpisode => "episode number missing".to_owned(),
        ReviewReason::InvalidEpisodeNumber => "episode number not valid".to_owned(),
        ReviewReason::EpisodeOutsideLayout => "episode outside the title's episodes".to_owned(),
        ReviewReason::CrossTitleSpan => "episodes span two titles".to_owned(),
        ReviewReason::AmbiguousNumbering => "ambiguous episode numbering".to_owned(),
        ReviewReason::InvalidHint(source) => format!("invalid {} hint", hint_source(*source)),
        ReviewReason::AmbiguousHint(source) => format!("ambiguous {} hint", hint_source(*source)),
        ReviewReason::UnresolvedHint(source) => {
            format!("{} hint names an unknown title", hint_source(*source))
        }
        ReviewReason::RuleEpisode(_) => "a match rule could not place the episode".to_owned(),
    }
}

fn hint_source(source: HintSource) -> &'static str {
    match source {
        HintSource::Download => "download",
        HintSource::FolderPin => "folder pin",
        HintSource::Nfo => ".nfo",
        HintSource::PlexMatch => ".plexmatch",
    }
}

fn title_id(key: &TitleKey) -> String {
    match key {
        TitleKey::AniList(id) => format!("AniList {id}"),
        TitleKey::Tmdb(id) => format!("TMDB {id}"),
        TitleKey::Server { item, .. } => item.to_string(),
        TitleKey::Custom { item, .. } => item.to_string(),
    }
}

fn title_key(text: &str) -> Option<TitleKey> {
    if let Some((source, value)) = text.split_once(':') {
        let id = value.parse::<u32>().ok().filter(|id| *id != 0)?;

        return Some(match source.to_ascii_lowercase().as_str() {
            "anilist" => TitleKey::AniList(AniListId::new(id)),
            "tmdb" => TitleKey::Tmdb(TmdbKey {
                id,
                kind: TmdbKind::Tv,
            }),
            "tmdb-movie" => TitleKey::Tmdb(TmdbKey {
                id,
                kind: TmdbKind::Movie,
            }),
            _ => return None,
        });
    }

    text.parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(|id| TitleKey::AniList(AniListId::new(id)))
}
