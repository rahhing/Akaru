//! Episode layout, source labels, and progress projections for the title page.

use akaru_app::{
    App, Availability, Card, CopyLocation, CustomItemId, DownloadJob, DownloadState, EpisodeCard,
    EpisodeRef, ExtensionId, TitleKey,
};
use slint::SharedString;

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
    // A series or AniList cour can be complete while this particular server
    // episode (especially in a later season) is still unwatched.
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

pub(super) fn episode_download_state(
    app: &App,
    jobs: &[DownloadJob],
    card_key: &TitleKey,
    episode: &EpisodeCard,
) -> (bool, f32, SharedString) {
    if app.local_copy(card_key, Some(&episode.reference)).is_some()
        || app
            .local_copy(&episode.title_key, Some(&episode.reference))
            .is_some()
    {
        return (true, 1.0, SharedString::new());
    }

    let matched = jobs.iter().find(|job| {
        let canonical = (job.canonical_title.as_ref() == Some(card_key)
            || job.canonical_title.as_ref() == Some(&episode.title_key))
            && job.canonical_episode.as_ref() == Some(&episode.reference);
        let server_match = episode.availability.iter().any(|avail| match avail {
            Availability::ServerItem { server, item, .. } => {
                job.metadata.server_id.as_ref() == Some(server)
                    && job.metadata.server_item_id.as_ref() == Some(item)
            }
            _ => false,
        });

        canonical || server_match
    });

    match matched {
        Some(job) => match &job.state {
            DownloadState::Completed => (true, 1.0, SharedString::new()),
            DownloadState::Running => {
                let progress = job.progress.fraction();
                let pct = (progress * 100.0).round() as u32;

                (false, progress, format!("{pct}%").into())
            }
            DownloadState::Queued | DownloadState::Waiting { .. } => {
                (false, job.progress.fraction(), "Queued".into())
            }
            DownloadState::Paused => (false, job.progress.fraction(), "Paused".into()),
            DownloadState::Failed { .. } => (false, job.progress.fraction(), "Failed".into()),
        },
        None => (false, 0.0, SharedString::new()),
    }
}
