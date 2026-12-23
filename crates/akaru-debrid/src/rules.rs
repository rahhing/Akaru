use std::time::Duration;

use akaru_net::FetchResponse;
use serde_json::Value;

use crate::{
    DebridError, DebridProvider, ProviderKind, alldebrid, http::Http, premiumize, realdebrid,
    torbox,
};

pub(crate) struct Rules {
    pub(crate) base: &'static str,
    pub(crate) windows: &'static [(usize, Duration)],
    pub(crate) open: fn(Http) -> Box<dyn DebridProvider>,
    pub(crate) valid_id: fn(&str) -> bool,
    pub(crate) read: for<'a> fn(&FetchResponse, &'a Value) -> Reply<'a>,
    pub(crate) data: fn(Value) -> Value,
    pub(crate) classify: fn(&Refusal<'_>) -> Option<Failure>,
}

impl Rules {
    pub(crate) fn of(provider: ProviderKind) -> &'static Self {
        match provider {
            ProviderKind::TorBox => &torbox::RULES,
            ProviderKind::RealDebrid => &realdebrid::RULES,
            ProviderKind::AllDebrid => &alldebrid::RULES,
            ProviderKind::Premiumize => &premiumize::RULES,
        }
    }
}

pub(crate) struct Reply<'a> {
    pub(crate) success: Option<bool>,
    pub(crate) code: Option<Code<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Code<'a> {
    Number(i64),
    Text(&'a str),
}

pub(crate) struct Refusal<'a> {
    pub(crate) status: u16,
    pub(crate) code: Option<Code<'a>>,
    pub(crate) retry_after: Option<Duration>,
}

impl Refusal<'_> {
    pub(crate) fn error(&self, provider: ProviderKind) -> DebridError {
        let retry_after = self.retry_after;
        let failure = (Rules::of(provider).classify)(self).or_else(|| Failure::of(self.status));

        match failure {
            Some(Failure::Authentication) => DebridError::Authentication { provider },
            Some(Failure::PermissionDenied) => DebridError::PermissionDenied { provider },
            Some(Failure::Quota) => DebridError::Quota { provider },
            Some(Failure::NotCached) => DebridError::NotCached { provider },
            Some(Failure::UnsupportedFile) => DebridError::UnsupportedFile { provider },
            Some(Failure::NotFound) => DebridError::NotFound { provider },
            Some(Failure::DuplicateTransfer) => DebridError::DuplicateTransfer { provider },
            Some(Failure::Redirect) => DebridError::Redirect { provider },
            Some(Failure::RateLimited) => DebridError::RateLimited {
                provider,
                retry_after,
            },
            Some(Failure::ProviderOutage) => DebridError::ProviderOutage {
                provider,
                retry_after,
            },
            None => DebridError::Rejected {
                provider,
                status: self.status,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Failure {
    Authentication,
    PermissionDenied,
    Quota,
    NotCached,
    UnsupportedFile,
    NotFound,
    DuplicateTransfer,
    Redirect,
    RateLimited,
    ProviderOutage,
}

impl Failure {
    fn of(status: u16) -> Option<Self> {
        Some(match status {
            301 | 302 | 303 | 307 | 308 => Self::Redirect,
            401 => Self::Authentication,
            402 => Self::Quota,
            403 => Self::PermissionDenied,
            404 => Self::NotFound,
            429 => Self::RateLimited,
            500..=599 => Self::ProviderOutage,
            _ => return None,
        })
    }
}

pub(crate) fn status_mark(document: &Value) -> Option<bool> {
    match document["status"].as_str() {
        Some("success") => Some(true),
        Some("error") => Some(false),
        _ => None,
    }
}

pub(crate) fn wrapped(mut document: Value) -> Value {
    document["data"].take()
}

pub(crate) fn numeric(id: &str) -> bool {
    id.parse::<u64>().is_ok() && id.bytes().all(|byte| byte.is_ascii_digit())
}
