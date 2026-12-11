use std::{collections::BTreeSet, net::SocketAddr, time::Duration};

use akaru_servers::{
    Endpoint, EndpointError, ServerError, ServerHttp, ServerIdentity, ServerResult,
    VerifiedEndpoint, scalar,
};
use akaru_types::ServerId;
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde_json::Value;
use tokio::{
    net::UdpSocket,
    time::{Instant, timeout_at},
};
use url::Url;

use crate::{Dialect, IDENTITY};

#[derive(Clone, Debug)]
pub struct DiscoveredServer {
    pub(crate) active: VerifiedEndpoint,
    pub(crate) identity: ServerIdentity,
    pub(crate) endpoints: Vec<Endpoint>,
    pub(crate) dialect: Dialect,
}

impl DiscoveredServer {
    pub fn endpoint(&self) -> &Url {
        self.active.url()
    }

    pub fn identity(&self) -> &ServerIdentity {
        &self.identity
    }

    pub fn candidates(&self) -> &[Endpoint] {
        &self.endpoints
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanAnnouncement {
    pub id: ServerId,
    pub name: Option<String>,
    pub endpoint: Url,
    pub dialect: Dialect,
}

pub fn expand_endpoints(
    input: &str,
    dialect: Dialect,
    allow_lan_http: bool,
) -> ServerResult<Vec<Endpoint>> {
    let input = input.trim();

    if input.is_empty() {
        return Err(ServerError::InvalidInput {
            field: "server address",
        });
    }

    let wrap = |url: Url| {
        if allow_lan_http {
            Endpoint::lan_http(url)
        } else {
            Endpoint::new(url)
        }
    };

    if input.contains("://") {
        return Ok(vec![wrap(normalize(input)?)]);
    }

    let https = normalize(&format!("https://{input}"))?;
    let http = normalize(&format!("http://{input}"))?;
    let mut result = vec![wrap(https.clone())];

    if https.port().is_none() && !explicit_port(input) {
        for &port in dialect.https_ports() {
            let mut url = https.clone();

            url.set_port(Some(port))
                .map_err(|()| EndpointError::InvalidUrl)?;
            result.push(wrap(url));
        }

        let mut fallback = http.clone();

        fallback
            .set_port(Some(8096))
            .map_err(|()| EndpointError::InvalidUrl)?;
        result.push(wrap(fallback));
    }

    result.push(wrap(http));

    Ok(result)
}

fn explicit_port(input: &str) -> bool {
    let authority = input.split('/').next().unwrap_or_default();

    if authority.starts_with('[') {
        authority
            .split_once(']')
            .is_some_and(|(_, port)| port.starts_with(':'))
    } else {
        authority.contains(':')
    }
}

fn normalize(input: &str) -> ServerResult<Url> {
    let mut url = Url::parse(input).map_err(|_| EndpointError::InvalidUrl)?;

    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(EndpointError::InvalidUrl.into());
    }

    let path = url.path().trim_end_matches('/').to_owned();

    url.set_path(&path);

    Ok(url)
}

pub async fn probe(http: &ServerHttp, candidate: &Endpoint) -> ServerResult<(Url, ServerIdentity)> {
    http.identify(candidate, IDENTITY.path, IDENTITY.decode)
        .await
}

pub async fn discover(
    http: &ServerHttp,
    dialect: Dialect,
    candidates: &[Endpoint],
    expected: Option<&ServerId>,
) -> ServerResult<DiscoveredServer> {
    let groups = candidates
        .iter()
        .cloned()
        .enumerate()
        .map(|(group, endpoint)| DiscoveryCandidate {
            group,
            endpoint,
            shorthand: false,
        })
        .collect::<Vec<_>>();

    discover_candidates(http, dialect, &groups, expected).await
}

pub async fn discover_inputs(
    http: &ServerHttp,
    dialect: Dialect,
    inputs: &[&str],
    allow_lan_http: bool,
    expected: Option<&ServerId>,
) -> ServerResult<DiscoveredServer> {
    let mut groups = Vec::new();

    for (group, input) in inputs.iter().enumerate() {
        let shorthand = !input.contains("://");

        groups.extend(
            expand_endpoints(input, dialect, allow_lan_http)?
                .into_iter()
                .map(|endpoint| DiscoveryCandidate {
                    group,
                    endpoint,
                    shorthand,
                }),
        );
    }

    discover_candidates(http, dialect, &groups, expected).await
}

struct DiscoveryCandidate {
    group: usize,
    endpoint: Endpoint,
    shorthand: bool,
}

async fn discover_candidates(
    http: &ServerHttp,
    dialect: Dialect,
    candidates: &[DiscoveryCandidate],
    expected: Option<&ServerId>,
) -> ServerResult<DiscoveredServer> {
    let mut seen = BTreeSet::new();
    let mut pending = FuturesUnordered::new();
    let mut reachable = Vec::new();
    let mut candidates_kept = BTreeSet::new();
    let mut last_error = ServerError::NoEndpoint;
    let mut wrong_identity = false;

    for (index, candidate) in candidates.iter().enumerate() {
        if !seen.insert((candidate.group, candidate.endpoint.url().clone())) {
            continue;
        }

        pending.push(async move {
            let result = http
                .verify(&candidate.endpoint, IDENTITY.path, IDENTITY.decode, |_| {
                    true
                })
                .await;

            (index, result)
        });
    }

    while let Some((index, result)) = pending.next().await {
        match result {
            Ok((endpoint, identity)) => {
                if expected.is_some_and(|expected| expected != &identity.id) {
                    wrong_identity = true;
                    continue;
                }

                if identity
                    .backend
                    .is_some_and(|backend| backend != dialect.backend())
                {
                    last_error = ServerError::WrongDialect;
                    continue;
                }

                reachable.push((index, endpoint, identity));
            }
            Err(error) => {
                if !candidates[index].shorthand
                    && (error.is_transient_transport()
                        || matches!(
                            error,
                            ServerError::Status { .. } | ServerError::MissingIdentity
                        ))
                {
                    candidates_kept.insert(index);
                }

                last_error = error;
            }
        }
    }

    reachable.sort_by_key(|(_, endpoint, _)| endpoint.url().scheme() != "https");

    let Some((active_index, active, identity)) = reachable.first() else {
        return Err(if wrong_identity {
            EndpointError::IdentityMismatch.into()
        } else {
            last_error
        });
    };
    let mut seen_groups = BTreeSet::new();

    let mut endpoints = vec![
        candidates[*active_index]
            .endpoint
            .with_url(active.url().clone()),
    ];
    let mut saved = BTreeSet::from([active.url().clone()]);

    for (index, endpoint, discovered) in &reachable {
        let candidate = &candidates[*index];
        let first = seen_groups.insert(candidate.group);

        if identity.id != discovered.id {
            if first {
                return Err(ServerError::MultipleIdentities);
            }

            continue;
        }

        if saved.insert(endpoint.url().clone()) {
            endpoints.push(candidate.endpoint.with_url(endpoint.url().clone()));
        }
    }

    for index in candidates_kept {
        let original = &candidates[index].endpoint;

        if saved.insert(original.url().clone()) {
            endpoints.push(original.clone());
        }
    }

    Ok(DiscoveredServer {
        active: active.clone(),
        identity: identity.clone(),
        endpoints,
        dialect,
    })
}

pub async fn discover_lan(
    dialect: Dialect,
    destination: SocketAddr,
    timeout: Duration,
) -> ServerResult<Vec<LanAnnouncement>> {
    let bind = if destination.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(bind)
        .await
        .map_err(|_| ServerError::Connect)?;

    socket
        .set_broadcast(true)
        .map_err(|_| ServerError::Transport)?;
    socket
        .send_to(dialect.discovery_message().as_bytes(), destination)
        .await
        .map_err(|_| ServerError::Transport)?;

    let deadline = Instant::now() + timeout;
    let mut buffer = [0; 4096];
    let mut seen = BTreeSet::new();
    let mut announcements = Vec::new();

    while let Ok(result) = timeout_at(deadline, socket.recv_from(&mut buffer)).await {
        let (size, _) = result.map_err(|_| ServerError::Transport)?;
        let Ok(body) = serde_json::from_slice::<Value>(&buffer[..size]) else {
            continue;
        };
        let Some((id, url)) = scalar(&body["Id"]).zip(
            body["Address"]
                .as_str()
                .and_then(|address| normalize(address).ok()),
        ) else {
            continue;
        };

        if seen.insert((id.clone(), url.clone())) {
            announcements.push(LanAnnouncement {
                id: ServerId::new(id),
                name: scalar(&body["Name"]),
                endpoint: url,
                dialect,
            });
        }

        if announcements.len() >= 128 {
            break;
        }
    }

    Ok(announcements)
}
