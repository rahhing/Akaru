use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    ANILIST_LOOPBACK_PATH, ANILIST_LOOPBACK_PORT, ANILIST_LOOPBACK_URL, AniListAuthError,
    TrackingError, TrackingProfile,
};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use parking_lot::Mutex;
use tokio::{
    net::TcpListener,
    sync::{Mutex as Turn, oneshot},
    time::{Instant, sleep, timeout_at},
};
use zeroize::Zeroizing;

use crate::browser::{self, BrowserError, Opened};

const PAGE: &str = include_str!("anilist-login.html");
const TOKEN_PATH: &str = "/anilist/token";
const MAX_FRAGMENT_BYTES: usize = 16 * 1024;
const RELEASE_ATTEMPTS: u32 = 10;
const RELEASE_WAIT: Duration = Duration::from_millis(100);
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("Akaru couldn’t listen for AniList’s reply on port {port}")]
    Listen {
        port: u16,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Tracking(#[from] TrackingError),
    #[error(transparent)]
    Browser(#[from] BrowserError),
    #[error("your browser didn’t open")]
    BrowserTask(#[source] tokio::task::JoinError),
    #[error("AniList didn’t answer in time. Try again")]
    Expired,
    #[error("connecting AniList stopped. Try again")]
    Stopped,
}

impl LoginError {
    pub fn advice(&self) -> &'static str {
        match self {
            Self::Listen { .. } => "Akaru couldn’t wait for AniList’s answer.",
            Self::Tracking(error) => tracking_advice(error),
            Self::Browser(_) | Self::BrowserTask(_) => "Your browser didn’t open.",
            Self::Expired => "AniList didn’t answer in time. Try again.",
            Self::Stopped => "The AniList sign-in was stopped.",
        }
    }
}

pub fn tracking_advice(error: &TrackingError) -> &'static str {
    match error {
        TrackingError::AniListAuth(
            AniListAuthError::TokenMissing
            | AniListAuthError::TokenType
            | AniListAuthError::TokenMalformed,
        ) => "That isn’t an AniList token. Copy the whole token and paste it again.",
        TrackingError::AniListAuth(
            AniListAuthError::TokenExpired | AniListAuthError::GrantExpired,
        ) => "That sign-in has expired. Try again.",
        TrackingError::AniListAuth(AniListAuthError::AuthorizationDenied) => {
            "AniList was told not to allow Akaru. Try again and choose Approve."
        }
        TrackingError::AniListAuth(AniListAuthError::ViewerRequest(_)) => {
            "AniList didn’t accept the sign-in. Check your connection and try again."
        }
        TrackingError::AniListAuth(AniListAuthError::Secrets(_)) => {
            "Your sign-in couldn’t be saved. Unlock your system’s password store and try again."
        }
        TrackingError::ProfileRequired | TrackingError::Closed(_) => "Choose a profile first.",
        TrackingError::Store(_) => "Your change couldn’t be saved. Try again.",
        _ => "AniList couldn’t be reached. Try again.",
    }
}

pub async fn sign_in(
    profile: Arc<TrackingProfile>,
    copied: impl FnOnce() + Send + 'static,
) -> Result<(), LoginError> {
    let grant = Arc::new(profile.anilist_login()?);
    let listener = listen().await?;
    let url = grant.url().to_string();
    let deadline = grant.deadline();

    let receiver = Receiver::start(listener, move |callback| {
        let profile = profile.clone();
        let grant = grant.clone();

        async move { profile.anilist_complete(&grant, &callback).await }
    })?;

    let opened = tokio::task::spawn_blocking(move || browser::open_sign_in(&url))
        .await
        .map_err(LoginError::BrowserTask)??;

    if opened == Opened::Copied {
        copied();
    }

    let answer = receiver.finish(deadline).await;

    browser::close_sign_in();

    answer
}

async fn listen() -> Result<TcpListener, LoginError> {
    let mut attempts = 0;

    loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, ANILIST_LOOPBACK_PORT)).await {
            Ok(listener) => return Ok(listener),
            Err(source) if source.kind() == ErrorKind::AddrInUse && attempts < RELEASE_ATTEMPTS => {
                attempts += 1;
                sleep(RELEASE_WAIT).await;
            }
            Err(source) => {
                return Err(LoginError::Listen {
                    port: ANILIST_LOOPBACK_PORT,
                    source,
                });
            }
        }
    }
}

struct Receiver {
    finished: oneshot::Receiver<Result<(), TrackingError>>,
    _close: oneshot::Sender<()>,
}

struct Callback<C> {
    complete: C,
    authority: String,
    turn: Turn<()>,
    outcome: Mutex<Option<oneshot::Sender<Result<(), TrackingError>>>>,
}

impl Receiver {
    fn start<C, F>(listener: TcpListener, complete: C) -> Result<Self, LoginError>
    where
        C: Fn(Zeroizing<String>) -> F + Send + Sync + 'static,
        F: Future<Output = Result<(), TrackingError>> + Send + 'static,
    {
        let address = listener.local_addr().map_err(|source| LoginError::Listen {
            port: ANILIST_LOOPBACK_PORT,
            source,
        })?;
        let (outcome, finished) = oneshot::channel();
        let (close, closing) = oneshot::channel::<()>();

        let callback = Arc::new(Callback {
            complete,
            authority: authority(address),
            turn: Turn::new(()),
            outcome: Mutex::new(Some(outcome)),
        });
        let router = Router::new()
            .route(ANILIST_LOOPBACK_PATH, get(page::<C>))
            .route(TOKEN_PATH, post(token::<C, F>))
            .layer(DefaultBodyLimit::max(MAX_FRAGMENT_BYTES))
            .with_state(callback);

        tokio::spawn(async move {
            let _result = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = closing.await;
                })
                .await;
        });

        Ok(Self {
            finished,
            _close: close,
        })
    }

    async fn finish(self, deadline: Instant) -> Result<(), LoginError> {
        match timeout_at(deadline, self.finished).await {
            Err(_) => Err(LoginError::Expired),
            Ok(Err(_)) => Err(LoginError::Stopped),
            Ok(Ok(result)) => result.map_err(LoginError::from),
        }
    }
}

async fn page<C>(State(callback): State<Arc<Callback<C>>>, headers: HeaderMap) -> Response {
    if !callback.addressed(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }

    let mut response = Html(PAGE).into_response();

    let headers = response.headers_mut();

    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );

    response
}

async fn token<C, F>(
    State(callback): State<Arc<Callback<C>>>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode
where
    C: Fn(Zeroizing<String>) -> F,
    F: Future<Output = Result<(), TrackingError>>,
{
    if !callback.addressed(&headers) || !callback.same_origin(&headers) {
        return StatusCode::FORBIDDEN;
    }

    let Ok(fragment) = str::from_utf8(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    let url = Zeroizing::new(format!("{ANILIST_LOOPBACK_URL}#{fragment}"));
    let _turn = callback.turn.lock().await;

    if callback.outcome.lock().is_none() {
        return StatusCode::GONE;
    }

    let result = (callback.complete)(url).await;
    let status = match &result {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(error) if error.is_foreign_anilist_callback() => return StatusCode::BAD_REQUEST,
        Err(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };

    if let Some(outcome) = callback.outcome.lock().take() {
        let _ = outcome.send(result);
    }

    status
}

impl<C> Callback<C> {
    fn addressed(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::HOST)
            .and_then(|host| host.to_str().ok())
            .is_some_and(|host| host == self.authority)
    }

    fn same_origin(&self, headers: &HeaderMap) -> bool {
        headers.get(header::ORIGIN).is_none_or(|origin| {
            origin
                .to_str()
                .is_ok_and(|origin| origin.strip_prefix("http://") == Some(self.authority.as_str()))
        })
    }
}

fn authority(address: SocketAddr) -> String {
    format!("{}:{}", address.ip(), address.port())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddr, TcpStream},
        sync::Arc,
    };

    use akaru_app::{ANILIST_LOOPBACK_URL, AniListAuthError, TrackingError};
    use parking_lot::Mutex;
    use tokio::{
        net::TcpListener,
        runtime::{Builder, Runtime},
        time::Instant,
    };

    use super::{LoginError, Receiver, authority};

    struct Harness {
        runtime: Runtime,
        address: SocketAddr,
        receiver: Receiver,
        received: Arc<Mutex<Vec<String>>>,
    }

    impl Harness {
        fn start(outcomes: Vec<Result<(), TrackingError>>) -> Self {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let outcomes = Arc::new(Mutex::new(VecDeque::from(outcomes)));
            let received = Arc::new(Mutex::new(Vec::new()));

            let recorded = received.clone();
            let (address, receiver) = runtime.block_on(async move {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                let address = listener.local_addr().unwrap();
                let receiver = Receiver::start(listener, move |callback| {
                    recorded.lock().push(callback.to_string());

                    let outcome = outcomes.lock().pop_front().unwrap();

                    async move { outcome }
                })
                .unwrap();

                (address, receiver)
            });

            Self {
                runtime,
                address,
                receiver,
                received,
            }
        }

        fn authority(&self) -> String {
            authority(self.address)
        }

        fn send(&self, raw: &str) -> (u16, String) {
            let mut stream = TcpStream::connect(self.address).unwrap();
            let mut response = String::new();

            stream.write_all(raw.as_bytes()).unwrap();
            stream.read_to_string(&mut response).unwrap();

            (response[9..12].parse().unwrap(), response)
        }

        fn page(&self, host: &str) -> (u16, String) {
            self.send(&format!(
                "GET /anilist HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
            ))
        }

        fn post(&self, origin: &str, fragment: &str) -> u16 {
            let host = self.authority();

            self.send(&format!(
                "POST /anilist/token HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{fragment}",
                fragment.len()
            ))
            .0
        }

        fn finish(self, deadline: Instant) -> Result<(), LoginError> {
            self.runtime.block_on(self.receiver.finish(deadline))
        }
    }

    fn later() -> Instant {
        Instant::now() + std::time::Duration::from_secs(30)
    }

    #[test]
    fn the_page_answers_only_at_its_own_address() {
        let harness = Harness::start(Vec::new());

        let (status, response) = harness.page(&harness.authority());
        let (rebound, _) = harness.page("attacker.example");

        assert_eq!(status, 200);
        assert!(
            response
                .to_ascii_lowercase()
                .contains("content-security-policy: default-src 'none'")
        );
        assert!(response.contains("fetch(\"/anilist/token\""));
        assert_eq!(rebound, 403);
    }

    #[test]
    fn forged_callbacks_leave_the_sign_in_waiting() {
        let harness = Harness::start(vec![
            Err(TrackingError::AniListAuth(AniListAuthError::StateMismatch)),
            Ok(()),
        ]);
        let origin = format!("http://{}", harness.authority());

        let cross_site = harness.post("https://attacker.example", "state=x");
        let forged = harness.post(&origin, "state=forged");
        let genuine = harness.post(&origin, "access_token=t&state=s");
        let repeated = harness.post(&origin, "access_token=t&state=s");
        let received = harness.received.lock().clone();

        assert_eq!(cross_site, 403);
        assert_eq!(forged, 400);
        assert_eq!(genuine, 204);
        assert_eq!(repeated, 410);
        assert_eq!(
            received,
            [
                format!("{ANILIST_LOOPBACK_URL}#state=forged"),
                format!("{ANILIST_LOOPBACK_URL}#access_token=t&state=s"),
            ]
        );
        assert!(harness.finish(later()).is_ok());
    }

    #[test]
    fn a_declined_sign_in_ends_with_its_reason() {
        let harness = Harness::start(vec![Err(TrackingError::AniListAuth(
            AniListAuthError::AuthorizationDenied,
        ))]);
        let origin = format!("http://{}", harness.authority());

        let status = harness.post(&origin, "error=access_denied&state=s");

        assert_eq!(status, 422);
        assert!(matches!(
            harness.finish(later()),
            Err(LoginError::Tracking(TrackingError::AniListAuth(
                AniListAuthError::AuthorizationDenied
            )))
        ));
    }

    #[test]
    fn a_wrong_token_gets_plain_advice() {
        let malformed = TrackingError::AniListAuth(AniListAuthError::TokenMalformed);
        let advice = LoginError::Tracking(malformed).advice();

        assert!(advice.contains("isn’t an AniList token"));
        assert!(advice.ends_with('.'));
    }

    #[test]
    fn an_unanswered_sign_in_expires() {
        let harness = Harness::start(Vec::new());

        assert!(matches!(
            harness.finish(Instant::now()),
            Err(LoginError::Expired)
        ));
    }
}
