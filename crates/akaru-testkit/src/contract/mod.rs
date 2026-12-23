mod debrid;
mod source;
mod tracker;

use std::time::Duration;

pub use self::{
    debrid::check_debrid,
    source::{SourceSample, check_source},
    tracker::{TrackerSample, TrackerSession, check_tracker},
};
use crate::{Request, Response, Server};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiFailure {
    MissingCredential,
    Rejected,
    RateLimited { retry_after: Option<Duration> },
    Malformed,
    Redirected,
}

const RETRY_AFTER: Duration = Duration::from_secs(17);

fn rate_limit() -> Response {
    Response::new(429, "{}").with_header("Retry-After", RETRY_AFTER.as_secs().to_string())
}

fn assert_bearer(request: &Request, token: &str) {
    assert_eq!(request.headers["authorization"], format!("Bearer {token}"));
    assert!(
        !request.target.contains(token),
        "the credential must stay out of the address"
    );
}

async fn redirect_to(elsewhere: &Server) -> Server {
    let location = elsewhere.endpoint("stolen").to_string();

    Server::start(move |_| Response::new(302, "").with_header("Location", location.clone())).await
}
