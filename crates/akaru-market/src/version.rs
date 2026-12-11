use std::cmp::Ordering;

use semver::Version;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VersionError {
    #[error("version {raw:?} is empty")]
    Empty { raw: String },
    #[error("version {raw:?} is not a semantic version")]
    NotSemantic { raw: String },
}

#[derive(Clone, Debug)]
pub struct ExtensionVersion {
    raw: String,
    parsed: Version,
}

impl ExtensionVersion {
    pub fn parse(raw: &str) -> Result<Self, VersionError> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);

        if trimmed.is_empty() {
            return Err(VersionError::Empty {
                raw: raw.to_owned(),
            });
        }

        let parsed = Version::parse(trimmed)
            .or_else(|_| Version::parse(&pad_to_three_parts(trimmed)))
            .map_err(|_| VersionError::NotSemantic {
                raw: raw.to_owned(),
            })?;
        Ok(Self {
            raw: raw.to_owned(),
            parsed,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    pub fn semver(&self) -> &Version {
        &self.parsed
    }
}

impl PartialOrd for ExtensionVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for ExtensionVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for ExtensionVersion {}

impl Ord for ExtensionVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parsed.cmp_precedence(&other.parsed)
    }
}

fn pad_to_three_parts(text: &str) -> String {
    let (core, suffix) = match text.find(['-', '+']) {
        Some(at) => text.split_at(at),
        None => (text, ""),
    };
    let mut parts: Vec<&str> = core.split('.').collect();

    while parts.len() < 3 {
        parts.push("0");
    }
    format!("{}{suffix}", parts.join("."))
}

pub fn is_upgrade(installed: &str, offered: &str) -> Result<bool, VersionError> {
    Ok(ExtensionVersion::parse(offered)? > ExtensionVersion::parse(installed)?)
}

#[cfg(test)]
mod tests {
    use super::{ExtensionVersion, VersionError, is_upgrade};

    #[test]
    fn short_and_prefixed_versions_are_padded() {
        assert_eq!(
            ExtensionVersion::parse("1.2").unwrap().semver().to_string(),
            "1.2.0"
        );
        assert_eq!(
            ExtensionVersion::parse("v3").unwrap().semver().to_string(),
            "3.0.0"
        );
        assert_eq!(
            ExtensionVersion::parse("2.1-beta")
                .unwrap()
                .semver()
                .to_string(),
            "2.1.0-beta"
        );
    }

    #[test]
    fn upgrades_only_move_forward() {
        assert!(is_upgrade("1.0.0", "1.0.1").unwrap());
        assert!(!is_upgrade("1.10.0", "1.9.9").unwrap());
        assert!(!is_upgrade("1.0", "1.0.0").unwrap());
        assert!(!is_upgrade("1.0.0+build.1", "1.0.0+build.2").unwrap());
        assert_eq!(
            is_upgrade("1.0.0", ""),
            Err(VersionError::Empty { raw: String::new() })
        );
    }
}
