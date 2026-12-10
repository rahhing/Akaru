use std::io::Cursor;

use minisign::{KeyAlgorithm, PError, PublicKey, SecretKey, SignatureBox};

use crate::mapping::Dataset;

const MAGIC: &[u8; 8] = b"SATRAIDS";
const MAX_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_SIGNATURE_BYTES: usize = 4096;
pub const FORMAT_VERSION: u16 = 1;

#[derive(Debug, thiserror::Error)]
pub enum DatasetError {
    #[error("dataset must fit in {MAX_PAYLOAD_BYTES} bytes, found {0}")]
    Size(usize),
    #[error("signature must fit in {MAX_SIGNATURE_BYTES} bytes, found {0}")]
    SignatureSize(usize),
    #[error("dataset header is absent")]
    Header,
    #[error("dataset version {0} is unsupported")]
    Version(u16),
    #[error("dataset has trailing bytes")]
    Trailing,
    #[error("dataset signing requires Ed25519")]
    Algorithm,
    #[error("could not encode dataset")]
    Encode(#[source] postcard::Error),
    #[error("could not decode dataset")]
    Decode(#[source] postcard::Error),
    #[error("could not sign dataset")]
    Sign(#[source] PError),
    #[error("invalid minisign signature file")]
    Signature(#[source] PError),
    #[error("dataset signature verification failed")]
    Verify(#[source] PError),
}

pub struct SignedDataset {
    pub payload: Vec<u8>,
    pub signature: Vec<u8>,
}

pub fn sign(dataset: &Dataset, key: &SecretKey) -> Result<SignedDataset, DatasetError> {
    if key.algorithm() != KeyAlgorithm::Ed25519 {
        return Err(DatasetError::Algorithm);
    }

    let encoded = postcard::to_allocvec(dataset).map_err(DatasetError::Encode)?;
    let mut payload = Vec::with_capacity(MAGIC.len() + 2 + encoded.len());

    payload.extend_from_slice(MAGIC);
    payload.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    payload.extend(encoded);

    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(DatasetError::Size(payload.len()));
    }

    let signature = minisign::sign(
        None,
        key,
        payload.as_slice(),
        Some("Satra ID mapping dataset v1"),
        Some("signature from Satra"),
    )
    .map_err(DatasetError::Sign)?;

    Ok(SignedDataset {
        payload,
        signature: signature.to_bytes(),
    })
}

pub fn open_signed(
    payload: &[u8],
    signature: &str,
    key: &PublicKey,
) -> Result<Dataset, DatasetError> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(DatasetError::Size(payload.len()));
    }
    if signature.len() > MAX_SIGNATURE_BYTES {
        return Err(DatasetError::SignatureSize(signature.len()));
    }
    if key.algorithm() != KeyAlgorithm::Ed25519 {
        return Err(DatasetError::Algorithm);
    }

    let signature = SignatureBox::from_string(signature).map_err(DatasetError::Signature)?;

    minisign::verify(key, &signature, Cursor::new(payload), true, false, false)
        .map_err(DatasetError::Verify)?;

    let encoded = payload.strip_prefix(MAGIC).ok_or(DatasetError::Header)?;
    let (version, encoded) = encoded
        .split_first_chunk::<2>()
        .ok_or(DatasetError::Header)?;
    let version = u16::from_le_bytes(*version);

    if version != FORMAT_VERSION {
        return Err(DatasetError::Version(version));
    }

    let (dataset, rest) = postcard::take_from_bytes(encoded).map_err(DatasetError::Decode)?;

    if !rest.is_empty() {
        return Err(DatasetError::Trailing);
    }

    Ok(dataset)
}
