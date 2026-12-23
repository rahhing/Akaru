use std::time::Duration;

use akaru_anilist::{AuthState, ListStatus, MediaFormat, UserStatistics};
use akaru_servers::PlayedHistory;
use akaru_trackers::{MalTracker, TrackerService};
use futures_util::{StreamExt, stream};

use crate::{App, PlaybackUsage, ServerId, TrackingError, TrackingProfile};

#[derive(Clone, Debug)]
pub struct HistoryMetric {
    pub label: &'static str,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct ConnectedHistory {
    pub recent: Vec<crate::WatchView>,
    pub provider: HistoryProvider,
    pub charts: Vec<HistoryChart>,
    pub insights: Vec<HistoryMetric>,
    pub episodes: Option<u64>,
    pub measured_watch_ms: u64,
    pub name: String,
    pub scope: String,
    pub values: Vec<HistoryMetric>,
    pub contribution: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryProvider {
    #[default]
    Akaru,
    AniList,
    Plex,
    Jellyfin,
    Emby,
    Trakt,
    Simkl,
    Mal,
    Mdblist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryChartKind {
    Bars,
    Ring,
    Line,
    Ranking,
}

#[derive(Clone, Debug)]
pub struct HistoryPoint {
    pub label: String,
    pub count: u64,
    pub detail: String,
}

impl HistoryPoint {
    pub fn new(label: impl Into<String>, count: u64) -> Self {
        Self {
            label: label.into(),
            count,
            detail: String::new(),
        }
    }

    fn detail(mut self, detail: String) -> Self {
        self.detail = detail;
        self
    }
}

#[derive(Clone, Debug)]
pub struct HistoryChart {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub kind: HistoryChartKind,
    pub points: Vec<HistoryPoint>,
}

impl ConnectedHistory {
    fn new(name: impl Into<String>, scope: impl Into<String>) -> Self {
        Self {
            recent: Vec::new(),
            provider: HistoryProvider::Akaru,
            charts: Vec::new(),
            insights: Vec::new(),
            episodes: None,
            measured_watch_ms: 0,
            name: name.into(),
            scope: scope.into(),
            values: Vec::new(),
            contribution: String::new(),
        }
    }

    fn count(&mut self, label: &'static str, number: u64) {
        self.values.push(HistoryMetric {
            label,
            value: number.to_string(),
        });
    }

    fn add(&mut self, label: &'static str, value: String) {
        self.values.push(HistoryMetric { label, value });
    }

    fn chart(
        &mut self,
        title: &'static str,
        subtitle: &'static str,
        kind: HistoryChartKind,
        points: Vec<HistoryPoint>,
    ) {
        if points.iter().any(|point| point.count > 0) {
            self.charts.push(HistoryChart {
                title,
                subtitle,
                kind,
                points,
            });
        }
    }

    fn insight(&mut self, label: &'static str, value: String) {
        self.insights.push(HistoryMetric { label, value });
    }
}

pub fn stats_duration(ms: u64) -> String {
    let mins = ms / 60_000;
    if mins == 0 {
        format!("{}s", ms / 1000)
    } else if mins < 60 {
        format!("{mins}m")
    } else if mins >= 1440 {
        format!("{:.1}d", mins as f64 / 1440.0)
    } else {
        format!("{}h {:02}m", mins / 60, mins % 60)
    }
}

impl App {
    pub async fn connected_history(&self) -> Result<Vec<ConnectedHistory>, TrackingError> {
        if self.is_offline_mode() {
            return Ok(Vec::new());
        }

        let profile = self.tracking()?;
        let usage = profile.playback_usage().unwrap_or_default();
        let cancelled = profile.scope.cancellation();

        let (servers, anilist, trackers) = tokio::select! {
            biased;
            () = cancelled.cancelled() => return Err(crate::ScopeClosed.into()),
            () = async {
                while !self.is_offline_mode() { tokio::time::sleep(Duration::from_millis(250)).await; }
            } => return Ok(Vec::new()),
            results = async {tokio::join!(
                self.server_history(&usage),
                profile.anilist_history(usage.anilist_linked_ms),
                profile.other_tracker_history(),
            )} => results,
        };

        if self.is_offline_mode() {
            return Ok(Vec::new());
        }
        profile.check_open()?;

        let mut sources = servers;

        sources.extend(anilist);
        sources.extend(trackers);
        Ok(sources)
    }

    async fn server_history(&self, usage: &PlaybackUsage) -> Vec<ConnectedHistory> {
        let _ = self.restore_servers().await;
        let Ok((_, profile)) = self.media_profile() else {
            return Vec::new();
        };
        let summaries = profile.summaries();
        stream::iter(summaries)
            .map(|summary| {
                let profile = &profile;
                let session = profile.session(&summary.id).ok();
                async move {
                    let name = format!("{} · {}", summary.name, summary.backend.name());
                    let mut row = if let Some(session) = session
                        && let Some(history) = session.source.playback_history()
                    {
                        match tokio::time::timeout(
                            Duration::from_secs(30),
                            history.played_history(),
                        )
                        .await
                        {
                            _ if profile.ensure_current(&session).is_err() => {
                                ConnectedHistory::new(
                                    name,
                                    "The connection changed. Refresh to try again.",
                                )
                            }
                            Ok(Ok(mut data)) => {
                                let recent = std::mem::take(&mut data.recent);
                                let mut row = server_row(name, data);

                                row.recent = recent
                                    .into_iter()
                                    .rev()
                                    .map(|((at, item), (title, plays))| crate::WatchView {
                                        key: crate::TitleKey::Server {
                                            server: summary.id.clone(),
                                            item,
                                        },
                                        episode: None,
                                        title,
                                        at,
                                        plays,
                                    })
                                    .collect();
                                row
                            }
                            Ok(Err(_)) => ConnectedHistory::new(
                                name,
                                "Couldn’t load the history. Check that the server is running.",
                            ),
                            Err(_) => ConnectedHistory::new(
                                name,
                                "The server took too long to answer. Refresh to try again.",
                            ),
                        }
                    } else {
                        ConnectedHistory::new(
                            name,
                            "Couldn’t load the history. Check that the server is running.",
                        )
                    };

                    row.provider = match summary.backend {
                        crate::ServerBackend::Plex => HistoryProvider::Plex,
                        crate::ServerBackend::Jellyfin => HistoryProvider::Jellyfin,
                        crate::ServerBackend::Emby => HistoryProvider::Emby,
                    };
                    row.measured_watch_ms = usage
                        .server_watched_ms
                        .get(&summary.id)
                        .copied()
                        .unwrap_or_default();
                    row.contribution = server_contribution(usage, &summary.id);
                    row
                }
            })
            .buffered(4)
            .collect()
            .await
    }
}

fn server_row(name: String, data: PlayedHistory) -> ConnectedHistory {
    let details = !data.plays_by_library.is_empty();
    let mut row = ConnectedHistory::new(
        name,
        match (details, data.partial) {
            (true, false) => {
                "From Plex, for titles still in your library. Charts over time use the last time you watched each one."
            }
            (true, true) => {
                "From Plex, not complete yet. Charts over time use the last time you watched each one."
            }
            (false, true) => "Not complete yet. Only titles still in this library count.",
            _ => "Titles still in this library. Titles you marked as watched can count too.",
        },
    );
    let total = data
        .movies
        .saturating_add(data.episodes)
        .saturating_add(data.tracks)
        .saturating_add(data.other);

    row.count("Plays", total);
    row.count("Different titles", data.unique_items);
    row.count("Repeat plays", total.saturating_sub(data.unique_items));
    row.count("Episode plays", data.episodes);
    if data.movies > 0 {
        row.count("Movie plays", data.movies);
    }
    if data.tracks > 0 {
        row.count("Track plays", data.tracks);
    }
    row.episodes = Some(data.episodes);
    if data.video_plays_with_runtime > 0 {
        row.add("Watch time, about", stats_duration(data.video_runtime_ms));
    }

    let from =
        (crate::Timestamp::now().unix_millis().max(0) as u64 / 86_400_000).saturating_sub(89);
    let recent_days = data.last_viewed_days.range(from..).count();

    if recent_days > 0 {
        row.insight(
            "Active days in the last 90",
            crate::units::count_text(recent_days, "day", "days"),
        );
    }
    if let Some((title, plays)) = data.plays_by_series.iter().max_by_key(|(_, plays)| **plays) {
        row.insight("Most played shows", format!("{title} · {plays} plays"));
    }

    let timeline = plex_months(&data.last_viewed_days);

    if timeline.iter().any(|point| point.count > 0) {
        row.chart(
            "Latest watches by month",
            "Last 12 months, each title counted once",
            HistoryChartKind::Bars,
            timeline,
        );
    }

    let mix = [
        ("Movies", data.movies),
        ("Episodes", data.episodes),
        ("Music tracks", data.tracks),
        ("Other", data.other),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(label, count)| HistoryPoint::new(label, count))
    .collect::<Vec<_>>();

    if mix.len() > 1 {
        row.chart(
            "What you play",
            "Plays by kind",
            HistoryChartKind::Ring,
            mix,
        );
    }

    let rankings = [
        (
            "Most played shows",
            "Episodes played, repeats included",
            data.plays_by_series,
            10,
        ),
        (
            "Plays by library",
            "Repeats included",
            data.plays_by_library,
            10,
        ),
        (
            "Most played movies",
            "Repeats included",
            data.plays_by_movie,
            10,
        ),
    ];

    for (title, subtitle, items, limit) in rankings {
        let points = items
            .into_iter()
            .map(|(name, count)| HistoryPoint::new(name, count))
            .collect();

        row.chart(
            title,
            subtitle,
            HistoryChartKind::Ranking,
            ranked(points, limit),
        );
    }
    row
}

fn plex_months(days: &std::collections::BTreeMap<u64, u64>) -> Vec<HistoryPoint> {
    fn month(timestamp: i64) -> Option<i32> {
        let date = time::OffsetDateTime::from_unix_timestamp(timestamp).ok()?;
        Some(date.year() * 12 + i32::from(u8::from(date.month())) - 1)
    }

    let now = month(crate::Timestamp::now().unix_millis() / 1000).unwrap_or_default();
    let start = now - 11;
    let mut values = [0u64; 12];

    for (&day, &count) in days {
        let Some(key) = i64::try_from(day)
            .ok()
            .and_then(|day| day.checked_mul(86_400))
            .and_then(month)
        else {
            continue;
        };
        if (start..=now).contains(&key) {
            let at = (key - start) as usize;

            values[at] = values[at].saturating_add(count);
        }
    }

    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    (start..=now)
        .zip(values)
        .map(|(key, count)| {
            let at = key.rem_euclid(12) as usize;
            let label = if at == 0 {
                format!("Jan ’{:02}", key.div_euclid(12).rem_euclid(100))
            } else {
                MONTHS[at].into()
            };
            HistoryPoint::new(label, count)
        })
        .collect()
}

fn server_contribution(usage: &PlaybackUsage, id: &ServerId) -> String {
    let watched = usage.server_watched_ms.get(id).copied().unwrap_or_default();
    let listened = usage
        .server_listened_ms
        .get(id)
        .copied()
        .unwrap_or_default();
    match (watched, listened) {
        (0, 0) => "Nothing watched from this server in Akaru yet.".into(),
        (0, _) => format!(
            "Listened in Akaru from this server: {}",
            stats_duration(listened)
        ),
        (_, 0) => format!(
            "Watched in Akaru from this server: {}",
            stats_duration(watched)
        ),
        (_, _) => format!(
            "From this server in Akaru: {} watched · {} listened",
            stats_duration(watched),
            stats_duration(listened)
        ),
    }
}

impl TrackingProfile {
    async fn anilist_history(&self, linked_ms: u64) -> Vec<ConnectedHistory> {
        let Ok(client) = self.anilist() else {
            return Vec::new();
        };

        if matches!(client.auth_state(), AuthState::Local) {
            return Vec::new();
        }

        let failure = |scope: String| {
            let mut row = ConnectedHistory::new("AniList", scope);

            row.provider = HistoryProvider::AniList;
            vec![row]
        };
        match tokio::time::timeout(Duration::from_secs(20), client.viewer_statistics()).await {
            Ok(Ok(data)) => {
                let mut views = Vec::new();

                if let Some(anime) = data.anime {
                    let mut row = anilist_panel(anime, false);

                    if linked_ms > 0 {
                        row.contribution = format!(
                            "Watched in Akaru with an AniList match: {}.",
                            stats_duration(linked_ms)
                        );
                    }
                    views.push(row);
                }
                if let Some(manga) = data.manga {
                    views.push(anilist_panel(manga, true));
                }
                if views.is_empty() {
                    return failure("AniList has no stats for this account yet.".into());
                }
                views
            }
            Ok(Err(_)) => failure(
                "Couldn’t load your AniList stats. Try again, or connect AniList again.".into(),
            ),
            Err(_) => failure("AniList took too long to answer. Refresh to try again.".into()),
        }
    }

    async fn other_tracker_history(&self) -> Vec<ConnectedHistory> {
        stream::iter([
            TrackerService::Trakt,
            TrackerService::Simkl,
            TrackerService::Mal,
            TrackerService::Mdblist,
        ])
        .filter_map(|service| async move {
            let client = self
                .tracker_client(service)
                .ok()
                .filter(|client| client.is_connected())?;
            let scope = match service {
                TrackerService::Trakt => "All plays and watch time from Trakt.",
                TrackerService::Simkl => "Movies and episodes from SIMKL.",
                TrackerService::Mal => "Progress from your anime list.",
                TrackerService::Mdblist => "Watch stats from MDBList.",
            };
            let mut row = ConnectedHistory::new(service.name(), scope);

            row.provider = match service {
                TrackerService::Trakt => HistoryProvider::Trakt,
                TrackerService::Simkl => HistoryProvider::Simkl,
                TrackerService::Mal => HistoryProvider::Mal,
                TrackerService::Mdblist => HistoryProvider::Mdblist,
            };

            let result = tokio::time::timeout(Duration::from_secs(20), async move {
                if service == TrackerService::Mal {
                    let list = MalTracker::new(client)?.pull_list().await?;
                    let titles = list.iter().filter(|entry| entry.progress > 0).count() as u64;
                    let episodes = list.iter().map(|entry| u64::from(entry.progress)).sum();

                    return Ok(akaru_trackers::AccountHistoryTotals {
                        titles: Some(titles),
                        episodes: Some(episodes),
                        ..Default::default()
                    });
                }
                client.account_history_totals().await
            })
            .await;

            match result {
                Ok(Ok(data)) => {
                    if let Some(titles) = data.titles {
                        row.count("Titles watched", titles);
                    }
                    if let Some(movies) = data.movies {
                        row.count("Movies watched", movies);
                    }
                    if let Some(episodes) = data.episodes {
                        row.count("Episodes watched", episodes);
                        row.episodes = Some(episodes);
                    }

                    let mix = [("Movies", data.movies), ("Episodes", data.episodes)]
                        .into_iter()
                        .filter_map(|(name, count)| {
                            count
                                .filter(|n| *n > 0)
                                .map(|count| HistoryPoint::new(name, count))
                        })
                        .collect::<Vec<_>>();

                    if mix.len() > 1 {
                        row.chart(
                            "What you watch",
                            "Movies and episodes",
                            HistoryChartKind::Ring,
                            mix.clone(),
                        );
                    }
                    row.chart(
                        "Activity",
                        "Counted by the tracker",
                        HistoryChartKind::Ranking,
                        mix,
                    );
                    if let Some(minutes) = data.minutes {
                        row.add("Watch time", stats_duration(minutes.saturating_mul(60_000)));
                    }
                }
                Ok(Err(_)) => {
                    row.scope =
                        "Couldn’t load these stats. Try again, or connect the tracker again.".into()
                }
                Err(_) => {
                    row.scope = "The tracker took too long to answer. Refresh to try again.".into()
                }
            }
            Some(row)
        })
        .collect()
        .await
    }
}

fn positive(value: i32) -> u64 {
    value.max(0) as u64
}

fn score_text(score: i32) -> String {
    if score % 10 == 0 {
        format!("{}", score / 10)
    } else {
        format!("{:.1}", f64::from(score) / 10.0)
    }
}

fn anilist_panel(stats: UserStatistics, manga: bool) -> ConnectedHistory {
    let mut row = ConnectedHistory::new(
        if manga {
            "AniList · Manga"
        } else {
            "AniList · Anime"
        },
        "From your AniList account, including what you watched elsewhere.",
    );

    row.provider = HistoryProvider::AniList;

    let year =
        time::OffsetDateTime::from_unix_timestamp(crate::Timestamp::now().unix_millis() / 1000)
            .map_or(1970, |time| time.year());
    let titles_started = stats
        .statuses
        .iter()
        .filter(|item| {
            item.status
                .is_some_and(|status| status != ListStatus::Planning)
        })
        .map(|item| positive(item.count))
        .sum::<u64>();
    let title_total = if stats.statuses.is_empty() {
        positive(stats.count)
    } else {
        titles_started
    };

    row.count(
        if manga {
            "Manga started"
        } else {
            "Anime started"
        },
        title_total,
    );
    if manga {
        row.count("Chapters read", positive(stats.chapters_read));
        row.count("Volumes read", positive(stats.volumes_read));
    } else {
        let episodes = positive(stats.episodes_watched);

        row.count("Episodes watched", episodes);
        row.episodes = Some(episodes);
        row.add(
            "Watch time",
            stats_duration(positive(stats.minutes_watched) * 60_000),
        );
    }
    if stats.mean_score.is_finite() && stats.mean_score > 0.0 {
        row.add("Average score", format!("{:.1}", stats.mean_score / 10.0));
    }

    let started_in = |year| {
        stats
            .start_years
            .iter()
            .filter(|entry| entry.start_year == Some(year))
            .map(|entry| positive(entry.count))
            .sum()
    };

    if !stats.start_years.is_empty() {
        row.count("Started this year", started_in(year));
        row.count("Started last year", started_in(year - 1));
    }

    if let Some(mode) = stats
        .scores
        .iter()
        .filter(|point| point.score.is_some_and(|score| score > 0) && point.count > 0)
        .max_by_key(|point| point.count)
    {
        row.insight(
            "Most used score",
            format!(
                "{} / 10 · {} titles",
                score_text(mode.score.unwrap_or_default()),
                mode.count
            ),
        );
    }
    if titles_started > 0 {
        let complete: u64 = stats
            .statuses
            .iter()
            .filter(|item| item.status == Some(ListStatus::Completed))
            .map(|item| positive(item.count))
            .sum();

        row.insight(
            "Completion",
            format!(
                "{:.0}% · {complete} of {titles_started} started",
                100.0 * complete as f64 / titles_started as f64
            ),
        );
    }
    if let Some(genre) = stats
        .genres
        .iter()
        .filter(|item| item.count > 0 && item.genre.is_some())
        .max_by_key(|item| item.count)
        && let Some(name) = &genre.genre
    {
        row.insight("Top genre", format!("{name} · {} titles", genre.count));
    }
    if let Some(peak) = stats
        .start_years
        .iter()
        .filter(|item| item.count > 0 && item.start_year.is_some())
        .max_by_key(|item| item.count)
    {
        row.insight(
            "Busiest year",
            format!(
                "{} · {} titles",
                peak.start_year.unwrap_or_default(),
                peak.count
            ),
        );
    }

    let mut scores = stats
        .scores
        .iter()
        .filter_map(|point| {
            let score = point.score.filter(|score| (1..=100).contains(score))?;
            (point.count > 0).then_some((
                score,
                HistoryPoint::new(score_text(score), positive(point.count)),
            ))
        })
        .collect::<Vec<_>>();

    scores.sort_by_key(|(score, _)| *score);
    row.chart(
        "Your scores",
        "Titles by score, out of 10",
        HistoryChartKind::Bars,
        scores.into_iter().map(|(_, p)| p).collect(),
    );

    let statuses = [
        (
            ListStatus::Current,
            if manga { "Reading" } else { "Watching" },
        ),
        (ListStatus::Completed, "Completed"),
        (ListStatus::Planning, "Planned"),
        (ListStatus::Paused, "Paused"),
        (ListStatus::Dropped, "Dropped"),
        (ListStatus::Repeating, "Repeating"),
    ];
    let status_points = statuses
        .into_iter()
        .filter_map(|(status, label)| {
            let count = stats
                .statuses
                .iter()
                .filter(|point| point.status == Some(status))
                .map(|point| positive(point.count))
                .sum();
            (count > 0).then_some(HistoryPoint::new(label, count))
        })
        .collect();

    row.chart(
        "Your lists",
        "All titles on your list, planned ones too",
        HistoryChartKind::Ring,
        status_points,
    );

    let detail = |mean: f64, minutes: i32, chapters: i32| {
        let activity = if manga {
            format!("{} chapters read", positive(chapters))
        } else {
            format!("{} watched", stats_duration(positive(minutes) * 60_000))
        };
        if mean.is_finite() && mean > 0.0 {
            format!("{activity} · Average {:.1}", mean / 10.0)
        } else {
            activity
        }
    };
    let formats = stats
        .formats
        .iter()
        .filter_map(|point| {
            let label = match point.format? {
                MediaFormat::Tv => "TV",
                MediaFormat::TvShort => "TV short",
                MediaFormat::Movie => "Movie",
                MediaFormat::Special => "Special",
                MediaFormat::Ova => "OVA",
                MediaFormat::Ona => "ONA",
                MediaFormat::Music => "Music",
                MediaFormat::Manga => "Manga",
                MediaFormat::Novel => "Novel",
                MediaFormat::OneShot => "One-shot",
            };
            Some(
                HistoryPoint::new(label, positive(point.count)).detail(detail(
                    point.mean_score,
                    point.minutes_watched,
                    point.chapters_read,
                )),
            )
        })
        .collect::<Vec<_>>();

    row.chart(
        "Formats",
        "Titles by format",
        HistoryChartKind::Ranking,
        ranked(formats, 12),
    );

    let genres = stats
        .genres
        .iter()
        .filter_map(|point| {
            Some(
                HistoryPoint::new(point.genre.clone()?, positive(point.count)).detail(detail(
                    point.mean_score,
                    point.minutes_watched,
                    point.chapters_read,
                )),
            )
        })
        .collect();

    row.chart(
        "Top genres",
        "Titles by genre. A title can have several",
        HistoryChartKind::Ranking,
        ranked(genres, 12),
    );

    let years = sorted_years(
        stats
            .start_years
            .into_iter()
            .filter_map(|point| Some((point.start_year?, positive(point.count)))),
    );

    row.chart(
        "Started by year",
        "Titles by the year you started them",
        HistoryChartKind::Line,
        years,
    );

    let years = sorted_years(
        stats
            .release_years
            .into_iter()
            .filter_map(|point| Some((point.release_year?, positive(point.count)))),
    );

    row.chart(
        "Release years",
        "Titles by the year they came out",
        HistoryChartKind::Bars,
        years,
    );
    if !manga {
        let studios = stats
            .studios
            .iter()
            .filter_map(|point| {
                Some(
                    HistoryPoint::new(point.studio.as_ref()?.name.clone(), positive(point.count))
                        .detail(detail(
                            point.mean_score,
                            point.minutes_watched,
                            point.chapters_read,
                        )),
                )
            })
            .collect();

        row.chart(
            "Top studios",
            "Titles by studio",
            HistoryChartKind::Ranking,
            ranked(studios, 12),
        );
    }
    row
}

fn ranked(mut points: Vec<HistoryPoint>, limit: usize) -> Vec<HistoryPoint> {
    points.retain(|point| point.count > 0);
    points.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.label.cmp(&right.label))
    });
    points.truncate(limit);
    points
}

fn sorted_years(points: impl IntoIterator<Item = (i32, u64)>) -> Vec<HistoryPoint> {
    let mut values = std::collections::BTreeMap::<i32, u64>::new();

    for (year, count) in points {
        if (1800..=2200).contains(&year) && count > 0 {
            *values.entry(year).or_default() += count;
        }
    }
    values
        .into_iter()
        .map(|(year, count)| HistoryPoint::new(year.to_string(), count))
        .collect()
}
