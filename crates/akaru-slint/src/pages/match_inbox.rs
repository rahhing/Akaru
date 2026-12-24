use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use akaru_app::{
    AniListId, HintSource, InboxGroup, LibraryEvent, LibraryRootId, LocalFileId, LocalLibraryError,
    MatchDecision, MatchInboxSnapshot, MatchInboxTab, ReviewReason, ScanMode, ScanProgress,
    Subscription, Timestamp, TitleKey, TmdbKey, TmdbKind, UnmatchedReason, ViewUpdate,
};
use akaru_focus::Focus;
use jiff::{Timestamp as JiffTimestamp, tz::TimeZone};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Context, Controller};
use crate::{
    AppWindow, FieldFocus, Form, Ids, InboxChange, InboxFileRow, InboxGroupRow, InboxPreview,
    InboxRootRow, InboxScanRow, InboxSuggestion, MatchInboxData,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    picker,
    text::OWN_FOLDER,
};

const UNAVAILABLE: &str = "This folder can’t be reached";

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
    own_folder: RefCell<Option<PathBuf>>,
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
            focus: RefCell::new(PageFocus::roaming(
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
            own_folder: RefCell::new(None),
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

        data.on_browse_root(move || {
            if let Some(owner) = weak.upgrade() {
                owner.browse_root();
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
                        let own_folder = roots
                            .first()
                            .filter(|_| !ui.global::<Form>().get_picks_files())
                            .map(|root| root.directory.clone());
                        let rows: Vec<_> = roots
                            .iter()
                            .map(|root| {
                                let status = progress.iter().find_map(|entry| match entry {
                                    ScanProgress::Scanning { root: id, .. } if id == &root.id => {
                                        Some("Looking for files…")
                                    }
                                    ScanProgress::Failed { root: id, .. } if id == &root.id => {
                                        Some("The last scan didn’t finish")
                                    }
                                    ScanProgress::Finished(summary)
                                        if summary.root == root.id && summary.offline =>
                                    {
                                        Some(UNAVAILABLE)
                                    }
                                    _ => None,
                                });

                                InboxRootRow {
                                    path: shown_folder(&root.directory, own_folder.as_deref())
                                        .into(),
                                    status: status.unwrap_or_default().into(),
                                }
                            })
                            .collect();

                        data.set_roots(model(rows));
                        *owner.own_folder.borrow_mut() = own_folder;
                        *owner.roots.borrow_mut() = roots.into_iter().map(|root| root.id).collect();
                        if !owner.pending.borrow().is_empty() {
                            owner.pending.borrow_mut().clear();
                            ui.global::<InboxPreview>().set_changes(ModelRc::default());
                            owner.status(
                                "Your library changed, so the choice was cleared. Choose again.",
                            );
                        }
                        *owner.snapshot.borrow_mut() = snapshot;

                        owner.render();
                    }
                    Err(error) => owner.fail(problem(&error)),
                }

                if owner.dirty.replace(false) {
                    owner.refresh();
                }
            },
        );
    }

    fn status(&self, message: &str) {
        self.say(message, false);
    }

    fn fail(&self, message: &str) {
        self.say(message, true);
    }

    fn say(&self, message: &str, failed: bool) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MatchInboxData>();

            data.set_status_failed(failed);
            data.set_status(message.into());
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
        let own_folder = self.own_folder.borrow();

        let rows: Vec<_> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let path = shown_folder(&group.folder, own_folder.as_deref());
                let files: Vec<_> = group
                    .items
                    .iter()
                    .map(|item| {
                        let name = item
                            .file
                            .path
                            .as_path()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let suggestions: Vec<_> = item
                            .candidates
                            .iter()
                            .enumerate()
                            .map(|(rank, candidate)| {
                                let score = &candidate.breakdown;
                                let agreeing = [
                                    ("name", score.title),
                                    ("season", score.season),
                                    ("year", score.year),
                                    ("format", score.format),
                                    ("part", score.part),
                                    ("rest of the folder", score.folder_consensus),
                                ]
                                .into_iter()
                                .filter(|(_, points)| *points > 0)
                                .map(|(part, _)| part)
                                .collect::<Vec<_>>();

                                InboxSuggestion {
                                    name: score.matched_alias.as_str().into(),
                                    id: title_id(&candidate.title).into(),
                                    reason: guess_reason(rank, &agreeing).into(),
                                }
                            })
                            .collect();

                        InboxFileRow {
                            name: name.as_ref().into(),
                            detail: file_reason(&item.file.assignment).into(),
                            selected: selected.contains(&item.file.id),
                            suggestions: model(suggestions),
                        }
                    })
                    .collect();

                InboxGroupRow {
                    folder: Path::new(&path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .as_ref()
                        .into(),
                    path: path.into(),
                    active: index == self.group.get(),
                    files: model(files),
                }
            })
            .collect();
        let mut scan_rows: Vec<_> = snapshot
            .scans
            .iter()
            .map(|scan| {
                let time = scan_time(scan.finished, Timestamp::now(), &TimeZone::system());
                let info = scan_info(scan.discovered, scan.updated);
                let root = self
                    .roots
                    .borrow()
                    .iter()
                    .position(|id| id == &scan.root)
                    .and_then(|index| slint::Model::row_data(&data.get_roots(), index))
                    .map_or_else(
                        || SharedString::from("A folder you removed"),
                        |row| row.path,
                    );

                InboxScanRow {
                    time: time.into(),
                    info: info.into(),
                    root,
                    warning: if scan.offline {
                        UNAVAILABLE.into()
                    } else if scan.newly_missing > 0 {
                        match scan.newly_missing {
                            1 => "1 file is gone since the last scan".into(),
                            missing => {
                                format!("{missing} files are gone since the last scan").into()
                            }
                        }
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
            counted("To review", count),
            "Scans".into(),
            "Ignored".into(),
            "Hidden".into(),
            counted("Issues", snapshot.issues.len()),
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
                    self.fail(
                        "Enter an AniList number, or tmdb: and a number for a show, or tmdb-movie: and a number for a movie.",
                    );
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
            self.fail("None of these files has a guess to use. Give them an ID instead.");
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
                let file = groups
                    .iter()
                    .flat_map(|group| &group.items)
                    .find(|item| &item.file.id == id)
                    .and_then(|item| item.file.path.as_path().file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .or_else(|| {
                        snapshot
                            .issues
                            .iter()
                            .find(|issue| issue.duplicate.as_ref() == Some(id))
                            .map(|issue| issue.detail.lines().last().unwrap_or_default().to_owned())
                    })
                    .unwrap_or_else(|| id.to_string());

                InboxChange {
                    file: file.into(),
                    effect: effect(decision).into(),
                }
            })
            .collect();

        self.pending.replace(decisions);
        ui.global::<InboxPreview>().set_changes(model(changes));
    }

    fn apply(self: &Rc<Self>, decisions: Vec<(LocalFileId, MatchDecision)>) {
        if decisions.is_empty() {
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
                match failures.first() {
                    Some(error) => owner.fail(&format!(
                        "{} {} couldn’t be changed. {}",
                        failures.len(),
                        files(failures.len()),
                        problem(error)
                    )),
                    None => owner.status(&format!(
                        "Changed {} {}",
                        updated.len(),
                        files(updated.len())
                    )),
                }

                owner.refresh();
            },
        );
    }

    fn browse_root(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(picker::folder(), move |result| {
            let Some(owner) = weak.upgrade() else { return };

            match result {
                Ok(Some(path)) => owner.add_root(path.display().to_string().into()),
                Ok(None) => {}
                Err(_) => owner.fail("The folder window didn’t open. Type where the folder is."),
            }
        }));
    }

    fn add_root(self: &Rc<Self>, path: SharedString) {
        let app = self.ctx.app.clone();
        let path = PathBuf::from(path.trim());
        let weak = Rc::downgrade(self);

        self.status("Looking for files…");
        self.ctx.spawn(
            async move { app.add_library_root(path).await },
            move |result| {
                let Some(owner) = weak.upgrade() else { return };

                match result {
                    Ok((_, summary)) => {
                        if let Some(ui) = owner.ctx.ui.upgrade() {
                            ui.global::<MatchInboxData>().set_directory("".into());
                        }

                        owner.status(&format!(
                            "Found {} {}",
                            summary.discovered,
                            files(summary.discovered)
                        ));
                    }
                    Err(error) => owner.fail(problem(&error)),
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
            "Looking for files…"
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
                        "The folder is up to date"
                    }),
                    Err(error) => owner.fail(problem(&error)),
                }

                owner.refresh();
            },
        );
    }
}

fn shown_folder(folder: &Path, own: Option<&Path>) -> String {
    match own.and_then(|own| folder.strip_prefix(own).ok()) {
        None => folder.to_string_lossy().into_owned(),
        Some(inside) if inside.as_os_str().is_empty() => OWN_FOLDER.to_owned(),
        Some(inside) => format!("{OWN_FOLDER}/{}", inside.display()),
    }
}

fn problem(error: &LocalLibraryError) -> &'static str {
    match error {
        LocalLibraryError::ProfileRequired | LocalLibraryError::Closed(_) => {
            "Choose a profile first."
        }
        LocalLibraryError::UnknownRoot(_) => "That folder is no longer in your library.",
        LocalLibraryError::UnknownFile(_) | LocalLibraryError::UnavailableFile(_) => {
            "The file is no longer there."
        }
        LocalLibraryError::Library(_) | LocalLibraryError::Scan { .. } => {
            "Akaru couldn’t read that folder. Check that it exists and that Akaru may open it."
        }
        _ => "Your library couldn’t be updated. Try again.",
    }
}

fn files(count: usize) -> &'static str {
    if count == 1 { "file" } else { "files" }
}

fn counted(label: &str, count: usize) -> SharedString {
    if count == 0 {
        label.into()
    } else {
        format!("{label} ({count})").into()
    }
}

fn scan_info(discovered: usize, updated: usize) -> String {
    let found = files(discovered);

    match updated {
        0 => format!("{discovered} {found} found, nothing new"),
        updated => format!("{discovered} {found} found, {updated} new or changed"),
    }
}

fn guess_reason(rank: usize, agreeing: &[&str]) -> String {
    let certainty = if rank == 0 {
        "Best guess"
    } else {
        "Another guess"
    };

    match agreeing {
        [] => certainty.to_owned(),
        [only] => format!("{certainty}, the {only} fits"),
        [first @ .., last] => format!("{certainty}, the {} and {last} fit", first.join(", ")),
    }
}

fn effect(decision: &MatchDecision) -> String {
    match decision {
        MatchDecision::Accept(title) | MatchDecision::Fix { title, .. } => {
            format!("Will be matched to {}", title_id(title))
        }
        MatchDecision::Ignore => "Will be left out of later scans".to_owned(),
        MatchDecision::Hide => {
            "Will be hidden from this profile, you find it under Hidden".to_owned()
        }
        MatchDecision::Unhide => "Will be shown on this profile again".to_owned(),
        MatchDecision::Reopen => "Will be matched again".to_owned(),
        MatchDecision::Lock => "Will keep this match in later scans".to_owned(),
    }
}

impl Controller for MatchInboxController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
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
            && self.focus.borrow().is_in_content()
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

fn scan_time(timestamp: Timestamp, now: Timestamp, timezone: &TimeZone) -> String {
    let local = |time: Timestamp| {
        JiffTimestamp::from_millisecond(time.unix_millis())
            .ok()
            .map(|time| time.to_zoned_datetime(timezone.clone()))
    };
    let (Some(finished), Some(now)) = (local(timestamp), local(now)) else {
        return String::new();
    };

    let days = finished
        .date()
        .until(now.date())
        .map_or(0, |span| span.get_days());
    let day = match days {
        ..=0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        days => format!("{days} days ago"),
    };

    format!("{day} at {}", finished.strftime("%H:%M"))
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
        akaru_app::Assignment::Unmatched { reason } => unmatched_reason(*reason).to_owned(),
        akaru_app::Assignment::NeedsReview { reason, .. } => review_reason(reason).to_owned(),
        akaru_app::Assignment::Matched { title, .. } => format!("Matched to {}", title_id(title)),
    }
}

fn unmatched_reason(reason: UnmatchedReason) -> &'static str {
    match reason {
        UnmatchedReason::NoTitle => "The file name has no title in it",
        UnmatchedReason::NoCandidates => "No title fits this name",
        UnmatchedReason::BelowThreshold => "The best guess is too unsure",
        UnmatchedReason::Ignored => "You ignored this file",
    }
}

fn review_reason(reason: &ReviewReason) -> &'static str {
    match reason {
        ReviewReason::LowConfidence => "Akaru isn’t sure about this one",
        ReviewReason::ConflictingEvidence => "The name and the folder point to different titles",
        ReviewReason::FolderConflict => "Other files in this folder belong to another title",
        ReviewReason::MissingEpisode => "The file name has no episode number",
        ReviewReason::InvalidEpisodeNumber => "The episode number doesn’t make sense",
        ReviewReason::EpisodeOutsideLayout => "The title doesn’t have this episode",
        ReviewReason::CrossTitleSpan => "The episodes belong to two titles",
        ReviewReason::AmbiguousNumbering => "The episode number can mean more than one episode",
        ReviewReason::InvalidHint(source) => match source {
            HintSource::Download => "The download names a title that doesn’t make sense",
            HintSource::FolderPin => "The title set for this folder doesn’t make sense",
            HintSource::Nfo => "The .nfo file next to it doesn’t make sense",
            HintSource::PlexMatch => "The .plexmatch file next to it doesn’t make sense",
        },
        ReviewReason::AmbiguousHint(_) => "What is known about this file fits several titles",
        ReviewReason::UnresolvedHint(_) => "What is known about this file fits no title",
        ReviewReason::RuleEpisode(_) => "Your match rule couldn’t find the episode",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_and_counts_read_as_plain_sentences() {
        assert_eq!(guess_reason(0, &[]), "Best guess");
        assert_eq!(guess_reason(0, &["name"]), "Best guess, the name fits");
        assert_eq!(
            guess_reason(1, &["name", "season", "year"]),
            "Another guess, the name, season and year fit"
        );

        assert_eq!(scan_info(1, 0), "1 file found, nothing new");
        assert_eq!(scan_info(24, 3), "24 files found, 3 new or changed");

        assert_eq!(counted("Issues", 0), "Issues");
        assert_eq!(counted("To review", 2), "To review (2)");
    }
    #[test]
    fn check_times_follow_the_local_clock() {
        let now = Timestamp::from_unix_millis(1_766_455_200_000);
        let earlier = Timestamp::from_unix_millis(1_766_446_200_000);
        let stockholm = TimeZone::get("Europe/Stockholm").unwrap();

        assert_eq!(
            scan_time(earlier, now, &TimeZone::UTC),
            "Yesterday at 23:30"
        );
        assert_eq!(scan_time(earlier, now, &stockholm), "Today at 00:30");
    }
}
