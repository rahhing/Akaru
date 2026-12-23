use std::collections::{BTreeMap, BTreeSet};

use akaru_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{
    EpisodeRef, ProfileId, ServerId, Timestamp, TitleKey, TrackingError, TrackingProfile,
    continuity,
};

const DAILY: TableSpec<(&str, u64, u8), DayCount> = TableSpec::new("activity_daily");
const RECENT: TableSpec<&str, RecentViews> = TableSpec::new("activity_recent_videos");
#[derive(Default, Deserialize, Serialize)]
struct RecentViews(Vec<WatchView>);
impl Record for RecentViews {}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WatchView {
    pub key: TitleKey,
    pub episode: Option<EpisodeRef>,
    pub title: String,
    pub at: i64,
    pub plays: u64,
}

impl WatchView {
    pub fn date_label(&self) -> Option<String> {
        let d = time::OffsetDateTime::from_unix_timestamp(self.at).ok()?;
        Some(format!(
            "{}-{:02}-{:02}  {:02}:{:02}",
            d.year(),
            u8::from(d.month()),
            d.day(),
            d.hour(),
            d.minute()
        ))
    }
}

const DAY_MS: i64 = 86_400_000;
const VIEWING: TableSpec<(&str, &str, u8), PlayedTime> = TableSpec::new("activity_playback_time");

#[derive(Default, Deserialize, Serialize)]
struct PlayedTime(u64);

impl Record for PlayedTime {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaybackUsage {
    pub watched_ms: u64,
    pub listened_ms: u64,
    pub anilist_linked_ms: u64,
    pub server_watched_ms: BTreeMap<ServerId, u64>,
    pub server_listened_ms: BTreeMap<ServerId, u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ActivityCategory {
    Music = 0,
    LiveTv = 1,
    SharedVideo = 2,
}

#[derive(Default, Deserialize, Serialize)]
struct DayCount(u32);

impl Record for DayCount {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityStats {
    pub recent: Vec<WatchView>,
    pub episodes_finished: u32,
    pub films_finished: u32,
    pub other_videos_finished: u32,
    pub videos_in_progress: u32,
    pub distinct_video_titles: u32,
    pub music_finished: u32,
    pub live_sessions: u32,
    pub manga_chapters_finished: u32,
    pub books_finished: u32,
    pub usage: PlaybackUsage,
    /// Dated playback activity for the last seven UTC days, oldest first.
    pub last_week: [u32; 7],
}

impl TrackingProfile {
    /// Called only on a completed, measured video session. Manual watched
    /// marks must never become Akaru viewing sessions.
    pub fn record_video_completion(
        &self,
        key: TitleKey,
        episode: Option<EpisodeRef>,
        title: &str,
    ) -> Result<(), TrackingError> {
        self.check_open()?;
        if self.synthetic || title.trim().is_empty() {
            return Ok(());
        }
        let write = self.store().write()?;
        {
            let mut table = write.open(&RECENT)?;
            let profile = self.profile_id().as_str();
            let mut list = table.get(profile)?.unwrap_or_default();
            let plays = list
                .0
                .iter()
                .find(|view| view.key == key && view.episode == episode)
                .map_or(1, |v| v.plays.saturating_add(1));
            list.0.insert(
                0,
                WatchView {
                    key,
                    episode,
                    at: Timestamp::now().unix_millis() / 1000,
                    title: title.trim().chars().take(180).collect(),
                    plays,
                },
            );
            list.0.truncate(48);
            table.insert(profile, &list)?;
        }
        write.commit()?;
        Ok(())
    }

    pub fn playback_usage(&self) -> Result<PlaybackUsage, TrackingError> {
        self.check_open()?;
        Ok(usage_snapshot(self.store(), self.profile_id())?)
    }

    pub fn activity_stats(&self) -> Result<ActivityStats, TrackingError> {
        self.check_open()?;
        snapshot(self.store(), self.profile_id(), Timestamp::now()).map_err(Into::into)
    }

    pub fn record_playback_time(
        &self,
        server: Option<&ServerId>,
        audio: bool,
        anilist_linked: bool,
        millis: u64,
    ) -> Result<(), TrackingError> {
        self.check_open()?;
        if millis == 0 {
            return Ok(());
        }
        let write = self.store().write()?;
        {
            let mut table = write.open(&VIEWING)?;
            let source = server.map_or("", ServerId::as_str);
            // 0 is video; 1 is audio; 2 is video with a known AniList match.
            let kind = if audio {
                1
            } else if anilist_linked {
                2
            } else {
                0
            };
            let key = (self.profile_id().as_str(), source, kind);
            let existing = table.get(key)?.unwrap_or_default();
            table.insert(key, &PlayedTime(existing.0.saturating_add(millis)))?;
        }
        write.commit()?;
        Ok(())
    }

    pub fn record_activity(&self, category: ActivityCategory) -> Result<(), TrackingError> {
        self.check_open()?;
        record(self.store(), self.profile_id(), category, Timestamp::now()).map_err(Into::into)
    }
}

fn day(at: Timestamp) -> u64 {
    u64::try_from(at.unix_millis().div_euclid(DAY_MS)).unwrap_or_default()
}

fn record(
    store: &Store,
    profile: &ProfileId,
    category: ActivityCategory,
    at: Timestamp,
) -> Result<(), StoreError> {
    let transaction = store.write()?;
    {
        let mut table = transaction.open(&DAILY)?;
        let key = (profile.as_str(), day(at), category as u8);
        let count = table.get(key)?.unwrap_or_default();
        table.insert(key, &DayCount(count.0.saturating_add(1)))?;
    }
    transaction.commit()
}

fn usage_snapshot(store: &Store, profile: &ProfileId) -> Result<PlaybackUsage, StoreError> {
    let read = store.read()?;
    let mut usage = PlaybackUsage::default();
    if let Some(table) = read.open_if_exists(&VIEWING)? {
        for row in table.range((profile.as_str(), "", 0)..)? {
            let (key, elapsed) = row?;
            let (owner, source, kind) = key.value();
            if owner != profile.as_str() {
                break;
            }
            let millis = elapsed.0;
            let (sum, servers) = if kind == 1 {
                (&mut usage.listened_ms, &mut usage.server_listened_ms)
            } else {
                if kind == 2 {
                    usage.anilist_linked_ms = usage.anilist_linked_ms.saturating_add(millis);
                }
                (&mut usage.watched_ms, &mut usage.server_watched_ms)
            };
            *sum = sum.saturating_add(millis);
            if !source.is_empty() {
                let value = servers.entry(ServerId::new(source)).or_insert(0_u64);
                *value = (*value).saturating_add(millis);
            }
        }
    }
    Ok(usage)
}

fn snapshot(
    store: &Store,
    profile: &ProfileId,
    now: Timestamp,
) -> Result<ActivityStats, StoreError> {
    let today = day(now);
    let mut stats = ActivityStats {
        recent: store
            .load(&RECENT, profile.as_str())?
            .unwrap_or_default()
            .0,
        ..ActivityStats::default()
    };

    let mut titles = BTreeSet::new();
    stats.videos_in_progress = continuity::activity(store, profile, |title, episode, at| {
        titles.insert(title.clone());
        let target = match (title, episode) {
            (TitleKey::Custom { source, .. }, _) if source.as_str() == "local-file" => {
                &mut stats.other_videos_finished
            }
            (_, EpisodeRef::Movie) => &mut stats.films_finished,
            (_, _) => &mut stats.episodes_finished,
        };
        *target = target.saturating_add(1);
        add_to_week(&mut stats.last_week, today, day(at), 1);
    })?;
    stats.distinct_video_titles = u32::try_from(titles.len()).unwrap_or(u32::MAX);

    let read = store.read()?;
    if let Some(table) = read.open_if_exists(&DAILY)? {
        for row in table.range((profile.as_str(), 0, 0)..)? {
            let (key, count) = row?;
            let (owner, date, kind) = key.value();
            if owner != profile.as_str() {
                break;
            }
            let target = match kind {
                value if value == ActivityCategory::Music as u8 => &mut stats.music_finished,
                value if value == ActivityCategory::LiveTv as u8 => &mut stats.live_sessions,
                value if value == ActivityCategory::SharedVideo as u8 => {
                    &mut stats.other_videos_finished
                }
                _ => continue,
            };
            *target = target.saturating_add(count.0);
            add_to_week(&mut stats.last_week, today, date, count.0);
        }
    }
    stats.usage = usage_snapshot(store, profile)?;
    (stats.manga_chapters_finished, stats.books_finished) =
        crate::reading::completed_reading(store, profile)?;
    Ok(stats)
}

fn add_to_week(week: &mut [u32; 7], today: u64, day: u64, value: u32) {
    if let Some(age) = today.checked_sub(day)
        && age < week.len() as u64
    {
        let index = week.len() - 1 - age as usize;
        week[index] = week[index].saturating_add(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MediaDuration, ResumePoint, ServerId, ServerItemId};

    #[test]
    fn stats_count_source_independent_playback_once_per_run_and_per_profile() {
        let store = Store::in_memory().unwrap();
        let alice = ProfileId::new("alice");
        let bob = ProfileId::new("bob");
        let title = TitleKey::Server {
            server: ServerId::new("jellyfin"),
            item: ServerItemId::new("fixture-title"),
        };
        let at = Timestamp::from_unix_millis(20 * DAY_MS);
        let point = ResumePoint {
            position: MediaDuration::default(),
            duration: None,
            updated_at: at,
        };
        for _ in 0..2 {
            continuity::write(
                &store,
                &alice,
                &title,
                &EpisodeRef::Main { number: 1 },
                "show",
                point,
                true,
            )
            .unwrap();
        }
        continuity::write(
            &store,
            &alice,
            &title,
            &EpisodeRef::Movie,
            "film",
            point,
            true,
        )
        .unwrap();
        continuity::write(
            &store,
            &bob,
            &title,
            &EpisodeRef::Movie,
            "film",
            point,
            true,
        )
        .unwrap();
        record(&store, &alice, ActivityCategory::Music, at).unwrap();
        record(
            &store,
            &alice,
            ActivityCategory::LiveTv,
            Timestamp::from_unix_millis(13 * DAY_MS),
        )
        .unwrap();
        let stats = snapshot(&store, &alice, at).unwrap();
        assert_eq!(
            (
                stats.episodes_finished,
                stats.films_finished,
                stats.music_finished,
                stats.live_sessions
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(stats.distinct_video_titles, 1);
        assert_eq!(stats.last_week, [0, 0, 0, 0, 0, 0, 3]);
        assert_eq!(snapshot(&store, &bob, at).unwrap().last_week[6], 1);
    }
}
