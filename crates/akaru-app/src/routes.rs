use std::collections::BTreeMap;

use akaru_core::Profile;
use akaru_link::InviteText;
use akaru_types::{
    AniListId, ImdbId, LibraryId, PersonKey, PluginId, PluginPageId, ServerId, ServerItemId,
    TitleKey, TitleKind,
};
use percent_encoding::{
    AsciiSet, CONTROLS, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode,
};
use url::Url;

macro_rules! route_tab {
    ($name:ident { $default:ident $(, $tab:ident)* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            #[default]
            $default,
            $($tab),*
        }
    };
}

route_tab!(LibraryTab {
    Library,
    Collections,
    Playlists,
    Folders
});
route_tab!(LiveTvTab {
    Guide,
    Channels,
    Recordings,
    Rules
});
route_tab!(MyListsTab {
    Anime,
    Manga,
    Stats,
    MoviesAndTv
});
route_tab!(DiscoverTab {
    Anime,
    Schedule,
    Manga,
    MoviesAndTv
});
#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub enum TitleTab {
    #[default]
    Library,
    Torrent,
    Debrid,
    Online,
    Plugin {
        plugin: PluginId,
        page: PluginPageId,
    },
}

route_tab!(MatchInboxTab {
    ToReview,
    ScanSummaries,
    Ignored,
    Hidden
});
route_tab!(AutoDownloaderTab {
    Rules,
    Profiles,
    Queue,
    Settings
});
impl AutoDownloaderTab {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "rules" => Some(Self::Rules),
            "profiles" => Some(Self::Profiles),
            "queue" => Some(Self::Queue),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Rules => "rules",
            Self::Profiles => "profiles",
            Self::Queue => "queue",
            Self::Settings => "settings",
        }
    }
}

route_tab!(DownloadsTab {
    Queue,
    Saved,
    Rules
});
route_tab!(ExtensionsTab {
    Installed,
    Marketplace
});
route_tab!(SettingsTab {
    App,
    Interface,
    ProfilesAndAccounts,
    MediaServers,
    LocalLibrary,
    Playback,
    Player,
    ExternalPlayers,
    TorrentProvider,
    TorrentClient,
    TorrentStreaming,
    OnlineStreaming,
    Manga,
    DownloadsAndOffline,
    LiveTv,
    AkaruLink,
    RemoteControl,
    Discord,
    Requests,
    LogsAndCache,
    Appearance,
    KeyboardShortcuts,
    ExportAndImport,
    About,
    AutoDownloader,
    Home,
    MediaSources,
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchOrder {
    #[default]
    Relevant,
    Score,
    Popular,
    Trending,
    Newest,
    Title,
}

pub use akaru_anilist::{
    MediaFormat as SearchMediaFormat, MediaSeason as SearchMediaSeason,
    MediaStatus as SearchMediaStatus,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub query: String,
    pub genres: Vec<String>,
    pub kinds: Vec<TitleKind>,
    pub year: Option<u16>,
    pub order: SearchOrder,
    pub format: Option<SearchMediaFormat>,
    pub season: Option<SearchMediaSeason>,
    pub release: Option<SearchMediaStatus>,
    pub tag: Option<String>,
    pub minimum_score: Option<u8>,
    pub include_adult: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Libraries,
    Library {
        server: ServerId,
        library: LibraryId,
        tab: LibraryTab,
    },
    LiveTv {
        tab: LiveTvTab,
    },
    Album {
        server: ServerId,
        item: ServerItemId,
    },
    Artist {
        server: ServerId,
        item: ServerItemId,
    },
    Schedule,
    Manga,
    Novels,
    MyLists {
        tab: MyListsTab,
    },
    Discover {
        tab: DiscoverTab,
    },
    Search {
        filters: SearchFilters,
    },
    Title {
        key: TitleKey,
        tab: TitleTab,
    },
    MangaTitle {
        id: AniListId,
    },
    Person {
        key: PersonKey,
    },
    Torrents,
    Debrid,
    MatchInbox {
        tab: MatchInboxTab,
    },
    AutoDownloader {
        tab: AutoDownloaderTab,
    },
    Downloads {
        tab: DownloadsTab,
    },
    Extensions {
        tab: ExtensionsTab,
    },
    PluginPage {
        plugin: PluginId,
        page: PluginPageId,
    },
    Settings {
        tab: SettingsTab,
    },
    Open {
        profile: Option<String>,
    },
    Play {
        link: PlayLink,
    },
    Tune {
        link: LiveLink,
    },
    Invite {
        invite: InviteText,
    },
    ExternalPlayerReturn {
        uri: String,
    },
}

impl From<DeepLink> for Route {
    fn from(link: DeepLink) -> Self {
        match link {
            DeepLink::Open { profile } => Self::Open { profile },
            DeepLink::Play(link) => Self::Play { link },
            DeepLink::Live(link) => Self::Tune { link },
            DeepLink::AutoDownloader { tab } => Self::AutoDownloader { tab },
            DeepLink::Downloads => Self::Downloads {
                tab: DownloadsTab::Queue,
            },
            DeepLink::Invite(invite) => Self::Invite { invite },
            DeepLink::ExternalPlayerReturn { uri } => Self::ExternalPlayerReturn { uri },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepLink {
    Open { profile: Option<String> },
    Play(PlayLink),
    Live(LiveLink),
    AutoDownloader { tab: AutoDownloaderTab },
    Downloads,
    Invite(InviteText),
    ExternalPlayerReturn { uri: String },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RouteError {
    #[error("this link is too long")]
    TooLong,
    #[error("this link doesn’t work")]
    InvalidUrl(#[from] url::ParseError),
    #[error("this link leads to a page that doesn’t exist")]
    AutoDownloaderTab,
    #[error("this isn’t an Akaru link")]
    Scheme,
    #[error("this link leads to a page that doesn’t exist")]
    Host,
    #[error("this link doesn’t work")]
    QueryEncoding(#[source] std::str::Utf8Error),
    #[error("this link doesn’t work")]
    PlayMode,
    #[error("this link doesn’t work")]
    ContentId,
    #[error("this link is incomplete")]
    IncompleteServerItem,
    #[error("this link is incomplete")]
    CatalogKind,
    #[error("this link is incomplete")]
    MissingCatalogId,
    #[error("this link doesn’t lead to a title")]
    TmdbId,
    #[error("this link doesn’t lead to a title")]
    TvdbId,
    #[error("this link doesn’t lead to a title")]
    ImdbId,
    #[error("this link doesn’t lead to a title")]
    PlexHash,
    #[error("this link doesn’t lead to a channel")]
    MissingChannel,
    #[error("this link doesn’t work")]
    LiveStart,
    #[error("this invite doesn’t work. Create a new one")]
    Invite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    #[default]
    Next,
    Shuffle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayLink {
    pub target: PlayTarget,
    pub mode: PlayMode,
    pub profile: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayTarget {
    Item {
        server: ServerId,
        item: ServerItemId,
    },
    Catalog(CatalogPlayTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Movie,
    Show,
}

impl CatalogKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "show",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogPlayTarget {
    pub kind: CatalogKind,
    pub tmdb: Option<i64>,
    pub tvdb: Option<i64>,
    pub imdb: Option<ImdbId>,
    pub plex_hash: Option<String>,
}

impl CatalogPlayTarget {
    pub fn plex_guid(&self) -> Option<String> {
        self.plex_hash
            .as_ref()
            .map(|hash| format!("plex://{}/{hash}", self.kind.as_str()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveStartPosition {
    #[default]
    Ask,
    Beginning,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveLink {
    pub channel: String,
    pub server: Option<ServerId>,
    pub start: LiveStartPosition,
    pub profile: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveChannel {
    pub key: String,
    pub identifier: Option<String>,
    pub number: Option<String>,
    pub call_sign: Option<String>,
}

impl LiveLink {
    pub fn select_channel<'a>(&self, channels: &'a [LiveChannel]) -> Option<&'a LiveChannel> {
        let wanted = self.channel.to_lowercase();
        let wanted = wanted.as_str();

        first_unambiguous([
            one_match(channels, |channel| channel.key == self.channel),
            one_match(channels, |channel| {
                channel.identifier.as_deref() == Some(&self.channel)
            }),
            one_match(channels, |channel| {
                channel.number.as_deref() == Some(&self.channel)
            }),
            one_match(channels, |channel| {
                channel
                    .call_sign
                    .as_ref()
                    .is_some_and(|sign| sign.to_lowercase() == wanted)
            }),
        ])
    }
}

pub fn resolve_link_profile<'a>(profiles: &'a [Profile], reference: &str) -> Option<&'a Profile> {
    if let Some(profile) = profiles
        .iter()
        .find(|profile| profile.id.as_str() == reference)
    {
        return Some(profile);
    }

    let wanted = reference.trim().to_lowercase();

    first_unambiguous([
        one_match(profiles, |profile| {
            profile
                .plex_home_user_uuid
                .as_ref()
                .is_some_and(|id| id.to_lowercase() == wanted)
        }),
        one_match(profiles, |profile| {
            profile.display_name.trim().to_lowercase() == wanted
        }),
    ])
}

pub fn link_profile_ref(profile: &Profile) -> &str {
    profile
        .plex_home_user_uuid
        .as_deref()
        .unwrap_or_else(|| profile.id.as_str())
}

fn one_match<T>(items: &[T], predicate: impl FnMut(&&T) -> bool) -> Result<Option<&T>, ()> {
    let mut matched = items.iter().filter(predicate);

    let first = matched.next();

    if matched.next().is_some() {
        return Err(());
    }

    Ok(first)
}

fn first_unambiguous<'a, T: 'a, const N: usize>(
    matches: [Result<Option<&'a T>, ()>; N],
) -> Option<&'a T> {
    for matched in matches {
        match matched {
            Ok(Some(item)) => return Some(item),
            Ok(None) => {}
            Err(()) => return None,
        }
    }

    None
}

impl DeepLink {
    pub const MAX_LENGTH: usize = 8192;

    pub fn parse(input: &str) -> Result<Self, RouteError> {
        if input.len() > Self::MAX_LENGTH {
            return Err(RouteError::TooLong);
        }

        let input = trim_uri_component(input);
        let url = parse_url(input)?;

        if url.scheme() != "akaru" {
            return Err(RouteError::Scheme);
        }

        let params = Params::parse(url.query().unwrap_or_default())?;
        let profile = params.get("profile").map(str::to_owned);

        let host = percent_decode_str(url.host_str().unwrap_or_default()).decode_utf8_lossy();

        match host.to_ascii_lowercase().as_str() {
            "open" => Ok(Self::Open { profile }),
            "play" => Ok(Self::Play(PlayLink {
                target: parse_target(&params)?,
                mode: match params.lower("mode").as_deref() {
                    None | Some("next") => PlayMode::Next,
                    Some("shuffle") => PlayMode::Shuffle,
                    _ => return Err(RouteError::PlayMode),
                },
                profile,
            })),
            "live" => Ok(Self::Live(LiveLink {
                channel: params
                    .get("channel")
                    .ok_or(RouteError::MissingChannel)?
                    .to_owned(),
                server: params.get("server").map(ServerId::new),
                start: match params.lower("start").as_deref() {
                    None => LiveStartPosition::Ask,
                    Some("beginning" | "start") => LiveStartPosition::Beginning,
                    Some("live" | "now") => LiveStartPosition::Live,
                    _ => return Err(RouteError::LiveStart),
                },
                profile,
            })),
            "auto-downloader" => Ok(Self::AutoDownloader {
                tab: match params.get("tab") {
                    None => AutoDownloaderTab::default(),
                    Some(tab) => {
                        AutoDownloaderTab::parse(tab).ok_or(RouteError::AutoDownloaderTab)?
                    }
                },
            }),
            "downloads" => Ok(Self::Downloads),
            "link" => params
                .get("invite")
                .and_then(|invite| InviteText::parse(invite).ok())
                .map(Self::Invite)
                .ok_or(RouteError::Invite),
            "external-player" => Ok(Self::ExternalPlayerReturn {
                uri: input.to_owned(),
            }),
            _ => Err(RouteError::Host),
        }
    }

    pub fn profile(&self) -> Option<&str> {
        match self {
            Self::Open { profile } => profile.as_deref(),
            Self::Play(link) => link.profile.as_deref(),
            Self::Live(link) => link.profile.as_deref(),
            Self::AutoDownloader { .. }
            | Self::Downloads
            | Self::Invite(_)
            | Self::ExternalPlayerReturn { .. } => None,
        }
    }

    pub fn to_uri(&self) -> String {
        match self {
            Self::Open { profile } => build_uri("open", [], profile.as_deref()),
            Self::Play(link) => {
                let mut fields = match &link.target {
                    PlayTarget::Item { server, item } => vec![
                        ("server", server.as_str().to_owned()),
                        ("id", item.as_str().to_owned()),
                    ],
                    PlayTarget::Catalog(target) => {
                        let mut fields = vec![("type", target.kind.as_str().to_owned())];

                        fields.extend(
                            [
                                ("tmdb", target.tmdb.map(|value| value.to_string())),
                                ("tvdb", target.tvdb.map(|value| value.to_string())),
                                ("imdb", target.imdb.as_ref().map(ToString::to_string)),
                                ("plex", target.plex_hash.clone()),
                            ]
                            .into_iter()
                            .filter_map(|(key, value)| value.map(|value| (key, value))),
                        );

                        fields
                    }
                };

                if link.mode == PlayMode::Shuffle {
                    fields.push(("mode", "shuffle".into()));
                }

                build_uri("play", fields, link.profile.as_deref())
            }
            Self::Live(link) => {
                let mut fields = vec![("channel", link.channel.clone())];

                if let Some(server) = &link.server {
                    fields.push(("server", server.as_str().to_owned()));
                }

                match link.start {
                    LiveStartPosition::Ask => {}
                    LiveStartPosition::Beginning => fields.push(("start", "beginning".into())),
                    LiveStartPosition::Live => fields.push(("start", "live".into())),
                }

                build_uri("live", fields, link.profile.as_deref())
            }
            Self::AutoDownloader { tab } => {
                build_uri("auto-downloader", [("tab", tab.as_str().to_owned())], None)
            }
            Self::Downloads => build_uri("downloads", [], None),
            Self::Invite(invite) => {
                build_uri("link", [("invite", invite.as_str().to_owned())], None)
            }
            Self::ExternalPlayerReturn { uri } => uri.clone(),
        }
    }
}

const QUERY_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn build_uri(
    host: &str,
    fields: impl IntoIterator<Item = (&'static str, String)>,
    profile: Option<&str>,
) -> String {
    let mut uri = format!("akaru://{host}");

    for (index, (key, value)) in fields
        .into_iter()
        .chain(profile.map(|profile| ("profile", profile.to_owned())))
        .enumerate()
    {
        let value = utf8_percent_encode(&value, QUERY_COMPONENT)
            .to_string()
            .replace("%20", "+");

        uri.push(if index == 0 { '?' } else { '&' });
        uri.push_str(key);
        uri.push('=');
        uri.push_str(&value);
    }

    uri
}

fn trim_uri_component(value: &str) -> &str {
    value.trim_matches(|character: char| character.is_whitespace() || character == '\u{feff}')
}

fn parse_url(input: &str) -> Result<Url, RouteError> {
    let path_end = input.find(['?', '#']).unwrap_or(input.len());
    let (path, suffix) = input.split_at(path_end);
    let path = path.replace('\\', "/");
    let Some((scheme, target)) = path.split_once("://") else {
        return Ok(Url::parse(
            &utf8_percent_encode(input, CONTROLS).to_string(),
        )?);
    };
    let authority_end = target.find('/').unwrap_or(target.len());

    let (authority, path) = target.split_at(authority_end);

    if authority.matches('@').count() > 1 {
        return Err(url::ParseError::InvalidDomainCharacter.into());
    }

    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let authority = if !host.starts_with('[')
        && let Some((_, port)) = host.rsplit_once(':')
    {
        if !valid_legacy_port(port) {
            return Err(url::ParseError::InvalidPort.into());
        }

        &authority[..authority.len() - port.len() - 1]
    } else {
        authority
    };
    let normalized = format!("{scheme}://{authority}{path}{suffix}");

    Ok(Url::parse(
        &utf8_percent_encode(&normalized, CONTROLS).to_string(),
    )?)
}

fn valid_legacy_port(port: &str) -> bool {
    let port = trim_uri_component(port);
    let unsigned = port.strip_prefix(['+', '-']).unwrap_or(port);

    port.is_empty()
        || is_digits(unsigned)
        || unsigned
            .strip_prefix("0x")
            .or_else(|| unsigned.strip_prefix("0X"))
            .is_some_and(|hex| u64::from_str_radix(hex, 16).is_ok())
}

fn parse_target(params: &Params) -> Result<PlayTarget, RouteError> {
    if let Some(content_id) = params.get("content_id") {
        let (server, item) = content_id
            .strip_prefix("akaru_")
            .and_then(|id| id.split_once('_'))
            .filter(|(server, _)| !server.trim().is_empty())
            .ok_or(RouteError::ContentId)?;

        return Ok(PlayTarget::Item {
            server: ServerId::new(server),
            item: ServerItemId::new(item),
        });
    }

    match (params.get("server"), params.get("id")) {
        (Some(server), Some(item)) => {
            return Ok(PlayTarget::Item {
                server: ServerId::new(server),
                item: ServerItemId::new(item),
            });
        }
        (None, None) => {}
        _ => return Err(RouteError::IncompleteServerItem),
    }

    let kind = match params.lower("type").as_deref() {
        Some("movie") => CatalogKind::Movie,
        Some("show") => CatalogKind::Show,
        _ => return Err(RouteError::CatalogKind),
    };

    let tmdb = parse_catalog_number(params.get("tmdb")).map_err(|()| RouteError::TmdbId)?;
    let tvdb = parse_catalog_number(params.get("tvdb")).map_err(|()| RouteError::TvdbId)?;
    let imdb = params
        .lower("imdb")
        .map(|value| {
            if value.strip_prefix("tt").is_some_and(is_digits) {
                Ok(ImdbId::new(value))
            } else {
                Err(RouteError::ImdbId)
            }
        })
        .transpose()?;
    let plex_hash = params.get("plex");

    if plex_hash.is_some_and(|hash| !hash.bytes().all(|byte| byte.is_ascii_alphanumeric())) {
        return Err(RouteError::PlexHash);
    }

    if tmdb.is_none() && tvdb.is_none() && imdb.is_none() && plex_hash.is_none() {
        return Err(RouteError::MissingCatalogId);
    }

    Ok(PlayTarget::Catalog(CatalogPlayTarget {
        kind,
        tmdb,
        tvdb,
        imdb,
        plex_hash: plex_hash.map(str::to_owned),
    }))
}

fn parse_catalog_number(input: Option<&str>) -> Result<Option<i64>, ()> {
    input
        .map(|id| {
            if is_digits(id) {
                id.parse().map_err(|_| ())
            } else {
                Err(())
            }
        })
        .transpose()
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

struct Params(BTreeMap<String, String>);

impl Params {
    fn parse(query: &str) -> Result<Self, RouteError> {
        let mut params = BTreeMap::new();

        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));

            if !name.is_empty() {
                params.insert(Self::decode(name)?, Self::decode(value)?);
            }
        }

        Ok(Self(params))
    }

    fn decode(value: &str) -> Result<String, RouteError> {
        percent_decode_str(&value.replace('+', " "))
            .decode_utf8()
            .map(|decoded| decoded.into_owned())
            .map_err(RouteError::QueryEncoding)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(|value| trim_uri_component(value))
            .filter(|value| !value.is_empty())
    }

    fn lower(&self, name: &str) -> Option<String> {
        self.get(name).map(str::to_ascii_lowercase)
    }
}
