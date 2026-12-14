use akaru_net::{FetchError, FetchResponse};

use super::misc::LogLine;

const CHALLENGE_SERVERS: [&str; 2] = ["cloudflare", "ddos-guard"];
const CHALLENGE_STATUSES: [u16; 3] = [403, 429, 503];
const CHALLENGE_MARKERS: [&str; 5] = [
    "challenge-platform",
    "cf-error-details",
    "<title>Just a moment...</title>",
    "Attention Required! | Cloudflare",
    "ddos-guard",
];
const CHALLENGE_SCAN_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkEvent {
    pub method: String,
    /// The request origin for diagnostics, without a path, query, or credentials.
    pub url: String,
    pub outcome: NetworkOutcome,
}

impl NetworkEvent {
    pub fn status(&self) -> Option<u16> {
        match self.outcome {
            NetworkOutcome::Response { status, .. } => Some(status),
            NetworkOutcome::Failed { .. } => None,
        }
    }

    pub fn failure(&self) -> Option<&str> {
        match &self.outcome {
            NetworkOutcome::Response { .. } => None,
            NetworkOutcome::Failed { reason } => Some(reason),
        }
    }

    pub fn bot_challenge(&self) -> bool {
        matches!(
            self.outcome,
            NetworkOutcome::Response {
                bot_challenge: true,
                ..
            }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkOutcome {
    Response { status: u16, bot_challenge: bool },
    Failed { reason: String },
}

impl NetworkOutcome {
    pub(crate) fn of(
        result: &Result<FetchResponse, FetchError>,
        describe: impl Fn(&FetchError) -> String,
    ) -> Self {
        match result {
            Ok(response) => Self::Response {
                status: response.status,
                bot_challenge: is_bot_challenge(response),
            },
            Err(error) => Self::Failed {
                reason: describe(error),
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallTrace {
    pub logs: Vec<LogLine>,
    pub network: Vec<NetworkEvent>,
}

impl CallTrace {
    pub fn met_bot_challenge(&self) -> bool {
        self.network.iter().any(NetworkEvent::bot_challenge)
    }

    pub fn network_failures(&self) -> impl Iterator<Item = &NetworkEvent> {
        self.network
            .iter()
            .filter(|event| event.failure().is_some())
    }
}

pub(super) fn diagnostic_origin(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
        .map_or_else(
            || "<invalid address>".to_owned(),
            |url| url.origin().ascii_serialization(),
        )
}

fn header<'a>(response: &'a FetchResponse, name: &str) -> Option<&'a str> {
    response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn is_bot_challenge(response: &FetchResponse) -> bool {
    if header(response, "cf-mitigated").is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
    {
        return true;
    }

    let protected_server = header(response, "server").is_some_and(|server| {
        CHALLENGE_SERVERS
            .iter()
            .any(|name| server.eq_ignore_ascii_case(name))
    });

    if !protected_server || !CHALLENGE_STATUSES.contains(&response.status) {
        return false;
    }

    let scanned = &response.body[..response.body.len().min(CHALLENGE_SCAN_BYTES)];
    let text = String::from_utf8_lossy(scanned);
    CHALLENGE_MARKERS.iter().any(|marker| text.contains(marker))
}

#[cfg(test)]
mod tests {
    use akaru_net::FetchResponse;
    use bytes::Bytes;

    use super::{diagnostic_origin, is_bot_challenge};

    #[test]
    fn diagnostic_urls_only_retain_the_origin() {
        assert_eq!(
            diagnostic_origin("https://example.test:8443/path?label=example#part"),
            "https://example.test:8443",
        );
        assert_eq!(diagnostic_origin("not an address"), "<invalid address>");
    }

    fn response(status: u16, headers: &[(&str, &str)], body: &str) -> FetchResponse {
        FetchResponse {
            status,
            status_text: String::new(),
            url: "https://example.org/".to_owned(),
            redirected: false,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: Bytes::from(body.to_owned()),
        }
    }

    #[test]
    fn challenges_are_recognised() {
        assert!(is_bot_challenge(&response(
            403,
            &[("cf-mitigated", "challenge")],
            ""
        )));
        assert!(is_bot_challenge(&response(
            403,
            &[("Server", "cloudflare")],
            "<html><title>Just a moment...</title></html>"
        )));
        assert!(!is_bot_challenge(&response(
            403,
            &[("Server", "cloudflare")],
            "forbidden"
        )));
        assert!(!is_bot_challenge(&response(
            200,
            &[("Server", "cloudflare")],
            "challenge-platform"
        )));
        assert!(!is_bot_challenge(&response(
            403,
            &[("Server", "nginx")],
            "challenge-platform"
        )));
    }
}
