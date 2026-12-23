use std::{fmt, str::FromStr};

use crate::{AniListId, CustomItemId, ExtensionId, ServerId, ServerItemId, TmdbKey};

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum TitleKey {
    AniList(AniListId),
    Tmdb(TmdbKey),
    Server {
        server: ServerId,
        item: ServerItemId,
    },
    Custom {
        source: ExtensionId,
        item: CustomItemId,
    },
}

tagged_serde! {
    TitleKey,
    "anilist" => AniList(id),
    "tmdb" => Tmdb(key),
    "server" => Server { server, item },
    "custom" => Custom { source, item },
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
    pub enum ServerBackend {
        Plex = "plex",
        Jellyfin = "jellyfin",
        Emby = "emby",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind} discriminant {value:?}")]
pub struct UnknownDiscriminant {
    pub kind: &'static str,
    pub value: String,
}

impl ServerBackend {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Plex => "Plex",
            Self::Jellyfin => "Jellyfin",
            Self::Emby => "Emby",
        }
    }

    pub const fn as_str(self) -> &'static str {
        self.tag()
    }
}

impl fmt::Display for ServerBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ServerBackend {
    type Err = UnknownDiscriminant;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|backend| backend.tag() == value)
            .ok_or_else(|| UnknownDiscriminant {
                kind: "server backend",
                value: value.to_owned(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKEND_TAGS: [(ServerBackend, &str); 3] = [
        (ServerBackend::Plex, "plex"),
        (ServerBackend::Jellyfin, "jellyfin"),
        (ServerBackend::Emby, "emby"),
    ];

    #[test]
    fn every_backend_tag_parses_back_and_is_the_stored_text() {
        assert_eq!(BACKEND_TAGS.map(|(backend, _)| backend), ServerBackend::ALL);

        for (backend, tag) in BACKEND_TAGS {
            let stored = postcard::to_allocvec(&backend).unwrap();

            assert_eq!(backend.as_str(), tag);
            assert_eq!(backend.to_string(), tag);
            assert_eq!(tag.parse(), Ok(backend));
            assert_eq!(postcard::from_bytes::<&str>(&stored), Ok(tag));
            assert_eq!(postcard::from_bytes::<ServerBackend>(&stored), Ok(backend));
        }
    }

    #[test]
    fn unknown_backend_is_an_error() {
        let parsed = "kodi".parse::<ServerBackend>();

        assert!(parsed.is_err());
        assert_eq!("plex".parse::<ServerBackend>(), Ok(ServerBackend::Plex));
    }
}
