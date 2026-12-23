use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use akaru_app::{
    ActivityStats, ConnectedHistory, HistoryChart, HistoryChartKind, HistoryMetric, HistoryPoint,
    HistoryProvider, Timestamp, stats_duration,
};
use akaru_focus::Focus;
use jiff::{Timestamp as JiffTimestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use slint::{ComponentHandle, Image, ModelRc, SharedString};

use crate::{
    AppWindow, Ids, Notice, NoticeAct, NoticeKind, StatsData, StatsMetric, StatsPlot,
    StatsPlotKind, StatsPoint, StatsSource,
    focus::{self, Exit, PageFocus},
    pages::{
        Context, Controller, notice,
        schedule::{format_entry_time, short_month},
    },
};

pub struct StatsController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    loading: Cell<bool>,
    connected: RefCell<Option<tokio::task::AbortHandle>>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    local: Option<ActivityStats>,
    sources: Vec<ConnectedHistory>,
}

impl StatsController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let data = ui.global::<StatsData>();

        data.set_local_ready(false);
        data.set_connected_ready(false);
        data.set_history_expanded(false);
        data.set_metrics(ModelRc::default());
        data.set_sections(ModelRc::default());

        let focus = PageFocus::roaming(
            ui,
            focus::section(ui.global::<Ids>().get_stats()),
            Exit::ToRail,
        );
        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(focus),
            loading: Cell::new(false),
            connected: RefCell::default(),
            state: RefCell::default(),
        });
        let weak = Rc::downgrade(&controller);

        data.on_refresh(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        controller.rebuild();
        controller.refresh();
        controller
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let recent = recent_watches(state.local.as_ref(), &state.sources);

        ui.global::<StatsData>()
            .set_recent(ModelRc::from(recent.as_slice()));

        let mut sections = vec![overview(state.local.as_ref(), &state.sources)];

        for provider in [
            HistoryProvider::AniList,
            HistoryProvider::Plex,
            HistoryProvider::Jellyfin,
            HistoryProvider::Emby,
            HistoryProvider::Trakt,
            HistoryProvider::Simkl,
            HistoryProvider::Mal,
            HistoryProvider::Mdblist,
        ] {
            sections.extend(
                state
                    .sources
                    .iter()
                    .filter(|source| source.provider == provider)
                    .map(connected_dashboard),
            );
        }
        sections.push(local_dashboard(state.local.as_ref()));
        ui.global::<StatsData>()
            .set_sections(ModelRc::from(sections.as_slice()));
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<StatsData>().set_notice(notice);
        }
    }

    fn refresh(self: &Rc<Self>) {
        if self.loading.replace(true) {
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StatsData>();

        data.set_busy(true);
        data.set_notice(Notice::default());
        data.set_history_notice(Notice::default());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    app.tracking().and_then(|profile| profile.activity_stats())
                })
                .await
            },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StatsData>();

                data.set_local_ready(true);
                match result {
                    Ok(Ok(stats)) => {
                        this.state.borrow_mut().local = Some(stats);
                        this.rebuild();
                    }
                    Ok(Err(error)) => this.notify(notice::failure("Your stats", &error)),
                    Err(error) => this.notify(notice::failure("Your stats", &error)),
                }
            },
        );

        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();

        let task = self.ctx.spawn(
            async move { app.connected_history().await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };

                this.loading.set(false);
                this.connected.borrow_mut().take();

                let data = ui.global::<StatsData>();

                data.set_busy(false);
                data.set_connected_ready(true);
                match result {
                    Ok(sources) => {
                        let notice = if this.ctx.app.is_offline_mode() {
                            Notice {
                                title:
                                    "Offline mode is on. Only activity from this device is shown."
                                        .into(),
                                ..notice::offline()
                            }
                        } else if sources.is_empty() {
                            notice::note(
                                NoticeKind::Setup,
                                "Connect a media server or tracker to see its stats here too",
                                "",
                                "Open media servers",
                                NoticeAct::Servers,
                            )
                        } else {
                            Notice::default()
                        };

                        this.state.borrow_mut().sources = sources;
                        data.set_history_notice(notice);
                        this.rebuild();
                    }
                    Err(error) => {
                        data.set_history_notice(notice::partly(
                            "Stats from your servers and trackers couldn’t be loaded",
                            "Connected stats",
                            &error,
                        ));
                    }
                }
            },
        );

        *self.connected.borrow_mut() = Some(task);
    }
}

impl Drop for StatsController {
    fn drop(&mut self) {
        if let Some(task) = self.connected.get_mut().take() {
            task.abort();
        }
    }
}

impl Controller for StatsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }
}

const FULL_SHADE: f32 = 0.88;
const SLICE_SHADES: [f32; 8] = [FULL_SHADE, 0.42, 0.64, 0.26, 0.76, 0.34, 0.53, 0.18];

pub(super) fn slice_shade(index: usize) -> f32 {
    SLICE_SHADES[index % SLICE_SHADES.len()]
}

fn numeric_value(value: &str) -> (f32, SharedString) {
    if let Some((hours, minutes)) = value.split_once("h ")
        && let Some(minutes) = minutes.strip_suffix('m')
        && let (Ok(hours), Ok(minutes)) = (hours.parse::<u32>(), minutes.parse::<u32>())
    {
        return (hours as f32 * 60.0 + minutes as f32, "h".into());
    }

    let digits = value.trim_end_matches(['s', 'm', 'd', '%']);
    let suffix = &value[digits.len()..];
    let number = if digits.contains(',') {
        digits.replace(',', "").parse::<f32>()
    } else {
        digits.parse::<f32>()
    };
    match number {
        Ok(number) if number.is_finite() && number > 0.0 => (number, suffix.into()),
        _ => (0.0, SharedString::default()),
    }
}

pub(super) fn metric(
    name: impl Into<SharedString>,
    count: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> StatsMetric {
    let count = count.into();
    let (magnitude, unit) = numeric_value(&count);
    StatsMetric {
        name: name.into(),
        magnitude,
        unit,
        count,
        detail: detail.into(),
    }
}

fn recent_watches(local: Option<&ActivityStats>, sources: &[ConnectedHistory]) -> Vec<StatsMetric> {
    let own = local.map_or(&[][..], |stats| stats.recent.as_slice());
    let mut rows: Vec<_> = own
        .iter()
        .map(|view| (view, "Akaru".to_owned(), view.plays))
        .collect();

    for source in sources {
        for event in &source.recent {
            if let Some((_, origin, count)) = rows
                .iter_mut()
                .take(own.len())
                .filter(|(view, _, _)| {
                    view.key == event.key
                        && view.episode == event.episode
                        && view.at.abs_diff(event.at) <= 120
                })
                .min_by_key(|(view, _, _)| view.at.abs_diff(event.at))
            {
                *origin = format!("Akaru · {}", source.name);
                *count = (*count).max(event.plays);
            } else {
                rows.push((event, source.name.clone(), event.plays));
            }
        }
    }
    rows.sort_by_key(|(event, _, _)| std::cmp::Reverse(event.at));

    let zone = TimeZone::system();
    let today = ZonedDateTime::now().date();

    rows.into_iter()
        .filter_map(|(event, source, count)| {
            let detail = if count > 1 {
                format!("{source} · {count} plays")
            } else {
                source
            };
            Some(metric(
                event.title.as_str(),
                played_at(event.at, &zone, today)?,
                detail,
            ))
        })
        .take(48)
        .collect()
}

fn played_at(at: i64, zone: &TimeZone, today: Date) -> Option<String> {
    let zoned = JiffTimestamp::from_second(at)
        .ok()?
        .to_zoned_datetime(zone.clone());
    let date = zoned.date();

    Some(if date.year() == today.year() {
        format_entry_time(&zoned, today)
    } else {
        format!(
            "{} {}, {}",
            short_month(date.month()),
            date.day(),
            date.year()
        )
    })
}

#[test]
fn watch_history_uses_the_local_day_and_names_older_years() {
    let berlin_winter = TimeZone::fixed(jiff::tz::offset(1));
    let today = jiff::civil::date(2027, 1, 2);

    let label = |at| played_at(at, &berlin_winter, today).unwrap();

    assert_eq!(label(1_798_844_400), "Today 00:00");
    assert_eq!(label(1_798_844_399), "Yesterday 23:59");
    assert_eq!(label(1_798_757_999), "Dec 31, 2026");
}

#[test]
fn timeline_keeps_rewatches_and_does_not_infer_playback_from_titles() {
    use akaru_app::{ServerId, ServerItemId, TitleKey, WatchView};

    let event = |server: &str, at| WatchView {
        key: TitleKey::Server {
            server: ServerId::new(server),
            item: ServerItemId::new("42"),
        },
        title: "Same name".into(),
        episode: None,
        at,
        plays: 1,
    };
    let local = ActivityStats {
        recent: vec![event("one", 500), event("one", 100)],
        ..Default::default()
    };
    let source = ConnectedHistory {
        recent: vec![event("one", 505), event("two", 510)],
        provider: HistoryProvider::Plex,
        charts: vec![],
        insights: vec![],
        episodes: None,
        measured_watch_ms: 0,
        name: "Plex".into(),
        scope: String::new(),
        values: vec![],
        contribution: String::new(),
    };
    let mut different = source.clone();

    different.recent[0].episode = Some(akaru_app::EpisodeRef::Main { number: 2 });

    assert_eq!(recent_watches(Some(&local), &[different]).len(), 4);

    let rows = recent_watches(Some(&local), &[source]);

    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].detail.as_str(), "Plex");
    assert_eq!(rows[1].detail.as_str(), "Akaru · Plex");
    assert_eq!(rows[2].detail.as_str(), "Akaru");
}

fn amount(count: u64) -> String {
    let digits = count.to_string();
    let mut result = String::new();

    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(ch);
    }
    result
}

fn supplied(metric: &HistoryMetric) -> StatsMetric {
    metric_value(metric.label, &metric.value)
}

fn metric_value(label: &str, value: &str) -> StatsMetric {
    metric(
        label,
        value
            .parse::<u64>()
            .map(amount)
            .unwrap_or_else(|_| value.to_owned()),
        "",
    )
}

fn duration(ms: u64) -> String {
    if ms == 0 {
        "—".into()
    } else {
        stats_duration(ms)
    }
}

pub(crate) fn overview(local: Option<&ActivityStats>, sources: &[ConnectedHistory]) -> StatsSource {
    let watched = local.map_or(0, |stats| stats.usage.watched_ms);
    let listened = local.map_or(0, |stats| stats.usage.listened_ms);
    let mut plots = Vec::new();

    let values = [
        metric("Watched in Akaru", duration(watched), "Time spent watching"),
        metric(
            "Listened in Akaru",
            duration(listened),
            "Time spent listening",
        ),
        metric(
            "Servers and trackers",
            amount(
                sources
                    .iter()
                    .map(|row| row.provider)
                    .fold(Vec::new(), |mut acc, id| {
                        if !acc.contains(&id) {
                            acc.push(id);
                        }
                        acc
                    })
                    .len() as u64,
            ),
            "Servers and trackers",
        ),
        metric(
            "Finished in Akaru",
            amount(local.map_or(0, |s| {
                u64::from(s.episodes_finished)
                    + u64::from(s.films_finished)
                    + u64::from(s.other_videos_finished)
            })),
            "Movies and episodes",
        ),
    ];
    let mut origins: Vec<(HistoryProvider, u64)> = Vec::new();

    for source in sources.iter().filter(|source| source.measured_watch_ms > 0) {
        if let Some((_, time)) = origins
            .iter_mut()
            .find(|(kind, _)| *kind == source.provider)
        {
            *time = time.saturating_add(source.measured_watch_ms);
        } else {
            origins.push((source.provider, source.measured_watch_ms));
        }
    }
    origins.sort_by_key(|(_, time)| std::cmp::Reverse(*time));

    let attributed = origins
        .iter()
        .map(|(_, time)| time)
        .copied()
        .fold(0_u64, u64::saturating_add);
    let rest = watched.saturating_sub(attributed);

    if rest > 0 {
        origins.push((HistoryProvider::Akaru, rest));
    }
    if !origins.is_empty() {
        let points = origins
            .into_iter()
            .map(|(provider, elapsed)| {
                let label = match provider {
                    HistoryProvider::Plex => "Plex",
                    HistoryProvider::Jellyfin => "Jellyfin",
                    HistoryProvider::Emby => "Emby",
                    _ => "This device and shared",
                };
                HistoryPoint {
                    label: label.into(),
                    count: elapsed,
                    detail: stats_duration(elapsed),
                }
            })
            .enumerate()
            .map(|(index, point)| (point, slice_shade(index)))
            .collect::<Vec<_>>();

        plots.push(plot(
            "Where you watched from",
            "Your watch time in Akaru, split by server.",
            HistoryChartKind::Ring,
            &points,
            true,
        ));
    }

    let counts = sources
        .iter()
        .filter_map(|source| {
            Some((
                HistoryPoint {
                    label: source.name.clone(),
                    count: source.episodes?,
                    detail: if matches!(
                        source.provider,
                        HistoryProvider::Plex | HistoryProvider::Jellyfin | HistoryProvider::Emby
                    ) {
                        "Plays, repeats included".into()
                    } else {
                        "From your list".into()
                    },
                },
                FULL_SHADE,
            ))
        })
        .collect::<Vec<_>>();

    if !counts.is_empty() {
        plots.push(plot(
            "Episodes by source",
            "The same episode can count in more than one place.",
            HistoryChartKind::Ranking,
            &counts,
            false,
        ));
    }
    if let Some(local) = local
        && plots.is_empty()
        && let Some(activity) = week(local)
    {
        plots.push(activity);
    }
    StatsSource {
        name: "Overview".into(),
        overview: true,
        scope: "".into(),
        metrics: ModelRc::from(values.as_slice()),
        charts: ModelRc::from(plots.as_slice()),
        ..Default::default()
    }
}

pub(crate) fn local_dashboard(stats: Option<&ActivityStats>) -> StatsSource {
    let empty = ActivityStats::default();
    let stats = stats.unwrap_or(&empty);
    let number = |name, count, detail| metric(name, amount(u64::from(count)), detail);

    let metrics = [
        metric(
            "Watched in Akaru",
            duration(stats.usage.watched_ms),
            "Time spent watching",
        ),
        metric(
            "Listened in Akaru",
            duration(stats.usage.listened_ms),
            "Time spent listening",
        ),
        number(
            "Show episodes",
            stats.episodes_finished,
            "Finished episodes",
        ),
        number("Movies", stats.films_finished, "Finished movies"),
        number(
            "Other video",
            stats.other_videos_finished,
            "Videos on this device and shared",
        ),
        number(
            "In progress",
            stats.videos_in_progress,
            "Started, not finished",
        ),
        number("Music", stats.music_finished, "Finished tracks"),
        number("Live TV", stats.live_sessions, "Times you tuned in"),
        number("Manga", stats.manga_chapters_finished, "Finished chapters"),
        number("Books", stats.books_finished, "Finished books"),
    ];
    let mut charts = week(stats).into_iter().collect::<Vec<_>>();
    let mix = [
        ("Episodes", stats.episodes_finished),
        ("Movies", stats.films_finished),
        ("Other videos", stats.other_videos_finished),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .enumerate()
    .map(|(index, (label, count))| {
        (
            HistoryPoint::new(label, u64::from(count)),
            slice_shade(index),
        )
    })
    .collect::<Vec<_>>();

    if !mix.is_empty() {
        charts.push(plot(
            "What you finished",
            "Episodes and movies finished in this profile.",
            HistoryChartKind::Ring,
            &mix,
            false,
        ));
    }
    StatsSource {
        name: "akaru".into(),
        scope: "Only this profile. Pauses and skipped parts aren’t counted.".into(),
        metrics: ModelRc::from(metrics.as_slice()),
        charts: ModelRc::from(charts.as_slice()),
        ..Default::default()
    }
}

fn week(stats: &ActivityStats) -> Option<StatsPlot> {
    if stats.last_week.iter().all(|count| *count == 0) {
        return None;
    }

    let weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let today = Timestamp::now().unix_millis().div_euclid(86_400_000);

    let points = stats
        .last_week
        .into_iter()
        .enumerate()
        .map(|(index, count)| {
            let day = weekdays[(today - 6 + index as i64 + 3).rem_euclid(7) as usize];
            (HistoryPoint::new(day, u64::from(count)), FULL_SHADE)
        })
        .collect::<Vec<_>>();
    Some(plot(
        "Last 7 days",
        "What you finished each day. Days change at midnight UTC.",
        HistoryChartKind::Line,
        &points,
        false,
    ))
}

pub(crate) fn connected_dashboard(source: &ConnectedHistory) -> StatsSource {
    let metrics = source.values.iter().map(supplied).collect::<Vec<_>>();
    let insights = source.insights.iter().map(supplied).collect::<Vec<_>>();
    let charts = source
        .charts
        .iter()
        .map(|chart: &HistoryChart| {
            let points = chart
                .points
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, point)| {
                    (
                        point,
                        if chart.kind == HistoryChartKind::Ring {
                            slice_shade(i)
                        } else {
                            FULL_SHADE
                        },
                    )
                })
                .collect::<Vec<_>>();
            plot(chart.title, chart.subtitle, chart.kind, &points, false)
        })
        .collect::<Vec<_>>();
    StatsSource {
        name: source.name.as_str().into(),
        connected: true,
        overview: false,
        scope: source.scope.as_str().into(),
        metrics: ModelRc::from(metrics.as_slice()),
        insights: ModelRc::from(insights.as_slice()),
        contribution: source.contribution.as_str().into(),
        charts: ModelRc::from(charts.as_slice()),
    }
}

pub(super) fn plot(
    title: &str,
    subtitle: &str,
    kind: HistoryChartKind,
    source: &[(HistoryPoint, f32)],
    time: bool,
) -> StatsPlot {
    let max = source
        .iter()
        .map(|(p, _)| p.count)
        .max()
        .unwrap_or(1)
        .max(1);
    let total = source
        .iter()
        .map(|(p, _)| p.count)
        .fold(0, u64::saturating_add);
    let ceil = axis_ceiling(max);

    let denominator = if kind == HistoryChartKind::Ring {
        total.max(1)
    } else if kind == HistoryChartKind::Ranking {
        max
    } else {
        ceil
    };
    let points = source
        .iter()
        .map(|(p, shade)| StatsPoint {
            label: p.label.as_str().into(),
            value: if time {
                stats_duration(p.count)
            } else {
                amount(p.count)
            }
            .into(),
            detail: p.detail.as_str().into(),
            fraction: (p.count as f64 / denominator as f64) as f32,
            share: if kind == HistoryChartKind::Ring {
                format!("{:.1}%", p.count as f64 * 100.0 / denominator as f64)
            } else {
                String::new()
            }
            .into(),
            shade: *shade,
        })
        .collect::<Vec<_>>();
    let axes = (0..5)
        .map(|index| amount(ceil - (ceil / 4) * index).into())
        .collect::<Vec<SharedString>>();
    let image = match kind {
        HistoryChartKind::Ring => svg(&ring_svg(source, total)),
        HistoryChartKind::Line => svg(&line_svg(source, ceil)),
        _ => Image::default(),
    };
    StatsPlot {
        title: title.into(),
        subtitle: subtitle.into(),
        kind: match kind {
            HistoryChartKind::Bars => StatsPlotKind::Bars,
            HistoryChartKind::Ring => StatsPlotKind::Ring,
            HistoryChartKind::Line => StatsPlotKind::Line,
            HistoryChartKind::Ranking => StatsPlotKind::Ranking,
        },
        points: ModelRc::from(points.as_slice()),
        axis: ModelRc::from(axes.as_slice()),
        graphic: image,
        center: if time {
            stats_duration(total)
        } else {
            amount(total)
        }
        .into(),
    }
}

fn axis_ceiling(max: u64) -> u64 {
    let scale = 10_u64.pow(max.max(1).ilog10().saturating_sub(1));
    let step = max.div_ceil(4 * scale).saturating_mul(scale).max(1);
    step.saturating_mul(4)
}

fn svg(data: &str) -> Image {
    Image::load_from_svg_data(data.as_bytes()).unwrap_or_default()
}

fn ring_svg(points: &[(HistoryPoint, f32)], total: u64) -> String {
    use std::fmt::Write;

    let mut output = r#"<svg xmlns="http://www.w3.org/2000/svg" width="188" height="188" viewBox="0 0 188 188">"#.to_owned();
    let radius = 72.0;
    let circumference = 2.0 * std::f64::consts::PI * radius;
    let mut offset = 0.0;
    let has_multiple = points.iter().filter(|(point, _)| point.count > 0).count() > 1;
    let _ = write!(
        output,
        r##"<circle cx="94" cy="94" r="{radius}" fill="none" stroke="#fff" stroke-opacity="0.08" stroke-width="24"/>"##
    );

    for (point, shade) in points {
        if point.count == 0 || total == 0 {
            continue;
        }

        let arc = point.count as f64 / total as f64 * circumference;
        let gap = if has_multiple {
            2.0_f64.min(arc / 3.0)
        } else {
            0.0
        };

        let draw = arc - gap;
        let shift = -offset - gap / 2.0;
        let _ = write!(
            output,
            r##"<circle cx="94" cy="94" r="{radius}" fill="none" stroke="#fff" stroke-opacity="{shade}" stroke-width="24" transform="rotate(-90 94 94)" stroke-dasharray="{draw:.3} {:.3}" stroke-dashoffset="{shift:.3}"/>"##,
            circumference - draw
        );

        offset += arc;
    }
    output.push_str("</svg>");
    output
}

fn line_svg(points: &[(HistoryPoint, f32)], max: u64) -> String {
    use std::fmt::Write;

    let count = points.len();
    let mut line = String::new();
    let mut poly = Vec::new();

    for (i, (point, _)) in points.iter().enumerate() {
        let x = if count == 1 {
            400.0
        } else {
            4.0 + 792.0 * i as f64 / (count - 1) as f64
        };
        let y = 172.0 - 165.0 * point.count as f64 / max.max(1) as f64;
        let _ = write!(line, "{}{x:.2},{y:.2} ", if i == 0 { "M" } else { "L" });

        poly.push((x, y));
    }

    let mut output = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="176" viewBox="0 0 800 176" preserveAspectRatio="none">"##,
    );

    if let (Some((first, _)), Some((last, _))) = (poly.first(), poly.last()) {
        let _ = write!(
            output,
            r##"<path d="{line} L{last},174 L{first},174 Z" fill="#fff" fill-opacity="0.08"/>"##
        );
        let _ = write!(
            output,
            r##"<path d="{line}" fill="none" stroke="#fff" stroke-opacity="{FULL_SHADE}" stroke-width="2.5"/>"##
        );
        for (x, y) in poly {
            let _ = write!(
                output,
                r##"<circle cx="{x:.2}" cy="{y:.2}" r="3" fill="#fff"/>"##
            );
        }
    }
    output.push_str("</svg>");
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_animation_preserves_display_precision_and_duration_units() {
        for (text, magnitude, unit) in [
            ("12,345", 12345.0, ""),
            ("32.3d", 32.3, "d"),
            ("1h 04m", 64.0, "h"),
            ("7.9", 7.9, ""),
            ("33%", 33.0, "%"),
            ("Action · 112 titles", 0.0, ""),
            ("—", 0.0, ""),
        ] {
            let item = metric("Metric", text, "");

            assert_eq!(item.count, text);
            assert_eq!(item.magnitude, magnitude);
            assert_eq!(item.unit, unit);
        }
    }

    #[test]
    fn chart_scales_and_rings_keep_honest_denominators() {
        let points = [
            (HistoryPoint::new("Plex", 2), slice_shade(0)),
            (HistoryPoint::new("Jellyfin", 6), slice_shade(1)),
        ];
        let plot = plot("Mix", "", HistoryChartKind::Ring, &points, false);

        use slint::Model;

        assert_eq!(plot.points.row_data(0).unwrap().share, "25.0%");
        assert_eq!(plot.points.row_data(1).unwrap().share, "75.0%");
        assert_ne!(
            plot.points.row_data(0).unwrap().shade,
            plot.points.row_data(1).unwrap().shade
        );
        assert!(plot.graphic.size().width > 0);
        assert!(svg(&line_svg(&points, 8)).size().width > 0);
        assert_eq!(axis_ceiling(18), 20);
    }
}
