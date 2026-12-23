use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_servers::{Item, MediaKind};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::{
    App, MediaDuration, MediaError, PlayOptions, PlaybackCue, PlaybackPreferences, PlaybackSession,
    ProfileId, TitleKey,
    context::capability,
    playback::{EpisodeLocation, SkipKind},
    server_catalog::all_children,
};

const COUNTDOWN: Duration = Duration::from_secs(10);
const END_WINDOW: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    pub key: TitleKey,
    pub title: String,
}

impl From<&Item> for QueueItem {
    fn from(item: &Item) -> Self {
        Self {
            key: item.key.clone(),
            title: item.title.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QueueEntry {
    id: Uuid,
    item: QueueItem,
}

impl From<QueueItem> for QueueEntry {
    fn from(item: QueueItem) -> Self {
        Self {
            id: Uuid::new_v4(),
            item,
        }
    }
}

#[derive(Default)]
pub(crate) struct PlayQueues(Mutex<HashMap<ProfileId, VecDeque<QueueEntry>>>);

impl PlayQueues {
    fn change<T>(
        &self,
        profile: ProfileId,
        update: impl FnOnce(&mut VecDeque<QueueEntry>) -> T,
    ) -> T {
        update(self.0.lock().entry(profile).or_default())
    }

    fn head(&self, profile: &ProfileId) -> Option<QueueEntry> {
        self.0.lock().get(profile)?.front().cloned()
    }
}

pub struct ResolvedNext {
    pub item: QueueItem,
    pub playback: Arc<PlaybackSession>,
    profile: ProfileId,
    expected_head: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NextAction {
    #[default]
    Hidden,
    Offer,
    Countdown(u32),
    Advance,
}

#[derive(Default)]
pub struct BingeCountdown {
    cancelled: bool,
    elapsed: Duration,
    tick: Option<Instant>,
}

impl BingeCountdown {
    pub fn prefetch_at(position: Duration, duration: Duration) -> bool {
        !duration.is_zero() && position.as_nanos() * 5 >= duration.as_nanos() * 4
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.tick = None;
    }

    pub fn update(
        &mut self,
        now: Instant,
        position: Duration,
        duration: Duration,
        credits: Option<Duration>,
        paused: bool,
        auto_play: bool,
    ) -> NextAction {
        let show_at = credits.unwrap_or_else(|| {
            duration
                .saturating_sub(END_WINDOW)
                .max(duration.mul_f64(0.8))
        });

        if self.cancelled || duration.is_zero() || position < show_at {
            self.elapsed = Duration::ZERO;
            self.tick = None;
            return NextAction::Hidden;
        }

        if !auto_play {
            self.elapsed = Duration::ZERO;
            self.tick = None;
            return NextAction::Offer;
        }

        if paused {
            self.tick = None;
        } else if let Some(previous) = self.tick.replace(now) {
            self.elapsed = self
                .elapsed
                .saturating_add(now.saturating_duration_since(previous));
        }

        let remaining = COUNTDOWN.saturating_sub(self.elapsed);

        if remaining.is_zero() {
            NextAction::Advance
        } else {
            NextAction::Countdown(remaining.as_secs_f64().ceil() as u32)
        }
    }
}

pub fn skip_target(cue: &PlaybackCue, at: MediaDuration) -> Option<MediaDuration> {
    (cue.start <= at && at < cue.end).then_some(cue.end)
}

pub fn automatic_skip(kind: &str, preferences: PlaybackPreferences) -> bool {
    SkipKind::parse(kind).is_some_and(|kind| kind.automatic(preferences))
}

impl App {
    pub fn queued_items(&self) -> Result<Vec<QueueItem>, MediaError> {
        let profile = self.queue_profile()?;

        Ok(self.play_queues.change(profile, |entries| {
            entries.iter().map(|entry| entry.item.clone()).collect()
        }))
    }

    pub fn has_queued_items(&self) -> bool {
        self.queue_profile().is_ok_and(|profile| {
            self.play_queues
                .0
                .lock()
                .get(&profile)
                .is_some_and(|queue| !queue.is_empty())
        })
    }

    pub fn play_next(&self, item: QueueItem) -> Result<(), MediaError> {
        let profile = self.queue_profile()?;

        self.play_queues
            .change(profile, |entries| entries.push_front(item.into()));

        Ok(())
    }

    pub fn add_to_queue(&self, item: QueueItem) -> Result<(), MediaError> {
        let profile = self.queue_profile()?;

        self.play_queues
            .change(profile, |entries| entries.push_back(item.into()));

        Ok(())
    }

    pub fn shuffle_queue(&self) -> Result<(), MediaError> {
        let profile = self.queue_profile()?;

        self.play_queues.change(profile, |entries| {
            entries
                .make_contiguous()
                .sort_by_cached_key(|_| Uuid::new_v4());
        });

        Ok(())
    }

    pub fn clear_queue(&self) -> Result<(), MediaError> {
        let profile = self.queue_profile()?;

        self.play_queues.change(profile, VecDeque::clear);

        Ok(())
    }

    pub(crate) fn replace_queue(&self, profile: ProfileId, items: impl Iterator<Item = QueueItem>) {
        self.play_queues.change(profile, |entries| {
            *entries = items.map(QueueEntry::from).collect();
        });
    }

    pub async fn resolve_up_next(
        &self,
        current: &PlaybackSession,
    ) -> Result<Option<ResolvedNext>, MediaError> {
        self.resolve_next(Some(current)).await
    }

    pub async fn resolve_queued_next(&self) -> Result<Option<ResolvedNext>, MediaError> {
        self.resolve_next(None).await
    }

    pub async fn adjacent_episodes(
        &self,
        current: &PlaybackSession,
    ) -> Result<(Option<QueueItem>, Option<QueueItem>), MediaError> {
        let (_, profile) = self.media_profile()?;
        let (owner, connection) = current.connection()?;

        if !Arc::ptr_eq(&profile, &owner) {
            return Err(MediaError::ConnectionChanged);
        }

        let location = current.episode_location().clone();

        profile
            .run(async move {
                let (previous, next) = tokio::join!(
                    adjacent_episode(&connection, &location, Direction::Previous),
                    adjacent_episode(&connection, &location, Direction::Next),
                );

                owner.ensure_current(&connection)?;

                Ok((previous.ok().flatten(), next.ok().flatten()))
            })
            .await
    }

    async fn resolve_next(
        &self,
        current: Option<&PlaybackSession>,
    ) -> Result<Option<ResolvedNext>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();
        let connection = current.map(PlaybackSession::connection).transpose()?;

        if connection
            .as_ref()
            .is_some_and(|(current, _)| !Arc::ptr_eq(&profile, current))
        {
            return Err(MediaError::ConnectionChanged);
        }

        let profile_id = profile.profile.profile().id.clone();
        let queued = self.play_queues.head(&profile_id);
        let expected_head = queued.as_ref().map(|entry| entry.id);
        let location = current.map(|current| current.episode_location().clone());
        let connection = connection.map(|(_, connection)| connection);

        profile
            .run(async move {
                let item = if let Some(entry) = queued {
                    Some(entry.item)
                } else if let Some((connection, location)) =
                    connection.as_ref().zip(location.as_ref())
                {
                    adjacent_episode(connection, location, Direction::Next).await?
                } else {
                    None
                };
                let Some(item) = item else {
                    return Ok(None);
                };
                let playback = owner
                    .prepare_playback(&media, item.key.clone(), PlayOptions::default())
                    .await?;

                if let Some(connection) = &connection {
                    owner.ensure_current(connection)?;
                }

                Ok(Some(ResolvedNext {
                    item,
                    playback: Arc::new(playback),
                    profile: profile_id,
                    expected_head,
                }))
            })
            .await
    }

    pub fn claim_up_next(&self, next: &ResolvedNext) -> Result<bool, MediaError> {
        self.claim_next(&next.playback, &next.profile, next.expected_head)
    }

    fn queue_profile(&self) -> Result<ProfileId, MediaError> {
        self.active_profile()
            .map(|profile| profile.id)
            .ok_or(MediaError::ProfileRequired)
    }

    fn claim_next(
        &self,
        playback: &PlaybackSession,
        profile: &ProfileId,
        expected_head: Option<Uuid>,
    ) -> Result<bool, MediaError> {
        let _connection = playback.connection()?;

        if self.queue_profile()? != *profile {
            return Err(MediaError::ConnectionChanged);
        }

        Ok(self.play_queues.change(profile.clone(), |entries| {
            if entries.front().map(|entry| entry.id) != expected_head {
                return false;
            }
            if expected_head.is_some() {
                entries.pop_front();
            }

            true
        }))
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Previous,
    Next,
}

impl Direction {
    fn order(self, number: u32) -> u32 {
        match self {
            Self::Previous => u32::MAX - number,
            Self::Next => number,
        }
    }

    fn follows(self, number: u32, current: u32) -> bool {
        self.order(number) > self.order(current)
    }
}

async fn adjacent_episode(
    session: &akaru_servers::ServerSession,
    location: &EpisodeLocation,
    direction: Direction,
) -> Result<Option<QueueItem>, MediaError> {
    let (MediaKind::Episode, Some(episode)) = (location.kind, location.episode) else {
        return Ok(None);
    };
    let browse = session
        .source
        .browse()
        .ok_or_else(|| capability(session, "episode browsing"))?;
    let parent = location.parent.as_ref().or(location.series.as_ref());

    if let Some(parent) = parent {
        let siblings = all_children(browse, parent).await?;
        let same_season = siblings.iter().filter(|item| {
            item.kind == MediaKind::Episode
                && item.season.or(location.season) == location.season
                && item
                    .episode
                    .is_some_and(|number| direction.follows(number, episode))
        });

        if let Some(next) =
            same_season.min_by_key(|item| item.episode.map(|number| direction.order(number)))
        {
            return Ok(Some(next.into()));
        }
    }

    let (Some(series), Some(season)) = (&location.series, location.season) else {
        return Ok(None);
    };
    let children = all_children(browse, series).await?;

    let mut later = children
        .iter()
        .filter(|item| {
            matches!(item.kind, MediaKind::Season | MediaKind::Episode)
                && item
                    .season
                    .is_some_and(|number| direction.follows(number, season))
        })
        .collect::<Vec<_>>();

    let order = |number: Option<u32>| number.map(|number| direction.order(number));

    later.sort_by_key(|item| (order(item.season), order(item.episode)));

    for item in later {
        if item.kind == MediaKind::Episode && item.episode.is_some() {
            return Ok(Some(item.into()));
        }
        if item.kind == MediaKind::Season
            && let Some(next) = all_children(browse, &item.id)
                .await?
                .iter()
                .filter(|item| item.kind == MediaKind::Episode && item.episode.is_some())
                .min_by_key(|item| order(item.episode))
        {
            return Ok(Some(next.into()));
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::{BingeCountdown, NextAction};

    #[test]
    fn prefetch_at_eighty_percent_then_count_down_and_cancel() {
        let now = Instant::now();
        let duration = Duration::from_secs(100);
        let credits = Some(Duration::from_secs(90));
        let position = |seconds| Duration::from_secs(seconds);
        let mut countdown = BingeCountdown::default();

        assert!(!BingeCountdown::prefetch_at(position(79), duration));
        assert!(BingeCountdown::prefetch_at(position(80), duration));
        assert_eq!(
            countdown.update(now, position(89), duration, credits, false, true),
            NextAction::Hidden
        );
        assert_eq!(
            countdown.update(now, position(90), duration, credits, false, false),
            NextAction::Offer
        );
        assert_eq!(
            countdown.update(now, position(90), duration, credits, false, true),
            NextAction::Countdown(10)
        );
        assert_eq!(
            countdown.update(
                now + position(4),
                position(94),
                duration,
                credits,
                false,
                true
            ),
            NextAction::Countdown(6)
        );
        assert_eq!(
            countdown.update(
                now + position(5),
                position(94),
                duration,
                credits,
                true,
                true
            ),
            NextAction::Countdown(6)
        );
        assert_eq!(
            countdown.update(
                now + position(12),
                position(94),
                duration,
                credits,
                false,
                true
            ),
            NextAction::Countdown(6)
        );
        assert_eq!(
            countdown.update(now + position(18), duration, duration, credits, false, true),
            NextAction::Advance
        );

        countdown.cancel();

        assert_eq!(
            countdown.update(now + position(20), duration, duration, credits, false, true),
            NextAction::Hidden
        );
    }
}
