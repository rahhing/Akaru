use std::sync::Arc;

use akaru_servers::{Item, MediaKind, ServerSession};
use akaru_types::IdLinks;

use crate::{
    ArtworkSet, Availability, Card, EpisodeCard, EpisodeRef, MediaError, Progress, SeriesEpisode,
    TitleKey, TitleKind, catalog::apply_server_watch, catalog_graph::merge_links,
    context::media_time, media::MediaProfile,
};

impl MediaProfile {
    pub(crate) fn ensure_current(&self, session: &Arc<ServerSession>) -> Result<(), MediaError> {
        if self
            .session(&session.id)
            .is_ok_and(|current| Arc::ptr_eq(&current, session))
        {
            return Ok(());
        }

        Err(MediaError::ConnectionChanged)
    }

    pub(crate) fn cached_card(&self, key: &TitleKey) -> Option<Card> {
        let items = self.items.read();
        let mut card = item_card(items.get(key)?);

        apply_server_watch(&self.profile, &mut card);

        Some(card)
    }

    pub(super) fn enrich_episode_parent(&self, item: &mut Item) {
        if item.kind != MediaKind::Episode {
            return;
        }

        let items = self.items.read();
        if let Some(cached) = items
            .get(&item.key)
            .filter(|cached| cached.kind == MediaKind::Episode)
        {
            item.series = item.series.take().or_else(|| cached.series.clone());
            item.parent = item.parent.take().or_else(|| cached.parent.clone());
            item.series_title = item
                .series_title
                .take()
                .or_else(|| cached.series_title.clone());
        }
    }

    fn keep_links(&self, item: &mut Item) {
        if names_a_catalog(&item.ids) {
            return;
        }

        let items = self.items.read();

        if let Some(known) = items
            .get(&item.key)
            .filter(|known| known.kind == item.kind && may_be_one_show(&known.ids, &item.ids))
        {
            merge_links(&mut item.ids, &known.ids);
        }
    }

    pub(crate) fn remember(&self, mut item: Item) -> Card {
        self.enrich_episode_parent(&mut item);
        self.keep_links(&mut item);

        let mut card = item_card(&item);

        apply_server_watch(&self.profile, &mut card);
        self.items.write().insert(item.key.clone(), item);

        card
    }

    pub(super) fn remember_episode(
        &self,
        mut item: Item,
        title: &TitleKey,
        container: MediaKind,
    ) -> EpisodeCard {
        if let TitleKey::Server {
            item: container_id, ..
        } = title
        {
            if container == MediaKind::Series && item.series.is_none() {
                item.series = Some(container_id.clone());
            } else if container == MediaKind::Season && item.parent.is_none() {
                item.parent = Some(container_id.clone());
            }
        }

        let card = EpisodeCard {
            title_key: title.clone(),
            reference: episode_ref(&item),
            season: item.season,
            title: item.title.clone(),
            overview: item.overview.clone().unwrap_or_default(),
            thumbnail: item.artwork.poster.clone(),
            duration: item.duration.map(media_time),
            availability: availability(&item),
        };

        self.remember(item);

        card
    }
}

fn names_a_catalog(links: &IdLinks) -> bool {
    links.anilist.is_some()
        || links.mal.is_some()
        || links.anidb.is_some()
        || links.tvdb.is_some()
        || links.tmdb.is_some()
        || links.imdb.is_some()
}

fn may_be_one_show(known: &IdLinks, next: &IdLinks) -> bool {
    match (&known.plex_show_key, &next.plex_show_key) {
        (Some(known), Some(next)) => known == next,
        _ => true,
    }
}

fn availability(item: &Item) -> Vec<Availability> {
    if matches!(item.kind, MediaKind::Movie | MediaKind::Episode)
        && let TitleKey::Server { server, item } = &item.key
    {
        return vec![Availability::ServerItem {
            server: server.clone(),
            item: item.clone(),
            version: None,
        }];
    }

    Vec::new()
}

fn episode_ref(item: &Item) -> EpisodeRef {
    if item.kind == MediaKind::Movie {
        return EpisodeRef::Movie;
    }

    item.episode.map_or_else(
        || EpisodeRef::Special {
            code: crate::SpecialCode::new(item.id.to_string()),
        },
        |number| EpisodeRef::Main { number },
    )
}

pub(super) fn item_title_kind(item: &Item) -> TitleKind {
    if item.kind == MediaKind::Movie {
        TitleKind::Movie
    } else {
        TitleKind::Show
    }
}

pub(super) fn item_card(item: &Item) -> Card {
    let progress = item
        .duration
        .filter(|duration| !duration.is_zero() && !item.progress.is_zero())
        .map(|duration| Progress {
            episode: episode_ref(item),
            position: media_time(item.progress.min(duration)),
            duration: media_time(duration),
        });
    let artwork = ArtworkSet {
        poster: item.artwork.poster.clone(),
        backdrop: item.artwork.backdrop.clone(),
        logo: item.artwork.logo.clone(),
    };

    Card {
        key: item.key.clone(),
        title: item.title.clone(),
        kind: item_title_kind(item),
        year: item
            .year
            .and_then(|year| year.try_into().ok())
            .unwrap_or_default(),
        score: None,
        artwork,
        genres: item.genres.clone(),
        episode_count: 0,
        watched: item.played,
        progress,
        playable_sources: availability(item),
        server_copy: Some(item.key.clone()),
        episode: (item.kind == MediaKind::Episode).then(|| SeriesEpisode {
            series: item.series_title.clone(),
            season: item.season,
            number: item.episode,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_show_that_was_matched_anew_does_not_inherit_old_ids() {
        let links = |key: Option<&str>| IdLinks {
            plex_show_key: key.map(str::to_owned),
            ..IdLinks::default()
        };

        assert!(may_be_one_show(&links(Some("a")), &links(Some("a"))));
        assert!(may_be_one_show(&links(Some("a")), &links(None)));
        assert!(!may_be_one_show(&links(Some("a")), &links(Some("b"))));
    }
}
