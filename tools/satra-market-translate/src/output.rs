use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use satra_ext_seanime::{ConfigFieldKind, SEANIME_COMPAT_VERSION, SeanimeManifest};
use satra_market::{
    CompatSummary, ConfigEntry, ConfigKind, ConfigOption, INDEX_FORMAT, IndexEntry, IndexError,
    MarketIndex, Permissions, UpstreamReference, UpstreamStatus, Verification,
    satra_id_for_seanime,
};

use crate::{
    census,
    config::SourcesFile,
    evaluate::{Decision, Evaluation},
};

const GENERATED_DIRECTORIES: [&str; 3] = ["index", "manifests", "reports"];

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("{path} could not be written")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("generated directory {path} could not be cleared")]
    Clear {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("index could not be serialized")]
    Index(#[from] IndexError),
    #[error("manifest for {id} could not be serialized")]
    Manifest {
        id: String,
        #[source]
        source: toml::ser::Error,
    },
    #[error("census could not be serialized")]
    Census(#[source] serde_json::Error),
}

pub fn write_outputs(
    out: &Path,
    sources: &SourcesFile,
    evaluations: &[Evaluation],
    checked_at: &str,
) -> Result<PathBuf, OutputError> {
    for directory in GENERATED_DIRECTORIES {
        let path = out.join(directory);
        if path.exists() {
            fs::remove_dir_all(&path).map_err(|source| OutputError::Clear { path, source })?;
        }
    }

    let entries: Vec<IndexEntry> = evaluations
        .iter()
        .filter(|evaluation| evaluation.decision.is_included())
        .filter_map(index_entry)
        .collect();

    for entry in &entries {
        let manifest = entry.manifest();
        let text = manifest.to_toml().map_err(|source| OutputError::Manifest {
            id: entry.id.clone(),
            source,
        })?;

        write(
            &out.join("manifests")
                .join(format!("{}.toml", file_stem(&entry.id))),
            &text,
        )?;
    }

    let index = MarketIndex {
        format: INDEX_FORMAT,
        name: sources.name.clone(),
        generated_at: checked_at.to_owned(),
        generator: format!("satra-market-translate/{}", env!("CARGO_PKG_VERSION")),
        seanime_compat_version: SEANIME_COMPAT_VERSION.to_owned(),
        entries,
    };
    let index_path = out.join("index").join("v1").join("index.json");

    write(&index_path, &index.to_json()?)?;

    for evaluation in evaluations
        .iter()
        .filter(|evaluation| evaluation.level.is_some())
    {
        let path = out
            .join("reports")
            .join(format!("{}.md", file_stem(&evaluation.entry.manifest.id)));

        write(&path, &report(evaluation))?;
    }

    let census = census::build(evaluations, checked_at);
    let mut census_text = serde_json::to_string_pretty(&census).map_err(OutputError::Census)?;

    census_text.push('\n');
    write(&out.join("reports").join("census.json"), &census_text)?;
    write(
        &out.join("reports").join("summary.md"),
        &summary(evaluations, checked_at),
    )?;

    Ok(index_path)
}

fn write(path: &Path, text: &str) -> Result<(), OutputError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| OutputError::Write {
            path: parent.to_owned(),
            source,
        })?;
    }
    fs::write(path, text).map_err(|source| OutputError::Write {
        path: path.to_owned(),
        source,
    })
}

fn file_stem(id: &str) -> String {
    id.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn index_entry(evaluation: &Evaluation) -> Option<IndexEntry> {
    let manifest = &evaluation.entry.manifest;
    let community = &evaluation.entry.community;
    let payload = evaluation.payload.as_ref()?;
    let analysis = evaluation.analysis.as_ref()?;
    let probe = evaluation.probe.as_ref()?;
    let level = evaluation.level?;

    let mut notes: Vec<String> = evaluation
        .findings
        .iter()
        .map(|finding| finding.describe())
        .collect();

    notes.extend(evaluation.curation_notes.iter().cloned());

    let language_tag = manifest.language_tag();

    Some(IndexEntry {
        id: satra_id_for_seanime(&manifest.id),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        kind: manifest.kind.satra_kind().to_owned(),
        runtime: "seanime-js".to_owned(),
        languages: vec![if language_tag.is_empty() {
            "multi".to_owned()
        } else {
            language_tag
        }],
        authors: [manifest.author.trim()]
            .into_iter()
            .filter(|author| !author.is_empty())
            .map(str::to_owned)
            .collect(),
        description: manifest.description.clone(),
        icon: manifest.icon.clone(),
        homepage: manifest.website.clone(),
        compat: CompatSummary {
            level: level.as_str().to_owned(),
            notes,
        },
        permissions: Permissions {
            network_domains: analysis.domains.iter().cloned().collect(),
            declared: manifest.permissions.clone(),
        },
        config: config_entries(manifest),
        upstream: UpstreamReference {
            ecosystem: "seanime".to_owned(),
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            language: manifest.language.as_str().to_owned(),
            manifest_uri: payload.manifest_uri.clone(),
            payload_uri: payload.uri.clone(),
            payload_sha256: payload.sha256.clone(),
            payload_bytes: payload.text.len(),
            source_list: evaluation.source.url.clone(),
        },
        upstream_status: UpstreamStatus {
            working: community.working_tag,
            broken: community.broken_tag,
            deprecated: community.deprecated_tag,
            stars: community.stars,
            scanned_on_version: community.scanned_on_version.clone(),
            last_working_version: community.last_working_version.clone(),
        },
        verification: Verification {
            checked_at: evaluation.checked_at.clone(),
            loaded: true,
            settings: evaluation.settings.is_some(),
            methods: probe.methods.clone(),
            live: evaluation.live.clone(),
        },
    })
}

fn config_entries(manifest: &SeanimeManifest) -> Vec<ConfigEntry> {
    manifest
        .user_config
        .iter()
        .flat_map(|config| config.fields.iter())
        .map(|field| ConfigEntry {
            key: field.name.clone(),
            label: field.label.clone(),
            kind: match field.kind {
                ConfigFieldKind::Switch => ConfigKind::Switch,
                ConfigFieldKind::Select => ConfigKind::Select,
                ConfigFieldKind::Text | ConfigFieldKind::Unknown => ConfigKind::Text,
            },
            default: field.default.clone(),
            options: field
                .options
                .iter()
                .map(|option| ConfigOption {
                    value: option.value.clone(),
                    label: option.label.clone(),
                })
                .collect(),
        })
        .collect()
}

fn list_or_none<'a>(items: impl IntoIterator<Item = &'a String>) -> String {
    let joined: Vec<String> = items.into_iter().map(|item| format!("`{item}`")).collect();
    if joined.is_empty() {
        "none".to_owned()
    } else {
        joined.join(", ")
    }
}

fn report(evaluation: &Evaluation) -> String {
    let manifest = &evaluation.entry.manifest;
    let community = &evaluation.entry.community;
    let mut text = String::new();

    let _ = writeln!(text, "# {} (`{}`)\n", manifest.name, manifest.id);
    let _ = writeln!(text, "| | |\n|---|---|");
    let _ = writeln!(text, "| Kind | {} |", manifest.kind.as_str());
    let _ = writeln!(text, "| Language | {} |", manifest.language.as_str());
    let _ = writeln!(text, "| Version | {} |", manifest.version);
    let _ = writeln!(
        text,
        "| Upstream tags | working: {}, broken: {}, deprecated: {} |",
        community.working_tag, community.broken_tag, community.deprecated_tag
    );
    let _ = writeln!(
        text,
        "| Compatibility | {} |",
        evaluation
            .level
            .map_or("not analysed", |level| level.as_str())
    );
    let _ = writeln!(text, "| Decision | {} |", evaluation.decision.describe());

    if let Some(payload) = &evaluation.payload {
        let _ = writeln!(text, "| Payload SHA-256 | `{}` |", payload.sha256);
    }

    let _ = writeln!(text, "\n## Findings\n");

    if evaluation.findings.is_empty() {
        let _ = writeln!(text, "None.");
    }
    for finding in &evaluation.findings {
        let _ = writeln!(text, "- {}", finding.describe());
    }
    for note in &evaluation.curation_notes {
        let _ = writeln!(text, "- Curation: {note}");
    }

    if let Some(analysis) = &evaluation.analysis {
        let _ = writeln!(text, "\n## Static analysis\n");
        let _ = writeln!(text, "- Host globals: {}", list_or_none(&analysis.globals));
        let _ = writeln!(
            text,
            "- Host API paths: {}",
            list_or_none(&analysis.api_paths)
        );
        let _ = writeln!(
            text,
            "- Provider methods: {}",
            list_or_none(&analysis.provider_methods)
        );
        let _ = writeln!(
            text,
            "- Placeholders: {}",
            list_or_none(&analysis.placeholders)
        );
        let _ = writeln!(text, "- Domains: {}", list_or_none(&analysis.domains));
    }

    if evaluation.probe.is_some() || evaluation.live.is_some() {
        let _ = writeln!(text, "\n## Runtime verification\n");
    }
    if let Some(probe) = &evaluation.probe {
        let _ = writeln!(
            text,
            "- Methods at runtime: {}",
            list_or_none(&probe.methods)
        );
        let _ = writeln!(
            text,
            "- getSettings: {}",
            if evaluation.settings.is_some() {
                "valid"
            } else {
                "not reached or invalid"
            }
        );
    }
    if let Some(live) = &evaluation.live {
        let _ = writeln!(
            text,
            "- Live `{}(\"{}\")`: {} ({} results{})",
            live.method,
            live.query,
            live.outcome.as_str(),
            live.results,
            live.failure
                .as_ref()
                .map(|failure| format!("; {failure}"))
                .unwrap_or_default()
        );
        for request in &live.requests {
            let answer = match (request.status, &request.failure) {
                (Some(status), _) if request.bot_challenge => format!("{status}, bot challenge"),
                (Some(status), _) => status.to_string(),
                (None, Some(failure)) => format!("failed: {failure}"),
                (None, None) => "no answer".to_owned(),
            };
            let _ = writeln!(text, "  - `{} {}` → {answer}", request.method, request.url);
        }
    }
    text
}

fn summary(evaluations: &[Evaluation], checked_at: &str) -> String {
    let mut text = String::new();
    let included = evaluations
        .iter()
        .filter(|evaluation| evaluation.decision.is_included())
        .count();
    let providers = evaluations
        .iter()
        .filter(|evaluation| evaluation.entry.manifest.kind.is_provider())
        .count();

    let _ = writeln!(text, "# Translation summary\n");
    let _ = writeln!(text, "Generated {checked_at}.\n");
    let _ = writeln!(
        text,
        "{included} of {providers} providers are included; {} plugins and other kinds are not ported.\n",
        evaluations.len() - providers
    );
    let _ = writeln!(text, "| Extension | Kind | Level | Live | Decision |");
    let _ = writeln!(text, "|---|---|---|---|---|");

    for evaluation in evaluations
        .iter()
        .filter(|evaluation| evaluation.entry.manifest.kind.is_provider())
    {
        let live = match &evaluation.live {
            Some(check) if check.passed() => format!("{} results", check.results),
            Some(check) => check.outcome.as_str().to_owned(),
            None => "not run".to_owned(),
        };
        let decision = match &evaluation.decision {
            Decision::Included => "included".to_owned(),
            Decision::Excluded(exclusion) => exclusion.describe().replace('|', "\\|"),
        };

        let _ = writeln!(
            text,
            "| `{}` | {} | {} | {} | {} |",
            evaluation.entry.manifest.id,
            evaluation.entry.manifest.kind.as_str(),
            evaluation.level.map_or("-", |level| level.as_str()),
            live,
            decision
        );
    }
    text
}
