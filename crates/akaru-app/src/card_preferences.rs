use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{AniListId, App, ProfileId, ProfilePreferenceError, TitleKey};

// Profile-local, not an AniList edit. Never persist Slint registry or row IDs.
const CARDS: TableSpec<&str, CardPreferences> = TableSpec::new("card_preferences_v1");

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SavedCardKey {
    Title(TitleKey),
    Manga(AniListId),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardPreferences {
    pub saved: Vec<(SavedCardKey, String)>,
    pub hidden: BTreeSet<SavedCardKey>,
}

impl Record for CardPreferences {}

impl App {
    pub fn card_preferences(&self) -> Result<CardPreferences, ProfilePreferenceError> {
        self.read_profile_preference(&CARDS)
    }

    pub async fn set_card_preferences(
        &self,
        profile: ProfileId,
        value: CardPreferences,
    ) -> Result<(), ProfilePreferenceError> {
        self.write_profile_preference(profile, CARDS, value).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemorySecretStore, StartConfig};
    use std::sync::Arc;

    #[tokio::test]
    async fn saved_and_hidden_cards_survive_restart_without_crossing_profiles() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("cards.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());
        let app = App::start(config.clone(), secrets.clone()).await.unwrap();
        let first = app.active_profile().unwrap().id;
        let guest = app.create_profile("Guest".into(), None).await.unwrap();
        let mut cards = CardPreferences::default();
        cards.saved.push((
            SavedCardKey::Title(TitleKey::AniList(AniListId::new(72))),
            "Same".into(),
        ));
        cards.hidden.insert(SavedCardKey::Manga(AniListId::new(72)));
        app.set_card_preferences(first.clone(), cards.clone())
            .await
            .unwrap();
        app.switch_profile(guest.id, None).await.unwrap();
        assert_eq!(app.card_preferences().unwrap(), CardPreferences::default());
        assert!(
            app.set_card_preferences(first.clone(), cards.clone())
                .await
                .is_err()
        );
        app.switch_profile(first, None).await.unwrap();
        app.shutdown().await;
        drop(app);
        let app = App::start(config, secrets).await.unwrap();
        assert_eq!(app.card_preferences().unwrap(), cards);
        app.shutdown().await;
    }
}
