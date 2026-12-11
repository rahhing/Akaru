use serde::{Deserialize, Serialize};

use crate::index::{ConfigEntry, IndexEntry};

pub const AKARU_EXTENSION_API: u32 = 1;

pub fn akaru_id_for_seanime(seanime_id: &str) -> String {
    format!("seanime.{seanime_id}")
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AkaruManifest {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    pub version: String,
    pub kind: String,
    pub api: u32,
    pub runtime: String,
    pub entry: String,
    pub languages: Vec<String>,
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    #[serde(default)]
    pub permissions: PermissionSet,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub config: Vec<ConfigEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat: Option<CompatProvenance>,
    pub integrity: IntegrityPin,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PermissionSet {
    #[serde(default)]
    pub network: NetworkPermission,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct NetworkPermission {
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeanimeProvenanceMode {
    Reference,
    Hosted,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CompatProvenance {
    pub seanime: SeanimeProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SeanimeProvenance {
    pub id: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manifest: String,
    pub payload: String,
    pub mode: SeanimeProvenanceMode,
    pub level: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct IntegrityPin {
    pub sha256: String,
}

impl AkaruManifest {
    pub fn from_index_entry(entry: &IndexEntry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            description: entry.description.clone(),
            icon: entry.icon.clone(),
            version: entry.version.clone(),
            kind: entry.kind.clone(),
            api: AKARU_EXTENSION_API,
            runtime: entry.runtime.clone(),
            entry: "main.js".to_owned(),
            languages: entry.languages.clone(),
            authors: entry.authors.clone(),
            homepage: entry.homepage.clone(),
            permissions: PermissionSet {
                scopes: entry.permissions.declared.clone(),
                network: NetworkPermission {
                    domains: entry.permissions.network_domains.clone(),
                    reason: "Domains named in the upstream source".to_owned(),
                },
            },
            config: entry.config.clone(),
            compat: Some(CompatProvenance {
                seanime: SeanimeProvenance {
                    id: entry.upstream.id.clone(),
                    version: entry.upstream.version.clone(),
                    manifest: entry.upstream.manifest_uri.clone(),
                    payload: entry.upstream.payload_uri.clone(),
                    mode: SeanimeProvenanceMode::Reference,
                    level: entry.compat.level.clone(),
                },
            }),
            integrity: IntegrityPin {
                sha256: entry.upstream.payload_sha256.clone(),
            },
        }
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::{AkaruManifest, IntegrityPin, PermissionSet, akaru_id_for_seanime};

    #[test]
    fn manifests_round_trip_through_toml() {
        let manifest = AkaruManifest {
            id: akaru_id_for_seanime("example"),
            name: "Example".to_owned(),
            description: String::new(),
            icon: String::new(),
            version: "1.0.0".to_owned(),
            kind: "anime-torrent-provider".to_owned(),
            api: 1,
            runtime: "js".to_owned(),
            entry: "main.js".to_owned(),
            languages: vec!["en".to_owned()],
            authors: vec!["someone".to_owned()],
            homepage: String::new(),
            permissions: PermissionSet::default(),
            config: Vec::new(),
            compat: None,
            integrity: IntegrityPin {
                sha256: "00".repeat(32),
            },
        };

        let text = manifest.to_toml().unwrap();

        assert!(text.contains("id = \"seanime.example\""));
        assert_eq!(AkaruManifest::from_toml(&text).unwrap(), manifest);
    }
}
