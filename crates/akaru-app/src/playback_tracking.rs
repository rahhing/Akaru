use std::{
    sync::{Arc, Weak},
    time::Duration,
};

use akaru_anilist::{
    PlaybackOutcome, PlaybackSample, PlaybackSession, RewatchMode, WatchThreshold,
};
use akaru_downloads::LocalCopy;
use akaru_ids::{CatalogId, CatalogQuery, Entry, Index, ProgressScope};
use akaru_servers::{Item, MediaKind};
use akaru_trackers::MalProgress;
use akaru_types::{IdLinks, MalId};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::{
    AniListId, AniListScope, App, EpisodeRef, MediaDuration, MediaIds, MediaTarget, PlaybackEvent,
    PlaybackProgress, ScopeClosed, SpecialCode, Timestamp, TitleKey,
    anilist::active_scope,
    continuity::{self, ResumePoint},
    tracking::{SERVICES, TrackerSettings, TrackingError, TrackingProfile, TrackingSettings},
};

const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackIdentity {
    pub title: TitleKey,
    pub episode: EpisodeRef,
    pub anilist: Option<AniListId>,
    pub mal: Option<MalId>,
    pub episode_total: Option<u32>,
    pub history: Option<MediaTarget>,
}

impl PlaybackIdentity {
    pub fn new(title: TitleKey, episode: EpisodeRef) -> Self {
        let anilist = match &title {
            TitleKey::AniList(id) => Some(*id),
            _ => None,
        };

        Self {
            title,
            episode,
            anilist,
            mal: None,
            episode_total: None,
            history: None,
        }
    }

    pub(crate) fn mal_progress(&self) -> Option<MalProgress> {
        let id = self.mal?;
        let (episode, movie) = match self.episode {
            EpisodeRef::Main { number } if number > 0 => (Some(number), false),
            EpisodeRef::Movie => (None, true),
            _ => return None,
        };

        Some(MalProgress {
            id,
            episode,
            mapped_progress: episode,
            movie,
        })
    }

    pub(crate) fn for_server(item: &Item, show: Option<&Item>, index: Option<&Index>) -> Self {
        let movie = item.kind == MediaKind::Movie;
        let ids = show.map_or_else(
            || item.ids.clone(),
            |show| merge_links(&show.ids, &item.ids),
        );

        let query = CatalogQuery {
            movie,
            hama_anidb: ids.anidb.map(|id| id.get()),
            tvdb: ids.tvdb.map(|id| id.get()),
            tmdb: ids.tmdb.map(|id| id.id),
            imdb: ids.imdb.as_ref().map(|id| id.as_str().to_owned()),
            season: item.season.and_then(|season| season.try_into().ok()),
            episode: item.episode.and_then(|number| number.try_into().ok()),
        };
        let resolution = index.map(|index| index.resolve(&query)).unwrap_or_default();
        let anilist = anilist_id(resolution.entry).or(ids.anilist);
        let mal = mal_id(resolution.entry).or(ids.mal);
        let anime_number = match resolution.progress_scope {
            Some(ProgressScope::Mapped) => resolution
                .episode
                .map(|episode| u32::from(episode.anime.number)),
            Some(ProgressScope::Season | ProgressScope::Show) => item.episode,
            None if resolution.episode.is_none() && item.season == Some(1) => item.episode,
            None => None,
        };
        let title = anilist
            .map(TitleKey::AniList)
            .or_else(|| ids.tmdb.map(TitleKey::Tmdb))
            .or_else(|| show.map(|show| show.key.clone()))
            .unwrap_or_else(|| item.key.clone());

        let episode = if movie {
            EpisodeRef::Movie
        } else if let Some(number) =
            anime_number.filter(|number| *number > 0 && (anilist.is_some() || mal.is_some()))
        {
            EpisodeRef::Main { number }
        } else {
            server_episode(item)
        };
        let mut identity = Self::new(title, episode);

        identity.anilist = anilist.filter(|_| movie || anime_number.is_some());
        identity.mal = mal.filter(|_| movie || anime_number.is_some());

        let history = MediaIds {
            imdb: ids.imdb,
            tvdb: ids.tvdb,
            tmdb: ids.tmdb,
            simkl: simkl_id(resolution.entry),
            trakt: None,
        };

        identity.history = if movie {
            Some(MediaTarget::movie(history))
        } else {
            item.season
                .zip(item.episode)
                .map(|(season, number)| MediaTarget::episode(history, season, number))
        };

        identity
    }

    pub(crate) fn for_saved_copy(
        copy: &LocalCopy,
        item: Option<&Item>,
        show: Option<&Item>,
        index: Option<&Index>,
    ) -> Option<Self> {
        if let Some(item) = item
            && (item.kind == MediaKind::Movie || show.is_some())
        {
            return Some(Self::for_server(item, show, index));
        }

        let title = copy.canonical_title.clone()?;
        let stored = copy.canonical_episode.clone();

        let numbered_by_its_server = matches!(title, TitleKey::Server { .. })
            && matches!(stored, Some(EpisodeRef::Main { .. }));

        let episode = numbered_by_its_server
            .then(|| numbered_episode(copy.metadata.season, copy.metadata.episode))
            .flatten()
            .or(stored)
            .unwrap_or(EpisodeRef::Movie);

        Some(Self::new(title, episode))
    }
}

fn server_episode(item: &Item) -> EpisodeRef {
    numbered_episode(item.season, item.episode).unwrap_or_else(|| EpisodeRef::Special {
        code: SpecialCode::new(item.id.as_str()),
    })
}

fn numbered_episode(season: Option<u32>, episode: Option<u32>) -> Option<EpisodeRef> {
    match (season, episode) {
        (Some(1) | None, Some(number)) if number > 0 => Some(EpisodeRef::Main { number }),
        (Some(season), Some(number)) => Some(EpisodeRef::Special {
            code: SpecialCode::new(format!("S{season:02}E{number:02}")),
        }),
        _ => None,
    }
}

fn merge_links(show: &IdLinks, episode: &IdLinks) -> IdLinks {
    IdLinks {
        anilist: show.anilist.or(episode.anilist),
        mal: show.mal.or(episode.mal),
        anidb: show.anidb.or(episode.anidb),
        tvdb: show.tvdb.or(episode.tvdb),
        tmdb: show.tmdb.or(episode.tmdb),
        imdb: show.imdb.clone().or_else(|| episode.imdb.clone()),
        plex_show_key: show.plex_show_key.clone(),
    }
}

fn anilist_id(entry: Option<&Entry>) -> Option<AniListId> {
    entry?.ids.iter().find_map(|id| match id {
        CatalogId::AniList(id) => Some(AniListId::new(*id)),
        _ => None,
    })
}

fn mal_id(entry: Option<&Entry>) -> Option<MalId> {
    entry?.ids.iter().find_map(|id| match id {
        CatalogId::MyAnimeList(id) => Some(MalId::new(*id)),
        _ => None,
    })
}

fn simkl_id(entry: Option<&Entry>) -> Option<u32> {
    entry?.ids.iter().find_map(|id| match id {
        CatalogId::Simkl(id) => Some(*id),
        _ => None,
    })
}

impl App {
    pub fn track_playback(
        &self,
        mut identity: PlaybackIdentity,
    ) -> Result<TrackingPlayback, TrackingError> {
        if let Some(index) = self.tracking.index.read().as_deref()
            && let Some(id) = identity.anilist
            && let Some(entry) = index.lookup(&CatalogId::AniList(id.get())).next()
        {
            identity.mal = identity.mal.or_else(|| mal_id(Some(entry)));
        }

        self.tracking()?.playback(identity)
    }
}

struct RewatchRequest {
    at: Timestamp,
    sample: PlaybackSample,
    scope: AniListScope,
    account: Option<i32>,
}

struct WatchRun {
    anilist: Option<PlaybackSession>,
    anilist_binding: Option<(AniListScope, Option<i32>)>,
    pending_rewatch: Option<RewatchRequest>,
    checkpoint: Option<Timestamp>,
    completed_at: Option<Timestamp>,
    continuity_saved: bool,
    queued: [bool; 4],
    ended: Option<PlaybackEvent>,
}

pub struct TrackingPlayback {
    profile: Weak<TrackingProfile>,
    identity: PlaybackIdentity,
    threshold: WatchThreshold,
    rewatch: RewatchMode,
    tracker_settings: [TrackerSettings; 4],
    id: String,
    run: Mutex<WatchRun>,
}

impl TrackingPlayback {
    pub(crate) fn new(
        profile: Arc<TrackingProfile>,
        identity: PlaybackIdentity,
        settings: TrackingSettings,
        threshold: WatchThreshold,
        anilist: Option<PlaybackSession>,
    ) -> Self {
        Self {
            profile: Arc::downgrade(&profile),
            identity,
            threshold,
            rewatch: settings.anilist_rewatch,
            tracker_settings: SERVICES.map(|service| settings.tracker(service).clone()),
            id: Uuid::new_v4().to_string(),
            run: Mutex::new(WatchRun {
                anilist,
                anilist_binding: None,
                pending_rewatch: None,
                checkpoint: None,
                completed_at: None,
                continuity_saved: false,
                queued: [false; 4],
                ended: None,
            }),
        }
    }

    fn profile(&self) -> Result<Arc<TrackingProfile>, TrackingError> {
        self.profile
            .upgrade()
            .ok_or(TrackingError::Closed(ScopeClosed))
    }

    pub fn identity(&self) -> &PlaybackIdentity {
        &self.identity
    }

    pub fn resume(&self) -> Result<crate::Continuity, TrackingError> {
        self.profile()?
            .continuity(&self.identity.title, &self.identity.episode)
    }

    pub fn rewatch_pending(&self) -> bool {
        self.run.lock().pending_rewatch.is_some()
    }

    pub fn pending_rewatch_scope(&self) -> Option<AniListScope> {
        let captured = self
            .run
            .lock()
            .pending_rewatch
            .as_ref()
            .map(|r| (r.scope, r.account))?;
        let profile = self.profile().ok()?;

        profile.check_open().ok()?;

        let client = profile.anilist().ok()?;
        (binding(&client) == captured).then_some(captured.0)
    }

    pub fn resolve_rewatch(&self, confirm: bool) -> Result<Option<PlaybackOutcome>, TrackingError> {
        self.profile()?.check_open()?;

        let mut run = self.run.lock();

        let Some(pending) = run.pending_rewatch.take() else {
            return Ok(None);
        };
        let anilist = self.profile()?.anilist()?;

        if binding(&anilist) != (pending.scope, pending.account) {
            return Ok(None);
        }

        let Some(session) = run.anilist.as_mut() else {
            return Ok(None);
        };

        if !confirm {
            session.mark_recorded();
            return Ok(None);
        }

        let result = anilist.playback_sample(
            pending.scope,
            session,
            pending.sample,
            pending.at,
            RewatchMode::Automatic,
        );

        match result {
            Ok(outcome) => {
                self.profile()?.anilist_changed(&anilist);
                Ok(Some(outcome))
            }
            Err(error) => {
                run.pending_rewatch = Some(pending);
                Err(error.into())
            }
        }
    }

    pub fn report(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
    ) -> Result<Option<PlaybackOutcome>, TrackingError> {
        self.report_at(event, progress, Timestamp::now())
    }

    pub(crate) fn report_at(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
        at: Timestamp,
    ) -> Result<Option<PlaybackOutcome>, TrackingError> {
        self.profile()?.check_open()?;

        let mut run = self.run.lock();
        let terminal = matches!(event, PlaybackEvent::Stopped | PlaybackEvent::Completed);

        if run.ended.is_some_and(|end| end != event) {
            return Ok(None);
        }

        let duration = progress
            .duration
            .filter(|duration| duration.as_millis() > 0);
        let position = duration.map_or(progress.position, |duration| {
            progress.position.min(duration)
        });
        let threshold = duration.is_some_and(|duration| {
            u128::from(position.as_millis()) * 100
                >= u128::from(duration.as_millis()) * u128::from(self.threshold.percent())
        });

        if threshold || event == PlaybackEvent::Completed && duration.is_none() {
            run.completed_at.get_or_insert(at);
        }

        let continuity = self.checkpoint(&mut run, event, position, duration, at);
        let anilist = self.report_anilist(&mut run, terminal, position, duration, at);
        let trackers = self.report_trackers(&mut run);

        if terminal {
            run.ended = Some(event);
        }

        continuity?;
        trackers?;
        anilist
    }

    fn checkpoint(
        &self,
        run: &mut WatchRun,
        event: PlaybackEvent,
        position: MediaDuration,
        duration: Option<MediaDuration>,
        at: Timestamp,
    ) -> Result<(), TrackingError> {
        let completed = run.completed_at.is_some();

        if completed && run.continuity_saved {
            return Ok(());
        }

        let due = run.checkpoint.is_none_or(|last| {
            at.unix_millis().saturating_sub(last.unix_millis())
                >= CHECKPOINT_INTERVAL.as_millis() as i64
        });

        if !completed && matches!(event, PlaybackEvent::Started | PlaybackEvent::Playing) && !due {
            return Ok(());
        }

        let profile = self.profile()?;

        continuity::write(
            profile.store(),
            profile.profile_id(),
            &self.identity.title,
            &self.identity.episode,
            &self.id,
            ResumePoint {
                position,
                duration,
                updated_at: run.completed_at.unwrap_or(at),
            },
            completed,
        )?;

        run.checkpoint = Some(at);
        run.continuity_saved = completed;

        Ok(())
    }

    fn report_anilist(
        &self,
        run: &mut WatchRun,
        terminal: bool,
        position: MediaDuration,
        duration: Option<MediaDuration>,
        at: Timestamp,
    ) -> Result<Option<PlaybackOutcome>, TrackingError> {
        let Some(session) = run.anilist.as_mut() else {
            return Ok(None);
        };
        let anilist = self.profile()?.anilist()?;
        let current = binding(&anilist);
        let initial = run.anilist_binding.get_or_insert(current);

        if *initial != current || run.pending_rewatch.is_some() {
            return Ok(None);
        }

        let (scope, account) = current;
        let sample = PlaybackSample {
            position,
            duration: duration.unwrap_or_else(|| {
                if run.completed_at.is_some() {
                    position
                } else {
                    MediaDuration::default()
                }
            }),
        };
        let occurred_at = run.completed_at.unwrap_or(at);

        let outcome = if terminal {
            anilist.playback_stopped(scope, session, sample, occurred_at, self.rewatch)?
        } else {
            anilist.playback_sample(scope, session, sample, occurred_at, self.rewatch)?
        };

        if outcome == PlaybackOutcome::AskRewatch {
            run.pending_rewatch = Some(RewatchRequest {
                at: occurred_at,
                sample,
                scope,
                account,
            });
        } else if matches!(outcome, PlaybackOutcome::Recorded { .. }) {
            self.profile()?.anilist_changed(&anilist);
        }

        Ok(Some(outcome))
    }

    fn report_trackers(&self, run: &mut WatchRun) -> Result<(), TrackingError> {
        let Some(at) = run.completed_at else {
            return Ok(());
        };
        let mut first_error = None;

        for (index, service) in SERVICES.into_iter().enumerate() {
            if run.queued[index] {
                continue;
            }

            match self.profile()?.queue_completion(
                service,
                &self.identity,
                at,
                &self.tracker_settings[index],
            ) {
                Ok(()) => run.queued[index] = true,
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }

        first_error.map_or(Ok(()), Err)
    }
}

fn binding(anilist: &akaru_anilist::AniList) -> (AniListScope, Option<i32>) {
    let account = match anilist.auth_state() {
        crate::AniListAuthState::Local => None,
        crate::AniListAuthState::SignedIn { account, .. }
        | crate::AniListAuthState::NeedsSignIn { account, .. } => Some(account.user_id),
    };

    (active_scope(anilist), account)
}
