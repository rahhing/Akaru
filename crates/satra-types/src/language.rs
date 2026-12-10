use std::{fmt, str::FromStr};

use language_tags::LanguageTag;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct LanguageCode(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid language tag {tag:?}")]
pub struct InvalidLanguageCode {
    pub tag: String,
}

impl LanguageCode {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for LanguageCode {
    type Err = InvalidLanguageCode;

    fn from_str(tag: &str) -> Result<Self, Self::Err> {
        Self::try_from(tag.to_owned())
    }
}

impl TryFrom<String> for LanguageCode {
    type Error = InvalidLanguageCode;

    fn try_from(tag: String) -> Result<Self, Self::Error> {
        LanguageTag::parse(&tag)
            .map(|language| Self(language.into_string()))
            .map_err(|_| InvalidLanguageCode { tag })
    }
}

impl From<LanguageCode> for String {
    fn from(value: LanguageCode) -> Self {
        value.0
    }
}

impl fmt::Display for LanguageCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags_keep_specificity_and_validate_decoding() {
        let language = "zh-hant-tw".parse::<LanguageCode>().unwrap();
        let data = postcard::to_allocvec(&language).unwrap();

        assert_eq!(language.as_str(), "zh-Hant-TW");
        assert_eq!(
            postcard::from_bytes::<LanguageCode>(&data).unwrap(),
            language
        );
        assert!(postcard::from_bytes::<LanguageCode>(b"\x05en_US").is_err());
    }
}
