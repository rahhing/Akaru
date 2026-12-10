use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! string_id {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

macro_rules! numeric_id {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(u32);

        impl $name {
            pub const fn new(value: u32) -> Self {
                Self(value)
            }

            pub const fn get(self) -> u32 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "{}", self.0)
            }
        }
    };
}

string_id!(ProfileId);
string_id!(ServerId);
string_id!(ServerItemId);
string_id!(LibraryId);
string_id!(VersionId);
string_id!(ExtensionId);
string_id!(CustomItemId);
string_id!(LinkDeviceId);
string_id!(ImdbId);
string_id!(LocalFileId);
string_id!(DebridItemRef);
string_id!(TorrentCandidateId);
string_id!(OnlineEpisodeRef);
string_id!(PeerFileRef);
string_id!(SpecialCode);
string_id!(PersonKey);
string_id!(PluginId);
string_id!(PluginPageId);
string_id!(HubId);

numeric_id!(AniListId);
numeric_id!(MalId);
numeric_id!(AniDbId);
numeric_id!(TvdbId);

stable_enum! {
    #[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
    pub enum TmdbKind {
        Movie = "movie",
        Tv = "tv",
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct TmdbKey {
    pub kind: TmdbKind,
    pub id: u32,
}

impl fmt::Display for TmdbKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            TmdbKind::Movie => "movie",
            TmdbKind::Tv => "tv",
        };

        write!(formatter, "{kind}/{}", self.id)
    }
}
