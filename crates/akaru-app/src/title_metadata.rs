use std::{collections::HashMap, sync::Arc};

use akaru_anilist::{BrowseFilter, MediaKind as AniListKind, Page};
use akaru_metadata::{LookupEndpoints, LookupMatch, LookupProvider, TitleLookup};
use akaru_net::{ClientProfile, ScopedClient};
pub use akaru_servers::MetadataImageKind;
use akaru_servers::{EditableMetadata, MatchQuery, MediaKind, ServerMatch, ServerSession};
use akaru_store::{Record, TableSpec};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::{
    App, Card, MediaError, ProfileError, ProfilePreferenceError, ServerBackend, ServerItemId,
    TitleKey,
    catalog_graph::{cached_roots, identity},
    media::MediaProfile,
    tracking::TrackingError,
};

const OVERRIDES: TableSpec<&str, TitleOverrides> = TableSpec::new("title_metadata_overrides");
const RESULTS: u8 = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MetadataOverride {
    pub title: Option<String>,
    pub sort_title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub studio: Option<String>,
    pub genres: Option<Vec<String>>,
    pub content_rating: Option<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub source: Option<String>,
}

impl MetadataOverride {
    pub fn apply(&self, card: &mut Card) {
        if let Some(title) = &self.title {
            card.title.clone_from(title);
        }
        if let Some(year) = self.year {
            card.year = year;
        }
        if let Some(genres) = &self.genres {
            card.genres.clone_from(genres);
        }
        if let Some(poster) = &self.poster {
            card.artwork.poster = Some(poster.clone());
        }
        if let Some(backdrop) = &self.backdrop {
            card.artwork.backdrop = Some(backdrop.clone());
        }
    }

    pub fn overview<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.overview.as_deref().unwrap_or(fallback)
    }

    fn is_empty(&self) -> bool {
        Self {
            source: None,
            ..self.clone()
        } == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
struct TitleOverrides {
    entries: Vec<(TitleKey, MetadataOverride)>,
}

impl Record for TitleOverrides {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetadataFields {
    pub title: String,
    pub sort_title: String,
    pub original_title: String,
    pub year: Option<u16>,
    pub overview: String,
    pub studio: String,
    pub genres: Vec<String>,
    pub content_rating: String,
    pub poster: String,
    pub backdrop: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataTarget {
    Server { name: String },
    Local,
}

#[derive(Clone, Debug)]
pub struct MetadataEditor {
    pub key: TitleKey,
    pub fields: MetadataFields,
    pub target: MetadataTarget,
    pub overridden: bool,
    base: MetadataFields,
    server: Option<EditableMetadata>,
    source: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchProvider {
    Server,
    AniList,
    Lookup(LookupProvider),
}

impl MatchProvider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Server => "Plex",
            Self::AniList => "AniList",
            Self::Lookup(provider) => provider.name(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchCandidate {
    pub provider: MatchProvider,
    pub id: String,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: String,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub genres: Vec<String>,
    pub studio: Option<String>,
    pub content_rating: Option<String>,
    pub format: Option<String>,
    pub score: Option<u32>,
    pub current: bool,
    server: Option<ServerMatch>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataArtworkOption {
    pub value: String,
    pub thumbnail: String,
    pub label: String,
    pub detail: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataMenu {
    pub title: String,
    pub year: Option<u16>,
    pub server: Option<String>,
    pub overridden: bool,
    pub providers: Vec<MatchProvider>,
}

#[derive(Debug, thiserror::Error)]
pub enum MetadataEditError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Preference(#[from] ProfilePreferenceError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Lookup(#[from] akaru_metadata::MetadataError),
    #[error(transparent)]
    Tracking(#[from] TrackingError),
    #[error(transparent)]
    AniList(#[from] akaru_anilist::Error),
    #[error("could not start the metadata client")]
    Network(#[from] akaru_net::FetchError),
    #[error("{0} matches are only available for titles on that server")]
    Unsupported(&'static str),
}

#[derive(Default)]
pub(crate) struct Lookups(Mutex<Option<Arc<TitleLookup>>>);

impl Lookups {
    fn get(&self) -> Result<Arc<TitleLookup>, akaru_net::FetchError> {
        let mut slot = self.0.lock();

        if let Some(lookup) = slot.as_ref() {
            return Ok(Arc::clone(lookup));
        }

        let lookup = Arc::new(TitleLookup::new(
            ScopedClient::new(ClientProfile::default())?,
            LookupEndpoints::default(),
        ));

        *slot = Some(Arc::clone(&lookup));

        Ok(lookup)
    }
}

struct EditTarget {
    session: Arc<ServerSession>,
    item: ServerItemId,
    name: String,
}

impl App {
    pub fn title_overrides(
        &self,
    ) -> Result<HashMap<TitleKey, MetadataOverride>, MetadataEditError> {
        Ok(self
            .read_profile_preference(&OVERRIDES)?
            .entries
            .into_iter()
            .collect())
    }

    pub fn metadata_menu(&self, key: &TitleKey) -> MetadataMenu {
        let server = self.edit_target(key).map(|target| target.name);
        let overridden = self
            .title_overrides()
            .is_ok_and(|overrides| overrides.contains_key(key));
        let providers = server
            .is_some()
            .then_some(MatchProvider::Server)
            .into_iter()
            .chain([MatchProvider::AniList])
            .chain(LookupProvider::ALL.map(MatchProvider::Lookup))
            .collect();

        let card = self.title(key).map(|view| view.card).or_else(|| {
            self.media_profile()
                .ok()
                .and_then(|(_, profile)| profile.cached_card(key))
        });

        MetadataMenu {
            title: card
                .as_ref()
                .map(|card| card.title.clone())
                .unwrap_or_default(),
            year: card.and_then(|card| (card.year > 0).then_some(card.year)),
            server,
            overridden,
            providers,
        }
    }

    pub async fn metadata_editor(
        &self,
        key: TitleKey,
    ) -> Result<MetadataEditor, MetadataEditError> {
        self.restore_media().await;

        let saved = self.title_overrides().unwrap_or_default().remove(&key);

        if let Some(target) = self.edit_target(&key)
            && let Some(edit) = target.session.source.metadata_edit()
            && let Some(current) = edit
                .editable(&target.item)
                .await
                .map_err(MediaError::from)?
        {
            let fields = server_fields(&current);

            return Ok(MetadataEditor {
                key,
                base: fields.clone(),
                fields,
                target: MetadataTarget::Server { name: target.name },
                overridden: saved.is_some(),
                server: Some(current),
                source: None,
            });
        }

        let base = self.base_fields(&key).await;
        let mut fields = base.clone();

        if let Some(saved) = &saved {
            overlay(&mut fields, saved);
        }

        Ok(MetadataEditor {
            key,
            base,
            fields,
            target: MetadataTarget::Local,
            overridden: saved.is_some(),
            server: None,
            source: saved.and_then(|saved| saved.source),
        })
    }

    pub async fn save_metadata(
        &self,
        editor: &MetadataEditor,
        fields: MetadataFields,
    ) -> Result<(), MetadataEditError> {
        if let Some(before) = &editor.server {
            let target = self
                .edit_target(&editor.key)
                .ok_or_else(|| MediaError::UnknownTitle(editor.key.clone()))?;
            let edit = target
                .session
                .source
                .metadata_edit()
                .ok_or(MetadataEditError::Unsupported("Plex"))?;
            let after = server_metadata(before, &fields);

            edit.save_metadata(&target.item, before, &after)
                .await
                .map_err(MediaError::from)?;

            return Ok(());
        }

        let changed = |base: &String, value: &String| (base != value).then(|| value.clone());
        let base = &editor.base;

        let saved = MetadataOverride {
            title: changed(&base.title, &fields.title).filter(|title| !title.trim().is_empty()),
            sort_title: changed(&base.sort_title, &fields.sort_title),
            original_title: changed(&base.original_title, &fields.original_title),
            year: (base.year != fields.year).then_some(fields.year).flatten(),
            overview: changed(&base.overview, &fields.overview),
            studio: changed(&base.studio, &fields.studio),
            genres: (base.genres != fields.genres).then(|| fields.genres.clone()),
            content_rating: changed(&base.content_rating, &fields.content_rating),
            poster: changed(&base.poster, &fields.poster).filter(|url| !url.is_empty()),
            backdrop: changed(&base.backdrop, &fields.backdrop).filter(|url| !url.is_empty()),
            source: editor.source.clone(),
        };

        self.store_override(&editor.key, (!saved.is_empty()).then_some(saved))
            .await
    }

    pub async fn search_metadata(
        &self,
        key: &TitleKey,
        provider: MatchProvider,
        query: String,
        year: Option<u16>,
    ) -> Result<Vec<MatchCandidate>, MetadataEditError> {
        match provider {
            MatchProvider::Server => {
                self.restore_media().await;

                let target = self
                    .edit_target(key)
                    .ok_or(MetadataEditError::Unsupported("Plex"))?;
                let edit = target
                    .session
                    .source
                    .metadata_edit()
                    .ok_or(MetadataEditError::Unsupported("Plex"))?;

                let found = edit
                    .matches(
                        &target.item,
                        &MatchQuery {
                            title: query,
                            year: year.map(u32::from),
                        },
                    )
                    .await
                    .map_err(MediaError::from)?;

                Ok(found.into_iter().map(server_candidate).collect())
            }
            MatchProvider::AniList => {
                let anilist = self.tracking()?.anilist()?;
                let page = anilist
                    .browse(
                        BrowseFilter {
                            kind: AniListKind::Anime,
                            search: Some(query.trim().to_owned()),
                            year,
                            ..BrowseFilter::default()
                        },
                        Page {
                            number: 1,
                            size: RESULTS,
                        },
                    )
                    .await?;

                Ok(page
                    .media
                    .into_iter()
                    .filter_map(|media| {
                        let (card, aliases) =
                            crate::catalog::anilist_card(media, AniListKind::Anime)?;

                        Some(anilist_candidate(card, aliases))
                    })
                    .collect())
            }
            MatchProvider::Lookup(provider) => {
                let found = self.lookups.get()?.search(provider, &query, year).await?;

                Ok(found
                    .into_iter()
                    .map(|found| lookup_candidate(provider, found))
                    .collect())
            }
        }
    }

    pub async fn search_metadata_artwork(
        &self,
        key: &TitleKey,
        provider: MatchProvider,
        query: String,
        year: Option<u16>,
        kind: MetadataImageKind,
    ) -> Result<Vec<MetadataArtworkOption>, MetadataEditError> {
        if provider == MatchProvider::Server {
            let target = self
                .edit_target(key)
                .ok_or(MetadataEditError::Unsupported("Plex"))?;
            let edit = target
                .session
                .source
                .metadata_edit()
                .ok_or(MetadataEditError::Unsupported("Plex"))?;
            let images = edit
                .artwork_options(&target.item, kind)
                .await
                .map_err(MediaError::from)?;
            return Ok(images
                .into_iter()
                .enumerate()
                .map(|(index, image)| MetadataArtworkOption {
                    value: image.key,
                    thumbnail: image.thumbnail,
                    label: format!(
                        "{} {}",
                        if kind == MetadataImageKind::Poster {
                            "Poster"
                        } else {
                            "Backdrop"
                        },
                        index + 1
                    ),
                    detail: "Plex".into(),
                    selected: image.selected,
                })
                .collect());
        }
        let matches = self.search_metadata(key, provider, query, year).await?;
        let mut results = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (index, candidate) in matches.into_iter().enumerate() {
            let mut urls = match kind {
                MetadataImageKind::Poster => candidate.poster.into_iter().collect::<Vec<_>>(),
                MetadataImageKind::Backdrop => candidate.backdrop.into_iter().collect(),
            };
            if provider == MatchProvider::Lookup(LookupProvider::TvMaze)
                && index < 3
                && let Ok(id) = candidate.id.parse()
                && let Ok(images) = self
                    .lookups
                    .get()?
                    .tvmaze_artwork(id, kind == MetadataImageKind::Backdrop)
                    .await
            {
                urls.extend(images);
            }
            for url in urls {
                if url::Url::parse(&url).is_ok_and(|parsed| {
                    matches!(parsed.scheme(), "http" | "https")
                        && parsed.host_str().is_some()
                        && parsed.username().is_empty()
                        && parsed.password().is_none()
                }) && seen.insert(url.clone())
                {
                    results.push(MetadataArtworkOption {
                        thumbnail: url.clone(),
                        value: url,
                        label: candidate.title.clone(),
                        detail: format!(
                            "{}{}",
                            provider.name(),
                            candidate
                                .year
                                .map_or_else(String::new, |year| format!(" · {year}"))
                        ),
                        selected: false,
                    });
                }
            }
        }
        results.truncate(36);
        Ok(results)
    }

    pub async fn apply_metadata_match(
        &self,
        key: TitleKey,
        candidate: MatchCandidate,
    ) -> Result<(), MetadataEditError> {
        if let Some(choice) = &candidate.server {
            let target = self
                .edit_target(&key)
                .ok_or(MetadataEditError::Unsupported("Plex"))?;
            let edit = target
                .session
                .source
                .metadata_edit()
                .ok_or(MetadataEditError::Unsupported("Plex"))?;

            edit.apply_match(&target.item, choice)
                .await
                .map_err(MediaError::from)?;

            return Ok(());
        }

        let saved = MetadataOverride {
            title: Some(candidate.title),
            sort_title: None,
            original_title: candidate.original_title,
            year: candidate.year,
            overview: (!candidate.overview.is_empty()).then_some(candidate.overview),
            studio: candidate.studio,
            genres: (!candidate.genres.is_empty()).then_some(candidate.genres),
            content_rating: candidate.content_rating,
            poster: candidate.poster,
            backdrop: candidate.backdrop,
            source: Some(format!("{} {}", candidate.provider.name(), candidate.id)),
        };

        self.store_override(&key, Some(saved)).await
    }

    pub async fn refresh_metadata(&self, key: TitleKey) -> Result<(), MetadataEditError> {
        self.restore_media().await;

        let target = self
            .edit_target(&key)
            .ok_or(MetadataEditError::Unsupported("Plex"))?;
        let edit = target
            .session
            .source
            .metadata_edit()
            .ok_or(MetadataEditError::Unsupported("Plex"))?;

        edit.refresh_metadata(&target.item)
            .await
            .map_err(MediaError::from)?;

        Ok(())
    }

    pub async fn reset_metadata(&self, key: TitleKey) -> Result<(), MetadataEditError> {
        self.store_override(&key, None).await
    }

    async fn restore_media(&self) {
        if let Ok((media, profile)) = self.media_profile() {
            let _ = profile.restore(&media).await;
        }
    }

    fn edit_target(&self, key: &TitleKey) -> Option<EditTarget> {
        let (_, profile) = self.media_profile().ok()?;
        let server = self.server_root(&profile, key)?;

        let (session, item) = profile.target(&server).ok()?;
        let summary = profile
            .summaries()
            .into_iter()
            .find(|summary| summary.id == session.id)?;

        (summary.backend == ServerBackend::Plex && session.source.metadata_edit().is_some()).then(
            || EditTarget {
                session,
                item,
                name: summary.name,
            },
        )
    }

    fn server_root(&self, profile: &MediaProfile, key: &TitleKey) -> Option<TitleKey> {
        if matches!(key, TitleKey::Server { .. }) {
            return Some(key.clone());
        }

        cached_roots(profile)
            .into_iter()
            .filter(|item| matches!(item.kind, MediaKind::Movie | MediaKind::Series))
            .find(|item| &identity(item, &item.ids, self.local.mappings.as_deref()) == key)
            .map(|item| item.key)
    }

    fn override_keys(&self, key: &TitleKey) -> Vec<TitleKey> {
        let mut keys = vec![key.clone(), self.canonical_title(key)];

        if let Ok((_, profile)) = self.media_profile()
            && let Some(server) = self.server_root(&profile, key)
        {
            keys.push(server);
        }

        keys.dedup();
        keys.sort();
        keys.dedup();
        keys
    }

    async fn store_override(
        &self,
        key: &TitleKey,
        value: Option<MetadataOverride>,
    ) -> Result<(), MetadataEditError> {
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;
        let keys = self.override_keys(key);
        let mut saved = self.read_profile_preference(&OVERRIDES)?;

        saved.entries.retain(|(entry, _)| !keys.contains(entry));

        if let Some(value) = value {
            saved
                .entries
                .extend(keys.into_iter().map(|key| (key, value.clone())));
        }

        self.write_profile_preference(profile.id, OVERRIDES, saved)
            .await?;

        Ok(())
    }

    async fn base_fields(&self, key: &TitleKey) -> MetadataFields {
        let found = match self.title(key) {
            Some(view) => Some((view.card, view.overview)),
            None => match self
                .media_profile()
                .ok()
                .and_then(|(_, profile)| profile.cached_card(key))
            {
                Some(card) => Some((card, String::new())),
                None => self
                    .catalog_title(key.clone())
                    .await
                    .ok()
                    .map(|view| (view.title.card, view.title.overview)),
            },
        };

        found.map_or_else(MetadataFields::default, |(card, overview)| MetadataFields {
            title: card.title,
            year: (card.year > 0).then_some(card.year),
            overview,
            genres: card.genres,
            poster: card.artwork.poster.unwrap_or_default(),
            backdrop: card.artwork.backdrop.unwrap_or_default(),
            ..MetadataFields::default()
        })
    }
}

fn overlay(fields: &mut MetadataFields, saved: &MetadataOverride) {
    let set = |field: &mut String, value: &Option<String>| {
        if let Some(value) = value {
            field.clone_from(value);
        }
    };

    set(&mut fields.title, &saved.title);
    set(&mut fields.sort_title, &saved.sort_title);
    set(&mut fields.original_title, &saved.original_title);
    set(&mut fields.overview, &saved.overview);
    set(&mut fields.studio, &saved.studio);
    set(&mut fields.content_rating, &saved.content_rating);
    set(&mut fields.poster, &saved.poster);
    set(&mut fields.backdrop, &saved.backdrop);

    if saved.year.is_some() {
        fields.year = saved.year;
    }
    if let Some(genres) = &saved.genres {
        fields.genres.clone_from(genres);
    }
}

fn server_fields(current: &EditableMetadata) -> MetadataFields {
    MetadataFields {
        title: current.title.clone(),
        sort_title: current.sort_title.clone(),
        original_title: current.original_title.clone(),
        year: current.year.and_then(|year| u16::try_from(year).ok()),
        overview: current.summary.clone(),
        studio: current.studio.clone(),
        genres: current.genres.clone(),
        content_rating: current.content_rating.clone(),
        poster: current.poster.clone().unwrap_or_default(),
        backdrop: current.backdrop.clone().unwrap_or_default(),
    }
}

fn server_metadata(before: &EditableMetadata, fields: &MetadataFields) -> EditableMetadata {
    let artwork = |old: &Option<String>, new: &String| {
        if new.is_empty() {
            old.clone()
        } else {
            Some(new.clone())
        }
    };

    EditableMetadata {
        title: if fields.title.trim().is_empty() {
            before.title.clone()
        } else {
            fields.title.clone()
        },
        sort_title: fields.sort_title.clone(),
        original_title: fields.original_title.clone(),
        year: fields.year.map(u32::from),
        summary: fields.overview.clone(),
        studio: fields.studio.clone(),
        content_rating: fields.content_rating.clone(),
        genres: fields.genres.clone(),
        poster: artwork(&before.poster, &fields.poster),
        backdrop: artwork(&before.backdrop, &fields.backdrop),
    }
}

fn server_candidate(found: ServerMatch) -> MatchCandidate {
    MatchCandidate {
        provider: MatchProvider::Server,
        id: found.guid.clone(),
        title: found.name.clone(),
        original_title: None,
        year: found.year.and_then(|year| u16::try_from(year).ok()),
        overview: found.summary.clone().unwrap_or_default(),
        poster: found
            .thumb
            .clone()
            .filter(|thumb| thumb.starts_with("https://") || thumb.starts_with("http://")),
        backdrop: None,
        genres: Vec::new(),
        studio: None,
        content_rating: None,
        format: None,
        score: found.score,
        current: found.matched,
        server: Some(found),
    }
}

fn anilist_candidate(card: Card, aliases: Vec<String>) -> MatchCandidate {
    let id = match &card.key {
        TitleKey::AniList(id) => id.to_string(),
        _ => String::new(),
    };

    MatchCandidate {
        provider: MatchProvider::AniList,
        id,
        title: card.title,
        original_title: aliases.into_iter().last(),
        year: (card.year > 0).then_some(card.year),
        overview: String::new(),
        poster: card.artwork.poster,
        backdrop: card.artwork.backdrop,
        genres: card.genres,
        studio: None,
        content_rating: None,
        format: Some(
            match card.kind {
                crate::TitleKind::Movie => "Movie",
                _ => "Anime",
            }
            .to_owned(),
        ),
        score: card.score.map(u32::from),
        current: false,
        server: None,
    }
}

fn lookup_candidate(provider: LookupProvider, found: LookupMatch) -> MatchCandidate {
    MatchCandidate {
        provider: MatchProvider::Lookup(provider),
        id: found.id,
        title: found.title,
        original_title: found.original_title,
        year: found.year,
        overview: found.overview.unwrap_or_default(),
        poster: found.poster,
        backdrop: found.backdrop,
        genres: found.genres,
        studio: found.studio,
        content_rating: found.content_rating,
        format: found.format,
        score: None,
        current: false,
        server: None,
    }
}

#[cfg(test)]
mod tests {
    use akaru_types::AniListId;

    use super::*;
    use crate::{ArtworkSet, TitleKind};

    fn card() -> Card {
        Card {
            key: TitleKey::AniList(AniListId::new(1)),
            title: "Cowboy Bebop".to_owned(),
            kind: TitleKind::Anime,
            year: 1998,
            score: None,
            artwork: ArtworkSet::default(),
            genres: vec!["Action".to_owned()],
            episode_count: 26,
            watched: false,
            progress: None,
            playable_sources: Vec::new(),
            episode: None,
        }
    }

    #[test]
    fn overrides_replace_only_the_fields_they_carry() {
        let saved = MetadataOverride {
            title: Some("Space Cowboys".to_owned()),
            poster: Some("https://images.example/poster.jpg".to_owned()),
            overview: Some("Bounty hunters in space.".to_owned()),
            ..MetadataOverride::default()
        };
        let mut shown = card();

        saved.apply(&mut shown);

        assert_eq!(shown.title, "Space Cowboys");
        assert_eq!(shown.year, 1998);
        assert_eq!(shown.genres, ["Action"]);
        assert_eq!(
            shown.artwork.poster.as_deref(),
            Some("https://images.example/poster.jpg")
        );
        assert_eq!(saved.overview("old"), "Bounty hunters in space.");
        assert_eq!(MetadataOverride::default().overview("old"), "old");
    }

    #[test]
    fn an_override_with_only_a_source_counts_as_empty() {
        let saved = MetadataOverride {
            source: Some("TVmaze 1121".to_owned()),
            ..MetadataOverride::default()
        };

        assert!(saved.is_empty());
    }

    #[test]
    fn server_edits_keep_artwork_when_the_field_is_cleared() {
        let before = EditableMetadata {
            title: "Bebop".to_owned(),
            poster: Some("/library/metadata/1/thumb/2".to_owned()),
            ..EditableMetadata::default()
        };
        let mut fields = server_fields(&before);

        fields.title = String::new();
        fields.poster = String::new();
        fields.genres = vec!["Drama".to_owned()];

        let after = server_metadata(&before, &fields);

        assert_eq!(after.title, "Bebop");
        assert_eq!(after.poster, before.poster);
        assert_eq!(after.genres, ["Drama"]);
    }

    #[test]
    fn lookups_become_overrides_with_their_source() {
        let candidate = lookup_candidate(
            LookupProvider::TvMaze,
            LookupMatch {
                id: "1121".to_owned(),
                title: "Cowboy Bebop".to_owned(),
                year: Some(1998),
                ..LookupMatch::default()
            },
        );

        assert_eq!(candidate.provider.name(), "TVmaze");
        assert!(candidate.server.is_none());
        assert!(candidate.overview.is_empty());
    }

    #[test]
    fn saved_overrides_round_trip_through_the_record_codec() {
        let saved = TitleOverrides {
            entries: vec![(
                TitleKey::AniList(AniListId::new(1)),
                MetadataOverride {
                    title: Some("Bebop".to_owned()),
                    genres: Some(vec!["Noir".to_owned()]),
                    poster: Some("https://images.example/tvmaze-poster.jpg".to_owned()),
                    backdrop: Some("https://images.example/tvmaze-background.jpg".to_owned()),
                    source: Some("TVmaze 1121".to_owned()),
                    ..MetadataOverride::default()
                },
            )],
        };
        let store = akaru_store::Store::in_memory().unwrap();
        let write = store.write().unwrap();

        write.open(&OVERRIDES).unwrap().insert("p", &saved).unwrap();
        write.commit().unwrap();

        let read = store.read().unwrap();
        let loaded = read.open(&OVERRIDES).unwrap().get("p").unwrap();

        assert_eq!(loaded, Some(saved));
    }
}
