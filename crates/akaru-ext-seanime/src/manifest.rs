use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum ExtensionKind {
    #[serde(rename = "anime-torrent-provider")]
    AnimeTorrentProvider,
    #[serde(rename = "onlinestream-provider")]
    OnlinestreamProvider,
    #[serde(rename = "manga-provider")]
    MangaProvider,
    #[serde(rename = "novel-provider")]
    NovelProvider,
    #[serde(rename = "custom-source")]
    CustomSource,
    #[serde(rename = "plugin")]
    Plugin,
    #[serde(rename = "unknown")]
    Unknown,
}

impl ExtensionKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anime-torrent-provider" => Self::AnimeTorrentProvider,
            "onlinestream-provider" => Self::OnlinestreamProvider,
            "manga-provider" => Self::MangaProvider,
            "novel-provider" => Self::NovelProvider,
            "custom-source" => Self::CustomSource,
            "plugin" => Self::Plugin,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AnimeTorrentProvider => "anime-torrent-provider",
            Self::OnlinestreamProvider => "onlinestream-provider",
            Self::MangaProvider => "manga-provider",
            Self::NovelProvider => "novel-provider",
            Self::CustomSource => "custom-source",
            Self::Plugin => "plugin",
            Self::Unknown => "unknown",
        }
    }

    pub fn akaru_kind(self) -> &'static str {
        match self {
            Self::CustomSource => "catalog-source",
            other => other.as_str(),
        }
    }

    pub fn is_provider(self) -> bool {
        matches!(
            self,
            Self::AnimeTorrentProvider
                | Self::OnlinestreamProvider
                | Self::MangaProvider
                | Self::NovelProvider
                | Self::CustomSource
        )
    }

    pub fn essential_methods(self) -> &'static [&'static str] {
        match self {
            Self::AnimeTorrentProvider => &["search", "getSettings"],
            other => other.required_methods(),
        }
    }

    pub fn required_methods(self) -> &'static [&'static str] {
        match self {
            Self::AnimeTorrentProvider => &[
                "search",
                "smartSearch",
                "getTorrentInfoHash",
                "getTorrentMagnetLink",
                "getLatest",
                "getSettings",
            ],
            Self::OnlinestreamProvider => {
                &["search", "findEpisodes", "findEpisodeServer", "getSettings"]
            }
            Self::MangaProvider => &["search", "findChapters", "findChapterPages", "getSettings"],
            Self::NovelProvider => &["search", "findNovel", "findChapters", "findChapterContent"],
            Self::CustomSource => &["getSettings"],
            Self::Plugin | Self::Unknown => &[],
        }
    }
}

impl<'de> Deserialize<'de> for ExtensionKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse(&raw))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Language {
    #[serde(rename = "javascript")]
    JavaScript,
    #[serde(rename = "typescript")]
    TypeScript,
    #[serde(rename = "go")]
    Go,
    #[serde(rename = "unknown")]
    Unknown,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Go => "go",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "javascript" | "js" => Self::JavaScript,
            "typescript" | "ts" => Self::TypeScript,
            "go" => Self::Go,
            _ => Self::Unknown,
        }
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse(&raw))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ConfigFieldKind {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "switch")]
    Switch,
    #[serde(rename = "select")]
    Select,
    #[serde(rename = "unknown")]
    Unknown,
}

impl<'de> Deserialize<'de> for ConfigFieldKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.trim().to_ascii_lowercase().as_str() {
            "text" => Self::Text,
            "switch" => Self::Switch,
            "select" => Self::Select,
            _ => Self::Unknown,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SelectOption {
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub value: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfigField {
    #[serde(rename = "type")]
    pub kind: ConfigFieldKind,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub name: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub label: String,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub options: Vec<SelectOption>,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub default: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserConfig {
    #[serde(default, deserialize_with = "crate::lenient::i64")]
    pub version: i64,
    #[serde(default)]
    pub requires_config: bool,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub fields: Vec<ConfigField>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NovelKind {
    LightNovel,
    #[default]
    WebNovel,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeanimeManifest {
    #[serde(deserialize_with = "crate::lenient::string")]
    pub id: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub name: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub version: String,
    #[serde(
        default,
        rename = "manifestURI",
        deserialize_with = "crate::lenient::string"
    )]
    pub manifest_uri: String,
    #[serde(default = "unknown_language")]
    pub language: Language,
    #[serde(rename = "type", default = "unknown_kind")]
    pub kind: ExtensionKind,
    #[serde(default)]
    pub novel_kind: NovelKind,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub description: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub author: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub icon: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub website: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub lang: String,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub notes: String,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub user_config: Option<UserConfig>,
    #[serde(default, deserialize_with = "crate::lenient::string")]
    pub payload: String,
    #[serde(
        default,
        rename = "payloadURI",
        deserialize_with = "crate::lenient::string"
    )]
    pub payload_uri: String,
    #[serde(default)]
    pub plugin: Option<serde_json::Value>,
    #[serde(default)]
    pub semver_constraint: Option<String>,
}

fn unknown_language() -> Language {
    Language::Unknown
}

fn unknown_kind() -> ExtensionKind {
    ExtensionKind::Unknown
}

impl SeanimeManifest {
    pub fn language_tag(&self) -> String {
        self.lang.trim().to_ascii_lowercase()
    }

    pub fn default_preferences(&self) -> Vec<(String, String)> {
        self.user_config
            .iter()
            .flat_map(|config| config.fields.iter())
            .filter(|field| !field.default.is_empty())
            .map(|field| (field.name.clone(), field.default.clone()))
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityStatus {
    #[serde(default)]
    pub working_tag: bool,
    #[serde(default)]
    pub broken_tag: bool,
    #[serde(default)]
    pub deprecated_tag: bool,
    #[serde(default, deserialize_with = "crate::lenient::opt_string")]
    pub scanned_on_version: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::opt_string")]
    pub last_working_version: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::i64")]
    pub stars: i64,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "crate::lenient::opt_string")]
    pub permalink: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::opt_string")]
    pub added_at: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::opt_string")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub official: bool,
    #[serde(default)]
    pub flags: Option<serde_json::Value>,
    #[serde(default)]
    pub flagged_by: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MarketplaceEntry {
    pub manifest: SeanimeManifest,
    pub community: CommunityStatus,
}

#[derive(Debug, thiserror::Error)]
pub enum MarketplaceError {
    #[error("marketplace document is not valid JSON: {0}")]
    InvalidJson(serde_json::Error),
    #[error("marketplace document is not a JSON array")]
    NotAnArray,
}

pub fn parse_marketplace(
    document: &str,
) -> Result<(Vec<MarketplaceEntry>, usize), MarketplaceError> {
    let value: serde_json::Value =
        serde_json::from_str(document).map_err(MarketplaceError::InvalidJson)?;
    let serde_json::Value::Array(items) = value else {
        return Err(MarketplaceError::NotAnArray);
    };

    let mut entries = Vec::with_capacity(items.len());
    let mut skipped = 0;

    for item in items {
        let manifest = serde_json::from_value::<SeanimeManifest>(item.clone());
        let community = serde_json::from_value::<CommunityStatus>(item).unwrap_or_default();
        match manifest {
            Ok(manifest) if !manifest.id.trim().is_empty() => {
                entries.push(MarketplaceEntry {
                    manifest,
                    community,
                });
            }
            _ => skipped += 1,
        }
    }
    Ok((entries, skipped))
}

#[cfg(test)]
mod tests {
    use super::{ExtensionKind, Language, parse_marketplace};

    #[test]
    fn parses_lenient_marketplace_entries() {
        let document = r#"[
            {"id": "demo", "name": "Demo", "version": "1.2.0", "type": "onlinestream-provider",
             "language": "TypeScript", "lang": "EN", "payloadURI": "", "manifestURI": "https://example.org/m.json",
             "workingTag": true, "stars": 4, "userConfig": {"version": 1, "fields": [
                {"type": "select", "name": "server", "label": "Server", "default": "a",
                 "options": [{"value": "a", "label": "A"}]}]}},
            {"name": "no id"},
            {"id": "plugin-x", "type": "plugin", "language": "javascript", "permissions": null}
        ]"#;

        let (entries, skipped) = parse_marketplace(document).expect("parses");

        assert_eq!(entries.len(), 2);
        assert_eq!(skipped, 1);
        assert_eq!(
            entries[0].manifest.kind,
            ExtensionKind::OnlinestreamProvider
        );
        assert_eq!(entries[0].manifest.language, Language::TypeScript);
        assert_eq!(entries[0].manifest.language_tag(), "en");
        assert!(entries[0].community.working_tag);
        assert_eq!(
            entries[0].manifest.default_preferences(),
            vec![("server".to_owned(), "a".to_owned())]
        );
        assert_eq!(entries[1].manifest.kind, ExtensionKind::Plugin);
        assert!(entries[1].manifest.permissions.is_empty());
    }
}
