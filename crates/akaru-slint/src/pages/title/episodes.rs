use akaru_app::{
    App, Availability, Card, CopyLocation, CustomItemId, EpisodeCard, EpisodeRef, ExtensionId,
    TitleKey,
};
use slint::{ModelRc, SharedString, VecModel};

use crate::EpisodeRow;

pub fn episode_columns(width: f32) -> usize {
    if width >= 1840.0 {
        4
    } else if width >= 1440.0 {
        3
    } else if width >= 960.0 {
        2
    } else {
        1
    }
}

pub(super) fn is_watched(card: &Card, episode: &EpisodeRef) -> bool {
    if card.watched {
        return true;
    }

    match (
        card.progress.as_ref().map(|progress| &progress.episode),
        episode,
    ) {
        (Some(EpisodeRef::Main { number: current }), EpisodeRef::Main { number }) => {
            number < current
        }
        _ => false,
    }
}

pub(super) fn watched_episode(app: &App, card: &Card, episode: &EpisodeCard) -> bool {
    server_episode_key(episode)
        .as_ref()
        .and_then(|key| app.server_item_watched(key))
        .unwrap_or_else(|| is_watched(card, &episode.reference))
}

fn server_episode_key(episode: &EpisodeCard) -> Option<TitleKey> {
    episode.availability.iter().find_map(|source| match source {
        Availability::ServerItem { server, item, .. } => Some(TitleKey::Server {
            server: server.clone(),
            item: item.clone(),
        }),
        _ => None,
    })
}

pub(super) fn episode_key(cards: &crate::cards::Cards, episode: &EpisodeCard) -> i32 {
    let key = server_episode_key(episode).unwrap_or_else(|| TitleKey::Custom {
        source: ExtensionId::new("akaru-episode"),
        item: CustomItemId::new(format!("{:?}:{:?}", episode.title_key, episode.reference)),
    });

    cards.id(&key)
}

pub(super) fn place_label(location: CopyLocation) -> &'static str {
    match location {
        CopyLocation::Local => "This device",
        CopyLocation::Lan => "Local network",
        CopyLocation::Remote => "Remote",
    }
}

pub(super) fn set_copies(row: &mut EpisodeRow, app: &App, episode: &EpisodeCard) {
    let copies = app.episode_copies(episode);

    row.file = copies
        .iter()
        .find(|copy| copy.location == CopyLocation::Local)
        .map_or_else(SharedString::default, |copy| copy.quality.as_str().into());
    row.sources = ModelRc::new(VecModel::from(
        copies
            .into_iter()
            .map(|copy| SharedString::from(copy.name))
            .collect::<Vec<_>>(),
    ));
}
