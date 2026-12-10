use std::{
    collections::{HashMap, HashSet},
    ops::Bound,
    sync::Arc,
};

use argon2::{
    Argon2,
    password_hash::{Error as PasswordError, PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use parking_lot::RwLock;
use satra_secrets::{SecretError, SecretId, SecretStore, SecretValue};
use satra_store::{Record, RecordError, Store, StoreError, TableSpec};
use satra_types::{ProfileId, Timestamp, TitleKey};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: ProfileId,
    pub display_name: String,
    pub plex_home_user_uuid: Option<String>,
    pub created_at: Timestamp,
    pub pin_required: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileDetails {
    pub avatar_thumb_url: Option<String>,
    pub sort_order: i32,
    pub last_used_at: Option<Timestamp>,
    pub kind: ProfileKind,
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

impl Record for ProfileRecord {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        if version != 1 {
            return Err(RecordError::UnsupportedVersion {
                found: version,
                current: Self::VERSION,
            });
        }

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
}

impl ProfileRecord {
    pub(crate) fn summary(&self) -> Profile {
        Profile {
            id: self.id.clone(),
            display_name: self.display_name.clone(),
            plex_home_user_uuid: self.plex_home_user_uuid.clone(),
            created_at: self.created_at,
            pin_required: self.pin.is_some(),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct WatchedRecord(TitleKey);

impl Record for WatchedRecord {}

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

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("profile name is blank")]
    EmptyName,
    #[error("profile {0} does not exist")]
    NotFound(ProfileId),
    #[error("a profile must be selected")]
    NoActiveProfile,
    #[error("profile {0} is no longer active")]
    InactiveProfile(ProfileId),
    #[error("profile {0} requires a PIN")]
    PinRequired(ProfileId),
    #[error("a PIN must have four ASCII digits")]
    PinFormat,
    #[error("PIN is incorrect for profile {0}")]
    IncorrectPin(ProfileId),
    #[error("verifier for profile {0} is missing from the secret store")]
    MissingVerifier(ProfileId),
    #[error("stored PIN verifier is not UTF-8")]
    VerifierEncoding(#[source] std::str::Utf8Error),
    #[error("could not parse stored PIN verifier")]
    VerifierFormat(#[source] argon2::password_hash::phc::Error),
    #[error("could not hash PIN")]
    HashPin(#[source] PasswordError),
    #[error("could not verify PIN")]
    VerifyPin(#[source] PasswordError),
    #[error("profile storage operation failed")]
    Store(#[from] StoreError),
    #[error("profile secret operation failed")]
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
    #[error("profile task failed")]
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
        let verifier = pin
            .map(|pin| {
                Argon2::default()
                    .hash_password(pin.digits()?)
                    .map(|hash| Zeroizing::new(hash.to_string()))
                    .map_err(ProfileError::HashPin)
            })
            .transpose()?;
        let pin_ref = verifier
            .as_ref()
            .map(|_| SecretId::new(format!("profile-pin/{id}")))
            .transpose()?;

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
            settings: RwLock::new(settings),
            watched: RwLock::new(watched),
            server_watch: RwLock::new(HashMap::new()),
            events: EventBus::default(),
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

pub struct ProfileSession {
    pub(crate) tasks: ScopeTasks,
    profile: Profile,
    settings: RwLock<ProfileSettings>,
    watched: RwLock<HashSet<TitleKey>>,
    server_watch: RwLock<HashMap<TitleKey, bool>>,
    events: EventBus,
}

impl ProfileSession {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn settings(&self) -> ProfileSettings {
        self.settings.read().clone()
    }

    pub fn is_watched(&self, title: &TitleKey) -> bool {
        self.watched.read().contains(title)
    }

    pub fn watched_state(&self, title: &TitleKey) -> Option<bool> {
        self.server_watch.read().get(title).copied()
    }

    pub fn record_server_watch(&self, title: TitleKey, watched: bool) -> DomainEvent {
        self.server_watch.write().insert(title.clone(), watched);

        let event = DomainEvent::WatchStateChanged {
            profile: self.profile.id.clone(),
            title,
            watched,
        };

        self.emit(event.clone());

        event
    }

    pub fn clear_server_watch(&self, server: &satra_types::ServerId) {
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
