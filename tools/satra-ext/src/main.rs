use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use satra_ext_runtime::{CallTrace, NetworkOutcome};
use satra_ext_seanime::{
    LoadError, ProviderError, SeanimeManifest, SeanimeProvider, SeanimeProviderSpec, SourceError,
    analyze, classify, prepare_source,
};
use satra_net::{AddressPolicy, ClientProfile, FetchError, FetchRequest, ScopedClient};
use serde_json::{Value, json};

#[derive(Debug, Parser)]
#[command(
    name = "satra-ext",
    version,
    about = "Inspect and run Seanime extensions in the Satra runtime"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, clap::Args)]
struct ExtensionInput {
    manifest: PathBuf,
    #[arg(long)]
    payload: Option<PathBuf>,
}

#[derive(Debug, clap::Args)]
struct RuntimeOptions {
    #[arg(long = "pref", value_parser = parse_preference)]
    preferences: Vec<(String, String)>,
    #[arg(long)]
    allow_private_network: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    Analyze {
        #[command(flatten)]
        input: ExtensionInput,
    },
    Transpile {
        #[command(flatten)]
        input: ExtensionInput,
        #[command(flatten)]
        runtime: RuntimeOptions,
    },
    Probe {
        #[command(flatten)]
        input: ExtensionInput,
        #[command(flatten)]
        runtime: RuntimeOptions,
    },
    Call {
        #[command(flatten)]
        input: ExtensionInput,
        #[command(flatten)]
        runtime: RuntimeOptions,
        method: String,
        arguments: Vec<String>,
    },
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("{path} could not be read")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not a Seanime manifest")]
    Manifest {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("the manifest has no payload; pass --payload or give it a payloadURI")]
    NoPayload,
    #[error("payload download failed")]
    Download(#[source] FetchError),
    #[error("payload download answered HTTP {status}")]
    DownloadStatus { status: u16 },
    #[error("argument {index} is not JSON")]
    Argument {
        index: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("method names are limited to the Seanime provider interface; {method} is not one")]
    UnknownMethod { method: String },
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

const PROVIDER_METHODS: [&str; 11] = [
    "search",
    "smartSearch",
    "getTorrentInfoHash",
    "getTorrentMagnetLink",
    "getLatest",
    "getSettings",
    "findEpisodes",
    "findEpisodeServer",
    "findChapters",
    "findChapterPages",
    "getEpisodeServers",
];

fn parse_preference(raw: &str) -> Result<(String, String), String> {
    raw.split_once('=')
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .ok_or_else(|| format!("expected key=value, got {raw:?}"))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(output) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&output).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");

            let mut source = std::error::Error::source(&error);

            while let Some(cause) = source {
                eprintln!("  caused by: {cause}");
                source = cause.source();
            }
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<Value, CliError> {
    match cli.command {
        Command::Analyze { input } => {
            let (manifest, payload) = load_input(&input).await?;

            let analysis = analyze(&payload, manifest.language);
            let (level, findings) = classify(manifest.kind, &analysis);
            Ok(json!({
                "id": manifest.id,
                "kind": manifest.kind.as_str(),
                "level": level.as_str(),
                "findings": findings.iter().map(|finding| finding.describe()).collect::<Vec<_>>(),
                "analysis": analysis.ok(),
            }))
        }
        Command::Transpile { input, runtime } => {
            let (manifest, payload) = load_input(&input).await?;

            let source = prepare_source(&manifest, &payload, &runtime.preferences)?;
            Ok(Value::String(source))
        }
        Command::Probe { input, runtime } => {
            let provider = start(&input, runtime).await?;
            let probe = provider.probe().await?;
            let settings = provider.settings().await?;
            Ok(json!({ "probe": probe, "settings": settings }))
        }
        Command::Call {
            input,
            runtime,
            method,
            arguments,
        } => {
            let method = PROVIDER_METHODS
                .iter()
                .copied()
                .find(|known| *known == method)
                .ok_or(CliError::UnknownMethod { method })?;
            let arguments = arguments
                .iter()
                .enumerate()
                .map(|(index, raw)| {
                    serde_json::from_str(raw).map_err(|source| CliError::Argument { index, source })
                })
                .collect::<Result<Vec<Value>, _>>()?;

            let provider = start(&input, runtime).await?;
            match provider.call_raw(method, arguments).await {
                Ok((result, trace)) => {
                    print_trace(&trace);
                    Ok(result)
                }
                Err(error) => {
                    if let ProviderError::Call { trace, .. } = &error {
                        print_trace(trace);
                    }
                    Err(error.into())
                }
            }
        }
    }
}

fn print_trace(trace: &CallTrace) {
    for event in &trace.network {
        match &event.outcome {
            NetworkOutcome::Response {
                status,
                bot_challenge,
            } => {
                let challenge = if *bot_challenge { " bot challenge" } else { "" };

                eprintln!(
                    "[net] {} {} -> {status}{challenge}",
                    event.method, event.url
                );
            }
            NetworkOutcome::Failed { reason } => {
                eprintln!("[net] {} {} -> failed: {reason}", event.method, event.url);
            }
        }
    }
    for line in &trace.logs {
        eprintln!("[{}] {}", line.level.as_str(), line.message);
    }
}

async fn start(
    input: &ExtensionInput,
    runtime: RuntimeOptions,
) -> Result<SeanimeProvider, CliError> {
    let (manifest, payload) = load_input(input).await?;

    let mut spec = SeanimeProviderSpec::new(manifest, payload);

    spec.saved_preferences = runtime.preferences;
    if runtime.allow_private_network {
        spec.network.address_policy = AddressPolicy::AllowPrivate;
    }
    Ok(SeanimeProvider::load(spec, tokio::runtime::Handle::current()).await?)
}

async fn load_input(input: &ExtensionInput) -> Result<(SeanimeManifest, String), CliError> {
    let manifest_text = read(&input.manifest).await?;
    let manifest: SeanimeManifest =
        serde_json::from_str(&manifest_text).map_err(|source| CliError::Manifest {
            path: input.manifest.clone(),
            source,
        })?;

    let payload = if let Some(path) = &input.payload {
        read(path).await?
    } else if !manifest.payload.trim().is_empty() {
        manifest.payload.clone()
    } else if !manifest.payload_uri.trim().is_empty() {
        download(manifest.payload_uri.trim()).await?
    } else {
        return Err(CliError::NoPayload);
    };
    Ok((manifest, payload))
}

async fn read(path: &Path) -> Result<String, CliError> {
    tokio::fs::read_to_string(path)
        .await
        .map_err(|source| CliError::Read {
            path: path.to_owned(),
            source,
        })
}

async fn download(url: &str) -> Result<String, CliError> {
    let client = ScopedClient::new(ClientProfile::default()).map_err(CliError::Download)?;
    let response = client
        .fetch(FetchRequest::get(url))
        .await
        .map_err(CliError::Download)?;

    if !response.is_success() {
        return Err(CliError::DownloadStatus {
            status: response.status,
        });
    }
    Ok(response.text_lossy())
}
