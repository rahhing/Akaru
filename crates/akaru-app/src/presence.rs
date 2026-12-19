use std::collections::BTreeSet;

use akaru_store::{Record, RecordError, TableSpec};
use serde::{Deserialize, Serialize};

use crate::{
    App, EpisodeRef, MangaMatch, PlaybackSession, ProfileId, ProfilePreferenceError, TitleKey,
    shader_preferences::title_scope,
};

const PRESENCE: TableSpec<&str, PresencePreferences> = TableSpec::new("presence_preferences");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PresencePreferences {
    pub discord: bool,
    pub reading: bool,
    pub cover_art: bool,
}

impl Default for PresencePreferences {
    fn default() -> Self {
        Self {
            discord: false,
            reading: true,
            cover_art: true,
        }
    }
}

#[derive(Deserialize)]
struct PresencePreferencesV1 {
    discord: bool,
}

#[derive(Deserialize)]
struct PresencePreferencesV2 {
    discord: bool,
    reading: bool,
}

impl Record for PresencePreferences {
    const VERSION: u16 = 3;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        match version {
            1 => {
                let old: PresencePreferencesV1 = RecordError::decode(payload)?;

                Ok(Self {
                    discord: old.discord,
                    ..Self::default()
                })
            }
            2 => {
                let old: PresencePreferencesV2 = RecordError::decode(payload)?;

                Ok(Self {
                    discord: old.discord,
                    reading: old.reading,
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

const PRIVATE_MEDIA: TableSpec<&str, PrivateMedia> = TableSpec::new("discord_private_media");

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
enum MediaKey {
    Video(String),
    Reading(u32),
    Manga(String, String),
    Novel(String, String),
    Book(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PresenceMedia(BTreeSet<MediaKey>);

impl Record for PresenceMedia {}

impl PresenceMedia {
    pub fn reading(id: u32) -> Self {
        Self(BTreeSet::from([MediaKey::Reading(id)]))
    }

    pub fn manga(id: u32, matched: Option<&MangaMatch>) -> Self {
        let mut media = Self::reading(id);

        if let Some(matched) = matched {
            media.0.insert(MediaKey::Manga(
                matched.provider.clone(),
                matched.title.clone(),
            ));
        }
        media
    }

    pub fn novel(provider: &str, work: &str, ids: impl IntoIterator<Item = u32>) -> Self {
        let mut media = Self(BTreeSet::from([MediaKey::Novel(
            provider.into(),
            work.into(),
        )]));

        media.0.extend(ids.into_iter().map(MediaKey::Reading));
        media
    }

    pub fn add_book(&mut self, key: &str, anilist: Option<u32>) {
        self.0.insert(MediaKey::Book(key.into()));
        self.0.extend(anilist.map(MediaKey::Reading));
    }

    pub fn include(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    pub(crate) fn video((primary, aliases): (String, Vec<String>)) -> Self {
        Self(
            std::iter::once(primary)
                .chain(aliases)
                .map(MediaKey::Video)
                .collect(),
        )
    }

    fn overlaps(&self, other: &Self) -> bool {
        !self.0.is_disjoint(&other.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PrivateMedia(Vec<PresenceMedia>);

impl Record for PrivateMedia {
    const VERSION: u16 = 1;
}

impl PrivateMedia {
    pub fn contains(&self, media: &PresenceMedia) -> bool {
        self.0.iter().any(|entry| entry.overlaps(media))
    }

    pub fn toggle(&mut self, media: &PresenceMedia) {
        if self.contains(media) {
            self.0.retain(|entry| !entry.overlaps(media));
        } else if !media.0.is_empty() {
            self.0.push(media.clone());
        }
    }
}

impl App {
    pub fn private_media(&self) -> Result<PrivateMedia, ProfilePreferenceError> {
        self.read_profile_preference(&PRIVATE_MEDIA)
    }

    pub async fn set_private_media(
        &self,
        profile: ProfileId,
        media: PrivateMedia,
    ) -> Result<(), ProfilePreferenceError> {
        self.write_profile_preference(profile, PRIVATE_MEDIA, media)
            .await
    }

    pub fn title_presence(
        &self,
        title: &TitleKey,
        reference: Option<&EpisodeRef>,
    ) -> PresenceMedia {
        PresenceMedia::video(self.title_scopes(title, reference))
    }

    pub fn server_presence(&self, session: &PlaybackSession) -> PresenceMedia {
        if session.is_audio() {
            return PresenceMedia::default();
        }

        let location = session.episode_location();
        let key = match (session.key(), &location.series) {
            (TitleKey::Server { server, .. }, Some(series)) => TitleKey::Server {
                server: server.clone(),
                item: series.clone(),
            },
            (key, _) => key.clone(),
        };
        let identity = session.tracking().map(|tracking| tracking.identity());
        let mut media = match identity {
            Some(identity) => self.title_presence(&identity.title, Some(&identity.episode)),
            None => self.title_presence(&key, None),
        };

        media.0.insert(MediaKey::Video(title_scope(&key)));
        media.0.insert(MediaKey::Video(title_scope(session.key())));
        if let Some(id) = identity.and_then(|identity| identity.anilist) {
            media
                .0
                .insert(MediaKey::Video(title_scope(&TitleKey::AniList(id))));
        }
        media
    }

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
    use std::sync::Arc;

    use akaru_store::Record;

    use super::{PresenceMedia, PresencePreferences, PrivateMedia};
    use crate::{
        AniListId, App, BookFormat, BookItem, BookSource, MangaMatch, MemorySecretStore,
        ProfilePreferenceError, StartConfig,
    };

    #[test]
    fn reading_keys_distinguish_providers_and_share_links_and_saved_books() {
        let mut private = PrivateMedia::default();
        let matched = MangaMatch {
            provider: "reader".into(),
            title: "work".into(),
        };
        let manga = PresenceMedia::manga(5, Some(&matched));
        let novel = PresenceMedia::novel("reader", "work", [7, 8]);
        let mut book = PresenceMedia::default();

        book.add_book("chapter", Some(8));
        private.toggle(&manga);
        private.toggle(&novel);

        assert!(private.contains(&PresenceMedia::manga(9, Some(&matched))));
        assert!(private.contains(&PresenceMedia::reading(5)));
        assert!(private.contains(&PresenceMedia::novel("reader", "work", [])));
        assert!(!private.contains(&PresenceMedia::novel("another", "work", [])));
        assert!(private.contains(&book));

        private.toggle(&PresenceMedia::reading(7));

        assert!(!private.contains(&novel));
        assert!(private.contains(&manga));
    }

    #[tokio::test]
    async fn anilist_editions_and_downloaded_chapters_keep_their_work_identity() {
        let app = App::synthetic().unwrap();
        let profile = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(profile.id, None).await.unwrap();

        let reading = app.reading_profile().unwrap();
        let mut private = PrivateMedia::default();
        let chapter = BookItem {
            key: "chapter".into(),
            title: "Chapter one".into(),
            detail: "Offline".into(),
            format: BookFormat::Epub,
            source: BookSource::Saved("chapter".into()),
            target: None,
        };

        reading
            .remember_novel_edition("provider", "work", AniListId::new(7))
            .unwrap();

        let edition = reading.novel_presence("provider", "work").unwrap();

        reading.remember_book_work(&chapter.key, &edition).unwrap();
        private.toggle(&PresenceMedia::reading(7));

        assert!(private.contains(&reading.book_presence(&chapter).unwrap()));
        assert!(!private.contains(&reading.novel_presence("other", "work").unwrap()));
    }

    #[tokio::test]
    async fn privacy_survives_restart_and_rejects_stale_profile_writes() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("presence.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        let app = App::start(config.clone(), secrets.clone()).await.unwrap();
        let first = app.active_profile().unwrap();
        let second = app.create_profile("Guest".into(), None).await.unwrap();
        let mut private = app.private_media().unwrap();
        let media = PresenceMedia::novel("source", "work", [4]);

        private.toggle(&media);
        app.set_private_media(first.id.clone(), private.clone())
            .await
            .unwrap();
        app.switch_profile(second.id, None).await.unwrap();

        assert_eq!(app.private_media().unwrap(), PrivateMedia::default());
        assert!(matches!(
            app.set_private_media(first.id.clone(), private.clone())
                .await,
            Err(ProfilePreferenceError::ProfileChanged(_))
        ));

        app.switch_profile(first.id, None).await.unwrap();
        app.shutdown().await;
        drop(app);

        let app = App::start(config, secrets).await.unwrap();

        assert_eq!(app.private_media().unwrap(), private);
        assert!(
            app.private_media()
                .unwrap()
                .contains(&PresenceMedia::reading(4))
        );
    }

    #[test]
    fn version_one_keeps_discord_and_shares_reading() {
        let payload = postcard::to_allocvec(&true).unwrap();

        assert_eq!(
            PresencePreferences::upgrade(1, &payload).unwrap(),
            PresencePreferences {
                discord: true,
                reading: true,
                cover_art: true,
            }
        );
    }

    #[test]
    fn version_two_preserves_reading_privacy_and_enables_covers() {
        let payload = postcard::to_allocvec(&(true, false)).unwrap();
        let upgraded = PresencePreferences::upgrade(2, &payload).unwrap();

        assert!(upgraded.discord);
        assert!(!upgraded.reading);
        assert!(upgraded.cover_art);
    }

    #[tokio::test]
    async fn cover_art_is_on_by_default_and_saved_per_profile() {
        let app = App::synthetic().unwrap();
        let profile = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(profile.id.clone(), None).await.unwrap();

        let mut settings = app.presence_preferences().unwrap();

        assert!(settings.cover_art);
        assert!(!settings.discord);

        settings.cover_art = false;
        app.set_presence_preferences(profile.id, settings)
            .await
            .unwrap();

        assert_eq!(app.presence_preferences().unwrap(), settings);
    }
}
