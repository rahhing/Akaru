use url::Url;

use super::{ApiFailure, RETRY_AFTER, assert_bearer, rate_limit, redirect_to};
use crate::{Response, Server};

const KEY: &str = "contract-key";

pub async fn check_debrid(
    rejection: Response,
    account: impl AsyncFn(Url, Option<&str>) -> Result<(), ApiFailure>,
) {
    let idle = Server::start(|_| Response::new(200, "{}")).await;
    let missing = account(idle.endpoint(""), None).await;

    assert_eq!(missing, Err(ApiFailure::MissingCredential));
    assert!(idle.requests().is_empty());

    let replies = [
        (rejection, ApiFailure::Rejected),
        (
            rate_limit(),
            ApiFailure::RateLimited {
                retry_after: Some(RETRY_AFTER),
            },
        ),
        (Response::new(200, "not JSON"), ApiFailure::Malformed),
    ];

    for (reply, failure) in replies {
        let server = Server::start(move |_| reply.clone()).await;
        let result = account(server.endpoint(""), Some(KEY)).await;
        let requests = server.requests();

        assert_eq!(result, Err(failure));
        assert_eq!(requests.len(), 1, "{failure:?} must not be retried");

        assert_bearer(&requests[0], KEY);
    }

    let elsewhere = Server::start(|_| Response::new(200, "{}")).await;
    let redirecting = redirect_to(&elsewhere).await;
    let redirected = account(redirecting.endpoint(""), Some(KEY)).await;

    assert_eq!(redirected, Err(ApiFailure::Redirected));
    assert_eq!(redirecting.requests().len(), 1);
    assert!(elsewhere.requests().is_empty());
}
