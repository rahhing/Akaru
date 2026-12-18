use std::collections::BTreeSet;

use serde::Serialize;

use crate::{
    analysis::{Analysis, AnalysisError},
    manifest::ExtensionKind,
    source::SourceError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompatLevel {
    Native,
    Compatible,
    Partial,
    RequiresBrowser,
    Unsupported,
}

impl CompatLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Compatible => "compatible",
            Self::Partial => "partial",
            Self::RequiresBrowser => "requires-browser",
            Self::Unsupported => "unsupported",
        }
    }

    fn worst(self, other: Self) -> Self {
        self.max(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "kebab-case")]
pub enum Finding {
    NotAProvider { kind: ExtensionKind },
    GoExtension,
    UnknownLanguage,
    ParseFailed { messages: Vec<String> },
    RequiresBrowser,
    UnavailableApi { names: Vec<String> },
    UnknownGlobals { names: Vec<String> },
    MissingProviderClass,
    MissingMethods { methods: Vec<String> },
    UsesDynamicCode,
}

impl Finding {
    pub fn level(&self) -> CompatLevel {
        match self {
            Self::NotAProvider { .. }
            | Self::GoExtension
            | Self::UnknownLanguage
            | Self::ParseFailed { .. } => CompatLevel::Unsupported,
            Self::RequiresBrowser => CompatLevel::RequiresBrowser,
            Self::UnavailableApi { .. } => CompatLevel::Partial,
            Self::UnknownGlobals { .. }
            | Self::MissingProviderClass
            | Self::MissingMethods { .. }
            | Self::UsesDynamicCode => CompatLevel::Compatible,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAProvider { .. } => "not-a-provider",
            Self::GoExtension => "go-extension",
            Self::UnknownLanguage => "unknown-language",
            Self::ParseFailed { .. } => "parse-failed",
            Self::RequiresBrowser => "requires-browser",
            Self::UnavailableApi { .. } => "unavailable-api",
            Self::UnknownGlobals { .. } => "unknown-globals",
            Self::MissingProviderClass => "missing-provider-class",
            Self::MissingMethods { .. } => "missing-methods",
            Self::UsesDynamicCode => "uses-dynamic-code",
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::NotAProvider { kind } => format!("{} is not a provider kind", kind.as_str()),
            Self::GoExtension => "written in Go, which only Seanime itself can run".to_owned(),
            Self::UnknownLanguage => "the manifest names no supported language".to_owned(),
            Self::ParseFailed { messages } => format!("does not parse: {}", messages.join("; ")),
            Self::RequiresBrowser => "drives a headless browser through ChromeDP".to_owned(),
            Self::UnavailableApi { names } => {
                format!("uses APIs providers cannot reach: {}", names.join(", "))
            }
            Self::UnknownGlobals { names } => {
                format!(
                    "references globals the host does not define: {}",
                    names.join(", ")
                )
            }
            Self::MissingProviderClass => {
                "no top-level `class Provider` found statically".to_owned()
            }
            Self::MissingMethods { methods } => {
                format!(
                    "Provider lacks {}; those calls fail, as they do in Seanime",
                    methods.join(", ")
                )
            }
            Self::UsesDynamicCode => "evaluates code at runtime (eval or new Function)".to_owned(),
        }
    }
}

const UNAVAILABLE_FOR_PROVIDERS: &[&str] = &[
    "$anilist",
    "$bufio",
    "$database",
    "$exec",
    "$filepath",
    "$goFeed",
    "$io",
    "$mime",
    "$os",
    "$storage",
    "$ui",
    "$unsafeGoroutine",
    "$waitGroup",
    "require",
];

const KNOWN_GLOBALS: &[&str] = &[
    "AbortController",
    "AbortSignal",
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Boolean",
    "Buffer",
    "CryptoJS",
    "DataView",
    "Date",
    "Doc",
    "Error",
    "EvalError",
    "FinalizationRegistry",
    "Float32Array",
    "Float64Array",
    "FormData",
    "Function",
    "Headers",
    "Infinity",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Iterator",
    "JSON",
    "LoadDoc",
    "Map",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "RangeError",
    "ReferenceError",
    "Reflect",
    "RegExp",
    "Set",
    "SharedArrayBuffer",
    "String",
    "Symbol",
    "SyntaxError",
    "TextDecoder",
    "TextEncoder",
    "TypeError",
    "URIError",
    "URL",
    "URLSearchParams",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "$app",
    "$arrayOf",
    "$clone",
    "$Context",
    "$getUserPreference",
    "$akaru",
    "$habari",
    "$isOffline",
    "$replace",
    "$scannerUtils",
    "$sleep",
    "$store",
    "$toBytes",
    "$toError",
    "$toPointer",
    "$toString",
    "$torrentUtils",
    "$unmarshal",
    "arguments",
    "atob",
    "btoa",
    "clearInterval",
    "clearTimeout",
    "console",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "eval",
    "fetch",
    "globalThis",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "performance",
    "queueMicrotask",
    "setInterval",
    "setTimeout",
    "structuredClone",
    "undefined",
    "unescape",
];

pub fn classify(
    kind: ExtensionKind,
    analysis: &Result<Analysis, AnalysisError>,
) -> (CompatLevel, Vec<Finding>) {
    let mut findings = Vec::new();

    if !kind.is_provider() {
        findings.push(Finding::NotAProvider { kind });
    }

    match analysis {
        Err(AnalysisError::Source(SourceError::GoExtension)) => findings.push(Finding::GoExtension),
        Err(AnalysisError::Source(SourceError::UnknownLanguage)) => {
            findings.push(Finding::UnknownLanguage);
        }
        Err(AnalysisError::Source(SourceError::Parse { messages }))
        | Err(AnalysisError::Source(SourceError::Transform { messages }))
        | Err(AnalysisError::Parse { messages }) => findings.push(Finding::ParseFailed {
            messages: messages.clone(),
        }),
        Err(AnalysisError::Source(SourceError::TranspilerCrashed))
        | Err(AnalysisError::AnalyzerCrashed) => findings.push(Finding::ParseFailed {
            messages: vec!["the source crashed the analyzer".to_owned()],
        }),
        Ok(analysis) => findings.extend(provider_findings(kind, analysis)),
    }

    let level = findings
        .iter()
        .map(Finding::level)
        .fold(CompatLevel::Compatible, CompatLevel::worst);
    (level, findings)
}

fn provider_findings(kind: ExtensionKind, analysis: &Analysis) -> Vec<Finding> {
    let mut findings = Vec::new();

    if analysis.globals.contains("ChromeDP") {
        findings.push(Finding::RequiresBrowser);
    }

    let unavailable: Vec<String> = UNAVAILABLE_FOR_PROVIDERS
        .iter()
        .filter(|name| analysis.globals.contains(**name))
        .map(|name| (*name).to_owned())
        .collect();

    if !unavailable.is_empty() {
        findings.push(Finding::UnavailableApi { names: unavailable });
    }

    let known: BTreeSet<&str> = KNOWN_GLOBALS.iter().copied().collect();
    let unknown: Vec<String> = analysis
        .globals
        .iter()
        .filter(|name| {
            !known.contains(name.as_str())
                && !UNAVAILABLE_FOR_PROVIDERS.contains(&name.as_str())
                && name.as_str() != "ChromeDP"
        })
        .cloned()
        .collect();

    if !unknown.is_empty() {
        findings.push(Finding::UnknownGlobals { names: unknown });
    }

    if !analysis.provider_class {
        findings.push(Finding::MissingProviderClass);
    } else {
        let missing: Vec<String> = kind
            .required_methods()
            .iter()
            .filter(|method| !analysis.provider_methods.contains(**method))
            .map(|method| (*method).to_owned())
            .collect();
        if !missing.is_empty() {
            findings.push(Finding::MissingMethods { methods: missing });
        }
    }

    if analysis.uses_eval || analysis.uses_function_constructor {
        findings.push(Finding::UsesDynamicCode);
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::{CompatLevel, Finding, classify};
    use crate::{
        analysis::analyze,
        manifest::{ExtensionKind, Language},
    };

    #[test]
    fn chromedp_providers_require_a_browser() {
        let analysis = analyze(
            "class Provider { async search() { const b = await ChromeDP.newBrowser(); return [] } getSettings() { return {} } findEpisodes() {} findEpisodeServer() {} }",
            Language::JavaScript,
        );

        let (level, findings) = classify(ExtensionKind::OnlinestreamProvider, &analysis);

        assert_eq!(level, CompatLevel::RequiresBrowser);
        assert!(findings.contains(&Finding::RequiresBrowser));
    }

    #[test]
    fn plugins_are_not_ported() {
        let analysis = analyze(
            "function init() { $ui.register(() => {}) }",
            Language::JavaScript,
        );

        let (level, _) = classify(ExtensionKind::Plugin, &analysis);

        assert_eq!(level, CompatLevel::Unsupported);
    }

    #[test]
    fn plain_scrapers_are_compatible() {
        let analysis = analyze(
            "class Provider { getSettings() { return { episodeServers: ['a'], supportsDub: false } } async search(o) { const r = await fetch('https://x.example.org'); return LoadDoc(await r.text())('a').map((i, e) => ({ id: e.attr('href') })) } findEpisodes() { return [] } findEpisodeServer() { return {} } }",
            Language::JavaScript,
        );

        let (level, findings) = classify(ExtensionKind::OnlinestreamProvider, &analysis);

        assert_eq!(level, CompatLevel::Compatible);
        assert!(findings.is_empty());
    }
}
