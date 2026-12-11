use std::path::{Path, PathBuf};

use minisign::{PError, SecretKey};

const PASSWORD_VARIABLE: &str = "AKARU_MARKET_KEY_PASSWORD";

#[derive(Debug, thiserror::Error)]
pub enum SignError {
    #[error("secret key {path} could not be opened")]
    Key {
        path: PathBuf,
        #[source]
        source: PError,
    },
    #[error("{path} could not be read")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} could not be signed")]
    Sign {
        path: PathBuf,
        #[source]
        source: PError,
    },
    #[error("signature {path} could not be written")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn sign_file(target: &Path, key: &Path) -> Result<PathBuf, SignError> {
    let password = std::env::var(PASSWORD_VARIABLE).ok();
    let secret = SecretKey::from_file(key, password).map_err(|source| SignError::Key {
        path: key.to_owned(),
        source,
    })?;
    let content = std::fs::read(target).map_err(|source| SignError::Read {
        path: target.to_owned(),
        source,
    })?;

    let trusted_comment = format!(
        "file:{} generator:akaru-market-translate/{}",
        target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        env!("CARGO_PKG_VERSION")
    );
    let signature = minisign::sign(
        None,
        &secret,
        content.as_slice(),
        Some(&trusted_comment),
        None,
    )
    .map_err(|source| SignError::Sign {
        path: target.to_owned(),
        source,
    })?;

    let mut signature_path = target.as_os_str().to_owned();

    signature_path.push(".minisig");

    let signature_path = PathBuf::from(signature_path);

    std::fs::write(&signature_path, signature.to_string()).map_err(|source| SignError::Write {
        path: signature_path.clone(),
        source,
    })?;
    Ok(signature_path)
}
