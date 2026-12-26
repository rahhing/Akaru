use std::{
    collections::VecDeque,
    num::NonZeroU32,
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_net::{
    ClientProfile, FetchError, FetchRequest, FetchResponse, RedirectMode, RetryAfter, ScopedClient,
};
use akaru_secrets::SecretValue;
use cynic::{GraphQlErrorPathSegment, Operation, QueryBuilder};
use governor::{
    Quota, RateLimiter,
    clock::Clock,
    middleware::NoOpMiddleware,
    nanos::Nanos,
    state::{InMemoryState, NotKeyed},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{
    sync::{broadcast, watch},
    time::{Instant, sleep, sleep_until},
};

use crate::graphql::Probe;

const ENDPOINT: &str = "https://graphql.anilist.co";
const FALLBACK_COOLDOWN: Duration = Duration::from_secs(60);
const FAILURE_WINDOW: Duration = Duration::from_secs(30);
const FAILURE_LIMIT: usize = 4;
const PROBE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkEvent {
    RateLimited { until: Instant },
    Unavailable { probe_at: Instant },
    Available,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimit {
    pub started: Instant,
    pub until: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable { probe_at: Instant },
}

#[derive(Clone, Debug, Deserialize)]
pub struct GraphIssue {
    pub message: String,
    pub status: Option<u16>,
    pub path: Option<Vec<GraphQlErrorPathSegment>>,
    extensions: Option<IssueExtensions>,
}

#[derive(Clone, Debug, Deserialize)]
struct IssueExtensions {
    status: Option<u16>,
}

impl GraphIssue {
    pub fn status(&self) -> Option<u16> {
        self.status
            .or(self.extensions.as_ref().and_then(|value| value.status))
    }

    fn is_unauthorized(&self) -> bool {
        self.status() == Some(401)
            || [
                "invalid token",
                "invalid access token",
                "token is invalid",
                "access token is invalid",
                "token expired",
                "expired token",
                "unauthenticated",
                "unauthorized",
            ]
            .iter()
            .any(|message| {
                self.message
                    .trim()
                    .trim_end_matches('.')
                    .eq_ignore_ascii_case(message)
            })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("couldn’t reach AniList. Check your connection and try again")]
    Fetch(#[from] FetchError),
    #[error("couldn’t send this to AniList. Try again")]
    Encode(#[source] serde_json::Error),
    #[error("couldn’t read AniList’s answer. Try again")]
    Decode(#[source] serde_json::Error),
    #[error("couldn’t send this to AniList. Try again")]
    Build(#[from] cynic::OperationBuildError),
    #[error("AniList had a problem. Try again later")]
    Http { status: u16 },
    #[error("AniList didn’t accept the request. Try again later")]
    GraphQl { issues: Vec<GraphIssue> },
    #[error("connect AniList again to continue")]
    Unauthorized,
    #[error("AniList is busy. Try again in a minute")]
    RateLimited { until: Instant },
    #[error("AniList isn’t available right now. Try again soon")]
    Unavailable { probe_at: Instant },
    #[error("AniList’s answer was incomplete. Try again")]
    MissingData { operation: &'static str },
    #[error("the AniList access token cannot be encoded as an authorization header")]
    InvalidCredentials,
    #[error("could not expand the checked batch query")]
    BatchQuery,
}

impl RequestError {
    pub(crate) fn is_not_found(&self) -> bool {
        matches!(self, Self::GraphQl { issues } if !issues.is_empty() && issues.iter().all(|issue| issue.status() == Some(404)))
    }

    pub(crate) fn is_rejected_write(&self) -> bool {
        matches!(
            self,
            Self::Http {
                status: 400 | 404 | 422
            }
        ) || matches!(self, Self::GraphQl { issues } if !issues.is_empty()
                && issues.iter().all(|issue| matches!(issue.status(), Some(400 | 403 | 404 | 422))))
    }

    pub(crate) fn allows_cached_public_data(&self) -> bool {
        self.is_connectivity_failure()
            || matches!(self, Self::RateLimited { .. } | Self::Unavailable { .. })
    }

    fn is_connectivity_failure(&self) -> bool {
        matches!(
            self,
            Self::Http { status: 500..=599 }
                | Self::Fetch(
                    FetchError::Transport { .. } | FetchError::Timeout { .. } | FetchError::Closed
                )
        ) || matches!(self, Self::GraphQl { issues } if issues.iter().any(|issue| matches!(issue.status(), Some(500..=599))))
    }
}

#[derive(Deserialize)]
struct Envelope {
    data: Option<Value>,
    errors: Option<Vec<GraphIssue>>,
}

#[derive(Clone)]
pub(crate) struct Transport {
    http: ScopedClient,
    endpoint: Arc<str>,
    gate: Arc<Gate>,
}

impl Transport {
    pub fn production() -> Result<Self, RequestError> {
        Ok(Self {
            http: ScopedClient::new(ClientProfile::default())?,
            endpoint: ENDPOINT.into(),
            gate: production_gate().clone(),
        })
    }

    pub fn with_client(endpoint: String, http: ScopedClient) -> Self {
        Self {
            http,
            endpoint: endpoint.into(),
            gate: Arc::new(Gate::new()),
        }
    }

    #[cfg(test)]
    pub(crate) fn loopback(endpoint: String) -> Self {
        use akaru_net::AddressPolicy;

        Self::with_client(
            endpoint,
            ScopedClient::new(ClientProfile {
                address_policy: AddressPolicy::AllowPrivate,
                ..ClientProfile::default()
            })
            .unwrap(),
        )
    }

    pub fn events(&self) -> broadcast::Receiver<NetworkEvent> {
        self.gate.events.subscribe()
    }

    pub fn availability(&self) -> Availability {
        self.gate.status.lock().availability()
    }

    pub fn blocked_until(&self) -> Option<Instant> {
        self.gate
            .status
            .lock()
            .blocked_until
            .filter(|until| *until > Instant::now())
    }

    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(crate) async fn query_value<T, V: Serialize>(
        &self,
        operation: Operation<T, V>,
    ) -> Result<Vec<u8>, RequestError> {
        let value = self
            .execute::<Value>(operation, None, false, false)
            .await?
            .ok_or(RequestError::MissingData {
                operation: "GraphQL",
            })?;
        serde_json::to_vec(&value).map_err(RequestError::Encode)
    }

    pub async fn query<T: DeserializeOwned, V: Serialize>(
        &self,
        operation: Operation<T, V>,
        token: Option<&SecretValue>,
    ) -> Result<T, RequestError> {
        self.execute::<T>(operation, token, false, false)
            .await?
            .ok_or(RequestError::MissingData {
                operation: "GraphQL",
            })
    }

    pub async fn batch<T: DeserializeOwned, F, V: Serialize>(
        &self,
        operation: Operation<F, V>,
        token: Option<&SecretValue>,
    ) -> Result<Option<T>, RequestError> {
        self.execute::<T>(operation, token, false, true).await
    }

    pub async fn probe_if_due(&self) -> Result<bool, RequestError> {
        if self.blocked_until().is_some() {
            return Ok(false);
        }

        let Some(_permit) = self.gate.claim_probe() else {
            return Ok(false);
        };

        self.execute::<Probe>(Probe::build(()), None, true, false)
            .await?;
        self.gate.recovered();

        Ok(true)
    }

    pub(crate) async fn discover(&self, body: Vec<u8>) -> Result<Vec<u8>, RequestError> {
        self.gate.acquire(false).await?;

        let response = self
            .post(
                vec![
                    ("content-type".into(), "application/json".into()),
                    ("accept".into(), "application/json".into()),
                ],
                body,
            )
            .await?;

        self.decode::<Value>(&response, false)?;
        Ok(response.body.to_vec())
    }

    async fn execute<T: DeserializeOwned>(
        &self,
        operation: impl Serialize,
        token: Option<&SecretValue>,
        probe: bool,
        allow_missing_aliases: bool,
    ) -> Result<Option<T>, RequestError> {
        let mut operation = serde_json::to_value(&operation).map_err(RequestError::Encode)?;

        if let Some(Value::String(query)) = operation.get_mut("query") {
            *query = inline_spreads(query);
        }

        let body = serde_json::to_vec(&operation).map_err(RequestError::Encode)?;
        let mut headers = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ];

        if let Some(token) = token {
            let bearer =
                str::from_utf8(token.expose()).map_err(|_| RequestError::InvalidCredentials)?;

            headers.push(("authorization".to_owned(), format!("Bearer {bearer}")));
        }

        self.gate.acquire(probe).await?;

        let result = self.fetch(headers, body, allow_missing_aliases).await;

        if !probe
            && result
                .as_ref()
                .is_err_and(RequestError::is_connectivity_failure)
        {
            self.gate.failure();
        }

        result
    }

    async fn fetch<T: DeserializeOwned>(
        &self,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        allow_missing_aliases: bool,
    ) -> Result<Option<T>, RequestError> {
        let response = self.post(headers, body).await?;
        self.decode(&response, allow_missing_aliases)
    }

    async fn post(
        &self,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<FetchResponse, RequestError> {
        #[cfg(test)]
        let _clock = tests::clock_at_rest();

        Ok(self
            .http
            .fetch(FetchRequest {
                url: self.endpoint.to_string(),
                method: "POST".to_owned(),
                headers,
                body: Some(body),
                timeout: None,
                redirect: RedirectMode::Error,
            })
            .await?)
    }

    fn decode<T: DeserializeOwned>(
        &self,
        response: &FetchResponse,
        allow_missing_aliases: bool,
    ) -> Result<Option<T>, RequestError> {
        let no_remaining = response
            .header("X-RateLimit-Remaining")
            .and_then(|value| value.trim().parse::<u64>().ok())
            == Some(0);
        let mut block = (response.status == 429 || no_remaining)
            .then(|| self.gate.block(retry_delay(response)));

        if response.status == 429 {
            return Err(RequestError::RateLimited {
                until: block.unwrap_or_else(Instant::now),
            });
        }

        if response.status == 401 {
            return Err(RequestError::Unauthorized);
        }

        if response.status >= 500 {
            return Err(RequestError::Http {
                status: response.status,
            });
        }

        let envelope = serde_json::from_slice::<Envelope>(&response.body);
        let Envelope { data, errors } = match envelope {
            Ok(envelope) => envelope,
            Err(error) if response.is_success() => return Err(RequestError::Decode(error)),
            Err(_) => {
                return Err(RequestError::Http {
                    status: response.status,
                });
            }
        };

        if let Some(issues) = errors.filter(|issues| !issues.is_empty()) {
            if issues.iter().any(GraphIssue::is_unauthorized) {
                return Err(RequestError::Unauthorized);
            }

            if issues.iter().any(|issue| issue.status() == Some(429)) {
                let until = *block.get_or_insert_with(|| self.gate.block(retry_delay(response)));

                return Err(RequestError::RateLimited { until });
            }

            let missing_aliases = allow_missing_aliases
                && data.as_ref().and_then(Value::as_object).is_some_and(|fields| fields.values().any(|field| !field.is_null()))
                && issues.iter().all(|issue| issue.status() == Some(404)
                    && issue.path.as_deref().is_none_or(|path| matches!(path, [GraphQlErrorPathSegment::Field(alias)] if alias.starts_with("media_"))));

            if !missing_aliases {
                return Err(RequestError::GraphQl { issues });
            }
        } else if !response.is_success() {
            return Err(RequestError::Http {
                status: response.status,
            });
        }

        data.map(serde_json::from_value)
            .transpose()
            .map_err(RequestError::Decode)
    }
}

pub(crate) fn inline_spreads(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut stack = Vec::new();
    let mut rest = query;
    let mut quoted = false;

    while let Some(c) = rest.chars().next() {
        let mut step = c.len_utf8();

        if quoted {
            out.push(c);
            if c == '\\' {
                if let Some(next) = rest[step..].chars().next() {
                    out.push(next);
                    step += next.len_utf8();
                }
            } else if c == '"' {
                quoted = false;
            }
            rest = &rest[step..];
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '.' if rest.starts_with("...") => {
                let after = rest[3..].trim_start();

                if let Some(inner) = after.strip_prefix('{') {
                    stack.push(true);
                    rest = inner;
                } else {
                    out.push_str("...");
                    rest = &rest[3..];
                }
                continue;
            }
            '{' => {
                stack.push(false);
                out.push(c);
            }
            '}' => {
                if stack.pop() != Some(true) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
        rest = &rest[step..];
    }
    out
}

fn production_gate() -> &'static Arc<Gate> {
    static GATE: OnceLock<Arc<Gate>> = OnceLock::new();
    GATE.get_or_init(|| Arc::new(Gate::new()))
}

/// A process-wide snapshot shared by signed-in and public AniList requests.
pub fn rate_limit_status() -> watch::Receiver<Option<RateLimit>> {
    production_gate().limits.subscribe()
}

/// Fetch the public Discover document through the same gate as profile requests.
pub async fn discover_document(
    client: &ScopedClient,
    body: Vec<u8>,
) -> Result<Vec<u8>, RequestError> {
    let transport = Transport {
        http: client.clone(),
        endpoint: ENDPOINT.into(),
        gate: production_gate().clone(),
    };
    transport.discover(body).await
}

#[derive(Clone, Copy)]
struct TokioClock(Instant);

impl Clock for TokioClock {
    type Instant = Nanos;

    fn now(&self) -> Nanos {
        self.0.elapsed().into()
    }
}

struct Gate {
    bucket: RateLimiter<NotKeyed, InMemoryState, TokioClock, NoOpMiddleware<Nanos>>,
    status: Mutex<Status>,
    events: broadcast::Sender<NetworkEvent>,
    limits: watch::Sender<Option<RateLimit>>,
}

#[derive(Default)]
struct Status {
    blocked_until: Option<Instant>,
    probe_at: Option<Instant>,
    failures: VecDeque<Instant>,
    probe_in_flight: bool,
}

impl Status {
    fn availability(&self) -> Availability {
        self.probe_at.map_or(Availability::Available, |probe_at| {
            Availability::Unavailable { probe_at }
        })
    }
}

impl Gate {
    fn new() -> Self {
        let bucket = Quota::per_minute(NonZeroU32::new(80).unwrap())
            .allow_burst(NonZeroU32::new(4).unwrap());

        Self {
            bucket: RateLimiter::direct_with_clock(bucket, TokioClock(Instant::now())),
            status: Mutex::default(),
            events: broadcast::channel(16).0,
            limits: watch::channel(None).0,
        }
    }

    async fn acquire(&self, probe: bool) -> Result<(), RequestError> {
        loop {
            let blocked_until = self.status.lock().blocked_until;

            if let Some(until) = blocked_until.filter(|until| *until > Instant::now()) {
                sleep_until(until).await;
                continue;
            }

            let wait = {
                let status = self.status.lock();

                if status
                    .blocked_until
                    .is_some_and(|until| until > Instant::now())
                {
                    continue;
                }

                if !probe && let Some(probe_at) = status.probe_at {
                    return Err(RequestError::Unavailable { probe_at });
                }

                match self.bucket.check() {
                    Ok(()) => return Ok(()),
                    Err(next) => next.wait_time_from(self.bucket.clock().now()),
                }
            };

            sleep(wait).await;
        }
    }

    fn block(&self, delay: Duration) -> Instant {
        let now = Instant::now();
        let until = now.checked_add(delay).unwrap_or(now + FALLBACK_COOLDOWN);
        let mut status = self.status.lock();

        let active = status.blocked_until.filter(|previous| *previous > now);
        let until = active.map_or(until, |previous| previous.max(until));

        status.blocked_until = Some(until);

        if active != Some(until) {
            self.limits.send_modify(|current| {
                let started = active
                    .and(current.map(|limit| limit.started))
                    .unwrap_or(now);

                *current = Some(RateLimit { started, until });
            });
        }

        if active.is_none() {
            let _ = self.events.send(NetworkEvent::RateLimited { until });
        }

        until
    }

    fn failure(&self) {
        let now = Instant::now();
        let mut status = self.status.lock();

        if status.probe_at.is_some() {
            return;
        }

        status
            .failures
            .retain(|at| now.saturating_duration_since(*at) <= FAILURE_WINDOW);
        status.failures.push_back(now);

        if status.failures.len() >= FAILURE_LIMIT {
            let probe_at = now + PROBE_INTERVAL;

            status.probe_at = Some(probe_at);

            let _ = self.events.send(NetworkEvent::Unavailable { probe_at });
        }
    }

    fn claim_probe(&self) -> Option<ProbePermit<'_>> {
        let now = Instant::now();
        let mut status = self.status.lock();

        if status.probe_in_flight || status.probe_at.is_none_or(|probe_at| probe_at > now) {
            return None;
        }

        status.probe_at = Some(now + PROBE_INTERVAL);
        status.probe_in_flight = true;

        Some(ProbePermit(self))
    }

    fn recovered(&self) {
        let mut status = self.status.lock();

        status.probe_at = None;
        status.failures.clear();

        let _ = self.events.send(NetworkEvent::Available);
    }
}

struct ProbePermit<'a>(&'a Gate);

impl Drop for ProbePermit<'_> {
    fn drop(&mut self) {
        self.0.status.lock().probe_in_flight = false;
    }
}

fn retry_delay(response: &FetchResponse) -> Duration {
    let server_date = response
        .header("Date")
        .and_then(|value| httpdate::parse_http_date(value).ok())
        .unwrap_or_else(SystemTime::now);

    response
        .header("Retry-After")
        .and_then(RetryAfter::parse)
        .or_else(|| rate_limit_reset(response))
        .map_or(FALLBACK_COOLDOWN, |retry_after| {
            retry_after
                .delay_from(server_date)
                .max(Duration::from_secs(1))
        })
}

fn rate_limit_reset(response: &FetchResponse) -> Option<RetryAfter> {
    let seconds = response
        .header("X-RateLimit-Reset")?
        .trim()
        .parse::<u64>()
        .ok()?;

    UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .map(RetryAfter::At)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };

    use akaru_net::FetchResponse;
    use tokio::{
        task::spawn_blocking,
        time::{Instant, advance},
    };

    use super::{Availability, FALLBACK_COOLDOWN, Gate, NetworkEvent, inline_spreads, retry_delay};

    pub(super) fn clock_at_rest() -> mpsc::Sender<()> {
        let (clock, end) = mpsc::channel();

        spawn_blocking(move || end.recv());

        clock
    }

    fn limited(headers: &[(&str, &str)]) -> FetchResponse {
        FetchResponse {
            status: 429,
            status_text: String::new(),
            url: String::new(),
            redirected: false,
            headers: headers
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            body: Default::default(),
        }
    }

    #[test]
    fn retry_delay_uses_the_server_clock_and_waits_at_least_a_second() {
        const DATE: (&str, &str) = ("Date", "Tue, 14 Nov 2023 22:13:20 GMT");
        const RESET: (&str, &str) = ("X-RateLimit-Reset", "1700000005");

        let second = Duration::from_secs(1);
        let cases: [(&[(&str, &str)], Duration); 9] = [
            (&[("Retry-After", " 30 "), RESET, DATE], 30 * second),
            (&[("Retry-After", "0")], second),
            (
                &[("Retry-After", "Tue, 14 Nov 2023 22:13:27 GMT"), DATE],
                7 * second,
            ),
            (
                &[("Retry-After", "Tue, 14 Nov 2023 22:13:10 GMT"), DATE],
                second,
            ),
            (&[("Retry-After", "Tue, 14 Nov 2023 22:13:27 GMT")], second),
            (&[("Retry-After", "soon"), RESET, DATE], 5 * second),
            (&[RESET], second),
            (&[("Retry-After", "-1")], FALLBACK_COOLDOWN),
            (&[], FALLBACK_COOLDOWN),
        ];

        for (headers, expected) in cases {
            assert_eq!(retry_delay(&limited(headers)), expected, "{headers:?}");
        }
    }

    #[test]
    fn anonymous_fragments_fold_into_their_parent_selection() {
        let query = "query Q($id: Int!) {\n  Media(id: $id) {\n    __typename\n    ... {\n      id\n      title { romaji }\n    }\n    relations { edges { node { ... { id } } } }\n    ... on Media { format }\n    description(asHtml: \"a } ... { b\")\n  }\n}";
        let folded = inline_spreads(query);

        assert_eq!(folded.matches("... {").count(), 1);
        assert!(folded.contains("... on Media { format }"));
        assert!(folded.contains("\"a } ... { b\""));
        assert_eq!(folded.matches('{').count(), folded.matches('}').count());
        assert!(folded.contains("title { romaji }"));
        assert!(folded.contains("node {  id  }"));
    }

    #[tokio::test(start_paused = true)]
    async fn governor_admits_four_then_refills_at_eighty_per_minute() {
        let gate = Arc::new(Gate::new());

        for _ in 0..4 {
            gate.acquire(false).await.unwrap();
        }

        let acquired = tokio::spawn(async move {
            gate.acquire(false).await.unwrap();
        });

        tokio::task::yield_now().await;

        advance(Duration::from_millis(749)).await;

        assert!(!acquired.is_finished());

        advance(Duration::from_millis(1)).await;
        acquired.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn subsequent_limit_signals_extend_one_active_block() {
        let gate = Gate::new();
        let mut events = gate.events.subscribe();

        let initial = gate.block(Duration::from_secs(3));
        let mut snapshot = gate.limits.subscribe();

        let initial_window = snapshot.borrow_and_update().unwrap();

        assert_eq!(initial_window.until, initial);

        assert_eq!(
            events.try_recv().unwrap(),
            NetworkEvent::RateLimited { until: initial }
        );

        let extended = gate.block(Duration::from_secs(6));

        assert!(extended > initial);
        assert!(events.try_recv().is_err());
        assert!(snapshot.has_changed().unwrap());

        let extended_window = snapshot.borrow_and_update().unwrap();

        assert_eq!(extended_window.started, initial_window.started);
        assert_eq!(extended_window.until, extended);

        advance(extended - Instant::now()).await;

        let next = gate.block(Duration::from_secs(2));
        let next_window = snapshot.borrow_and_update().unwrap();

        assert!(next_window.started > initial_window.started);
        assert_eq!(next_window.until, next);

        assert_eq!(
            events.try_recv().unwrap(),
            NetworkEvent::RateLimited { until: next }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn outage_counts_only_failures_inside_the_thirty_second_window() {
        let gate = Gate::new();

        for _ in 0..3 {
            gate.failure();
        }

        advance(Duration::from_secs(31)).await;

        gate.failure();

        assert_eq!(gate.status.lock().availability(), Availability::Available);

        for _ in 0..3 {
            gate.failure();
        }

        assert!(matches!(
            gate.status.lock().availability(),
            Availability::Unavailable { .. }
        ));
    }
}
