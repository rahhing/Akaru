mod sources;

use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use akaru_ids::{DatasetError, sign};
use minisign::{PError, SecretKeyBox};
use reqwest::blocking::Client;
use tempfile::NamedTempFile;

use crate::sources::{SourceError, merge};

const OFFLINE: (&str, &str) = (
    "offline.json",
    "https://github.com/manami-project/anime-offline-database/releases/latest/download/anime-offline-database-minified.json",
);
const ANIME_LISTS: (&str, &str) = (
    "anime-list.xml",
    "https://raw.githubusercontent.com/Anime-Lists/anime-lists/master/anime-list.xml",
);
const FRIBB: (&str, &str) = (
    "fribb.json",
    "https://raw.githubusercontent.com/Fribb/anime-lists/master/anime-list-full.json",
);
const MAX_SOURCE_BYTES: u64 = 96 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error("usage: akaru-ids-build --key PATH --output PATH [--sources-dir PATH]")]
    Arguments,
    #[error("could not open signing key at {path:?}")]
    ReadKey {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid signing key at {path:?}")]
    Key {
        path: PathBuf,
        #[source]
        source: PError,
    },
    #[error("an output path resolves to the signing key")]
    KeyOutput,
    #[error("could not create the source HTTP client")]
    HttpClient(#[source] reqwest::Error),
    #[error("could not fetch {name}")]
    Fetch {
        name: &'static str,
        #[source]
        source: reqwest::Error,
    },
    #[error("could not read {name}")]
    Read {
        name: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("source {0} exceeds {MAX_SOURCE_BYTES} bytes")]
    SourceSize(&'static str),
    #[error("could not merge dataset sources")]
    Merge(#[from] SourceError),
    #[error("could not build signed dataset")]
    Sign(#[from] DatasetError),
    #[error("could not write {path:?}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

struct Options {
    key: PathBuf,
    output: PathBuf,
    sources: Option<PathBuf>,
}

impl Options {
    fn parse() -> Result<Self, BuildError> {
        let mut args = env::args_os().skip(1);
        let (mut key, mut output, mut sources) = (None, None, None);

        while let Some(flag) = args.next() {
            let path = PathBuf::from(args.next().ok_or(BuildError::Arguments)?);
            let slot = match flag.to_str() {
                Some("--key") => &mut key,
                Some("--output") => &mut output,
                Some("--sources-dir") => &mut sources,
                _ => return Err(BuildError::Arguments),
            };

            if slot.replace(path).is_some() {
                return Err(BuildError::Arguments);
            }
        }

        Ok(Self {
            key: key.ok_or(BuildError::Arguments)?,
            output: output.ok_or(BuildError::Arguments)?,
            sources,
        })
    }
}

enum Inputs {
    Local(PathBuf),
    Remote(Client),
}

impl Inputs {
    fn load(&self, (name, url): (&'static str, &str)) -> Result<Vec<u8>, BuildError> {
        let read_error = |source| BuildError::Read { name, source };
        let input: Box<dyn Read> = match self {
            Self::Local(dir) => Box::new(fs::File::open(dir.join(name)).map_err(read_error)?),
            Self::Remote(client) => Box::new(
                client
                    .get(url)
                    .send()
                    .and_then(reqwest::blocking::Response::error_for_status)
                    .map_err(|source| BuildError::Fetch { name, source })?,
            ),
        };
        let mut bytes = Vec::new();

        input
            .take(MAX_SOURCE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(read_error)?;

        if bytes.len() as u64 > MAX_SOURCE_BYTES {
            return Err(BuildError::SourceSize(name));
        }

        Ok(bytes)
    }
}

fn stage(path: &Path, bytes: &[u8]) -> Result<NamedTempFile, BuildError> {
    let write_error = |source| BuildError::Write {
        path: path.into(),
        source,
    };
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let mut file = NamedTempFile::new_in(parent).map_err(write_error)?;

    file.write_all(bytes).map_err(write_error)?;
    file.as_file().sync_all().map_err(write_error)?;

    Ok(file)
}

fn build(opts: Options) -> Result<(), BuildError> {
    let key_path = opts
        .key
        .canonicalize()
        .map_err(|source| BuildError::ReadKey {
            path: opts.key,
            source,
        })?;
    let key = SecretKeyBox::from(fs::read_to_string(&key_path).map_err(|source| {
        BuildError::ReadKey {
            path: key_path.clone(),
            source,
        }
    })?)
    .into_unencrypted_secret_key()
    .map_err(|source| BuildError::Key {
        path: key_path.clone(),
        source,
    })?;
    let mut signature_path = opts.output.clone().into_os_string();

    signature_path.push(".minisig");

    let signature_path = PathBuf::from(signature_path);

    for path in [&opts.output, &signature_path] {
        if path.canonicalize().is_ok_and(|path| path == key_path) {
            return Err(BuildError::KeyOutput);
        }
    }

    let inputs = match opts.sources {
        Some(dir) => Inputs::Local(dir),
        None => {
            let _ = rustls_rustcrypto::provider().install_default();
            let client = Client::builder()
                .user_agent(concat!("Akaru/", env!("CARGO_PKG_VERSION")))
                .https_only(true)
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(BuildError::HttpClient)?;

            Inputs::Remote(client)
        }
    };
    let offline = inputs.load(OFFLINE)?;
    let anime_lists = inputs.load(ANIME_LISTS)?;
    let fribb = inputs.load(FRIBB)?;

    let dataset = merge(&offline, &anime_lists, &fribb)?;
    let signed = sign(&dataset, &key)?;
    let payload = stage(&opts.output, &signed.payload)?;
    let signature = stage(&signature_path, &signed.signature)?;

    for (file, path) in [(payload, opts.output), (signature, signature_path)] {
        file.persist(&path).map_err(|error| BuildError::Write {
            path,
            source: error.error,
        })?;
    }

    println!(
        "{} catalog entries, {} episode rules, {} bytes",
        dataset.entries().len(),
        dataset.rules().len(),
        signed.payload.len()
    );

    Ok(())
}

fn main() -> ExitCode {
    match Options::parse().and_then(build) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");

            let mut source = std::error::Error::source(&error);

            while let Some(error) = source {
                eprintln!("  {error}");
                source = error.source();
            }

            ExitCode::FAILURE
        }
    }
}
