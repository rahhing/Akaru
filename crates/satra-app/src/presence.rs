use satra_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileId, ProfilePreferenceError};

const PRESENCE: TableSpec<&str, PresencePreferences> = TableSpec::new("presence_preferences");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PresencePreferences {
    pub discord: bool,
}

impl Record for PresencePreferences {}

impl App {
    pub fn presence_preferences(&self) -> Result<PresencePreferences, ProfilePreferenceError> {
        self.read_profile_preference(&PRESENCE)
    }

    pub async fn set_presence_preferences(
        &self,
        profile: ProfileId,
        preferences: PresencePreferences,
    ) -> Result<(), ProfilePreferenceError> {
        self.write_profile_preference(profile, PRESENCE, preferences)
            .await
    }
}
