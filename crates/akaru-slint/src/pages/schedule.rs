mod feed;

use std::{
    cell::{Cell, RefCell},
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
    time::Duration,
};

use akaru_app::{
    CalendarPreferences, ReleaseFilter, SchedulePart, SearchScope, TimeRange, Timestamp, WeekStart,
    anilist_rate_limit_status,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, Target};
use jiff::{ToSpan, ZonedDateTime, civil::Date, tz::TimeZone};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use tokio::time::Instant;

use self::feed::{Feed, Release};
use crate::{
    AppWindow, CalendarCellEntry, CalendarDayCell, Ids, Notice, NoticeAct, NoticeKind,
    ReminderData, ScheduleData,
    artwork::Kind,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, Saved, notice, search},
    reminders, text,
};

const CELL_COUNT: usize = 42;
const DAYS_AHEAD: i64 = 30;
const DAY_LIMIT: usize = 8;
const WORTH_HIDING: usize = 4;
const PARTS: [SchedulePart; 3] = [
    SchedulePart::AllAnime,
    SchedulePart::Following,
    SchedulePart::Popular,
];

pub struct ScheduleController {
    ctx: Rc<Context>,
    weak: Weak<Self>,
    focus: RefCell<PageFocus>,
    anchor: Cell<Date>,
    preferences: Cell<CalendarPreferences>,
    feed: RefCell<Feed>,
    expanded: RefCell<BTreeSet<usize>>,
    pictures: RefCell<BTreeMap<String, Vec<(bool, usize)>>>,
    generation: Cell<u64>,
    pending: RefCell<Option<tokio::task::AbortHandle>>,
    preference_write: RefCell<Option<tokio::task::JoinHandle<()>>>,
    timer: Timer,
    loading: Cell<bool>,
    more_follows: Cell<bool>,
}

impl ScheduleController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let controller = Rc::new_cyclic(|weak| Self {
            ctx: ctx.clone(),
            weak: weak.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_schedule()),
                Exit::ToRail,
            )),
            anchor: Cell::new(ZonedDateTime::now().date()),
            preferences: Cell::new(ctx.app.calendar_preferences().unwrap_or_default()),
            feed: RefCell::default(),
            expanded: RefCell::default(),
            pictures: RefCell::default(),
            generation: Cell::new(0),
            pending: RefCell::default(),
            preference_write: RefCell::default(),
            timer: Timer::default(),
            loading: Cell::new(false),
            more_follows: Cell::new(false),
        });
        let data = ui.global::<ScheduleData>();

        data.set_settings_open(false);
        ui.global::<ReminderData>().set_offered(false);
        controller.sync_preferences_ui(ui);
        controller.connect(ui);
        controller.load_month();
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<ScheduleData>();
        let weak = Rc::downgrade(self);

        data.on_step(move |delta| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let compact = ui.global::<ScheduleData>().get_compact();
                let anchor = controller.anchor.get();
                let offset = if compact {
                    delta.weeks()
                } else {
                    delta.months()
                };

                if let Ok(date) = anchor.checked_add(offset) {
                    controller.navigate(date, compact);
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_go_today(move || {
            if let Some(controller) = weak.upgrade() {
                controller.navigate(ZonedDateTime::now().date(), true);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_set_part(move |index| {
            if let Some(controller) = weak.upgrade()
                && let Some(part) = PARTS.get(index as usize)
            {
                controller.update_preferences(|prefs| prefs.part = *part);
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
                && let Some(date) = controller.dates().get(index as usize)
            {
                controller.navigate(*date, true);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_expand(move |index| {
            if let Some(controller) = weak.upgrade() {
                controller.expanded.borrow_mut().insert(index as usize);
                controller.render();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_need_art(move |aired, index| {
            if let Some(controller) = weak.upgrade()
                && !controller.ctx.sample.get()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let data = ui.global::<ScheduleData>();
                let rows = if aired {
                    data.get_aired()
                } else {
                    data.get_agenda()
                };
                if let Some(entry) = rows.row_data(index as usize)
                    && entry.artwork.size().width == 0
                {
                    controller
                        .ctx
                        .cards
                        .artwork
                        .request(&entry.artwork_url, Kind::Still);
                }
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

        data.on_layout_changed(move || {
            if let Some(controller) = weak.upgrade() {
                controller.sync_focus_rows();
            }
        });
    }

    fn dates(&self) -> [Date; CELL_COUNT] {
        let date = self.anchor.get();
        grid_dates(date.year(), date.month(), self.preferences.get().week_start)
    }

    fn navigate(&self, date: Date, select: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ScheduleData>();
        let before = self.anchor.replace(date);
        let same = (date.year(), date.month()) == (before.year(), before.month());

        if !same {
            self.load_month();
        }

        let index = self
            .dates()
            .iter()
            .position(|day| *day == date)
            .unwrap_or_default() as i32;

        data.set_week(index / 7);
        if select {
            data.set_selected_day(index);
            data.set_jump(data.get_jump().wrapping_add(1));
            if date == ZonedDateTime::now().date() && !data.get_compact() {
                data.set_scroll(0.0);
            }
        }
    }

    fn update_preferences(&self, update: impl FnOnce(&mut CalendarPreferences)) {
        let before = self.preferences.get();
        let mut prefs = before;

        update(&mut prefs);
        if prefs == before {
            return;
        }
        self.preferences.set(prefs);
        if let Some(ui) = self.ctx.ui.upgrade() {
            self.sync_preferences_ui(&ui);
        }
        if before.week_start != prefs.week_start
            || before.part != prefs.part
            || (before.release_filter != prefs.release_filter
                && prefs.part != SchedulePart::Popular)
        {
            self.load_month();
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
        let prefs = self.preferences.get();
        let data = ui.global::<ScheduleData>();

        data.set_part(prefs.part as i32);
        data.set_release_filter(i32::try_from(prefs.release_filter.index()).unwrap_or(0));
        data.set_week_start(match prefs.week_start {
            WeekStart::Monday => 0,
            WeekStart::Sunday => 1,
        });
        data.set_show_watched_marks(prefs.show_watched_marks);
        data.set_show_still_images(prefs.show_still_images);
    }

    fn load_month(&self) {
        self.stop();
        self.feed.replace(Feed::default());
        self.expanded.borrow_mut().clear();
        self.loading.set(true);
        self.more_follows.set(false);
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<ScheduleData>();

            data.set_scroll(0.0);
            data.set_selected_day(-1);
        }
        self.render();
        self.request(false);
    }

    fn stop(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.timer.stop();
        if let Some(task) = self.pending.borrow_mut().take() {
            task.abort();
        }
    }

    fn request(&self, online: bool) {
        let generation = self.generation.get();
        let anchor = self.anchor.get();
        let prefs = self.preferences.get();
        let weak = self.weak.clone();
        let app = self.ctx.app.clone();

        let task = self.ctx.spawn(
            async move { feed::load(&app, prefs, anchor, online).await },
            move |feed| {
                let Some(controller) = weak.upgrade().filter(|c| c.generation.get() == generation)
                else {
                    return;
                };

                controller.pending.borrow_mut().take();

                let refresh = !online
                    && !controller.ctx.is_offline()
                    && (prefs.part != SchedulePart::Following || feed.tracked > 0);

                let paused = online
                    && feed.partial
                    && prefs.part == SchedulePart::AllAnime
                    && anilist_rests();

                controller
                    .loading
                    .set((refresh || paused) && feed.releases.is_empty());
                controller.more_follows.set(refresh || paused);
                if feed.tracked > 0 {
                    reminders::offer_once(&controller.ctx);
                }
                controller.feed.replace(feed);
                controller.render();
                if let Some(ui) = controller.ctx.ui.upgrade() {
                    let data = ui.global::<ScheduleData>();
                    if data.get_selected_day() >= 0 {
                        data.set_jump(data.get_jump().wrapping_add(1));
                    }
                }
                if refresh || paused {
                    controller.request(true);
                }
            },
        );

        self.pending.replace(Some(task));
    }

    fn render(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let prefs = self.preferences.get();
        let anchor = self.anchor.get();
        let dates = self.dates();
        let now = ZonedDateTime::now();
        let today = now.date();
        let millis = now.timestamp().as_millisecond();
        let feed = self.feed.borrow();
        let data = ui.global::<ScheduleData>();
        let mut agenda = BTreeMap::<usize, Vec<usize>>::new();
        let mut past = Vec::new();
        let mut counts = [0; CELL_COUNT];
        let mut month_count = 0;
        let mut next = None;
        let mut deadline = today
            .tomorrow()
            .map(date_midnight_timestamp)
            .map_or(i64::MAX, Timestamp::unix_millis);

        for (id, release) in feed.releases.iter().enumerate() {
            let Ok(day) = dates.binary_search(&release.date) else {
                continue;
            };

            counts[day] += 1;

            let in_month = release.date.month() == anchor.month();

            if in_month {
                month_count += 1;
            }

            let aired = if release.day_only {
                release.date < today
            } else {
                release.time <= millis
            };
            if aired {
                if in_month {
                    past.push(id);
                }
            } else if in_month
                || (anchor.month() == today.month()
                    && anchor.year() == today.year()
                    && release.date > today)
            {
                agenda.entry(day).or_default().push(id);
                if !release.day_only {
                    deadline = deadline.min(release.time);
                }
                if next.is_none_or(|old: usize| {
                    priority(release, millis) < priority(&feed.releases[old], millis)
                }) {
                    next = Some(id);
                }
            }
        }

        let week_count = dates
            .iter()
            .rposition(|d| d.month() == anchor.month())
            .unwrap_or(34)
            / 7
            + 1;
        let weekdays: [SharedString; 7] =
            std::array::from_fn(|i| dates[i].strftime("%a").to_string().into());
        let cells = dates
            .iter()
            .enumerate()
            .map(|(index, date)| {
                let days = date.since(today).map(|s| s.get_days()).unwrap_or_default();
                CalendarDayCell {
                    day_number: date.day().to_string().into(),
                    date_label: format_day_heading(*date).into(),
                    brief: date.strftime("%a").to_string().into(),
                    weekday: date
                        .strftime(if date.month() == anchor.month() {
                            "%A"
                        } else {
                            "%a, %b"
                        })
                        .to_string()
                        .into(),
                    relative: match days {
                        0 => "Today".into(),
                        1 => "Tomorrow".into(),
                        n if n > 1 => format!("In {n} days").into(),
                        _ => SharedString::default(),
                    },
                    in_month: date.month() == anchor.month(),
                    is_today: *date == today,
                    entry_count: counts[index],
                }
            })
            .collect::<Vec<_>>();

        let mut rows = Vec::new();
        let expanded = self.expanded.borrow();

        for (day, mut ids) in agenda {
            let total = ids.len();

            if !expanded.contains(&day) {
                shortlist(&mut ids, &feed.releases);
            }

            let more = total > ids.len();
            let last = ids.len() - 1;

            for (position, id) in ids.into_iter().enumerate() {
                let mut row = self.row(&feed.releases[id], id, day, false);

                row.time_digits = digits(&feed.releases[id].clock);
                row.first = position == 0;
                row.last = position == last && !more;
                rows.push(row);
            }
            if more {
                rows.push(CalendarCellEntry {
                    day: day as i32,
                    show_all: total as i32,
                    ..Default::default()
                });
            }
        }
        past.sort_by_key(|&id| {
            let release = &feed.releases[id];
            (release.watched, Reverse(release.time))
        });

        let mut seen: BTreeSet<_> = rows.iter().map(|entry| entry.day).collect();

        let aired = past
            .into_iter()
            .map(|id| {
                let release = &feed.releases[id];
                let day = dates.binary_search(&release.date).unwrap_or_default();

                let mut row = self.row(release, id, day, false);

                row.first = seen.insert(day as i32);
                row.detail = format!(
                    "{} · {}{}{}",
                    release.episode,
                    release.date.strftime("%a %-d"),
                    if row.marks.is_empty() { "" } else { " · " },
                    row.marks
                )
                .into();
                row
            })
            .collect::<Vec<_>>();

        let loading = self.loading.get();
        let unknown = month_count == 0 && (feed.partial || self.ctx.is_offline());

        let quiet = if loading {
            ""
        } else if month_count == 0 && rows.is_empty() {
            if unknown || (prefs.part == SchedulePart::Following && feed.tracked == 0) {
                ""
            } else {
                "No releases this month."
            }
        } else if anchor.year() == today.year()
            && anchor.month() == today.month()
            && !rows.iter().any(|entry| dates[entry.day as usize] == today)
        {
            if dates
                .binary_search(&today)
                .is_ok_and(|index| counts[index] > 0)
            {
                "Nothing else airs today."
            } else if rows
                .first()
                .is_some_and(|entry| Some(dates[entry.day as usize]) != today.tomorrow().ok())
            {
                "Nothing airs today or tomorrow."
            } else {
                "Nothing airs today."
            }
        } else {
            ""
        };

        data.set_quiet(quiet.into());
        data.set_loading(loading);
        data.set_next_expected(loading && dates.last().is_some_and(|last| *last >= today));
        data.set_grid_start(grid_position(dates[0]));
        data.set_month_label(format_month_label(anchor.year(), anchor.month()).into());
        data.set_weekday_labels(ModelRc::new(VecModel::from(weekdays.to_vec())));
        data.set_week_count(week_count as i32);
        data.set_week((dates.binary_search(&anchor).unwrap_or_default() / 7) as i32);
        data.set_days(ModelRc::new(VecModel::from(cells)));
        data.set_status_line(if loading {
            SharedString::default()
        } else {
            summary((!unknown).then_some(month_count), &feed, prefs.part).into()
        });
        {
            let mut pictures = self.pictures.borrow_mut();

            pictures.clear();
            for (past, list) in [(false, &rows), (true, &aired)] {
                for (index, row) in list.iter().enumerate() {
                    if !row.artwork_url.is_empty() && row.artwork.size().width == 0 {
                        pictures
                            .entry(row.artwork_url.to_string())
                            .or_default()
                            .push((past, index));
                    }
                }
            }
        }
        data.set_agenda(ModelRc::new(VecModel::from(rows)));
        data.set_aired(ModelRc::new(VecModel::from(aired)));

        let featured = next.map(|id| {
            let release = &feed.releases[id];
            let day = dates.binary_search(&release.date).unwrap_or_default();

            let mut row = self.row(release, id, day, true);
            let when = if release.date == today {
                "Today".to_owned()
            } else {
                release.date.strftime("%A, %b %-d").to_string()
            };

            row.detail = format!(
                "{} · {when}{}{}",
                release.episode,
                if release.day_only { "" } else { ", " },
                release.clock
            )
            .into();
            row
        });

        data.set_next(featured.unwrap_or_default());
        self.timer.stop();
        if let Some(id) = next {
            let release = &feed.releases[id];

            data.set_countdown(countdown(release, millis).into());

            let weak = self.weak.clone();
            if release.day_only {
                let delay = Duration::from_millis((deadline - millis).max(60_000) as u64);

                self.timer.start(TimerMode::SingleShot, delay, move || {
                    if let Some(controller) = weak.upgrade() {
                        controller.render();
                    }
                });
            } else {
                self.timer
                    .start(TimerMode::Repeated, Duration::from_secs(60), move || {
                        let Some(controller) = weak.upgrade() else {
                            return;
                        };
                        let now = ZonedDateTime::now();
                        let time = now.timestamp().as_millisecond();
                        if time >= deadline || today != now.date() {
                            controller.render();
                        } else if let Some(ui) = controller.ctx.ui.upgrade() {
                            ui.global::<ScheduleData>().set_countdown(
                                countdown(&controller.feed.borrow().releases[id], time).into(),
                            );
                        }
                    });
            }
        }

        let note = if loading {
            Notice::default()
        } else if self.ctx.is_offline() {
            notice::offline()
        } else if self.more_follows.get() {
            Notice::default()
        } else if feed.partial {
            notice::failed("Some releases")
        } else if prefs.part == SchedulePart::Following && feed.tracked == 0 {
            if feed.signed_in {
                notice::empty(
                    "Follow a show to see its episodes here",
                    "",
                    "Discover anime",
                    NoticeAct::Discover,
                )
            } else {
                notice::note(
                    NoticeKind::Setup,
                    "Connect AniList to see shows you follow",
                    "",
                    "Connect AniList",
                    NoticeAct::Accounts,
                )
            }
        } else {
            Notice::default()
        };

        data.set_notice(note.clone());
        notice::offer(&self.focus, &ui, &note);
        self.sync_focus_rows();
    }

    fn picture(&self, release: &Release, kind: Kind) -> String {
        let store = &self.ctx.cards.artwork;

        [
            &release.art.backdrop,
            &release.wide_art,
            &release.art.poster,
        ]
        .into_iter()
        .flatten()
        .map(|url| match &release.key {
            Some(key) if !url.starts_with("https://") && !url.starts_with("http://") => {
                store.key(key, Some(url), kind)
            }
            _ => url.clone(),
        })
        .find(|url| !store.is_absent(url))
        .unwrap_or_default()
    }

    fn row(&self, release: &Release, id: usize, day: usize, feature: bool) -> CalendarCellEntry {
        let prefs = self.preferences.get();
        let kind = if feature { Kind::Banner } else { Kind::Still };

        let key = if feature || prefs.show_still_images {
            self.picture(release, kind)
        } else {
            String::new()
        };

        let artwork = if feature && !self.ctx.sample.get() {
            self.ctx.cards.artwork.image(&key, kind)
        } else {
            self.ctx.cards.artwork.cached(&key)
        };
        let watched = prefs.show_watched_marks && release.watched;
        let mut marks = release.marks.clone();

        if watched {
            if !marks.is_empty() {
                marks.push_str(" · ");
            }
            marks.push_str("Watched");
        }
        CalendarCellEntry {
            id: id as i32,
            day: day as i32,
            title: release.title.as_str().into(),
            episode_label: release.episode.as_str().into(),
            time_label: release.clock.as_str().into(),
            tag: release.tag.into(),
            marks: marks.into(),
            watched,
            artwork_url: key.into(),
            artwork,
            ..Default::default()
        }
    }

    fn sync_focus_rows(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ScheduleData>();
        let mut rows = Vec::new();

        let mut add = |row, count, flow| {
            if count > 0 {
                rows.push(Row::new(focus::row(row), flow, focus::indexed(count)));
            }
        };

        add(1, 7, Flow::Horizontal);
        if !data.get_next().title.is_empty() {
            add(2, 1, Flow::Horizontal);
        }

        let weeks = if data.get_compact() {
            1
        } else {
            data.get_week_count()
        };

        for week in 0..weeks {
            add(3 + week, 7, Flow::Horizontal);
        }
        add(9, data.get_agenda().row_count(), Flow::Vertical);

        let columns = data.get_columns().max(1) as usize;
        let count = data.get_aired().row_count();

        for row in 0..count.div_ceil(columns) {
            add(
                10 + row as i32,
                (count - row * columns).min(columns),
                Flow::Horizontal,
            );
        }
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

    fn open_entry(&self, index: usize) {
        if let Some(release) = self.feed.borrow().releases.get(index) {
            let page = release
                .key
                .clone()
                .map(Page::Title)
                .unwrap_or_else(|| search::query_page(&release.title, SearchScope::All));

            self.ctx.open(page);
        }
    }
}

impl Controller for ScheduleController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner != 7 {
            return None;
        }

        let feed = self.feed.borrow();
        let release = feed.releases.get(usize::try_from(id).ok()?)?;

        release.key.clone().map(Page::Title)
    }

    fn title_preview(&self, id: akaru_app::AniListId) -> Option<akaru_app::Card> {
        let feed = self.feed.borrow();
        let entry = feed
            .releases
            .iter()
            .filter_map(|release| release.anime.as_ref())
            .find(|entry| entry.anilist_id == Some(id))?;
        Some(release_card(entry, akaru_app::TitleKey::AniList(id)))
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let item = focus::item_value(focus);
        let data = ui.global::<ScheduleData>();
        let row = focus.row.0 as i32;

        match row {
            1 => match item {
                0..=2 => data.invoke_set_part(item),
                3 => data.invoke_step(-1),
                4 => data.invoke_go_today(),
                5 => data.invoke_step(1),
                6 => self.toggle_settings(ui),
                _ => return false,
            },
            2 => data.invoke_open_entry(data.get_next().id),
            3..=8 => data.invoke_open_day(
                (if data.get_compact() {
                    data.get_week()
                } else {
                    row - 3
                }) * 7
                    + item,
            ),
            9 => {
                if let Some(entry) = data.get_agenda().row_data(item as usize) {
                    if entry.show_all > 0 {
                        data.invoke_expand(entry.day);
                    } else {
                        data.invoke_open_entry(entry.id);
                    }
                }
            }
            10.. => {
                let index = (row - 10) * data.get_columns() + item;
                if let Some(entry) = data.get_aired().row_data(index as usize) {
                    data.invoke_open_entry(entry.id);
                }
            }
            _ => return false,
        }
        true
    }

    fn retry(&self) -> bool {
        self.load_month();
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<ScheduleData>();

        if !data.get_settings_open() {
            return None;
        }

        let index = data.get_overlay_focus();
        let count = 9;

        match pressed.routed().intent {
            Some(Intent::Dismiss | Intent::Back) => {
                self.close_settings(ui);
            }
            Some(Intent::Move(direction)) => {
                let step = match direction {
                    Direction::Up | Direction::Left => -1,
                    Direction::Down | Direction::Right => 1,
                };

                data.set_overlay_focus((index + step).rem_euclid(count));
            }
            Some(Intent::Activate) => match index {
                0..=4 => data.invoke_set_release_filter(index),
                5..=6 => data.invoke_set_week_start(index - 5),
                7 => data.invoke_toggle_watched_marks(),
                8 => data.invoke_toggle_still_images(),
                _ => {}
            },
            _ => {}
        }
        Some(true)
    }

    fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<ScheduleData>().get_settings_open()
        {
            self.close_settings(&ui);
            return true;
        }
        false
    }

    fn artwork(&self, url: &str, image: &Image) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<ScheduleData>();
        let mut next = data.get_next();

        if next.artwork_url == url {
            next.artwork = image.clone();
            data.set_next(next);
        }
        if let Some(positions) = self.pictures.borrow_mut().remove(url) {
            for (past, index) in positions {
                let rows = if past {
                    data.get_aired()
                } else {
                    data.get_agenda()
                };
                if let Some(mut row) = rows.row_data(index) {
                    row.artwork = image.clone();
                    rows.set_row_data(index, row);
                }
            }
        }
    }

    fn artwork_absent(&self, url: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let store = &self.ctx.cards.artwork;
        let data = ui.global::<ScheduleData>();
        let feed = self.feed.borrow();
        let mut next = data.get_next();

        if next.artwork_url == url
            && let Some(release) = feed.releases.get(next.id as usize)
        {
            let other = self.picture(release, Kind::Banner);

            next.artwork = store.image(&other, Kind::Banner);
            next.artwork_url = other.into();
            data.set_next(next);
        }

        let positions = self.pictures.borrow_mut().remove(url);

        for (past, index) in positions.into_iter().flatten() {
            let rows = if past {
                data.get_aired()
            } else {
                data.get_agenda()
            };
            let Some(mut row) = rows.row_data(index) else {
                continue;
            };
            let Some(release) = feed.releases.get(row.id as usize) else {
                continue;
            };
            let other = self.picture(release, Kind::Still);

            row.artwork = store.cached(&other);
            if row.artwork.size().width == 0 && !other.is_empty() {
                self.pictures
                    .borrow_mut()
                    .entry(other.clone())
                    .or_default()
                    .push((past, index));
            }
            row.artwork_url = other.into();
            rows.set_row_data(index, row);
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
        self.stop();
    }
}

fn anilist_rests() -> bool {
    anilist_rate_limit_status()
        .borrow()
        .is_some_and(|rate| rate.until > Instant::now())
}

fn digits(clock: &str) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        clock
            .chars()
            .map(|c| c.to_string().into())
            .collect::<Vec<_>>(),
    ))
}

fn shortlist(ids: &mut Vec<usize>, releases: &[Release]) {
    let mut ranked = ids.clone();

    ranked.sort_by_key(|&id| Reverse(releases[id].popularity));

    let mut kept = ranked
        .into_iter()
        .enumerate()
        .filter(|&(position, id)| position < DAY_LIMIT || releases[id].followed)
        .map(|(_, id)| id)
        .collect::<Vec<_>>();

    if ids.len() - kept.len() < WORTH_HIDING {
        return;
    }

    kept.sort_by_key(|&id| releases[id].time);
    *ids = kept;
}

fn priority(release: &Release, now: i64) -> (bool, i64, Reverse<u32>) {
    (
        !(release.followed && release.time - now <= 86_400_000),
        release.time,
        Reverse(release.popularity),
    )
}

fn countdown(release: &Release, now: i64) -> String {
    if release.day_only {
        return "Next release".into();
    }

    let seconds = (release.time - now) / 1000;
    let mut value = format!("Next · in {}", text::until(seconds));

    if seconds >= 86400 && seconds % 86400 >= 3600 {
        value.push_str(&format!(", {}", text::until(seconds % 86400)));
    }
    value
}

fn summary(count: Option<usize>, feed: &Feed, part: SchedulePart) -> String {
    let mut parts = Vec::new();

    if part == SchedulePart::Following && (count.is_some() || feed.tracked > 0) {
        parts.push(text::count(
            feed.tracked,
            "show you follow",
            "shows you follow",
        ));
    }
    parts.extend(count.map(|count| {
        if part == SchedulePart::Popular {
            text::count(count, "release this month", "releases this month")
        } else {
            text::count(count, "episode this month", "episodes this month")
        }
    }));
    if feed.delayed > 0 {
        parts.push(format!("{} on hold", feed.delayed));
    }
    parts.join(" · ")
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

pub(crate) fn coming_days(now: &ZonedDateTime) -> TimeRange {
    let today = now.date();

    TimeRange::new(
        date_midnight_timestamp(today),
        date_midnight_timestamp(today.checked_add(DAYS_AHEAD.days()).unwrap_or(today)),
    )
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
        server_copy: None,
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

#[cfg(test)]
mod presentation_tests {
    use akaru_app::ArtworkSet;

    use super::*;

    fn release(hour: i64, popularity: u32, followed: bool) -> Release {
        Release {
            title: String::new(),
            key: None,
            anime: None,
            episode: String::new(),
            tag: "Sub",
            time: 3_600_000 * hour,
            day_only: false,
            date: Date::constant(2026, 12, 23),
            clock: String::new(),
            art: ArtworkSet::default(),
            wide_art: None,
            followed,
            popularity,
            watched: false,
            marks: String::new(),
        }
    }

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
    fn busy_days_keep_followed_titles_and_sort_the_best_eight_by_time() {
        let releases = (0..23)
            .map(|id| release(id, id as u32, id == 2))
            .collect::<Vec<_>>();
        let mut ids = (0..23).collect::<Vec<_>>();

        shortlist(&mut ids, &releases);

        assert_eq!(ids, [2, 15, 16, 17, 18, 19, 20, 21, 22]);
    }

    #[test]
    fn a_day_shows_every_release_when_only_a_few_would_be_hidden() {
        let releases = (0..12)
            .map(|id| release(id, id as u32, false))
            .collect::<Vec<_>>();
        let mut few = (0..11).collect::<Vec<_>>();
        let mut many = (0..12).collect::<Vec<_>>();

        shortlist(&mut few, &releases);
        shortlist(&mut many, &releases);

        assert_eq!(few, (0..11).collect::<Vec<_>>());
        assert_eq!(many, (4..12).collect::<Vec<_>>());
    }

    #[test]
    fn next_card_prefers_followed_releases_within_a_day_then_breaks_ties_by_popularity() {
        let first = release(1, 200, false);

        assert!(priority(&release(24, 1, true), 0) < priority(&first, 0));
        assert!(priority(&release(25, 1, true), 0) > priority(&first, 0));
        assert!(priority(&release(1, 100, false), 0) > priority(&first, 0));
        assert_eq!(
            countdown(&release(55, 1, false), 0),
            "Next · in 2 days, 7 hours"
        );
    }

    #[test]
    fn schedule_summary_does_not_expose_cache_state() {
        let feed = Feed {
            tracked: 201,
            delayed: 1,
            ..Default::default()
        };

        assert_eq!(
            summary(Some(4), &feed, SchedulePart::Following),
            "201 shows you follow · 4 episodes this month · 1 on hold"
        );
        assert_eq!(
            summary(Some(1), &Feed::default(), SchedulePart::Popular),
            "1 release this month"
        );
    }

    #[test]
    fn schedule_summary_never_counts_what_could_not_load() {
        let feed = Feed {
            tracked: 201,
            ..Default::default()
        };

        assert_eq!(
            summary(None, &feed, SchedulePart::Following),
            "201 shows you follow"
        );
        assert_eq!(summary(None, &feed, SchedulePart::AllAnime), "");
        assert_eq!(summary(None, &Feed::default(), SchedulePart::Following), "");
    }
}
