mod catalog;
mod generate;
mod plurals;
mod slang;

use std::{
    env, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use crate::plurals::Category;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("usage: satra-i18n import [SLANG_DIR CATALOG_DIR] | generate [CATALOG_DIR OUTPUT_DIR]")]
    Usage,
    #[error("could not read {path:?}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not write {path:?}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid JSON in {path:?}")]
    Decode {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not encode JSON for {path:?}")]
    Encode {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("no English source catalog")]
    MissingSource,
    #[error("plural rules for locale {0} are undefined")]
    UnsupportedLocale(String),
    #[error("invalid catalog key {0:?}")]
    InvalidKey(String),
    #[error("{locale}/{key} has no English source")]
    UnknownKey { locale: String, key: String },
    #[error("{locale}/{key} has a comment outside the English source entry")]
    InvalidComment { locale: String, key: String },
    #[error("{locale}/{key} has a different message kind from English")]
    MessageKind { locale: String, key: String },
    #[error("{locale}/{key} is empty or contains an unsupported control character")]
    InvalidText { locale: String, key: String },
    #[error("{locale}/{key} has invalid placeholder {name:?}")]
    InvalidPlaceholder {
        locale: String,
        key: String,
        name: String,
    },
    #[error(
        "{locale}/{key} {category:?} has missing placeholders {missing:?} and unexpected placeholders {unexpected:?}"
    )]
    PlaceholderMismatch {
        locale: String,
        key: String,
        category: Option<Category>,
        missing: Vec<String>,
        unexpected: Vec<String>,
    },
    #[error("{locale}/{key} is missing the {category:?} plural form")]
    MissingForm {
        locale: String,
        key: String,
        category: Category,
    },
    #[error("{0} is missing the plural count placeholder ${{n}}")]
    MissingCount(String),
    #[error("{locale}/{key} {category:?} cannot imply a fixed count")]
    InvalidImplicitCount {
        locale: String,
        key: String,
        category: Category,
    },
    #[error("{locale}/{key} is not a Slang string or object")]
    SlangValue { locale: String, key: String },
    #[error("{locale}/{key} has malformed Slang plural forms")]
    SlangPlural {
        locale: String,
        key: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{locale}/{key} flattens to a duplicate Slang key")]
    DuplicateSlangKey { locale: String, key: String },
}

fn run() -> Result<(), Error> {
    let arguments = env::args_os().skip(1).collect::<Vec<_>>();
    let (command, paths) = arguments.split_first().ok_or(Error::Usage)?;
    let action: fn(&Path, &Path) -> Result<(), Error>;
    let defaults;

    match command.to_str() {
        Some("import") => {
            action = slang::import;
            defaults = ("lib/i18n", "tools/satra-i18n/catalogs");
        }
        Some("generate") => {
            action = generate::generate;
            defaults = ("tools/satra-i18n/catalogs", "target/satra-i18n");
        }
        _ => return Err(Error::Usage),
    }

    match paths {
        [] => action(Path::new(defaults.0), Path::new(defaults.1)),
        [input, output] => action(input.as_ref(), output.as_ref()),
        _ => Err(Error::Usage),
    }
}

fn main() -> ExitCode {
    if env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "--version")
    {
        println!("Satra i18n {}", env!("CARGO_PKG_VERSION"));

        return ExitCode::SUCCESS;
    }

    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");

            let mut cause = std::error::Error::source(&error);

            while let Some(error) = cause {
                eprintln!("{error}");
                cause = error.source();
            }

            ExitCode::FAILURE
        }
    }
}
