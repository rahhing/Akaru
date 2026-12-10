use std::{num::NonZeroUsize, sync::Arc, time::Duration};

use satra_ext_seanime::{
    Analysis, CompatLevel, ExtensionKind, Finding, MarketplaceEntry, ProviderProbe,
    SeanimeManifest, SeanimeProvider, SeanimeProviderSpec, analyze, classify,
    types::ProviderSettings,
};
use satra_market::{LiveCheck, LiveOutcome};

use crate::{
    config::{Curation, SourceList},
    fetch::{CachePolicy, Fetcher, sha256_hex},
    live::{live_check, needs_configuration},
};

const EVALUATION_BUDGET: Duration = Duration::from_secs(240);

pub struct EvaluationContext {
    pub fetcher: Arc<Fetcher>,
    pub source: SourceList,
    pub curation: Option<Curation>,
    pub live: bool,
    pub checked_at: String,
}

pub struct ResolvedPayload {
    pub text: String,
    pub sha256: String,
    pub uri: String,
    pub manifest_uri: String,
}

pub struct Evaluation {
    pub entry: MarketplaceEntry,
    pub source: SourceList,
    pub checked_at: String,
    pub payload: Option<ResolvedPayload>,
    pub analysis: Option<Analysis>,
    pub level: Option<CompatLevel>,
    pub findings: Vec<Finding>,
    pub probe: Option<ProviderProbe>,
    pub settings: Option<ProviderSettings>,
    pub live: Option<LiveCheck>,
    pub curation_notes: Vec<String>,
    pub decision: Decision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Included,
    Excluded(Exclusion),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exclusion {
    Plugin,
    NotAProvider {
        kind: ExtensionKind,
    },
    Blocked {
        reason: String,
    },
    PayloadUnavailable {
        detail: String,
    },
    Static {
        level: CompatLevel,
    },
    Deprecated,
    LoadFailed {
        detail: String,
    },
    NoProviderClass,
    ConstructorFailed {
        detail: String,
    },
    MissingMethods {
        methods: Vec<String>,
    },
    SettingsFailed {
        detail: String,
    },
    BrokenUpstream {
        live: Option<String>,
    },
    LiveCheck {
        outcome: LiveOutcome,
        detail: String,
    },
    TimedOut,
}

impl Decision {
    pub fn is_included(&self) -> bool {
        matches!(self, Self::Included)
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Included => "included".to_owned(),
            Self::Excluded(exclusion) => format!("excluded: {}", exclusion.describe()),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Included => "included",
            Self::Excluded(exclusion) => exclusion.code(),
        }
    }
}

impl Exclusion {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::NotAProvider { .. } => "not-a-provider",
            Self::Blocked { .. } => "blocked",
            Self::PayloadUnavailable { .. } => "payload-unavailable",
            Self::Static { .. } => "static-analysis",
            Self::Deprecated => "deprecated-upstream",
            Self::LoadFailed { .. } => "load-failed",
            Self::NoProviderClass => "no-provider-class",
            Self::ConstructorFailed { .. } => "constructor-failed",
            Self::MissingMethods { .. } => "missing-methods",
            Self::SettingsFailed { .. } => "settings-failed",
            Self::BrokenUpstream { .. } => "broken-upstream",
            Self::LiveCheck { outcome, .. } => match outcome {
                LiveOutcome::BotChallenge => "live-bot-challenge",
                LiveOutcome::Unreachable => "live-unreachable",
                LiveOutcome::HttpError => "live-http-error",
                LiveOutcome::Results
                | LiveOutcome::Empty
                | LiveOutcome::Failed
                | LiveOutcome::NeedsConfiguration => "live-failed",
            },
            Self::TimedOut => "timed-out",
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Plugin => "plugins are not ported".to_owned(),
            Self::NotAProvider { kind } => format!("{} is not a provider kind", kind.as_str()),
            Self::Blocked { reason } => format!("blocked by curation: {reason}"),
            Self::PayloadUnavailable { detail } => format!("payload unavailable: {detail}"),
            Self::Static { level } => format!("compatibility level is {}", level.as_str()),
            Self::Deprecated => "deprecated upstream".to_owned(),
            Self::LoadFailed { detail } => format!("does not load: {detail}"),
            Self::NoProviderClass => "defines no Provider class at runtime".to_owned(),
            Self::ConstructorFailed { detail } => format!("new Provider() throws: {detail}"),
            Self::MissingMethods { methods } => {
                format!("Provider lacks {}", methods.join(", "))
            }
            Self::SettingsFailed { detail } => format!("getSettings fails: {detail}"),
            Self::BrokenUpstream { live: None } => {
                "tagged broken upstream and the live check was not run".to_owned()
            }
            Self::BrokenUpstream { live: Some(detail) } => {
                format!("tagged broken upstream and the live check failed: {detail}")
            }
            Self::LiveCheck { outcome, detail } => {
                format!("live search ended as {}: {detail}", outcome.as_str())
            }
            Self::TimedOut => format!("evaluation exceeded {EVALUATION_BUDGET:?}"),
        }
    }
}

pub async fn evaluate(entry: MarketplaceEntry, context: EvaluationContext) -> Evaluation {
    let mut evaluation = Evaluation {
        entry,
        source: context.source.clone(),
        checked_at: context.checked_at.clone(),
        payload: None,
        analysis: None,
        level: None,
        findings: Vec::new(),
        probe: None,
        settings: None,
        live: None,
        curation_notes: context
            .curation
            .as_ref()
            .map(|curation| curation.notes.clone())
            .unwrap_or_default(),
        decision: Decision::Included,
    };

    let decision = match tokio::time::timeout(
        EVALUATION_BUDGET,
        run_checks(&mut evaluation, &context),
    )
    .await
    {
        Ok(decision) => decision,
        Err(_) => Decision::Excluded(Exclusion::TimedOut),
    };

    evaluation.decision = decision;
    evaluation
}

async fn run_checks(evaluation: &mut Evaluation, context: &EvaluationContext) -> Decision {
    let manifest = evaluation.entry.manifest.clone();

    match manifest.kind {
        ExtensionKind::Plugin => return Decision::Excluded(Exclusion::Plugin),
        kind if !kind.is_provider() => {
            return Decision::Excluded(Exclusion::NotAProvider { kind });
        }
        _ => {}
    }
    if let Some(curation) = context.curation.as_ref().filter(|curation| curation.block) {
        return Decision::Excluded(Exclusion::Blocked {
            reason: curation.reason.clone(),
        });
    }

    let manifest = match upstream_manifest(&manifest, &context.fetcher).await {
        Ok(Some(upstream)) => upstream,
        Ok(None) => manifest,
        Err(detail) => {
            evaluation.curation_notes.push(format!(
                "upstream manifest unavailable, listing copy used: {detail}"
            ));
            manifest
        }
    };

    evaluation.entry.manifest = manifest.clone();

    let payload = match resolve_payload(&manifest, &context.fetcher).await {
        Ok(payload) => payload,
        Err(detail) => return Decision::Excluded(Exclusion::PayloadUnavailable { detail }),
    };

    let analysis = analyze(&payload.text, manifest.language);
    let (level, findings) = classify(manifest.kind, &analysis);

    evaluation.level = Some(level);
    evaluation.findings = findings;
    evaluation.analysis = analysis.ok();

    let payload_text = payload.text.clone();

    evaluation.payload = Some(payload);

    if level > CompatLevel::Compatible {
        return Decision::Excluded(Exclusion::Static { level });
    }
    if evaluation.entry.community.deprecated_tag {
        return Decision::Excluded(Exclusion::Deprecated);
    }

    let mut spec = SeanimeProviderSpec::new(manifest.clone(), payload_text);

    spec.pool_size = NonZeroUsize::MIN;

    let provider = match SeanimeProvider::load(spec, tokio::runtime::Handle::current()).await {
        Ok(provider) => provider,
        Err(error) => {
            return Decision::Excluded(Exclusion::LoadFailed {
                detail: error_chain(&error),
            });
        }
    };

    let probe = match provider.probe().await {
        Ok(probe) => probe,
        Err(error) => {
            return Decision::Excluded(Exclusion::LoadFailed {
                detail: error_chain(&error),
            });
        }
    };

    evaluation.probe = Some(probe.clone());
    if !probe.provider_defined {
        return Decision::Excluded(Exclusion::NoProviderClass);
    }
    if let Some(detail) = probe.constructor_error.clone() {
        return Decision::Excluded(Exclusion::ConstructorFailed { detail });
    }

    let missing = probe.missing_essential_methods(manifest.kind);

    if !missing.is_empty() {
        return Decision::Excluded(Exclusion::MissingMethods {
            methods: missing.into_iter().map(str::to_owned).collect(),
        });
    }

    match provider.settings().await {
        Ok(settings) => evaluation.settings = Some(settings),
        Err(error) => {
            return Decision::Excluded(Exclusion::SettingsFailed {
                detail: error_chain(&error),
            });
        }
    }
    if let Some(ProviderSettings::AnimeTorrentProvider(settings)) = &evaluation.settings
        && settings.can_smart_search
        && !probe.has_method("smartSearch")
    {
        return Decision::Excluded(Exclusion::MissingMethods {
            methods: vec!["smartSearch".to_owned()],
        });
    }

    let broken = evaluation.entry.community.broken_tag;
    let requires_config = manifest
        .user_config
        .as_ref()
        .is_some_and(|config| config.requires_config);

    if context.live || broken {
        evaluation.live = if requires_config {
            Some(needs_configuration())
        } else {
            live_check(&provider).await
        };
    }

    live_decision(evaluation.live.as_ref(), broken)
}

fn live_decision(live: Option<&LiveCheck>, broken: bool) -> Decision {
    let detail = |check: &LiveCheck| {
        check
            .failure
            .clone()
            .unwrap_or_else(|| check.outcome.as_str().to_owned())
    };

    if broken {
        return match live {
            Some(check) if check.passed() => Decision::Included,
            Some(check) => Decision::Excluded(Exclusion::BrokenUpstream {
                live: Some(detail(check)),
            }),
            None => Decision::Excluded(Exclusion::BrokenUpstream { live: None }),
        };
    }

    match live {
        Some(
            check @ LiveCheck {
                outcome:
                    LiveOutcome::BotChallenge
                    | LiveOutcome::Unreachable
                    | LiveOutcome::HttpError
                    | LiveOutcome::Failed,
                ..
            },
        ) => Decision::Excluded(Exclusion::LiveCheck {
            outcome: check.outcome,
            detail: detail(check),
        }),
        Some(_) | None => Decision::Included,
    }
}

async fn upstream_manifest(
    listing: &SeanimeManifest,
    fetcher: &Fetcher,
) -> Result<Option<SeanimeManifest>, String> {
    let uri = listing.manifest_uri.trim();

    if uri.is_empty() {
        return Ok(None);
    }

    let text = fetch_text(fetcher, uri).await?;
    let mut upstream: SeanimeManifest = serde_json::from_str(&text)
        .map_err(|error| format!("manifestURI is not a Seanime manifest: {error}"))?;

    if upstream.id.trim() != listing.id.trim() {
        return Err(format!(
            "manifestURI describes {} instead of {}",
            upstream.id, listing.id
        ));
    }
    if upstream.manifest_uri.trim().is_empty() {
        upstream.manifest_uri = listing.manifest_uri.clone();
    }
    if upstream.payload.trim().is_empty() && upstream.payload_uri.trim().is_empty() {
        upstream.payload = listing.payload.clone();
        upstream.payload_uri = listing.payload_uri.clone();
    }
    Ok(Some(upstream))
}

async fn resolve_payload(
    manifest: &SeanimeManifest,
    fetcher: &Fetcher,
) -> Result<ResolvedPayload, String> {
    if !manifest.payload.trim().is_empty() {
        return Ok(resolved(manifest.payload.clone(), String::new(), manifest));
    }
    if manifest.payload_uri.trim().is_empty() {
        return Err("neither the listing nor the upstream manifest has a payload".to_owned());
    }

    let text = fetch_text(fetcher, manifest.payload_uri.trim()).await?;
    Ok(resolved(
        text,
        manifest.payload_uri.trim().to_owned(),
        manifest,
    ))
}

fn resolved(text: String, uri: String, manifest: &SeanimeManifest) -> ResolvedPayload {
    ResolvedPayload {
        sha256: sha256_hex(text.as_bytes()),
        text,
        uri,
        manifest_uri: manifest.manifest_uri.trim().to_owned(),
    }
}

async fn fetch_text(fetcher: &Fetcher, url: &str) -> Result<String, String> {
    let bytes = fetcher
        .get(url, CachePolicy::PreferCache)
        .await
        .map_err(|error| error_chain(&error))?;
    String::from_utf8(bytes).map_err(|_| format!("{url} is not UTF-8 text"))
}

pub fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();

    while let Some(cause) = source {
        let text = cause.to_string();

        if !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = cause.source();
    }
    message
}
