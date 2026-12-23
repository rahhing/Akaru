use std::collections::{BTreeMap, BTreeSet};

use akaru_app::{
    AniListId, App, ArtworkSet, CalendarEntry, CalendarPreferences, CalendarSnapshot,
    CalendarSourceKind, PopularKind, PopularRelease, ReleaseFilter, ReleaseFlags, ReleaseKind,
    SchedulePart, TimeRange, Timestamp, TitleKey, merge_and_filter,
};
use jiff::{Timestamp as JiffTimestamp, ToSpan, civil::Date, tz::TimeZone};

use super::{date_midnight_timestamp, grid_dates};
use crate::{catalog, loader};

#[derive(Default)]
pub(super) struct Feed {
    pub releases: Vec<Release>,
    pub tracked: usize,
    pub signed_in: bool,
    pub delayed: usize,
    pub partial: bool,
}

pub(super) struct Release {
    pub title: String,
    pub key: Option<TitleKey>,
    pub anime: Option<CalendarEntry>,
    pub episode: String,
    pub tag: &'static str,
    pub time: i64,
    pub day_only: bool,
    pub date: Date,
    pub clock: String,
    pub art: ArtworkSet,
    pub wide_art: Option<String>,
    pub followed: bool,
    pub popularity: u32,
    pub watched: bool,
    pub marks: String,
}

pub(super) async fn load(
    app: &App,
    prefs: CalendarPreferences,
    anchor: Date,
    online: bool,
) -> Feed {
    let dates = grid_dates(anchor.year(), anchor.month(), prefs.week_start);
    let weeks = dates
        .iter()
        .rposition(|d| d.month() == anchor.month())
        .unwrap_or(34)
        / 7
        + 1;

    let end = dates[weeks * 7 - 1].tomorrow().unwrap_or(Date::MAX);
    let range = TimeRange::new(
        date_midnight_timestamp(dates[0]),
        date_midnight_timestamp(end),
    );

    let mut ranks = BTreeMap::new();
    let mut followed = BTreeSet::new();
    let mut partial = false;

    let snapshot = match prefs.part {
        SchedulePart::Following => {
            if online {
                app.calendar(&[range], false).await
            } else {
                app.calendar_cached(&[range])
            }
        }
        SchedulePart::Popular => {
            let utc = |date: Date| {
                TimeZone::UTC
                    .to_zoned_datetime(date.at(0, 0, 0, 0))
                    .map_or_else(
                        |_| date_midnight_timestamp(date),
                        |time| Timestamp::from_unix_millis(time.timestamp().as_millisecond()),
                    )
            };
            let window = TimeRange::new(range.start.min(utc(dates[0])), range.end.max(utc(end)));

            return popular(app, window, online).await;
        }
        SchedulePart::AllAnime => {
            let mut start = dates[0]
                .checked_sub(i64::from(dates[0].weekday().to_monday_zero_offset()).days())
                .unwrap_or(dates[0]);
            let mut ranges = Vec::new();

            while start < end {
                let Ok(next) = start.checked_add(7.days()) else {
                    break;
                };

                ranges.push((
                    date_midnight_timestamp(start).unix_millis() / 1000,
                    date_midnight_timestamp(next).unix_millis() / 1000,
                ));
                start = next;
            }

            let (rows, missing) =
                catalog::schedule::weeks(&loader::cache_directory(), &ranges, online).await;

            partial = missing;

            let entries = rows
                .into_iter()
                .filter_map(|row| {
                    let title = row.title;
                    let id = AniListId::new(u32::try_from(title.id).ok()?);
                    let air_time = Timestamp::from_unix_millis(row.aired_at.checked_mul(1000)?);

                    if id.get() == 0 || !range.contains(air_time) || title.title.trim().is_empty() {
                        return None;
                    }
                    ranks.insert(id, title.popularity);
                    Some(CalendarEntry {
                        title_key: Some(TitleKey::AniList(id)),
                        anilist_id: Some(id),
                        mal_id: None,
                        title: title.title,
                        episode_number: row.episode,
                        total_episodes: title.episodes,
                        air_time,
                        release_kind: ReleaseKind::Sub,
                        flags: ReleaseFlags {
                            premiere: row.episode == 1,
                            finale: title.episodes == Some(row.episode),
                        },
                        delayed: false,
                        artwork: ArtworkSet {
                            poster: title.cover,
                            backdrop: title.banner,
                            logo: None,
                        },
                        source: CalendarSourceKind::AniListAiring,
                        is_movie: title.format.as_deref() == Some("MOVIE"),
                    })
                })
                .collect();

            app.public_calendar(
                range,
                entries,
                prefs.release_filter != ReleaseFilter::SubOnly,
                online,
            )
            .await
            .map(|(snapshot, ids)| {
                followed = ids;
                snapshot
            })
        }
    };
    let Ok(CalendarSnapshot {
        entries,
        tracked_count,
        anilist_signed_in,
        delayed_indefinitely,
        ..
    }) = snapshot
    else {
        return Feed {
            partial: true,
            ..Feed::default()
        };
    };

    let zone = TimeZone::system();
    let releases = merge_and_filter(
        entries,
        |item| &item.entry,
        Some(range),
        prefs.release_filter,
    )
    .into_iter()
    .filter_map(|item| {
        let entry = item.entry;
        let time = entry.air_time.unix_millis();
        let local = JiffTimestamp::from_millisecond(time)
            .ok()?
            .to_zoned_datetime(zone.clone());
        let follows = entry.anilist_id.is_some_and(|id| followed.contains(&id));

        let marks = [
            (entry.delayed, "Delayed"),
            (entry.flags.premiere, "Premiere"),
            (entry.flags.finale, "Finale"),
            (follows, "Following"),
        ]
        .into_iter()
        .filter_map(|(on, label)| on.then_some(label))
        .collect::<Vec<_>>()
        .join(" · ");

        Some(Release {
            title: entry.title.clone(),
            key: entry.title_key.clone(),
            episode: if entry.is_movie {
                "Movie".into()
            } else {
                format!("Episode {}", entry.episode_number)
            },
            tag: match entry.release_kind {
                ReleaseKind::Sub => "Sub",
                ReleaseKind::Dub => "Dub",
                ReleaseKind::Recording => "Rec",
            },
            time,
            day_only: false,
            date: local.date(),
            clock: format!("{:02}:{:02}", local.hour(), local.minute()),
            art: entry.artwork.clone(),
            wide_art: None,
            followed: follows || prefs.part == SchedulePart::Following,
            popularity: entry
                .anilist_id
                .and_then(|id| ranks.get(&id).copied())
                .unwrap_or_default(),
            watched: item.watched,
            marks,
            anime: Some(entry),
        })
    })
    .collect();

    Feed {
        releases,
        tracked: tracked_count,
        signed_in: anilist_signed_in,
        delayed: delayed_indefinitely,
        partial,
    }
}

fn episode_label(
    movie: bool,
    season: Option<u32>,
    first: Option<u32>,
    last: Option<u32>,
) -> String {
    if movie {
        return "Movie".into();
    }

    let mut parts = Vec::new();

    if let Some(season) = season {
        parts.push(format!("Season {season}"));
    }
    if let Some(first) = first {
        parts.push(match last {
            Some(last) if last > first => format!("Episodes {first} to {last}"),
            _ => format!("Episode {first}"),
        });
    }
    parts.join(" · ")
}

async fn popular(app: &App, range: TimeRange, online: bool) -> Feed {
    let result = if online {
        app.popular_schedule(range).await
    } else {
        app.popular_schedule_cached(range)
    };
    let Ok(schedule) = result else {
        return Feed {
            partial: true,
            ..Feed::default()
        };
    };

    if schedule.releases.is_empty() {
        return Feed::default();
    }

    let zone = TimeZone::system();
    let library = app.schedule_library();

    let releases = schedule
        .releases
        .into_iter()
        .filter_map(|row| {
            let local = library.get(&row.imdb_id);
            popular_release(row, local, &zone)
        })
        .collect();
    Feed {
        releases,
        ..Feed::default()
    }
}

fn popular_release(
    row: PopularRelease,
    local: Option<&(TitleKey, bool)>,
    zone: &TimeZone,
) -> Option<Release> {
    let time = row.air_time.unix_millis();
    let stamp = JiffTimestamp::from_millisecond(time).ok()?;
    let when = stamp.to_zoned_datetime(if row.day_only {
        TimeZone::UTC
    } else {
        zone.clone()
    });
    let movie = row.kind == PopularKind::Movie;
    let clock = if row.day_only {
        String::new()
    } else {
        format!("{:02}:{:02}", when.hour(), when.minute())
    };
    let episode = episode_label(movie, row.season, row.first_episode, row.last_episode);

    Some(Release {
        title: row.title,
        key: local.map(|(key, _)| key.clone()),
        anime: None,
        episode,
        tag: "",
        time,
        day_only: row.day_only,
        date: when.date(),
        clock,
        art: ArtworkSet {
            poster: row.poster,
            backdrop: row.still,
            logo: None,
        },
        wide_art: row.backdrop,
        followed: false,
        popularity: u32::from(u16::MAX - row.rank),
        watched: local.is_some_and(|(_, watched)| *watched),
        marks: popular_marks(row.rating, !movie && row.first_episode == Some(1)),
    })
}

fn popular_marks(rating: Option<f32>, premiere: bool) -> String {
    let rating = rating.map(|rating| format!("IMDb {rating:.1}"));
    let premiere = premiere.then(|| "Premiere".to_owned());

    rating
        .into_iter()
        .chain(premiere)
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popular_movies_keep_their_calendar_date_and_open_matching_titles() {
        let movie = PopularRelease {
            imdb_id: "tt1000000".into(),
            title: "Glass Harbor".into(),
            kind: PopularKind::Movie,
            season: None,
            first_episode: None,
            last_episode: None,
            episode_title: None,
            air_time: Timestamp::from_unix_millis(0),
            day_only: true,
            poster: None,
            backdrop: None,
            still: None,
            rating: None,
            rank: 1,
        };
        let zone = TimeZone::get("America/Los_Angeles").unwrap();
        let key = TitleKey::AniList(AniListId::new(1));

        let unknown = popular_release(movie.clone(), None, &zone).unwrap();
        let known = popular_release(movie, Some(&(key.clone(), true)), &zone).unwrap();

        assert_eq!(unknown.date, Date::constant(1970, 1, 1));
        assert!(unknown.clock.is_empty());
        assert!(unknown.key.is_none());
        assert_eq!(known.key, Some(key));
        assert!(known.watched);
    }

    #[test]
    fn popular_rows_name_the_rating_before_the_premiere() {
        assert_eq!(popular_marks(Some(8.0), true), "IMDb 8.0 · Premiere");
        assert_eq!(popular_marks(Some(7.46), false), "IMDb 7.5");
        assert_eq!(popular_marks(None, true), "Premiere");
        assert_eq!(popular_marks(None, false), "");
    }

    #[test]
    fn popular_seasons_and_movies_use_one_label() {
        assert_eq!(
            episode_label(false, Some(1), Some(1), Some(8)),
            "Season 1 · Episodes 1 to 8"
        );
        assert_eq!(episode_label(true, None, None, None), "Movie");
    }
}
