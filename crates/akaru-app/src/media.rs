mod model;
mod plex_discover;
mod profile;
mod reconnect;
mod sign_in;
mod vault;

use std::{path::PathBuf, sync::Arc, time::Duration};

use akaru_core::{DomainEvent, ProfileSession, ViewScope};
use akaru_device::Device;
use akaru_downloads::DownloadEngine;
use akaru_images::{CacheConfig, ImageCache};
use akaru_mediabrowser::MediaBrowserAuth;
use akaru_plex::PlexAuth;
use akaru_servers::{ClientIdentity, Endpoint, ServerHttp};
use akaru_store::{ReadCache, Store};
use parking_lot::RwLock;
use tokio::sync::{Mutex, OnceCell};
use url::Url;

pub use self::model::{
    ConnectionStatus, MediaBrowserKind, MediaError, ServerResource, ServerSummary, SignInId,
    SignInState,
};
pub(crate) use self::profile::MediaProfile;
use self::{
    plex_discover::{PLEX_DISCOVER_STALE, plex_discover_secret},
    vault::Vault,
};
use crate::{ProfileId, SecretStore, ServerBackend};

#[derive(Clone, Default)]
pub(crate) struct MediaOptions {
    pub(crate) http: Option<ServerHttp>,
    pub(crate) plex: Option<(Endpoint, Endpoint, Url)>,
    pub(crate) plex_metadata: Option<Endpoint>,
    pub(crate) device: Device,
}

struct Services {
    http: ServerHttp,
    identity: ClientIdentity,
    plex: PlexAuth,
    media_browser: MediaBrowserAuth,
}

type EventSink = Arc<dyn Fn(DomainEvent) + Send + Sync>;

pub(crate) struct Media {
    vault: Arc<Vault>,
    services: OnceCell<Services>,
    options: MediaOptions,
    pub(crate) images: ImageCache,
    pub(crate) offline_sync: Mutex<()>,
    watch_thresholds: Arc<ReadCache>,
    plex_discover_cache: ReadCache,
    plex_discover_fetch: Mutex<()>,
    pub(crate) tracking: Arc<crate::tracking::TrackingHub>,
    pub(crate) downloads: Arc<DownloadEngine>,
    current: RwLock<Option<Arc<MediaProfile>>>,
    publish: EventSink,
}

impl Media {
    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.vault.store
    }

    pub(crate) fn device(&self) -> &Device {
        &self.options.device
    }

    pub(crate) fn secrets(&self) -> &Arc<dyn SecretStore> {
        &self.vault.secrets
    }

    pub(crate) fn plex_token(&self, profile: &ProfileId) -> Result<Option<String>, MediaError> {
        self.vault
            .connections(profile)?
            .iter()
            .find(|row| row.backend == ServerBackend::Plex)
            .map(|row| self.vault.token(row).map(|token| token.reveal().to_owned()))
            .transpose()
    }

    pub(crate) fn new(
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
        database: PathBuf,
        options: MediaOptions,
        publish: impl Fn(DomainEvent) + Send + Sync + 'static,
        tracking: Arc<crate::tracking::TrackingHub>,
        downloads: Arc<DownloadEngine>,
    ) -> Arc<Self> {
        let images = ImageCache::new(CacheConfig::new(database.with_extension("artwork")));

        Arc::new(Self {
            offline_sync: Mutex::default(),
            watch_thresholds: Arc::new(ReadCache::new(
                store.clone(),
                "server_watch_thresholds_v1",
                "server_watch_thresholds_index_v1",
                Duration::from_secs(365 * 86400),
                64 * 1024,
            )),
            plex_discover_cache: ReadCache::new(
                store.clone(),
                "plex_discover_cache_v1",
                "plex_discover_cache_index_v1",
                PLEX_DISCOVER_STALE,
                12 * 1024 * 1024,
            ),
            plex_discover_fetch: Mutex::default(),
            vault: Arc::new(Vault { store, secrets }),
            services: OnceCell::new(),
            options,
            images,
            tracking,
            downloads,
            current: RwLock::new(None),
            publish: Arc::new(publish),
        })
    }

    pub(crate) fn activate(
        self: &Arc<Self>,
        profile: Option<Arc<ProfileSession>>,
    ) -> Option<Arc<MediaProfile>> {
        let Some(profile) = profile else {
            *self.current.write() = None;

            return None;
        };
        let mut current = self.current.write();

        if profile.cancellation().is_cancelled() {
            return None;
        }
        if let Some(active) = &*current
            && Arc::ptr_eq(&active.profile, &profile)
        {
            return Some(active.clone());
        }

        let connected = Arc::new(MediaProfile::new(
            profile,
            self.publish.clone(),
            Arc::downgrade(&self.watch_thresholds),
        ));

        *current = Some(connected.clone());

        let _task = connected
            .scope
            .spawn(reconnect::keep_connected(self, &connected));

        Some(connected)
    }

    pub(crate) fn current_profile(&self) -> Option<Arc<MediaProfile>> {
        self.current.read().clone()
    }

    pub(crate) fn forget_profile(&self, profile: &ProfileId) -> Result<(), MediaError> {
        self.vault.secrets.delete(&plex_discover_secret(profile)?)?;
        self.vault.forget(profile)
    }

    pub(crate) async fn plex_auth(&self, scope: &ViewScope) -> Result<&PlexAuth, MediaError> {
        Ok(&self.services(scope).await?.plex)
    }

    async fn services(&self, scope: &ViewScope) -> Result<&Services, MediaError> {
        self.services
            .get_or_try_init(|| async {
                let vault = self.vault.clone();
                let identity = scope.spawn_blocking(move || vault.identity())?.await??;
                let downloads = Arc::downgrade(&self.downloads);
                let http = self
                    .options
                    .http
                    .clone()
                    .map_or_else(ServerHttp::new, Ok)?
                    .while_allowed(move || {
                        downloads
                            .upgrade()
                            .is_some_and(|downloads| !downloads.is_offline_mode())
                    });

                let plex = match &self.options.plex {
                    Some((account, resources, sign_in)) => PlexAuth::at(
                        http.clone(),
                        identity.clone(),
                        account.clone(),
                        resources.clone(),
                        sign_in.clone(),
                    ),
                    None => PlexAuth::new(http.clone(), identity.clone()),
                };
                let plex = match &self.options.plex_metadata {
                    Some(endpoint) => plex.with_metadata_provider(endpoint.clone()),
                    None => plex,
                };
                let media_browser = MediaBrowserAuth::new(http.clone(), identity.clone());

                Ok(Services {
                    http,
                    identity,
                    plex,
                    media_browser,
                })
            })
            .await
    }
}
