use super::{ApiFailure, RETRY_AFTER, assert_bearer, rate_limit, redirect_to};
use crate::{Response, Server};

const RENEWED: &str = "renewed-access";

pub trait TrackerSession {
    fn read(&self) -> impl Future<Output = Result<(), ApiFailure>>;
    fn disconnect(&self);
}

pub struct TrackerSample {
    pub access: &'static str,
    pub token_path: &'static str,
}

pub async fn check_tracker<S: TrackerSession>(
    sample: &TrackerSample,
    connect: impl Fn(&Server) -> S,
) {
    let token_path = sample.token_path;
    let expired = Server::start(move |request| {
        if request.target == token_path {
            Response::new(
                200,
                format!(r#"{{"access_token":"{RENEWED}","expires_in":3600}}"#),
            )
        } else {
            Response::new(401, "{}")
        }
    })
    .await;
    let rejected = connect(&expired).read().await;
    let requests = expired.requests();

    assert_eq!(rejected, Err(ApiFailure::Rejected));
    assert_eq!(requests.len(), 3, "one call, one renewal, one retry");

    assert_bearer(&requests[0], sample.access);

    assert_eq!(requests[1].target, token_path);

    assert_bearer(&requests[2], RENEWED);

    let busy = Server::start(|_| rate_limit()).await;
    let limited = connect(&busy).read().await;

    assert_eq!(
        limited,
        Err(ApiFailure::RateLimited {
            retry_after: Some(RETRY_AFTER),
        })
    );
    assert_eq!(busy.requests().len(), 1);

    let idle = Server::start(|_| Response::new(200, "{}")).await;
    let session = connect(&idle);

    session.disconnect();

    let disconnected = session.read().await;

    assert_eq!(disconnected, Err(ApiFailure::Rejected));
    assert!(idle.requests().is_empty());

    let elsewhere = Server::start(|_| Response::new(200, "{}")).await;
    let redirecting = redirect_to(&elsewhere).await;
    let redirected = connect(&redirecting).read().await;

    assert_eq!(redirected, Err(ApiFailure::Redirected));
    assert_eq!(redirecting.requests().len(), 1);
    assert!(elsewhere.requests().is_empty());
}
