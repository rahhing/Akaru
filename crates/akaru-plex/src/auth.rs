mod provider;

use std::{collections::BTreeSet, net::IpAddr, time::Duration};

use akaru_servers::{
    ClientIdentity, Endpoint, MediaRequest, RaceTier, ServerError, ServerHttp, ServerResult, Token,
    decode_json, number, race_endpoints, scalar,
};
use akaru_types::ServerId;
use serde_json::Value;
use url::Url;

use crate::{IDENTITY, PlexClient, headers, rows};

pub struct PlexAuth {
    http: ServerHttp,
    client: ClientIdentity,
    account_api: Endpoint,
    resources_api: Endpoint,
    sign_in: Url,
    metadata_api: Endpoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlexPin {
    pub id: u64,
    pub code: String,
}

#[derive(Clone, Debug)]
pub enum PlexPinStatus {
    Pending,
    Claimed(Token),
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlexEndpoint {
    pub url: Url,
    pub local: bool,
    pub relay: bool,
    pub ipv6: bool,
}

#[derive(Clone, Debug)]
pub struct PlexResource {
    pub id: ServerId,
    pub name: String,
    pub endpoints: Vec<PlexEndpoint>,
    pub owned: bool,
    pub token: Token,
}

impl PlexAuth {
    pub fn new(http: ServerHttp, client: ClientIdentity) -> Self {
        Self::at(
            http,
            client,
            Endpoint::new(Url::parse("https://plex.tv/api/v2").unwrap()),
            Endpoint::new(Url::parse("https://clients.plex.tv/api/v2").unwrap()),
            Url::parse("https://app.plex.tv/auth").unwrap(),
        )
    }

    pub fn at(
        http: ServerHttp,
        client: ClientIdentity,
        account_api: Endpoint,
        resources_api: Endpoint,
        sign_in: Url,
    ) -> Self {
        Self {
            http,
            client,
            account_api,
            resources_api,
            sign_in,
            metadata_api: Endpoint::new(Url::parse("https://metadata.provider.plex.tv").unwrap()),
        }
    }

    pub async fn discover_feed(&self, token: &Token) -> ServerResult<Vec<crate::DiscoverHub>> {
        use crate::discover::{PROVIDER, home_feed};

        let base = Endpoint::new(Url::parse(PROVIDER).expect("fixed Plex provider URL"));
        let headers = headers(&self.client, Some(token));
        home_feed(|request| {
            let (base, headers) = (&base, headers.clone());
            async move {
                let response = self
                    .http
                    .configured_service(base, &request, headers)
                    .await?;
                decode_json(&response, "Plex Discover")
            }
        })
        .await
    }

    pub async fn discover_artwork(&self, token: &Token, path: &str) -> ServerResult<Vec<u8>> {
        Ok(self
            .fetch_discover_artwork(token, path)
            .await?
            .body
            .to_vec())
    }

    pub async fn fetch_discover_artwork(
        &self,
        token: &Token,
        path: &str,
    ) -> ServerResult<akaru_servers::FetchResponse> {
        let (url, authenticated) =
            crate::discover::artwork_url(path).ok_or(ServerError::InvalidInput {
                field: "Plex Discover artwork path",
            })?;
        let base = Endpoint::new(
            Url::parse(&url.origin().ascii_serialization()).expect("validated origin"),
        );
        let mut request = MediaRequest::get(url.path()).header("Accept", "image/*");

        for (key, value) in url.query_pairs() {
            request = request.param(key, value);
        }

        let headers = if authenticated {
            headers(&self.client, Some(token))
        } else {
            Vec::new()
        };
        self.http.configured_service(&base, &request, headers).await
    }

    pub async fn create_pin(&self) -> ServerResult<PlexPin> {
        let request = MediaRequest::write("POST", "/pins").param("strong", true);
        let response = self
            .http
            .configured_service(&self.account_api, &request, headers(&self.client, None))
            .await?;
        let body = decode_json(&response, "Plex PIN")?;
        let invalid = || ServerError::InvalidPayload {
            resource: "Plex PIN",
        };

        Ok(PlexPin {
            id: number(&body["id"]).ok_or_else(invalid)?,
            code: scalar(&body["code"]).ok_or_else(invalid)?,
        })
    }

    pub fn sign_in_url(&self, pin: &PlexPin) -> Url {
        let mut url = self.sign_in.clone();
        let fragment = url::form_urlencoded::Serializer::new("?".to_owned())
            .append_pair("clientID", &self.client.installation_id())
            .append_pair("code", &pin.code)
            .append_pair("context[device][product]", "Akaru")
            .finish();

        url.set_fragment(Some(&fragment));

        url
    }

    pub async fn check_pin(&self, pin: &PlexPin) -> ServerResult<PlexPinStatus> {
        let request = MediaRequest::get(format!("/pins/{}", pin.id));
        let result = self
            .http
            .configured_service(&self.account_api, &request, headers(&self.client, None))
            .await;

        let response = match result {
            Err(ServerError::Status { code: 404 | 410 }) => return Ok(PlexPinStatus::Expired),
            result => result?,
        };
        let body = decode_json(&response, "Plex PIN status")?;

        if !body.is_object() {
            return Err(ServerError::InvalidPayload {
                resource: "Plex PIN status",
            });
        }

        Ok(
            match body["authToken"].as_str().filter(|token| !token.is_empty()) {
                Some(token) => PlexPinStatus::Claimed(Token::new(token)),
                None => PlexPinStatus::Pending,
            },
        )
    }

    pub async fn poll_pin(&self, pin: &PlexPin, timeout: Duration) -> ServerResult<PlexPinStatus> {
        let poll = async {
            let mut delay = Duration::from_secs(1);

            loop {
                match self.check_pin(pin).await {
                    Ok(PlexPinStatus::Pending) => {}
                    Err(error) if error.is_transient_transport() => {}
                    result => return result,
                }

                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
            }
        };

        tokio::time::timeout(timeout, poll)
            .await
            .unwrap_or(Ok(PlexPinStatus::Expired))
    }

    pub async fn resources(&self, token: &Token) -> ServerResult<Vec<PlexResource>> {
        let request = MediaRequest::get("/resources")
            .param("includeHttps", 1)
            .param("includeRelay", 1)
            .param("includeIPv6", 1);
        let headers = headers(&self.client, Some(token));

        let response = match self
            .http
            .configured_service(&self.resources_api, &request, headers.clone())
            .await
        {
            Err(error)
                if error.is_transient_transport() && self.account_api != self.resources_api =>
            {
                self.http
                    .configured_service(&self.account_api, &request, headers)
                    .await?
            }
            result => result?,
        };
        let body = decode_json(&response, "Plex resources")?;
        let entries = body.as_array().ok_or(ServerError::InvalidPayload {
            resource: "Plex resources",
        })?;
        let media_servers: Vec<_> = entries
            .iter()
            .filter(|row| {
                row["provides"]
                    .as_str()
                    .is_some_and(|provides| provides.split(',').any(|role| role.trim() == "server"))
            })
            .collect();
        let servers: Vec<_> = media_servers
            .iter()
            .filter_map(|row| decode_resource(row))
            .collect();

        if servers.is_empty() && !media_servers.is_empty() {
            return Err(ServerError::InvalidResources);
        }

        Ok(servers)
    }

    pub async fn connect(
        &self,
        resource: &PlexResource,
        allow_lan_http: bool,
    ) -> ServerResult<PlexClient> {
        let mut candidates = connection_candidates(&resource.endpoints);

        candidates.sort_by_key(endpoint_tier);

        let endpoints: Vec<_> = candidates
            .iter()
            .map(|candidate| {
                if allow_lan_http && is_lan(candidate) {
                    Endpoint::lan_http(candidate.url.clone())
                } else {
                    Endpoint::new(candidate.url.clone())
                }
            })
            .collect();

        let winner = race_endpoints(
            candidates
                .iter()
                .enumerate()
                .map(|(index, candidate)| (endpoint_tier(candidate), index)),
            |index| {
                let endpoint = &endpoints[index];

                async move {
                    let verified = self
                        .http
                        .verify(endpoint, IDENTITY.path, IDENTITY.decode, |found| {
                            found.id == resource.id
                        })
                        .await?;

                    self.http
                        .authenticated(
                            &verified.0,
                            &MediaRequest::get("/"),
                            headers(&self.client, Some(&resource.token)),
                        )
                        .await?;

                    Ok::<_, ServerError>(verified)
                }
            },
        )
        .await;

        let (_, (active, found)) = winner.ok_or(ServerError::NoEndpoint)?;

        Ok(PlexClient::new(
            self.http.clone(),
            self.client.clone(),
            active,
            endpoints,
            found,
            &resource.token,
        ))
    }
}

fn endpoint_tier(candidate: &PlexEndpoint) -> RaceTier {
    RaceTier(
        u8::from(candidate.relay) * 8
            + u8::from(candidate.ipv6) * 4
            + u8::from(!candidate.local) * 2
            + u8::from(candidate.url.scheme() != "https"),
    )
}

fn decode_resource(row: &Value) -> Option<PlexResource> {
    let id = ServerId::new(scalar(&row["clientIdentifier"])?);
    let name = scalar(&row["name"])?;
    let token = Token::new(scalar(&row["accessToken"])?);
    let endpoints: Vec<_> = rows(&row["connections"])
        .iter()
        .filter_map(|entry| {
            let url = Url::parse(entry["uri"].as_str()?).ok()?;

            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
                || url.query().is_some()
            {
                return None;
            }

            let ipv6 = entry["address"].as_str().is_some_and(|address| {
                address
                    .trim_matches(['[', ']'])
                    .parse::<std::net::Ipv6Addr>()
                    .is_ok()
            }) || matches!(url.host(), Some(url::Host::Ipv6(_)));

            Some(PlexEndpoint {
                url,
                local: wire_bool(&entry["local"]),
                relay: wire_bool(&entry["relay"]),
                ipv6,
            })
        })
        .collect();

    (!endpoints.is_empty()).then_some(PlexResource {
        id,
        name,
        endpoints,
        owned: wire_bool(&row["owned"]),
        token,
    })
}

pub fn connection_candidates(published: &[PlexEndpoint]) -> Vec<PlexEndpoint> {
    let mut seen = BTreeSet::new();
    let mut output = Vec::new();

    for endpoint in published {
        if endpoint.url.scheme() == "http"
            && published.iter().any(|other| {
                !is_lan(other) && other.url.scheme() == "https" && http_twin(other) == *endpoint
            })
        {
            continue;
        }

        if seen.insert(endpoint.url.clone()) {
            output.push(endpoint.clone());
        }

        if endpoint.url.scheme() == "https"
            && endpoint.url.port() == Some(32400)
            && endpoint.url.path() == "/"
            && is_lan(endpoint)
        {
            let fallback = http_twin(endpoint);

            if seen.insert(fallback.url.clone()) {
                output.push(fallback);
            }
        }
    }

    output
}

fn http_twin(endpoint: &PlexEndpoint) -> PlexEndpoint {
    let mut twin = endpoint.clone();

    let _ = twin.url.set_scheme("http");

    if let Some(host) = endpoint.url.host_str().and_then(plex_direct_ip) {
        let _ = twin.url.set_ip_host(host);
    }

    twin
}

fn plex_direct_ip(host: &str) -> Option<IpAddr> {
    let (label, _) = host.strip_suffix(".plex.direct")?.split_once('.')?;

    label
        .replace('-', ".")
        .parse()
        .or_else(|_| label.replace('-', ":").parse())
        .ok()
}

fn is_lan(endpoint: &PlexEndpoint) -> bool {
    if !endpoint.local || endpoint.relay {
        return false;
    }

    let ip = match endpoint.url.host() {
        Some(url::Host::Ipv4(ip)) => Some(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => Some(IpAddr::V6(ip)),
        Some(url::Host::Domain(host)) => plex_direct_ip(host),
        None => None,
    };

    match ip {
        Some(IpAddr::V4(ip)) => {
            ip.is_private()
                || ip.is_link_local()
                || ip.is_loopback()
                || (ip.octets()[0] == 100 && (64..=127).contains(&ip.octets()[1]))
        }
        Some(IpAddr::V6(ip)) => {
            ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_loopback()
        }
        None => false,
    }
}

fn wire_bool(value: &Value) -> bool {
    value
        .as_bool()
        .unwrap_or_else(|| number(value) == Some(1) || value.as_str() == Some("true"))
}
