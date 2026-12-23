use std::{future::Future, num::NonZeroU32, time::Duration};

use futures_util::{StreamExt, stream::FuturesUnordered};
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use reqwest::Certificate;
use url::Url;

use crate::{
    AddressPolicy, ClientProfile, FetchError, FetchRequest, FetchResponse, RedirectMode,
    ScopedClient,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    url: Url,
    lan_http: bool,
}

impl Endpoint {
    pub fn new(url: Url) -> Self {
        Self {
            url,
            lan_http: false,
        }
    }

    pub fn lan_http(url: Url) -> Self {
        Self {
            url,
            lan_http: true,
        }
    }

    pub fn from_verified(endpoint: &VerifiedEndpoint) -> Self {
        endpoint.0.clone()
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn with_url(&self, url: Url) -> Self {
        Self {
            url,
            lan_http: self.lan_http,
        }
    }

    pub fn authorize(&self) -> Result<(), EndpointError> {
        validate_http_url(&self.url)?;

        if self.url.scheme() == "https" || self.lan_http {
            Ok(())
        } else {
            Err(EndpointError::Cleartext)
        }
    }
}

#[derive(Clone, Debug)]
pub struct VerifiedEndpoint(Endpoint);

impl VerifiedEndpoint {
    pub async fn verify<T, E>(
        candidate: &Endpoint,
        probe: impl AsyncFnOnce(&Endpoint) -> Result<(Url, T), E>,
        matches_identity: impl FnOnce(&T) -> bool,
    ) -> Result<(Self, T), E>
    where
        E: From<EndpointError>,
    {
        validate_http_url(candidate.url())?;

        let (url, identity) = probe(candidate).await?;

        validate_public_redirect(candidate.url(), &url)?;

        if !matches_identity(&identity) {
            return Err(EndpointError::IdentityMismatch.into());
        }

        let endpoint = candidate.with_url(url);

        endpoint.authorize()?;

        Ok((Self(endpoint), identity))
    }

    pub fn url(&self) -> &Url {
        self.0.url()
    }

    pub fn check_target(&self, target: &Url) -> Result<(), EndpointError> {
        validate_http_url(target)?;

        if self.url().origin() != target.origin() {
            return Err(EndpointError::WrongOrigin);
        }

        let base = self.url().path().trim_end_matches('/');

        if !base.is_empty()
            && target.path() != base
            && !target
                .path()
                .strip_prefix(base)
                .is_some_and(|suffix| suffix.starts_with('/'))
        {
            return Err(EndpointError::WrongScope);
        }

        self.0.authorize()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EndpointError {
    #[error("this address doesn’t work. Check it and try again")]
    InvalidUrl,
    #[error("this server is on the internet, so its address must start with https://")]
    Cleartext,
    #[error("this address belongs to a different server")]
    IdentityMismatch,
    #[error("credential target has a different origin")]
    WrongOrigin,
    #[error("credential target has a different server path prefix")]
    WrongScope,
    #[error("this address leads to another server. Check it")]
    UnsafeRedirect,
    #[error("this address leads nowhere. Check it")]
    InvalidLocation,
    #[error("this address keeps leading elsewhere. Check it")]
    RedirectLimit,
}

pub fn validate_http_url(url: &Url) -> Result<(), EndpointError> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(EndpointError::InvalidUrl);
    }

    Ok(())
}

pub fn validate_public_redirect(from: &Url, to: &Url) -> Result<(), EndpointError> {
    validate_http_url(to)?;

    if from.host() != to.host() || (from.scheme() == "https" && to.scheme() != "https") {
        return Err(EndpointError::UnsafeRedirect);
    }

    Ok(())
}

pub fn can_failover(method: &str, status: Option<u16>) -> bool {
    method == "GET" && status.is_none_or(|status| matches!(status, 500 | 502 | 503 | 504))
}

#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    pub deadline: Duration,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub retries: u8,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            deadline: Duration::from_secs(12),
            initial_backoff: Duration::from_millis(100),
            max_backoff: Duration::from_secs(2),
            retries: 1,
        }
    }
}

impl RetryPolicy {
    pub fn delay(&self, retry: u8, elapsed: Duration) -> Option<Duration> {
        if retry >= self.retries {
            return None;
        }

        let cap = self
            .initial_backoff
            .saturating_mul(2_u32.saturating_pow(u32::from(retry)))
            .min(self.max_backoff);
        let delay = cap.mul_f64(0.5 + fastrand::f64() / 2.0);

        (elapsed.saturating_add(delay) < self.deadline).then_some(delay)
    }
}

pub struct RateLimit(DefaultDirectRateLimiter);

impl RateLimit {
    pub fn per_second(requests: NonZeroU32) -> Self {
        Self(RateLimiter::direct(Quota::per_second(requests)))
    }

    pub async fn acquire(&self) {
        self.0.until_ready().await;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RaceTier(pub u8);

pub async fn race_endpoints<T, E, F: Future<Output = Result<T, E>>>(
    tiers: impl IntoIterator<Item = (RaceTier, usize)>,
    probe: impl Fn(usize) -> F,
) -> Option<(usize, T)> {
    let tiers: Vec<_> = tiers.into_iter().collect();
    let mut pending = tiers.clone();
    let mut probes = FuturesUnordered::new();
    let mut best = None;

    for &(tier, index) in &tiers {
        let future = probe(index);

        probes.push(async move { (tier, index, future.await) });
    }

    while let Some((tier, index, result)) = probes.next().await {
        pending.retain(|entry| *entry != (tier, index));

        if let Ok(result) = result
            && best.as_ref().is_none_or(|(best, _, _)| tier < *best)
        {
            best = Some((tier, index, result));
        }

        if let Some((tier, _, _)) = &best
            && pending.iter().all(|(pending, _)| pending >= tier)
        {
            return best.map(|(_, index, result)| (index, result));
        }
    }

    best.map(|(_, index, result)| (index, result))
}

#[derive(Clone)]
pub struct ServerWire(ScopedClient);

impl ServerWire {
    pub fn new(profile: ClientProfile) -> Result<Self, FetchError> {
        Self::build(profile, None)
    }

    pub fn with_tls_root(profile: ClientProfile, der: &[u8]) -> Result<Self, FetchError> {
        let root = Certificate::from_der(der).map_err(FetchError::ClientBuild)?;

        Self::build(profile, Some(&root))
    }

    fn build(profile: ClientProfile, root: Option<&Certificate>) -> Result<Self, FetchError> {
        let profile = ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..profile
        };

        Ok(Self(ScopedClient::without_cookies(profile, root)?))
    }

    pub async fn send(&self, mut request: FetchRequest) -> Result<FetchResponse, FetchError> {
        request.redirect = RedirectMode::Manual;

        self.0.fetch(request).await
    }
}

pub async fn with_deadline<T>(
    deadline: Duration,
    future: impl Future<Output = T>,
) -> Result<T, tokio::time::error::Elapsed> {
    tokio::time::timeout(deadline, future).await
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::{Instant, sleep};
    use url::Url;

    use super::{
        Endpoint, EndpointError, RaceTier, RetryPolicy, VerifiedEndpoint, can_failover,
        race_endpoints, validate_public_redirect,
    };

    #[tokio::test(start_paused = true)]
    async fn faster_fallback_cannot_beat_a_reachable_preferred_endpoint() {
        let now = Instant::now();
        let selected = race_endpoints([(RaceTier(0), 0), (RaceTier(1), 1)], |index| async move {
            sleep(Duration::from_millis(if index == 0 { 100 } else { 5 })).await;

            Ok::<_, ()>(index)
        })
        .await;

        assert_eq!(selected, Some((0, 0)));
        assert_eq!(now.elapsed(), Duration::from_millis(100));
    }

    #[tokio::test(start_paused = true)]
    async fn failed_preferred_tier_releases_a_successful_fallback() {
        let selected = race_endpoints([(RaceTier(0), 0), (RaceTier(1), 1)], |index| async move {
            if index == 0 {
                sleep(Duration::from_millis(30)).await;
                return Err(());
            }

            Ok(index)
        })
        .await;

        assert_eq!(selected, Some((1, 1)));
    }

    #[test]
    fn failover_is_read_only_and_refuses_client_errors() {
        for status in 400..500 {
            assert!(!can_failover("GET", Some(status)));
        }

        assert!(can_failover("GET", Some(503)));
        assert!(!can_failover("POST", Some(503)));
        assert!(!can_failover("DELETE", None));
    }

    #[test]
    fn retry_policy_has_a_finite_jittered_budget() {
        let policy = RetryPolicy::default();
        let delay = policy.delay(0, Duration::ZERO).unwrap();

        assert!((policy.initial_backoff / 2..=policy.initial_backoff).contains(&delay));
        assert!(policy.delay(1, Duration::ZERO).is_none());
        assert!(policy.delay(0, policy.deadline).is_none());
    }

    #[tokio::test]
    async fn credentials_require_identity_and_explicit_cleartext_authorization() {
        let target = Url::parse("http://server.example.com/emby").unwrap();
        let result = VerifiedEndpoint::verify(
            &Endpoint::new(target.clone()),
            async |_| Ok::<_, EndpointError>((target.clone(), "server")),
            |_| true,
        )
        .await;

        assert!(matches!(result, Err(EndpointError::Cleartext)));

        let candidate = Endpoint::lan_http(target.clone());
        let result = VerifiedEndpoint::verify(
            &candidate,
            async |_| Ok::<_, EndpointError>((target.clone(), "foreign")),
            |id| *id == "server",
        )
        .await;

        assert!(matches!(result, Err(EndpointError::IdentityMismatch)));

        let (endpoint, _) = VerifiedEndpoint::verify(
            &candidate,
            async |_| Ok::<_, EndpointError>((target.clone(), "server")),
            |id| *id == "server",
        )
        .await
        .unwrap();
        let foreign = Url::parse("http://server.example.com:8096/emby").unwrap();

        assert_eq!(
            endpoint.check_target(&foreign),
            Err(EndpointError::WrongOrigin)
        );
    }

    #[test]
    fn public_redirect_keeps_host_and_disallows_downgrade() {
        let secure = Url::parse("https://server.example.com/emby").unwrap();
        let plain = Url::parse("http://server.example.com/emby").unwrap();
        let foreign = Url::parse("https://foreign.example.com/emby").unwrap();

        assert_eq!(validate_public_redirect(&plain, &secure), Ok(()));
        assert_eq!(
            validate_public_redirect(&secure, &plain),
            Err(EndpointError::UnsafeRedirect)
        );
        assert_eq!(
            validate_public_redirect(&secure, &foreign),
            Err(EndpointError::UnsafeRedirect)
        );
    }
}
