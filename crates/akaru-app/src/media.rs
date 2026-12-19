use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    future::Future,
    path::PathBuf,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use akaru_core::{DomainEvent, ProfileSession, ScopeClosed, ViewScope};
use akaru_downloads::DownloadEngine;
use akaru_images::{CacheConfig, CachedImage, ImageCache, ImageError, ImageSize, LoadError};
use akaru_mediabrowser::{
    Credentials, Dialect, DiscoveredServer, MediaBrowserAuth, MediaBrowserClient, QuickConnect,
    QuickConnectStatus, discover_inputs,
};
use akaru_plex::{PlexAuth, PlexClient, PlexPin, PlexPinStatus, PlexResource};
use akaru_servers::{
    ClientIdentity, Endpoint, Health, Item, ServerHttp, ServerRegistry, ServerSession, Source,
    Token,
};
use akaru_store::{ReadCache, Record, Store, StoreError, TableSpec};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt, stream};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, OnceCell};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    ProfileId, SecretError, SecretId, SecretStore, SecretValue, ServerBackend, ServerError,
    ServerId, ServerItemId, TitleKey,
};

const INSTALLATIONS: TableSpec<&str, Installation> = TableSpec::new("server_installation");
const CONNECTIONS: TableSpec<&str, SavedServer> = TableSpec::new("server_profiles");
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_SIGN_INS: usize = 8;
const PLEX_DISCOVER_FRESH: Duration = Duration::from_secs(30 * 60);
const PLEX_DISCOVER_STALE: Duration = Duration::from_secs(7 * 86400);

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("media servers are unavailable in the synthetic app")]
    Synthetic,
    #[error("select a profile to access media servers")]
    ProfileRequired,
    #[error("the media profile has closed")]
    Closed(#[from] ScopeClosed),
    #[error("a media worker failed")]
    Worker(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("saved server endpoint is invalid")]
    InvalidEndpoint(#[source] url::ParseError),
    #[error("saved server {0} has no credentials")]
    MissingCredential(ServerId),
    #[error("saved credential for server {0} is invalid")]
    InvalidCredential(ServerId),
    #[error("server {0} is not connected")]
    ServerUnavailable(ServerId),
    #[error("server {server} lacks {capability}")]
    Capability {
        server: ServerId,
        capability: &'static str,
    },
    #[error("title {0:?} was not found on a media server")]
    UnknownTitle(TitleKey),
    #[error(
        "This episode’s series is unavailable. You can still play the episode directly if the server provides it."
    )]
    EpisodeSeriesUnavailable,
    #[error("the item is not playable")]
    NotPlayable,
    #[error("too many in-progress sign-ins")]
    TooManySignIns,
    #[error("sign-in {0} is waiting for authorization")]
    AuthorizationRequired(SignInId),
    #[error("sign-in {0} is no longer active")]
    SignInExpired(SignInId),
    #[error("server {0} was not advertised for this sign-in")]
    ResourceUnavailable(ServerId),
    #[error("playback was already stopped")]
    PlaybackStopped,
    #[error("the connection changed during playback")]
    ConnectionChanged,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct SignInId(pub String);

impl fmt::Display for SignInId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaBrowserKind {
    Jellyfin,
    Emby,
}

impl From<MediaBrowserKind> for Dialect {
    fn from(kind: MediaBrowserKind) -> Self {
        match kind {
            MediaBrowserKind::Jellyfin => Self::Jellyfin,
            MediaBrowserKind::Emby => Self::Emby,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerResource {
    pub id: ServerId,
    pub name: String,
    pub owned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInState {
    PlexPin {
        id: SignInId,
        code: String,
        url: String,
    },
    QuickConnectCode {
        id: SignInId,
        code: String,
    },
    Pending {
        id: SignInId,
    },
    ChoosePlexServer {
        id: SignInId,
        resources: Vec<ServerResource>,
    },
    Connected {
        server: ServerSummary,
    },
    Expired {
        id: SignInId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Online,
    Offline,
    Unauthorized,
    Forbidden,
    CredentialsUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSummary {
    pub id: ServerId,
    pub name: String,
    pub backend: ServerBackend,
    pub version: Option<String>,
    pub status: ConnectionStatus,
}

#[derive(Deserialize, Serialize)]
struct Installation(String);

impl Record for Installation {}

#[derive(Clone, Deserialize, Serialize)]
struct SavedEndpoint {
    url: String,
    allow_lan_http: bool,
}

#[derive(Clone, Deserialize, Serialize)]
struct SavedServer {
    id: ServerId,
    backend: ServerBackend,
    name: String,
    version: Option<String>,
    user: Option<String>,
    endpoints: Vec<SavedEndpoint>,
    secret: String,
}

impl Record for SavedServer {}

impl SavedServer {
    fn summary(&self, status: ConnectionStatus) -> ServerSummary {
        ServerSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            backend: self.backend,
            version: self.version.clone(),
            status,
        }
    }
}

struct Vault {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
}

impl Vault {
    fn identity(&self) -> Result<ClientIdentity, MediaError> {
        let write = self.store.write()?;
        let mut table = write.open(&INSTALLATIONS)?;

        if let Some(record) = table.get("client")? {
            return Ok(ClientIdentity::parse(&record.0)?);
        }

        let identity = ClientIdentity::generate();

        table.insert("client", &Installation(identity.installation_id()))?;
        drop(table);
        write.commit()?;

        Ok(identity)
    }

    fn connections(&self, profile: &ProfileId) -> Result<Vec<SavedServer>, StoreError> {
        let write = self.store.write()?;

        drop(write.open(&CONNECTIONS)?);
        write.commit()?;

        let prefix = format!("{profile}/");
        let read = self.store.read()?;
        let table = read.open(&CONNECTIONS)?;
        let mut records = Vec::new();

        for row in table.range(prefix.as_str()..)? {
            let (key, saved) = row?;

            if !key.value().starts_with(&prefix) {
                break;
            }

            records.push(saved);
        }

        Ok(records)
    }

    fn forget(&self, profile: &ProfileId) -> Result<(), MediaError> {
        let prefix = format!("{profile}/");
        let write = self.store.write()?;

        let secrets = {
            let mut table = write.open(&CONNECTIONS)?;
            let mut rows = Vec::new();

            for row in table.range(prefix.as_str()..)? {
                let (key, saved) = row?;
                let key = key.value();

                if !key.starts_with(&prefix) {
                    break;
                }

                rows.push((key.to_owned(), saved.secret));
            }

            for (key, _) in &rows {
                table.remove(key.as_str())?;
            }

            rows.into_iter()
                .map(|(_, secret)| secret)
                .collect::<Vec<_>>()
        };

        write.commit()?;

        for secret in secrets {
            self.secrets.delete(&SecretId::new(secret)?)?;
        }

        Ok(())
    }

    fn token(&self, row: &SavedServer) -> Result<Token, MediaError> {
        let id = SecretId::new(row.secret.clone())?;
        let value = self
            .secrets
            .get(&id)?
            .ok_or_else(|| MediaError::MissingCredential(row.id.clone()))?;
        let token = std::str::from_utf8(value.expose())
            .ok()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| MediaError::InvalidCredential(row.id.clone()))?;

        Ok(Token::new(token))
    }

    fn save(
        &self,
        profile: &ProfileId,
        row: &SavedServer,
        token: Token,
    ) -> Result<SecretId, MediaError> {
        let reference = SecretId::new(row.secret.clone())?;
        let value = SecretValue::new(token.reveal().as_bytes().to_vec());

        self.secrets.set(&reference, &value)?;

        match self.save_record(profile, row) {
            Ok(previous) => {
                if let Some(previous) = previous
                    && let Ok(id) = SecretId::new(previous.secret)
                {
                    let _ = self.secrets.delete(&id);
                }

                Ok(reference)
            }
            Err(error) => {
                let _ = self.secrets.delete(&reference);

                Err(error.into())
            }
        }
    }

    fn save_record(
        &self,
        profile: &ProfileId,
        row: &SavedServer,
    ) -> Result<Option<SavedServer>, StoreError> {
        let key = format!("{profile}/{}", row.id);
        let write = self.store.write()?;
        let mut table = write.open(&CONNECTIONS)?;

        let previous = table.get(key.as_str())?;

        table.insert(key.as_str(), row)?;
        drop(table);
        write.commit()?;

        Ok(previous)
    }
}

#[derive(Clone, Default)]
pub(crate) struct MediaOptions {
    pub(crate) http: Option<ServerHttp>,
    pub(crate) plex: Option<(Endpoint, Endpoint, Url)>,
    pub(crate) plex_metadata: Option<Endpoint>,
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

fn plex_discover_secret(profile: &ProfileId) -> Result<SecretId, MediaError> {
    Ok(SecretId::new(format!(
        "plex-discover/{}",
        profile.as_str()
    ))?)
}

impl Media {
    pub(crate) fn plex_discover_token(
        &self,
        profile: &ProfileId,
    ) -> Result<Option<Token>, MediaError> {
        let fallback = self.plex_token(profile)?;

        if fallback.is_none() {
            return Ok(None);
        }
        Ok(self
            .vault
            .secrets
            .get(&plex_discover_secret(profile)?)?
            .and_then(|saved| std::str::from_utf8(saved.expose()).ok().map(str::to_owned))
            .or(fallback)
            .map(Token::new))
    }

    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.vault.store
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
        let owner = connected.clone();
        let media = self.clone();

        *current = Some(connected.clone());

        let _task = connected.scope.spawn(async move {
            let _ = owner.restore(&media).await;
        });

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
                let http = self.options.http.clone().map_or_else(ServerHttp::new, Ok)?;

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

enum Flow {
    Plex(PlexPin),
    PlexClaimed(Token),
    Resources(Vec<PlexResource>, Token),
    QuickConnect(Box<(DiscoveredServer, QuickConnect)>),
    QuickConnectApproved(Box<(DiscoveredServer, Credentials)>),
}

struct Challenge {
    expires: Instant,
    flow: Flow,
}

#[derive(Default)]
struct SignIns(HashMap<SignInId, Challenge>);

impl SignIns {
    fn prune(&mut self) {
        let now = Instant::now();

        self.0.retain(|_, entry| entry.expires > now);
    }

    fn check_capacity(&mut self) -> Result<(), MediaError> {
        self.prune();

        if self.0.len() >= MAX_SIGN_INS {
            return Err(MediaError::TooManySignIns);
        }

        Ok(())
    }

    fn add(&mut self, flow: Flow) -> SignInId {
        let id = SignInId(Uuid::new_v4().to_string());
        let expires = Instant::now() + SIGN_IN_TIMEOUT;

        self.0.insert(id.clone(), Challenge { expires, flow });

        id
    }
}

pub(crate) struct MediaProfile {
    pub(crate) profile: Arc<ProfileSession>,
    pub(crate) scope: ViewScope,
    pub(crate) watch_thresholds: Weak<ReadCache>,
    registry: ServerRegistry,
    restored: OnceCell<()>,
    summaries: RwLock<BTreeMap<ServerId, ServerSummary>>,
    flows: Mutex<SignIns>,
    connections: Mutex<()>,
    publish: EventSink,
    pub(crate) items: RwLock<HashMap<TitleKey, Item>>,
}

impl MediaProfile {
    fn new(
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

    async fn persist(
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

    pub(crate) async fn start_plex(&self, media: &Media) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.check_capacity()?;

        let services = media.services(&self.scope).await?;
        let pin = services.plex.create_pin().await?;
        let code = pin.code.clone();

        let url = services.plex.sign_in_url(&pin).into();
        let id = flows.add(Flow::Plex(pin));

        Ok(SignInState::PlexPin { id, code, url })
    }

    pub(crate) async fn start_quick_connect(
        &self,
        media: &Media,
        addresses: Vec<String>,
        allow_lan_http: bool,
    ) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.check_capacity()?;

        let services = media.services(&self.scope).await?;
        let discovery =
            discover_browser(services, Dialect::Jellyfin, &addresses, allow_lan_http).await?;

        let challenge = services
            .media_browser
            .initiate_quick_connect(&discovery)
            .await?;
        let code = challenge.code.clone();
        let id = flows.add(Flow::QuickConnect(Box::new((discovery, challenge))));

        Ok(SignInState::QuickConnectCode { id, code })
    }

    pub(crate) async fn poll(
        &self,
        media: &Media,
        id: SignInId,
    ) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.prune();

        let Some(challenge) = flows.0.get_mut(&id) else {
            return Ok(SignInState::Expired { id });
        };
        let services = media.services(&self.scope).await?;

        match &challenge.flow {
            Flow::Plex(pin) => match services.plex.check_pin(pin).await? {
                PlexPinStatus::Pending => return Ok(SignInState::Pending { id }),
                PlexPinStatus::Expired => {
                    flows.0.remove(&id);

                    return Ok(SignInState::Expired { id });
                }
                PlexPinStatus::Claimed(token) => challenge.flow = Flow::PlexClaimed(token),
            },
            Flow::QuickConnect(flow) => {
                match services.media_browser.check_quick_connect(&flow.1).await? {
                    QuickConnectStatus::Pending => return Ok(SignInState::Pending { id }),
                    QuickConnectStatus::Expired => {
                        flows.0.remove(&id);

                        return Ok(SignInState::Expired { id });
                    }
                    QuickConnectStatus::Approved(credentials) => {
                        challenge.flow =
                            Flow::QuickConnectApproved(Box::new((flow.0.clone(), credentials)));
                    }
                }
            }
            _ => {}
        }

        if let Flow::PlexClaimed(token) = &challenge.flow {
            let resources = services.plex.resources(token).await?;

            challenge.flow = Flow::Resources(resources, token.clone());
        }

        match &challenge.flow {
            Flow::Resources(resources, _) => Ok(SignInState::ChoosePlexServer {
                id,
                resources: resource_summaries(resources),
            }),
            Flow::QuickConnectApproved(flow) => {
                let server = self
                    .connect_browser(media, services, flow.0.clone(), flow.1.clone())
                    .await?;

                flows.0.remove(&id);

                Ok(SignInState::Connected { server })
            }
            _ => Ok(SignInState::Pending { id }),
        }
    }

    pub(crate) async fn cancel(&self, id: SignInId) -> bool {
        self.flows.lock().await.0.remove(&id).is_some()
    }

    pub(crate) async fn select_plex(
        &self,
        media: &Media,
        id: SignInId,
        server: ServerId,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.prune();

        let challenge = flows
            .0
            .get(&id)
            .ok_or_else(|| MediaError::SignInExpired(id.clone()))?;
        let Flow::Resources(resources, account_token) = &challenge.flow else {
            return Err(MediaError::AuthorizationRequired(id));
        };
        let resource = resources
            .iter()
            .find(|resource| resource.id == server)
            .ok_or_else(|| MediaError::ResourceUnavailable(server.clone()))?;
        let services = media.services(&self.scope).await?;

        let client = services.plex.connect(resource, allow_lan_http).await?;
        let row = saved_server(
            server,
            resource.name.clone(),
            &client,
            None,
            client.candidates(),
        );

        let summary = self
            .persist(media, row, Arc::new(client), resource.token.clone())
            .await?;
        let reference = plex_discover_secret(&self.profile.profile().id)?;
        let value = SecretValue::new(account_token.reveal().as_bytes().to_vec());

        let _ = media.vault.secrets.set(&reference, &value);

        flows.0.remove(&id);

        Ok(summary)
    }

    pub(crate) async fn password(
        &self,
        media: &Media,
        kind: MediaBrowserKind,
        addresses: Vec<String>,
        username: String,
        password: Zeroizing<String>,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let services = media.services(&self.scope).await?;
        let discovery = discover_browser(services, kind.into(), &addresses, allow_lan_http).await?;

        let credentials = services
            .media_browser
            .sign_in(&discovery, &username, &password)
            .await?;

        self.connect_browser(media, services, discovery, credentials)
            .await
    }

    async fn connect_browser(
        &self,
        media: &Media,
        services: &Services,
        discovery: DiscoveredServer,
        credentials: Credentials,
    ) -> Result<ServerSummary, MediaError> {
        let id = discovery.identity().id.clone();
        let name = discovery
            .identity()
            .name
            .clone()
            .unwrap_or_else(|| id.to_string());
        let user = credentials.user_id.clone();
        let token = credentials.token.clone();
        let client = MediaBrowserClient::from_discovery(
            services.http.clone(),
            services.identity.clone(),
            discovery,
            credentials,
        )?;

        let row = saved_server(id, name, &client, Some(user), client.candidates());

        self.persist(media, row, Arc::new(client), token).await
    }
}

fn saved_server(
    id: ServerId,
    name: String,
    source: &dyn Source,
    user: Option<String>,
    candidates: Vec<Endpoint>,
) -> SavedServer {
    let endpoints = candidates
        .into_iter()
        .map(|endpoint| {
            let mut url = endpoint.url().clone();

            url.set_query(None);
            url.set_fragment(None);

            let allow_lan_http = url.scheme() == "http" && endpoint.authorize().is_ok();

            SavedEndpoint {
                url: url.into(),
                allow_lan_http,
            }
        })
        .collect();
    let profile = source.profile();

    SavedServer {
        id,
        name,
        backend: profile.backend,
        version: profile.version.clone(),
        user,
        endpoints,
        secret: format!("media-server/{}", Uuid::new_v4()),
    }
}

async fn discover_browser(
    services: &Services,
    dialect: Dialect,
    addresses: &[String],
    allow_lan_http: bool,
) -> Result<DiscoveredServer, MediaError> {
    let addresses = addresses.iter().map(String::as_str).collect::<Vec<_>>();

    Ok(discover_inputs(&services.http, dialect, &addresses, allow_lan_http, None).await?)
}

fn resource_summaries(resources: &[PlexResource]) -> Vec<ServerResource> {
    resources
        .iter()
        .map(|resource| ServerResource {
            id: resource.id.clone(),
            name: resource.name.clone(),
            owned: resource.owned,
        })
        .collect()
}

#[cfg(test)]
mod forget_tests {
    use std::sync::Arc;

    use akaru_secrets::MemorySecretStore;
    use akaru_servers::Token;
    use akaru_store::Store;

    use super::{SavedServer, Vault};
    use crate::{ProfileId, SecretId, SecretStore, ServerBackend, ServerId};

    fn saved(id: &str) -> SavedServer {
        SavedServer {
            id: ServerId::new(id),
            backend: ServerBackend::Jellyfin,
            name: id.to_owned(),
            version: None,
            user: None,
            endpoints: Vec::new(),
            secret: format!("media-server/{id}"),
        }
    }

    #[test]
    fn forgetting_a_profile_drops_only_its_servers_and_tokens() {
        let secrets = Arc::new(MemorySecretStore::default());
        let vault = Vault {
            store: Arc::new(Store::in_memory().unwrap()),
            secrets: secrets.clone(),
        };
        let leaving = ProfileId::new("leaving");
        let staying = ProfileId::new("staying");

        vault
            .save(&leaving, &saved("den"), Token::new("a"))
            .unwrap();
        vault
            .save(&leaving, &saved("loft"), Token::new("b"))
            .unwrap();
        vault
            .save(&staying, &saved("attic"), Token::new("c"))
            .unwrap();

        vault.forget(&leaving).unwrap();

        let secret = |id: &str| {
            secrets
                .get(&SecretId::new(format!("media-server/{id}")).unwrap())
                .unwrap()
        };

        assert!(vault.connections(&leaving).unwrap().is_empty());
        assert_eq!(vault.connections(&staying).unwrap().len(), 1);
        assert!(secret("den").is_none() && secret("loft").is_none());
        assert!(secret("attic").is_some());
    }
}

impl crate::App {
    pub async fn plex_discover_feed(
        &self,
    ) -> Result<Option<Vec<akaru_plex::DiscoverHub>>, MediaError> {
        self.load_plex_discover(false, false)
            .await
            .map(|result| result.map(|(hubs, _)| hubs))
    }

    pub async fn load_plex_discover(
        &self,
        refresh: bool,
        offline: bool,
    ) -> Result<Option<(Vec<akaru_plex::DiscoverHub>, bool)>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let id = &profile.profile.profile().id;
        let _fetch = media.plex_discover_fetch.lock().await;

        if profile.profile.cancellation().is_cancelled() {
            return Err(MediaError::ConnectionChanged);
        }

        let Some(token) = media.plex_discover_token(id)? else {
            return Ok(None);
        };
        let key = plex_discover_cache_key(id, &token);
        read_plex_feed(
            &media.plex_discover_cache,
            &key,
            refresh,
            offline,
            || async {
                let services = media.services(&profile.scope).await?;
                let result = tokio::time::timeout(
                    Duration::from_secs(25),
                    services.plex.discover_feed(&token),
                )
                .await
                .unwrap_or(Err(ServerError::Timeout));

                if profile.profile.cancellation().is_cancelled()
                    || media
                        .plex_discover_token(id)?
                        .is_none_or(|current| plex_discover_cache_key(id, &current) != key)
                {
                    return Err(MediaError::ConnectionChanged);
                }
                result.map_err(MediaError::from)
            },
        )
        .await
    }

    pub async fn plex_discover_artwork(&self, path: &str) -> Result<Option<Vec<u8>>, MediaError> {
        let (media, profile) = self.media_profile()?;

        let Some(token) = media.plex_discover_token(&profile.profile.profile().id)? else {
            return Ok(None);
        };
        let services = media.services(&profile.scope).await?;
        Ok(Some(services.plex.discover_artwork(&token, path).await?))
    }

    pub async fn plex_discover_image(
        &self,
        path: &str,
        size: ImageSize,
        offline: bool,
    ) -> Result<Option<CachedImage>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let id = &profile.profile.profile().id;

        let Some(token) = media.plex_discover_token(id)? else {
            return Ok(None);
        };
        let namespace = plex_discover_cache_key(id, &token);

        let image = media
            .images
            .load(&["plex-discover-v1", &namespace], path, size, || async {
                if offline {
                    return Err(MediaError::Server(ServerError::Connect));
                }

                let services = media.services(&profile.scope).await?;
                Ok::<_, MediaError>(services.plex.fetch_discover_artwork(&token, path).await?)
            })
            .await;
        match image {
            Ok(image) => Ok(Some(image)),
            Err(LoadError::Fetch(MediaError::Server(ServerError::Connect))) if offline => Ok(None),
            Err(LoadError::Fetch(error)) => Err(error),
            Err(LoadError::Image(error)) => Err(error.into()),
        }
    }
}

fn plex_discover_cache_key(profile: &ProfileId, token: &Token) -> String {
    let fingerprint = Sha256::digest(token.reveal().as_bytes());
    format!(
        "{}:{}",
        profile.as_str(),
        URL_SAFE_NO_PAD.encode(fingerprint)
    )
}

fn cached_plex_feed(
    cache: &ReadCache,
    key: &str,
    max_age: Duration,
) -> Option<Vec<akaru_plex::DiscoverHub>> {
    let bytes = cache.get(key, max_age)?;
    serde_json::from_slice(&bytes).ok()
}

async fn read_plex_feed<F>(
    cache: &ReadCache,
    key: &str,
    refresh: bool,
    offline: bool,
    fetch: impl FnOnce() -> F,
) -> Result<Option<(Vec<akaru_plex::DiscoverHub>, bool)>, MediaError>
where
    F: Future<Output = Result<Vec<akaru_plex::DiscoverHub>, MediaError>>,
{
    let cached = |age| cached_plex_feed(cache, key, age);

    if offline {
        return Ok(cached(PLEX_DISCOVER_STALE).map(|hubs| (hubs, true)));
    }
    if !refresh && let Some(hubs) = cached(PLEX_DISCOVER_FRESH) {
        return Ok(Some((hubs, false)));
    }
    match fetch().await {
        Ok(hubs) => {
            if !hubs.is_empty()
                && let Ok(json) = serde_json::to_vec(&hubs)
            {
                cache.put(key, json);
            }
            Ok(Some((hubs, false)))
        }
        Err(MediaError::Server(error))
            if !refresh
                && (error.is_transient_transport()
                    || matches!(
                        error,
                        ServerError::Status {
                            code: 429 | 500..=599
                        }
                    )) =>
        {
            cached(PLEX_DISCOVER_STALE)
                .map(|hubs| Some((hubs, true)))
                .ok_or_else(|| error.into())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod plex_cache_tests {
    use akaru_plex::DiscoverHub;

    use super::*;

    #[tokio::test]
    async fn plex_discover_reuses_saved_feeds_and_refreshes_only_the_selected_account() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.redb");
        let open = || {
            ReadCache::new(
                Arc::new(Store::open(&path).unwrap()),
                "test_feed_rows",
                "test_feed_index",
                PLEX_DISCOVER_STALE,
                4096,
            )
        };
        let profile = ProfileId::new("one");
        let old_account = plex_discover_cache_key(&profile, &Token::new("test-token-one"));
        let new_account = plex_discover_cache_key(&profile, &Token::new("test-token-two"));
        let different_profile =
            plex_discover_cache_key(&ProfileId::new("two"), &Token::new("test-token-one"));

        assert!(!old_account.contains("test-token-one"));

        let fetch = |name: &str| {
            std::future::ready(Ok(vec![DiscoverHub {
                name: name.into(),
                titles: Vec::new(),
            }]))
        };
        let unexpected = || async { panic!("saved or offline Plex feed must not make a request") };

        {
            let cache = open();

            read_plex_feed(&cache, &old_account, false, false, || fetch("saved"))
                .await
                .unwrap();
        }

        let cache = open();
        let saved = read_plex_feed(&cache, &old_account, false, false, unexpected)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(saved.0[0].name, "saved");
        assert!(!saved.1);

        for key in [&new_account, &different_profile] {
            assert!(
                read_plex_feed(&cache, key, false, true, unexpected)
                    .await
                    .unwrap()
                    .is_none()
            );
        }

        let refreshed = read_plex_feed(&cache, &old_account, true, false, || fetch("updated"))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(refreshed.0[0].name, "updated");

        let error = read_plex_feed(&cache, &old_account, true, false, || async {
            Err(MediaError::from(ServerError::Timeout))
        })
        .await;

        assert!(matches!(
            error,
            Err(MediaError::Server(ServerError::Timeout))
        ));

        let offline = read_plex_feed(&cache, &old_account, false, true, unexpected)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(offline.0[0].name, "updated");
        assert!(offline.1);
    }
}
