use akaru_downloads::{DownloadJob, seasons_agree};
use akaru_types::{EpisodeRef, TitleKey};

use crate::EpisodeCard;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedEpisode {
    pub server_item: Option<TitleKey>,
    pub season: Option<u32>,
    pub title: Option<TitleKey>,
    pub reference: Option<EpisodeRef>,
}

impl SavedEpisode {
    pub fn of(job: &DownloadJob) -> Self {
        let reading = job.metadata.media_kind.is_reading();

        Self {
            server_item: job.metadata.server_item(),
            season: job.metadata.server_season(),
            title: job.canonical_title.clone().filter(|_| !reading),
            reference: job.canonical_episode.clone(),
        }
    }

    pub fn matches(&self, title: &TitleKey, episode: &EpisodeCard) -> bool {
        self.is_a_server_item_of(episode)
            || self.belongs_to(title, episode)
                && self.is_numbered_like(episode)
                && seasons_agree(self.season, episode.season)
    }

    fn is_a_server_item_of(&self, episode: &EpisodeCard) -> bool {
        self.server_item
            .as_ref()
            .is_some_and(|saved| episode.server_items().any(|item| item == *saved))
    }

    fn belongs_to(&self, title: &TitleKey, episode: &EpisodeCard) -> bool {
        self.title
            .as_ref()
            .is_some_and(|saved| saved == title || *saved == episode.title_key)
    }

    fn is_numbered_like(&self, episode: &EpisodeCard) -> bool {
        self.reference.as_ref().unwrap_or(&EpisodeRef::Movie) == &episode.reference
    }
}

#[cfg(test)]
mod tests {
    use akaru_types::{AniListId, Availability, ServerId, ServerItemId};

    use super::*;

    fn server_key(item: &str) -> TitleKey {
        TitleKey::Server {
            server: ServerId::new("home"),
            item: ServerItemId::new(item),
        }
    }

    fn row(title: &TitleKey, season: Option<u32>, item: Option<&str>) -> EpisodeCard {
        EpisodeCard {
            title_key: title.clone(),
            reference: EpisodeRef::Main { number: 3 },
            season,
            title: String::new(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: item
                .map(|item| Availability::ServerItem {
                    server: ServerId::new("home"),
                    item: ServerItemId::new(item),
                    version: None,
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn a_saved_episode_belongs_to_its_own_season_only() {
        let show = server_key("show");
        let saved = SavedEpisode {
            server_item: Some(server_key("s2e3")),
            season: Some(2),
            title: Some(show.clone()),
            reference: Some(EpisodeRef::Main { number: 3 }),
        };

        assert!(saved.matches(&show, &row(&show, Some(2), Some("s2e3"))));
        assert!(!saved.matches(&show, &row(&show, Some(1), Some("s1e3"))));
        assert!(saved.matches(&show, &row(&show, Some(2), None)));
        assert!(saved.matches(&show, &row(&show, None, None)));
        assert!(!saved.matches(
            &server_key("other"),
            &row(&server_key("other"), Some(2), None)
        ));
    }

    #[test]
    fn a_copy_without_a_number_is_a_movie() {
        let title = TitleKey::AniList(AniListId::new(1));
        let saved = SavedEpisode {
            title: Some(title.clone()),
            ..Default::default()
        };
        let mut movie = row(&title, None, None);

        assert!(!saved.matches(&title, &movie));

        movie.reference = EpisodeRef::Movie;

        assert!(saved.matches(&title, &movie));
    }
}
