use akaru_core::DomainEvent;
use akaru_store::{Record, StoreError, TableSpec};

use crate::{App, ProfileError, ProfileId};

#[derive(Debug, thiserror::Error)]
pub enum ProfilePreferenceError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("the profile changed. Try again")]
    ProfileChanged(ProfileId),
    #[error("couldn’t save your settings. Try again")]
    Store(#[from] StoreError),
    #[error("couldn’t save your settings. Try again")]
    Worker(#[from] tokio::task::JoinError),
}

pub(crate) trait ProfilePreference: Record + Default + Send + 'static {
    const TABLE: TableSpec<&'static str, Self>;
}

impl App {
    pub(crate) fn preference<P: ProfilePreference>(&self) -> Result<P, ProfilePreferenceError> {
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;

        Ok(self
            .scope
            .store()
            .load(&P::TABLE, profile.id.as_str())?
            .unwrap_or_default())
    }

    pub(crate) async fn set_preference<P: ProfilePreference>(
        &self,
        expected: ProfileId,
        value: P,
    ) -> Result<(), ProfilePreferenceError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;

        if profile.id != expected {
            return Err(ProfilePreferenceError::ProfileChanged(expected));
        }

        let store = self.scope.store();
        let owner = expected.clone();

        tokio::task::spawn_blocking(move || store.save(&P::TABLE, owner.as_str(), &value))
            .await??;
        self.scope
            .emit(DomainEvent::SettingsChanged { profile: expected });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::ProfilePreference;
    use crate::{
        BookSettings, CalendarPreferences, CardPreferences, EpisodeReminders, HomePageLayout,
        MangaReaderSettings, PlaybackPreferences, PresencePreferences, PrivateMedia, SearchMemory,
        SmallWindowPreferences, TodayLayout, TtsSettings, autodl::Settings, link::LinkPreferences,
    };

    fn table<P: ProfilePreference>() -> &'static str {
        P::TABLE.name()
    }

    #[test]
    fn preference_tables_keep_their_stored_names() {
        assert_eq!(table::<BookSettings>(), "book_reader_settings");
        assert_eq!(table::<CalendarPreferences>(), "calendar_preferences");
        assert_eq!(table::<CardPreferences>(), "card_preferences_v1");
        assert_eq!(table::<EpisodeReminders>(), "episode_reminders");
        assert_eq!(table::<HomePageLayout>(), "home_page_layout");
        assert_eq!(table::<LinkPreferences>(), "link_preferences");
        assert_eq!(table::<MangaReaderSettings>(), "manga_reader_settings");
        assert_eq!(table::<PlaybackPreferences>(), "playback_preferences");
        assert_eq!(table::<PresencePreferences>(), "presence_preferences");
        assert_eq!(table::<PrivateMedia>(), "discord_private_media");
        assert_eq!(table::<SearchMemory>(), "search_memory_v1");
        assert_eq!(table::<Settings>(), "autodl.settings");
        assert_eq!(table::<SmallWindowPreferences>(), "small_window");
        assert_eq!(table::<TodayLayout>(), "today_layout");
        assert_eq!(table::<TtsSettings>(), "tts_settings");
    }
}
