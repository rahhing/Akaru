use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileId, ProfilePreferenceError, context::ProfilePreference};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SmallWindowPreferences {
    pub opens_on_leaving: bool,
}

impl Default for SmallWindowPreferences {
    fn default() -> Self {
        Self {
            opens_on_leaving: true,
        }
    }
}

impl Record for SmallWindowPreferences {}

impl ProfilePreference for SmallWindowPreferences {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("small_window");
}

impl App {
    pub fn small_window_preferences(
        &self,
    ) -> Result<SmallWindowPreferences, ProfilePreferenceError> {
        self.preference()
    }

    pub async fn set_small_window_preferences(
        &self,
        profile: ProfileId,
        preferences: SmallWindowPreferences,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, preferences).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{MemorySecretStore, StartConfig};

    #[tokio::test]
    async fn the_small_window_opens_on_leaving_until_someone_turns_it_off() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("small-window.redb"),
            synthetic_catalog: false,
        };
        let app = App::start(config, Arc::new(MemorySecretStore::default()))
            .await
            .unwrap();
        let profile = app.active_profile().unwrap();

        assert!(app.small_window_preferences().unwrap().opens_on_leaving);

        let never = SmallWindowPreferences {
            opens_on_leaving: false,
        };

        app.set_small_window_preferences(profile.id, never)
            .await
            .unwrap();

        assert_eq!(app.small_window_preferences().unwrap(), never);
    }
}
