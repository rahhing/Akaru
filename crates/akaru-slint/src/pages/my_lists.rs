use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListCardMedia, AniListDate, AniListEntry, AniListEntryPatch, AniListFormat, AniListId,
    AniListKey, AniListKind, AniListReleaseStatus, AniListScope, AniListSeason, AniListStatus,
    MyListsTab, TitleKey, TrackingError, TrackingProfile, ViewUpdate,
};
use akaru_focus::{Flow, Focus, Row, Target};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::{
    AppWindow, ListEdit, ListFilter, ListRow, ListSection, MyListsData, Notice, NoticeAct,
    NoticeKind,
    artwork::Kind,
    diff_model::{Binding, DiffModel, RowChange, bind},
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller, Saved, notice},
};

const STATUS: [AniListStatus; 6] = [
    AniListStatus::Current,
    AniListStatus::Repeating,
    AniListStatus::Planning,
    AniListStatus::Paused,
    AniListStatus::Completed,
    AniListStatus::Dropped,
];

fn status_label(status: AniListStatus, kind: AniListKind) -> &'static str {
    let reading = kind == AniListKind::Manga;

    match status {
        AniListStatus::Current if reading => "Reading",
        AniListStatus::Current => "Watching",
        AniListStatus::Repeating if reading => "Rereading",
        AniListStatus::Repeating => "Rewatching",
        AniListStatus::Planning => "Planning",
        AniListStatus::Paused => "Paused",
        AniListStatus::Completed => "Completed",
        AniListStatus::Dropped => "Dropped",
    }
}

const FACET_LABELS: [&str; 6] = [
    "All genres",
    "All tags",
    "All formats",
    "All statuses",
    "All seasons",
    "Any year",
];
const SORT_LABELS: [&str; 6] = [
    "Highest score",
    "Title",
    "Progress",
    "Recently updated",
    "Recently added",
    "Newest release",
];

type Cards = Rc<VecModel<ListRow>>;
type CoverSlots = BTreeMap<String, Vec<(Cards, usize)>>;

struct GridPosition {
    group: i32,
    lines: i32,
    slots: HashMap<i32, i32>,
}

fn grid_positions(
    sections: &ModelRc<ListSection>,
    columns: usize,
) -> HashMap<SharedString, GridPosition> {
    let mut lines = 0;
    sections
        .iter()
        .enumerate()
        .map(|(group, section)| {
            let slots = section
                .entries
                .iter()
                .enumerate()
                .map(|(slot, entry)| (entry.media_id, slot as i32))
                .collect();
            let position = GridPosition {
                group: group as i32,
                lines,
                slots,
            };

            lines += section.entries.row_count().div_ceil(columns) as i32;
            (section.name, position)
        })
        .collect()
}

#[derive(Default)]
struct Catalogue {
    values: BTreeMap<i32, AniListCardMedia>,
    attempted: BTreeSet<u32>,
    task: Option<tokio::task::AbortHandle>,
}

impl Drop for Catalogue {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub struct MyListsController {
    ctx: Rc<Context>,
    profile: Arc<TrackingProfile>,
    focus: RefCell<PageFocus>,
    entries: Rc<DiffModel<AniListEntry>>,
    binding: RefCell<Option<Binding<AniListEntry>>>,
    scope: Cell<AniListScope>,
    selected: Cell<Option<AniListKey>>,
    search: Timer,
    facets: RefCell<[Option<String>; 6]>,
    facet_options: RefCell<[Vec<String>; 6]>,
    catalogue: RefCell<Catalogue>,
    catalogue_generation: Cell<u64>,
    covers: RefCell<CoverSlots>,
}

#[derive(Debug, thiserror::Error)]
enum EditError {
    #[error("choose a status first")]
    Status,
    #[error("{0} must be a whole number, 0 or higher")]
    Counter(&'static str),
    #[error("the score must be a whole number from 0 to 100")]
    Score,
    #[error("the {0} must be a date such as 2026-12-31")]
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
            facets: RefCell::default(),
            facet_options: RefCell::default(),
            catalogue: RefCell::default(),
            catalogue_generation: Cell::new(0),
            covers: RefCell::default(),
        });
        let data = ui.global::<MyListsData>();

        data.set_account_linked(scope == AniListScope::Account);
        data.set_tab(match tab {
            MyListsTab::Manga => 1,
            _ => 0,
        });
        data.set_group(0);
        data.set_scroll(0.0);
        data.set_sort(0);
        data.set_search(SharedString::new());
        data.set_notice(SharedString::new());
        data.set_page_notice(Notice::default());
        data.set_include_adult(false);
        data.set_catalogue_state(SharedString::new());
        data.set_editing(false);
        data.set_filters_open(false);
        data.set_editor_anchored(false);

        let weak = Rc::downgrade(&controller);

        controller.entries.observe(move |changes| {
            if let Some(controller) = weak.upgrade() {
                controller.render_changes(changes != [RowChange::Reset]);
                controller.request_catalogue();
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

                if data.get_tab() == tab {
                    return;
                }
                data.set_tab(tab);
                data.set_scroll(0.0);
                data.set_group(0);
                *controller.facets.borrow_mut() = Default::default();
                controller
                    .catalogue_generation
                    .set(controller.catalogue_generation.get().wrapping_add(1));
                *controller.catalogue.borrow_mut() = Catalogue::default();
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

        data.on_filter_selected(move |filter, value| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            let Some(ui) = controller.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<MyListsData>();

            if filter == 2 {
                data.set_sort(value);
            } else if let Some(facet) = facet_index(filter) {
                controller.facets.borrow_mut()[facet] = usize::try_from(value)
                    .ok()
                    .and_then(|value| value.checked_sub(1))
                    .and_then(|index| controller.facet_options.borrow()[facet].get(index).cloned());
            }
            controller.render();
        });

        let weak = Rc::downgrade(self);

        data.on_adult_toggled(move |checked| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                ui.global::<MyListsData>().set_include_adult(checked);
                controller.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_grid_resized(move |columns| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                ui.global::<MyListsData>().set_columns(columns);
                controller.sync_focus(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_request_cover(move |url| {
            if let Some(controller) = weak.upgrade()
                && !controller.ctx.offline.get()
            {
                controller.ctx.cards.artwork.request(&url, Kind::Cover);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search_edited(move |_| {
            if let Some(controller) = weak.upgrade() {
                let weak = Rc::downgrade(&controller);

                controller.search.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(150),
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

                controller.search.stop();
                data.set_group(0);
                data.set_sort(0);
                data.set_search(SharedString::new());
                data.set_include_adult(false);
                *controller.facets.borrow_mut() = Default::default();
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

        data.on_browse(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                controller
                    .ctx
                    .open(if ui.global::<MyListsData>().get_tab() == 1 {
                        Page::Manga
                    } else {
                        Page::Discover
                    });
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
            if let Some(controller) = weak.upgrade() {
                controller.open_entry(index);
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
                    Err(error) => controller.notice(&crate::text::explain(&error)),
                }
            }
        });
    }

    fn reload(self: &Rc<Self>) {
        self.close_editor();

        if let Err(error) = self.load()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            let data = ui.global::<MyListsData>();

            data.set_sections(ModelRc::default());
            data.set_page_notice(notice::failure("Your list", &error));
            self.sync_focus(&ui);
        }
    }

    fn load(self: &Rc<Self>) -> Result<(), TrackingError> {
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
                AniListScope::Local => "On this device",
                AniListScope::Account => "AniList",
            }
            .into(),
        );

        self.render();
        self.request_catalogue();

        Ok(())
    }

    fn request_catalogue(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MyListsData>();

        if self.ctx.offline.get() {
            data.set_catalogue_state(
                "You’re offline. Genre and tag filters need the internet.".into(),
            );
            return;
        }

        let kind = if data.get_tab() == 1 {
            AniListKind::Manga
        } else {
            AniListKind::Anime
        };
        let mut catalogue = self.catalogue.borrow_mut();

        if catalogue.task.is_some() {
            return;
        }

        let ids = self
            .entries
            .rows()
            .iter()
            .map(|entry| entry.key.id.get())
            .filter(|id| {
                *id != 0 && i32::try_from(*id).is_ok() && !catalogue.attempted.contains(id)
            })
            .collect::<BTreeSet<_>>();

        if ids.is_empty() {
            return;
        }

        let batch = ids.into_iter().take(40).collect::<Vec<_>>();

        catalogue.attempted.extend(&batch);

        let ids = batch.into_iter().map(AniListId::new).collect::<Vec<_>>();
        let weak = Rc::downgrade(self);
        let profile = self.profile.clone();
        let generation = self.catalogue_generation.get();

        data.set_catalogue_state("Loading filters…".into());

        catalogue.task = Some(self.ctx.spawn(
            async move { profile.anilist_card_media(&ids, kind).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                if controller.catalogue_generation.get() != generation {
                    return;
                }

                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MyListsData>();
                let mut catalogue = controller.catalogue.borrow_mut();

                catalogue.task.take();

                match result {
                    Ok(values) => {
                        catalogue
                            .values
                            .extend(values.into_iter().map(|value| (value.id, value)));
                        drop(catalogue);
                        data.set_catalogue_state(SharedString::new());
                        controller.render();
                        controller.request_catalogue();
                    }
                    Err(_) => {
                        data.set_catalogue_state("Some filters couldn’t be loaded.".into());
                    }
                }
            },
        ));
    }

    fn render(&self) {
        self.render_changes(false);
    }

    fn render_changes(&self, changed: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MyListsData>();
        let kind = if data.get_tab() == 1 {
            AniListKind::Manga
        } else {
            AniListKind::Anime
        };
        let search = data.get_search().trim().to_lowercase();
        let entries = self.entries.rows();
        let catalogue = self.catalogue.borrow();
        let metadata = |entry: &AniListEntry| {
            i32::try_from(entry.key.id.get())
                .ok()
                .and_then(|id| catalogue.values.get(&id))
        };
        let custom = entries
            .iter()
            .flat_map(|entry| &entry.custom_lists)
            .collect::<BTreeSet<_>>();
        let mut groups = vec![SharedString::from("All lists")];

        groups.extend(
            STATUS
                .iter()
                .map(|status| SharedString::from(status_label(*status, kind))),
        );
        groups.extend(
            custom
                .iter()
                .map(|label| SharedString::from(label.as_str())),
        );

        let group = usize::try_from(data.get_group())
            .unwrap_or_default()
            .min(groups.len() - 1);

        let selected = self.facets.borrow();
        let adult = data.get_include_adult();
        let mut facet_values: [BTreeSet<String>; 6] = Default::default();

        for entry in entries.iter() {
            if let Some(meta) = metadata(entry)
                && (adult || meta.is_adult != Some(true))
            {
                each_facet(meta, |index, value| {
                    facet_values[index].insert(value.to_owned());
                });
            }
        }

        let mut options = self.facet_options.borrow_mut();

        for (index, values) in facet_values.into_iter().enumerate() {
            options[index] = if index == 5 {
                values.into_iter().rev().collect()
            } else {
                values.into_iter().collect()
            };
        }

        let filters = (0..7)
            .map(|filter| {
                if let Some(index) = facet_index(filter) {
                    let mut values = options[index].clone();

                    if let Some(choice) = &selected[index]
                        && !values.contains(choice)
                    {
                        values.push(choice.clone());
                    }

                    let selection = selected[index]
                        .as_ref()
                        .and_then(|choice| values.iter().position(|name| name == choice))
                        .map_or(0, |index| index as i32 + 1);

                    options[index] = values.clone();
                    ListFilter {
                        options: ModelRc::from(
                            std::iter::once(FACET_LABELS[index].into())
                                .chain(values.into_iter().map(SharedString::from))
                                .collect::<Vec<_>>()
                                .as_slice(),
                        ),
                        selection,
                    }
                } else {
                    ListFilter {
                        options: ModelRc::from(SORT_LABELS.map(SharedString::from).as_slice()),
                        selection: data.get_sort(),
                    }
                }
            })
            .collect::<Vec<_>>();

        let matches = |entry: &AniListEntry| {
            let media = metadata(entry);
            matches_facets(media, &selected, adult)
                && (search.is_empty()
                    || title(entry).to_lowercase().contains(&search)
                    || entry
                        .media
                        .as_ref()
                        .and_then(|media| media.original_title.as_ref())
                        .is_some_and(|title| title.to_lowercase().contains(&search)))
        };
        let sort = data.get_sort();
        let candidates = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches(entry))
            .collect::<Vec<_>>();
        let mut sections = Vec::new();
        let mut covers = CoverSlots::new();
        let columns = data.get_columns().max(1) as usize;
        let previous = (changed && ui.global::<crate::Motion>().get_on())
            .then(|| grid_positions(&data.get_sections(), columns));
        let mut lines = 0;

        let mut append = |label: &str, mut entries: Vec<(usize, &AniListEntry)>| {
            if entries.is_empty() {
                return;
            }

            let previous_group = previous.as_ref().and_then(|groups| groups.get(label));

            entries.sort_by_cached_key(|(_, entry)| sort_key(entry, metadata(entry), sort));

            let rows = entries
                .into_iter()
                .map(|(index, entry)| {
                    let meta = metadata(entry);
                    let mut row = list_card(index, entry, meta);

                    row.previous_slot = previous_group
                        .and_then(|group| group.slots.get(&row.media_id).copied())
                        .unwrap_or(-1);
                    row.cover = self.ctx.cards.artwork.cached(&row.cover_url);
                    row
                })
                .collect::<Vec<_>>();
            let model = Rc::new(VecModel::from(rows));

            for (index, row) in model.iter().enumerate() {
                if !row.cover_url.is_empty() {
                    covers
                        .entry(row.cover_url.to_string())
                        .or_default()
                        .push((model.clone(), index));
                }
            }

            let group_shift = previous_group.map_or(0, |old| old.group - sections.len() as i32);
            let line_shift = previous_group.map_or(0, |old| old.lines - lines);

            lines += model.row_count().div_ceil(columns) as i32;
            sections.push(ListSection {
                name: label.into(),
                line_shift,
                group_shift,
                entries: ModelRc::from(model),
            });
        };

        for (index, status) in STATUS.iter().enumerate() {
            if group == 0 || group == index + 1 {
                append(
                    status_label(*status, kind),
                    candidates
                        .iter()
                        .copied()
                        .filter(|(_, entry)| {
                            entry.status == *status && !entry.hidden_from_status_lists
                        })
                        .collect(),
                );
            }
        }
        for (index, label) in custom.iter().enumerate() {
            if group == 0 || group == 1 + STATUS.len() + index {
                append(
                    label,
                    candidates
                        .iter()
                        .copied()
                        .filter(|(_, entry)| entry.custom_lists.contains(label))
                        .collect(),
                );
            }
        }

        let empty = sections.is_empty();

        *self.covers.borrow_mut() = covers;
        data.set_has_entries(!entries.is_empty());
        data.set_active_filters(selected.iter().flatten().count() as i32 + i32::from(adult));
        if previous.is_some() {
            data.set_move_revision(data.get_move_revision().wrapping_add(1));
        }
        data.set_groups(ModelRc::from(groups.as_slice()));
        data.set_filters(ModelRc::from(filters.as_slice()));
        data.set_sections(ModelRc::from(sections.as_slice()));
        self.sync_focus(&ui);
        if !data.get_editing() {
            data.set_page_notice(match (empty, entries.is_empty()) {
                (false, _) => Notice::default(),
                (true, false) => notice::note(
                    NoticeKind::NoMatch,
                    "No titles match these filters",
                    "Clear the filters to see the whole list.",
                    "Clear filters",
                    NoticeAct::Filters,
                ),
                (true, true) if data.get_tab() == 1 => notice::empty(
                    "Your manga list is empty",
                    "Add manga you are reading or want to read.",
                    "Browse manga",
                    NoticeAct::Discover,
                ),
                (true, true) => notice::empty(
                    "Your anime list is empty",
                    "Add anime you are watching or want to watch.",
                    "Discover anime",
                    NoticeAct::Discover,
                ),
            });
            self.sync_focus(&ui);
        }
    }

    fn sync_focus(&self, ui: &AppWindow) {
        let data = ui.global::<MyListsData>();
        let columns = usize::try_from(data.get_columns().max(1)).unwrap_or(1);
        let sections = data.get_sections();

        let rows = std::iter::once(Row::new(focus::row(0), Flow::Horizontal, focus::indexed(2)))
            .chain(sections.iter().enumerate().flat_map(|(group, section)| {
                let entries = section
                    .entries
                    .iter()
                    .map(|item| item.index)
                    .collect::<Vec<_>>();
                entries
                    .chunks(columns)
                    .enumerate()
                    .map(|(line, entries)| {
                        Row::new(
                            focus::row(1 + group as i32 * 100_000 + line as i32),
                            Flow::Horizontal,
                            focus::keyed(entries.iter().copied()),
                        )
                    })
                    .collect::<Vec<_>>()
            }));

        self.focus.borrow_mut().set_rows(rows);
        notice::offer(&self.focus, ui, &data.get_page_notice());
    }

    fn open_entry(&self, index: i32) {
        let entries = self.entries.rows();
        let Some(entry) = usize::try_from(index)
            .ok()
            .and_then(|index| entries.get(index))
        else {
            return;
        };

        self.ctx.open(match entry.key.kind {
            AniListKind::Anime => Page::Title(TitleKey::AniList(entry.key.id)),
            AniListKind::Manga => Page::MangaTitle(entry.key.id),
        });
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
                .position(|status| *status == entry.status)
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
                self.notice(&crate::text::explain(&error));
                return;
            }
        };

        match self.profile.anilist_edit(self.scope.get(), key, patch) {
            Ok(_) => self.close_editor(),
            Err(error) => self.notice(&crate::text::explain(&error)),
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
    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner != 1 {
            return None;
        }

        let entries = self.entries.rows();
        let entry = entries.get(usize::try_from(id).ok()?)?;
        Some(match entry.key.kind {
            AniListKind::Anime => Page::Title(TitleKey::AniList(entry.key.id)),
            AniListKind::Manga => Page::MangaTitle(entry.key.id),
        })
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let index = focus::item_value(focus);

        if focus.row == focus::row(0) {
            ui.global::<MyListsData>().invoke_tab_selected(index);
        } else {
            self.open_entry(index);
        }
        true
    }

    fn artwork(&self, url: &str, image: &Image) {
        if let Some(rows) = self.covers.borrow().get(url) {
            for (model, index) in rows {
                if let Some(mut row) = model.row_data(*index) {
                    row.cover = image.clone();
                    model.set_row_data(*index, row);
                }
            }
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<MyListsData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MyListsData>().set_scroll(saved.scroll);
        }
    }

    fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<MyListsData>().get_filters_open()
        {
            ui.global::<MyListsData>().set_filters_open(false);
            ui.invoke_reclaim_keys();
            return true;
        }

        if self.selected.get().is_none() {
            return false;
        }

        self.close_editor();

        true
    }

    fn key(&self, ui: &AppWindow, pressed: &crate::keys::Pressed) -> Option<bool> {
        if ui.global::<MyListsData>().get_filters_open() {
            if matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Dismiss | akaru_focus::Intent::Back)
            ) {
                return Some(self.back());
            }
            return Some(true);
        }
        if self.selected.get().is_some()
            && matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Dismiss | akaru_focus::Intent::Back)
            )
        {
            self.close_editor();
            return Some(true);
        }

        if matches!(pressed.character(), Some('e' | 'E'))
            && self.selected.get().is_none()
            && let Some(focus) = self.focus.borrow().focus()
            && focus.section == self.focus.borrow().content()
            && focus.row != focus::row(0)
        {
            ui.global::<MyListsData>().set_editor_anchored(false);
            self.edit(focus::item_value(focus));
            return Some(true);
        }
        None
    }
}

fn facet_index(filter: i32) -> Option<usize> {
    match filter {
        0 | 1 => Some(filter as usize),
        3..=6 => Some(filter as usize - 1),
        _ => None,
    }
}

fn season_label(season: AniListSeason) -> &'static str {
    match season {
        AniListSeason::Winter => "Winter",
        AniListSeason::Spring => "Spring",
        AniListSeason::Summer => "Summer",
        AniListSeason::Fall => "Fall",
    }
}

fn release_year(meta: &AniListCardMedia) -> Option<i32> {
    meta.season_year
        .or_else(|| meta.start_date.as_ref().and_then(|date| date.year))
}

fn each_facet(meta: &AniListCardMedia, mut value: impl FnMut(usize, &str)) {
    for genre in &meta.genres {
        value(0, genre);
    }
    for tag in &meta.tags {
        if tag.is_general_spoiler != Some(true) && tag.is_media_spoiler != Some(true) {
            value(1, &tag.name);
        }
    }
    if let Some(format) = meta.format {
        value(
            2,
            match format {
                AniListFormat::Tv => "TV",
                AniListFormat::TvShort => "TV short",
                AniListFormat::Movie => "Movie",
                AniListFormat::Special => "Special",
                AniListFormat::Ova => "OVA",
                AniListFormat::Ona => "ONA",
                AniListFormat::Music => "Music",
                AniListFormat::Manga => "Manga",
                AniListFormat::Novel => "Novel",
                AniListFormat::OneShot => "One-shot",
            },
        );
    }
    if let Some(status) = meta.status {
        value(
            3,
            match status {
                AniListReleaseStatus::Finished => "Finished",
                AniListReleaseStatus::Releasing => "Releasing",
                AniListReleaseStatus::NotYetReleased => "Not yet released",
                AniListReleaseStatus::Cancelled => "Cancelled",
                AniListReleaseStatus::Hiatus => "Hiatus",
            },
        );
    }
    if let Some(season) = meta.season {
        value(4, season_label(season));
    }
    if let Some(year) = release_year(meta) {
        value(5, &year.to_string());
    }
}

fn matches_facets(
    meta: Option<&AniListCardMedia>,
    facets: &[Option<String>; 6],
    adult: bool,
) -> bool {
    if !adult && meta.is_some_and(|meta| meta.is_adult == Some(true)) {
        return false;
    }

    let mut matched = facets.each_ref().map(Option::is_none);

    if let Some(meta) = meta {
        each_facet(meta, |index, value| {
            matched[index] |= facets[index].as_deref() == Some(value);
        });
    }
    matched.into_iter().all(|matched| matched)
}

fn sort_key(
    entry: &AniListEntry,
    metadata: Option<&AniListCardMedia>,
    sort: i32,
) -> (std::cmp::Reverse<Option<i64>>, String, u32) {
    let key = match sort {
        1 => None,
        2 => Some(i64::from(entry.progress)),
        3 => entry.updated_at.map(|time| time.unix_millis()),
        4 => entry.created_at.map(|time| time.unix_millis()),
        5 => metadata.and_then(release_year).map(i64::from),
        _ => Some(i64::from(entry.score_raw)),
    };
    (
        std::cmp::Reverse(key),
        title(entry).to_lowercase(),
        entry.key.id.get(),
    )
}

fn prefer_list_cover<'a>(
    extra_large: Option<&'a str>,
    large: Option<&'a str>,
    cached: Option<&'a str>,
    medium: Option<&'a str>,
) -> &'a str {
    [extra_large, large, cached, medium]
        .into_iter()
        .flatten()
        .find(|url| !url.is_empty())
        .unwrap_or_default()
}

fn list_card(index: usize, entry: &AniListEntry, meta: Option<&AniListCardMedia>) -> ListRow {
    let total = entry
        .media
        .as_ref()
        .and_then(|media| match entry.key.kind {
            AniListKind::Anime => media.episodes,
            AniListKind::Manga => media.chapters,
        })
        .filter(|total| *total > 0);
    let year = meta.and_then(release_year);
    let caption = match (meta.and_then(|meta| meta.season), year) {
        (Some(season), Some(year)) => format!("{} {year}", season_label(season)),
        (None, Some(year)) => year.to_string(),
        _ => String::new(),
    };
    let cached = entry
        .media
        .as_ref()
        .and_then(|media| media.cover_url.as_deref());
    let image = meta.and_then(|meta| meta.cover_image.as_ref());

    let cover_url = prefer_list_cover(
        image.and_then(|art| art.extra_large.as_deref()),
        image.and_then(|art| art.large.as_deref()),
        cached,
        image.and_then(|art| art.medium.as_deref()),
    );
    let detail = total.map_or_else(
        || entry.progress.to_string(),
        |total| format!("{}/{total}", entry.progress),
    );

    let name = title(entry);
    let alternative = entry
        .media
        .as_ref()
        .and_then(|media| media.original_title.as_deref())
        .filter(|alt| *alt != name.as_str())
        .unwrap_or_default();

    ListRow {
        media_id: entry.key.id.get() as i32,
        previous_slot: -1,
        index: i32::try_from(index).unwrap_or(i32::MAX),
        name: name.into(),
        caption: caption.into(),
        cover: Image::default(),
        cover_url: cover_url.into(),
        show_progress: total.is_some() || entry.progress > 0,
        score_value: i32::from(entry.score_raw),
        alt_title: alternative.into(),
        banner_url: meta
            .and_then(|media| media.banner_image.as_deref())
            .unwrap_or_default()
            .into(),
        detail: detail.into(),
        score: if entry.score_raw == 0 {
            SharedString::new()
        } else {
            format!("{:.1}", f32::from(entry.score_raw) / 10.0).into()
        },
        progress: total.map_or(0.0, |total| {
            (entry.progress.min(total) as f32) / total as f32
        }),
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
        .copied()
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
        completed_at: Some(parse_date(&draft.completed, "finish date")?),
        ..AniListEntryPatch::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_motion_uses_media_ids_and_preserves_partial_rows_across_groups() {
        let section = |name: &str, ids: &[i32]| ListSection {
            name: name.into(),
            entries: ModelRc::from(
                ids.iter()
                    .map(|&media_id| ListRow {
                        media_id,
                        ..Default::default()
                    })
                    .collect::<Vec<_>>()
                    .as_slice(),
            ),
            ..Default::default()
        };
        let model = ModelRc::from(
            [
                section("In progress", &[5, 6, 8]),
                section("Favorites", &[8, 6]),
            ]
            .as_slice(),
        );
        let positions = grid_positions(&model, 2);

        assert_eq!(positions["In progress"].slots[&8], 2);
        assert_eq!(positions["Favorites"].slots[&8], 0);
        assert_eq!(positions["Favorites"].lines, 2);
        assert_eq!(positions["Favorites"].group, 1);
        assert!(!positions["In progress"].slots.contains_key(&7));
    }

    #[test]
    fn large_art_replaces_cached_thumbnails_without_dropping_fallbacks() {
        assert_eq!(
            prefer_list_cover(Some("extra"), Some("large"), Some("cached"), Some("medium")),
            "extra"
        );
        assert_eq!(
            prefer_list_cover(Some(""), Some("large"), Some("cached"), Some("medium")),
            "large"
        );
        assert_eq!(
            prefer_list_cover(None, None, Some("cached"), Some("medium")),
            "cached"
        );
    }
}
