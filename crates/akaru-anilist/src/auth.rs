use std::{sync::Arc, time::Duration};

use akaru_secrets::{SecretError, SecretId, SecretStore, SecretValue};
use akaru_types::Timestamp;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use url::{Url, form_urlencoded};

use crate::{AniList, RequestError, ScoreFormat, Viewer};

pub const LOOPBACK_PORT: u16 = 43230;
pub const LOOPBACK_PATH: &str = "/anilist";
pub const LOOPBACK_URL: &str = "http://127.0.0.1:43230/anilist";
pub const PIN_REDIRECT_URL: &str = "https://anilist.co/api/v2/oauth/pin";
const AUTHORIZE_URL: &str = "https://anilist.co/api/v2/oauth/authorize";
const GRANT_LIFETIME: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthConfig {
    pub client_id: String,
    pub pin_client_id: Option<String>,
}

pub struct ImplicitGrant {
    url: Url,
    state: String,
    created: Instant,
}

impl ImplicitGrant {
    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn deadline(&self) -> Instant {
        self.created + GRANT_LIFETIME
    }
}

impl AuthConfig {
    pub fn implicit_grant(&self) -> Result<ImplicitGrant, AuthError> {
        let mut random = [0; 32];

        getrandom::fill(&mut random).map_err(AuthError::Random)?;

        let state = URL_SAFE_NO_PAD.encode(random);
        let mut url = authorize_url(&self.client_id)?;

        url.query_pairs_mut().append_pair("state", &state);

        Ok(ImplicitGrant {
            url,
            state,
            created: Instant::now(),
        })
    }

    pub fn pin_url(&self) -> Result<Url, AuthError> {
        authorize_url(self.pin_client_id.as_deref().unwrap_or(&self.client_id))
    }
}

fn authorize_url(client_id: &str) -> Result<Url, AuthError> {
    let client_id = client_id.trim();

    if client_id.is_empty() {
        return Err(AuthError::ClientIdMissing);
    }

    if !client_id.bytes().all(|byte| byte.is_ascii_digit())
        || client_id.bytes().all(|byte| byte == b'0')
    {
        return Err(AuthError::ClientIdInvalid);
    }

    let mut url = Url::parse(AUTHORIZE_URL).map_err(AuthError::AuthorizationUrl)?;

    // AniList's implicit flow uses the redirect registered for this client ID.
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "token");

    Ok(url)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Account {
    pub user_id: i32,
    pub name: String,
    pub score_format: ScoreFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInReason {
    Expired,
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthState {
    Local,
    SignedIn {
        account: Account,
        expires_at: Timestamp,
    },
    NeedsSignIn {
        account: Account,
        reason: SignInReason,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("configure an AniList client ID first")]
    ClientIdMissing,
    #[error("the AniList client ID must be a positive numeric identifier")]
    ClientIdInvalid,
    #[error("couldn’t prepare the AniList sign-in. Try again")]
    AuthorizationUrl(#[source] url::ParseError),
    #[error("couldn’t prepare the AniList sign-in. Try again")]
    Random(#[source] getrandom::Error),
    #[error("the AniList sign-in took too long. Start it again")]
    GrantExpired,
    #[error("AniList’s answer couldn’t be read. Start the sign-in again")]
    CallbackUrl(#[source] url::ParseError),
    #[error("AniList’s answer couldn’t be read. Start the sign-in again")]
    CallbackMismatch,
    #[error("AniList’s answer couldn’t be read. Start the sign-in again")]
    CallbackFragmentMissing,
    #[error("AniList’s answer couldn’t be read. Start the sign-in again")]
    CallbackParameterRepeated { field: &'static str },
    #[error("this answer belongs to another sign-in. Start the AniList sign-in again")]
    StateMismatch,
    #[error("AniList didn’t allow the sign-in. Try again")]
    AuthorizationDenied,
    #[error("AniList didn’t finish the sign-in. Try again")]
    TokenMissing,
    #[error("AniList didn’t finish the sign-in. Try again")]
    TokenType,
    #[error("AniList didn’t finish the sign-in. Try again")]
    TokenMalformed,
    #[error("your AniList sign-in has expired. Connect AniList again")]
    TokenExpired,
    #[error("AniList didn’t finish the sign-in. Try again")]
    CallbackExpiry,
    #[error("AniList didn’t say whose account this is. Try again")]
    ViewerMissing,
    #[error("couldn’t check your AniList account. Try again")]
    ViewerRequest(#[from] RequestError),
    #[error(
        "couldn’t save or read your AniList sign-in. Unlock your system’s password store and try again"
    )]
    Secrets(#[from] SecretError),
    #[error("your saved AniList sign-in can’t be read. Connect AniList again")]
    CredentialDecode(#[source] serde_json::Error),
    #[error("couldn’t save your AniList sign-in. Try again")]
    CredentialEncode(#[source] serde_json::Error),
    #[error("your saved AniList sign-in can’t be read. Connect AniList again")]
    CredentialInvalid,
}

impl AuthError {
    pub fn is_foreign_callback(&self) -> bool {
        matches!(
            self,
            Self::CallbackUrl(_)
                | Self::CallbackMismatch
                | Self::CallbackFragmentMissing
                | Self::CallbackParameterRepeated { .. }
                | Self::StateMismatch
        )
    }
}

struct Credential {
    account: Account,
    token: Option<Arc<Token>>,
    reason: Option<SignInReason>,
}

#[derive(Deserialize, Serialize)]
struct StoredCredential<'a> {
    account: Account,
    token: Option<&'a str>,
    expires_at: Option<Timestamp>,
    reason: Option<SignInReason>,
}

pub(crate) struct Token {
    pub value: SecretValue,
    expires_at: Timestamp,
}

impl Token {
    fn new(value: &str, advertised: Option<u64>) -> Result<Self, AuthError> {
        let value = value.trim();
        let now = Timestamp::now();
        let expires_at = jwt_expiry(value)?;

        let expires_at = advertised.map_or(expires_at, |seconds| {
            let millis = i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX);
            expires_at.min(Timestamp::from_unix_millis(
                now.unix_millis().saturating_add(millis),
            ))
        });

        if expires_at <= now {
            return Err(AuthError::TokenExpired);
        }

        Ok(Self {
            value: SecretValue::new(value.as_bytes().to_vec()),
            expires_at,
        })
    }

    fn from_callback(grant: &ImplicitGrant, callback: &str) -> Result<Self, AuthError> {
        if grant.created.elapsed() > GRANT_LIFETIME {
            return Err(AuthError::GrantExpired);
        }

        let callback = Url::parse(callback).map_err(AuthError::CallbackUrl)?;

        if callback.scheme() != "http"
            || callback.host_str() != Some("127.0.0.1")
            || callback.port() != Some(LOOPBACK_PORT)
            || callback.path() != LOOPBACK_PATH
            || callback.query().is_some()
            || !callback.username().is_empty()
            || callback.password().is_some()
        {
            return Err(AuthError::CallbackMismatch);
        }

        let fragment = callback
            .fragment()
            .ok_or(AuthError::CallbackFragmentMissing)?;
        let params: Vec<_> = form_urlencoded::parse(fragment.as_bytes()).collect();
        let find = |field: &'static str| {
            let mut values = params
                .iter()
                .filter(|(key, _)| key == field)
                .map(|(_, value)| value.as_ref());

            let value = values.next();

            if values.next().is_some() {
                return Err(AuthError::CallbackParameterRepeated { field });
            }

            Ok(value)
        };

        if find("state")? != Some(grant.state.as_str()) {
            return Err(AuthError::StateMismatch);
        }

        if find("error")?.is_some() {
            return Err(AuthError::AuthorizationDenied);
        }

        if find("token_type")?.is_some_and(|kind| !kind.eq_ignore_ascii_case("bearer")) {
            return Err(AuthError::TokenType);
        }

        let expiry = find("expires_in")?
            .map(str::parse::<u64>)
            .transpose()
            .map_err(|_| AuthError::CallbackExpiry)?;

        Self::new(
            find("access_token")?.ok_or(AuthError::TokenMissing)?,
            expiry,
        )
    }
}

fn jwt_expiry(value: &str) -> Result<Timestamp, AuthError> {
    #[derive(Deserialize)]
    struct Claims {
        exp: i64,
    }

    let mut segments = value.split('.');

    let [Some(header), Some(payload), Some(signature), None] = [
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ] else {
        return Err(AuthError::TokenMalformed);
    };

    let valid_segment = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };

    if ![header, payload, signature].into_iter().all(valid_segment) {
        return Err(AuthError::TokenMalformed);
    }

    let payload = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| AuthError::TokenMalformed)?;
    let claims: Claims = serde_json::from_slice(&payload).map_err(|_| AuthError::TokenMalformed)?;
    let millis = claims
        .exp
        .checked_mul(1000)
        .ok_or(AuthError::TokenMalformed)?;

    Ok(Timestamp::from_unix_millis(millis))
}

pub(crate) struct Auth {
    store: Arc<dyn SecretStore>,
    id: SecretId,
    credential: Mutex<Option<Credential>>,
}

impl Auth {
    pub fn load(store: Arc<dyn SecretStore>, id: SecretId) -> Result<Self, AuthError> {
        let credential = store
            .get(&id)?
            .map(|value| {
                let stored: StoredCredential<'_> =
                    serde_json::from_slice(value.expose()).map_err(AuthError::CredentialDecode)?;

                let token = match (stored.token, stored.expires_at, stored.reason) {
                    (Some(token), Some(expires_at), None) => Some(Arc::new(Token {
                        value: SecretValue::new(token.as_bytes().to_vec()),
                        expires_at,
                    })),
                    (None, None, Some(_)) => None,
                    _ => return Err(AuthError::CredentialInvalid),
                };

                Ok(Credential {
                    account: stored.account,
                    token,
                    reason: stored.reason,
                })
            })
            .transpose()?;

        Ok(Self {
            store,
            id,
            credential: Mutex::new(credential),
        })
    }

    pub fn state(&self) -> AuthState {
        let guard = self.credential.lock();

        let Some(credential) = guard.as_ref() else {
            return AuthState::Local;
        };

        if let Some(token) = &credential.token
            && token.expires_at > Timestamp::now()
        {
            return AuthState::SignedIn {
                account: credential.account.clone(),
                expires_at: token.expires_at,
            };
        }

        AuthState::NeedsSignIn {
            account: credential.account.clone(),
            reason: credential.reason.unwrap_or(SignInReason::Expired),
        }
    }

    pub fn token(&self) -> Option<(Account, Arc<Token>)> {
        let guard = self.credential.lock();
        let credential = guard.as_ref()?;
        let token = credential.token.as_ref()?;

        (token.expires_at > Timestamp::now()).then(|| (credential.account.clone(), token.clone()))
    }

    fn bind(&self, account: Account, token: Token) -> Result<(), AuthError> {
        let credential = Credential {
            account,
            token: Some(Arc::new(token)),
            reason: None,
        };
        let mut guard = self.credential.lock();

        self.persist(&credential)?;
        *guard = Some(credential);

        Ok(())
    }

    pub fn revoke(&self, used: &Arc<Token>) -> Result<(), AuthError> {
        let mut guard = self.credential.lock();

        if let Some(credential) = guard.as_mut()
            && credential
                .token
                .as_ref()
                .is_some_and(|token| Arc::ptr_eq(token, used))
        {
            credential.token = None;
            credential.reason = Some(SignInReason::Revoked);
            self.persist(credential)?;
        }

        Ok(())
    }

    fn persist(&self, credential: &Credential) -> Result<(), AuthError> {
        let token = credential.token.as_ref();
        let stored = StoredCredential {
            account: credential.account.clone(),
            token: token
                .map(|token| str::from_utf8(token.value.expose()))
                .transpose()
                .map_err(|_| AuthError::CredentialInvalid)?,
            expires_at: token.map(|token| token.expires_at),
            reason: credential.reason,
        };

        let bytes = serde_json::to_vec(&stored).map_err(AuthError::CredentialEncode)?;

        self.store.set(&self.id, &SecretValue::new(bytes))?;

        Ok(())
    }

    fn clear(&self) -> Result<(), AuthError> {
        let mut guard = self.credential.lock();

        self.store.delete(&self.id)?;
        *guard = None;

        Ok(())
    }
}

impl AniList {
    pub fn auth_state(&self) -> AuthState {
        self.auth.state()
    }

    pub async fn finish_implicit(
        &self,
        grant: &ImplicitGrant,
        callback: &str,
    ) -> Result<Viewer, AuthError> {
        self.bind_token(Token::from_callback(grant, callback)?)
            .await
    }

    pub async fn sign_in_with_pin(&self, pin: &str) -> Result<Viewer, AuthError> {
        self.bind_token(Token::new(pin, None)?).await
    }

    async fn bind_token(&self, token: Token) -> Result<Viewer, AuthError> {
        let mut schedule = self.sync.lock().await;
        let viewer = self.validate_token(&token).await?;

        if viewer.id <= 0 {
            return Err(AuthError::ViewerMissing);
        }

        let account = Account {
            user_id: viewer.id,
            name: viewer.name.clone(),
            score_format: viewer
                .media_list_options
                .as_ref()
                .and_then(|options| options.score_format)
                .unwrap_or_default(),
        };

        self.auth.bind(account, token)?;
        schedule.clear(viewer.id);

        Ok(viewer)
    }

    pub async fn sign_out(&self) -> Result<(), AuthError> {
        let _sync = self.sync.lock().await;

        self.auth.clear()
    }
}
