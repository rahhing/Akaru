use std::{collections::BTreeSet, fmt::Write};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Permissions;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ExtensionTrust {
    Bundled,
    TrustedRepository,
    Unverified,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionDiff {
    pub added_domains: Vec<String>,
    pub removed_domains: Vec<String>,
    pub added_scopes: Vec<String>,
    pub removed_scopes: Vec<String>,
}

impl PermissionDiff {
    pub fn between(previous: &Permissions, requested: &Permissions) -> Self {
        let old_domains = scope_set(&previous.network_domains);
        let new_domains = scope_set(&requested.network_domains);
        let old_scopes = scope_set(&previous.declared);
        let new_scopes = scope_set(&requested.declared);

        Self {
            added_domains: difference(&new_domains, &old_domains),
            removed_domains: difference(&old_domains, &new_domains),
            added_scopes: difference(&new_scopes, &old_scopes),
            removed_scopes: difference(&old_scopes, &new_scopes),
        }
    }

    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

fn scope_set(values: &[String]) -> BTreeSet<String> {
    values
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect()
}

fn difference(left: &BTreeSet<String>, right: &BTreeSet<String>) -> Vec<String> {
    left.difference(right).cloned().collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);

    for byte in Sha256::digest(bytes) {
        write!(&mut hex, "{byte:02x}").expect("writing to a string cannot fail");
    }

    hex
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PayloadIntegrityError {
    #[error("the payload SHA-256 pin is missing or malformed")]
    InvalidPin,
    #[error("the downloaded extension does not match its SHA-256 pin")]
    Mismatch,
}

pub fn valid_payload_pin(expected: &str) -> bool {
    expected.len() == 64 && expected.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn verify_payload(bytes: &[u8], expected: &str) -> Result<(), PayloadIntegrityError> {
    if !valid_payload_pin(expected) {
        return Err(PayloadIntegrityError::InvalidPin);
    }

    if !sha256_hex(bytes).eq_ignore_ascii_case(expected) {
        return Err(PayloadIntegrityError::Mismatch);
    }

    Ok(())
}
