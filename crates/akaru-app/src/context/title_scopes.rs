use std::collections::BTreeSet;

use akaru_ids::Index;
use akaru_servers::{Item, MediaKind};
use akaru_types::{EpisodeRef, IdLinks, TitleKey, TmdbKind};

use crate::{
    App, TitleKind,
    catalog_graph::{cached_roots, identity},
};

impl App {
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
