use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileId, ProfilePreferenceError, SearchConditions, context::ProfilePreference};

const RECENT: usize = 10;
const SAVED: usize = 20;
const SHORTEST: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SavedSearch {
    pub name: String,
    pub conditions: SearchConditions,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SearchMemory {
    pub recent: Vec<String>,
    pub saved: Vec<SavedSearch>,
}

impl Record for SearchMemory {
    const VERSION: u16 = 1;
}

impl ProfilePreference for SearchMemory {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("search_memory_v1");
}

impl SearchMemory {
    pub fn remember(&mut self, query: &str) -> bool {
        let query = query.trim();

        if query.chars().count() < SHORTEST || self.recent.first().is_some_and(|last| last == query)
        {
            return false;
        }

        let same = query.to_lowercase();

        self.recent.retain(|other| other.to_lowercase() != same);
        self.recent.insert(0, query.to_owned());
        self.recent.truncate(RECENT);
        true
    }

    pub fn forget(&mut self, query: &str) {
        self.recent.retain(|other| other != query);
    }

    pub fn save(&mut self, name: &str, conditions: SearchConditions) -> bool {
        let name = name.trim();

        if name.is_empty() {
            return false;
        }

        self.saved.retain(|other| other.name != name);
        self.saved.insert(
            0,
            SavedSearch {
                name: name.to_owned(),
                conditions,
            },
        );
        self.saved.truncate(SAVED);
        true
    }

    pub fn discard(&mut self, name: &str) {
        self.saved.retain(|other| other.name != name);
    }
}

impl App {
    pub fn search_memory(&self) -> Result<SearchMemory, ProfilePreferenceError> {
        self.preference()
    }

    pub async fn set_search_memory(
        &self,
        profile: ProfileId,
        value: SearchMemory,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, value).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{MemorySecretStore, SearchArea, StartConfig};

    #[test]
    fn recent_searches_are_unique_newest_first_and_at_most_ten() {
        let mut memory = SearchMemory::default();

        for number in 0..14 {
            assert!(memory.remember(&format!("search {number}")));
        }

        assert_eq!(memory.recent.len(), 10);
        assert_eq!(memory.recent[0], "search 13");
        assert_eq!(memory.recent[9], "search 4");

        assert!(memory.remember("  SEARCH 7 "));
        assert_eq!(memory.recent[0], "SEARCH 7");
        assert_eq!(memory.recent.len(), 10);

        assert!(!memory.remember("SEARCH 7"));
        assert!(!memory.remember(" a "));

        memory.forget("search 13");

        assert_eq!(memory.recent.len(), 9);
        assert!(!memory.recent.contains(&"search 13".to_owned()));
    }

    #[test]
    fn saving_under_a_used_name_replaces_that_search() {
        let mut memory = SearchMemory::default();
        let films = SearchConditions {
            area: SearchArea::Films,
            ..Default::default()
        };

        for number in 0..22 {
            assert!(memory.save(&format!("Saved {number}"), SearchConditions::default()));
        }

        assert_eq!(memory.saved.len(), 20);
        assert!(memory.save("Saved 10", films.clone()));
        assert_eq!(memory.saved.len(), 20);
        assert_eq!(memory.saved[0].conditions, films);
        assert!(!memory.save("  ", films));

        memory.discard("Saved 10");

        assert_eq!(memory.saved.len(), 19);
    }

    #[tokio::test]
    async fn searches_survive_a_restart_and_stay_with_their_profile() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("search.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        let app = App::start(config.clone(), secrets.clone()).await.unwrap();

        let first = app.active_profile().unwrap().id;
        let guest = app.create_profile("Guest".into(), None).await.unwrap();
        let mut memory = SearchMemory::default();

        memory.remember("Orbit of Ash");
        memory.save("Films", SearchConditions::default());
        app.set_search_memory(first.clone(), memory.clone())
            .await
            .unwrap();
        app.switch_profile(guest.id, None).await.unwrap();

        assert_eq!(app.search_memory().unwrap(), SearchMemory::default());

        app.switch_profile(first, None).await.unwrap();
        app.shutdown().await;
        drop(app);

        let app = App::start(config, secrets).await.unwrap();

        assert_eq!(app.search_memory().unwrap(), memory);

        app.shutdown().await;
    }
}
