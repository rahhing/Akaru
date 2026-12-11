use akaru_ext_runtime::{CallFailure, CallTrace, NetworkEvent};
use akaru_ext_seanime::{
    ExtensionKind, ProviderError, SeanimeProvider,
    types::{
        AnimeSearchOptions, AnimeTorrent, FuzzyDate, MangaSearchOptions, MangaSearchResult, Media,
        OnlinestreamSearchOptions, OnlinestreamSearchResult,
    },
};
use akaru_market::{LiveCheck, LiveOutcome, LiveRequest};
use serde::{Serialize, de::DeserializeOwned};

use crate::evaluate::error_chain;

const LIVE_QUERY: &str = "One Piece";
const LIVE_METHOD: &str = "search";
const REPORTED_REQUESTS: usize = 12;

fn sample_media() -> Media {
    Media {
        id: 21,
        id_mal: Some(21),
        status: "RELEASING".to_owned(),
        format: "TV".to_owned(),
        english_title: Some(LIVE_QUERY.to_owned()),
        romaji_title: LIVE_QUERY.to_owned(),
        episode_count: 0,
        absolute_season_offset: 0,
        synonyms: vec!["ONE PIECE".to_owned()],
        is_adult: false,
        start_date: Some(FuzzyDate {
            year: 1999,
            month: Some(10),
            day: Some(20),
        }),
    }
}

const ENGINE_ERRORS: [&str; 7] = [
    "TypeError",
    "ReferenceError",
    "RangeError",
    "SyntaxError",
    "EvalError",
    "URIError",
    "InternalError",
];

enum AttemptFailure {
    Raised { message: String },
    Engine { message: String },
    Runtime { detail: String },
}

impl AttemptFailure {
    fn of(error: &ProviderError) -> Self {
        match error {
            ProviderError::Call {
                failure: CallFailure::Thrown { message },
                ..
            } if ENGINE_ERRORS.iter().any(|name| message.contains(name)) => Self::Engine {
                message: message.clone(),
            },
            ProviderError::Call {
                failure: CallFailure::Thrown { message },
                ..
            } => Self::Raised {
                message: message.clone(),
            },
            other => Self::Runtime {
                detail: error_chain(other),
            },
        }
    }

    fn detail(&self) -> String {
        match self {
            Self::Raised { message } | Self::Engine { message } => message.clone(),
            Self::Runtime { detail } => detail.clone(),
        }
    }
}

struct Attempt {
    results: usize,
    trace: CallTrace,
    failure: Option<AttemptFailure>,
}

async fn search<T: DeserializeOwned>(
    provider: &SeanimeProvider,
    options: &impl Serialize,
) -> Attempt {
    let arguments = match serde_json::to_value(options) {
        Ok(arguments) => vec![arguments],
        Err(error) => {
            return Attempt {
                results: 0,
                trace: CallTrace::default(),
                failure: Some(AttemptFailure::Runtime {
                    detail: error.to_string(),
                }),
            };
        }
    };

    match provider
        .call_decoded::<Vec<T>>(LIVE_METHOD, arguments)
        .await
    {
        Ok((results, trace)) => Attempt {
            results: results.len(),
            trace,
            failure: None,
        },
        Err(error) => {
            let failure = Some(AttemptFailure::of(&error));
            let trace = match error {
                ProviderError::Call { trace, .. } => trace,
                _ => CallTrace::default(),
            };
            Attempt {
                results: 0,
                trace,
                failure,
            }
        }
    }
}

fn final_http_error(trace: &CallTrace) -> Option<(&NetworkEvent, u16)> {
    let last = trace.network.last()?;
    last.status()
        .filter(|status| *status >= 400)
        .map(|status| (last, status))
}

fn classify(attempt: &Attempt) -> (LiveOutcome, Option<String>) {
    if attempt.results > 0 {
        return (LiveOutcome::Results, None);
    }

    let failure = attempt.failure.as_ref().map(AttemptFailure::detail);

    if attempt.trace.met_bot_challenge() {
        let detail = failure
            .unwrap_or_else(|| "the site answered with a bot-protection challenge".to_owned());

        return (LiveOutcome::BotChallenge, Some(detail));
    }
    if let Some(reason) = attempt
        .trace
        .network_failures()
        .find_map(NetworkEvent::failure)
    {
        return (LiveOutcome::Unreachable, Some(reason.to_owned()));
    }
    if let Some((event, status)) = final_http_error(&attempt.trace) {
        let detail =
            failure.unwrap_or_else(|| format!("{} {} answered {status}", event.method, event.url));

        return (LiveOutcome::HttpError, Some(detail));
    }

    match &attempt.failure {
        Some(AttemptFailure::Raised { message }) => (
            LiveOutcome::Empty,
            Some(format!("the extension reported: {message}")),
        ),
        Some(AttemptFailure::Engine { .. } | AttemptFailure::Runtime { .. }) => {
            (LiveOutcome::Failed, failure)
        }
        None => (LiveOutcome::Empty, Some("no results".to_owned())),
    }
}

fn reported_requests(trace: &CallTrace) -> Vec<LiveRequest> {
    trace
        .network
        .iter()
        .take(REPORTED_REQUESTS)
        .map(|event| LiveRequest {
            method: event.method.clone(),
            url: event.url.clone(),
            status: event.status(),
            bot_challenge: event.bot_challenge(),
            failure: event.failure().map(str::to_owned),
        })
        .collect()
}

pub fn needs_configuration() -> LiveCheck {
    LiveCheck {
        method: LIVE_METHOD.to_owned(),
        query: LIVE_QUERY.to_owned(),
        outcome: LiveOutcome::NeedsConfiguration,
        results: 0,
        failure: Some("the extension needs user configuration before it can search".to_owned()),
        requests: Vec::new(),
    }
}

pub async fn live_check(provider: &SeanimeProvider) -> Option<LiveCheck> {
    let attempt = match provider.kind() {
        ExtensionKind::AnimeTorrentProvider => {
            search::<AnimeTorrent>(
                provider,
                &AnimeSearchOptions {
                    media: sample_media(),
                    query: LIVE_QUERY.to_owned(),
                },
            )
            .await
        }
        ExtensionKind::OnlinestreamProvider => {
            search::<OnlinestreamSearchResult>(
                provider,
                &OnlinestreamSearchOptions {
                    media: sample_media(),
                    query: LIVE_QUERY.to_owned(),
                    dub: false,
                    year: 1999,
                },
            )
            .await
        }
        ExtensionKind::MangaProvider => {
            search::<MangaSearchResult>(
                provider,
                &MangaSearchOptions {
                    query: LIVE_QUERY.to_owned(),
                    year: 1997,
                },
            )
            .await
        }
        ExtensionKind::NovelProvider
        | ExtensionKind::CustomSource
        | ExtensionKind::Plugin
        | ExtensionKind::Unknown => {
            return None;
        }
    };

    let (outcome, failure) = classify(&attempt);
    Some(LiveCheck {
        method: LIVE_METHOD.to_owned(),
        query: LIVE_QUERY.to_owned(),
        outcome,
        results: attempt.results,
        failure,
        requests: reported_requests(&attempt.trace),
    })
}

#[cfg(test)]
mod tests {
    use akaru_ext_runtime::{CallTrace, NetworkEvent, NetworkOutcome};
    use akaru_market::LiveOutcome;

    use super::{Attempt, AttemptFailure, classify};

    fn event(outcome: NetworkOutcome) -> NetworkEvent {
        NetworkEvent {
            method: "GET".to_owned(),
            url: "https://example.org/search".to_owned(),
            outcome,
        }
    }

    fn attempt(
        results: usize,
        network: Vec<NetworkEvent>,
        failure: Option<AttemptFailure>,
    ) -> Attempt {
        Attempt {
            results,
            trace: CallTrace {
                logs: Vec::new(),
                network,
            },
            failure,
        }
    }

    fn raised(message: &str) -> Option<AttemptFailure> {
        Some(AttemptFailure::Raised {
            message: message.to_owned(),
        })
    }

    fn engine(message: &str) -> Option<AttemptFailure> {
        Some(AttemptFailure::Engine {
            message: message.to_owned(),
        })
    }

    #[test]
    fn outcomes_follow_the_trace() {
        let ok = event(NetworkOutcome::Response {
            status: 200,
            bot_challenge: false,
        });
        let challenged = event(NetworkOutcome::Response {
            status: 403,
            bot_challenge: true,
        });
        let missing = event(NetworkOutcome::Response {
            status: 404,
            bot_challenge: false,
        });
        let unreachable = event(NetworkOutcome::Failed {
            reason: "dns error".to_owned(),
        });

        let outcome = |attempt: Attempt| classify(&attempt).0;

        assert_eq!(
            outcome(attempt(3, vec![challenged.clone()], None)),
            LiveOutcome::Results
        );
        assert_eq!(
            outcome(attempt(0, vec![challenged], None)),
            LiveOutcome::BotChallenge
        );
        assert_eq!(
            outcome(attempt(0, vec![unreachable], raised("x"))),
            LiveOutcome::Unreachable
        );
        assert_eq!(
            outcome(attempt(0, vec![ok.clone(), missing.clone()], None)),
            LiveOutcome::HttpError
        );
        assert_eq!(
            outcome(attempt(0, vec![missing, ok.clone()], raised("Error: none"))),
            LiveOutcome::Empty
        );
        assert_eq!(
            outcome(attempt(0, vec![ok.clone()], engine("TypeError: x"))),
            LiveOutcome::Failed
        );
        assert_eq!(outcome(attempt(0, vec![ok], None)), LiveOutcome::Empty);
    }

    #[test]
    fn wrapped_engine_errors_still_count_as_engine_errors() {
        let error = akaru_ext_seanime::ProviderError::Call {
            method: "search",
            failure: akaru_ext_runtime::CallFailure::Thrown {
                message: "Error: TypeError: not a function".to_owned(),
            },
            trace: CallTrace::default(),
        };

        assert!(matches!(
            AttemptFailure::of(&error),
            AttemptFailure::Engine { .. }
        ));
    }
}
