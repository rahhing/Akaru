use minisign_verify::{PublicKey, Signature};

#[derive(Debug, thiserror::Error)]
pub enum SignatureError {
    #[error("trusted key {name} is not a valid minisign public key")]
    InvalidKey {
        name: String,
        #[source]
        source: minisign_verify::Error,
    },
    #[error("signature file is malformed")]
    MalformedSignature(#[source] minisign_verify::Error),
    #[error("no trusted key verifies this signature")]
    Untrusted,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct TrustedKey {
    pub name: String,
    pub public_key: String,
}

pub fn verify_signed<'a>(
    content: &[u8],
    signature: &str,
    keys: &'a [TrustedKey],
) -> Result<&'a TrustedKey, SignatureError> {
    let signature = Signature::decode(signature).map_err(SignatureError::MalformedSignature)?;

    for key in keys {
        let public_key = PublicKey::from_base64(&key.public_key).map_err(|source| {
            SignatureError::InvalidKey {
                name: key.name.clone(),
                source,
            }
        })?;
        if public_key.verify(content, &signature, false).is_ok() {
            return Ok(key);
        }
    }
    Err(SignatureError::Untrusted)
}

#[cfg(test)]
mod tests {
    use super::{SignatureError, TrustedKey, verify_signed};

    #[test]
    fn garbage_signatures_are_rejected() {
        let keys = [TrustedKey {
            name: "test".to_owned(),
            public_key: "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3".to_owned(),
        }];

        assert!(matches!(
            verify_signed(b"index", "not a signature", &keys),
            Err(SignatureError::MalformedSignature(_))
        ));
    }
}
