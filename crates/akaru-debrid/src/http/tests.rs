use std::time::Duration;

use akaru_net::FetchResponse;

use super::retry_after;

fn limited(value: &str) -> FetchResponse {
    FetchResponse {
        status: 429,
        status_text: String::new(),
        url: String::new(),
        redirected: false,
        headers: vec![("Retry-After".to_owned(), value.to_owned())],
        body: Default::default(),
    }
}

#[test]
fn retry_after_reads_seconds_and_dates_against_the_local_clock() {
    let far = retry_after(&limited("Fri, 31 Dec 2100 23:59:59 GMT")).unwrap();

    assert_eq!(retry_after(&limited(" 2 ")), Some(Duration::from_secs(2)));
    assert_eq!(retry_after(&limited("0")), Some(Duration::ZERO));
    assert_eq!(
        retry_after(&limited("Tue, 14 Nov 2023 22:13:27 GMT")),
        Some(Duration::ZERO)
    );
    assert!(far > Duration::from_secs(60 * 60 * 24 * 365));
    assert_eq!(retry_after(&limited("soon")), None);
}
