use std::{
    collections::{HashMap, HashSet},
    ops::Bound,
    sync::Arc,
};

use akaru_secrets::{SecretError, SecretId, SecretStore, SecretValue};
use akaru_store::{Record, RecordError, Store, StoreError, TableSpec};
use akaru_types::{ProfileId, Timestamp, TitleKey};
use argon2::{
    Argon2,
    password_hash::{Error as PasswordError, PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::{sync::broadcast, task::JoinError};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    DomainEvent, EventBus, ProfileSettings, ScopeClosed, ScopeTasks, SettingsError, ViewScope,
};

pub(crate) const PROFILES: TableSpec<&str, ProfileRecord> = TableSpec::new("profiles");
pub(crate) const SETTINGS: TableSpec<&str, ProfileSettings> = TableSpec::new("settings");
const WATCHED: TableSpec<(&str, &[u8]), WatchedRecord> = TableSpec::new("watch_state");
const AVATARS: TableSpec<&str, AvatarRecord> = TableSpec::new("profile_avatars");
pub const MAX_AVATAR_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: ProfileId,
    pub display_name: String,
    pub plex_home_user_uuid: Option<String>,
    pub created_at: Timestamp,
    pub pin_required: bool,
    pub avatar: Option<Timestamp>,
    pub last_used_at: Option<Timestamp>,
    pub set_up: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileDetails {
    pub avatar_thumb_url: Option<String>,
    pub sort_order: i32,
    pub last_used_at: Option<Timestamp>,
    pub kind: ProfileKind,
    pub avatar: Option<Timestamp>,
    pub set_up_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum ProfileKind {
    #[default]
    Local,
    PlexHome {
        parent_connection_id: Option<String>,
        restricted: bool,
        admin: bool,
        protected: bool,
    },
}

#[derive(PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct ProfileRecord {
    pub(crate) id: ProfileId,
    pub(crate) display_name: String,
    pub(crate) plex_home_user_uuid: Option<String>,
    pub(crate) created_at: Timestamp,
    pub(crate) pin: Option<SecretId>,
    pub(crate) details: ProfileDetails,
}

#[derive(Deserialize)]
struct ProfileRecordV1 {
    id: ProfileId,
    display_name: String,
    plex_home_user_uuid: Option<String>,
    created_at: Timestamp,
    pin: Option<SecretId>,
}

#[derive(Deserialize)]
struct ProfileRecordV2 {
    id: ProfileId,
    display_name: String,
    plex_home_user_uuid: Option<String>,
    created_at: Timestamp,
    pin: Option<SecretId>,
    details: ProfileDetailsV2,
}

#[derive(Deserialize)]
struct ProfileDetailsV2 {
    avatar_thumb_url: Option<String>,
    sort_order: i32,
    last_used_at: Option<Timestamp>,
    kind: ProfileKind,
}

impl Record for ProfileRecord {
    const VERSION: u16 = 3;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        match version {
            1 => Self::from_v1(payload),
            2 => Self::from_v2(payload),
            found => Err(RecordError::UnsupportedVersion {
                found,
                current: Self::VERSION,
            }),
        }
    }
}

impl ProfileRecord {
    fn from_v2(payload: &[u8]) -> Result<Self, RecordError> {
        let previous = RecordError::decode::<ProfileRecordV2>(payload)?;

        Ok(Self {
            id: previous.id,
            display_name: previous.display_name,
            plex_home_user_uuid: previous.plex_home_user_uuid,
            created_at: previous.created_at,
            pin: previous.pin,
            details: ProfileDetails {
                avatar_thumb_url: previous.details.avatar_thumb_url,
                sort_order: previous.details.sort_order,
                last_used_at: previous.details.last_used_at,
                kind: previous.details.kind,
                avatar: None,
                set_up_at: None,
            },
        })
    }

    fn from_v1(payload: &[u8]) -> Result<Self, RecordError> {
        let previous = RecordError::decode::<ProfileRecordV1>(payload)?;
        let kind = if previous.plex_home_user_uuid.is_some() {
            ProfileKind::PlexHome {
                parent_connection_id: None,
                restricted: false,
                admin: false,
                protected: false,
            }
        } else {
            ProfileKind::Local
        };

        Ok(Self {
            id: previous.id,
            display_name: previous.display_name,
            plex_home_user_uuid: previous.plex_home_user_uuid,
            created_at: previous.created_at,
            pin: previous.pin,
            details: ProfileDetails {
                kind,
                ..ProfileDetails::default()
            },
        })
    }

    pub(crate) fn summary(&self) -> Profile {
        Profile {
            id: self.id.clone(),
            display_name: self.display_name.clone(),
            plex_home_user_uuid: self.plex_home_user_uuid.clone(),
            created_at: self.created_at,
            pin_required: self.pin.is_some(),
            avatar: self.details.avatar,
            last_used_at: self.details.last_used_at,
            set_up: self.details.set_up_at.is_some(),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct WatchedRecord(TitleKey);

impl Record for WatchedRecord {}

#[derive(Deserialize, Serialize)]
struct AvatarRecord(Vec<u8>);

impl Record for AvatarRecord {}

pub struct ProfilePin(Zeroizing<String>);

impl ProfilePin {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    fn digits(&self) -> Result<&[u8], ProfileError> {
        let bytes = self.0.as_bytes();

        if bytes.len() != 4 || !bytes.iter().all(u8::is_ascii_digit) {
            return Err(ProfileError::PinFormat);
        }

        Ok(bytes)
    }
}

fn verifier(pin: &ProfilePin) -> Result<Zeroizing<String>, ProfileError> {
    Argon2::default()
        .hash_password(pin.digits()?)
        .map(|hash| Zeroizing::new(hash.to_string()))
        .map_err(ProfileError::HashPin)
}

fn pin_secret(id: &ProfileId) -> Result<SecretId, SecretError> {
    SecretId::new(format!("profile-pin/{id}"))
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("a profile needs a name")]
    EmptyName,
    #[error("this profile no longer exists")]
    NotFound(ProfileId),
    #[error("choose a profile first")]
    NoActiveProfile,
    #[error("you can’t delete your only profile")]
    LastProfile,
    #[error("this picture is too large. Choose a smaller one")]
    AvatarTooLarge { size: usize },
    #[error("the profile changed. Try again")]
    InactiveProfile(ProfileId),
    #[error("this profile needs its PIN")]
    PinRequired(ProfileId),
    #[error("a PIN has four digits")]
    PinFormat,
    #[error("wrong PIN. Try again")]
    IncorrectPin(ProfileId),
    #[error(
        "the PIN of this profile can’t be found. Unlock your system’s password store and try again"
    )]
    MissingVerifier(ProfileId),
    #[error("the saved PIN can’t be read")]
    VerifierEncoding(#[source] std::str::Utf8Error),
    #[error("the saved PIN can’t be read")]
    VerifierFormat(#[source] argon2::password_hash::phc::Error),
    #[error("couldn’t save the PIN. Try again")]
    HashPin(#[source] PasswordError),
    #[error("couldn’t check the PIN. Try again")]
    VerifyPin(#[source] PasswordError),
    #[error("couldn’t save or load the profile. Try again")]
    Store(#[from] StoreError),
    #[error("couldn’t save or read the PIN. Unlock your system’s password store and try again")]
    Secret(#[from] SecretError),
    #[error("profile creation failed and the verifier could not be deleted")]
    DeleteUncommittedVerifier {
        #[source]
        store: StoreError,
        cleanup: SecretError,
    },
    #[error("could not encode a watch state key")]
    WatchKey(#[source] postcard::Error),
    #[error("invalid profile settings")]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Closed(#[from] ScopeClosed),
    #[error("something went wrong with the profile. Try again")]
    Task(#[from] JoinError),
}

pub(crate) struct Profiles {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
}

impl Profiles {
    pub(crate) fn new(
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, ProfileError> {
        let profiles = Self { store, secrets };
        let write = profiles.store.write()?;

        drop(write.open(&PROFILES)?);
        drop(write.open(&SETTINGS)?);
        drop(write.open(&WATCHED)?);
        drop(write.open(&AVATARS)?);
        write.commit()?;

        if profiles.list()?.is_empty() {
            profiles.create("Local".into(), None)?;
        }

        Ok(profiles)
    }

    pub(crate) fn create(
        &self,
        name: String,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        let name = name.trim();

        if name.is_empty() {
            return Err(ProfileError::EmptyName);
        }

        let id = ProfileId::new(Uuid::new_v4().to_string());
        let verifier = pin.map(|pin| verifier(&pin)).transpose()?;

        let pin_ref = verifier.as_ref().map(|_| pin_secret(&id)).transpose()?;

        let profile = ProfileRecord {
            id,
            display_name: name.to_owned(),
            plex_home_user_uuid: None,
            created_at: Timestamp::now(),
            pin: pin_ref,
            details: ProfileDetails::default(),
        };

        if let (Some(key), Some(verifier)) = (&profile.pin, verifier) {
            self.secrets
                .set(key, &SecretValue::new(verifier.as_bytes().to_vec()))?;
        }

        if let Err(store) = self.insert(&profile) {
            if let Some(key) = &profile.pin
                && let Err(cleanup) = self.secrets.delete(key)
            {
                return Err(ProfileError::DeleteUncommittedVerifier { store, cleanup });
            }

            return Err(store.into());
        }

        Ok(profile.summary())
    }

    fn insert(&self, profile: &ProfileRecord) -> Result<(), StoreError> {
        let write = self.store.write()?;
        let id = profile.id.as_str();

        write.open(&PROFILES)?.insert(id, profile)?;
        write
            .open(&SETTINGS)?
            .insert(id, &ProfileSettings::default())?;
        write.commit()
    }

    pub(crate) fn list(&self) -> Result<Vec<Profile>, ProfileError> {
        let mut profiles = self
            .store
            .read()?
            .open(&PROFILES)?
            .range(..)?
            .map(|entry| entry.map(|(_, record)| record.summary()))
            .collect::<Result<Vec<_>, _>>()?;

        profiles.sort_by_key(|profile| (profile.created_at, profile.id.clone()));

        Ok(profiles)
    }

    pub(crate) fn open_session(
        &self,
        tasks: ScopeTasks,
        id: &ProfileId,
        pin: Option<ProfilePin>,
    ) -> Result<ProfileSession, ProfileError> {
        let transaction = self.store.read()?;
        let record = transaction
            .open(&PROFILES)?
            .get(id.as_str())?
            .ok_or_else(|| ProfileError::NotFound(id.clone()))?;

        self.check_pin(&record, pin)?;

        let settings = transaction
            .open(&SETTINGS)?
            .get(id.as_str())?
            .unwrap_or_default();
        let watched_table = transaction.open(&WATCHED)?;
        let range =
            watched_table.range((Bound::Included((id.as_str(), &[][..])), Bound::Unbounded))?;
        let mut watched = HashSet::new();

        for row in range {
            let (key, WatchedRecord(title)) = row?;

            if key.value().0 != id.as_str() {
                break;
            }

            watched.insert(title);
        }

        Ok(ProfileSession {
            tasks,
            profile: record.summary(),
            summary: RwLock::new(record.summary()),
            settings: RwLock::new(settings),
            watched: RwLock::new(watched),
            server_watch: RwLock::new(HashMap::new()),
            events: EventBus::default(),
        })
    }

    fn change(
        &self,
        id: &ProfileId,
        apply: impl FnOnce(&mut ProfileRecord),
    ) -> Result<Profile, ProfileError> {
        let write = self.store.write()?;
        let profile = {
            let mut table = write.open(&PROFILES)?;

            let mut record = table
                .get(id.as_str())?
                .ok_or_else(|| ProfileError::NotFound(id.clone()))?;

            apply(&mut record);
            table.insert(id.as_str(), &record)?;
            record.summary()
        };

        write.commit()?;

        Ok(profile)
    }

    pub(crate) fn rename(&self, id: &ProfileId, name: &str) -> Result<Profile, ProfileError> {
        let name = name.trim();

        if name.is_empty() {
            return Err(ProfileError::EmptyName);
        }

        self.change(id, |record| name.clone_into(&mut record.display_name))
    }

    pub(crate) fn set_pin(
        &self,
        id: &ProfileId,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        let key = pin_secret(id)?;

        match pin {
            Some(pin) => {
                let verifier = verifier(&pin)?;

                self.secrets
                    .set(&key, &SecretValue::new(verifier.as_bytes().to_vec()))?;
                self.change(id, |record| record.pin = Some(key))
            }
            None => {
                let profile = self.change(id, |record| record.pin = None)?;

                self.secrets.delete(&key)?;

                Ok(profile)
            }
        }
    }

    pub(crate) fn set_avatar(
        &self,
        id: &ProfileId,
        image: Option<Vec<u8>>,
    ) -> Result<Profile, ProfileError> {
        if let Some(size) = image
            .as_ref()
            .map(Vec::len)
            .filter(|size| *size > MAX_AVATAR_BYTES)
        {
            return Err(ProfileError::AvatarTooLarge { size });
        }

        let write = self.store.write()?;
        let profile = {
            let mut profiles = write.open(&PROFILES)?;
            let mut avatars = write.open(&AVATARS)?;
            let mut record = profiles
                .get(id.as_str())?
                .ok_or_else(|| ProfileError::NotFound(id.clone()))?;

            match image {
                Some(image) => {
                    avatars.insert(id.as_str(), &AvatarRecord(image))?;
                    record.details.avatar = Some(Timestamp::now());
                }
                None => {
                    avatars.remove(id.as_str())?;
                    record.details.avatar = None;
                }
            }

            profiles.insert(id.as_str(), &record)?;
            record.summary()
        };

        write.commit()?;

        Ok(profile)
    }

    pub(crate) fn avatar(&self, id: &ProfileId) -> Result<Option<Vec<u8>>, ProfileError> {
        Ok(self
            .store
            .read()?
            .open(&AVATARS)?
            .get(id.as_str())?
            .map(|AvatarRecord(image)| image))
    }

    pub(crate) fn finish_setup(&self, id: &ProfileId) -> Result<Profile, ProfileError> {
        self.change(id, |record| {
            record.details.set_up_at.get_or_insert_with(Timestamp::now);
        })
    }

    pub(crate) fn delete(&self, id: &ProfileId) -> Result<(), ProfileError> {
        let write = self.store.write()?;
        let pin = {
            let mut profiles = write.open(&PROFILES)?;

            if profiles.range(..)?.take(2).count() < 2 {
                return Err(ProfileError::LastProfile);
            }

            let record = profiles
                .get(id.as_str())?
                .ok_or_else(|| ProfileError::NotFound(id.clone()))?;

            profiles.remove(id.as_str())?;
            write.open(&SETTINGS)?.remove(id.as_str())?;
            write.open(&AVATARS)?.remove(id.as_str())?;

            let mut watched = write.open(&WATCHED)?;
            let mut titles = Vec::new();

            for row in watched.range((Bound::Included((id.as_str(), &[][..])), Bound::Unbounded))? {
                let (key, _) = row?;
                let (owner, title) = key.value();

                if owner != id.as_str() {
                    break;
                }

                titles.push(title.to_vec());
            }

            for title in titles {
                watched.remove((id.as_str(), title.as_slice()))?;
            }

            record.pin
        };

        write.commit()?;

        if let Some(pin) = pin {
            self.secrets.delete(&pin)?;
        }

        Ok(())
    }

    pub(crate) fn touch(&self, id: &ProfileId) -> Result<Profile, ProfileError> {
        self.change(id, |record| {
            record.details.last_used_at = Some(Timestamp::now());
        })
    }

    fn check_pin(
        &self,
        record: &ProfileRecord,
        pin: Option<ProfilePin>,
    ) -> Result<(), ProfileError> {
        let Some(reference) = &record.pin else {
            return Ok(());
        };

        let pin = pin.ok_or_else(|| ProfileError::PinRequired(record.id.clone()))?;
        let digits = pin.digits()?;
        let verifier = self
            .secrets
            .get(reference)?
            .ok_or_else(|| ProfileError::MissingVerifier(record.id.clone()))?;
        let encoded =
            std::str::from_utf8(verifier.expose()).map_err(ProfileError::VerifierEncoding)?;
        let hash = PasswordHash::new(encoded).map_err(ProfileError::VerifierFormat)?;

        match Argon2::default().verify_password(digits, &hash) {
            Ok(()) => Ok(()),
            Err(PasswordError::PasswordInvalid) => {
                Err(ProfileError::IncorrectPin(record.id.clone()))
            }
            Err(error) => Err(ProfileError::VerifyPin(error)),
        }
    }

    pub(crate) fn save_settings(
        &self,
        session: &ProfileSession,
        settings: ProfileSettings,
    ) -> Result<(), ProfileError> {
        settings.validate()?;

        let write = self.store.write()?;

        write
            .open(&SETTINGS)?
            .insert(session.profile.id.as_str(), &settings)?;
        write.commit()?;

        *session.settings.write() = settings;

        Ok(())
    }

    pub(crate) fn mark_watched(
        &self,
        session: &ProfileSession,
        title: TitleKey,
        watched: bool,
    ) -> Result<(), ProfileError> {
        let encoded = postcard::to_allocvec(&title).map_err(ProfileError::WatchKey)?;
        let key = (session.profile.id.as_str(), encoded.as_slice());
        let write = self.store.write()?;

        {
            let mut table = write.open(&WATCHED)?;

            if watched {
                table.insert(key, &WatchedRecord(title.clone()))?;
            } else {
                table.remove(key)?;
            }
        }

        write.commit()?;

        let mut titles = session.watched.write();

        if watched {
            titles.insert(title);
        } else {
            titles.remove(&title);
        }

        Ok(())
    }
}

#[derive(Clone, Copy)]
struct ServerWatchOverride {
    watched: bool,
    clear_resume: bool,
}

pub struct ProfileSession {
    pub(crate) tasks: ScopeTasks,
    profile: Profile,
    summary: RwLock<Profile>,
    settings: RwLock<ProfileSettings>,
    watched: RwLock<HashSet<TitleKey>>,
    server_watch: RwLock<HashMap<TitleKey, ServerWatchOverride>>,
    events: EventBus,
}

impl ProfileSession {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn summary(&self) -> Profile {
        self.summary.read().clone()
    }

    pub(crate) fn refresh(&self, summary: Profile) {
        *self.summary.write() = summary;
    }

    pub fn settings(&self) -> ProfileSettings {
        self.settings.read().clone()
    }

    pub fn is_watched(&self, title: &TitleKey) -> bool {
        self.watched.read().contains(title)
    }

    pub fn watched_state(&self, title: &TitleKey) -> Option<bool> {
        self.server_watch
            .read()
            .get(title)
            .map(|state| state.watched)
    }

    pub fn server_resume_cleared(&self, title: &TitleKey) -> bool {
        self.server_watch
            .read()
            .get(title)
            .is_some_and(|state| state.clear_resume)
    }

    pub fn record_server_rewatch_progress(&self, title: &TitleKey) {
        if let Some(state) = self.server_watch.write().get_mut(title) {
            state.clear_resume = false;
        }
    }

    pub fn record_server_watch(&self, title: TitleKey, watched: bool) -> DomainEvent {
        self.server_watch.write().insert(
            title.clone(),
            ServerWatchOverride {
                watched,
                clear_resume: watched,
            },
        );

        let event = DomainEvent::WatchStateChanged {
            profile: self.profile.id.clone(),
            title,
            watched,
        };

        self.emit(event.clone());

        event
    }

    pub fn clear_server_watch(&self, server: &akaru_types::ServerId) {
        self.server_watch.write().retain(
            |title, _| !matches!(title, TitleKey::Server { server: id, .. } if id == server),
        );
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.tasks.cancellation()
    }

    pub fn view_scope(&self) -> ViewScope {
        ViewScope::new(&self.tasks)
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<DomainEvent> {
        self.events.subscribe()
    }

    pub fn emit(&self, event: DomainEvent) {
        self.events.emit(event);
    }

    pub fn spawn<F>(
        &self,
        future: F,
    ) -> Result<tokio::task::JoinHandle<Option<F::Output>>, ScopeClosed>
    where
        F: std::future::Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tasks.spawn(future)
    }
}

#[cfg(test)]
mod tests {
    use akaru_store::Record;
    use akaru_types::{ProfileId, Timestamp};
    use serde::Serialize;

    use super::{ProfileKind, ProfileRecord};

    #[derive(Serialize)]
    struct StoredV2 {
        id: ProfileId,
        display_name: String,
        plex_home_user_uuid: Option<String>,
        created_at: Timestamp,
        pin: Option<akaru_secrets::SecretId>,
        details: StoredDetailsV2,
    }

    #[derive(Serialize)]
    struct StoredDetailsV2 {
        avatar_thumb_url: Option<String>,
        sort_order: i32,
        last_used_at: Option<Timestamp>,
        kind: ProfileKind,
    }

    #[test]
    fn a_version_two_profile_upgrades_without_a_picture_or_setup() {
        let stored = StoredV2 {
            id: ProfileId::new("p1"),
            display_name: "Local".into(),
            plex_home_user_uuid: None,
            created_at: Timestamp::from_unix_millis(5),
            pin: None,
            details: StoredDetailsV2 {
                avatar_thumb_url: Some("thumb".into()),
                sort_order: 3,
                last_used_at: Some(Timestamp::from_unix_millis(9)),
                kind: ProfileKind::Local,
            },
        };
        let payload = postcard::to_allocvec(&stored).unwrap();

        let upgraded = ProfileRecord::upgrade(2, &payload).unwrap();
        let summary = upgraded.summary();

        assert_eq!(summary.display_name, "Local");
        assert_eq!(summary.last_used_at, Some(Timestamp::from_unix_millis(9)));
        assert_eq!(summary.avatar, None);
        assert!(!summary.set_up);
        assert_eq!(upgraded.details.sort_order, 3);
        assert_eq!(upgraded.details.avatar_thumb_url.as_deref(), Some("thumb"));
    }
}
