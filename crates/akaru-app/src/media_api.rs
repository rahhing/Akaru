use std::sync::Arc;

use akaru_images::LoadError;
use akaru_servers::{ExternalLookup, MediaKind};
use akaru_types::{IdLinks, TvdbId};
use zeroize::Zeroizing;

use crate::{
    App, Availability, CachedImage, CatalogKind, CollectionView, HomeView, ImageFit, ImageSize,
    LibraryId, MediaBrowserKind, MediaError, PlayLink, PlayLinkError, PlayMode, PlayOptions,
    PlayTarget, PlaybackSession, ServerId, ServerLibrary, ServerLibraryQuery, ServerSummary,
    ServerTitleView, SignInId, SignInState, TitleKey, TmdbKey, TmdbKind,
    media::{Media, MediaProfile},
};

// Poll inline: dropping the caller drops the request, rather than merely
// dropping a JoinHandle and leaving its season fetches running.
pub(crate) async fn scoped_read<T>(
    scope: &akaru_core::ViewScope,
    read: impl Future<Output = T>,
) -> Option<T> {
    let cancelled = scope.cancellation();
    tokio::select! {
        biased;
        ()=cancelled.cancelled()=>None,
        result=read=>Some(result),
    }
}

#[test]
fn scoped_reads_drop_pending_work_on_navigation_or_profile_cancellation() {
    use futures_util::FutureExt;
    let app = App::synthetic().unwrap();
    let scope = app.tracking().unwrap().scope.child();
    let (guard, rx) = tokio::sync::oneshot::channel::<()>();
    let pending = async move {
        let _guard = guard;
        std::future::pending::<()>().await
    };
    assert!(scoped_read(&scope, pending).now_or_never().is_none());
    assert!(rx.now_or_never().unwrap().is_err());
    let mut pending = Box::pin(scoped_read(&scope, std::future::pending::<()>()));
    assert!(pending.as_mut().now_or_never().is_none());
    scope.cancellation().cancel();
    assert_eq!(pending.now_or_never(), Some(None));
}

impl App {
    pub(crate) fn media_profile(&self) -> Result<(Arc<Media>, Arc<MediaProfile>), MediaError> {
        let media = self.media.clone().ok_or(MediaError::Synthetic)?;
        let active = self
            .scope
            .current_profile()
            .ok_or(MediaError::ProfileRequired)?;

        let profile = media.activate(Some(active)).ok_or(crate::ScopeClosed)?;

        Ok((media, profile))
    }

    pub fn servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        let (_, profile) = self.media_profile()?;

        Ok(profile.summaries())
    }

    pub async fn restore_servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                Ok(owner.summaries())
            })
            .await
    }

    pub async fn reconnect_servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.restore_saved(&media).await })
            .await
    }

    pub async fn start_plex_sign_in(&self) -> Result<SignInState, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.start_plex(&media).await })
            .await
    }

    pub async fn start_quick_connect(
        &self,
        addresses: Vec<String>,
        allow_lan_http: bool,
    ) -> Result<SignInState, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner
                    .start_quick_connect(&media, addresses, allow_lan_http)
                    .await
            })
            .await
    }

    pub async fn poll_sign_in(&self, id: SignInId) -> Result<SignInState, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.poll(&media, id).await })
            .await
    }

    pub async fn cancel_sign_in(&self, id: SignInId) -> Result<bool, MediaError> {
        let (_, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile.run(async move { Ok(owner.cancel(id).await) }).await
    }

    pub async fn select_plex_server(
        &self,
        id: SignInId,
        server: ServerId,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.select_plex(&media, id, server, allow_lan_http).await })
            .await
    }

    pub async fn sign_in_with_password(
        &self,
        kind: MediaBrowserKind,
        addresses: Vec<String>,
        username: String,
        password: String,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let password = Zeroizing::new(password);
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner
                    .password(&media, kind, addresses, username, password, allow_lan_http)
                    .await
            })
            .await
    }

    pub async fn server_home(&self, server: Option<ServerId>) -> Result<HomeView, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();
        let view = profile.home_view();
        let hero = view.hero.clone();
        let rails = view.rails.clone();

        profile
            .run(async move { owner.fill_home(&media, server, hero, rails).await })
            .await?;

        Ok(view)
    }

    pub async fn server_libraries(
        &self,
        server: ServerId,
    ) -> Result<Vec<ServerLibrary>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.libraries(&media, server).await })
            .await
    }

    /// Return a bounded randomized batch for the library overview without changing
    /// the library page's sort order or pagination.
    pub async fn server_library_cover_candidates(
        &self,
        server: ServerId,
        library: LibraryId,
    ) -> Result<(Vec<crate::Card>, Option<usize>), MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();
        profile
            .run(async move {
                owner
                    .library_cover_candidates(&media, server, library)
                    .await
            })
            .await
    }

    pub async fn server_library(
        &self,
        server: ServerId,
        library: LibraryId,
        query: ServerLibraryQuery,
    ) -> Result<CollectionView, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.library(&media, server, library, query).await })
            .await
    }

    pub async fn server_library_continue(
        &self,
        server: ServerId,
        library: LibraryId,
    ) -> Result<CollectionView, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.library_continue(&media, server, library).await })
            .await
    }

    pub async fn server_title(&self, key: TitleKey) -> Result<ServerTitleView, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.title(&media, key, false).await })
            .await
    }

    pub(crate) async fn server_title_for_details(
        &self,
        key: TitleKey,
    ) -> Result<ServerTitleView, MediaError> {
        let (media, profile) = self.media_profile()?;
        scoped_read(&profile.scope, profile.title(&media, key, true))
            .await
            .ok_or(crate::ScopeClosed)?
    }

    /// Whether a known server episode advertises a parent series or season.
    /// Other server items and unresolved keys return None.
    pub fn server_episode_has_parent(&self, key: &TitleKey) -> Option<bool> {
        let (_, profile) = self.media_profile().ok()?;
        let items = profile.items.read();
        let item = items.get(key)?;
        (item.kind == akaru_servers::MediaKind::Episode)
            .then(|| crate::server_catalog::episode_has_parent(item))
    }

    pub fn server_item_watched(&self, key: &TitleKey) -> Option<bool> {
        let (_, profile) = self.media_profile().ok()?;

        profile.cached_card(key).map(|card| card.watched)
    }

    pub async fn set_server_watched(&self, key: TitleKey, watched: bool) -> Result<(), MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.watch(&media, key, watched).await })
            .await
    }

    pub async fn prepare_playback(
        &self,
        key: TitleKey,
        options: PlayOptions,
    ) -> Result<PlaybackSession, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move { owner.prepare_playback(&media, key, options).await })
            .await
    }

    pub async fn prepare_play_link(
        &self,
        link: PlayLink,
        options: PlayOptions,
    ) -> Result<PlaybackSession, PlayLinkError> {
        if let Some(requested) = &link.profile
            && self.active_profile().is_none_or(|profile| {
                profile.id.as_str() != requested && profile.display_name != *requested
            })
        {
            return Err(PlayLinkError::ProfileRequired);
        }

        let key = match link.target {
            PlayTarget::Item { server, item } => TitleKey::Server { server, item },
            PlayTarget::Catalog(target) => {
                let (media, profile) = self.media_profile()?;
                let owner = profile.clone();

                profile
                    .run(async move {
                        owner.restore(&media).await?;

                        let kind = match target.kind {
                            CatalogKind::Movie => MediaKind::Movie,
                            CatalogKind::Show => MediaKind::Series,
                        };
                        let tmdb =
                            target
                                .tmdb
                                .and_then(|id| u32::try_from(id).ok())
                                .map(|id| TmdbKey {
                                    id,
                                    kind: if kind == MediaKind::Movie {
                                        TmdbKind::Movie
                                    } else {
                                        TmdbKind::Tv
                                    },
                                });
                        let plex_guid = target.plex_guid();
                        let ids = IdLinks {
                            tmdb,
                            tvdb: target
                                .tvdb
                                .and_then(|id| u32::try_from(id).ok())
                                .map(TvdbId::new),
                            imdb: target.imdb,
                            ..IdLinks::default()
                        };

                        let lookup = ExternalLookup {
                            ids: &ids,
                            kind,
                            titles: &[],
                            year: None,
                            plex_guid: plex_guid.as_deref(),
                            season: None,
                        };

                        let mut failure = None;
                        let mut searched = false;

                        for session in owner.sessions() {
                            if let Some(external) = session.source.external_ids() {
                                match external.find_matches(&lookup).await {
                                    Ok(matches) => {
                                        if let Some(item) = matches.into_iter().next() {
                                            return Ok(Some(item.key));
                                        }
                                        searched = true;
                                    }
                                    Err(error) => {
                                        failure.get_or_insert(error);
                                    }
                                }
                            }
                        }

                        match failure.filter(|_| !searched) {
                            Some(error) => Err(error.into()),
                            None => Ok(None),
                        }
                    })
                    .await?
                    .ok_or(PlayLinkError::NoMatchingTitle)?
            }
        };

        match self.prepare_playback(key.clone(), options.clone()).await {
            Err(MediaError::NotPlayable) => {
                let title = self.server_title(key).await?;
                let available: Vec<_> = title
                    .title
                    .episodes
                    .snapshot()
                    .iter()
                    .filter_map(|episode| {
                        episode.availability.iter().find_map(|source| match source {
                            Availability::ServerItem { server, item, .. } => {
                                Some(TitleKey::Server {
                                    server: server.clone(),
                                    item: item.clone(),
                                })
                            }
                            _ => None,
                        })
                    })
                    .collect();
                let chosen = match link.mode {
                    PlayMode::Next => available
                        .iter()
                        .find(|key| self.server_item_watched(key) == Some(false))
                        .or_else(|| available.first()),
                    PlayMode::Shuffle => {
                        let seed = uuid::Uuid::new_v4().as_u128() as usize;

                        available.get(seed.checked_rem(available.len()).unwrap_or_default())
                    }
                }
                .cloned()
                .ok_or(MediaError::NotPlayable)?;

                Ok(self.prepare_playback(chosen, options).await?)
            }
            result => Ok(result?),
        }
    }

    pub async fn artwork(
        &self,
        server: ServerId,
        path: String,
        size: ImageSize,
    ) -> Result<CachedImage, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let session = owner.session(&server)?;
                let namespace = [
                    owner.profile.profile().id.as_str(),
                    server.as_str(),
                    session.token.as_str(),
                ];

                let artwork = media
                    .images
                    .load(&namespace, &path, size, || {
                        session.source.fetch_artwork(
                            &path,
                            size.width,
                            size.height,
                            size.fit == ImageFit::Cover,
                        )
                    })
                    .await;

                match artwork {
                    Ok(image) => Ok(image),
                    Err(LoadError::Fetch(error)) => Err(error.into()),
                    Err(LoadError::Image(error)) => Err(error.into()),
                }
            })
            .await
    }
}
