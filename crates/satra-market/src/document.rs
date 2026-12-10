use satra_ext_seanime::{MarketplaceEntry, MarketplaceError, SeanimeManifest, parse_marketplace};

use crate::index::{IndexError, MarketIndex};

#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("document is not JSON")]
    NotJson(#[source] serde_json::Error),
    #[error("Satra index is invalid")]
    Index(#[from] IndexError),
    #[error("Seanime marketplace is invalid")]
    Marketplace(#[from] MarketplaceError),
    #[error("Seanime manifest is invalid")]
    Manifest(#[source] serde_json::Error),
    #[error("document is neither a Satra index, a Seanime marketplace nor a Seanime manifest")]
    Unrecognized,
}

#[derive(Debug)]
pub enum RepositoryDocument {
    SatraIndex(MarketIndex),
    SeanimeMarketplace {
        entries: Vec<MarketplaceEntry>,
        skipped: usize,
    },
    SeanimeManifest(Box<SeanimeManifest>),
}

impl RepositoryDocument {
    pub fn detect(bytes: &[u8]) -> Result<Self, DocumentError> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(DocumentError::NotJson)?;

        match &value {
            serde_json::Value::Array(_) => {
                let text = std::str::from_utf8(bytes).map_err(|_| DocumentError::Unrecognized)?;
                let (entries, skipped) = parse_marketplace(text)?;
                Ok(Self::SeanimeMarketplace { entries, skipped })
            }
            serde_json::Value::Object(map)
                if map.contains_key("format") && map.contains_key("entries") =>
            {
                Ok(Self::SatraIndex(MarketIndex::parse(bytes)?))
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
            RepositoryDocument::SatraIndex(_)
        ));
        assert!(matches!(
            RepositoryDocument::detect(b"42"),
            Err(DocumentError::Unrecognized)
        ));
    }
}
