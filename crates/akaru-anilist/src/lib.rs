mod api;
mod auth;
mod cache;
mod graphql;
mod model;
mod net;
mod progress;
mod sync;

use std::sync::Arc;

use akaru_secrets::{SecretId, SecretStore};
use akaru_store::{ReadCache, Store, StoreError};
use akaru_types::{AniListId, ProfileId, Timestamp};
pub use api::{AiringFilter, Bounds, BrowseFacets, BrowseFilter, Favourite, Page};
pub use auth::{
    Account, AuthConfig, AuthError, AuthState, ImplicitGrant, LOOPBACK_PATH, LOOPBACK_PORT,
    LOOPBACK_URL, PIN_REDIRECT_URL, SignInReason,
};
pub use cache::{CollectionSnapshot, ListScope, OperationId, RefreshReason};
pub use graphql::*;
pub use model::{AdvancedScore, EntryPatch, ListDate, ListEntry, ListKey, ListMedia};
pub use net::{
    Availability, GraphIssue, NetworkEvent, RateLimit, RequestError, discover_document,
    rate_limit_status,
};
pub use progress::{
    PlaybackSample, PlaybackSession, ProgressDecision, ProgressTarget, ReadingProgress,
    ReadingUnit, RewatchMode, WatchThreshold, unwatched,
};
pub use sync::{
    Conflict, EntryRelations, Maintenance, OperationOutcome, PlaybackOutcome, ReplayReport,
};
use tokio::{
    sync::{Mutex, broadcast},
    time::Instant,
};

use crate::{
    auth::{Auth, Token},
    cache::Lists,
    net::Transport,
    sync::ReplaySchedule,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("couldn’t save your AniList changes. Try again")]
    Store(#[from] StoreError),
    #[error("connect AniList first")]
    NoAccount,
    #[error("your AniList sign-in has expired. Connect AniList again")]
    NeedsSignIn { reason: SignInReason },
    #[error("AniList media ID {id} is not a positive GraphQL Int")]
    InvalidMediaId { id: AniListId },
    #[error("AniList returned or received an invalid ID {id}")]
    InvalidRemoteId { id: i32 },
    #[error("timestamp {timestamp:?} is outside the AniList GraphQL Int range")]
    TimestampOutOfRange { timestamp: Timestamp },
    #[error("AniList entry owner {found} differs from requested owner {expected}")]
    UnexpectedEntryUser { expected: i32, found: i32 },
    #[error("AniList entry {found:?} differs from requested entry {expected:?}")]
    UnexpectedEntry { expected: ListKey, found: ListKey },
    #[error("AniList returned the wrong media type for list entry {id}")]
    UnexpectedMediaKind {
        id: AniListId,
        expected: MediaKind,
        found: MediaKind,
    },
    #[error("AniList returned too many collection chunks")]
    CollectionChunkLimit,
    #[error("AniList returned an entry without a list ID for deletion")]
    MissingDeletionId,
    #[error("AniList didn’t remove this title from your list. Try again")]
    DeleteRejected,
    #[error("the score must be from 0 to 100")]
    ScoreOutOfRange { found: u8 },
    #[error("AniList counter {field} value {value} exceeds GraphQL Int")]
    CounterOutOfRange { field: &'static str, value: u32 },
    #[error("AniList advanced score {found} for {category} is outside 0–100")]
    AdvancedScoreOutOfRange { category: String, found: f64 },
    #[error("AniList advanced scoring is unavailable for {kind:?}")]
    AdvancedScoringUnavailable { kind: MediaKind },
    #[error("AniList advanced score categories differ from configured categories")]
    AdvancedScoreCategories {
        expected: Vec<String>,
        found: Vec<String>,
    },
    #[error("AniList operation sequence exhausted")]
    OperationSequenceExhausted,
}

pub struct AniList {
    pub(crate) transport: Transport,
    pub(crate) auth: Auth,
    pub(crate) sync: Mutex<ReplaySchedule>,
    public_cache: ReadCache,
    public_fetch: [Mutex<()>; 16],
    lists: Lists,
}

impl AniList {
    pub fn new(
        profile: ProfileId,
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, Error> {
        Self::with_transport(profile, store, secrets, Transport::production()?)
    }

    pub fn with_client(
        profile: ProfileId,
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
        endpoint: String,
        client: akaru_net::ScopedClient,
    ) -> Result<Self, Error> {
        Self::with_transport(
            profile,
            store,
            secrets,
            Transport::with_client(endpoint, client),
        )
    }

    fn with_transport(
        profile: ProfileId,
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
        transport: Transport,
    ) -> Result<Self, Error> {
        let secret =
            SecretId::new(format!("anilist/{}", profile.as_str())).map_err(AuthError::Secrets)?;

        Ok(Self {
            transport,
            auth: Auth::load(secrets, secret)?,
            sync: Mutex::default(),
            public_cache: ReadCache::new(
                store.clone(),
                "anilist_public_cache_v1",
                "anilist_public_cache_index_v1",
                std::time::Duration::from_secs(30 * 86400),
                32 * 1024 * 1024,
            ),
            public_fetch: std::array::from_fn(|_| Mutex::default()),
            lists: Lists::new(profile, store),
        })
    }

    pub fn network_events(&self) -> broadcast::Receiver<NetworkEvent> {
        self.transport.events()
    }

    pub fn availability(&self) -> Availability {
        self.transport.availability()
    }

    pub fn rate_limit_until(&self) -> Option<Instant> {
        self.transport.blocked_until()
    }

    fn account_and_token(&self) -> Result<(Account, Arc<Token>), Error> {
        self.auth.token().ok_or_else(|| match self.auth.state() {
            AuthState::NeedsSignIn { reason, .. } => Error::NeedsSignIn { reason },
            _ => Error::NoAccount,
        })
    }

    fn account_id(&self) -> Result<i32, Error> {
        match self.auth.state() {
            AuthState::SignedIn { account, .. } | AuthState::NeedsSignIn { account, .. } => {
                Ok(account.user_id)
            }
            AuthState::Local => Err(Error::NoAccount),
        }
    }
}

#[cfg(test)]
mod tests;
