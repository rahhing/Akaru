use std::{collections::BTreeSet, path::Path};

use akaru_core::records::TitleShaderPreferences;
use akaru_ids::Index;
use akaru_servers::{Item, MediaKind};
use akaru_types::{EpisodeRef, IdLinks, ServerId, TitleKey, TmdbKind};

use crate::{
    App, PresenceMedia, TitleKind,
    catalog_graph::{cached_roots, identity},
};

impl App {
    pub fn title_shader_preferences(
        &self,
        title: &TitleKey,
        reference: Option<&EpisodeRef>,
    ) -> Option<TitleShaderPreferences> {
        let profile = self.scope.current_profile()?;
        let (primary, aliases) = self.title_scopes(title, reference);

        Some(TitleShaderPreferences::new(
            &self.scope.store(),
            profile.profile().id.clone(),
            primary,
            aliases,
        ))
    }

    pub(crate) fn title_scopes(
        &self,
        title: &TitleKey,
        reference: Option<&EpisodeRef>,
    ) -> (String, Vec<String>) {
        let kind = match title {
            TitleKey::Tmdb(id) => id.kind,
            _ if reference == Some(&EpisodeRef::Movie)
                || (reference.is_none()
                    && self
                        .title(title)
                        .is_some_and(|view| view.card.kind == TitleKind::Movie)) =>
            {
                TmdbKind::Movie
            }
            _ => TmdbKind::Tv,
        };
        let links = self.catalog_links(title);
        let roots = self
            .media_profile()
            .ok()
            .map_or_else(Vec::new, |(_, media)| cached_roots(&media));

        scope_keys(title, kind, &links, &roots, self.local.mappings.as_deref())
    }

    pub fn playback_preferences_for_title(
        &self,
        title: &TitleKey,
        reference: Option<&EpisodeRef>,
    ) -> (Option<TitleShaderPreferences>, PresenceMedia) {
        let scopes = self.title_scopes(title, reference);
        let settings = self.scope.current_profile().map(|profile| {
            TitleShaderPreferences::new(
                &self.scope.store(),
                profile.profile().id.clone(),
                scopes.0.clone(),
                scopes.1.clone(),
            )
        });

        (settings, PresenceMedia::video(scopes))
    }

    async fn matched_local_title(&self, path: &Path) -> Option<(TitleKey, bool)> {
        let profile = self.local_profile().ok()?;
        let path = path.to_owned();
        profile
            .run(move |profile| profile.matched_title_at(&path))
            .await
            .ok()
            .flatten()
    }

    pub async fn local_shader_preferences(
        &self,
        path: &Path,
        standalone: &TitleKey,
    ) -> Option<TitleShaderPreferences> {
        self.local_playback_preferences(path, standalone).await.0
    }

    pub async fn local_playback_preferences(
        &self,
        path: &Path,
        standalone: &TitleKey,
    ) -> (Option<TitleShaderPreferences>, PresenceMedia) {
        match self.matched_local_title(path).await {
            Some((title, movie)) => {
                self.playback_preferences_for_title(&title, movie.then_some(&EpisodeRef::Movie))
            }
            None => self.playback_preferences_for_title(standalone, None),
        }
    }
}

pub(crate) fn server_title(
    server: &ServerId,
    item: &Item,
    show: Option<&Item>,
) -> Option<(TitleKey, IdLinks)> {
    match item.kind {
        MediaKind::Episode => {
            if let Some(show) = show {
                return Some((show.key.clone(), show.ids.clone()));
            }

            let series = item.series.as_ref().filter(|series| *series != &item.id)?;

            Some((
                TitleKey::Server {
                    server: server.clone(),
                    item: series.clone(),
                },
                IdLinks::default(),
            ))
        }
        MediaKind::Movie => Some((item.key.clone(), item.ids.clone())),
        MediaKind::Track => Some((item.key.clone(), IdLinks::default())),
        _ => None,
    }
}

pub(crate) fn scope_keys(
    title: &TitleKey,
    kind: TmdbKind,
    links: &IdLinks,
    roots: &[Item],
    index: Option<&Index>,
) -> (String, Vec<String>) {
    let own = title_scope(title);
    let mut keys = linked_keys(title, kind, links);
    let mut matched = BTreeSet::new();
    let mut related = Vec::new();

    for item in roots {
        match (kind, item.kind) {
            (TmdbKind::Movie, MediaKind::Movie) | (TmdbKind::Tv, MediaKind::Series) => {
                let canonical = identity(item, &item.ids, index);
                let mut aliases = linked_keys(&canonical, kind, &item.ids);

                aliases.insert(title_scope(&item.key));
                related.push(aliases);
            }
            (TmdbKind::Tv, MediaKind::Season)
                if let TitleKey::Server { server, .. } = &item.key
                    && let Some(series) = item.series.as_ref().or(item.parent.as_ref())
                    && let canonical @ TitleKey::AniList(_) = identity(item, &item.ids, index) =>
            {
                related.push(BTreeSet::from([
                    title_scope(&canonical),
                    title_scope(&TitleKey::Server {
                        server: server.clone(),
                        item: series.clone(),
                    }),
                ]));
            }
            _ => {}
        }
    }

    keys.insert(own.clone());
    loop {
        let pending = related.len();

        related.retain(|aliases| {
            if keys.is_disjoint(aliases) {
                return true;
            }

            matched.extend(aliases.iter().cloned());
            keys.extend(aliases.iter().cloned());
            false
        });
        if pending == related.len() {
            break;
        }
    }

    let candidates = if matched.is_empty() { &keys } else { &matched };
    let primary = [
        "title-tvdb:",
        "title-tmdb:",
        "title-imdb:",
        "title-anilist:",
    ]
    .into_iter()
    .find_map(|prefix| candidates.iter().find(|key| key.starts_with(prefix)))
    .cloned()
    .unwrap_or(own);

    keys.remove(&primary);
    (primary, keys.into_iter().collect())
}

fn linked_keys(title: &TitleKey, kind: TmdbKind, links: &IdLinks) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let tmdb = match title {
        TitleKey::Tmdb(id) => Some(*id),
        _ => links.tmdb,
    };

    if let Some(id) = tmdb.filter(|id| id.kind == kind) {
        keys.insert(format!("title-tmdb:{id}"));
    }
    if let Some(id) = links.tvdb {
        let kind = match kind {
            TmdbKind::Movie => "movie",
            TmdbKind::Tv => "tv",
        };

        keys.insert(format!("title-tvdb:{kind}/{id}"));
    }
    if let Some(id) = &links.imdb {
        keys.insert(format!("title-imdb:{id}"));
    }
    if let Some(id) = links.anilist {
        keys.insert(format!("title-anilist:{id}"));
    }
    if let TitleKey::AniList(id) = title {
        keys.insert(format!("title-anilist:{id}"));
    }

    keys
}

pub(crate) fn title_scope(title: &TitleKey) -> String {
    match title {
        TitleKey::AniList(id) => format!("title-anilist:{id}"),
        TitleKey::Tmdb(id) => format!("title-tmdb:{id}"),
        TitleKey::Server { server, item } => format!("title:{server}:{item}"),
        TitleKey::Custom { source, item } => {
            format!("title-custom:{}:{source}:{item}", source.as_str().len())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use akaru_core::records::TitleShaderPreferences;
    use akaru_servers::{Item, MediaKind};
    use akaru_store::Store;
    use akaru_types::{
        AniListId, IdLinks, ProfileId, ServerId, ServerItemId, TitleKey, TmdbKey, TmdbKind, TvdbId,
    };

    use super::{scope_keys, server_title};
    use crate::{PresenceMedia, PrivateMedia};

    fn item(server: &ServerId, id: &str, kind: MediaKind, series: Option<&str>) -> Item {
        let id = ServerItemId::new(id);

        Item {
            key: TitleKey::Server {
                server: server.clone(),
                item: id.clone(),
            },
            id,
            title: String::new(),
            overview: None,
            genres: Vec::new(),
            kind,
            library: None,
            parent: None,
            series: series.map(ServerItemId::new),
            series_title: None,
            year: None,
            season: None,
            episode: None,
            duration: None,
            progress: Duration::ZERO,
            played: false,
            last_played: None,
            date_added: None,
            album_title: None,
            ids: IdLinks::default(),
            artwork: Default::default(),
        }
    }

    #[test]
    fn next_season_remembers_the_show_and_movies_and_profiles_keep_their_own_choices() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("preferences.redb");
        let profile = ProfileId::new("viewer");
        let other_profile = ProfileId::new("guest");
        let server = ServerId::new("library");
        let mut first = item(&server, "episode-1", MediaKind::Episode, Some("series"));
        let mut second = item(&server, "episode-2", MediaKind::Episode, Some("series"));
        let other = item(
            &server,
            "another-episode",
            MediaKind::Episode,
            Some("another-series"),
        );
        let movie = item(&server, "movie", MediaKind::Movie, None);
        let preference = |store: &Arc<Store>, profile: &ProfileId, item: &Item| {
            let (title, links) = server_title(&server, item, None).unwrap();
            let kind = if item.kind == MediaKind::Movie {
                TmdbKind::Movie
            } else {
                TmdbKind::Tv
            };

            let (primary, aliases) = scope_keys(&title, kind, &links, &[], None);

            TitleShaderPreferences::new(store, profile.clone(), primary, aliases)
        };
        let store = Arc::new(Store::open(&database).unwrap());

        first.season = Some(1);
        second.season = Some(2);

        let show = preference(&store, &profile, &first);
        let next = preference(&store, &profile, &second);

        assert_eq!(show.get().unwrap(), None);
        assert_eq!(next.get().unwrap(), None);

        show.set(Some("anime4k_fast_modeA")).unwrap();
        preference(&store, &profile, &movie)
            .set(Some("nvscaler"))
            .unwrap();

        assert_eq!(next.get().unwrap().as_deref(), Some("anime4k_fast_modeA"));
        assert_eq!(preference(&store, &profile, &other).get().unwrap(), None);
        assert_eq!(
            preference(&store, &other_profile, &second).get().unwrap(),
            None
        );

        drop(store);

        let store = Arc::new(Store::open(&database).unwrap());
        let show = preference(&store, &profile, &second);
        let film = preference(&store, &profile, &movie);

        assert_eq!(show.get().unwrap().as_deref(), Some("anime4k_fast_modeA"));
        assert_eq!(film.get().unwrap().as_deref(), Some("nvscaler"));

        show.set(None).unwrap();

        assert_eq!(preference(&store, &profile, &first).get().unwrap(), None);
        assert_eq!(film.get().unwrap().as_deref(), Some("nvscaler"));
    }

    #[test]
    fn discord_privacy_follows_linked_series_across_copies_and_offline_keys() {
        let anime = TitleKey::AniList(AniListId::new(8));
        let tmdb = TmdbKey {
            kind: TmdbKind::Tv,
            id: 9,
        };
        let mut plex = item(&ServerId::new("plex"), "show", MediaKind::Series, None);
        let mut jellyfin = item(
            &ServerId::new("jellyfin"),
            "series",
            MediaKind::Series,
            None,
        );

        plex.ids.anilist = Some(AniListId::new(8));
        plex.ids.tmdb = Some(tmdb);
        jellyfin.ids.tmdb = Some(tmdb);

        let roots = [plex, jellyfin];
        let media = |key: &TitleKey, roots: &[Item]| {
            PresenceMedia::video(scope_keys(
                key,
                TmdbKind::Tv,
                &IdLinks::default(),
                roots,
                None,
            ))
        };
        let mut private = PrivateMedia::default();

        private.toggle(&media(&anime, &roots));

        for key in [&anime, &TitleKey::Tmdb(tmdb), &roots[0].key, &roots[1].key] {
            assert!(private.contains(&media(key, &[])));
        }

        assert!(!private.contains(&media(
            &TitleKey::Tmdb(TmdbKey {
                kind: TmdbKind::Movie,
                id: 9
            }),
            &[]
        )));

        private.toggle(&media(&roots[1].key, &[]));

        assert!(!private.contains(&media(&anime, &roots)));
    }

    #[test]
    fn linked_copies_share_the_series_scope_and_can_clear_a_legacy_alias() {
        let store = Arc::new(Store::in_memory().unwrap());
        let profile = ProfileId::new("viewer");
        let plex = ServerId::new("plex");
        let jellyfin = ServerId::new("jellyfin");
        let tmdb = TmdbKey {
            kind: TmdbKind::Tv,
            id: 2,
        };
        let anilist = AniListId::new(3);
        let mut first = item(&plex, "first", MediaKind::Series, None);
        let mut second = item(&jellyfin, "second", MediaKind::Series, None);
        let mut season = item(&jellyfin, "season", MediaKind::Season, Some("second"));

        first.ids.tvdb = Some(TvdbId::new(1));
        first.ids.tmdb = Some(tmdb);
        second.ids.tmdb = Some(tmdb);
        season.ids.anilist = Some(anilist);

        let legacy =
            TitleShaderPreferences::new(&store, profile.clone(), "title:plex:first".into(), []);

        legacy.set(Some("artcnn_c4f16_neutral")).unwrap();

        let roots = [first.clone(), second.clone(), season];

        for title in [&first.key, &second.key, &TitleKey::AniList(anilist)] {
            let (primary, aliases) =
                scope_keys(title, TmdbKind::Tv, &IdLinks::default(), &roots, None);

            let settings =
                TitleShaderPreferences::new(&store, profile.clone(), primary.clone(), aliases);

            assert_eq!(primary, "title-tvdb:tv/1");
            assert_eq!(
                settings.get().unwrap().as_deref(),
                Some("artcnn_c4f16_neutral")
            );
        }

        let (primary, aliases) = scope_keys(&second.key, TmdbKind::Tv, &second.ids, &roots, None);

        TitleShaderPreferences::new(&store, profile, primary, aliases)
            .set(None)
            .unwrap();

        assert_eq!(legacy.get().unwrap(), None);
    }

    #[test]
    fn local_metadata_keeps_the_linked_servers_scope() {
        let server = ServerId::new("server");
        let anilist = AniListId::new(1);
        let tmdb = TmdbKey {
            kind: TmdbKind::Tv,
            id: 2,
        };
        let mut show = item(&server, "series", MediaKind::Series, None);

        show.ids.tmdb = Some(tmdb);
        show.ids.anilist = Some(anilist);

        let local = IdLinks {
            tvdb: Some(TvdbId::new(3)),
            ..show.ids.clone()
        };
        let roots = [show.clone()];
        let (server_scope, _) = scope_keys(&show.key, TmdbKind::Tv, &show.ids, &roots, None);

        let (local_scope, aliases) = scope_keys(
            &TitleKey::AniList(anilist),
            TmdbKind::Tv,
            &local,
            &roots,
            None,
        );

        assert_eq!(local_scope, server_scope);
        assert!(aliases.iter().any(|key| key == "title-tvdb:tv/3"));
    }
}
