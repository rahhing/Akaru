use std::{collections::BTreeMap, time::Duration};

use akaru_calendar::{CalendarEntry, ReleaseFilter, ReleaseKind, TimeRange, merge_and_filter};
use akaru_store::{Record, TableSpec};
use akaru_types::{ProfileId, Timestamp, TitleKey};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use crate::{
    App, CalendarSnapshot, ProfilePreferenceError, ResolvedCalendarEntry,
    context::ProfilePreference,
};

const PATIENCE_WITH_ANILIST: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum EpisodeReminders {
    #[default]
    Unasked,
    Off,
    On,
}

impl Record for EpisodeReminders {}

impl ProfilePreference for EpisodeReminders {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("episode_reminders");
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reminder {
    pub name: String,
    pub heading: String,
    pub text: String,
    pub link: String,
    pub at: Timestamp,
}

impl Reminder {
    fn of(at: Timestamp, title: &TitleKey, kind: ReleaseKind, batch: &Batch) -> Option<Self> {
        let link = serde_json::to_string(title).ok()?;

        Some(Self {
            name: format!("{link}:{}:{}", kind.tag(), batch.first),
            heading: batch.heading.clone(),
            text: batch.text(kind),
            link,
            at,
        })
    }

    pub fn title(link: &str) -> Option<TitleKey> {
        serde_json::from_str(link).ok()
    }
}

struct Batch {
    heading: String,
    first: u32,
    last: u32,
    movie: bool,
    episode_title: Option<String>,
}

impl Batch {
    fn begin(entry: &CalendarEntry, episode_title: Option<String>) -> Self {
        Self {
            heading: entry.title.trim().to_owned(),
            first: entry.episode_number,
            last: entry.episode_number,
            movie: entry.is_movie,
            episode_title,
        }
    }

    fn add(&mut self, entry: &CalendarEntry) {
        self.first = self.first.min(entry.episode_number);
        self.last = self.last.max(entry.episode_number);
    }

    fn text(&self, kind: ReleaseKind) -> String {
        let several = self.last > self.first;
        let what = if self.movie {
            "the movie".to_owned()
        } else if several {
            format!("episodes {} to {}", self.first, self.last)
        } else {
            format!("episode {}", self.first)
        };

        let sentence = match kind {
            ReleaseKind::Dub => format!("The dub of {what} is out"),
            _ if several => format!("{} are out", capitalised(&what)),
            _ => format!("{} is out", capitalised(&what)),
        };

        match &self.episode_title {
            Some(title) if !several => format!("{sentence}: {title}"),
            _ => sentence,
        }
    }
}

fn capitalised(words: &str) -> String {
    let mut letters = words.chars();

    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

fn plan(
    entries: Vec<ResolvedCalendarEntry>,
    filter: ReleaseFilter,
    now: Timestamp,
    limit: usize,
    episode_title: impl Fn(&CalendarEntry) -> Option<String>,
) -> Vec<Reminder> {
    let awaited = entries.into_iter().filter(|item| {
        let entry = &item.entry;

        entry.air_time > now
            && !item.watched
            && !entry.delayed
            && (entry.is_movie || entry.episode_number > 0)
            && !entry.title.trim().is_empty()
    });
    let mut batches = BTreeMap::<(Timestamp, TitleKey, ReleaseKind), Batch>::new();

    for item in merge_and_filter(awaited, |item| &item.entry, None, filter) {
        let entry = item.entry;
        let Some(title) = entry.title_key.clone() else {
            continue;
        };

        batches
            .entry((entry.air_time, title, entry.release_kind))
            .and_modify(|batch| batch.add(&entry))
            .or_insert_with(|| Batch::begin(&entry, episode_title(&entry)));
    }

    batches
        .iter()
        .filter_map(|((at, title, kind), batch)| Reminder::of(*at, title, *kind, batch))
        .take(limit)
        .collect()
}

impl App {
    pub fn episode_reminders(&self) -> Result<EpisodeReminders, ProfilePreferenceError> {
        self.preference()
    }

    pub async fn set_episode_reminders(
        &self,
        profile: ProfileId,
        choice: EpisodeReminders,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, choice).await
    }

    pub async fn next_reminders(
        &self,
        range: TimeRange,
        now: Timestamp,
        limit: usize,
    ) -> Option<Vec<Reminder>> {
        let snapshot = self.followed_releases(range).await?;
        let filter = self
            .calendar_preferences()
            .unwrap_or_default()
            .release_filter;
        let hides_spoilers = self
            .settings()
            .is_ok_and(|settings| settings.interface.content.hide_spoilers);

        Some(plan(snapshot.entries, filter, now, limit, |entry| {
            (!hides_spoilers)
                .then(|| self.episode_title(entry))
                .flatten()
        }))
    }

    async fn followed_releases(&self, range: TimeRange) -> Option<CalendarSnapshot> {
        let ranges = [range];
        let snapshot = if self.is_offline_mode() {
            self.calendar_cached(&ranges).ok()?
        } else {
            match timeout(PATIENCE_WITH_ANILIST, self.calendar(&ranges, false)).await {
                Ok(snapshot) => snapshot.ok()?,
                Err(_) => self.calendar_cached(&ranges).ok()?,
            }
        };
        let is_known = snapshot.last_updated.is_some() || snapshot.tracked_count == 0;

        is_known.then_some(snapshot)
    }

    fn episode_title(&self, entry: &CalendarEntry) -> Option<String> {
        let details = self.cached_anime(&TitleKey::AniList(entry.anilist_id?))?;
        let episode = details.episodes.get(&entry.episode_number.to_string())?;

        episode
            .title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty() && !is_numbered(title))
            .map(str::to_owned)
    }
}

fn is_numbered(title: &str) -> bool {
    title
        .strip_prefix("Episode ")
        .is_some_and(|number| number.parse::<u32>().is_ok())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_calendar::{CalendarSourceKind, ReleaseFlags};
    use akaru_types::{AniListId, ArtworkSet};

    use super::*;
    use crate::{MemorySecretStore, StartConfig};

    const NOW: i64 = 1_797_350_000_000;
    const HOUR: i64 = 60 * 60 * 1000;

    fn release(id: u32, episode: u32, hours: i64, kind: ReleaseKind) -> ResolvedCalendarEntry {
        ResolvedCalendarEntry {
            entry: CalendarEntry {
                title_key: Some(TitleKey::AniList(AniListId::new(id))),
                anilist_id: Some(AniListId::new(id)),
                mal_id: None,
                title: format!("Title {id}"),
                episode_number: episode,
                total_episodes: Some(12),
                air_time: Timestamp::from_unix_millis(NOW + hours * HOUR),
                release_kind: kind,
                flags: ReleaseFlags::default(),
                delayed: false,
                artwork: ArtworkSet::default(),
                source: CalendarSourceKind::AniListAiring,
                is_movie: false,
            },
            watched: false,
            resolvable: true,
        }
    }

    fn planned(entries: Vec<ResolvedCalendarEntry>, filter: ReleaseFilter) -> Vec<Reminder> {
        plan(
            entries,
            filter,
            Timestamp::from_unix_millis(NOW),
            60,
            |_| None,
        )
    }

    fn texts(reminders: &[Reminder]) -> Vec<&str> {
        reminders
            .iter()
            .map(|reminder| reminder.text.as_str())
            .collect()
    }

    #[test]
    fn the_next_episodes_come_first_and_name_their_title() {
        let reminders = planned(
            vec![
                release(2, 4, 30, ReleaseKind::Sub),
                release(1, 8, 2, ReleaseKind::Sub),
            ],
            ReleaseFilter::Both,
        );

        assert_eq!(texts(&reminders), ["Episode 8 is out", "Episode 4 is out"]);
        assert_eq!(reminders[0].heading, "Title 1");
        assert_eq!(reminders[0].at.unix_millis(), NOW + 2 * HOUR);
        assert_eq!(
            Reminder::title(&reminders[0].link),
            Some(TitleKey::AniList(AniListId::new(1)))
        );
    }

    #[test]
    fn what_has_aired_was_watched_or_is_delayed_needs_no_reminder() {
        let aired = release(1, 7, 0, ReleaseKind::Sub);
        let mut watched = release(2, 3, 1, ReleaseKind::Sub);
        let mut delayed = release(3, 5, 1, ReleaseKind::Dub);

        watched.watched = true;
        delayed.entry.delayed = true;

        assert!(planned(vec![aired, watched, delayed], ReleaseFilter::Both).is_empty());
    }

    #[test]
    fn a_dub_says_so_and_the_choice_of_the_schedule_is_kept() {
        let both = || {
            vec![
                release(1, 8, 1, ReleaseKind::Sub),
                release(1, 5, 2, ReleaseKind::Dub),
            ]
        };

        assert_eq!(
            texts(&planned(both(), ReleaseFilter::Both)),
            ["Episode 8 is out", "The dub of episode 5 is out"]
        );
        assert_eq!(
            texts(&planned(both(), ReleaseFilter::DubOnly)),
            ["The dub of episode 5 is out"]
        );
        assert_eq!(
            texts(&planned(both(), ReleaseFilter::PreferSub)),
            ["Episode 8 is out"]
        );
    }

    #[test]
    fn episodes_that_come_out_together_share_one_reminder() {
        let season = (1..=12)
            .map(|episode| release(1, episode, 5, ReleaseKind::Sub))
            .collect();

        assert_eq!(
            texts(&planned(season, ReleaseFilter::Both)),
            ["Episodes 1 to 12 are out"]
        );
    }

    #[test]
    fn a_movie_has_no_episode_number() {
        let mut movie = release(1, 1, 5, ReleaseKind::Sub);

        movie.entry.is_movie = true;

        assert_eq!(
            texts(&planned(vec![movie], ReleaseFilter::Both)),
            ["The movie is out"]
        );
    }

    #[test]
    fn a_reminder_keeps_its_name_when_its_time_moves() {
        let before = planned(
            vec![release(1, 8, 2, ReleaseKind::Sub)],
            ReleaseFilter::Both,
        );
        let after = planned(
            vec![release(1, 8, 26, ReleaseKind::Sub)],
            ReleaseFilter::Both,
        );
        let dub = planned(
            vec![release(1, 8, 2, ReleaseKind::Dub)],
            ReleaseFilter::Both,
        );

        assert_eq!(before[0].name, after[0].name);
        assert_ne!(before[0], after[0]);
        assert_ne!(before[0].name, dub[0].name);
    }

    #[test]
    fn a_phone_takes_only_the_next_ones() {
        let weeks = (1..=80)
            .map(|episode| release(1, episode, i64::from(episode), ReleaseKind::Sub))
            .collect();
        let reminders = plan(
            weeks,
            ReleaseFilter::Both,
            Timestamp::from_unix_millis(NOW),
            60,
            |_| None,
        );

        assert_eq!(reminders.len(), 60);
        assert_eq!(reminders[59].text, "Episode 60 is out");
    }

    #[test]
    fn the_name_of_an_episode_follows_when_it_may() {
        let one = vec![release(1, 8, 2, ReleaseKind::Sub)];
        let reminders = plan(
            one,
            ReleaseFilter::Both,
            Timestamp::from_unix_millis(NOW),
            60,
            |_| Some("The long way home".to_owned()),
        );

        assert_eq!(texts(&reminders), ["Episode 8 is out: The long way home"]);
        assert!(is_numbered("Episode 8"));
        assert!(!is_numbered("Episode of rain"));
    }

    #[tokio::test]
    async fn the_choice_belongs_to_a_profile_and_nothing_followed_means_no_reminders() {
        let directory = tempfile::tempdir().unwrap();
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("reminders.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let first = app.active_profile().unwrap().id;
        let second = app.create_profile("Second".into(), None).await.unwrap();
        let range = TimeRange::new(
            Timestamp::from_unix_millis(NOW),
            Timestamp::from_unix_millis(NOW + 24 * HOUR),
        );

        app.set_offline_mode(true).unwrap();

        assert_eq!(app.episode_reminders().unwrap(), EpisodeReminders::Unasked);

        app.set_episode_reminders(first, EpisodeReminders::On)
            .await
            .unwrap();

        assert_eq!(app.episode_reminders().unwrap(), EpisodeReminders::On);
        assert_eq!(
            app.next_reminders(range, range.start, 60).await,
            Some(Vec::new())
        );

        app.switch_profile(second.id, None).await.unwrap();

        assert_eq!(app.episode_reminders().unwrap(), EpisodeReminders::Unasked);

        app.shutdown().await;
    }
}
