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
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plex => "plex",
            Self::Jellyfin => "jellyfin",
            Self::Emby => "emby",
        }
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
        match value {
            "plex" => Ok(Self::Plex),
            "jellyfin" => Ok(Self::Jellyfin),
            "emby" => Ok(Self::Emby),
            other => Err(UnknownDiscriminant {
                kind: "server backend",
                value: other.to_owned(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_backend_is_an_error() {
        let parsed = "kodi".parse::<ServerBackend>();

        assert!(parsed.is_err());
        assert_eq!("plex".parse::<ServerBackend>(), Ok(ServerBackend::Plex));
    }
}
