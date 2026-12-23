use akaru_servers::{ServerFeature, ServerProfile};
use akaru_types::ServerBackend;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Jellyfin,
    Emby,
}

impl Dialect {
    pub const fn backend(self) -> ServerBackend {
        match self {
            Self::Jellyfin => ServerBackend::Jellyfin,
            Self::Emby => ServerBackend::Emby,
        }
    }

    pub const fn discovery_message(self) -> &'static str {
        match self {
            Self::Jellyfin => "who is JellyfinServer?",
            Self::Emby => "who is EmbyServer?",
        }
    }

    pub const fn https_ports(self) -> &'static [u16] {
        match self {
            Self::Jellyfin => &[8096],
            Self::Emby => &[8920, 8096],
        }
    }

    pub const fn websocket_path(self) -> &'static str {
        match self {
            Self::Jellyfin => "/socket",
            Self::Emby => "/embywebsocket",
        }
    }

    pub const fn socket_token_param(self) -> &'static str {
        match self {
            Self::Jellyfin => "ApiKey",
            Self::Emby => "api_key",
        }
    }

    pub fn detect(public: &Value) -> Option<Self> {
        let product = public["ProductName"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();

        if product.contains("jellyfin") {
            Some(Self::Jellyfin)
        } else if product.contains("emby") || public.get("RemoteAddresses").is_some() {
            Some(Self::Emby)
        } else {
            None
        }
    }

    pub fn profile(self, version: Option<String>) -> ServerProfile {
        use ServerFeature::*;

        let mut profile = ServerProfile::new(self.backend(), version);

        match self {
            Self::Jellyfin => {
                profile.features.extend([
                    GlobalNextUp,
                    NextUpRewatching,
                    RememberedTrackSelections,
                    PlaylistMediaType,
                    RotateDisabledTranscodeCodecs,
                ]);

                if profile.version.is_none() || profile.version_at_least(10, 7) {
                    profile.features.insert(QuickConnect);
                }
                if profile.version.is_none() || profile.version_at_least(10, 9) {
                    profile
                        .features
                        .extend([Trickplay, Lyrics, AggregateFilters]);
                } else {
                    profile.features.insert(ScopedUserRoutes);
                }
                if profile.version.is_none() || profile.version_at_least(10, 10) {
                    profile.features.extend([MediaSegments, Av1Transcode]);
                }
            }
            Self::Emby => {
                profile.features.extend([
                    HideFromResume,
                    ResumeIncludesNextUp,
                    DeviceRegistrationForEvents,
                    RequiredPlaySessionId,
                    ScopedUserRoutes,
                    PeopleThroughItems,
                    MovieScopeThroughMediaType,
                    MetadataNamePairs,
                    MpegTsLiveTv,
                ]);
            }
        }

        profile
    }
}

impl std::str::FromStr for Dialect {
    type Err = akaru_servers::ServerError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.parse::<ServerBackend>() {
            Ok(ServerBackend::Jellyfin) => Ok(Self::Jellyfin),
            Ok(ServerBackend::Emby) => Ok(Self::Emby),
            _ => Err(akaru_servers::ServerError::WrongDialect),
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_servers::ServerFeature;
    use serde_json::json;

    use super::Dialect;

    #[test]
    fn only_known_media_browser_dialects_are_accepted() {
        for dialect in [Dialect::Jellyfin, Dialect::Emby] {
            assert_eq!(
                dialect.backend().as_str().parse::<Dialect>().unwrap(),
                dialect
            );
        }

        assert!("plex".parse::<Dialect>().is_err());
        assert!("unknown".parse::<Dialect>().is_err());
    }

    #[test]
    fn public_product_and_emby_shape_are_used_to_negotiate_the_dialect() {
        assert_eq!(
            Dialect::detect(&json!({"ProductName":"Jellyfin Server"})),
            Some(Dialect::Jellyfin)
        );
        assert_eq!(
            Dialect::detect(&json!({"RemoteAddresses":["https://emby.example.com"]})),
            Some(Dialect::Emby)
        );
        assert_eq!(
            Dialect::detect(&json!({"ProductName":"Emby Server"})),
            Some(Dialect::Emby)
        );
        assert_eq!(Dialect::detect(&json!({"Id":"fixture"})), None);
    }

    #[test]
    fn feature_negotiation_uses_dialect_and_jellyfin_version() {
        let older = Dialect::Jellyfin.profile(Some("10.8.0".to_owned()));
        let current = Dialect::Jellyfin.profile(Some("10.11.0".to_owned()));
        let emby = Dialect::Emby.profile(Some("4.9.5".to_owned()));

        for profile in [&older, &current, &emby] {
            assert!(profile.supports(ServerFeature::WatchMarkOnStop));
            assert!(!profile.supports(ServerFeature::ServerDecidesWatched));
            assert!(!profile.supports(ServerFeature::GlobalContinueWatching));
        }

        assert!(older.supports(ServerFeature::ScopedUserRoutes));
        assert!(!older.supports(ServerFeature::MediaSegments));
        assert!(current.supports(ServerFeature::MediaSegments));
        assert!(!current.supports(ServerFeature::ScopedUserRoutes));
        assert!(emby.supports(ServerFeature::RequiredPlaySessionId));
        assert!(!emby.supports(ServerFeature::QuickConnect));
        assert!(!emby.supports(ServerFeature::Lyrics));
        assert!(!emby.supports(ServerFeature::MediaSegments));
        assert!(!emby.supports(ServerFeature::Av1Transcode));
    }
}
