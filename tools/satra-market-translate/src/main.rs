mod census;
mod config;
mod evaluate;
mod fetch;
mod live;
mod output;
mod sign;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    time::SystemTime,
};

use clap::Parser;
use satra_ext_seanime::parse_marketplace;
use tokio::{sync::Semaphore, task::JoinSet};

use crate::{
    config::{ConfigError, Curation, SourcesFile},
    evaluate::{EvaluationContext, evaluate},
    fetch::{CachePolicy, FetchFailure, Fetcher},
    output::{OutputError, write_outputs},
    sign::SignError,
};

#[derive(Debug, Parser)]
#[command(
    name = "satra-market-translate",
    version,
    about = "Translate Seanime marketplaces into the Satra extension index"
)]
struct Cli {
    #[arg(long, default_value = "marketplace")]
    out: PathBuf,
    #[arg(long)]
    sources: Option<PathBuf>,
    #[arg(long)]
    cache: Option<PathBuf>,
    #[arg(long)]
    offline: bool,
    #[arg(long)]
    skip_live: bool,
    #[arg(long = "only")]
    only: Vec<String>,
    #[arg(long, default_value_t = 8)]
    jobs: usize,
    #[arg(long)]
    sign_key: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
enum RunError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Fetch(#[from] FetchFailure),
    #[error("{source_name} is not a Seanime marketplace")]
    Marketplace {
        source_name: String,
        #[source]
        source: satra_ext_seanime::MarketplaceError,
    },
    #[error("{source_name} is not UTF-8")]
    MarketplaceEncoding { source_name: String },
    #[error("evaluation task failed")]
    Task(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Output(#[from] OutputError),
    #[error(transparent)]
    Sign(#[from] SignError),
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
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

async fn run(cli: Cli) -> Result<(), RunError> {
    let sources_path = cli
        .sources
        .clone()
        .unwrap_or_else(|| cli.out.join("sources.toml"));
    let sources = SourcesFile::load(&sources_path)?;
    let curation = Curation::load_all(&cli.out.join("curation"))?;
    let cache = cli
        .cache
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("satra-market-cache"));
    let fetcher = Arc::new(Fetcher::new(cache, cli.offline)?);
    let checked_at = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();

    let mut evaluations = Vec::new();

    for list in &sources.source {
        eprintln!("reading {} ({})", list.name, list.url);

        let document = fetcher.get(&list.url, CachePolicy::Refresh).await?;
        let text = String::from_utf8(document).map_err(|_| RunError::MarketplaceEncoding {
            source_name: list.name.clone(),
        })?;
        let (entries, skipped) =
            parse_marketplace(&text).map_err(|source| RunError::Marketplace {
                source_name: list.name.clone(),
                source,
            })?;

        eprintln!("{} entries, {skipped} unreadable", entries.len());

        let permits = Arc::new(Semaphore::new(cli.jobs.max(1)));
        let mut tasks = JoinSet::new();

        for entry in entries {
            if !cli.only.is_empty() && !cli.only.contains(&entry.manifest.id) {
                continue;
            }

            let context = EvaluationContext {
                fetcher: Arc::clone(&fetcher),
                source: list.clone(),
                curation: curation.get(&entry.manifest.id).cloned(),
                live: !(cli.skip_live || cli.offline),
                checked_at: checked_at.clone(),
            };
            let permits = Arc::clone(&permits);

            tasks.spawn(async move {
                let _permit = permits.acquire_owned().await;
                evaluate(entry, context).await
            });
        }

        while let Some(finished) = tasks.join_next().await {
            let evaluation = finished?;

            eprintln!(
                "{:<48} {}",
                evaluation.entry.manifest.id,
                evaluation.decision.describe()
            );
            evaluations.push(evaluation);
        }
    }

    evaluations.sort_by(|left, right| left.entry.manifest.id.cmp(&right.entry.manifest.id));

    let index_path = write_outputs(&cli.out, &sources, &evaluations, &checked_at)?;

    if let Some(key) = &cli.sign_key {
        sign::sign_file(&index_path, key)?;
    }
    report_totals(&evaluations, &cli.out);
    Ok(())
}

fn report_totals(evaluations: &[evaluate::Evaluation], out: &Path) {
    let included = evaluations
        .iter()
        .filter(|evaluation| evaluation.decision.is_included())
        .count();

    eprintln!(
        "{included} of {} extensions included; outputs in {}",
        evaluations.len(),
        out.display()
    );
}
