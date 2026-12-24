use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    sync::{Arc, Weak},
};

use akaru_core::{DomainEvent, ProfileSession, ScopeClosed, ViewScope};
use akaru_mediabrowser::{Dialect, MediaBrowserClient};
use akaru_plex::PlexClient;
use akaru_servers::{Endpoint, Health, Item, ServerRegistry, ServerSession, Source, Token};
use akaru_store::ReadCache;
use futures_util::{StreamExt, stream};
use parking_lot::RwLock;
use tokio::sync::{Mutex, Notify, OnceCell};
use url::Url;

use super::{
    EventSink, Media, Services,
    model::{ConnectionStatus, MediaError, ServerSummary},
    sign_in::SignIns,
    vault::SavedServer,
};
use crate::{SecretId, ServerBackend, ServerError, ServerId, ServerItemId, TitleKey};

pub(crate) struct MediaProfile {
    pub(crate) profile: Arc<ProfileSession>,
    pub(crate) scope: ViewScope,
    pub(crate) watch_thresholds: Weak<ReadCache>,
    registry: ServerRegistry,
    restored: OnceCell<()>,
    pub(crate) retry_servers: Arc<Notify>,
    summaries: RwLock<BTreeMap<ServerId, ServerSummary>>,
    pub(super) flows: Mutex<SignIns>,
    connections: Mutex<()>,
    publish: EventSink,
    pub(crate) items: RwLock<HashMap<TitleKey, Item>>,
}

impl MediaProfile {
    pub(super) fn new(
        profile: Arc<ProfileSession>,
        publish: EventSink,
        watch_thresholds: Weak<ReadCache>,
    ) -> Self {
        Self {
            scope: profile.view_scope(),
            profile,
            watch_thresholds,
            registry: ServerRegistry::default(),
            restored: OnceCell::new(),
            retry_servers: Arc::default(),
            summaries: RwLock::new(BTreeMap::new()),
            flows: Mutex::new(SignIns::default()),
            connections: Mutex::new(()),
            publish,
            items: RwLock::new(HashMap::new()),
        }
    }

    pub(crate) async fn run<T, F>(&self, future: F) -> Result<T, MediaError>
    where
        F: Future<Output = Result<T, MediaError>> + Send + 'static,
        T: Send + 'static,
    {
        self.scope.spawn(future)?.await?.ok_or(ScopeClosed)?
    }

    pub(crate) async fn restore(&self, media: &Media) -> Result<(), MediaError> {
        self.restored
            .get_or_try_init(|| async {
                self.restore_saved(media).await?;

                Ok(())
            })
            .await
            .copied()
    }

    pub(crate) async fn restore_or_retry(&self, media: &Media) -> Result<(), MediaError> {
        let had_its_try = self.restored.initialized();

        self.restore(media).await?;

        if had_its_try && self.sessions().is_empty() && self.expects_a_server(media) {
            self.restore_saved(media).await?;
        }

        Ok(())
    }

    pub(crate) fn expects_a_server(&self, media: &Media) -> bool {
        !media.downloads.is_offline_mode()
            && self
                .summaries
                .read()
                .values()
                .any(|server| server.status == ConnectionStatus::Offline)
    }

    pub(crate) async fn restore_saved(
        &self,
        media: &Media,
    ) -> Result<Vec<ServerSummary>, MediaError> {
        let _operation = self.connections.lock().await;
        let vault = media.vault.clone();
        let profile = self.profile.profile().id.clone();

        let saved = self
            .scope
            .spawn_blocking(move || vault.connections(&profile))?
            .await??;

        if !saved.is_empty() {
            let services = media.services(&self.scope).await?;
            let pending = saved
                .into_iter()
                .filter(|row| self.registry.get(&row.id).is_none());

            let mut work = stream::iter(pending.map(|row| async move {
                let result = self.restore_one(media, services, &row).await;

                (row, result)
            }))
            .buffer_unordered(4);

            while let Some((mut row, result)) = work.next().await {
                let was_missing = self.summaries.read().contains_key(&row.id);
                let status = match result {
                    Ok((source, token)) => {
                        row.version.clone_from(&source.profile().version);
                        self.install(&row, source, token);

                        ConnectionStatus::Online
                    }
                    Err(MediaError::Server(ServerError::Status { code: 401 })) => {
                        ConnectionStatus::Unauthorized
                    }
                    Err(MediaError::Server(ServerError::Status { code: 403 })) => {
                        ConnectionStatus::Forbidden
                    }
                    Err(
                        MediaError::MissingCredential(_)
                        | MediaError::InvalidCredential(_)
                        | MediaError::Secret(_),
                    ) => ConnectionStatus::CredentialsUnavailable,
                    Err(_) => ConnectionStatus::Offline,
                };

                self.summaries
                    .write()
                    .insert(row.id.clone(), row.summary(status));

                if was_missing && status == ConnectionStatus::Online {
                    (self.publish)(DomainEvent::ServerConnected { server: row.id });
                }
            }
        }

        Ok(self.summaries.read().values().cloned().collect())
    }

    async fn restore_one(
        &self,
        media: &Media,
        services: &Services,
        row: &SavedServer,
    ) -> Result<(Arc<dyn Source>, SecretId), MediaError> {
        let vault = media.vault.clone();
        let stored = row.clone();

        let token = self
            .scope
            .spawn_blocking(move || vault.token(&stored))?
            .await??;
        let endpoints = row
            .endpoints
            .iter()
            .map(|candidate| {
                let url = Url::parse(&candidate.url).map_err(MediaError::InvalidEndpoint)?;

                Ok(if candidate.allow_lan_http {
                    Endpoint::lan_http(url)
                } else {
                    Endpoint::new(url)
                })
            })
            .collect::<Result<Vec<_>, MediaError>>()?;

        let http = services.http.clone();
        let identity = services.identity.clone();
        let server = row.id.clone();

        let source: Arc<dyn Source> = match row.backend {
            ServerBackend::Plex => {
                Arc::new(PlexClient::connect(http, identity, server, endpoints, token).await?)
            }
            ServerBackend::Jellyfin | ServerBackend::Emby => {
                let dialect = if row.backend == ServerBackend::Jellyfin {
                    Dialect::Jellyfin
                } else {
                    Dialect::Emby
                };
                let user = row
                    .user
                    .as_ref()
                    .ok_or_else(|| MediaError::InvalidCredential(row.id.clone()))?;

                Arc::new(
                    MediaBrowserClient::connect(
                        http, identity, dialect, server, user, endpoints, token,
                    )
                    .await?,
                )
            }
        };

        match source.check_health().await {
            Some(Health::Unauthorized) => return Err(ServerError::Status { code: 401 }.into()),
            Some(Health::Forbidden) => return Err(ServerError::Status { code: 403 }.into()),
            Some(Health::Connecting | Health::Offline) => return Err(ServerError::Connect.into()),
            Some(Health::Online) | None => {}
        }

        Ok((source, SecretId::new(row.secret.clone())?))
    }

    pub(crate) fn record_watch(&self, key: TitleKey, watched: bool) {
        let event = self.profile.record_server_watch(key, watched);

        (self.publish)(event);
    }

    pub(crate) fn summaries(&self) -> Vec<ServerSummary> {
        self.summaries.read().values().cloned().collect()
    }

    pub(crate) fn sessions(&self) -> Vec<Arc<ServerSession>> {
        self.registry.sessions()
    }

    pub(crate) fn session(&self, server: &ServerId) -> Result<Arc<ServerSession>, MediaError> {
        self.registry
            .get(server)
            .ok_or_else(|| MediaError::ServerUnavailable(server.clone()))
    }

    pub(crate) fn target(
        &self,
        key: &TitleKey,
    ) -> Result<(Arc<ServerSession>, ServerItemId), MediaError> {
        let TitleKey::Server { server, item } = key else {
            return Err(MediaError::UnknownTitle(key.clone()));
        };

        Ok((self.session(server)?, item.clone()))
    }

    fn install(
        &self,
        saved: &SavedServer,
        source: Arc<dyn Source>,
        token: SecretId,
    ) -> ServerSummary {
        let session = ServerSession::new(saved.id.clone(), source, token);
        let summary = saved.summary(ConnectionStatus::Online);

        session.set_health(Health::Online);
        self.registry.insert(session);
        self.summaries
            .write()
            .insert(saved.id.clone(), summary.clone());

        summary
    }

    pub(super) async fn persist(
        &self,
        media: &Media,
        saved: SavedServer,
        source: Arc<dyn Source>,
        token: Token,
    ) -> Result<ServerSummary, MediaError> {
        let _operation = self.connections.lock().await;
        let vault = media.vault.clone();
        let profile = self.profile.profile().id.clone();
        let row = saved.clone();

        let reference = self
            .scope
            .spawn_blocking(move || vault.save(&profile, &row, token))?
            .await??;

        self.profile.clear_server_watch(&saved.id);
        self.items.write().retain(
            |key, _| !matches!(key, TitleKey::Server { server, .. } if server == &saved.id),
        );

        Ok(self.install(&saved, source, reference))
    }
}
