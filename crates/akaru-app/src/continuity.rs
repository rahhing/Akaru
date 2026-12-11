use akaru_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{EpisodeRef, MediaDuration, ProfileId, Timestamp, TitleKey};

type EpisodeKey = (&'static str, &'static [u8]);

const RESUME: TableSpec<EpisodeKey, ResumePoint> = TableSpec::new("continuity");
const WATCHED: TableSpec<EpisodeKey, EpisodeWatchState> = TableSpec::new("episode_watch_state");
const WATCH_OPS: TableSpec<(&str, &str), WatchOperation> = TableSpec::new("watch_ops");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ResumePoint {
    pub position: MediaDuration,
    pub duration: Option<MediaDuration>,
    pub updated_at: Timestamp,
}

impl Record for ResumePoint {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct EpisodeWatchState {
    pub last_watched_at: Timestamp,
    pub play_count: u32,
}

impl Record for EpisodeWatchState {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Continuity {
    pub resume: Option<ResumePoint>,
    pub watched: Option<EpisodeWatchState>,
}

#[derive(Deserialize, Serialize)]
struct WatchOperation {
    title: TitleKey,
    episode: EpisodeRef,
    watched_at: Timestamp,
}

impl Record for WatchOperation {}

#[derive(Debug, thiserror::Error)]
pub enum ContinuityError {
    #[error("could not encode an episode identity")]
    EpisodeKey(#[source] postcard::Error),
    #[error("could not store episode continuity")]
    Store(#[from] StoreError),
}

pub(crate) fn read(
    store: &Store,
    profile: &ProfileId,
    title: &TitleKey,
    episode: &EpisodeRef,
) -> Result<Continuity, ContinuityError> {
    let identity = postcard::to_allocvec(&(title, episode)).map_err(ContinuityError::EpisodeKey)?;
    let key = (profile.as_str(), identity.as_slice());
    let transaction = store.read()?;

    let resume = transaction
        .open_if_exists(&RESUME)?
        .map(|table| table.get(key))
        .transpose()?
        .flatten();
    let watched = transaction
        .open_if_exists(&WATCHED)?
        .map(|table| table.get(key))
        .transpose()?
        .flatten();

    Ok(Continuity { resume, watched })
}

pub(crate) fn write(
    store: &Store,
    profile: &ProfileId,
    title: &TitleKey,
    episode: &EpisodeRef,
    run: &str,
    point: ResumePoint,
    completed: bool,
) -> Result<(), ContinuityError> {
    let identity = postcard::to_allocvec(&(title, episode)).map_err(ContinuityError::EpisodeKey)?;
    let key = (profile.as_str(), identity.as_slice());
    let transaction = store.write()?;

    {
        let mut resume = transaction.open(&RESUME)?;
        let mut watched = transaction.open(&WATCHED)?;

        let previous = watched.get(key)?;
        let existing = resume.get(key)?;

        if completed {
            let mut operations = transaction.open(&WATCH_OPS)?;
            let operation_key = (profile.as_str(), run);

            if operations.get(operation_key)?.is_none() {
                operations.insert(
                    operation_key,
                    &WatchOperation {
                        title: title.clone(),
                        episode: episode.clone(),
                        watched_at: point.updated_at,
                    },
                )?;
                watched.insert(
                    key,
                    &EpisodeWatchState {
                        last_watched_at: previous.map_or(point.updated_at, |entry| {
                            entry.last_watched_at.max(point.updated_at)
                        }),
                        play_count: previous.map_or(1, |entry| entry.play_count.saturating_add(1)),
                    },
                )?;
            }

            if existing.is_some_and(|entry| entry.updated_at <= point.updated_at) {
                resume.remove(key)?;
            }
        } else if previous.is_none_or(|entry| entry.last_watched_at <= point.updated_at)
            && existing.is_none_or(|entry| entry.updated_at <= point.updated_at)
        {
            if point.position == MediaDuration::default() {
                resume.remove(key)?;
            } else {
                resume.insert(key, &point)?;
            }
        }
    }

    transaction.commit()?;

    Ok(())
}

pub(crate) fn activity(
    store: &Store,
    profile: &ProfileId,
    mut completed: impl FnMut(&TitleKey, &EpisodeRef, Timestamp),
) -> Result<u32, StoreError> {
    let read = store.read()?;
    let profile = profile.as_str();

    if let Some(table) = read.open_if_exists(&WATCH_OPS)? {
        for row in table.range((profile, "")..)? {
            let (key, operation) = row?;
            if key.value().0 != profile {
                break;
            }
            completed(&operation.title, &operation.episode, operation.watched_at);
        }
    }

    let mut in_progress = 0u32;
    if let Some(table) = read.open_if_exists(&RESUME)? {
        for row in table.range((profile, &[][..])..)? {
            let (key, _) = row?;
            if key.value().0 != profile {
                break;
            }
            in_progress = in_progress.saturating_add(1);
        }
    }
    Ok(in_progress)
}
