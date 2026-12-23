use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

use akaru_app::{
    CalendarPreferences, CalendarSnapshot, ReleaseFilter, ReleaseKind, ResolvedCalendarEntry,
    TimeRange, Timestamp, WeekStart, merge_and_filter,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, Target};
use jiff::{Timestamp as JiffTimestamp, ToSpan, ZonedDateTime, civil::Date, tz::TimeZone};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, CalendarCellEntry, CalendarDayCell, Ids, Notice, NoticeAct, NoticeKind,
    ScheduleData,
    artwork::Kind,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, Saved, notice},
};

const CELL_COUNT: usize = 42;
const UPCOMING_HORIZON_DAYS: i64 = 30;
const UPCOMING_LIMIT: usize = 24;
const RECENT_LIMIT: usize = 3;
const RECENT_ROW: i32 = 10;

const HEADER_ROW: i32 = 1;
const CALENDAR_ROW_BASE: i32 = 2;
const UPCOMING_ROW: i32 = 8;
const CONNECT_ROW: i32 = 9;

pub struct ScheduleController {
    ctx: Rc<Context>,
    weak: Weak<Self>,
    focus: RefCell<PageFocus>,
    year: Cell<i16>,
    month: Cell<i8>,
    preferences: RefCell<CalendarPreferences>,
    raw_entries: RefCell<Vec<ResolvedCalendarEntry>>,
    rendered_entries: RefCell<Vec<ResolvedCalendarEntry>>,
    selected_day: Cell<Option<usize>>,
    generation: Cell<u64>,
    pending: RefCell<Option<tokio::task::AbortHandle>>,
    preference_write: RefCell<Option<tokio::task::JoinHandle<()>>>,
    snapshot_meta: RefCell<SnapshotMeta>,
}

#[derive(Clone, Default)]
struct SnapshotMeta {
    anilist_signed_in: bool,
    tracked_count: usize,
    last_updated: Option<Timestamp>,
    delayed_indefinitely: usize,
}

impl ScheduleController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let now = ZonedDateTime::now();
        let preferences = ctx.app.calendar_preferences().unwrap_or_default();

        let controller = Rc::new_cyclic(|weak| Self {
            ctx: ctx.clone(),
            weak: weak.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_schedule()),
                Exit::ToRail,
            )),
            year: Cell::new(now.year()),
            month: Cell::new(now.month()),
            preferences: RefCell::new(preferences),
            raw_entries: RefCell::new(Vec::new()),
            rendered_entries: RefCell::new(Vec::new()),
            selected_day: Cell::new(None),
            generation: Cell::new(0),
            pending: RefCell::new(None),
            preference_write: RefCell::new(None),
            snapshot_meta: RefCell::new(SnapshotMeta::default()),
        });

        let data = ui.global::<ScheduleData>();

        data.set_settings_open(false);
        data.set_day_modal_open(false);
        data.set_scroll(0.0);
        controller.sync_preferences_ui(ui);
        controller.connect(ui);
        controller.load_month(false);

        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<ScheduleData>();

        let weak = Rc::downgrade(self);

        data.on_prev_month(move || {
            if let Some(controller) = weak.upgrade() {
                controller.shift_month(-1);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_next_month(move || {
            if let Some(controller) = weak.upgrade() {
                controller.shift_month(1);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_go_today(move || {
            if let Some(controller) = weak.upgrade() {
                let now = ZonedDateTime::now();

                controller.year.set(now.year());
                controller.month.set(now.month());
                controller.load_month(false);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_refresh(move || {
            if let Some(controller) = weak.upgrade() {
                controller.load_month(true);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_set_release_filter(move |index| {
            if let Some(controller) = weak.upgrade()
                && let Some(filter) = usize::try_from(index)
                    .ok()
                    .and_then(ReleaseFilter::from_index)
            {
                controller.update_preferences(|prefs| prefs.release_filter = filter);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_set_week_start(move |index| {
            if let Some(controller) = weak.upgrade() {
                let start = if index == 1 {
                    WeekStart::Sunday
                } else {
                    WeekStart::Monday
                };

                controller.update_preferences(|prefs| prefs.week_start = start);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_watched_marks(move || {
            if let Some(controller) = weak.upgrade() {
                controller.update_preferences(|prefs| {
                    prefs.show_watched_marks = !prefs.show_watched_marks;
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_still_images(move || {
            if let Some(controller) = weak.upgrade() {
                controller.update_preferences(|prefs| {
                    prefs.show_still_images = !prefs.show_still_images;
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_settings(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                controller.toggle_settings(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_settings(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                controller.close_settings(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_day(move |index| {
            if let Some(controller) = weak.upgrade()
                && let Ok(index) = usize::try_from(index)
            {
                controller.open_day_modal(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_day_modal(move || {
            if let Some(controller) = weak.upgrade() {
                controller.close_day_modal();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_entry(move |id| {
            if let Some(controller) = weak.upgrade()
                && let Ok(index) = usize::try_from(id)
            {
                controller.open_entry(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_accounts(move || {
            if let Some(controller) = weak.upgrade() {
                controller.ctx.open(Page::Accounts);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_layout_changed(move || {
            if let Some(controller) = weak.upgrade() {
                controller.sync_focus_rows();
            }
        });
    }

    fn shift_month(&self, delta: i32) {
        let mut year = i32::from(self.year.get());
        let mut month = i32::from(self.month.get()) + delta;

        while month < 1 {
            month += 12;
            year -= 1;
        }
        while month > 12 {
            month -= 12;
            year += 1;
        }

        self.year
            .set(i16::try_from(year).unwrap_or(self.year.get()));
        self.month
            .set(i8::try_from(month).unwrap_or(self.month.get()));
        self.close_day_modal();
        self.load_month(false);
    }

    fn update_preferences(&self, update: impl FnOnce(&mut CalendarPreferences)) {
        let before = *self.preferences.borrow();
        let mut prefs = before;

        update(&mut prefs);
        if prefs == before {
            return;
        }

        *self.preferences.borrow_mut() = prefs;

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.sync_preferences_ui(&ui);
        }

        if before.week_start != prefs.week_start {
            self.close_day_modal();
            self.load_month(false);
        } else {
            self.render();
        }

        if let Some(profile) = self.ctx.app.active_profile() {
            let app = self.ctx.app.clone();
            let previous = self.preference_write.borrow_mut().take();
            let write = self.ctx.runtime.spawn(async move {
                if let Some(previous) = previous {
                    let _ = previous.await;
                }

                let _ = app.set_calendar_preferences(profile.id, prefs).await;
            });

            *self.preference_write.borrow_mut() = Some(write);
        }
    }

    fn sync_preferences_ui(&self, ui: &AppWindow) {
        let prefs = *self.preferences.borrow();
        let data = ui.global::<ScheduleData>();

        data.set_release_filter(i32::try_from(prefs.release_filter.index()).unwrap_or(0));
        data.set_week_start(match prefs.week_start {
            WeekStart::Monday => 0,
            WeekStart::Sunday => 1,
        });
        data.set_show_watched_marks(prefs.show_watched_marks);
        data.set_show_still_images(prefs.show_still_images);
    }

    fn fetch_ranges(&self) -> Vec<TimeRange> {
        let dates = grid_dates(
            self.year.get(),
            self.month.get(),
            self.preferences.borrow().week_start,
        );
        let today = ZonedDateTime::now().date();
        let upcoming_end = today
            .checked_add(UPCOMING_HORIZON_DAYS.days())
            .unwrap_or(today);
        let grid = TimeRange::new(
            date_midnight_timestamp(dates[0]),
            date_midnight_timestamp(
                dates[CELL_COUNT - 1]
                    .tomorrow()
                    .unwrap_or(dates[CELL_COUNT - 1]),
            ),
        );

        let upcoming = TimeRange::new(
            date_midnight_timestamp(today.checked_sub(7.days()).unwrap_or(today)),
            date_midnight_timestamp(upcoming_end),
        );

        if grid.start <= upcoming.end && upcoming.start <= grid.end {
            vec![TimeRange::new(
                grid.start.min(upcoming.start),
                grid.end.max(upcoming.end),
            )]
        } else {
            vec![grid, upcoming]
        }
    }

    fn load_month(&self, force: bool) {
        if let Some(task) = self.pending.borrow_mut().take() {
            task.abort();
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        let generation = self.generation.get() + 1;
        let ranges = self.fetch_ranges();
        let app = self.ctx.app.clone();
        let cache_ranges = ranges.clone();
        let weak = self.weak.clone();
        let data = ui.global::<ScheduleData>();
        let has_entries = !self.raw_entries.borrow().is_empty();

        self.generation.set(generation);
        data.set_loading(!has_entries);
        data.set_refreshing(has_entries);
        self.render();

        let task = self.ctx.spawn(
            async move { app.calendar_cached(&cache_ranges) },
            move |result| {
                let Some(controller) = weak
                    .upgrade()
                    .filter(|controller| controller.generation.get() == generation)
                else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<ScheduleData>();
                let offline = controller.ctx.offline.get();

                if let Ok(snapshot) = result {
                    controller.apply_snapshot(snapshot);
                }

                let has_cache = controller.snapshot_meta.borrow().last_updated.is_some();
                let has_titles = controller.snapshot_meta.borrow().tracked_count > 0;
                let should_refresh = !offline && has_titles;

                data.set_loading(should_refresh && !has_cache);
                controller.notify(if should_refresh {
                    Notice::default()
                } else if offline && !has_cache {
                    notice::offline()
                } else if !has_titles && !data.get_anilist_signed_in() {
                    notice::note(
                        NoticeKind::Setup,
                        "Your schedule is empty",
                        "Connect AniList to see new episodes from your lists.",
                        "Connect AniList",
                        NoticeAct::Accounts,
                    )
                } else if !has_titles {
                    notice::empty(
                        "Your schedule is empty",
                        "Episodes appear here when you follow a show that is airing.",
                        "Discover anime",
                        NoticeAct::Discover,
                    )
                } else {
                    Notice::default()
                });
                data.set_refreshing(should_refresh && has_cache);
                controller.sync_focus_rows();

                if should_refresh {
                    controller.refresh_month(ranges, generation, force);
                }
            },
        );

        *self.pending.borrow_mut() = Some(task);
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<ScheduleData>().set_notice(notice.clone());
            notice::offer(&self.focus, &ui, &notice);
        }
    }

    fn refresh_month(&self, ranges: Vec<TimeRange>, generation: u64, force: bool) {
        let app = self.ctx.app.clone();
        let weak = self.weak.clone();

        let task = self.ctx.spawn(
            async move { app.calendar(&ranges, force).await },
            move |result| {
                let Some(controller) = weak
                    .upgrade()
                    .filter(|controller| controller.generation.get() == generation)
                else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<ScheduleData>();

                data.set_loading(false);
                data.set_refreshing(false);
                controller.pending.borrow_mut().take();

                match result {
                    Ok(snapshot) => controller.apply_snapshot(snapshot),
                    Err(error) => {
                        controller.notify(notice::partly(
                            "New episodes couldn’t be loaded",
                            "The schedule",
                            &error,
                        ));
                    }
                }
            },
        );

        *self.pending.borrow_mut() = Some(task);
    }

    fn apply_snapshot(&self, snapshot: CalendarSnapshot) {
        *self.snapshot_meta.borrow_mut() = SnapshotMeta {
            anilist_signed_in: snapshot.anilist_signed_in,
            tracked_count: snapshot.tracked_count,
            last_updated: snapshot.last_updated,
            delayed_indefinitely: snapshot.delayed_indefinitely,
        };
        *self.raw_entries.borrow_mut() = snapshot.entries;
        self.render();
    }

    fn render(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        let prefs = *self.preferences.borrow();
        let year = self.year.get();
        let month = self.month.get();

        let dates = grid_dates(year, month, prefs.week_start);
        let today = ZonedDateTime::now().date();
        let raw = self.raw_entries.borrow();

        let resolved = merge_and_filter(raw.iter(), |item| &item.entry, None, prefs.release_filter);

        let tz = TimeZone::system();
        let mut by_date: BTreeMap<Date, Vec<CalendarCellEntry>> = BTreeMap::new();
        let mut upcoming = Vec::new();
        let mut recent = Vec::new();
        let now_ms = Timestamp::now().unix_millis();
        let recent_start = today
            .checked_sub(7.days())
            .map(date_midnight_timestamp)
            .map_or(now_ms, Timestamp::unix_millis);
        let upcoming_end = today
            .checked_add(UPCOMING_HORIZON_DAYS.days())
            .map(date_midnight_timestamp)
            .map_or(now_ms, Timestamp::unix_millis);
        let mut month_entry_count = 0usize;

        for (index, item) in resolved.iter().enumerate() {
            let local_dt = JiffTimestamp::from_millisecond(item.entry.air_time.unix_millis())
                .map(|stamp| stamp.to_zoned_datetime(tz.clone()));
            let Ok(zoned) = local_dt else {
                continue;
            };
            let date = zoned.date();
            let artwork_url = self.artwork_key(
                item,
                item.entry
                    .artwork
                    .poster
                    .as_deref()
                    .or(item.entry.artwork.backdrop.as_deref()),
                Kind::Cover,
            );
            let artwork = self.image(&artwork_url, Kind::Cover);

            let bg_url = self.artwork_key(
                item,
                item.entry
                    .artwork
                    .backdrop
                    .as_deref()
                    .or(item.entry.artwork.poster.as_deref()),
                Kind::Banner,
            );
            let aired_at = item.entry.air_time.unix_millis();
            let is_upcoming =
                (now_ms..upcoming_end).contains(&aired_at) && upcoming.len() < UPCOMING_LIMIT;
            let is_recent =
                (recent_start..now_ms).contains(&aired_at) && !item.watched && !item.entry.delayed;

            let cell_entry = CalendarCellEntry {
                id: i32::try_from(index).unwrap_or(-1),
                title: item.entry.title.as_str().into(),
                episode_label: format!("Episode {}", item.entry.episode_number).into(),
                time_label: format_entry_time(&zoned, today).into(),
                tag: item.entry.release_kind.tag().into(),
                release_kind: match item.entry.release_kind {
                    ReleaseKind::Sub => 0,
                    ReleaseKind::Dub => 1,
                    ReleaseKind::Recording => 2,
                },
                delayed: item.entry.delayed,
                premiere: item.entry.flags.premiere,
                finale: item.entry.flags.finale,
                watched: item.watched,
                resolvable: item.resolvable,
                artwork_url: artwork_url.clone().into(),
                artwork,
                feature_url: bg_url.clone().into(),
                feature: if is_upcoming || is_recent {
                    self.image(&bg_url, Kind::Banner)
                } else {
                    self.ctx.cards.artwork.cached(&bg_url)
                },
            };

            if date.year() == year && date.month() == month {
                month_entry_count += 1;
            }

            if is_upcoming {
                upcoming.push(cell_entry.clone());
            }
            if is_recent {
                recent.push((aired_at, cell_entry.clone()));
            }
            by_date.entry(date).or_default().push(cell_entry);
        }

        recent.sort_by_key(|(air_time, _)| std::cmp::Reverse(*air_time));

        let recent = recent
            .into_iter()
            .take(RECENT_LIMIT)
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>();

        let mut day_cells = Vec::with_capacity(CELL_COUNT);

        for date in &dates {
            let entries = by_date.remove(date).unwrap_or_default();
            let entry_count = i32::try_from(entries.len()).unwrap_or(0);
            let more_count = entry_count.saturating_sub(4);
            let bg = if prefs.show_still_images {
                entries
                    .iter()
                    .find(|entry| !entry.feature_url.is_empty())
                    .map(|entry| self.image(&entry.feature_url, Kind::Banner))
                    .unwrap_or_default()
            } else {
                Image::default()
            };

            day_cells.push(CalendarDayCell {
                day_number: date.day().to_string().into(),
                date_label: format_day_heading(*date).into(),
                in_month: date.year() == year && date.month() == month,
                is_today: *date == today,
                entry_count,
                more_count,
                entries: ModelRc::new(VecModel::from(entries)),
                bg,
            });
        }

        *self.rendered_entries.borrow_mut() = resolved.into_iter().cloned().collect();

        let weekdays: [SharedString; 7] = match prefs.week_start {
            WeekStart::Monday => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
            WeekStart::Sunday => ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
        }
        .map(Into::into);
        let meta = self.snapshot_meta.borrow();
        let data = ui.global::<ScheduleData>();

        data.set_grid_start(grid_position(dates[0]));
        data.set_month_label(format_month_label(year, month).into());
        data.set_status_line(format_status_line(month_entry_count, &meta).into());
        data.set_weekday_labels(ModelRc::new(VecModel::from(weekdays.to_vec())));
        data.set_week_count(
            day_cells
                .iter()
                .rposition(|day| day.in_month)
                .map_or(6, |index| (index / 7 + 1) as i32),
        );
        data.set_days(ModelRc::new(VecModel::from(day_cells)));
        data.set_upcoming(ModelRc::new(VecModel::from(upcoming)));
        data.set_recent(ModelRc::new(VecModel::from(recent)));
        data.set_anilist_signed_in(meta.anilist_signed_in);
        data.set_tracked_count(i32::try_from(meta.tracked_count).unwrap_or(0));

        if let Some(selected) = self.selected_day.get() {
            self.populate_day_modal(&ui, selected);
        }

        self.sync_focus_rows();
    }

    fn artwork_key(&self, item: &ResolvedCalendarEntry, url: Option<&str>, kind: Kind) -> String {
        match (item.entry.title_key.as_ref(), url) {
            (Some(key), Some(path))
                if !path.starts_with("https://") && !path.starts_with("http://") =>
            {
                self.ctx.cards.artwork.key(key, Some(path), kind)
            }
            (_, url) => url.unwrap_or_default().to_owned(),
        }
    }

    fn image(&self, url: &str, kind: Kind) -> Image {
        if self.ctx.offline.get() {
            self.ctx.cards.artwork.cached(url)
        } else {
            self.ctx.cards.artwork.image(url, kind)
        }
    }

    fn sync_focus_rows(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        let data = ui.global::<ScheduleData>();
        let mut rows = Vec::new();

        if !data.get_anilist_signed_in() && !data.get_loading() && !data.get_bare() {
            rows.push(Row::new(
                focus::row(CONNECT_ROW),
                Flow::Horizontal,
                focus::indexed(1),
            ));
        }
        rows.push(Row::new(
            focus::row(HEADER_ROW),
            Flow::Horizontal,
            focus::indexed(5),
        ));

        if data.get_bare() {
            self.focus.borrow_mut().set_rows(rows);
            self.focus.borrow().sync(&ui);
            return;
        }

        if data.get_compact() {
            let days = data.get_days();
            let keys = days
                .iter()
                .enumerate()
                .filter(|(_, day)| day.entry_count > 0 || day.is_today)
                .filter_map(|(index, _)| i32::try_from(index).ok());

            rows.push(Row::new(
                focus::row(CALENDAR_ROW_BASE),
                Flow::Vertical,
                focus::keyed(keys),
            ));
        } else {
            for row in 0..data.get_week_count().clamp(4, 6) {
                rows.push(Row::new(
                    focus::row(CALENDAR_ROW_BASE + row),
                    Flow::Horizontal,
                    focus::indexed(7),
                ));
            }
        }

        let recent = data.get_recent();

        if recent.row_count() > 0 {
            rows.push(Row::new(
                focus::row(RECENT_ROW),
                Flow::Horizontal,
                focus::keyed(
                    recent
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.resolvable)
                        .map(|(index, _)| index as i32),
                ),
            ));
        }

        let upcoming = data.get_upcoming();
        let keys = upcoming
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.resolvable)
            .filter_map(|(index, _)| i32::try_from(index).ok());

        rows.push(Row::new(
            focus::row(UPCOMING_ROW),
            Flow::Horizontal,
            focus::keyed(keys),
        ));

        if self.focus.borrow_mut().set_rows(rows) {
            self.focus.borrow().sync(&ui);
        }
    }

    fn toggle_settings(&self, ui: &AppWindow) {
        let data = ui.global::<ScheduleData>();

        if data.get_settings_open() {
            self.close_settings(ui);
        } else {
            data.set_overlay_focus(data.get_release_filter());
            data.set_settings_open(true);
        }
    }

    fn close_settings(&self, ui: &AppWindow) {
        ui.global::<ScheduleData>().set_settings_open(false);
    }

    fn open_day_modal(&self, index: usize) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if index >= CELL_COUNT {
            return;
        }

        self.selected_day.set(Some(index));
        self.populate_day_modal(&ui, index);

        let data = ui.global::<ScheduleData>();

        data.set_overlay_focus(0);
        data.set_day_modal_open(true);
    }

    fn populate_day_modal(&self, ui: &AppWindow, index: usize) {
        let data = ui.global::<ScheduleData>();
        let days = data.get_days();

        if let Some(day) = slint::Model::row_data(&days, index) {
            data.set_day_modal_title(day.date_label);
            data.set_day_modal_entries(day.entries);
        }
    }

    fn close_day_modal(&self) {
        self.selected_day.set(None);

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<ScheduleData>().set_day_modal_open(false);
        }
    }

    fn open_entry(&self, index: usize) {
        let target = {
            let entries = self.rendered_entries.borrow();

            entries
                .get(index)
                .map(|item| (item.resolvable, item.entry.title_key.clone()))
        };

        let Some((resolvable, title_key)) = target else {
            return;
        };

        if resolvable && let Some(key) = title_key {
            self.close_day_modal();
            self.ctx.open(Page::Title(key));
        }
    }
}

impl Controller for ScheduleController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn title_preview(&self, id: akaru_app::AniListId) -> Option<akaru_app::Card> {
        let entries = self.rendered_entries.borrow();
        let release = entries.iter().find(|item| {
            item.resolvable && item.entry.title_key == Some(akaru_app::TitleKey::AniList(id))
        })?;
        Some(release_card(
            &release.entry,
            akaru_app::TitleKey::AniList(id),
        ))
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let item = focus::item_index(focus);
        let data = ui.global::<ScheduleData>();

        match focus.row.0 as i32 {
            HEADER_ROW => match item {
                0 => self.shift_month(-1),
                1 => data.invoke_go_today(),
                2 => self.shift_month(1),
                3 => self.load_month(true),
                4 => self.toggle_settings(ui),
                _ => return false,
            },
            CONNECT_ROW => self.ctx.open(Page::Accounts),
            row @ CALENDAR_ROW_BASE..=7 if !data.get_loading() => {
                let week = usize::try_from(row - CALENDAR_ROW_BASE).unwrap_or_default();

                self.open_day_modal(week * 7 + item);
            }
            row @ (RECENT_ROW | UPCOMING_ROW) => {
                let model = if row == RECENT_ROW {
                    data.get_recent()
                } else {
                    data.get_upcoming()
                };
                if let Some(entry) = model.row_data(item)
                    && let Ok(id) = usize::try_from(entry.id)
                {
                    self.open_entry(id);
                }
            }
            _ => return false,
        }

        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<ScheduleData>();
        let settings = data.get_settings_open();
        let day = data.get_day_modal_open();

        if !settings && !day {
            return None;
        }

        let index = data.get_overlay_focus();
        let entries = data.get_day_modal_entries();
        let count = if settings {
            9
        } else {
            i32::try_from(entries.row_count()).unwrap_or_default()
        };

        match pressed.routed().intent {
            Some(Intent::Dismiss | Intent::Back) => {
                self.close_settings(ui);
                self.close_day_modal();
            }
            Some(Intent::Move(direction)) => {
                let step = match direction {
                    Direction::Up | Direction::Left => -1,
                    Direction::Down | Direction::Right => 1,
                };

                if count > 0 {
                    data.set_overlay_focus((index + step).rem_euclid(count));
                }
            }
            Some(Intent::Activate) if settings => match index {
                0..=4 => data.invoke_set_release_filter(index),
                5..=6 => data.invoke_set_week_start(index - 5),
                7 => data.invoke_toggle_watched_marks(),
                8 => data.invoke_toggle_still_images(),
                _ => {}
            },
            Some(Intent::Activate) => {
                if let Ok(index) = usize::try_from(index)
                    && let Some(entry) = entries.row_data(index)
                    && let Ok(id) = usize::try_from(entry.id)
                {
                    self.open_entry(id);
                }
            }
            _ => {}
        }

        Some(true)
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };

        let data = ui.global::<ScheduleData>();

        if data.get_settings_open() {
            self.close_settings(&ui);
            return true;
        }

        if data.get_day_modal_open() {
            self.close_day_modal();
            return true;
        }

        false
    }

    fn artwork(&self, url: &str, image: &Image) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        let data = ui.global::<ScheduleData>();
        let days = data.get_days();
        let mut updated_days = Vec::with_capacity(days.row_count());
        let mut days_changed = false;

        for mut day in days.iter() {
            let mut needs_cover = data.get_show_still_images();
            let mut entries_changed = false;
            let mut entries = Vec::new();

            for mut entry in day.entries.iter() {
                if needs_cover && !entry.feature_url.is_empty() {
                    needs_cover = false;
                    if entry.feature_url == url {
                        day.bg = image.clone();
                        days_changed = true;
                    }
                }
                if entry.artwork_url == url {
                    entry.artwork = image.clone();
                    entries_changed = true;
                }
                if entry.feature_url == url {
                    entry.feature = image.clone();
                    entries_changed = true;
                }
                entries.push(entry);
            }

            if entries_changed {
                day.entries = ModelRc::new(VecModel::from(entries));
                days_changed = true;
            }

            updated_days.push(day);
        }

        if days_changed {
            data.set_days(ModelRc::new(VecModel::from(updated_days)));
        }

        let refresh = |model: ModelRc<CalendarCellEntry>| {
            let mut rows = Vec::with_capacity(model.row_count());
            let mut changed = false;

            for mut entry in model.iter() {
                if entry.artwork_url == url {
                    entry.artwork = image.clone();
                    changed = true;
                }
                if entry.feature_url == url {
                    entry.feature = image.clone();
                    changed = true;
                }
                rows.push(entry);
            }
            changed.then(|| ModelRc::new(VecModel::from(rows)))
        };

        if let Some(rows) = refresh(data.get_upcoming()) {
            data.set_upcoming(rows);
        }
        if let Some(rows) = refresh(data.get_recent()) {
            data.set_recent(rows);
        }

        if let Some(selected) = self.selected_day.get() {
            self.populate_day_modal(&ui, selected);
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<ScheduleData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<ScheduleData>().set_scroll(saved.scroll);
        }

        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }
    }

    fn leave(&self) {
        if let Some(task) = self.pending.borrow_mut().take() {
            task.abort();
        }
    }
}

fn grid_position(date: Date) -> i32 {
    i32::from(date.year()) * 366 + i32::from(date.day_of_year())
}

fn grid_dates(year: i16, month: i8, week_start: WeekStart) -> [Date; CELL_COUNT] {
    let first = Date::new(year, month, 1).unwrap_or(Date::constant(2026, 1, 1));
    let offset = match week_start {
        WeekStart::Monday => i64::from(first.weekday().to_monday_zero_offset()),
        WeekStart::Sunday => i64::from(first.weekday().to_sunday_zero_offset()),
    };

    let start = first.checked_sub(offset.days()).unwrap_or(first);

    std::array::from_fn(|index| {
        start
            .checked_add(i64::try_from(index).unwrap_or(0).days())
            .unwrap_or(start)
    })
}

pub(super) fn date_midnight_timestamp(date: Date) -> Timestamp {
    let millis = TimeZone::system()
        .to_zoned_datetime(date.at(0, 0, 0, 0))
        .map(|zoned| zoned.timestamp().as_millisecond())
        .unwrap_or(0);

    Timestamp::from_unix_millis(millis)
}

fn format_month_label(year: i16, month: i8) -> String {
    let name = match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Month",
    };

    format!("{name} {year}")
}

fn format_day_heading(date: Date) -> String {
    let weekday = match date.weekday() {
        jiff::civil::Weekday::Monday => "Monday",
        jiff::civil::Weekday::Tuesday => "Tuesday",
        jiff::civil::Weekday::Wednesday => "Wednesday",
        jiff::civil::Weekday::Thursday => "Thursday",
        jiff::civil::Weekday::Friday => "Friday",
        jiff::civil::Weekday::Saturday => "Saturday",
        jiff::civil::Weekday::Sunday => "Sunday",
    };
    let month = short_month(date.month());

    format!("{weekday}, {month} {}", date.day())
}

pub(super) fn short_month(month: i8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

pub(super) fn release_card(
    entry: &akaru_app::CalendarEntry,
    key: akaru_app::TitleKey,
) -> akaru_app::Card {
    akaru_app::Card {
        key,
        title: entry.title.clone(),
        kind: if entry.is_movie {
            akaru_app::TitleKind::Movie
        } else {
            akaru_app::TitleKind::Anime
        },
        year: 0,
        score: None,
        artwork: entry.artwork.clone(),
        genres: Vec::new(),
        episode_count: entry.total_episodes.unwrap_or_default(),
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        episode: None,
    }
}

pub(super) fn format_entry_time(zoned: &ZonedDateTime, today: Date) -> String {
    let date = zoned.date();
    let hm = format!("{:02}:{:02}", zoned.hour(), zoned.minute());

    if date == today {
        format!("Today {hm}")
    } else if today.tomorrow().is_ok_and(|tomorrow| date == tomorrow) {
        format!("Tomorrow {hm}")
    } else if today.yesterday().is_ok_and(|yesterday| date == yesterday) {
        format!("Yesterday {hm}")
    } else {
        format!("{} {} {hm}", short_month(date.month()), date.day())
    }
}

fn format_status_line(month_entries: usize, meta: &SnapshotMeta) -> String {
    let mut parts = Vec::new();

    if meta.tracked_count > 0 {
        parts.push(crate::text::count(
            meta.tracked_count,
            "title you follow",
            "titles you follow",
        ));
    }

    parts.push(crate::text::count(
        month_entries,
        "release this month",
        "releases this month",
    ));

    if meta.delayed_indefinitely > 0 {
        parts.push(format!("{} on hold", meta.delayed_indefinitely));
    }

    parts.join(" · ")
}

#[cfg(test)]
mod presentation_tests {
    use super::*;

    #[test]
    fn calendar_grid_moves_chronologically_across_year_and_week_boundaries() {
        let start = |year, month, day| grid_position(grid_dates(year, month, day)[0]);
        let december = start(2026, 12, WeekStart::Monday);
        let january = start(2027, 1, WeekStart::Monday);

        assert!(december < january);
        assert!(january > start(2027, 1, WeekStart::Sunday));
        assert!(january < start(2027, 2, WeekStart::Monday));
        assert_eq!(december, start(2026, 12, WeekStart::Monday));
    }

    #[test]
    fn schedule_summary_does_not_expose_cache_state() {
        let saved = SnapshotMeta {
            tracked_count: 201,
            last_updated: Some(Timestamp::from_unix_millis(1000)),
            delayed_indefinitely: 1,
            ..Default::default()
        };

        assert_eq!(
            format_status_line(4, &saved),
            "201 titles you follow · 4 releases this month · 1 on hold",
        );

        let single = SnapshotMeta {
            tracked_count: 1,
            delayed_indefinitely: 0,
            ..saved.clone()
        };

        assert_eq!(
            format_status_line(1, &single),
            "1 title you follow · 1 release this month",
        );

        let live = SnapshotMeta {
            last_updated: None,
            ..saved
        };

        assert_eq!(format_status_line(4, &live), format_status_line(4, &saved));
    }
}
