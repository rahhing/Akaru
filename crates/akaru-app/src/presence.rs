use akaru_store::{Record, RecordError, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileId, ProfilePreferenceError};

const PRESENCE: TableSpec<&str, PresencePreferences> = TableSpec::new("presence_preferences");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PresencePreferences {
    pub discord: bool,
    pub reading: bool,
}

impl Default for PresencePreferences {
    fn default() -> Self {
        Self {
            discord: false,
            reading: true,
        }
    }
}

#[derive(Deserialize)]
struct PresencePreferencesV1 {
    discord: bool,
}

impl Record for PresencePreferences {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        match version {
            1 => {
                let old: PresencePreferencesV1 = RecordError::decode(payload)?;

                Ok(Self {
                    discord: old.discord,
                    ..Self::default()
                })
            }
            found => Err(RecordError::UnsupportedVersion {
                found,
                current: Self::VERSION,
            }),
        }
    }
}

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

#[cfg(test)]
mod tests {
    use akaru_store::Record;

    use super::PresencePreferences;

    #[test]
    fn version_one_keeps_discord_and_shares_reading() {
        let payload = postcard::to_allocvec(&true).unwrap();

        assert_eq!(
            PresencePreferences::upgrade(1, &payload).unwrap(),
            PresencePreferences {
                discord: true,
                reading: true,
            }
        );
    }
}
