pub(crate) mod line;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use akaru_app::{ReleaseKind, ViewUpdate};
use akaru_focus::{Flow, Focus, Row};
use jiff::{Timestamp as Instant, ToSpan, ZonedDateTime, civil::Date, tz::TimeZone};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode};

use self::line::{Line, Room};
use super::{HomeController, airing::Release};
use crate::{
    AppWindow, DayPlan, DayStop, Poster, WeekDay,
    cards::{Fetch, install_poster_art},
    diff_model::DiffModel,
    focus,
    navigation::Page,
    styles::{self, DayRows},
    wall_clock::until_next_minute,
};

const WEEK: usize = 7;
const COVERS: usize = 8;
const STOPS: usize = 40;
const MINUTE: i64 = 60_000;

pub(super) struct State {
    clock: Timer,
    plan: RefCell<Option<Day>>,
    line: RefCell<Line>,
    posters: Rc<DiffModel<Poster>>,
    stops: Rc<DiffModel<DayStop>>,
    week: Rc<DiffModel<WeekDay>>,
    covers: [Rc<DiffModel<Poster>>; WEEK],
    left: Cell<bool>,
    wanted: Cell<bool>,
}

#[derive(Clone, Debug, PartialEq)]
struct Stop {
    time: i64,
    minute: i32,
    label: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Day {
    today: Date,
    shown: Option<Date>,
    stops: Vec<Stop>,
    note: String,
}

#[derive(Debug, PartialEq)]
struct Words {
    heading: String,
    detail: String,
}

impl State {
    pub(super) fn new() -> Self {
        Self {
            clock: Timer::default(),
            plan: RefCell::default(),
            line: RefCell::default(),
            posters: DiffModel::new(),
            stops: DiffModel::new(),
            week: DiffModel::new(),
            covers: std::array::from_fn(|_| DiffModel::new()),
            left: Cell::new(false),
            wanted: Cell::new(false),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.posters.len()
    }

    pub(super) fn days(&self) -> usize {
        self.week.len()
    }

    pub(super) fn id_at(&self, index: usize) -> Option<i32> {
        self.posters.rows().get(index).map(|poster| poster.id)
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        for model in std::iter::once(&self.posters).chain(&self.covers) {
            install_poster_art(model, url, image);
        }
    }

    pub(super) fn stop(&self) {
        self.left.set(true);
        self.clock.stop();
    }
}

impl Stop {
    fn announced(&self, now: i64) -> String {
        let left = (self.time - now + MINUTE - 1) / MINUTE;
        let when = match left {
            1 => "in 1 minute".to_owned(),
            2..60 => format!("in {left} minutes"),
            _ => format!("at {}", self.label),
        };

        format!("Next {when}, {}", self.title)
    }

    fn new(release: &Release, zone: &TimeZone) -> Option<(Date, Self)> {
        let when = local(release.time, zone)?;

        Some((
            when.date(),
            Self {
                time: release.time,
                minute: minute_of(&when),
                label: format!("{:02}:{:02}", when.hour(), when.minute()),
                title: release.card.title.clone(),
            },
        ))
    }
}

impl Day {
    fn quiet(&self) -> bool {
        self.shown.is_some_and(|shown| shown != self.today)
    }

    fn words(&self, now: &ZonedDateTime) -> Words {
        let Some(shown) = self.shown else {
            return Words {
                heading: "Today".to_owned(),
                detail: self.note.clone(),
            };
        };
        let count = self.stops.len();

        if shown != self.today {
            let name = format!("{} {}", shown.strftime("%A"), day_and_month(shown));
            let next = if self
                .today
                .tomorrow()
                .is_ok_and(|tomorrow| tomorrow == shown)
            {
                format!("tomorrow, {name}")
            } else {
                name
            };

            return Words {
                heading: "Nothing airs today".to_owned(),
                detail: format!("Next is {next}, with {}", episodes(count)),
            };
        }

        let now_ms = now.timestamp().as_millisecond();
        let upcoming = self.stops.iter().find(|stop| stop.time > now_ms);

        Words {
            heading: format!("{} today", episodes(count)),
            detail: match (upcoming, self.stops.last()) {
                (Some(next), _) => next.announced(now_ms),
                (None, Some(last)) if count == 1 => format!("It came out at {}", last.label),
                (None, Some(last)) => format!("The last one came out at {}", last.label),
                (None, None) => String::new(),
            },
        }
    }
}

pub(crate) fn room(data: &DayPlan) -> Room {
    Room {
        width: data.get_room(),
        card: data.get_card(),
        gap: data.get_gap(),
        least_gap: data.get_least_gap(),
    }
}

fn local(time: i64, zone: &TimeZone) -> Option<ZonedDateTime> {
    Instant::from_millisecond(time)
        .ok()
        .map(|instant| instant.to_zoned_datetime(zone.clone()))
}

fn minute_of(when: &ZonedDateTime) -> i32 {
    i32::from(when.hour()) * 60 + i32::from(when.minute())
}

fn day_and_month(date: Date) -> String {
    date.strftime("%-d %B").to_string()
}

fn episodes(count: usize) -> String {
    match count {
        1 => "1 episode".to_owned(),
        _ => format!("{count} episodes"),
    }
}

fn by_date(releases: Vec<Release>, zone: &TimeZone) -> BTreeMap<Date, Vec<(Release, Stop)>> {
    releases
        .into_iter()
        .filter_map(|release| {
            let (date, stop) = Stop::new(&release, zone)?;

            Some((date, (release, stop)))
        })
        .fold(BTreeMap::new(), |mut dates, (date, entry)| {
            dates.entry(date).or_insert_with(Vec::new).push(entry);
            dates
        })
}

fn week_day(date: Date, today: Date, count: usize, covers: ModelRc<Poster>) -> WeekDay {
    let weekday = date.strftime("%A").to_string();
    let airs = match count {
        0 => "nothing airs".to_owned(),
        _ => episodes(count),
    };

    WeekDay {
        spoken: format!("{weekday} {}, {airs}", day_and_month(date)).into(),
        name: if today.tomorrow().is_ok_and(|tomorrow| tomorrow == date) {
            "Tomorrow".into()
        } else {
            weekday.into()
        },
        brief: date.strftime("%a").to_string().into(),
        date: date.day().to_string().into(),
        count: i32::try_from(count).unwrap_or(i32::MAX),
        covers,
    }
}

fn show<T: Clone + PartialEq + 'static>(model: &DiffModel<T>, rows: Vec<T>) {
    if *model.rows() != rows {
        model.apply(ViewUpdate::Snapshot(rows.into_iter().collect()));
    }
}

impl HomeController {
    pub(super) fn shows_day(&self) -> bool {
        self.ctx
            .ui
            .upgrade()
            .is_some_and(|ui| styles::shown(&ui).shows_day)
    }

    pub(super) fn follow_the_style(self: &Rc<Self>) {
        let wanted = self.shows_day();

        if self.day.wanted.replace(wanted) == wanted {
            return;
        }

        self.day.plan.replace(None);

        if self.airing_active() {
            self.render_airing();
        } else if let Some(ui) = self.ctx.ui.upgrade() {
            self.describe_day(&ui);
        }
    }

    pub(super) fn day_rows(&self, ui: &AppWindow) -> Option<DayRows> {
        if !self.shows_day() || !self.airing_active() {
            return None;
        }

        let data = ui.global::<DayPlan>();
        let count = if self.airing.retry.get() {
            1
        } else {
            self.day.len()
        };

        Some(DayRows {
            stops: Row::new(
                focus::row(data.get_day_row()),
                Flow::Horizontal,
                focus::indexed(count),
            ),
            week: Some(Row::new(
                focus::row(data.get_week_row()),
                Flow::Horizontal,
                focus::indexed(self.day.days()),
            )),
            stacked: data.get_stacked(),
        })
    }

    pub(super) fn opens_the_schedule(&self, ui: &AppWindow, target: Focus) -> bool {
        self.shows_day() && target.row == focus::row(ui.global::<DayPlan>().get_week_row())
    }

    pub(super) fn connect_day(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<DayPlan>();

        data.set_posters(ModelRc::from(self.day.posters.clone()));
        data.set_stops(ModelRc::from(self.day.stops.clone()));
        data.set_week(ModelRc::from(self.day.week.clone()));

        let weak = Rc::downgrade(self);

        data.on_measured(move || {
            if let Some(home) = weak.upgrade() {
                home.lay_out_day();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_watched(move || {
            if let Some(home) = weak.upgrade() {
                home.follow_the_clock();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_schedule(move || {
            if let Some(home) = weak.upgrade() {
                home.ctx.open(Page::Schedule);
            }
        });
        self.describe_day(ui);
    }

    pub(super) fn describe_day(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<DayPlan>();
        let shown = self.airing_active();

        data.set_shown(shown);
        data.set_resume_shown(self.shows_continue_watching());
        data.set_loading(shown && self.airing.rail.loading.get());
        data.set_retry(shown && self.airing.retry.get());

        if !shown || self.day.plan.borrow().is_none() {
            let day = Day {
                today: ZonedDateTime::now().date(),
                shown: None,
                stops: Vec::new(),
                note: if shown {
                    self.airing.rail.empty.borrow().clone()
                } else {
                    String::new()
                },
            };

            self.day.plan.replace(Some(day));
        }
        self.lay_out_day();
        self.follow_the_clock();
    }

    pub(super) fn show_day(
        self: &Rc<Self>,
        releases: Vec<Release>,
        now: &ZonedDateTime,
        fetch: Fetch,
    ) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let today = now.date();
        let dates = by_date(releases, &TimeZone::system());

        let shown = dates.range(today..).next().map(|(date, _)| *date);
        let entries = shown
            .and_then(|date| dates.get(&date))
            .map(|entries| &entries[..entries.len().min(STOPS)])
            .unwrap_or_default();

        let posters = entries
            .iter()
            .map(|(release, _)| self.release_poster(release, fetch))
            .collect();
        let stops = entries.iter().map(|(_, stop)| stop.clone()).collect();

        show(&self.day.posters, posters);
        self.day.plan.replace(Some(Day {
            today,
            shown,
            stops,
            note: self.airing.rail.empty.borrow().clone(),
        }));

        let coming = (1..=WEEK as i64)
            .filter_map(|ahead| today.checked_add(ahead.days()).ok())
            .zip(&self.day.covers)
            .map(|(date, covers)| {
                let entries = dates.get(&date).map(Vec::as_slice).unwrap_or_default();
                let pictures = entries
                    .iter()
                    .take(COVERS)
                    .map(|(release, _)| self.release_poster(release, fetch))
                    .collect();

                show(covers, pictures);
                week_day(date, today, entries.len(), ModelRc::from(covers.clone()))
            })
            .collect::<Vec<_>>();
        let week = if coming.iter().any(|day| day.count > 0) {
            coming
        } else {
            Vec::new()
        };

        show(&self.day.week, week);
        self.describe_day(&ui);
    }

    fn release_poster(&self, release: &Release, fetch: Fetch) -> Poster {
        let dubbed = if release.kind == ReleaseKind::Dub {
            " · Dubbed"
        } else {
            ""
        };
        let watched = if release.watched { " · Watched" } else { "" };
        let line = format!("Episode {}{dubbed}{watched}", release.episode);

        Poster {
            season: line.as_str().into(),
            format_line: line.into(),
            action: "Details".into(),
            ..self.ctx.cards.poster(&release.card, fetch)
        }
    }

    fn lay_out_day(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<DayPlan>();
        let minutes = self
            .day
            .plan
            .borrow()
            .iter()
            .flat_map(|day| &day.stops)
            .map(|stop| stop.minute)
            .collect::<Vec<_>>();

        let line = Line::new(&minutes, room(&data));

        data.set_line_width(line.width);
        data.set_step(line.step);
        self.day.line.replace(line);
        self.draw_the_minute(&ui, &ZonedDateTime::now());
    }

    fn draw_the_minute(&self, ui: &AppWindow, now: &ZonedDateTime) {
        let data = ui.global::<DayPlan>();
        let day = self.day.plan.borrow();
        let line = self.day.line.borrow();
        let Some(day) = day.as_ref() else {
            return;
        };
        let now_ms = now.timestamp().as_millisecond();
        let words = day.words(now);

        let stops = day
            .stops
            .iter()
            .zip(&line.stops)
            .map(|(stop, x)| DayStop {
                time: stop.label.as_str().into(),
                x: *x,
                past: stop.time <= now_ms,
            })
            .collect();

        show(&self.day.stops, stops);
        data.set_heading(words.heading.into());
        data.set_detail(words.detail.into());
        data.set_now(if day.quiet() {
            -1.0
        } else {
            line.at(minute_of(now))
        });
    }

    fn follow_the_clock(self: &Rc<Self>) {
        self.day.clock.stop();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if self.day.left.get() || !self.shows_day() || !ui.global::<DayPlan>().get_live() {
            return;
        }

        let now = ZonedDateTime::now();
        let stale = self
            .day
            .plan
            .borrow()
            .as_ref()
            .is_some_and(|day| day.today != now.date());

        if stale && self.airing_active() {
            self.day.plan.replace(None);
            self.render_airing();
            return;
        }
        if !ui.window().is_minimized() {
            self.draw_the_minute(&ui, &now);
        }

        let weak = Rc::downgrade(self);

        self.day
            .clock
            .start(TimerMode::SingleShot, until_next_minute(&now), move || {
                if let Some(home) = weak.upgrade() {
                    home.follow_the_clock();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn at(day: i8, hour: i8, minute: i8) -> ZonedDateTime {
        TimeZone::UTC
            .to_zoned_datetime(date(2026, 12, day).at(hour, minute, 0, 0))
            .unwrap()
    }

    fn day(shown: Option<i8>, hours: &[i8]) -> Day {
        let stops = hours
            .iter()
            .map(|hour| {
                let when = at(shown.unwrap_or(23), *hour, 30);

                Stop {
                    time: when.timestamp().as_millisecond(),
                    minute: minute_of(&when),
                    label: format!("{hour:02}:30"),
                    title: format!("Show {hour}"),
                }
            })
            .collect();

        Day {
            today: date(2026, 12, 23),
            shown: shown.map(|day| date(2026, 12, day)),
            stops,
            note: "Loading upcoming episodes…".to_owned(),
        }
    }

    fn check(day: &Day, now: ZonedDateTime, heading: &str, detail: &str) {
        assert_eq!(
            day.words(&now),
            Words {
                heading: heading.to_owned(),
                detail: detail.to_owned(),
            }
        );
    }

    #[test]
    fn the_day_says_what_is_on() {
        let busy = day(Some(23), &[9, 16, 20]);

        check(
            &busy,
            at(23, 15, 42),
            "3 episodes today",
            "Next in 48 minutes, Show 16",
        );
        check(
            &busy,
            at(23, 16, 29),
            "3 episodes today",
            "Next in 1 minute, Show 16",
        );
        check(
            &busy,
            at(23, 16, 30),
            "3 episodes today",
            "Next at 20:30, Show 20",
        );
        check(
            &busy,
            at(23, 21, 0),
            "3 episodes today",
            "The last one came out at 20:30",
        );
        check(
            &day(Some(23), &[16]),
            at(23, 10, 0),
            "1 episode today",
            "Next at 16:30, Show 16",
        );
        check(
            &day(Some(23), &[16]),
            at(23, 17, 0),
            "1 episode today",
            "It came out at 16:30",
        );
    }

    #[test]
    fn a_quiet_day_points_to_the_next_one() {
        check(
            &day(Some(24), &[16, 18]),
            at(23, 10, 0),
            "Nothing airs today",
            "Next is tomorrow, Thursday 24 December, with 2 episodes",
        );
        check(
            &day(Some(26), &[16]),
            at(23, 10, 0),
            "Nothing airs today",
            "Next is Saturday 26 December, with 1 episode",
        );
        check(
            &day(None, &[]),
            at(23, 10, 0),
            "Today",
            "Loading upcoming episodes…",
        );
    }
}
