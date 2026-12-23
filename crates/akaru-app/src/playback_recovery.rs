use std::{
    sync::{Arc, Weak},
    time::Duration,
};

use akaru_servers::{AvailableEdition, Health, IdLinks, MediaKind, ServerSession};
use akaru_types::{ServerBackend, TmdbKind};

use crate::{
    App, MediaDuration, MediaError, PlayOptions, PlaybackSession, TitleKey, VersionId,
    context::media_time, media::MediaProfile,
};

#[derive(Clone)]
pub struct CopyRetry(Arc<Offer>);

struct Offer {
    owner: Weak<MediaProfile>,
    session: Weak<ServerSession>,
    key: TitleKey,
    version: VersionId,
    height: Option<u32>,
    start: Option<MediaDuration>,
    movie: Option<MovieProof>,
}

struct MovieProof {
    origin: Weak<ServerSession>,
    key: TitleKey,
    origin_ids: IdLinks,
    target_ids: IdLinks,
    backend: ServerBackend,
}

fn same_movie(a: &IdLinks, b: &IdLinks) -> bool {
    fn compatible<T: Eq>(a: &Option<T>, b: &Option<T>) -> bool {
        a.is_none() || b.is_none() || a == b
    }
    a.tmdb
        .is_some_and(|id| id.kind == TmdbKind::Movie && id.id > 0)
        && a.tmdb == b.tmdb
        && compatible(&a.imdb, &b.imdb)
        && compatible(&a.tvdb, &b.tvdb)
        && compatible(&a.anilist, &b.anilist)
        && compatible(&a.mal, &b.mal)
        && compatible(&a.anidb, &b.anidb)
}

fn current_movie(profile: &MediaProfile, key: &TitleKey, expected: &IdLinks) -> bool {
    profile.items.read().get(key).is_some_and(|row| {
        row.kind == MediaKind::Movie && &row.key == key && same_movie(&row.ids, expected)
    })
}

async fn inspect(session: &ServerSession, key: &TitleKey) -> Option<Vec<AvailableEdition>> {
    let TitleKey::Server { server, item } = key else {
        return None;
    };

    if server != &session.id || session.health() != Health::Online {
        return None;
    }
    session
        .source
        .playback_init()?
        .available_editions(item)
        .await
        .ok()
}

impl std::fmt::Debug for CopyRetry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CopyRetry")
    }
}
impl PartialEq for CopyRetry {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for CopyRetry {}

impl CopyRetry {
    pub fn other_provider(&self) -> Option<&'static str> {
        Some(match self.0.movie.as_ref()?.backend {
            ServerBackend::Plex => "Plex",
            ServerBackend::Jellyfin => "Jellyfin",
            ServerBackend::Emby => "Emby",
        })
    }

    pub fn height(&self) -> Option<u32> {
        self.0.height
    }

    pub fn is_current(&self, app: &App) -> bool {
        !app.is_offline_mode()
            && self.0.owner.upgrade().is_some_and(|p| {
                !p.profile.cancellation().is_cancelled()
                    && app
                        .media
                        .as_ref()
                        .and_then(|m| m.current_profile())
                        .is_some_and(|active| Arc::ptr_eq(&active, &p))
                    && self.0.session.upgrade().is_some_and(|s| {
                        p.ensure_current(&s).is_ok()
                            && self.0.movie.as_ref().is_none_or(|proof| {
                                s.health() == Health::Online
                                    && proof.origin.upgrade().is_some_and(|origin| {
                                        origin.health() == Health::Online
                                            && p.ensure_current(&origin).is_ok()
                                            && current_movie(&p, &proof.key, &proof.origin_ids)
                                            && current_movie(&p, &self.0.key, &proof.target_ids)
                                    })
                            })
                    })
            })
    }

    async fn movie_start(&self, proof: &MovieProof) -> Option<MediaDuration> {
        let origin = proof.origin.upgrade()?;
        let target = self.0.session.upgrade()?;

        let (a, b) = tokio::join!(inspect(&origin, &proof.key), inspect(&target, &self.0.key));
        let a = a?;
        let (ids, _) = a.first()?.movie.as_ref()?;
        let b = b?;
        let (other, progress) = b
            .iter()
            .find(|e| e.version.as_ref() == Some(&self.0.version))?
            .movie
            .as_ref()?;
        (ids == &proof.origin_ids && other == &proof.target_ids && same_movie(ids, other))
            .then(|| media_time(*progress))
    }

    pub async fn prepare(&self, app: &App) -> Result<PlaybackSession, MediaError> {
        if !self.is_current(app) {
            return Err(MediaError::ConnectionChanged);
        }

        let owner = self
            .0
            .owner
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        let media = app.media.clone().ok_or(MediaError::ConnectionChanged)?;
        let key = self.0.key.clone();
        let start = if let Some(proof) = &self.0.movie {
            let cancel = owner.profile.cancellation();
            let position = tokio::select! {
                _ = cancel.cancelled() => None,
                result = tokio::time::timeout(Duration::from_secs(5), self.movie_start(proof)) => result.ok().flatten(),
            };

            if !self.is_current(app) {
                return Err(MediaError::ConnectionChanged);
            }
            Some(position.ok_or(MediaError::ConnectionChanged)?)
        } else {
            self.0.start
        };
        let options = PlayOptions {
            version: Some(self.0.version.clone()),
            start,
            ..Default::default()
        };
        let expected = self
            .0
            .session
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        let scope = owner.clone();

        let playback = scope
            .run(async move {
                owner
                    .prepare_server_playback(&media, key, options, Some(expected))
                    .await
            })
            .await?;

        if !self.is_current(app)
            || playback.is_local_copy()
            || playback.source.version != self.0.version
            || playback.key() != &self.0.key
            || !self
                .0
                .session
                .ptr_eq(&Arc::downgrade(&playback.connection()?.1))
        {
            return Err(MediaError::ConnectionChanged);
        }
        Ok(playback)
    }
}

impl App {
    pub async fn another_edition(
        &self,
        key: &TitleKey,
        failed: &VersionId,
        start: Option<Duration>,
        current: Option<&PlaybackSession>,
    ) -> Option<CopyRetry> {
        if self.is_offline_mode() || failed.as_str().trim().is_empty() {
            return None;
        }

        let profile = self.media.as_ref()?.current_profile()?;
        let (session, item) = profile.target(key).ok()?;

        if profile.profile.cancellation().is_cancelled() {
            return None;
        }
        if let Some(current) = current {
            let (owner, connection) = current.connection().ok()?;
            if !Arc::ptr_eq(&owner, &profile)
                || !Arc::ptr_eq(&connection, &session)
                || current.is_local_copy()
                || current.key() != key
                || &current.source.version != failed
            {
                return None;
            }
        }
        if current.is_some_and(|p| p.source.available_versions.len() < 2)
            && !profile
                .items
                .read()
                .get(key)
                .is_some_and(|item| item.kind == MediaKind::Movie && item.ids.tmdb.is_some())
        {
            return None;
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let provider = session.source.playback_init()?;
        let cancel = profile.profile.cancellation();

        let editions = tokio::select! {
            _ = cancel.cancelled() => return None,
            result = tokio::time::timeout(Duration::from_secs(5),provider.available_editions(&item)) => result.ok()?.ok()?,
        };
        let local = editions.iter().find_map(|e| {
            let version = e.version.clone()?;
            (version != *failed
                && !version.as_str().trim().is_empty()
                && current.is_none_or(|p| p.source.available_versions.contains(&version)))
            .then_some((version, e.height))
        });
        let Some((version, height)) = local else {
            let (origin_ids, _) = editions.first()?.movie.as_ref()?;

            if !current_movie(&profile, key, origin_ids) || session.health() != Health::Online {
                return None;
            }
            // Only indexed, provider-identified movies. Never use canonical card merges.
            let mut candidates: Vec<_> = profile
                .items
                .read()
                .iter()
                .filter_map(|(k, row)| {
                    let TitleKey::Server { server, .. } = k else {
                        return None;
                    };
                    (&session.id != server
                        && k == &row.key
                        && row.kind == MediaKind::Movie
                        && same_movie(origin_ids, &row.ids))
                    .then(|| k.clone())
                })
                .collect();

            candidates.sort_unstable();

            let mut checked = 0;

            for candidate in candidates {
                let Ok((target, _)) = profile.target(&candidate) else {
                    continue;
                };

                if target.health() != Health::Online {
                    continue;
                }
                if checked == 2 {
                    break;
                }
                checked += 1;
                if profile.ensure_current(&session).is_err() || self.is_offline_mode() {
                    return None;
                }

                let observed = tokio::select! {
                    _ = cancel.cancelled() => return None,
                    result = tokio::time::timeout_at(deadline, inspect(&target,&candidate)) => result.ok()?,
                };
                let Some(rows) = observed else { continue };
                let Some((version, height, ids)) = rows.iter().find_map(|edition| {
                    let version = edition.version.as_ref()?;
                    let (ids, _) = edition.movie.as_ref()?;
                    (!version.as_str().trim().is_empty()
                        && same_movie(origin_ids, ids)
                        && current_movie(&profile, &candidate, ids))
                    .then_some((version.clone(), edition.height, ids.clone()))
                }) else {
                    continue;
                };

                let retry = CopyRetry(Arc::new(Offer {
                    owner: Arc::downgrade(&profile),
                    session: Arc::downgrade(&target),
                    key: candidate,
                    version,
                    height,
                    start: None,
                    movie: Some(MovieProof {
                        origin: Arc::downgrade(&session),
                        key: key.clone(),
                        origin_ids: origin_ids.clone(),
                        target_ids: ids,
                        backend: target.source.profile().backend,
                    }),
                }));

                return retry.is_current(self).then_some(retry);
            }
            return None;
        };

        let retry = CopyRetry(Arc::new(Offer {
            owner: Arc::downgrade(&profile),
            session: Arc::downgrade(&session),
            key: key.clone(),
            version,
            height,
            movie: None,
            start: start.filter(|p| !p.is_zero()).map(media_time),
        }));
        retry.is_current(self).then_some(retry)
    }
}

#[test]
fn retry_requires_identical_typed_movie_ids_without_conflicts() {
    use akaru_types::{ImdbId, TmdbKey};

    let a = IdLinks {
        tmdb: Some(TmdbKey {
            kind: TmdbKind::Movie,
            id: 42,
        }),
        imdb: Some(ImdbId::new("tt123")),
        ..Default::default()
    };

    assert!(same_movie(&a, &a));

    let mut b = a.clone();

    b.imdb = Some(ImdbId::new("tt124"));

    assert!(!same_movie(&a, &b));

    b.imdb = None;
    for (kind, id) in [
        (TmdbKind::Tv, 42),
        (TmdbKind::Movie, 0),
        (TmdbKind::Movie, 43),
    ] {
        b.tmdb = Some(TmdbKey { kind, id });

        assert!(!same_movie(&a, &b));
        if id == 0 || kind == TmdbKind::Tv {
            assert!(!same_movie(&b, &b));
        }
    }

    assert!(!same_movie(&IdLinks::default(), &IdLinks::default()));
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use akaru_servers::IdLinks;
    use akaru_types::{AniListId, ServerBackend, TitleKey, VersionId};

    use super::{CopyRetry, MovieProof, Offer};

    fn offer(movie: Option<ServerBackend>) -> CopyRetry {
        let key = TitleKey::AniList(AniListId::new(1));

        CopyRetry(Arc::new(Offer {
            owner: Weak::new(),
            session: Weak::new(),
            key: key.clone(),
            version: VersionId::new("hd"),
            height: None,
            start: None,
            movie: movie.map(|backend| MovieProof {
                origin: Weak::new(),
                key,
                origin_ids: IdLinks::default(),
                target_ids: IdLinks::default(),
                backend,
            }),
        }))
    }

    #[test]
    fn a_copy_on_another_server_names_that_server_kind() {
        let names = [
            ServerBackend::Plex,
            ServerBackend::Jellyfin,
            ServerBackend::Emby,
        ]
        .map(|backend| offer(Some(backend)).other_provider());

        assert_eq!(names, [Some("Plex"), Some("Jellyfin"), Some("Emby")]);
        assert_eq!(offer(None).other_provider(), None);
    }
}
