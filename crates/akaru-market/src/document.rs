use serde::Deserialize;

use akaru_ext_seanime::{MarketplaceEntry, MarketplaceError, SeanimeManifest, parse_marketplace};

use crate::{
    index::{IndexError, MarketIndex},
    manifest::AkaruManifest,
};

#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("document is not JSON")]
    NotJson(#[source] serde_json::Error),
    #[error("Akaru index is invalid")]
    Index(#[from] IndexError),
    #[error("Seanime marketplace is invalid")]
    Marketplace(#[from] MarketplaceError),
    #[error("Seanime manifest is invalid")]
    Manifest(#[source] serde_json::Error),
    #[error("Akaru JSON manifest is invalid")]
    AkaruJson(#[source] serde_json::Error),
    #[error("Akaru TOML manifest is invalid")]
    AkaruToml(#[source] toml::de::Error),
    #[error("Akaru marketplace pointer is invalid")]
    Pointer(#[source] serde_json::Error),
    #[error("Akaru marketplace pointer format is not supported")]
    PointerFormat,
    #[error("document is neither a Akaru index, a Seanime marketplace nor a Seanime manifest")]
    Unrecognized,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketplacePointer {
    #[serde(rename = "akaruMarketplacePointer")]
    version: u32,
    pub name: String,
    pub source: String,
}

#[derive(Debug)]
pub enum RepositoryDocument {
    AkaruIndex(MarketIndex),
    MarketplacePointer(MarketplacePointer),
    SeanimeMarketplace {
        entries: Vec<MarketplaceEntry>,
        skipped: usize,
    },
    SeanimeManifest(Box<SeanimeManifest>),
    AkaruManifest(Box<AkaruManifest>),
}

impl RepositoryDocument {
    pub fn detect(bytes: &[u8]) -> Result<Self, DocumentError> {
        let value: serde_json::Value = match serde_json::from_slice(bytes) {
            Ok(value) => value,
            Err(error) => {
                let text = std::str::from_utf8(bytes).map_err(|_| DocumentError::NotJson(error))?;
                let manifest = AkaruManifest::from_toml(text).map_err(DocumentError::AkaruToml)?;

                return Ok(Self::AkaruManifest(Box::new(manifest)));
            }
        };

        match &value {
            serde_json::Value::Array(_) => {
                let text = std::str::from_utf8(bytes).map_err(|_| DocumentError::Unrecognized)?;
                let (entries, skipped) = parse_marketplace(text)?;
                Ok(Self::SeanimeMarketplace { entries, skipped })
            }
            serde_json::Value::Object(map) if map.contains_key("akaruMarketplacePointer") => {
                let pointer: MarketplacePointer =
                    serde_json::from_value(value).map_err(DocumentError::Pointer)?;
                if pointer.version != 1
                    || pointer.name.trim().is_empty()
                    || pointer.name.chars().count() > 80
                    || pointer.name.chars().any(char::is_control)
                {
                    return Err(DocumentError::PointerFormat);
                }
                Ok(Self::MarketplacePointer(pointer))
            }
            serde_json::Value::Object(map) if map.contains_key("id") && map.contains_key("api") => {
                let manifest = serde_json::from_value(value).map_err(DocumentError::AkaruJson)?;

                Ok(Self::AkaruManifest(Box::new(manifest)))
            }
            serde_json::Value::Object(map)
                if map.contains_key("format") && map.contains_key("entries") =>
            {
                Ok(Self::AkaruIndex(MarketIndex::parse(bytes)?))
            }
            serde_json::Value::Object(map)
                if map.contains_key("id") && map.contains_key("type") =>
            {
                let manifest = serde_json::from_value(value).map_err(DocumentError::Manifest)?;
                Ok(Self::SeanimeManifest(Box::new(manifest)))
            }
            _ => Err(DocumentError::Unrecognized),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DocumentError, RepositoryDocument};

    #[test]
    fn documents_are_told_apart() {
        let array = br#"[{"id":"a","name":"A","version":"1.0.0","type":"anime-torrent-provider","language":"javascript","payload":"class Provider {}"}]"#;
        let manifest = br#"{"id":"a","name":"A","version":"1.0.0","type":"manga-provider","language":"typescript","payloadURI":"https://example.org/a.ts"}"#;
        let index = br#"{"format":1,"name":"x","generatedAt":"t","generator":"g","seanimeCompatVersion":"v","entries":[]}"#;

        assert!(matches!(
            RepositoryDocument::detect(array).unwrap(),
            RepositoryDocument::SeanimeMarketplace { ref entries, skipped: 0 } if entries.len() == 1
        ));
        assert!(matches!(
            RepositoryDocument::detect(manifest).unwrap(),
            RepositoryDocument::SeanimeManifest(_)
        ));
        assert!(matches!(
            RepositoryDocument::detect(index).unwrap(),
            RepositoryDocument::AkaruIndex(_)
        ));
        assert!(matches!(
            RepositoryDocument::detect(b"42"),
            Err(DocumentError::Unrecognized)
        ));
    }
}
