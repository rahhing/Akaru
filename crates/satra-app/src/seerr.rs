use std::{future::Future, sync::Arc};

use parking_lot::Mutex;
use satra_net::{ClientProfile, FetchError, server::ServerWire};
pub use satra_seerr::{
    Availability, Badge, Coverage, Credentials, Destination, Feed, ImageSize, MediaDetails,
    MediaInfo, MediaKind, MediaServerKind, MediaSummary, NewRequest, Permissions, Product,
    QualityProfile, RequestStatus, RequestSummary, RootFolder, SeasonChoice, SeasonSelection,
    SeerrError, Service, ServiceDetails, Tag, UserRequest, badge, movie_coverage, season_choices,
    tmdb_image,
};
use satra_seerr::{SeerrClient, SessionCookie};
use satra_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{App, MediaError, ProfileId, SecretError, SecretId, SecretStore, SecretValue};

const ACCOUNTS: TableSpec<&str, SeerrAccount> = TableSpec::new("seerr_accounts");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SignInMethod {
    Plex,
    Jellyfin,
    Emby,
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SeerrAccount {
    pub server: String,
    pub title: String,
    pub product: Product,
    pub method: SignInMethod,
    pub user_id: u32,
    pub display_name: Option<String>,
    pub permissions: Permissions,
    pub movie_4k: bool,
    pub series_4k: bool,
    pub partial_requests: bool,
}

impl Record for SeerrAccount {}

impl SeerrAccount {
    pub fn can_request(&self, kind: MediaKind) -> bool {
        self.permissions.can_request(kind)
    }

    pub fn can_request_4k(&self, kind: MediaKind) -> bool {
        let enabled = match kind {
            MediaKind::Movie => self.movie_4k,
            MediaKind::Show => self.series_4k,
        };

        self.permissions.can_request_4k(kind, enabled)
    }

    pub fn advanced(&self) -> bool {
        self.permissions.advanced()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeerrProbe {
    pub server: String,
    pub title: String,
    pub product: Product,
    pub methods: Vec<SignInMethod>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum SeerrSignIn {
    Plex,
    MediaServer {
        kind: MediaServerKind,
        username: String,
        password: String,
    },
    Local {
        email: String,
        password: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RequestOptions {
    pub details: MediaDetails,
    pub can_request: bool,
    pub can_request_4k: bool,
    pub partial_requests: bool,
    pub servers: Vec<Service>,
}

#[derive(Debug, thiserror::Error)]
pub enum SeerrAppError {
    #[error("select a profile first")]
    NoActiveProfile,
    #[error("the active profile changed")]
    ProfileChanged(ProfileId),
    #[error("Seerr is not connected for this profile")]
    NotConnected,
    #[error("sign in to a Plex server in Satra first, then connect Seerr with Plex")]
    PlexNotSignedIn,
    #[error("this Seerr server does not offer {0:?} sign-in")]
    MethodUnavailable(SignInMethod),
    #[error("the stored Seerr address {0:?} is not a URL")]
    StoredAddress(String),
    #[error(transparent)]
    Seerr(#[from] SeerrError),
    #[error("the Seerr account could not be stored")]
    Store(#[from] StoreError),
    #[error("the Seerr session could not be kept in the keyring")]
    Secret(#[from] SecretError),
    #[error("the Seerr session in the keyring is unreadable")]
    Vault(#[source] serde_json::Error),
    #[error("the Plex sign-in could not be read")]
    Media(#[from] MediaError),
    #[error("the HTTP client could not be built")]
    Client(#[source] FetchError),
    #[error("the Seerr worker stopped")]
    Worker(#[from] tokio::task::JoinError),
}

#[derive(Deserialize, Serialize)]
struct Vaulted {
    cookie: SessionCookie,
    credentials: Credentials,
}

struct Live {
    profile: ProfileId,
    account: SeerrAccount,
    credentials: Credentials,
    client: SeerrClient,
}

pub(crate) struct SeerrHub {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    wire: Mutex<Option<ServerWire>>,
    live: Mutex<Option<Arc<Live>>>,
}

impl SeerrHub {
    pub(crate) fn new(store: Arc<Store>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            store,
            secrets,
            wire: Mutex::new(None),
            live: Mutex::new(None),
        }
    }

    fn wire(&self) -> Result<ServerWire, SeerrAppError> {
        let mut wire = self.wire.lock();

        if let Some(wire) = wire.as_ref() {
            return Ok(wire.clone());
        }

        let built = ServerWire::new(ClientProfile::default()).map_err(SeerrAppError::Client)?;

        *wire = Some(built.clone());
        Ok(built)
    }

    fn account(&self, profile: &ProfileId) -> Result<Option<SeerrAccount>, StoreError> {
        let read = self.store.read()?;

        Ok(read
            .open_if_exists(&ACCOUNTS)?
            .map(|table| table.get(profile.as_str()))
            .transpose()?
            .flatten())
    }

    fn secret(profile: &ProfileId) -> Result<SecretId, SecretError> {
        SecretId::new(format!("seerr/{profile}"))
    }

    fn vaulted(&self, profile: &ProfileId) -> Result<Option<Vaulted>, SeerrAppError> {
        self.secrets
            .get(&Self::secret(profile)?)?
            .map(|value| serde_json::from_slice(value.expose()).map_err(SeerrAppError::Vault))
            .transpose()
    }

    fn keep(
        &self,
        profile: &ProfileId,
        account: &SeerrAccount,
        vaulted: &Vaulted,
    ) -> Result<(), SeerrAppError> {
        let encoded = serde_json::to_vec(vaulted).map_err(SeerrAppError::Vault)?;

        self.secrets
            .set(&Self::secret(profile)?, &SecretValue::new(encoded))?;

        let write = self.store.write()?;

        write.open(&ACCOUNTS)?.insert(profile.as_str(), account)?;
        write.commit()?;
        Ok(())
    }

    fn forget(&self, profile: &ProfileId) -> Result<(), SeerrAppError> {
        let write = self.store.write()?;

        write.open(&ACCOUNTS)?.remove(profile.as_str())?;
        write.commit()?;
        self.secrets.delete(&Self::secret(profile)?)?;
        self.live.lock().take();
        Ok(())
    }

    fn live(&self, profile: &ProfileId) -> Result<Arc<Live>, SeerrAppError> {
        if let Some(live) = self.live.lock().as_ref()
            && live.profile == *profile
        {
            return Ok(live.clone());
        }

        let account = self.account(profile)?.ok_or(SeerrAppError::NotConnected)?;
        let vaulted = self.vaulted(profile)?.ok_or(SeerrAppError::NotConnected)?;
        let base = Url::parse(&account.server)
            .map_err(|_| SeerrAppError::StoredAddress(account.server.clone()))?;

        let live = Arc::new(Live {
            profile: profile.clone(),
            client: SeerrClient::new(self.wire()?, base, Some(account.product))
                .with_session(vaulted.cookie),
            credentials: vaulted.credentials,
            account,
        });

        *self.live.lock() = Some(live.clone());
        Ok(live)
    }

    async fn renew(self: &Arc<Self>, live: &Live) -> Result<SeerrClient, SeerrAppError> {
        let session = live.client.sign_in(&live.credentials).await?;

        if session.user.id != live.account.user_id {
            return Err(SeerrError::CredentialsRejected.into());
        }

        let account = SeerrAccount {
            permissions: session.user.permissions,
            display_name: session.user.display_name,
            ..live.account.clone()
        };
        let vaulted = Vaulted {
            cookie: session.cookie.clone(),
            credentials: live.credentials.clone(),
        };
        let client = live.client.clone().with_session(session.cookie);

        let renewed = Arc::new(Live {
            profile: live.profile.clone(),
            account,
            credentials: live.credentials.clone(),
            client: client.clone(),
        });
        let hub = self.clone();

        tokio::task::spawn_blocking(move || {
            hub.keep(&renewed.profile, &renewed.account, &vaulted)?;
            *hub.live.lock() = Some(renewed);

            Ok::<_, SeerrAppError>(())
        })
        .await??;

        Ok(client)
    }
}

impl App {
    pub fn seerr_target(&self, key: &crate::TitleKey) -> Option<(MediaKind, u32)> {
        let tmdb = self.catalog_links(key).tmdb?;
        let kind = match tmdb.kind {
            crate::TmdbKind::Movie => MediaKind::Movie,
            crate::TmdbKind::Tv => MediaKind::Show,
        };

        Some((kind, tmdb.id))
    }

    fn seerr_profile(&self) -> Result<ProfileId, SeerrAppError> {
        self.active_profile()
            .map(|profile| profile.id)
            .ok_or(SeerrAppError::NoActiveProfile)
    }

    pub fn seerr_account(&self) -> Result<Option<SeerrAccount>, SeerrAppError> {
        let profile = self.seerr_profile()?;

        Ok(self.seerr.account(&profile)?)
    }

    pub async fn seerr_probe(&self, address: &str) -> Result<SeerrProbe, SeerrAppError> {
        let instance = SeerrClient::probe(&self.seerr.wire()?, address).await?;
        let settings = instance.settings;
        let mut methods = Vec::new();

        if settings.media_server_login {
            match settings.media_server {
                Some(MediaServerKind::Plex) => methods.push(SignInMethod::Plex),
                Some(MediaServerKind::Jellyfin) => methods.push(SignInMethod::Jellyfin),
                Some(MediaServerKind::Emby) => methods.push(SignInMethod::Emby),
                None => {}
            }
        }

        if settings.local_login {
            methods.push(SignInMethod::Local);
        }

        Ok(SeerrProbe {
            server: instance.base.to_string(),
            title: settings.application_title,
            product: settings.product,
            methods,
        })
    }

    pub async fn seerr_connect(
        &self,
        profile: ProfileId,
        address: &str,
        sign_in: SeerrSignIn,
    ) -> Result<SeerrAccount, SeerrAppError> {
        if self.seerr_profile()? != profile {
            return Err(SeerrAppError::ProfileChanged(profile));
        }

        let instance = SeerrClient::probe(&self.seerr.wire()?, address).await?;
        let settings = instance.settings;
        let (method, credentials) = match sign_in {
            SeerrSignIn::Plex => (
                SignInMethod::Plex,
                Credentials::Plex {
                    token: self.seerr_plex_token(&profile).await?,
                },
            ),
            SeerrSignIn::MediaServer {
                kind,
                username,
                password,
            } => (
                match kind {
                    MediaServerKind::Emby => SignInMethod::Emby,
                    MediaServerKind::Jellyfin | MediaServerKind::Plex => SignInMethod::Jellyfin,
                },
                Credentials::MediaServer {
                    kind,
                    username,
                    password,
                },
            ),
            SeerrSignIn::Local { email, password } => {
                (SignInMethod::Local, Credentials::Local { email, password })
            }
        };

        let offered = match method {
            SignInMethod::Local => settings.local_login,
            SignInMethod::Plex => {
                settings.media_server_login && settings.media_server == Some(MediaServerKind::Plex)
            }
            SignInMethod::Jellyfin | SignInMethod::Emby => {
                settings.media_server_login
                    && matches!(
                        settings.media_server,
                        Some(MediaServerKind::Jellyfin | MediaServerKind::Emby)
                    )
            }
        };

        if !offered {
            return Err(SeerrAppError::MethodUnavailable(method));
        }

        let client = SeerrClient::new(
            self.seerr.wire()?,
            instance.base.clone(),
            Some(settings.product),
        );
        let session = client.sign_in(&credentials).await?;
        let account = SeerrAccount {
            server: instance.base.to_string(),
            title: settings.application_title,
            product: settings.product,
            method,
            user_id: session.user.id,
            display_name: session.user.display_name,
            permissions: session.user.permissions,
            movie_4k: settings.movie_4k,
            series_4k: settings.series_4k,
            partial_requests: settings.partial_requests,
        };
        let vaulted = Vaulted {
            cookie: session.cookie,
            credentials,
        };
        let hub = self.seerr.clone();
        let stored = account.clone();

        tokio::task::spawn_blocking(move || {
            hub.live.lock().take();
            hub.keep(&profile, &stored, &vaulted)
        })
        .await??;

        Ok(account)
    }

    pub async fn seerr_disconnect(&self, profile: ProfileId) -> Result<(), SeerrAppError> {
        let hub = self.seerr.clone();
        let owner = profile.clone();

        let live = tokio::task::spawn_blocking(move || hub.live(&owner).ok()).await?;

        if let Some(live) = live {
            let _ = live.client.sign_out().await;
        }

        let hub = self.seerr.clone();

        tokio::task::spawn_blocking(move || hub.forget(&profile)).await?
    }

    pub async fn seerr_discover(&self, feed: Feed) -> Result<Vec<MediaSummary>, SeerrAppError> {
        self.with_seerr(move |client| async move { client.discover(feed, 1).await })
            .await
            .map(|page| page.results)
    }

    pub async fn seerr_search(&self, text: &str) -> Result<Vec<MediaSummary>, SeerrAppError> {
        let text = text.to_owned();

        self.with_seerr(move |client| {
            let text = text.clone();

            async move { client.search(&text, 1).await }
        })
        .await
        .map(|page| page.results)
    }

    pub async fn seerr_request_options(
        &self,
        kind: MediaKind,
        tmdb_id: u32,
    ) -> Result<RequestOptions, SeerrAppError> {
        let account = self.seerr_account()?.ok_or(SeerrAppError::NotConnected)?;
        let details = self
            .with_seerr(move |client| async move { client.details(kind, tmdb_id).await })
            .await?;
        let servers = if account.advanced() {
            self.with_seerr(move |client| async move { client.services(kind).await })
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Ok(RequestOptions {
            details,
            can_request: account.can_request(kind),
            can_request_4k: account.can_request_4k(kind),
            partial_requests: account.partial_requests,
            servers,
        })
    }

    pub async fn seerr_service(
        &self,
        kind: MediaKind,
        id: u32,
    ) -> Result<ServiceDetails, SeerrAppError> {
        self.with_seerr(move |client| async move { client.service(kind, id).await })
            .await
    }

    pub async fn seerr_request(
        &self,
        request: NewRequest,
    ) -> Result<RequestSummary, SeerrAppError> {
        self.with_seerr(move |client| {
            let request = request.clone();

            async move { client.request(&request).await }
        })
        .await
    }

    pub async fn seerr_my_requests(&self) -> Result<Vec<UserRequest>, SeerrAppError> {
        let user = self
            .seerr_account()?
            .ok_or(SeerrAppError::NotConnected)?
            .user_id;

        self.with_seerr(move |client| async move { client.user_requests(user).await })
            .await
    }

    pub async fn seerr_title(
        &self,
        kind: MediaKind,
        tmdb_id: u32,
    ) -> Result<MediaDetails, SeerrAppError> {
        self.with_seerr(move |client| async move { client.details(kind, tmdb_id).await })
            .await
    }

    pub async fn seerr_cancel(&self, request: u32) -> Result<(), SeerrAppError> {
        self.with_seerr(move |client| async move { client.cancel(request).await })
            .await
    }

    async fn seerr_plex_token(&self, profile: &ProfileId) -> Result<String, SeerrAppError> {
        let media = self.media.clone().ok_or(SeerrAppError::PlexNotSignedIn)?;
        let profile = profile.clone();

        tokio::task::spawn_blocking(move || media.plex_token(&profile))
            .await??
            .ok_or(SeerrAppError::PlexNotSignedIn)
    }

    async fn with_seerr<T, F, Fut>(&self, call: F) -> Result<T, SeerrAppError>
    where
        F: Fn(SeerrClient) -> Fut,
        Fut: Future<Output = Result<T, SeerrError>>,
    {
        let profile = self.seerr_profile()?;
        let hub = self.seerr.clone();

        let live = tokio::task::spawn_blocking(move || hub.live(&profile)).await??;

        match call(live.client.clone()).await {
            Err(SeerrError::SessionExpired) => {
                let client = self.seerr.renew(&live).await?;

                Ok(call(client).await?)
            }
            result => Ok(result?),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SeerrAccount, SignInMethod};
    use crate::seerr::{MediaKind, Permissions, Product};

    fn account(permissions: u64, series_4k: bool) -> SeerrAccount {
        SeerrAccount {
            server: "http://seerr.lan:5055/".into(),
            title: "Requests".into(),
            product: Product::Overseerr,
            method: SignInMethod::Local,
            user_id: 1,
            display_name: None,
            permissions: Permissions(permissions),
            movie_4k: false,
            series_4k,
            partial_requests: true,
        }
    }

    #[test]
    fn four_k_needs_both_the_server_setting_and_the_permission() {
        assert!(account(32 + 1024, true).can_request_4k(MediaKind::Show));
        assert!(!account(32 + 1024, true).can_request_4k(MediaKind::Movie));
        assert!(!account(32, true).can_request_4k(MediaKind::Show));
        assert!(account(2, true).can_request_4k(MediaKind::Show));
    }
}
