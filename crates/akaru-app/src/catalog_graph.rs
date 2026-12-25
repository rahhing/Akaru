use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    net::IpAddr,
    path::PathBuf,
    sync::Arc,
};

use akaru_ids::{CatalogId, CatalogQuery, Index};
use akaru_library::{Assignment, Candidate, CandidateFormat, LocalFile};
use akaru_metadata::{AnimeMetadata, AnimeQuery, LoadPolicy};
use akaru_net::is_public_address;
use akaru_servers::{ExternalLookup, Item, MediaKind, PlaybackRequest};
use akaru_types::{AniDbId, IdLinks, SeasonMetadata, TvdbId};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::{
    AniListId, App, Availability, Card, ConnectionStatus, EpisodeCard, EpisodeRef, LibraryQuery,
    LocalLibraryError, MediaError, PlayOptions, PlaybackIdentity, PlaybackSession, PlaybackSource,
    ServerError, ServerId, ServerItemId, ServerSeason, ServerSummary, ServerTitleView, SpecialCode,
    TitleKey, TitleKind, TitleView, TmdbKey, TmdbKind, View,
    downloads::{saved_copy_id, saved_copy_key},
    media::MediaProfile,
    season_metadata::{is_generic_season_title, merge_season_metadata},
};

#[cfg(test)]
mod tests;

const DEMO_SERVER: &str = "akaru-demo-server";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CopyLocation {
    Local,
    Lan,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeCopy {
    pub availability: Availability,
    pub name: String,
    pub quality: String,
    pub location: CopyLocation,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SourcePin {
    Local,
    Server(ServerId),
}

impl SourcePin {
    fn matches(&self, source: &Availability) -> bool {
        matches!((self, source), (Self::Local, Availability::LocalFile(_)))
            || matches!((self, source), (Self::Server(id), Availability::ServerItem { server, .. }) if id == server)
    }
}

pub enum CatalogPlayback {
    Local {
        path: PathBuf,
        source: Box<PlaybackSource>,
        tracking: Option<Arc<crate::TrackingPlayback>>,
    },
    Server(Box<PlaybackSession>),
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Local(#[from] LocalLibraryError),
    #[error("this title is no longer available")]
    UnknownTitle(TitleKey),
    #[error("there is nothing to play for this episode")]
    NoCopy,
    #[error("that copy belongs to another episode. Choose a source again")]
    UnknownCopy(Availability),
    #[error("couldn’t open the file. Check that its drive is connected")]
    OpenFile {
        path: PathBuf,
        #[source]
        error: std::io::Error,
    },
    #[error("could not convert local media file {0:?} to a file URL")]
    FileUrl(PathBuf),
    #[error("the offline demo server is unavailable")]
    DemoServer,
}

impl App {
    pub fn known_server_runtime(&self, key: &TitleKey) -> Option<std::time::Duration> {
        let (_, profile) = self.media_profile().ok()?;
        profile
            .items
            .read()
            .get(key)?
            .duration
            .filter(|d| !d.is_zero())
    }

    pub fn canonical_title(&self, key: &TitleKey) -> TitleKey {
        self.media_profile()
            .ok()
            .and_then(|(_, profile)| {
                let items = profile.items.read();
                let item = items.get(key)?;

                Some(identity(item, &item.ids, self.local.mappings.as_deref()))
            })
            .unwrap_or_else(|| key.clone())
    }

    pub fn server_show(&self, episode: &TitleKey) -> Option<TitleKey> {
        let TitleKey::Server { server, .. } = episode else {
            return None;
        };
        let (_, profile) = self.media_profile().ok()?;
        let show = profile.items.read().get(episode)?.series.clone()?;

        Some(TitleKey::Server {
            server: server.clone(),
            item: show,
        })
    }

    pub fn server_copy(&self, key: &TitleKey) -> Option<TitleKey> {
        if matches!(key, TitleKey::Server { .. }) {
            return Some(key.clone());
        }

        let (_, profile) = self.media_profile().ok()?;

        cached_roots(&profile)
            .into_iter()
            .find(|item| identity(item, &item.ids, self.local.mappings.as_deref()) == *key)
            .map(|item| item.key)
    }

    pub(crate) fn graph_cards(&self, query: &LibraryQuery) -> Vec<Card> {
        self.graph_cards_with_files(query, |_| {})
    }

    pub(crate) fn graph_cards_with_files(
        &self,
        query: &LibraryQuery,
        observe: impl FnOnce(&[LocalFile]),
    ) -> Vec<Card> {
        let local = self.local_profile().ok();
        let server = self.media_profile().ok().map(|(_, profile)| profile);
        let files = local
            .as_ref()
            .and_then(|profile| profile.visible_files(None).ok())
            .unwrap_or_default();

        observe(&files);

        let mut cards = BTreeMap::new();

        if let Some(server) = &server {
            for item in cached_roots(server) {
                let key = identity(&item, &item.ids, self.local.mappings.as_deref());
                let Some(mut card) = server.cached_card(&item.key) else {
                    continue;
                };

                card.key = key.clone();
                card.kind = shelf_title_kind(card.kind, &key);

                if let Some(view) = local
                    .as_ref()
                    .and_then(|owner| owner.server_titles.read().get(&item.key).cloned())
                {
                    for episode in &view.title.episodes.snapshot() {
                        extend_sources(
                            &mut card.playable_sources,
                            episode.availability.iter().cloned(),
                        );
                    }
                    card.episode_count = view.title.card.episode_count;
                }

                let entry = cards.entry(key).or_insert_with(|| card.clone());

                extend_sources(&mut entry.playable_sources, card.playable_sources);
                entry.server_copy = entry.server_copy.take().or(card.server_copy);
            }
        }

        self.add_local_cards(files, &mut cards);

        crate::catalog::filter_cards(cards.into_values(), query)
    }

    pub(crate) fn add_local_cards(
        &self,
        files: Vec<LocalFile>,
        cards: &mut BTreeMap<TitleKey, Card>,
    ) {
        let candidates = self.local.candidates.read();

        for file in files {
            let Assignment::Matched {
                title, episodes, ..
            } = &file.assignment
            else {
                continue;
            };

            let entry = cards
                .entry(title.clone())
                .or_insert_with(|| local_card(title, &file, candidates.get(title)));

            extend_sources(
                &mut entry.playable_sources,
                [Availability::LocalFile(file.id.clone())],
            );
            entry.episode_count = entry.episode_count.max(episode_count(episodes.as_slice()));
        }
    }

    pub(crate) fn graph_title(&self, key: &TitleKey) -> Option<TitleView> {
        let local = self.local_profile().ok();
        let key = self.canonical_title(key);
        let profile = self.scope.current_profile();

        let base = self
            .catalog
            .title(&key, self.view_scope(&profile), profile.as_deref());
        let files = local
            .as_ref()
            .and_then(|owner| owner.visible_files(Some(&key)).ok())
            .unwrap_or_default();

        let roots = match (self.media_profile().ok(), &local) {
            (Some((_, server)), Some(owner)) => {
                let items = server.items.read();

                owner
                    .server_titles
                    .read()
                    .iter()
                    .filter_map(|(raw, view)| {
                        let item = items.get(raw)?;

                        (identity(item, &item.ids, self.local.mappings.as_deref()) == key
                            || shares_unique_parent(item, &key, self.local.mappings.as_deref()))
                        .then(|| view.clone())
                    })
                    .collect()
            }
            _ => Vec::new(),
        };

        self.build_graph_view(&key, base, files, roots, &profile)
    }

    pub async fn catalog_title(
        &self,
        requested: TitleKey,
    ) -> Result<ServerTitleView, CatalogError> {
        let profile = self.scope.current_profile();
        let local = self.local_profile().ok();
        let mut roots = Vec::new();

        if !self.synthetic_catalog
            && let TitleKey::Server { server, .. } = &requested
        {
            let view = match self
                .load_graph_server(requested.clone(), local.as_ref())
                .await
            {
                Ok(view) => view,
                Err(error) => self.saved_title(&requested).ok_or_else(|| {
                    self.server_problem(server)
                        .map_or(error, MediaError::Server)
                })?,
            };

            roots.push(view);
        }

        let resolved = roots
            .first()
            .map_or_else(|| requested.clone(), |root| root.title.card.key.clone());
        let key = self.canonical_title(&resolved);
        let base = self
            .catalog
            .title(&key, self.view_scope(&profile), profile.as_deref());
        let files = match &local {
            Some(owner) => owner.visible_files(Some(&key))?,
            None => Vec::new(),
        };
        let mut links = self.catalog_links(&key);
        let mut titles = Vec::new();
        let candidate = self.local.candidates.read().get(&key).cloned();

        if let Some(candidate) = &candidate {
            titles.push(candidate.name.clone());
            titles.extend(candidate.aliases.iter().cloned());
            merge_links(&mut links, &links_from_ids(&candidate.ids));
        }

        titles.extend(files.iter().map(|file| file.parsed.title.clone()).take(1));
        titles.extend(roots.iter().map(|root| root.title.card.title.clone()));
        if let (Ok((media, server)), false) = (self.media_profile(), self.synthetic_catalog) {
            let cached: Vec<_> = cached_roots(&server)
                .into_iter()
                .filter(|item| identity(item, &item.ids, self.local.mappings.as_deref()) == key)
                .collect();

            for item in &cached {
                merge_links(&mut links, &item.ids);
                titles.push(item.title.clone());
            }

            titles.sort();
            titles.dedup();

            let kind = if roots
                .iter()
                .any(|root| root.title.card.kind == TitleKind::Movie)
                || candidate
                    .as_ref()
                    .is_some_and(|candidate| candidate.format == CandidateFormat::Movie)
                || files.iter().any(|file| {
                    file.assignment.title() == Some(&key)
                        && App::file_belongs_to_episode(file, &key, &EpisodeRef::Movie)
                })
                || matches!(
                    &key,
                    TitleKey::Tmdb(TmdbKey {
                        kind: TmdbKind::Movie,
                        ..
                    })
                ) {
                MediaKind::Movie
            } else {
                MediaKind::Series
            };

            let mut keys: BTreeSet<_> = cached.into_iter().map(|item| item.key).collect();

            if !matches!(key, TitleKey::Server { .. }) && server.restore(&media).await.is_ok() {
                let titles: Vec<_> = titles.iter().map(String::as_str).collect();
                let lookup = ExternalLookup {
                    ids: &links,
                    kind,
                    titles: &titles,
                    year: None,
                    plex_guid: None,
                    season: None,
                };
                let matches = stream::iter(server.sessions())
                    .map(|session| {
                        let lookup = &lookup;

                        async move {
                            session
                                .source
                                .external_ids()?
                                .find_matches(lookup)
                                .await
                                .ok()
                        }
                    })
                    .buffer_unordered(4)
                    .collect::<Vec<_>>()
                    .await;

                for item in matches.into_iter().flatten().flatten() {
                    if identity(&item, &item.ids, self.local.mappings.as_deref()) == key
                        || shares_unique_parent(&item, &key, self.local.mappings.as_deref())
                    {
                        keys.insert(item.key);
                    }
                }
            }

            keys.remove(&requested);
            keys.remove(&resolved);

            let mut other: Vec<_> = stream::iter(keys)
                .map(|key| self.load_graph_server(key, local.as_ref()))
                .buffer_unordered(4)
                .filter_map(|view| async { view.ok() })
                .collect()
                .await;

            other.sort_by(|first, second| first.title.card.key.cmp(&second.title.card.key));
            roots.extend(other);

            if roots.is_empty() {
                roots.extend(self.saved_title(&key));
            }
        }

        if let TitleKey::AniList(id) = key
            && !self.synthetic_catalog
            && self.metadata_online
            && !self.is_offline_mode()
        {
            let mut query = AnimeQuery::new(id);

            query.links = links;
            if let Some(candidate) = &candidate {
                query.episode_count = candidate.episode_count;
                query.movie = candidate.format == CandidateFormat::Movie;
                query
                    .titles
                    .insert("preferred".to_owned(), candidate.name.clone());
            }

            let _ = self.hydrate_anime(&query, LoadPolicy::PreferCache).await;
        }

        if profile
            .as_ref()
            .is_some_and(|profile| profile.cancellation().is_cancelled())
        {
            return Err(LocalLibraryError::Closed(crate::ScopeClosed).into());
        }

        let seasons = self.graph_seasons(&key, &roots);
        let title = self
            .build_graph_view(&key, base, files, roots, &profile)
            .ok_or_else(|| CatalogError::UnknownTitle(key.clone()))?;

        Ok(ServerTitleView {
            title,
            seasons: View::new(self.view_scope(&profile), seasons),
        })
    }

    async fn load_graph_server(
        &self,
        key: TitleKey,
        local: Option<&Arc<crate::local_library::LocalProfile>>,
    ) -> Result<ServerTitleView, MediaError> {
        let view = self.server_title_for_details(key).await?;

        if let Some(local) = local {
            local
                .server_titles
                .write()
                .insert(view.title.card.key.clone(), view.clone());
        }

        Ok(view)
    }

    pub(crate) fn catalog_links(&self, key: &TitleKey) -> IdLinks {
        let mut links = match key {
            TitleKey::AniList(id) => IdLinks {
                anilist: Some(*id),
                ..Default::default()
            },
            TitleKey::Tmdb(key) => IdLinks {
                tmdb: Some(*key),
                ..Default::default()
            },
            _ => IdLinks::default(),
        };

        if let (TitleKey::AniList(id), Some(index)) = (key, &self.local.mappings) {
            for entry in index.lookup(&CatalogId::AniList(id.get())) {
                merge_links(&mut links, &links_from_ids(&entry.ids));
            }
        }

        if let Some(metadata) = self.cached_anime(key) {
            merge_links(&mut links, &metadata.links);
        }

        links
    }

    fn build_graph_view(
        &self,
        key: &TitleKey,
        base: Option<TitleView>,
        files: Vec<LocalFile>,
        roots: Vec<ServerTitleView>,
        profile: &Option<Arc<akaru_core::ProfileSession>>,
    ) -> Option<TitleView> {
        let first = base
            .as_ref()
            .or_else(|| roots.first().map(|root| &root.title));
        let metadata_only = files.is_empty() && first.is_none();
        let metadata = self.cached_anime(key);

        let mut card = match first {
            Some(view) => view.card.clone(),
            None => {
                let candidates = self.local.candidates.read();
                let candidate = candidates.get(key);

                if let Some(file) = files.first() {
                    local_card(key, file, candidate)
                } else {
                    anime_card(key, candidate, metadata.as_ref()?)?
                }
            }
        };
        let overview = first.map_or_else(String::new, |view| view.overview.clone());
        let mut episodes = HashMap::new();
        let server = self.media_profile().ok().map(|(_, profile)| profile);

        card.key = key.clone();
        card.kind = shelf_title_kind(card.kind, key);
        if !matches!(key, TitleKey::Server { .. })
            && let Some(profile) = profile
        {
            card.watched |= profile.is_watched(key);
        }

        if let Some(view) = &base {
            for episode in &view.episodes.snapshot() {
                let mut episode = episode.clone();

                if !files.is_empty() {
                    episode.availability.clear();
                }

                merge_episode(&mut episodes, episode);
            }
            if !files.is_empty() {
                card.playable_sources.clear();
                card.progress = None;
            }
        }

        for root in &roots {
            if root.title.card.kind == TitleKind::Movie {
                let mut episode = empty_episode(key, EpisodeRef::Movie);

                episode.title.clone_from(&root.title.card.title);
                episode
                    .availability
                    .clone_from(&root.title.card.playable_sources);
                merge_episode(&mut episodes, episode);
            }

            let raw = server
                .as_ref()
                .and_then(|profile| profile.items.read().get(&root.title.card.key).cloned());

            for episode in &root.title.episodes.snapshot() {
                let mut episode = episode.clone();

                if let (TitleKey::AniList(id), Some(raw), Some(server)) = (key, &raw, &server) {
                    let Some(reference) = mapped_episode(
                        episode_item(server, &episode).as_ref(),
                        raw,
                        *id,
                        self.local.mappings.as_deref(),
                    ) else {
                        continue;
                    };

                    episode.reference = reference;
                }

                episode.title_key = key.clone();
                merge_episode(&mut episodes, episode);
            }
        }

        for file in files {
            let Assignment::Matched { episodes: span, .. } = &file.assignment else {
                continue;
            };

            for reference in span.as_slice() {
                let episode = episodes
                    .entry(reference.clone())
                    .or_insert_with(|| empty_episode(key, reference.clone()));

                if !file.parsed.file.episode_title.is_empty() {
                    episode.title.clone_from(&file.parsed.file.episode_title);
                }

                let availability = Availability::LocalFile(file.id.clone());

                if self.synthetic_catalog && base.is_some() {
                    episode.availability = vec![
                        availability,
                        Availability::ServerItem {
                            server: ServerId::new(DEMO_SERVER),
                            item: ServerItemId::new("orbit-episode-1"),
                            version: None,
                        },
                    ];
                } else {
                    extend_sources(&mut episode.availability, [availability]);
                }
            }
        }

        if let Some(metadata) = &metadata {
            merge_metadata(&mut card, &mut episodes, metadata);
            if episodes.is_empty() && metadata.movie {
                let mut episode = empty_episode(key, EpisodeRef::Movie);

                episode.title.clone_from(&card.title);
                merge_episode(&mut episodes, episode);
            }
            if metadata_only && !metadata.movie {
                let count = metadata
                    .aired_episode_count
                    .unwrap_or(metadata.episode_count);

                for number in 1..=count {
                    let reference = EpisodeRef::Main { number };

                    episodes
                        .entry(reference.clone())
                        .or_insert_with(|| empty_episode(key, reference));
                }
            }
        }

        let mut episodes: Vec<_> = episodes.into_values().collect();

        episodes.sort_by_cached_key(|episode| episode_order(&episode.reference));
        if base.is_none() {
            card.playable_sources.clear();
        }

        for episode in &episodes {
            extend_sources(
                &mut card.playable_sources,
                episode.availability.iter().cloned(),
            );
        }

        card.episode_count = card.episode_count.max(episode_count(
            &episodes
                .iter()
                .map(|ep| ep.reference.clone())
                .collect::<Vec<_>>(),
        ));

        Some(TitleView {
            card,
            overview,
            episodes: View::new(self.view_scope(profile), episodes),
        })
    }

    fn graph_seasons(&self, key: &TitleKey, roots: &[ServerTitleView]) -> Vec<ServerSeason> {
        let anime = matches!(key, TitleKey::AniList(_));
        let profile = self.scope.current_profile();
        let mut seasons: BTreeMap<_, (_, _, SeasonMetadata, HashMap<_, _>)> = BTreeMap::new();

        for root in roots {
            let source_seasons = root.seasons.snapshot();

            if anime && source_seasons.len() < 2 {
                continue;
            }

            for (index, season) in source_seasons.iter().enumerate() {
                let number = season.number.or_else(|| u32::try_from(index + 1).ok());
                let entry = seasons.entry(number).or_insert_with(|| {
                    (
                        season.key.clone(),
                        season.name.clone(),
                        season.metadata.clone(),
                        HashMap::new(),
                    )
                });

                merge_season_metadata(&mut entry.2, &season.metadata, number);
                if is_generic_season_title(&entry.1, number)
                    && !is_generic_season_title(&season.name, number)
                {
                    entry.1.clone_from(&season.name);
                }

                for episode in &season.episodes.snapshot() {
                    let mut episode = episode.clone();

                    episode.title_key = key.clone();
                    merge_episode(&mut entry.3, episode);
                }
            }
        }

        seasons
            .into_iter()
            .map(|(number, (key, name, mut metadata, episodes))| {
                let mut episodes: Vec<_> = episodes.into_values().collect();

                episodes.sort_by_cached_key(|episode| episode_order(&episode.reference));
                if metadata.episode_count.is_none() {
                    metadata.episode_count = u32::try_from(episodes.len())
                        .ok()
                        .filter(|&count| count > 0);
                }

                ServerSeason {
                    key,
                    number,
                    name,
                    metadata,
                    episodes: View::new(self.view_scope(&profile), episodes),
                }
            })
            .collect()
    }

    pub fn episode_copies(&self, episode: &EpisodeCard) -> Vec<EpisodeCopy> {
        let server = self.media_profile().ok().map(|(_, profile)| profile);
        let summaries = server
            .as_ref()
            .map(|profile| profile.summaries())
            .unwrap_or_default();
        let local = self.local_profile().ok();
        let is_offline = self.is_offline_mode();

        let mut copies: Vec<_> = episode
            .availability
            .iter()
            .filter(|source| is_within_reach(source, is_offline, &summaries))
            .filter_map(|availability| {
                let (name, quality, location) = match availability {
                    Availability::LocalFile(id) => {
                        let parsed = local
                            .as_ref()
                            .and_then(|profile| profile.file_path(id).ok())
                            .map(|(file, _)| file.parsed.file);

                        let quality = parsed.map_or_else(
                            || "Local video".to_owned(),
                            |file| {
                                let parts: Vec<_> = [
                                    file.video_resolution.as_str(),
                                    file.video_term.first().map_or("", String::as_str),
                                    file.file_extension.as_str(),
                                ]
                                .into_iter()
                                .filter(|part| !part.is_empty())
                                .collect();

                                if parts.is_empty() {
                                    "Local video".to_owned()
                                } else {
                                    parts.join(" · ")
                                }
                            },
                        );

                        ("Local".to_owned(), quality, CopyLocation::Local)
                    }
                    Availability::ServerItem { server: id, .. } if id.as_str() == DEMO_SERVER => (
                        "Demo server".to_owned(),
                        "1080p · H.264".to_owned(),
                        CopyLocation::Lan,
                    ),
                    Availability::ServerItem {
                        server: id, item, ..
                    } => {
                        let name = summaries
                            .iter()
                            .find(|summary| &summary.id == id)
                            .map_or_else(
                                || id.to_string(),
                                |summary| format!("{} · {:?}", summary.name, summary.backend),
                            );
                        let endpoint = server
                            .as_ref()
                            .and_then(|profile| profile.session(id).ok())
                            .and_then(|session| session.endpoint());
                        let (quality, location) = if endpoint.as_ref().is_some_and(lan_endpoint) {
                            ("LAN server", CopyLocation::Lan)
                        } else {
                            ("Remote server", CopyLocation::Remote)
                        };

                        let resume = server.as_ref().and_then(|profile| {
                            let items = profile.items.read();
                            let row = items.get(&TitleKey::Server {
                                server: id.clone(),
                                item: item.clone(),
                            })?;
                            (!row.played && !row.progress.is_zero())
                                .then_some(row.progress.as_secs())
                        });
                        let quality = resume.map_or_else(
                            || quality.to_owned(),
                            |s| format!("{quality} · Resume {}:{:02}", s / 60, s % 60),
                        );
                        (name, quality, location)
                    }
                    _ => return None,
                };

                Some(EpisodeCopy {
                    availability: availability.clone(),
                    name,
                    quality,
                    location,
                })
            })
            .collect();

        if let Some(local) = self.saved_episode(episode) {
            let quality = local.metadata.quality().unwrap_or("Downloads").to_owned();

            copies.push(EpisodeCopy {
                availability: Availability::LocalFile(saved_copy_id(&local.global_key)),
                name: "This device".to_owned(),
                quality,
                location: CopyLocation::Local,
            });
        }

        let pin = local.and_then(|profile| profile.pin(&episode.title_key).ok().flatten());

        copies.sort_by_key(|copy| {
            (
                !pin.as_ref()
                    .is_some_and(|pin| pin.matches(&copy.availability)),
                copy.location,
            )
        });
        copies
    }

    pub async fn episode_versions(&self, episode: &EpisodeCard) -> Vec<EpisodeCopy> {
        let copies = self.episode_copies(episode);
        let Ok((_, profile)) = self.media_profile() else {
            return copies;
        };
        let profile = &profile;

        stream::iter(copies)
            .map(|copy| async move {
                let Availability::ServerItem {
                    server,
                    item,
                    version: None,
                } = &copy.availability
                else {
                    return vec![copy];
                };
                let Ok(session) = profile.session(server) else {
                    return vec![copy];
                };
                let Some(player) = session.source.playback_init() else {
                    return vec![copy];
                };

                let Ok(playback) = player.initialize(&PlaybackRequest::new(item.clone())).await
                else {
                    return vec![copy];
                };

                if playback.versions.is_empty() {
                    return vec![copy];
                }

                let count = playback.versions.len();
                playback
                    .versions
                    .into_iter()
                    .enumerate()
                    .map(|(index, version)| {
                        let resolution = version.height.map(|height| format!("{height}p"));
                        let mut languages = version
                            .audio_languages
                            .into_iter()
                            .filter(|s| !s.trim().is_empty() && s != "und")
                            .map(|s| s.to_uppercase())
                            .collect::<Vec<_>>();

                        languages.sort();
                        languages.dedup();

                        let name = version.name.filter(|s| {
                            !s.is_empty()
                                && Some(s) != resolution.as_ref()
                                && Some(format!("{s}p")) != resolution
                        });
                        let audio = (!languages.is_empty())
                            .then(|| format!("Audio: {}", languages.join("/")));
                        let edition = (count > 1).then(|| format!("Version {}", index + 1));
                        let resume = copy
                            .quality
                            .split_once(" · Resume ")
                            .map(|(_, pos)| format!("Resume {pos}"));

                        let quality = [edition, resolution, name, audio, resume]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");

                        EpisodeCopy {
                            availability: Availability::ServerItem {
                                server: server.clone(),
                                item: item.clone(),
                                version: Some(version.id),
                            },
                            quality: if quality.is_empty() {
                                copy.quality.clone()
                            } else {
                                quality
                            },
                            ..copy.clone()
                        }
                    })
                    .collect()
            })
            .buffered(4)
            .flat_map(stream::iter)
            .collect()
            .await
    }

    pub async fn pin_catalog_source(
        &self,
        title: TitleKey,
        pin: Option<SourcePin>,
    ) -> Result<(), LocalLibraryError> {
        let title = self.canonical_title(&title);

        self.local_profile()?
            .run(move |profile| profile.write_pin(title, pin))
            .await
    }

    pub async fn prepare_catalog_playback(
        &self,
        episode: &EpisodeCard,
        chosen: Option<Availability>,
        options: PlayOptions,
    ) -> Result<CatalogPlayback, CatalogError> {
        if let Some(chosen) = chosen {
            let is_downloaded_choice = matches!(
                &chosen,
                Availability::LocalFile(id) if saved_copy_key(id).is_some()
            );

            if !is_downloaded_choice
                && !episode
                    .availability
                    .iter()
                    .any(|source| same_copy(source, &chosen))
            {
                return Err(CatalogError::UnknownCopy(chosen));
            }

            return self.prepare_copy(episode, chosen, options).await;
        }

        let mut failure = None;

        for copy in self.episode_copies(episode) {
            match self
                .prepare_copy(episode, copy.availability, options.clone())
                .await
            {
                Ok(playback) => return Ok(playback),
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }

        Err(failure.unwrap_or_else(|| self.why_no_copy_is_left(episode)))
    }

    fn why_no_copy_is_left(&self, episode: &EpisodeCard) -> CatalogError {
        let server = episode.availability.iter().find_map(|source| match source {
            Availability::ServerItem { server, .. } => Some(server),
            _ => None,
        });

        server
            .and_then(|server| self.server_problem(server))
            .map_or(CatalogError::NoCopy, |problem| {
                MediaError::Server(problem).into()
            })
    }

    fn server_problem(&self, server: &ServerId) -> Option<ServerError> {
        if self.is_offline_mode() {
            return Some(ServerError::Offline);
        }

        let (_, profile) = self.media_profile().ok()?;

        profile
            .summaries()
            .into_iter()
            .find(|summary| summary.id == *server)?
            .problem()
    }

    async fn prepare_copy(
        &self,
        episode: &EpisodeCard,
        availability: Availability,
        mut options: PlayOptions,
    ) -> Result<CatalogPlayback, CatalogError> {
        match availability {
            Availability::LocalFile(id) if saved_copy_key(&id).is_some() => {
                let copy = saved_copy_key(&id)
                    .and_then(|key| self.local_copy_by_key(key))
                    .ok_or_else(|| CatalogError::UnknownCopy(Availability::LocalFile(id)))?;
                let profile = self.active_profile().ok_or(MediaError::ProfileRequired)?;
                let owner = self.media_profile().ok();
                let identity = owner
                    .as_ref()
                    .and_then(|(media, owner)| owner.saved_identity(media, &copy))
                    .unwrap_or_else(|| {
                        PlaybackIdentity::new(episode.title_key.clone(), episode.reference.clone())
                    });
                let tracking = self.track_playback(identity).ok().map(Arc::new);

                let (profile_weak, session_weak) = owner.map_or(
                    (std::sync::Weak::new(), std::sync::Weak::new()),
                    |(_, mp)| {
                        let session = copy
                            .metadata
                            .server_id
                            .as_ref()
                            .and_then(|server| mp.session(server).ok())
                            .map_or_else(std::sync::Weak::new, |s| Arc::downgrade(&s));

                        (Arc::downgrade(&mp), session)
                    },
                );

                let playback = PlaybackSession::from_local_copy(
                    &copy,
                    episode.title_key.clone(),
                    options,
                    profile_weak,
                    session_weak,
                    crate::playback::LocalPlaybackTarget {
                        device: self.device.clone(),
                        downloads: self.downloads.clone(),
                        profile_id: profile.id,
                        server_id: copy.metadata.server_id.clone(),
                        server_item_id: copy.metadata.server_item_id.clone(),
                    },
                    tracking,
                )
                .await?
                .with_shader_preferences(
                    self.title_shader_preferences(&episode.title_key, Some(&episode.reference)),
                );

                Ok(CatalogPlayback::Server(Box::new(playback)))
            }
            Availability::LocalFile(id) => {
                let owner = self.local_profile()?;
                let (file, path) = owner.run(move |profile| profile.file_path(&id)).await?;

                if !Self::file_belongs_to_episode(&file, &episode.title_key, &episode.reference) {
                    return Err(CatalogError::UnknownCopy(Availability::LocalFile(file.id)));
                }

                let path = tokio::task::spawn_blocking(move || {
                    path.canonicalize()
                        .map_err(|error| CatalogError::OpenFile { path, error })
                })
                .await
                .map_err(LocalLibraryError::Worker)??;
                let url =
                    Url::from_file_path(&path).map_err(|()| CatalogError::FileUrl(path.clone()))?;
                let identity = crate::PlaybackIdentity::new(
                    episode.title_key.clone(),
                    episode.reference.clone(),
                );
                let tracking = self.track_playback(identity).ok().map(Arc::new);

                if options.start.is_none() {
                    options.start = tracking
                        .as_ref()
                        .and_then(|playback| playback.resume().ok())
                        .and_then(|state| state.resume.map(|point| point.position));
                }

                let source = PlaybackSource::local(episode.title.clone(), url, &file.id, options);

                if let Ok((_, profile)) = self.media_profile()
                    && let Some((server, item)) =
                        self.episode_copies(episode).into_iter().find_map(|copy| {
                            let Availability::ServerItem { server, item, .. } = copy.availability
                            else {
                                return None;
                            };
                            profile
                                .session(&server)
                                .ok()
                                .filter(|session| {
                                    session.source.profile().backend == crate::ServerBackend::Plex
                                })
                                .map(|session| (session, item))
                        })
                {
                    let location = crate::playback::EpisodeLocation {
                        kind: if episode.reference == EpisodeRef::Movie {
                            MediaKind::Movie
                        } else {
                            MediaKind::Episode
                        },
                        parent: None,
                        series: None,
                        season: None,
                        episode: None,
                    };
                    let mut playback = PlaybackSession::from_local_source(
                        source,
                        episode.title_key.clone(),
                        Arc::downgrade(&profile),
                        Arc::downgrade(&server),
                        crate::playback::LocalPlaybackTarget {
                            device: self.device.clone(),
                            downloads: self.downloads.clone(),
                            profile_id: profile.profile.profile().id.clone(),
                            server_id: Some(server.id.clone()),
                            server_item_id: Some(item),
                        },
                        tracking,
                        location,
                    );

                    playback.attach_plex().await;

                    return Ok(CatalogPlayback::Server(Box::new(playback)));
                }

                Ok(CatalogPlayback::Local {
                    path,
                    source: Box::new(source),
                    tracking,
                })
            }
            Availability::ServerItem { server, .. } if server.as_str() == DEMO_SERVER => {
                Err(CatalogError::DemoServer)
            }
            Availability::ServerItem {
                server,
                item,
                version,
            } => {
                options.version = version.or(options.version);

                Ok(CatalogPlayback::Server(Box::new(
                    self.prepare_playback(TitleKey::Server { server, item }, options)
                        .await?,
                )))
            }
            source => Err(CatalogError::UnknownCopy(source)),
        }
    }
}

pub(crate) fn cached_roots(profile: &MediaProfile) -> Vec<Item> {
    let mut items: Vec<_> = profile
        .items
        .read()
        .values()
        .filter(|item| {
            matches!(
                item.kind,
                MediaKind::Movie | MediaKind::Series | MediaKind::Season
            )
        })
        .cloned()
        .collect();

    items.sort_by(|first, second| first.key.cmp(&second.key));
    items
}

pub(crate) fn links_from_ids(ids: &[CatalogId]) -> IdLinks {
    let mut links = IdLinks::default();

    for id in ids {
        match id {
            CatalogId::AniList(id) => links.anilist = Some(AniListId::new(*id)),
            CatalogId::AniDb(id) => links.anidb = Some(AniDbId::new(*id)),
            CatalogId::TvdbSeries(id) | CatalogId::TvdbMovie(id) => {
                links.tvdb = Some(TvdbId::new(*id))
            }
            CatalogId::TmdbSeries(id) => {
                links.tmdb = Some(TmdbKey {
                    id: *id,
                    kind: TmdbKind::Tv,
                })
            }
            CatalogId::TmdbMovie(id) => {
                links.tmdb = Some(TmdbKey {
                    id: *id,
                    kind: TmdbKind::Movie,
                })
            }
            CatalogId::Imdb(id) => links.imdb = Some(crate::ImdbId::new(id)),
            _ => {}
        }
    }

    links
}

pub(crate) fn merge_links(links: &mut IdLinks, next: &IdLinks) {
    links.anilist = links.anilist.or(next.anilist);
    links.anidb = links.anidb.or(next.anidb);
    links.tmdb = links.tmdb.or(next.tmdb);
    links.tvdb = links.tvdb.or(next.tvdb);

    if links.imdb.is_none() {
        links.imdb.clone_from(&next.imdb);
    }
}

pub(crate) fn anime_ids(links: &IdLinks, movie: bool, index: &Index) -> BTreeSet<AniListId> {
    let mut ids = Vec::new();

    ids.extend(links.anidb.map(|id| CatalogId::AniDb(id.get())));
    ids.extend(links.tmdb.map(|key| match key.kind {
        TmdbKind::Tv => CatalogId::TmdbSeries(key.id),
        TmdbKind::Movie => CatalogId::TmdbMovie(key.id),
    }));
    ids.extend(links.tvdb.map(|id| {
        if movie {
            CatalogId::TvdbMovie(id.get())
        } else {
            CatalogId::TvdbSeries(id.get())
        }
    }));
    ids.extend(
        links
            .imdb
            .as_ref()
            .map(|id| CatalogId::Imdb(id.as_str().to_owned())),
    );

    ids.iter()
        .flat_map(|id| index.lookup(id))
        .flat_map(|entry| &entry.ids)
        .filter_map(|id| match id {
            CatalogId::AniList(id) => Some(AniListId::new(*id)),
            _ => None,
        })
        .collect()
}

pub(crate) fn shelf_title_kind(kind: TitleKind, key: &TitleKey) -> TitleKind {
    if kind == TitleKind::Show && matches!(key, TitleKey::AniList(_)) {
        TitleKind::Anime
    } else {
        kind
    }
}

pub(crate) fn identity(item: &Item, links: &IdLinks, index: Option<&Index>) -> TitleKey {
    let movie = item.kind == MediaKind::Movie;
    let anime = links.anilist.or_else(|| {
        let index = index?;
        let ids = anime_ids(links, movie, index);

        if ids.len() == 1 && item.kind != MediaKind::Season {
            return ids.first().copied();
        }
        if item.kind == MediaKind::Season {
            let resolution = index.resolve(&mapping_query(links, movie, item.season, None));

            return resolution
                .entry
                .and_then(|entry| links_from_ids(&entry.ids).anilist);
        }

        None
    });

    anime
        .map(TitleKey::AniList)
        .or_else(|| {
            (item.kind != MediaKind::Season)
                .then_some(links.tmdb)
                .flatten()
                .map(TitleKey::Tmdb)
        })
        .unwrap_or_else(|| item.key.clone())
}

fn shares_unique_parent(item: &Item, key: &TitleKey, index: Option<&Index>) -> bool {
    match (key, index) {
        (TitleKey::AniList(id), Some(index)) if item.kind == MediaKind::Series => {
            anime_ids(&item.ids, false, index).contains(id)
        }
        _ => false,
    }
}

pub(crate) fn mapping_query(
    links: &IdLinks,
    movie: bool,
    season: Option<u32>,
    episode: Option<u32>,
) -> CatalogQuery {
    CatalogQuery {
        movie,
        hama_anidb: links.anidb.map(AniDbId::get),
        tvdb: links.tvdb.map(TvdbId::get),
        tmdb: links.tmdb.map(|key| key.id),
        imdb: links.imdb.as_ref().map(|id| id.as_str().to_owned()),
        season: season.and_then(|number| u16::try_from(number).ok()),
        episode: episode.and_then(|number| u16::try_from(number).ok()),
    }
}

fn episode_item(profile: &MediaProfile, episode: &EpisodeCard) -> Option<Item> {
    let items = profile.items.read();

    episode
        .server_items()
        .find_map(|key| items.get(&key).cloned())
}

fn mapped_episode(
    episode: Option<&Item>,
    parent: &Item,
    title: AniListId,
    index: Option<&Index>,
) -> Option<EpisodeRef> {
    let episode = episode?;
    let mut links = parent.ids.clone();

    merge_links(&mut links, &episode.ids);
    if let Some(index) = index {
        let mut query = mapping_query(
            &links,
            false,
            episode.season.or(parent.season).or(Some(1)),
            episode.episode,
        );

        query.hama_anidb = episode.ids.anidb.map(AniDbId::get);

        let resolved = index.resolve(&query);

        if let Some(mapping) = resolved.episode {
            let belongs = index
                .lookup(&CatalogId::AniDb(mapping.anime.anidb))
                .any(|entry| entry.ids.contains(&CatalogId::AniList(title.get())));

            return belongs.then(|| {
                if mapping.anime.season == 0 {
                    EpisodeRef::Special {
                        code: SpecialCode::new(format!("s00e{}", mapping.anime.number)),
                    }
                } else {
                    EpisodeRef::Main {
                        number: u32::from(mapping.anime.number),
                    }
                }
            });
        }
        if let Some(entry) = resolved.entry {
            return entry
                .ids
                .contains(&CatalogId::AniList(title.get()))
                .then(|| unmapped_reference(episode));
        }
    }

    let expected_season = parent.season.unwrap_or(1);
    let same_season = episode.season.unwrap_or(expected_season) == expected_season;
    let exact = episode.ids.anilist == Some(title)
        || (same_season && identity(parent, &parent.ids, index) == TitleKey::AniList(title));

    exact.then(|| unmapped_reference(episode))
}

fn unmapped_reference(item: &Item) -> EpisodeRef {
    match (item.season, item.episode) {
        (Some(0), Some(number)) => EpisodeRef::Special {
            code: SpecialCode::new(format!("s00e{number}")),
        },
        (_, Some(number)) => EpisodeRef::Main { number },
        _ => EpisodeRef::Special {
            code: SpecialCode::new(item.id.as_str()),
        },
    }
}

fn empty_episode(key: &TitleKey, reference: EpisodeRef) -> EpisodeCard {
    let title = match &reference {
        EpisodeRef::Main { number } => format!("Episode {number}"),
        EpisodeRef::Special { code } => format!("Special · {code}"),
        EpisodeRef::Creditless { kind, index } => format!("{kind:?} {index}"),
        EpisodeRef::Movie => "Movie".to_owned(),
    };

    EpisodeCard {
        title_key: key.clone(),
        reference,
        season: None,
        title,
        overview: String::new(),
        thumbnail: None,
        duration: None,
        availability: Vec::new(),
    }
}

fn local_card(key: &TitleKey, file: &LocalFile, candidate: Option<&Candidate>) -> Card {
    let movie = App::file_belongs_to_episode(file, key, &EpisodeRef::Movie);

    Card {
        key: key.clone(),
        title: candidate.map_or_else(
            || file.parsed.title.clone(),
            |candidate| candidate.name.clone(),
        ),
        kind: if movie {
            TitleKind::Movie
        } else if matches!(key, TitleKey::AniList(_)) {
            TitleKind::Anime
        } else {
            TitleKind::Show
        },
        year: file
            .parsed
            .year
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or_default(),
        score: None,
        artwork: Default::default(),
        genres: Vec::new(),
        episode_count: candidate
            .and_then(|candidate| candidate.episode_count)
            .unwrap_or_default(),
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        server_copy: None,
        episode: None,
    }
}

fn anime_card(
    key: &TitleKey,
    candidate: Option<&Candidate>,
    metadata: &AnimeMetadata,
) -> Option<Card> {
    let title = metadata
        .titles
        .get("en")
        .or_else(|| metadata.titles.get("romaji"))
        .or_else(|| candidate.map(|candidate| &candidate.name))
        .or_else(|| metadata.titles.values().find(|title| !title.is_empty()))?;

    Some(Card {
        key: key.clone(),
        title: title.clone(),
        kind: if metadata.movie {
            TitleKind::Movie
        } else {
            TitleKind::Anime
        },
        year: candidate
            .and_then(|candidate| candidate.year)
            .and_then(|year| year.try_into().ok())
            .unwrap_or_default(),
        score: None,
        artwork: Default::default(),
        genres: Vec::new(),
        episode_count: metadata.episode_count,
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        server_copy: None,
        episode: None,
    })
}

fn merge_metadata(
    card: &mut Card,
    episodes: &mut HashMap<EpisodeRef, EpisodeCard>,
    metadata: &AnimeMetadata,
) {
    if card.artwork.backdrop.is_none() {
        card.artwork.backdrop.clone_from(&metadata.banner);
    }

    for (code, entry) in &metadata.episodes {
        let Some(reference) = metadata.episode_ref(code) else {
            continue;
        };
        let episode = episodes
            .entry(reference.clone())
            .or_insert_with(|| empty_episode(&card.key, reference));

        if let Some(title) = &entry.title {
            episode.title.clone_from(title);
        }
        if let Some(overview) = entry.overview.as_ref().or(entry.summary.as_ref()) {
            episode.overview.clone_from(overview);
        }

        episode.duration = entry.duration.or(episode.duration);
        if episode.thumbnail.is_none()
            && entry.image_origin != Some(akaru_metadata::ArtworkOrigin::Banner)
        {
            episode.thumbnail.clone_from(&entry.image);
        }
    }
}

fn merge_episode(episodes: &mut HashMap<EpisodeRef, EpisodeCard>, row: EpisodeCard) {
    match episodes.entry(row.reference.clone()) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(row);
        }
        std::collections::hash_map::Entry::Occupied(mut slot) => {
            let known = slot.get_mut();

            known.season = known.season.or(row.season);
            extend_sources(&mut known.availability, row.availability);
        }
    }
}

pub(crate) fn extend_sources(
    sources: &mut Vec<Availability>,
    additional: impl IntoIterator<Item = Availability>,
) {
    for source in additional {
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
}

fn episode_order(reference: &EpisodeRef) -> (u8, u32, String) {
    match reference {
        EpisodeRef::Movie => (0, 0, String::new()),
        EpisodeRef::Main { number } => (1, *number, String::new()),
        EpisodeRef::Special { code } => (2, 0, code.to_string()),
        EpisodeRef::Creditless { kind, index } => (3, *index, format!("{kind:?}")),
    }
}

fn episode_count(episodes: &[EpisodeRef]) -> u32 {
    episodes
        .iter()
        .filter_map(|episode| match episode {
            EpisodeRef::Main { number } => Some(*number),
            EpisodeRef::Movie => Some(1),
            _ => None,
        })
        .max()
        .unwrap_or_default()
}

fn lan_endpoint(endpoint: &Url) -> bool {
    match endpoint.host() {
        Some(Host::Ipv4(ip)) => !is_public_address(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => !is_public_address(IpAddr::V6(ip)),
        Some(Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.');
            let plex = host
                .strip_suffix(".plex.direct")
                .and_then(|name| name.split('.').next())
                .and_then(|ip| ip.replace('-', ".").parse().ok());

            host == "localhost"
                || host.ends_with(".local")
                || plex.is_some_and(|ip| !is_public_address(ip))
        }
        None => false,
    }
}

fn is_within_reach(source: &Availability, is_offline: bool, servers: &[ServerSummary]) -> bool {
    match source {
        Availability::LocalFile(file) => saved_copy_key(file).is_none(),
        Availability::ServerItem { server, .. } => {
            !is_offline
                && servers
                    .iter()
                    .find(|summary| summary.id == *server)
                    .is_none_or(|summary| summary.status == ConnectionStatus::Online)
        }
        _ => true,
    }
}

fn same_copy(base: &Availability, selected: &Availability) -> bool {
    match (base, selected) {
        (
            Availability::ServerItem {
                server: left,
                item: first,
                version: None,
            },
            Availability::ServerItem {
                server: right,
                item: second,
                ..
            },
        ) => left == right && first == second,
        _ => base == selected,
    }
}
