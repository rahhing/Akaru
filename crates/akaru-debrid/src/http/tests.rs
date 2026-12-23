use std::time::Duration;

use akaru_net::FetchResponse;
use akaru_secrets::{MemorySecretStore, SecretId};
use serde_json::{Value, json};
use url::Url;

use super::{Http, retry_after};
use crate::{
    DebridError::{self, *},
    ProviderKind::{self, *},
    ResponseIssue,
    rules::{Code, Refusal},
};

const WAIT: Option<Duration> = Some(Duration::from_secs(9));

type Expected = fn(ProviderKind) -> DebridError;

fn service_error(
    provider: ProviderKind,
    status: u16,
    code: Option<Code<'_>>,
    retry_after: Option<Duration>,
) -> DebridError {
    Refusal {
        status,
        code,
        retry_after,
    }
    .error(provider)
}

fn authentication(provider: ProviderKind) -> DebridError {
    Authentication { provider }
}

fn permission_denied(provider: ProviderKind) -> DebridError {
    PermissionDenied { provider }
}

fn quota(provider: ProviderKind) -> DebridError {
    Quota { provider }
}

fn not_cached(provider: ProviderKind) -> DebridError {
    NotCached { provider }
}

fn unsupported_file(provider: ProviderKind) -> DebridError {
    UnsupportedFile { provider }
}

fn not_found(provider: ProviderKind) -> DebridError {
    NotFound { provider }
}

fn duplicate_transfer(provider: ProviderKind) -> DebridError {
    DuplicateTransfer { provider }
}

fn rate_limited(provider: ProviderKind) -> DebridError {
    RateLimited {
        provider,
        retry_after: WAIT,
    }
}

fn provider_outage(provider: ProviderKind) -> DebridError {
    ProviderOutage {
        provider,
        retry_after: WAIT,
    }
}

fn redirect(provider: ProviderKind) -> DebridError {
    Redirect { provider }
}

fn rejected(provider: ProviderKind) -> DebridError {
    Rejected {
        provider,
        status: 418,
    }
}

const TEXT_CODES: &[(ProviderKind, Expected, &[&str])] = &[
    (
        TorBox,
        authentication,
        &["NO_AUTH", "BAD_TOKEN", "AUTH_ERROR"],
    ),
    (
        TorBox,
        quota,
        &[
            "MONTHLY_LIMIT",
            "COOLDOWN_LIMIT",
            "ACTIVE_LIMIT",
            "DOWNLOAD_TOO_LARGE",
            "DOWNLOAD_LIMIT_REACHED",
            "DAILY_BANDWIDTH_LIMIT_EXCEEDED",
            "AIRLOCK_LIMIT_REACHED",
        ],
    ),
    (TorBox, not_cached, &["DOWNLOAD_NOT_CACHED"]),
    (
        TorBox,
        unsupported_file,
        &["BOZO_TORRENT", "BOZO_FILE", "UNSUPPORTED_SITE"],
    ),
    (TorBox, not_found, &["ITEM_NOT_FOUND"]),
    (TorBox, duplicate_transfer, &["DUPLICATE_ITEM"]),
    (TorBox, rate_limited, &["RATE_LIMIT_EXCEEDED"]),
    (
        AllDebrid,
        authentication,
        &["AUTH_MISSING_APIKEY", "AUTH_BAD_APIKEY"],
    ),
    (
        AllDebrid,
        permission_denied,
        &["AUTH_BLOCKED", "AUTH_USER_BANNED", "MAGNET_MUST_BE_PREMIUM"],
    ),
    (
        AllDebrid,
        quota,
        &[
            "LINK_TOO_MANY_DOWNLOADS",
            "LINK_HOST_LIMIT_REACHED",
            "FREE_TRIAL_LIMIT_REACHED",
            "MAGNET_TOO_MANY_ACTIVE",
            "MAGNET_TOO_MANY",
            "MAGNET_TOO_LARGE",
        ],
    ),
    (
        AllDebrid,
        unsupported_file,
        &[
            "MAGNET_INVALID_FILE",
            "LINK_NOT_SUPPORTED",
            "LINK_HOST_NOT_SUPPORTED",
        ],
    ),
    (AllDebrid, not_found, &["MAGNET_INVALID_ID", "LINK_DOWN"]),
    (
        AllDebrid,
        provider_outage,
        &[
            "MAGNET_NO_SERVER",
            "LINK_HOST_UNAVAILABLE",
            "LINK_TEMPORARY_UNAVAILABLE",
            "LINK_HOST_FULL",
        ],
    ),
    (Premiumize, authentication, &["authentication_failed"]),
    (Premiumize, permission_denied, &["permission_denied"]),
    (
        Premiumize,
        quota,
        &["service_limit_reached", "account_limit_reached"],
    ),
    (Premiumize, unsupported_file, &["service_unsupported"]),
    (Premiumize, not_found, &["not_found"]),
    (Premiumize, rate_limited, &["rate_limit_reached"]),
    (
        Premiumize,
        provider_outage,
        &["service_down", "transient_error", "link_generation_failed"],
    ),
];

const REAL_DEBRID_CODES: &[(Expected, &[i64])] = &[
    (authentication, &[8, 10, 11, 12, 13]),
    (permission_denied, &[9, 14, 15, 20, 22]),
    (quota, &[18, 21, 23, 29, 36]),
    (unsupported_file, &[16, 26, 28, 30, 35]),
    (not_found, &[7, 24]),
    (duplicate_transfer, &[33]),
    (rate_limited, &[5, 34]),
    (provider_outage, &[-1, 6, 17, 19, 25]),
    (rejected, &[-2, 0, 1, 2, 3, 4, 27, 31, 32, 37, 38]),
];

const STATUSES: &[(Expected, &[u16])] = &[
    (redirect, &[301, 302, 303, 307, 308]),
    (authentication, &[401]),
    (quota, &[402]),
    (permission_denied, &[403]),
    (not_found, &[404]),
    (rate_limited, &[429]),
    (provider_outage, &[500, 502, 504, 599]),
    (rejected, &[418]),
];

const PROVIDERS: [ProviderKind; 4] = [TorBox, RealDebrid, AllDebrid, Premiumize];

fn same(actual: DebridError, expected: DebridError, case: &str) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{case}");
}

#[test]
fn every_service_code_maps_to_its_error() {
    for (owner, expected, codes) in TEXT_CODES {
        for &code in *codes {
            for provider in PROVIDERS {
                let actual = service_error(provider, 418, Some(Code::Text(code)), WAIT);
                let expected = if provider == *owner {
                    expected(provider)
                } else {
                    rejected(provider)
                };

                same(actual, expected, &format!("{provider} {code}"));
            }
        }
    }

    for (expected, codes) in REAL_DEBRID_CODES {
        for &code in *codes {
            for provider in PROVIDERS {
                let actual = service_error(provider, 418, Some(Code::Number(code)), WAIT);
                let expected = if provider == RealDebrid {
                    expected(provider)
                } else {
                    rejected(provider)
                };

                same(actual, expected, &format!("{provider} {code}"));
            }
        }
    }
}

#[test]
fn a_known_code_wins_over_the_status_and_an_unknown_one_leaves_it() {
    for provider in PROVIDERS {
        for (expected, statuses) in STATUSES {
            for &status in *statuses {
                let plain = service_error(provider, status, None, WAIT);
                let unknown = service_error(provider, status, Some(Code::Text("NEW")), WAIT);

                same(plain, expected(provider), &format!("{provider} {status}"));
                same(unknown, expected(provider), &format!("{provider} {status}"));
            }
        }

        let unavailable = service_error(provider, 503, None, WAIT);
        let without_wait = service_error(provider, 503, None, None);
        let expected = if provider == AllDebrid {
            rate_limited(provider)
        } else {
            provider_outage(provider)
        };
        let outage = ProviderOutage {
            provider,
            retry_after: None,
        };

        same(unavailable, expected, &format!("{provider} 503"));
        same(
            without_wait,
            outage,
            &format!("{provider} 503 without wait"),
        );
    }

    let known = service_error(AllDebrid, 503, Some(Code::Text("LINK_DOWN")), WAIT);

    same(known, not_found(AllDebrid), "known code with 503");
}

fn read(provider: ProviderKind, status: u16, body: Value) -> Result<Value, DebridError> {
    let http = Http::new(
        provider,
        akaru_net::ScopedClient::new(akaru_net::ClientProfile::default()).unwrap(),
        std::sync::Arc::new(MemorySecretStore::default()),
        SecretId::new("debrid/profile-fixture").unwrap(),
        Url::parse("http://127.0.0.1/").unwrap(),
    );
    let response = FetchResponse {
        status,
        body: serde_json::to_vec(&body).unwrap().into(),
        ..limited("9")
    };

    http.read_response(&response, false)
}

#[test]
fn each_service_marks_success_and_wraps_data_its_own_way() {
    let wrapped = json!({ "success": true, "status": "success", "data": { "id": 1 } });
    let no_mark = json!({ "data": { "id": 1 } });
    let failures = [
        (
            TorBox,
            json!({ "success": false, "error": "ITEM_NOT_FOUND" }),
        ),
        (
            AllDebrid,
            json!({ "status": "error", "error": { "code": "LINK_DOWN" } }),
        ),
        (
            Premiumize,
            json!({ "status": "error", "code": "not_found" }),
        ),
    ];

    for provider in [TorBox, AllDebrid] {
        assert_eq!(
            read(provider, 200, wrapped.clone()).unwrap(),
            json!({ "id": 1 })
        );
    }
    for provider in [RealDebrid, Premiumize] {
        assert_eq!(read(provider, 200, wrapped.clone()).unwrap(), wrapped);
    }
    for provider in [TorBox, AllDebrid, Premiumize] {
        let error = read(provider, 200, no_mark.clone()).unwrap_err();
        let expected = InvalidResponse {
            provider,
            issue: ResponseIssue::UnexpectedData,
        };

        same(error, expected, &provider.to_string());
    }
    for (provider, body) in failures {
        let error = read(provider, 200, body).unwrap_err();

        same(error, not_found(provider), &provider.to_string());
    }

    let numbered = read(RealDebrid, 403, json!({ "error": "x", "error_code": 7 }));

    assert_eq!(read(RealDebrid, 200, no_mark.clone()).unwrap(), no_mark);

    same(numbered.unwrap_err(), not_found(RealDebrid), "RealDebrid 7");
}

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
