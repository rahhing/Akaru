use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use akaru_app::{
    AniListId, CalendarSnapshot, Card, ProfileId, ReleaseFilter, ReleaseKind,
    ResolvedCalendarEntry, TimeRange, Timestamp, ViewUpdate, merge_and_filter,
};
use jiff::{Timestamp as Instant, ToSpan, ZonedDateTime, tz::TimeZone};
use slint::{Timer, TimerMode};

use super::*;
use crate::{
    catalog::{self, Aired},
    loader,
    pages::schedule,
    shell::Shell,
};

const ROW: i32 = 41;
const LIMIT: usize = 20;
const DAYS: i64 = 30;

pub(super) struct State {
    pub(super) rail: Rail,
    pub(super) retry: Cell<bool>,
    profile: Option<ProfileId>,
    discover: Weak<Shell>,
    pending: RefCell<Option<tokio::task::AbortHandle>>,
    schedule: RefCell<Option<Schedule>>,
    previews: RefCell<Vec<Card>>,
    rollover: Timer,
    left: Cell<bool>,
}

struct Schedule {
    filter: ReleaseFilter,
    tracked: CalendarSnapshot,
    saved: Option<catalog::Catalog>,
}

#[derive(Clone, Debug)]
pub(super) struct Release {
    anilist: Option<AniListId>,
    pub(super) card: Card,
    pub(super) episode: u32,
    pub(super) time: i64,
    pub(super) kind: ReleaseKind,
    pub(super) watched: bool,
}

impl Release {
    fn tracked(item: &ResolvedCalendarEntry) -> Option<Self> {
        let entry = &item.entry;
        let key = entry.title_key.clone()?;

        Some(Self {
            anilist: entry.anilist_id,
            card: schedule::release_card(entry, key),
            episode: entry.episode_number,
            time: entry.air_time.unix_millis(),
            kind: entry.release_kind,
            watched: item.watched,
        })
    }

    fn public(row: Aired) -> Option<Self> {
        let time = row.aired_at.checked_mul(1000)?;

        if row.episode == 0
            || row.title.id <= 0
            || row.title.title.trim().is_empty()
            || matches!(row.title.format.as_deref(), Some("MOVIE" | "TV_SHORT"))
        {
            return None;
        }

        let id = AniListId::new(row.title.id as u32);

        Some(Self {
            anilist: Some(id),
            card: crate::router::anilist_preview(row.title, id).0,
            episode: row.episode,
            time,
            kind: ReleaseKind::Sub,
            watched: false,
        })
    }
}

impl State {
    pub(super) fn new(ctx: &Context, discover: &Rc<Shell>) -> Self {
        Self {
            rail: Rail {
                row: focus::row(ROW),
                kind: None,
                library: None,
                empty: RefCell::new("Loading upcoming episodes…".into()),
                loading: Cell::new(true),
                failed: Cell::new(false),
                title: TodayRow::AiringNext.label().into(),
                model: DiffModel::new(),
                wide: DiffModel::new(),
            },
            retry: Cell::new(false),
            profile: ctx.app.active_profile().map(|p| p.id),
            discover: Rc::downgrade(discover),
            pending: RefCell::default(),
            schedule: RefCell::default(),
            previews: RefCell::default(),
            rollover: Timer::default(),
            left: Cell::new(false),
        }
    }

    pub(super) fn preview(&self, id: AniListId) -> Option<Card> {
        self.previews
            .borrow()
            .iter()
            .find(|c| c.key == TitleKey::AniList(id))
            .cloned()
    }

    pub(super) fn stop(&self) {
        self.left.set(true);
        self.rollover.stop();
        if let Some(task) = self.pending.borrow_mut().take() {
            task.abort();
        }
    }
}

fn range(now: &ZonedDateTime) -> TimeRange {
    let today = now.date();
    TimeRange::new(
        schedule::date_midnight_timestamp(today),
        schedule::date_midnight_timestamp(today.checked_add(DAYS.days()).unwrap_or(today)),
    )
}

fn tracked_releases(schedule: &Schedule, wanted: impl Fn(i64, bool) -> bool) -> Vec<Release> {
    let eligible = schedule.tracked.entries.iter().filter(|item| {
        let entry = &item.entry;
        item.resolvable
            && !entry.delayed
            && !entry.is_movie
            && entry.episode_number > 0
            && !entry.title.trim().is_empty()
            && entry.title_key.is_some()
            && wanted(entry.air_time.unix_millis(), item.watched)
    });

    merge_and_filter(eligible, |item| &item.entry, None, schedule.filter)
        .into_iter()
        .filter_map(Release::tracked)
        .collect()
}

fn public_releases(
    schedule: &Schedule,
    mut public: Vec<Aired>,
    wanted: impl Fn(i64, bool) -> bool,
) -> Vec<Release> {
    let known: HashMap<_, _> = schedule
        .tracked
        .entries
        .iter()
        .filter(|item| item.watched || item.entry.delayed)
        .filter_map(|item| Some(((item.entry.anilist_id?, item.entry.episode_number), item)))
        .collect();

    public.sort_by_key(|row| (row.aired_at, row.title.id, row.episode));
    public
        .into_iter()
        .filter_map(Release::public)
        .filter_map(|release| {
            let item = release
                .anilist
                .and_then(|id| known.get(&(id, release.episode)));

            if item.is_some_and(|item| item.entry.delayed) {
                return None;
            }

            let watched = item.is_some();

            wanted(release.time, watched).then_some(Release { watched, ..release })
        })
        .collect()
}

fn follows_own_titles(schedule: &Schedule, now: &ZonedDateTime) -> bool {
    schedule.filter == ReleaseFilter::DubOnly
        || !tracked_releases(schedule, upcoming_unwatched(now)).is_empty()
}

fn upcoming_unwatched(now: &ZonedDateTime) -> impl Fn(i64, bool) -> bool + Copy + use<> {
    let now_ms = now.timestamp().as_millisecond();
    let end = range(now).end.unix_millis();

    move |time, watched| time > now_ms && time < end && !watched
}

fn releases(schedule: &Schedule, public: Vec<Aired>, now: &ZonedDateTime) -> Vec<Release> {
    let wanted = upcoming_unwatched(now);
    let mut seen = HashSet::new();

    let rows = if follows_own_titles(schedule, now) {
        tracked_releases(schedule, wanted)
    } else {
        public_releases(schedule, public, wanted)
    };

    rows.into_iter()
        .filter(|release| seen.insert(release.card.key.clone()))
        .take(LIMIT)
        .collect()
}

fn releases_from_today(
    schedule: &Schedule,
    public: impl FnOnce(i64) -> Vec<Aired>,
    now: &ZonedDateTime,
) -> Vec<Release> {
    let window = range(now);
    let (start, end) = (window.start.unix_millis(), window.end.unix_millis());

    let wanted = move |time, _| time >= start && time < end;
    let mut seen = HashSet::new();

    let rows = if follows_own_titles(schedule, now) {
        tracked_releases(schedule, wanted)
    } else {
        public_releases(schedule, public(start / 1000), wanted)
    };

    rows.into_iter()
        .filter(|release| {
            seen.insert((
                release.card.key.clone(),
                release.episode,
                release.kind == ReleaseKind::Dub,
            ))
        })
        .collect()
}

impl HomeController {
    pub(super) fn airing_rail(&self) -> HomeRail {
        let rail = &self.airing.rail;
        HomeRail {
            kind: if self.airing.retry.get() { 2 } else { 0 },
            ..self.poster_rail(rail, &rail.empty.borrow())
        }
    }

    pub(super) fn airing_active(&self) -> bool {
        !self.airing.left.get()
            && self.ctx.app.active_profile().map(|p| p.id) == self.airing.profile
            && self.layout.borrow().items().iter().any(|item| {
                item.visible && item.section == HomeSection::Today(TodayRow::AiringNext)
            })
    }

    pub(super) fn connect_airing(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<HomeData>();
        let weak = Rc::downgrade(self);

        data.on_schedule_updated(move || {
            if let Some(home) = weak.upgrade() {
                home.render_airing();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_retry_airing(move || {
            if let Some(home) = weak.upgrade()
                && home.airing.retry.get()
            {
                home.load_airing(true);
            }
        });
        self.load_airing(false);
    }

    fn load_airing(self: &Rc<Self>, retry: bool) {
        if !self.airing_active() || self.airing.pending.borrow().is_some() {
            return;
        }

        let app = self.ctx.app.clone();
        let offline = self.ctx.offline.get() || app.is_offline_mode();
        let filter = app
            .calendar_preferences()
            .unwrap_or_default()
            .release_filter;

        if retry
            && !offline
            && filter != ReleaseFilter::DubOnly
            && let Some(discover) = self.airing.discover.upgrade()
        {
            discover.load_discover(&self.ctx.runtime, loader::Source::AniList, true);
        }
        self.airing.schedule.replace(Some(Schedule {
            filter,
            tracked: CalendarSnapshot::default(),
            saved: None,
        }));

        let weak = Rc::downgrade(self);

        *self.airing.pending.borrow_mut() = Some(self.ctx.spawn(
            async move {
                let ranges = [range(&ZonedDateTime::now())];
                let saved = offline
                    .then(|| catalog::saved_schedule(&loader::cache_directory()))
                    .flatten();
                let connected = !offline
                    && app.tracking().is_ok_and(|tracking| {
                        matches!(
                            tracking.anilist_state(),
                            Ok(akaru_app::AniListAuthState::SignedIn { .. })
                        )
                    });

                let tracked = if !connected {
                    app.calendar_cached(&ranges)
                } else {
                    match tokio::time::timeout(
                        Duration::from_secs(12),
                        app.calendar(&ranges, retry),
                    )
                    .await
                    {
                        Ok(result) => result,
                        Err(_) => app.calendar_cached(&ranges),
                    }
                }
                .unwrap_or_default();
                Schedule {
                    tracked,
                    saved,
                    filter,
                }
            },
            move |result| {
                let Some(home) = weak.upgrade().filter(|home| home.airing_active()) else {
                    return;
                };

                home.airing.pending.borrow_mut().take();
                home.airing.schedule.replace(Some(result));
                home.render_airing();
            },
        ));
        self.render_airing();
    }

    pub(super) fn render_airing(self: &Rc<Self>) {
        if !self.airing_active() {
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let schedule = self.airing.schedule.borrow();
        let Some(schedule) = schedule.as_ref() else {
            return;
        };
        let now = ZonedDateTime::now();
        let seconds = now.timestamp().as_second();
        let offline = self.ctx.offline.get() || self.ctx.app.is_offline_mode();

        let (loading, available, public) = if schedule.filter == ReleaseFilter::DubOnly {
            (
                false,
                schedule.tracked.last_updated.is_some() || schedule.tracked.tracked_count == 0,
                vec![],
            )
        } else if offline {
            schedule
                .saved
                .as_ref()
                .map(|saved| (false, saved.schedule_available, saved.upcoming(seconds)))
                .unwrap_or_default()
        } else {
            self.airing
                .discover
                .upgrade()
                .map(|discover| discover.public_airings(seconds))
                .unwrap_or_default()
        };

        let loading = self.airing.pending.borrow().is_some() || (loading && !available);
        let upcoming = releases(schedule, public, &now);

        let from_today = if self.shows_day() {
            releases_from_today(
                schedule,
                |start| {
                    if offline {
                        schedule
                            .saved
                            .as_ref()
                            .map(|saved| saved.releases_since(start))
                            .unwrap_or_default()
                    } else {
                        self.airing
                            .discover
                            .upgrade()
                            .map(|discover| discover.public_releases_since(start))
                            .unwrap_or_default()
                    }
                },
                &now,
            )
        } else {
            Vec::new()
        };

        let empty = if !upcoming.is_empty() {
            ""
        } else if loading {
            "Loading upcoming episodes…"
        } else if available {
            "No upcoming episodes."
        } else if offline {
            "You’re offline. Connect to see upcoming episodes."
        } else {
            "Couldn’t load the schedule. Try again."
        };

        self.airing
            .retry
            .set(upcoming.is_empty() && !available && !loading && !offline);
        self.airing.rail.failed.set(self.airing.retry.get());
        self.airing.rail.empty.replace(empty.into());
        self.airing.rail.loading.set(loading && upcoming.is_empty());

        let zone = TimeZone::system();
        let discover = self.airing.discover.upgrade();

        let fetch = if offline || self.shows_day() {
            Fetch::Later
        } else {
            Fetch::Now
        };

        let posters = upcoming
            .iter()
            .filter_map(|row| {
                let when = Instant::from_millisecond(row.time)
                    .ok()?
                    .to_zoned_datetime(zone.clone());
                let mut poster = self.ctx.cards.poster(&row.card, fetch);

                if poster.banner.size().width == 0
                    && let Some(id) = row.anilist
                    && let Some(banner) =
                        discover.as_ref().and_then(|shell| shell.cached_banner(id))
                {
                    poster.banner = banner;
                    poster.has_banner = true;
                }

                let label = schedule::format_entry_time(&when, now.date());
                let suffix = if row.kind == ReleaseKind::Dub {
                    " · Dubbed"
                } else {
                    ""
                };

                poster.status_label = format!("Episode {}{suffix}", row.episode).into();
                poster.season = label.as_str().into();
                poster.format_line = label.into();
                poster.action = "View title".into();
                Some(poster)
            })
            .collect();

        self.airing.rail.model.apply(ViewUpdate::Snapshot(posters));
        self.airing.rollover.stop();
        if let Some(first) = upcoming.first() {
            let midnight = now
                .date()
                .tomorrow()
                .ok()
                .map(schedule::date_midnight_timestamp)
                .map_or(first.time, Timestamp::unix_millis);
            let now_ms = now.timestamp().as_millisecond();

            let next = if midnight > now_ms {
                first.time.min(midnight)
            } else {
                first.time
            };
            let delay = next - now_ms;
            let weak = Rc::downgrade(self);

            self.airing.rollover.start(
                TimerMode::SingleShot,
                Duration::from_millis(delay.max(1000) as u64),
                move || {
                    if let Some(home) = weak.upgrade() {
                        home.render_airing();
                    }
                },
            );
        }
        self.airing.previews.replace(
            upcoming
                .iter()
                .chain(&from_today)
                .map(|row| row.card.clone())
                .collect(),
        );
        if self.shows_day() {
            self.show_day(
                from_today,
                &now,
                if offline { Fetch::Later } else { Fetch::Now },
            );
        }
        self.display_layout(&ui.global::<HomeData>());
        self.rebuild();
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{CalendarEntry, CalendarSourceKind};

    use super::*;

    fn public(id: i32, episode: u32, at: i64) -> Aired {
        Aired {
            title: catalog::Title {
                id,
                title: format!("Title {id}"),
                ..Default::default()
            },
            episode,
            aired_at: at,
        }
    }

    fn tracked(id: u32, episode: u32, at: i64, kind: ReleaseKind) -> ResolvedCalendarEntry {
        let id = AniListId::new(id);
        ResolvedCalendarEntry {
            watched: false,
            resolvable: true,
            entry: CalendarEntry {
                title_key: Some(TitleKey::AniList(id)),
                anilist_id: Some(id),
                mal_id: None,
                title: format!("Tracked {}", id.get()),
                episode_number: episode,
                total_episodes: Some(12),
                air_time: Timestamp::from_unix_millis(at * 1000),
                release_kind: kind,
                flags: Default::default(),
                delayed: false,
                artwork: Default::default(),
                source: CalendarSourceKind::AniListAiring,
                is_movie: false,
            },
        }
    }

    fn fixture(entries: Vec<ResolvedCalendarEntry>) -> Schedule {
        Schedule {
            saved: None,
            filter: ReleaseFilter::Both,
            tracked: CalendarSnapshot {
                entries,
                ..Default::default()
            },
        }
    }

    #[test]
    fn public_schedule_is_bounded_and_advances_after_broadcast() {
        let now = ZonedDateTime::now();
        let at = now.timestamp().as_second();
        let mut rows = vec![
            public(1, 2, at + 3600),
            public(2, 7, at + 900),
            public(1, 1, at + 60),
            public(3, 2, at),
            public(4, 3, at - 20),
            public(0, 5, at + 180),
            public(7, 0, at + 300),
            public(8, 1, i64::MAX),
        ];
        let snapshot = fixture(vec![]);

        let first = releases(&snapshot, rows.clone(), &now);

        assert_eq!(first.iter().map(|r| r.episode).collect::<Vec<_>>(), [1, 7]);

        let later = now.checked_add(120.seconds()).unwrap();
        let next = releases(&snapshot, rows.clone(), &later);

        assert_eq!(next.iter().map(|r| r.episode).collect::<Vec<_>>(), [7, 2]);

        rows.extend((10..50).map(|id| public(id, 1, at + 7200)));

        assert_eq!(releases(&snapshot, rows, &now).len(), LIMIT);
    }

    #[test]
    fn tracked_schedule_respects_preferences_and_never_resurfaces_watched_or_delayed_episodes() {
        let now = ZonedDateTime::now();
        let at = now.timestamp().as_second();
        let mut snapshot = fixture(vec![
            tracked(1, 4, at + 600, ReleaseKind::Sub),
            tracked(1, 3, at + 720, ReleaseKind::Dub),
            tracked(2, 2, at + 60, ReleaseKind::Sub),
            tracked(3, 5, at + 180, ReleaseKind::Sub),
        ]);

        snapshot.tracked.entries[2].watched = true;
        snapshot.tracked.entries[3].entry.delayed = true;

        let other = vec![
            public(2, 2, at + 60),
            public(3, 5, at + 180),
            public(7, 1, at + 360),
        ];

        snapshot.filter = ReleaseFilter::PreferDub;

        let rows = releases(&snapshot, other.clone(), &now);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].episode, 3);
        assert_eq!(rows[0].kind, ReleaseKind::Dub);

        snapshot.filter = ReleaseFilter::SubOnly;

        assert_eq!(releases(&snapshot, other.clone(), &now)[0].episode, 4);

        snapshot.tracked.entries.drain(..2);

        let fallback = releases(&snapshot, other.clone(), &now);

        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].card.key, TitleKey::AniList(AniListId::new(7)));

        snapshot.filter = ReleaseFilter::DubOnly;

        assert!(releases(&snapshot, other, &now).is_empty());
    }

    #[test]
    fn the_day_keeps_what_already_aired_and_what_was_watched() {
        let midnight = ZonedDateTime::now().start_of_day().unwrap();
        let now = midnight.checked_add(12.hours()).unwrap();
        let at = midnight.timestamp().as_second();
        let hour = 3600;

        let mut snapshot = fixture(vec![
            tracked(1, 4, at + 2 * hour, ReleaseKind::Sub),
            tracked(1, 5, at + 14 * hour, ReleaseKind::Sub),
            tracked(1, 6, at + 7 * 24 * hour, ReleaseKind::Sub),
            tracked(2, 9, at - hour, ReleaseKind::Sub),
            tracked(3, 2, at + 3 * hour, ReleaseKind::Sub),
        ]);

        snapshot.tracked.entries[0].watched = true;
        snapshot.tracked.entries[4].entry.delayed = true;

        let day = releases_from_today(&snapshot, |_| panic!("the own schedule is enough"), &now);

        assert_eq!(day.iter().map(|r| r.episode).collect::<Vec<_>>(), [4, 5, 6]);
        assert_eq!(
            day.iter().map(|r| r.watched).collect::<Vec<_>>(),
            [true, false, false]
        );
    }

    #[test]
    fn the_day_falls_back_to_the_same_source_as_airing_next() {
        let midnight = ZonedDateTime::now().start_of_day().unwrap();
        let now = midnight.checked_add(12.hours()).unwrap();
        let at = midnight.timestamp().as_second();
        let hour = 3600;

        let mut snapshot = fixture(vec![tracked(1, 4, at + 2 * hour, ReleaseKind::Sub)]);

        snapshot.tracked.entries[0].watched = true;

        let rows = |_| {
            vec![
                public(1, 4, at + 2 * hour),
                public(2, 7, at + 3 * hour),
                public(2, 7, at + 3 * hour),
                public(2, 8, at + 20 * hour),
            ]
        };
        let day = releases_from_today(&snapshot, rows, &now);

        assert_eq!(day.iter().map(|r| r.episode).collect::<Vec<_>>(), [4, 7, 8]);
        assert!(day[0].watched && !day[1].watched);
        assert_eq!(releases(&snapshot, rows(0), &now).len(), 1);
    }
}
