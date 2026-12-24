mod package;
pub use package::PackageError;
mod repository;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use akaru_core::ProfileSession;
use akaru_ext_seanime::{
    ExtensionKind, LoadError, NovelKind, ProviderError, SeanimeManifest, SeanimeProvider,
    SeanimeProviderSpec, types::ProviderSettings,
};
pub use akaru_market::{
    ConfigEntry, ConfigKind, ConfigOption, ExtensionTrust, PermissionDiff, Permissions, TrustedKey,
};
use akaru_net::{ClientProfile, FetchError};
use akaru_secrets::{SecretError, SecretId, SecretStore, SecretValue};
use akaru_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use crate::{
    App, ProfileId,
    extensions::repository::{Catalogs, Offer},
};

const PROFILES: TableSpec<&str, ExtensionRecord> = TableSpec::new("marketplace-profiles");
const PAYLOADS: TableSpec<&str, ExtensionPayload> = TableSpec::new("marketplace-payloads");
const LOCAL: &str = "local";
const BUNDLED: &str = "bundled";

#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("choose a profile first")]
    NoProfile,
    #[error("the profile changed. Try again")]
    ProfileClosed,
    #[error("couldn’t load your extensions. Restart Akaru")]
    Store(#[from] StoreError),
    #[error("couldn’t read your extensions. Restart Akaru")]
    DecodeProfile(#[source] serde_json::Error),
    #[error("couldn’t save your extensions. Try again")]
    EncodeProfile(#[source] serde_json::Error),
    #[error("this provider is damaged. Remove it and install it again")]
    ProviderMetadata(#[source] serde_json::Error),
    #[error("enter an address that starts with https://, without a password in it")]
    RepositoryUrl,
    #[error("this repository’s address is incomplete. Remove it and add it again")]
    RepositoryQueryMissing,
    #[error("this repository’s address can’t be read. Remove it and add it again")]
    RepositoryQueryEncoding(#[source] std::str::Utf8Error),
    #[error("this source has an address Akaru can’t use")]
    SourceUrl,
    #[error("couldn’t open the marketplace. Restart Akaru")]
    Client(#[source] FetchError),
    #[error("couldn’t reach the marketplace. Check your connection and try again")]
    Fetch(#[source] FetchError),
    #[error("the marketplace had a problem. Try again later")]
    Http(u16),
    #[error("couldn’t read the built-in marketplace")]
    Bundled(#[from] akaru_market::IndexError),
    #[error("this address doesn’t lead to a list of extensions")]
    Document(#[from] akaru_market::DocumentError),
    #[error("this repository leads to an address Akaru can’t use")]
    PointerUrl,
    #[error("this repository doesn’t lead to a list of extensions")]
    PointerTarget,
    #[error("this repository is signed. Enter its public key")]
    MissingKey,
    #[error("this repository’s signature doesn’t match its key")]
    Signature(#[from] akaru_market::SignatureError),
    #[error("this repository’s signature can’t be read")]
    SignatureEncoding(#[source] std::str::Utf8Error),
    #[error("you have already added this repository")]
    RepositoryExists,
    #[error("this repository was removed")]
    RepositoryMissing,
    #[error("the repository has no files for this extension")]
    MissingPayload,
    #[error("this extension’s files are gone. Remove it and install it again")]
    InstalledPayloadMissing,
    #[error("this extension can’t be read")]
    PayloadEncoding(#[source] std::string::FromUtf8Error),
    #[error(transparent)]
    Integrity(#[from] akaru_market::PayloadIntegrityError),
    #[error("this extension doesn’t match its description in the marketplace")]
    ManifestIdentity,
    #[error("this extension needs a newer version of Akaru")]
    ManifestApi(u32),
    #[error("this extension’s version can’t be used")]
    Version(#[from] akaru_market::VersionError),
    #[error("this extension is already installed. Choose Update to change its version")]
    AlreadyInstalled,
    #[error("this extension is not installed")]
    NotInstalled,
    #[error("this extension is already on")]
    AlreadyEnabled,
    #[error("this extension is up to date")]
    NoUpdate,
    #[error("this extension is no longer in the marketplace")]
    EntryMissing,
    #[error("this extension doesn’t work in Akaru")]
    Unsupported,
    #[error("this extension changed. Look at what it may do again")]
    ConsentExpired,
    #[error("the provider couldn’t start. Try again or update it")]
    ProviderLoad(#[from] LoadError),
    #[error("this provider’s settings can’t be read")]
    ProviderSettings(#[from] ProviderError),
    #[error("the provider no longer has this setting")]
    UnknownSetting,
    #[error("that value doesn’t fit this setting")]
    InvalidSetting,
    #[error(
        "couldn’t save or read this setting. Unlock your system’s password store and try again"
    )]
    Secret(#[from] SecretError),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExtensionRepository {
    pub id: String,
    pub name: String,
    pub url: String,
    pub trust: ExtensionTrust,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MarketplaceExtension {
    pub id: String,
    pub repository: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    #[serde(default)]
    pub novel_kind: NovelKind,
    pub authors: Vec<String>,
    pub description: String,
    pub icon: String,
    pub homepage: String,
    #[serde(default)]
    pub source_link: String,
    pub languages: Vec<String>,
    pub compatibility: String,
    pub trust: ExtensionTrust,
    pub permissions: Permissions,
    pub network_reason: String,
    pub public_network: bool,
    pub config: Vec<ConfigEntry>,
    pub broken: bool,
    pub deprecated: bool,
    pub available: bool,
}

#[derive(Clone, Debug)]
pub struct InstalledExtension {
    pub entry: MarketplaceExtension,
    pub enabled: bool,
    pub update: Option<MarketplaceExtension>,
    pub broken: bool,
    pub repository_removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPalette {
    pub id: String,
    pub name: String,
    pub background: crate::settings::Rgb,
    pub accent: crate::settings::Rgb,
    pub scheme: crate::settings::ThemeScheme,
}

#[derive(Deserialize)]
struct PaletteDocument {
    #[serde(alias = "bg")]
    background: String,
    accent: String,
    scheme: Option<crate::settings::ThemeScheme>,
}

fn palette_rgb(value: &str) -> Option<crate::settings::Rgb> {
    let hex = value.strip_prefix('#')?;

    if hex.len() != 6 {
        return None;
    }

    let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();

    Some(crate::settings::Rgb(red, green, blue))
}

pub struct RepositoryFailure {
    pub name: String,
    pub error: ExtensionError,
}

#[derive(Default)]
pub struct ExtensionSnapshot {
    pub installed: Vec<InstalledExtension>,
    pub marketplace: Vec<MarketplaceExtension>,
    pub repositories: Vec<ExtensionRepository>,
    pub failures: Vec<RepositoryFailure>,
}

impl ExtensionSnapshot {
    pub fn update_count(&self) -> usize {
        self.installed
            .iter()
            .filter(|item| item.update.is_some())
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionChange {
    Install,
    Update,
    Enable,
}

pub struct ExtensionConsent {
    profile: ProfileId,
    operation: ExtensionChange,
    entry: MarketplaceExtension,
    previous: Option<Uuid>,
    previous_version: Option<String>,
    diff: PermissionDiff,
    payload: Option<ExtensionPayload>,
    assets: package::Assets,
}

impl ExtensionConsent {
    pub fn operation(&self) -> ExtensionChange {
        self.operation
    }

    pub fn entry(&self) -> &MarketplaceExtension {
        &self.entry
    }

    pub fn previous_version(&self) -> Option<&str> {
        self.previous_version.as_deref()
    }

    pub fn permission_diff(&self) -> &PermissionDiff {
        &self.diff
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionPreference {
    pub field: ConfigEntry,
    pub value: Option<String>,
    pub has_secret: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtensionSettings {
    pub preferences: Vec<ExtensionPreference>,
    pub provider: Option<ProviderSettings>,
}

pub type ExtensionProviderSettings = ProviderSettings;

#[derive(Clone)]
pub struct ExtensionsProfile {
    profile: Arc<ProfileSession>,
    store: ExtensionStore,
}

#[derive(Clone)]
pub(crate) struct ExtensionStore {
    database: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    catalogs: Arc<Catalogs>,
    changes: watch::Sender<u64>,
}

impl ExtensionStore {
    pub(crate) fn new(database: Arc<Store>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            database,
            secrets,
            catalogs: Arc::new(Catalogs::new(ClientProfile::default())),
            changes: watch::Sender::new(0),
        }
    }
}

#[cfg(feature = "stand-in")]
impl ExtensionsProfile {
    pub fn fetch_with(&self, client: akaru_net::ScopedClient) {
        self.store.catalogs.fetch_with(client);
    }
}

impl App {
    pub fn extensions(&self) -> Result<ExtensionsProfile, ExtensionError> {
        let profile = self
            .scope
            .current_profile()
            .ok_or(ExtensionError::NoProfile)?;

        Ok(ExtensionsProfile {
            profile,
            store: self.extensions.clone(),
        })
    }

    pub fn subscribe_extension_changes(&self) -> watch::Receiver<u64> {
        self.extensions.changes.subscribe()
    }
}

#[derive(Default, Deserialize, Serialize)]
struct ProfileExtensions {
    repositories: BTreeMap<String, SavedRepository>,
    installed: BTreeMap<String, Installation>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
struct SavedRepository {
    details: ExtensionRepository,
    key: Option<TrustedKey>,
    url_hash: String,
    has_query: bool,
}

#[derive(Deserialize, Serialize)]
struct Installation {
    entry: MarketplaceExtension,
    enabled: bool,
    broken: bool,
    revision: Uuid,
    #[serde(default)]
    assets: Option<Uuid>,
    preferences: BTreeMap<String, String>,
    #[serde(default)]
    secret_keys: BTreeSet<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct ExtensionRecord(Vec<u8>);

impl Record for ExtensionRecord {}

#[derive(Clone, Deserialize, Serialize)]
struct ExtensionPayload {
    source: String,
    sha256: String,
    kind: String,
    language: String,
}

impl Record for ExtensionPayload {}

impl ExtensionsProfile {
    fn id(&self) -> &ProfileId {
        &self.profile.profile().id
    }

    pub fn is_active(&self) -> bool {
        !self.profile.cancellation().is_cancelled()
    }

    fn ensure_active(&self) -> Result<(), ExtensionError> {
        if self.is_active() {
            Ok(())
        } else {
            Err(ExtensionError::ProfileClosed)
        }
    }

    fn read(&self) -> Result<ProfileExtensions, ExtensionError> {
        self.ensure_active()?;

        decode_profile(self.store.database.load(&PROFILES, self.id().as_str())?)
    }

    fn write<T>(
        &self,
        change: impl FnOnce(
            &mut ProfileExtensions,
            &akaru_store::WriteTransaction,
        ) -> Result<T, ExtensionError>,
    ) -> Result<T, ExtensionError> {
        self.ensure_active()?;

        let write = self.store.database.write()?;
        let mut table = write.open(&PROFILES)?;

        let mut state = decode_profile(table.get(self.id().as_str())?)?;

        let result = change(&mut state, &write)?;
        let bytes = serde_json::to_vec(&state).map_err(ExtensionError::EncodeProfile)?;

        table.insert(self.id().as_str(), &ExtensionRecord(bytes))?;
        drop(table);
        self.ensure_active()?;
        write.commit()?;
        self.store.changes.send_modify(|change| *change += 1);

        Ok(result)
    }

    pub fn palettes(&self) -> Result<Vec<InstalledPalette>, ExtensionError> {
        let state = self.read()?;
        let palettes = state
            .installed
            .values()
            .filter(|installation| {
                installation.enabled && !installation.broken && installation.entry.kind == "palette"
            })
            .filter_map(|installation| {
                let entry = &installation.entry;
                let payload = self.read_payload(&entry.id).ok()?;

                akaru_market::verify_payload(payload.source.as_bytes(), &payload.sha256).ok()?;

                let document: PaletteDocument = serde_json::from_str(&payload.source).ok()?;
                let background = palette_rgb(&document.background)?;
                let accent = palette_rgb(&document.accent)?;
                let crate::settings::Rgb(red, green, blue) = background;

                let brightness =
                    u32::from(red) * 2126 + u32::from(green) * 7152 + u32::from(blue) * 722;
                let scheme = document.scheme.unwrap_or(if brightness > 1_500_000 {
                    crate::settings::ThemeScheme::Light
                } else {
                    crate::settings::ThemeScheme::Dark
                });

                Some(InstalledPalette {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    background,
                    accent,
                    scheme,
                })
            })
            .collect();

        self.ensure_active()?;

        Ok(palettes)
    }

    pub(crate) fn searchable_extensions(
        &self,
    ) -> Result<Vec<MarketplaceExtension>, ExtensionError> {
        Ok(self
            .read()?
            .installed
            .into_values()
            .map(|item| item.entry)
            .collect())
    }

    pub fn snapshot(&self) -> Result<ExtensionSnapshot, ExtensionError> {
        let state = self.read()?;
        let offers = self.store.catalogs.offers(&state)?;

        let installed = state
            .installed
            .into_values()
            .map(|item| {
                let newest = latest_offer(&offers, &item.entry).map(|offer| &offer.entry);
                let broken = item.broken
                    || item.entry.broken
                    || newest.is_some_and(|entry| entry.broken || entry.deprecated);
                let update = newest
                    .filter(|entry| can_update(&item.entry, entry))
                    .cloned();
                let repository_removed = !matches!(item.entry.repository.as_str(), BUNDLED | LOCAL)
                    && !state.repositories.contains_key(&item.entry.repository);

                InstalledExtension {
                    entry: item.entry,
                    enabled: item.enabled,
                    update,
                    broken,
                    repository_removed,
                }
            })
            .collect();

        Ok(ExtensionSnapshot {
            installed,
            marketplace: offers.into_iter().map(|offer| offer.entry).collect(),
            repositories: std::iter::once(self.store.catalogs.bundled_details()?)
                .chain(state.repositories.into_values().map(|repo| repo.details))
                .collect(),
            failures: Vec::new(),
        })
    }

    pub async fn refresh(&self) -> Result<ExtensionSnapshot, ExtensionError> {
        let repositories = self.read()?.repositories;
        let results =
            futures_util::future::join_all(repositories.values().map(|repository| async {
                self.refresh_repository(repository)
                    .await
                    .err()
                    .map(|error| RepositoryFailure {
                        name: repository.details.name.clone(),
                        error,
                    })
            }))
            .await;
        let mut snapshot = self.snapshot()?;

        snapshot.failures = results.into_iter().flatten().collect();

        Ok(snapshot)
    }

    async fn refresh_repository(&self, repository: &SavedRepository) -> Result<(), ExtensionError> {
        let mut url = repository::repository_url(&repository.details.url)?;

        if repository.has_query {
            let query = self
                .store
                .secrets
                .get(&self.repository_secret(&repository.details.id)?)?
                .ok_or(ExtensionError::RepositoryQueryMissing)?;
            let value = std::str::from_utf8(query.expose())
                .map_err(ExtensionError::RepositoryQueryEncoding)?;

            url.set_query(Some(value));
        }

        self.store.catalogs.refresh(repository, &url).await
    }

    pub async fn add_repository(
        &self,
        url: &str,
        key: Option<TrustedKey>,
    ) -> Result<ExtensionRepository, ExtensionError> {
        let url = repository::repository_url(url)?;
        let url_hash = akaru_market::sha256_hex(url.as_str().as_bytes());
        let current = self.read()?;

        ensure_unique_repository(&current, &url_hash)?;

        let public_key = key.as_ref().map_or("", |key| key.public_key.as_str());
        let id = akaru_market::sha256_hex(
            format!("{:?}\n{url_hash}\n{public_key}", self.id()).as_bytes(),
        );
        let mut displayed_url = url.clone();

        displayed_url.set_query(None);

        let mut config = SavedRepository {
            details: ExtensionRepository {
                id: id.clone(),
                name: url.host_str().unwrap_or_default().to_owned(),
                url: displayed_url.to_string(),
                trust: ExtensionTrust::Unverified,
            },
            key,
            url_hash,
            has_query: url.query().is_some(),
        };

        let downloaded = self.store.catalogs.download(&config, &url, None).await?;

        config.details.name = downloaded.name.clone();
        config.details.trust = downloaded.trust;

        self.write(|state, _| {
            ensure_unique_repository(state, &config.url_hash)?;

            if let Some(query) = url.query() {
                self.store.secrets.set(
                    &self.repository_secret(&id)?,
                    &SecretValue::new(query.as_bytes().to_vec()),
                )?;
            }

            state.repositories.insert(id.clone(), config.clone());

            Ok(())
        })?;
        self.store.catalogs.remember(id, downloaded);

        Ok(config.details)
    }

    pub fn remove_repository(&self, repository: &str) -> Result<(), ExtensionError> {
        self.write(|state, _| {
            let removed = state
                .repositories
                .remove(repository)
                .ok_or(ExtensionError::RepositoryMissing)?;

            if removed.has_query {
                self.store
                    .secrets
                    .delete(&self.repository_secret(repository)?)?;
            }

            Ok(())
        })?;
        self.store.catalogs.forget(repository);

        Ok(())
    }

    pub async fn prepare_install(
        &self,
        repository: &str,
        id: &str,
    ) -> Result<ExtensionConsent, ExtensionError> {
        let state = self.read()?;

        if state.installed.contains_key(id) {
            return Err(ExtensionError::AlreadyInstalled);
        }

        let offer = self
            .store
            .catalogs
            .offers(&state)?
            .into_iter()
            .find(|offer| offer.entry.repository == repository && offer.entry.id == id)
            .ok_or(ExtensionError::EntryMissing)?;

        self.prepare(offer, None).await
    }

    pub async fn prepare_update(&self, id: &str) -> Result<ExtensionConsent, ExtensionError> {
        let state = self.read()?;
        let installed = state
            .installed
            .get(id)
            .ok_or(ExtensionError::NotInstalled)?;

        let offers = self.store.catalogs.offers(&state)?;
        let offer = latest_offer(&offers, &installed.entry)
            .filter(|offer| can_update(&installed.entry, &offer.entry))
            .cloned()
            .ok_or(ExtensionError::NoUpdate)?;

        self.prepare(offer, Some(installed)).await
    }

    async fn prepare(
        &self,
        offer: Offer,
        installed: Option<&Installation>,
    ) -> Result<ExtensionConsent, ExtensionError> {
        let (entry, payload) = self.store.catalogs.payload(offer).await?;
        let empty = Permissions::default();
        let previous = installed
            .map(|item| &item.entry.permissions)
            .unwrap_or(&empty);

        let diff = PermissionDiff::between(previous, &entry.permissions);

        self.ensure_active()?;

        Ok(ExtensionConsent {
            profile: self.id().clone(),
            operation: if installed.is_some() {
                ExtensionChange::Update
            } else {
                ExtensionChange::Install
            },
            entry,
            previous: installed.map(|item| item.revision),
            previous_version: installed.map(|item| item.entry.version.clone()),
            diff,
            payload: Some(payload),
            assets: Default::default(),
        })
    }

    pub fn prepare_enable(&self, id: &str) -> Result<ExtensionConsent, ExtensionError> {
        let state = self.read()?;
        let installed = state
            .installed
            .get(id)
            .ok_or(ExtensionError::NotInstalled)?;

        if installed.enabled {
            return Err(ExtensionError::AlreadyEnabled);
        }

        let payload = self.read_payload(id)?;

        akaru_market::verify_payload(payload.source.as_bytes(), &payload.sha256)?;

        Ok(ExtensionConsent {
            profile: self.id().clone(),
            operation: ExtensionChange::Enable,
            entry: installed.entry.clone(),
            previous: Some(installed.revision),
            previous_version: None,
            diff: PermissionDiff::default(),
            payload: None,
            assets: Default::default(),
        })
    }

    pub fn approve(&self, consent: ExtensionConsent) -> Result<(), ExtensionError> {
        let ExtensionConsent {
            profile,
            entry,
            previous,
            payload,
            assets,
            ..
        } = consent;

        if profile != *self.id() {
            return Err(ExtensionError::ConsentExpired);
        }

        let key = self.payload_key(&entry.id);

        self.write(move |state, write| {
            let current = state.installed.get(&entry.id);

            if previous != current.map(|item| item.revision) {
                return Err(ExtensionError::ConsentExpired);
            }

            if let Some(payload) = payload {
                if !matches!(entry.repository.as_str(), BUNDLED | LOCAL)
                    && !state.repositories.contains_key(&entry.repository)
                {
                    return Err(ExtensionError::ConsentExpired);
                }

                let enabled = current.is_none_or(|item| item.enabled);

                if !matches!(entry.repository.as_str(), BUNDLED | LOCAL)
                    && !self.store.catalogs.contains(&entry)
                {
                    return Err(ExtensionError::ConsentExpired);
                }

                let (mut preferences, mut secret_keys) = state
                    .installed
                    .remove(&entry.id)
                    .map(|item| (item.preferences, item.secret_keys))
                    .unwrap_or_default();

                preferences.retain(|name, value| {
                    entry.config.iter().any(|field| {
                        field.key == *name
                            && field.kind != ConfigKind::Secret
                            && valid_setting(field, value)
                    })
                });
                secret_keys.extend(
                    entry
                        .config
                        .iter()
                        .filter(|field| field.kind == ConfigKind::Secret)
                        .map(|field| field.key.clone()),
                );
                write.open(&PAYLOADS)?.insert(key.as_str(), &payload)?;
                state.installed.insert(
                    entry.id.clone(),
                    Installation {
                        entry,
                        enabled,
                        broken: false,
                        revision: Uuid::new_v4(),
                        assets: package::save(write, assets)?,
                        preferences,
                        secret_keys,
                    },
                );
            } else {
                let item = state
                    .installed
                    .get_mut(&entry.id)
                    .ok_or(ExtensionError::ConsentExpired)?;

                item.enabled = true;
                item.revision = Uuid::new_v4();
            }

            Ok(())
        })
    }

    pub fn disable(&self, id: &str) -> Result<(), ExtensionError> {
        self.write(|state, _| {
            let installed = state
                .installed
                .get_mut(id)
                .ok_or(ExtensionError::NotInstalled)?;

            installed.enabled = false;
            installed.revision = Uuid::new_v4();

            Ok(())
        })
    }

    pub fn uninstall(&self, id: &str) -> Result<(), ExtensionError> {
        let key = self.payload_key(id);

        self.write(|state, write| {
            let installed = state
                .installed
                .remove(id)
                .ok_or(ExtensionError::NotInstalled)?;

            for key in &installed.secret_keys {
                self.store.secrets.delete(&self.secret_id(id, key)?)?;
            }

            write.open(&PAYLOADS)?.remove(key.as_str())?;
            if let Some(store) = installed.assets {
                package::remove(write, store)?;
            }

            Ok(())
        })
    }

    pub fn preferences(&self, id: &str) -> Result<Vec<ExtensionPreference>, ExtensionError> {
        let state = self.read()?;
        let installed = state
            .installed
            .get(id)
            .ok_or(ExtensionError::NotInstalled)?;

        installed
            .entry
            .config
            .iter()
            .map(|field| {
                if field.kind == ConfigKind::Secret {
                    return Ok(ExtensionPreference {
                        field: field.clone(),
                        value: None,
                        has_secret: self
                            .store
                            .secrets
                            .get(&self.secret_id(id, &field.key)?)?
                            .is_some(),
                    });
                }

                let value = installed
                    .preferences
                    .get(&field.key)
                    .cloned()
                    .unwrap_or_else(|| field.default.clone());

                Ok(ExtensionPreference {
                    field: field.clone(),
                    value: Some(value),
                    has_secret: false,
                })
            })
            .collect()
    }

    pub fn set_preference(
        &self,
        id: &str,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), ExtensionError> {
        self.write(|state, _| {
            let installed = state
                .installed
                .get_mut(id)
                .ok_or(ExtensionError::NotInstalled)?;
            let field = installed
                .entry
                .config
                .iter()
                .find(|field| field.key == key)
                .ok_or(ExtensionError::UnknownSetting)?;

            if let Some(value) = value
                && !valid_setting(field, value)
            {
                return Err(ExtensionError::InvalidSetting);
            }

            if field.kind == ConfigKind::Secret {
                let secret = self.secret_id(id, key)?;

                match value {
                    Some(value) => self
                        .store
                        .secrets
                        .set(&secret, &SecretValue::new(value.as_bytes().to_vec()))?,
                    None => self.store.secrets.delete(&secret)?,
                }
            } else if let Some(value) = value {
                installed
                    .preferences
                    .insert(key.to_owned(), value.to_owned());
            } else {
                installed.preferences.remove(key);
            }

            installed.revision = Uuid::new_v4();

            Ok(())
        })
    }

    pub async fn settings(&self, id: &str) -> Result<ExtensionSettings, ExtensionError> {
        let state = self.read()?;
        let installed = state
            .installed
            .get(id)
            .ok_or(ExtensionError::NotInstalled)?;
        let preferences = self.preferences(id)?;
        let provider = if installed.enabled
            && installed.entry.public_network
            && installed.entry.kind != ExtensionKind::NovelProvider.as_str()
        {
            let cancellation = self.profile.cancellation();
            let result = tokio::select! {
                _ = cancellation.cancelled() => Err(ExtensionError::ProfileClosed),
                result = self.provider_settings(installed, id) => result,
            };
            let broken = matches!(
                &result,
                Err(ExtensionError::ProviderLoad(_)
                    | ExtensionError::ProviderSettings(_)
                    | ExtensionError::Integrity(_)
                    | ExtensionError::InstalledPayloadMissing)
            );

            if broken != installed.broken && (broken || result.is_ok()) {
                self.write(|state, _| {
                    if let Some(item) = state.installed.get_mut(id)
                        && item.revision == installed.revision
                    {
                        item.broken = broken;
                    }

                    Ok(())
                })?;
            }

            Some(result?)
        } else {
            None
        };

        Ok(ExtensionSettings {
            preferences,
            provider,
        })
    }

    async fn provider_settings(
        &self,
        installation: &Installation,
        id: &str,
    ) -> Result<ProviderSettings, ExtensionError> {
        let provider = self.load_provider(installation, id).await?;
        let settings = provider.settings().await?;

        self.ensure_active()?;

        Ok(settings)
    }

    pub(crate) fn novel_sources(
        &self,
        kind: NovelKind,
    ) -> Result<Vec<crate::ReadingProvider>, ExtensionError> {
        Ok(self
            .read()?
            .installed
            .into_iter()
            .filter(|(_, item)| {
                item.enabled
                    && item.entry.public_network
                    && item.entry.kind == ExtensionKind::NovelProvider.as_str()
                    && item.entry.novel_kind == kind
            })
            .map(|(id, item)| crate::ReadingProvider {
                id,
                name: item.entry.name,
            })
            .collect())
    }

    pub(crate) fn streaming_providers(
        &self,
        kind: ExtensionKind,
    ) -> Result<Vec<(String, String, Uuid)>, ExtensionError> {
        Ok(self
            .read()?
            .installed
            .into_iter()
            .filter(|(_, item)| {
                item.enabled && item.entry.public_network && item.entry.kind == kind.as_str()
            })
            .map(|(id, item)| (id, item.entry.name, item.revision))
            .collect())
    }

    pub(crate) async fn streaming_provider(
        &self,
        id: &str,
        kind: ExtensionKind,
        revision: Uuid,
    ) -> Result<SeanimeProvider, ExtensionError> {
        let state = self.read()?;
        let installation = state
            .installed
            .get(id)
            .ok_or(ExtensionError::NotInstalled)?;

        if !installation.enabled
            || !installation.entry.public_network
            || installation.entry.kind != kind.as_str()
            || installation.revision != revision
        {
            return Err(ExtensionError::ConsentExpired);
        }

        let cancellation = self.profile.cancellation();

        tokio::select! {
            _ = cancellation.cancelled() => Err(ExtensionError::ProfileClosed),
            result = self.load_provider(installation, id) => result,
        }
    }

    async fn load_provider(
        &self,
        installation: &Installation,
        id: &str,
    ) -> Result<SeanimeProvider, ExtensionError> {
        let payload = self.read_payload(id)?;
        let fields: Vec<_> = installation
            .entry
            .config
            .iter()
            .map(|field| serde_json::json!({ "name": field.key, "type": "text" }))
            .collect();

        let payload_manifest = serde_json::json!({
            "id": id, "type": payload.kind, "language": payload.language,
            "userConfig": { "fields": fields },
        });
        let manifest: SeanimeManifest =
            serde_json::from_value(payload_manifest).map_err(ExtensionError::ProviderMetadata)?;
        let mut spec = SeanimeProviderSpec::new(manifest, payload.source);

        akaru_market::verify_payload(spec.payload.as_bytes(), &payload.sha256)?;

        spec.network = ClientProfile::default();
        if let Some(store) = installation.assets {
            spec.assets = Some(Arc::new(package::InstalledAssets::new(
                self.store.database.clone(),
                store,
            )));
        }
        spec.saved_preferences = installation
            .entry
            .config
            .iter()
            .map(|field| {
                let value = if field.kind == ConfigKind::Secret {
                    self.store
                        .secrets
                        .get(&self.secret_id(id, &field.key)?)?
                        .map(|value| String::from_utf8_lossy(value.expose()).into_owned())
                        .unwrap_or_default()
                } else {
                    installation
                        .preferences
                        .get(&field.key)
                        .cloned()
                        .unwrap_or_else(|| field.default.clone())
                };

                Ok((field.key.clone(), value))
            })
            .collect::<Result<_, ExtensionError>>()?;

        Ok(SeanimeProvider::load(spec, tokio::runtime::Handle::current()).await?)
    }

    fn read_payload(&self, id: &str) -> Result<ExtensionPayload, ExtensionError> {
        let key = self.payload_key(id);
        self.store
            .database
            .load(&PAYLOADS, key.as_str())?
            .ok_or(ExtensionError::InstalledPayloadMissing)
    }

    fn payload_key(&self, id: &str) -> String {
        format!("{}/{id}", self.id().as_str())
    }

    fn secret_id(&self, id: &str, key: &str) -> Result<SecretId, SecretError> {
        let hash = akaru_market::sha256_hex(format!("{id:?}/{key:?}").as_bytes());

        SecretId::new(format!("extensions/{}/{hash}", self.id().as_str()))
    }

    fn repository_secret(&self, id: &str) -> Result<SecretId, SecretError> {
        SecretId::new(format!(
            "extension-repositories/{}/{id}",
            self.id().as_str()
        ))
    }

    pub async fn icon(&self, url: &str) -> Result<Vec<u8>, ExtensionError> {
        self.ensure_active()?;
        self.store.catalogs.icon(url).await
    }
}

fn decode_profile(record: Option<ExtensionRecord>) -> Result<ProfileExtensions, ExtensionError> {
    record
        .map(|ExtensionRecord(bytes)| {
            serde_json::from_slice(&bytes).map_err(ExtensionError::DecodeProfile)
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

fn ensure_unique_repository(
    state: &ProfileExtensions,
    url_hash: &str,
) -> Result<(), ExtensionError> {
    if state
        .repositories
        .values()
        .any(|repository| repository.url_hash == url_hash)
    {
        Err(ExtensionError::RepositoryExists)
    } else {
        Ok(())
    }
}

fn latest_offer<'a>(offers: &'a [Offer], installed: &MarketplaceExtension) -> Option<&'a Offer> {
    offers
        .iter()
        .filter(|offer| {
            offer.entry.id == installed.id && offer.entry.repository == installed.repository
        })
        .filter_map(|offer| {
            Some((
                akaru_market::ExtensionVersion::parse(&offer.entry.version).ok()?,
                offer,
            ))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, offer)| offer)
}

fn can_update(installed: &MarketplaceExtension, offered: &MarketplaceExtension) -> bool {
    offered.available
        && akaru_market::is_upgrade(&installed.version, &offered.version).unwrap_or(false)
}

fn valid_setting(field: &ConfigEntry, value: &str) -> bool {
    match field.kind {
        ConfigKind::Text | ConfigKind::Secret => true,
        ConfigKind::Switch => matches!(value, "true" | "false"),
        ConfigKind::Select => field.options.iter().any(|option| option.value == value),
        ConfigKind::Number => value.parse::<f64>().is_ok_and(f64::is_finite),
        ConfigKind::Url => repository::repository_url(value).is_ok_and(|url| url.query().is_none()),
    }
}

fn provider_kind(kind: &str) -> ExtensionKind {
    match kind {
        "catalog-source" => ExtensionKind::CustomSource,
        kind => ExtensionKind::parse(kind),
    }
}
