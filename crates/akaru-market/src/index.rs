use serde::{Deserialize, Deserializer, Serialize};

use crate::manifest::AkaruManifest;

pub const INDEX_FORMAT: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("index is not valid JSON")]
    InvalidJson(#[from] serde_json::Error),
    #[error("index format {found} is not supported; this build reads format {INDEX_FORMAT}")]
    UnsupportedFormat { found: u32 },
    #[error("index lists {id} more than once")]
    DuplicateEntry { id: String },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketIndex {
    pub format: u32,
    pub name: String,
    pub generated_at: String,
    pub generator: String,
    pub seanime_compat_version: String,
    pub entries: Vec<IndexEntry>,
}

impl MarketIndex {
    pub fn parse(bytes: &[u8]) -> Result<Self, IndexError> {
        let index: Self = serde_json::from_slice(bytes)?;

        if index.format != INDEX_FORMAT {
            return Err(IndexError::UnsupportedFormat {
                found: index.format,
            });
        }

        let mut seen = std::collections::BTreeSet::new();

        for entry in &index.entries {
            if !seen.insert(entry.id.as_str()) {
                return Err(IndexError::DuplicateEntry {
                    id: entry.id.clone(),
                });
            }
        }
        Ok(index)
    }

    pub fn to_json(&self) -> Result<String, IndexError> {
        let mut text = serde_json::to_string_pretty(self)?;

        text.push('\n');
        Ok(text)
    }

    pub fn entry(&self, id: &str) -> Option<&IndexEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub runtime: String,
    pub languages: Vec<String>,
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    pub compat: CompatSummary,
    pub permissions: Permissions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub config: Vec<ConfigEntry>,
    pub upstream: UpstreamReference,
    pub upstream_status: UpstreamStatus,
    pub verification: Verification,
}

impl IndexEntry {
    pub fn manifest(&self) -> AkaruManifest {
        AkaruManifest::from_index_entry(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatSummary {
    pub level: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub network_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfigKind {
    Text,
    Switch,
    Select,
    Secret,
    Number,
    Url,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfigOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEntry {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: ConfigKind,
    #[serde(
        default,
        deserialize_with = "config_default",
        skip_serializing_if = "String::is_empty"
    )]
    pub default: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ConfigOption>,
}

fn config_default<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Text(String),
        Boolean(bool),
        Integer(i64),
        Number(f64),
    }

    Ok(match Value::deserialize(deserializer)? {
        Value::Text(value) => value,
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamReference {
    pub ecosystem: String,
    pub id: String,
    pub version: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manifest_uri: String,
    pub payload_uri: String,
    pub payload_sha256: String,
    pub payload_bytes: usize,
    pub source_list: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamStatus {
    pub working: bool,
    pub broken: bool,
    pub deprecated: bool,
    pub stars: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanned_on_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_working_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    pub checked_at: String,
    pub loaded: bool,
    pub settings: bool,
    pub methods: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<LiveCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCheck {
    pub method: String,
    pub query: String,
    pub outcome: LiveOutcome,
    pub results: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<LiveRequest>,
}

impl LiveCheck {
    pub fn passed(&self) -> bool {
        self.outcome == LiveOutcome::Results
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LiveOutcome {
    Results,
    Empty,
    BotChallenge,
    Unreachable,
    HttpError,
    Failed,
    NeedsConfiguration,
}

impl LiveOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Results => "results",
            Self::Empty => "empty",
            Self::BotChallenge => "bot-challenge",
            Self::Unreachable => "unreachable",
            Self::HttpError => "http-error",
            Self::Failed => "failed",
            Self::NeedsConfiguration => "needs-configuration",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRequest {
    pub method: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot_challenge: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{IndexError, MarketIndex};

    #[test]
    fn unknown_formats_and_duplicates_are_rejected() {
        let future = br#"{"format":2,"name":"x","generatedAt":"t","generator":"g","seanimeCompatVersion":"v","entries":[]}"#;

        assert!(matches!(
            MarketIndex::parse(future),
            Err(IndexError::UnsupportedFormat { found: 2 })
        ));

        let empty = br#"{"format":1,"name":"x","generatedAt":"t","generator":"g","seanimeCompatVersion":"v","entries":[]}"#;
        let index = MarketIndex::parse(empty).unwrap();

        assert!(index.entries.is_empty());
        assert!(index.to_json().unwrap().ends_with('\n'));
    }
}
