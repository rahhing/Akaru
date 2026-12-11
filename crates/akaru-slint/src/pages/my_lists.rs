use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListDate, AniListEntry, AniListEntryPatch, AniListKey, AniListKind, AniListScope,
    AniListStatus, MyListsTab, TrackingError, TrackingProfile, ViewUpdate,
};
use akaru_focus::{Flow, Focus, Row};
use slint::{Color, ComponentHandle, ModelRc, SharedString, Timer, TimerMode};

use crate::{
    AppWindow, ListEdit, ListRow, MyListsData,
    diff_model::{Binding, DiffModel, bind},
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller},
};

const STATUS: [(AniListStatus, &str, u32); 6] = [
    (AniListStatus::Current, "Current", 0xffaba0ff),
    (AniListStatus::Repeating, "Repeating", 0xffdb9bea),
    (AniListStatus::Planning, "Planning", 0xff97a5bc),
    (AniListStatus::Paused, "Paused", 0xffddaa6d),
    (AniListStatus::Completed, "Completed", 0xff75bca0),
    (AniListStatus::Dropped, "Dropped", 0xffd3858a),
];

pub struct MyListsController {
    ctx: Rc<Context>,
    profile: Arc<TrackingProfile>,
    focus: RefCell<PageFocus>,
    entries: Rc<DiffModel<AniListEntry>>,
    binding: RefCell<Option<Binding<AniListEntry>>>,
    scope: Cell<AniListScope>,
    selected: Cell<Option<AniListKey>>,
    search: Timer,
}

#[derive(Debug, thiserror::Error)]
enum EditError {
    #[error("select a list status")]
    Status,
    #[error("{0} must be a whole number between 0 and 2147483647")]
    Counter(&'static str),
    #[error("score must be a whole number between 0 and 100")]
    Score,
    #[error("{0} must be a valid date in YYYY-MM-DD format")]
    Date(&'static str),
}

impl MyListsController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        tab: MyListsTab,
    ) -> Result<Rc<Self>, TrackingError> {
        let profile = ctx.app.tracking()?;
        let scope = profile.anilist_active_scope()?;

        let controller = Rc::new(Self {
            profile,
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(ui, focus::section(17), Exit::ToRail)),
            entries: DiffModel::new(),
            binding: RefCell::new(None),
            scope: Cell::new(scope),
            selected: Cell::new(None),
            search: Timer::default(),
        });
        let data = ui.global::<MyListsData>();

        data.set_account_linked(scope == AniListScope::Account);
        data.set_tab(match tab {
            MyListsTab::Manga => 1,
            MyListsTab::Stats => 2,
            _ => 0,
        });
        data.set_group(0);
        data.set_sort(0);
        data.set_search(SharedString::new());
        data.set_notice(SharedString::new());
        data.set_editing(false);

        let weak = Rc::downgrade(&controller);

        controller.entries.observe(move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.render();
            }
        });
        controller.connect(ui);
        controller.load()?;

        Ok(controller)
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<MyListsData>();
        let weak = Rc::downgrade(self);

        data.on_tab_selected(move |tab| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let data = ui.global::<MyListsData>();

                data.set_tab(tab);
                data.set_group(0);
                controller.reload();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_group_selected(move |group| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                ui.global::<MyListsData>().set_group(group);
                controller.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sort_selected(move |sort| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                ui.global::<MyListsData>().set_sort(sort);
                controller.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search_edited(move |_| {
            if let Some(controller) = weak.upgrade() {
                let weak = Rc::downgrade(&controller);

                controller.search.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(500),
                    move || {
                        if let Some(controller) = weak.upgrade() {
                            controller.render();
                        }
                    },
                );
            }
        });

        let weak = Rc::downgrade(self);

        data.on_reset(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let data = ui.global::<MyListsData>();

                data.set_group(0);
                data.set_sort(0);
                data.set_search(SharedString::new());
                controller.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_source(move || {
            if let Some(controller) = weak.upgrade() {
                controller.scope.set(match controller.scope.get() {
                    AniListScope::Local => AniListScope::Account,
                    AniListScope::Account => AniListScope::Local,
                });
                controller.reload();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_accounts(move || {
            if let Some(controller) = weak.upgrade() {
                controller.ctx.open(Page::Accounts);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_edit_row(move |index| {
            if let Some(controller) = weak.upgrade() {
                controller.edit(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_row(move |index| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };

            if let Some(entry) = controller.entries.rows().get(index)
                && entry.key.kind == AniListKind::Manga
            {
                controller.ctx.open(Page::MangaTitle(entry.key.id));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_editor(move || {
            if let Some(controller) = weak.upgrade() {
                controller.close_editor();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save(move |draft| {
            if let Some(controller) = weak.upgrade() {
                controller.save(draft);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_delete_entry(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(key) = controller.selected.get()
            {
                match controller
                    .profile
                    .anilist_delete(controller.scope.get(), key)
                {
                    Ok(_) => controller.close_editor(),
                    Err(error) => controller.notice(&error.to_string()),
                }
            }
        });
    }

    fn reload(&self) {
        self.close_editor();

        if let Err(error) = self.load() {
            self.notice(&error.to_string());
        }
    }

    fn load(&self) -> Result<(), TrackingError> {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return Ok(());
        };
        let data = ui.global::<MyListsData>();
        let scope = self.scope.get();
        let kind = if data.get_tab() == 1 {
            AniListKind::Manga
        } else {
            AniListKind::Anime
        };

        let view = self.profile.anilist_list(scope, kind)?;

        self.binding.borrow_mut().take();
        self.entries.apply(ViewUpdate::Snapshot(view.snapshot()));
        *self.binding.borrow_mut() = Some(bind(&self.entries, &view, std::convert::identity)?);
        data.set_source(
            match scope {
                AniListScope::Local => "Local lists",
                AniListScope::Account => "AniList",
            }
            .into(),
        );

        self.render();

        Ok(())
    }

    fn render(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MyListsData>();
        let search = data.get_search().trim().to_lowercase();
        let entries = self.entries.rows();
        let custom = entries
            .iter()
            .flat_map(|entry| entry.custom_lists.iter())
            .collect::<BTreeSet<_>>();
        let mut groups = vec![SharedString::from("All lists")];

        groups.extend(
            STATUS
                .iter()
                .map(|(_, label, _)| SharedString::from(*label)),
        );
        groups.extend(
            custom
                .iter()
                .map(|label| SharedString::from(label.as_str())),
        );

        let group = usize::try_from(data.get_group())
            .unwrap_or_default()
            .min(groups.len() - 1);
        let mut rows = Vec::new();
        let stats = data.get_tab() == 2;

        for (index, (status, label, tone)) in STATUS.iter().enumerate() {
            if stats || group == 0 || group == index + 1 {
                Self::append_group(
                    &mut rows,
                    label,
                    *tone,
                    &search,
                    entries.iter().enumerate().filter(|(_, entry)| {
                        entry.status == *status && !entry.hidden_from_status_lists
                    }),
                    stats,
                    data.get_sort(),
                );
            }
        }

        if !stats {
            for (index, label) in custom.iter().enumerate() {
                if group == 0 || group == 1 + STATUS.len() + index {
                    Self::append_group(
                        &mut rows,
                        label,
                        0xffaba0ff,
                        &search,
                        entries
                            .iter()
                            .enumerate()
                            .filter(|(_, entry)| entry.custom_lists.contains(label)),
                        false,
                        data.get_sort(),
                    );
                }
            }
        }

        let focus_rows = rows.iter().filter(|row| !row.heading).map(|row| {
            Row::new(
                focus::row(row.index + 1),
                Flow::Horizontal,
                focus::indexed(1),
            )
        });

        self.focus.borrow_mut().set_rows(focus_rows);
        self.focus.borrow().sync(&ui);
        data.set_groups(ModelRc::from(groups.as_slice()));
        data.set_summary(
            format!(
                "{} {} · {}",
                entries.len(),
                if entries.len() == 1 {
                    "title"
                } else {
                    "titles"
                },
                data.get_source()
            )
            .into(),
        );
        data.set_rows(ModelRc::from(rows.as_slice()));

        if !data.get_editing() {
            data.set_notice(
                if rows.is_empty() {
                    if entries.is_empty() {
                        "This list is empty."
                    } else {
                        "No entries match your search."
                    }
                } else {
                    ""
                }
                .into(),
            );
        }
    }

    fn append_group<'a>(
        rows: &mut Vec<ListRow>,
        label: &str,
        tone: u32,
        search: &str,
        entries: impl Iterator<Item = (usize, &'a AniListEntry)>,
        stats: bool,
        sort: i32,
    ) {
        let mut entries: Vec<_> = entries
            .filter_map(|(index, entry)| {
                let title = title(entry);

                title
                    .to_lowercase()
                    .contains(search)
                    .then_some((index, title, entry))
            })
            .collect();

        if entries.is_empty() && !stats {
            return;
        }

        entries.sort_by(|(_, a_title, a), (_, b_title, b)| {
            let order = match sort {
                1 => std::cmp::Ordering::Equal,
                2 => b.progress.cmp(&a.progress),
                _ => b.score_raw.cmp(&a.score_raw),
            };

            order.then_with(|| a_title.cmp(b_title))
        });
        rows.push(ListRow {
            heading: true,
            name: label.into(),
            detail: entries.len().to_string().into(),
            ..ListRow::default()
        });

        if stats {
            return;
        }

        rows.extend(entries.into_iter().map(|(index, title, entry)| {
            let total = entry.media.as_ref().and_then(|media| match entry.key.kind {
                AniListKind::Anime => media.episodes,
                AniListKind::Manga => media.chapters,
            });
            let detail = total.map_or_else(
                || entry.progress.to_string(),
                |total| format!("{} / {total}", entry.progress),
            );

            ListRow {
                heading: false,
                index: i32::try_from(index).unwrap_or(i32::MAX),
                name: title.into(),
                detail: detail.into(),
                score: if entry.score_raw == 0 {
                    "—".into()
                } else {
                    entry.score_raw.to_string().into()
                },
                progress: total
                    .filter(|total| *total > 0)
                    .map_or(0.0, |total| entry.progress.min(total) as f32 / total as f32),
                tone: Color::from_argb_encoded(tone),
            }
        }));
    }

    fn edit(&self, index: i32) {
        let entries = self.entries.rows();
        let Some(entry) = usize::try_from(index)
            .ok()
            .and_then(|index| entries.get(index))
        else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MyListsData>();

        self.selected.set(Some(entry.key));
        data.set_notice(SharedString::new());
        data.set_edit(ListEdit {
            title: title(entry).into(),
            status: STATUS
                .iter()
                .position(|(status, _, _)| *status == entry.status)
                .unwrap_or_default() as i32,
            progress: entry.progress.to_string().into(),
            score: entry.score_raw.to_string().into(),
            repeat: entry.repeat.to_string().into(),
            started: format_date(entry.started_at),
            completed: format_date(entry.completed_at),
        });
        data.set_editing(true);
    }

    fn save(&self, draft: ListEdit) {
        let Some(key) = self.selected.get() else {
            return;
        };
        let patch = match patch(draft) {
            Ok(patch) => patch,
            Err(error) => {
                self.notice(&error.to_string());
                return;
            }
        };

        match self.profile.anilist_edit(self.scope.get(), key, patch) {
            Ok(_) => self.close_editor(),
            Err(error) => self.notice(&error.to_string()),
        }
    }

    fn notice(&self, text: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MyListsData>().set_notice(text.into());
        }
    }

    fn close_editor(&self) {
        self.selected.set(None);

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MyListsData>().set_editing(false);
            ui.invoke_reclaim_keys();
        }

        self.notice("");
    }
}

impl Controller for MyListsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        self.edit(i32::try_from(focus.row.0).unwrap_or_default() - 1);

        true
    }

    fn back(&self) -> bool {
        if self.selected.get().is_none() {
            return false;
        }

        self.close_editor();

        true
    }

    fn key(&self, _ui: &AppWindow, pressed: &crate::keys::Pressed) -> Option<bool> {
        if self.selected.get().is_some()
            && matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Dismiss | akaru_focus::Intent::Back)
            )
        {
            self.close_editor();
            return Some(true);
        }

        None
    }
}

fn title(entry: &AniListEntry) -> String {
    entry
        .media
        .as_ref()
        .and_then(|media| media.title.clone())
        .unwrap_or_else(|| format!("AniList #{}", entry.key.id))
}

fn format_date(date: Option<AniListDate>) -> SharedString {
    date.and_then(|date| {
        Some(format!(
            "{:04}-{:02}-{:02}",
            date.year?, date.month?, date.day?
        ))
    })
    .unwrap_or_default()
    .into()
}

fn parse_date(value: &str, field: &'static str) -> Result<AniListDate, EditError> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(AniListDate::default());
    }

    let mut parts = value.split('-').map(str::parse::<i32>);

    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(EditError::Date(field));
    };

    let max_day = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return Err(EditError::Date(field)),
    };

    if !(1..=9999).contains(&year) || !(1..=max_day).contains(&day) {
        return Err(EditError::Date(field));
    }

    Ok(AniListDate {
        year: Some(year),
        month: Some(month),
        day: Some(day),
    })
}

fn counter(text: &str, field: &'static str) -> Result<u32, EditError> {
    text.trim()
        .parse::<i32>()
        .ok()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(EditError::Counter(field))
}

fn patch(draft: ListEdit) -> Result<AniListEntryPatch, EditError> {
    let status = usize::try_from(draft.status)
        .ok()
        .and_then(|index| STATUS.get(index))
        .map(|(status, _, _)| *status)
        .ok_or(EditError::Status)?;
    let score = draft
        .score
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|score| *score <= 100)
        .ok_or(EditError::Score)?;

    Ok(AniListEntryPatch {
        status: Some(status),
        score_raw: Some(score),
        progress: Some(counter(&draft.progress, "progress")?),
        repeat: Some(counter(&draft.repeat, "rewatches")?),
        started_at: Some(parse_date(&draft.started, "start date")?),
        completed_at: Some(parse_date(&draft.completed, "completion date")?),
        ..AniListEntryPatch::default()
    })
}
