use akaru_store::{Record, StoreError, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileError, ProfileId, settings::BingeSettings};

const TODAY: TableSpec<&str, TodayLayout> = TableSpec::new("today_layout");
const PLAYBACK: TableSpec<&str, PlaybackPreferences> = TableSpec::new("playback_preferences");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaybackPreferences {
    pub auto_skip_intro: bool,
    pub auto_skip_recap: bool,
    pub auto_skip_credits: bool,
    pub auto_play_next: bool,
    pub force_opengl: bool,
}

impl Record for PlaybackPreferences {}

impl PlaybackPreferences {
    pub(crate) fn binge(self) -> BingeSettings {
        BingeSettings {
            auto_skip_intro: self.auto_skip_intro,
            auto_skip_recap: self.auto_skip_recap,
            auto_skip_credits: self.auto_skip_credits,
            auto_play_next: self.auto_play_next,
        }
    }

    fn apply(&mut self, binge: BingeSettings) {
        self.auto_skip_intro = binge.auto_skip_intro;
        self.auto_skip_recap = binge.auto_skip_recap;
        self.auto_skip_credits = binge.auto_skip_credits;
        self.auto_play_next = binge.auto_play_next;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum TodayRow {
    ContinueWatching,
    NextUp,
    RecentlyAdded,
    AiringNext,
}

impl TodayRow {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ContinueWatching => "Continue Watching",
            Self::NextUp => "Next Up",
            Self::RecentlyAdded => "Recently Added",
            Self::AiringNext => "Airing Next",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TodayItem {
    pub row: TodayRow,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TodayLayout {
    items: [TodayItem; 4],
}

impl Default for TodayLayout {
    fn default() -> Self {
        Self {
            items: [
                TodayRow::ContinueWatching,
                TodayRow::NextUp,
                TodayRow::RecentlyAdded,
                TodayRow::AiringNext,
            ]
            .map(|row| TodayItem { row, visible: true }),
        }
    }
}

impl Record for TodayLayout {}

impl TodayLayout {
    pub fn items(&self) -> &[TodayItem] {
        &self.items
    }

    pub fn move_row(&mut self, index: usize, destination: usize) {
        if index < self.items.len() && destination < self.items.len() {
            if index < destination {
                self.items[index..=destination].rotate_left(1);
            } else {
                self.items[destination..=index].rotate_right(1);
            }
        }
    }

    pub fn toggle(&mut self, index: usize) {
        if let Some(item) = self.items.get_mut(index) {
            item.visible = !item.visible;
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProfilePreferenceError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("the active profile changed")]
    ProfileChanged(ProfileId),
    #[error("profile preferences could not be stored")]
    Store(#[from] StoreError),
    #[error("the profile preference worker failed")]
    Worker(#[from] tokio::task::JoinError),
}

impl App {
    pub fn today_layout(&self) -> Result<TodayLayout, ProfilePreferenceError> {
        self.read_profile_preference(&TODAY)
    }

    pub async fn set_today_layout(
        &self,
        profile: ProfileId,
        layout: TodayLayout,
    ) -> Result<(), ProfilePreferenceError> {
        self.write_profile_preference(profile, TODAY, layout).await
    }

    pub fn playback_preferences(&self) -> Result<PlaybackPreferences, ProfilePreferenceError> {
        let mut preferences: PlaybackPreferences = self.read_profile_preference(&PLAYBACK)?;

        let player = self.settings()?.player;

        if let Some(binge) = player.binge {
            preferences.apply(binge);
        }

        preferences.force_opengl = player.force_opengl.unwrap_or(preferences.force_opengl);

        Ok(preferences)
    }

    pub async fn set_playback_preferences(
        &self,
        profile: ProfileId,
        preferences: PlaybackPreferences,
    ) -> Result<(), ProfilePreferenceError> {
        self.update_profile_settings(profile, move |mut settings| {
            settings.player.binge = Some(preferences.binge());
            settings.player.force_opengl = Some(preferences.force_opengl);
            settings
        })
        .await
        .map_err(|error| match error {
            ProfileError::InactiveProfile(profile) => {
                ProfilePreferenceError::ProfileChanged(profile)
            }
            other => other.into(),
        })?;

        Ok(())
    }

    pub(crate) fn read_profile_preference<T: Record + Default>(
        &self,
        table: &TableSpec<&'static str, T>,
    ) -> Result<T, ProfilePreferenceError> {
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;
        let read = self.scope.store().read()?;

        Ok(read
            .open_if_exists(table)?
            .map(|table| table.get(profile.id.as_str()))
            .transpose()?
            .flatten()
            .unwrap_or_default())
    }

    pub(crate) async fn write_profile_preference<T: Record + Send + 'static>(
        &self,
        expected: ProfileId,
        table: TableSpec<&'static str, T>,
        value: T,
    ) -> Result<(), ProfilePreferenceError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;

        if profile.id != expected {
            return Err(ProfilePreferenceError::ProfileChanged(expected));
        }

        let store = self.scope.store();

        tokio::task::spawn_blocking(move || {
            let write = store.write()?;

            write.open(&table)?.insert(profile.id.as_str(), &value)?;
            write.commit()
        })
        .await??;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{App, MemorySecretStore, PlaybackPreferences, StartConfig, TodayRow};

    #[tokio::test]
    async fn today_and_playback_preferences_persist_for_only_the_current_profile() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("today.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        let app = App::start(config.clone(), secrets.clone()).await.unwrap();
        let first = app.active_profile().unwrap();
        let second = app.create_profile("Guest".into(), None).await.unwrap();
        let mut layout = app.today_layout().unwrap();
        let preference = PlaybackPreferences {
            auto_play_next: true,
            force_opengl: true,
            ..Default::default()
        };

        layout.move_row(2, 0);
        layout.toggle(1);
        app.set_today_layout(first.id.clone(), layout.clone())
            .await
            .unwrap();
        app.set_playback_preferences(first.id.clone(), preference)
            .await
            .unwrap();
        app.switch_profile(second.id, None).await.unwrap();

        assert_eq!(app.today_layout().unwrap(), Default::default());
        assert_eq!(app.playback_preferences().unwrap(), Default::default());
        assert!(
            app.set_today_layout(first.id.clone(), layout.clone())
                .await
                .is_err()
        );

        app.switch_profile(first.id, None).await.unwrap();
        app.shutdown().await;
        drop(app);

        let app = App::start(config, secrets).await.unwrap();

        assert_eq!(app.today_layout().unwrap(), layout);
        assert_eq!(app.playback_preferences().unwrap(), preference);
        assert_eq!(layout.items()[0].row, TodayRow::RecentlyAdded);
        assert_eq!(layout.items()[1].row, TodayRow::ContinueWatching);
        assert!(!layout.items()[1].visible);
    }
}
