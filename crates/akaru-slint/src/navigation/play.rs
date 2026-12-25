use std::{path::PathBuf, sync::Arc};

use akaru_app::{
    AniListId, Availability, EpisodeCard, PlayLink, PlayTarget, ServerId, ServerItemId, TitleKey,
    VersionId,
    streaming::{StreamSelection, StreamingSource},
};

#[derive(Clone)]
pub struct StreamingPlay {
    pub selection: Arc<StreamSelection>,
    pub episodes: Arc<akaru_app::Vector<EpisodeCard>>,
}

impl StreamingPlay {
    pub fn new(selection: StreamSelection, episodes: akaru_app::Vector<EpisodeCard>) -> Self {
        Self {
            selection: Arc::new(selection),
            episodes: Arc::new(episodes),
        }
    }
}

impl std::fmt::Debug for StreamingPlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingPlay")
            .field("selection", &self.selection)
            .field("episode_count", &self.episodes.len())
            .finish()
    }
}

impl PartialEq for StreamingPlay {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.selection, &other.selection)
    }
}

impl Eq for StreamingPlay {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamTarget {
    owner: akaru_app::ProfileId,
    pub title: AniListId,
    pub episode: akaru_app::EpisodeRef,
    pub source: StreamingSource,
}

impl PlayRequest {
    pub fn server_item(&self) -> Option<(TitleKey, Option<&VersionId>)> {
        let key = |server: &ServerId, item: &ServerItemId| TitleKey::Server {
            server: server.clone(),
            item: item.clone(),
        };

        match self {
            Self::Title { key, .. } => Some((key.clone(), None)),
            Self::Link(link) => match &link.target {
                PlayTarget::Item { server, item } => Some((key(server, item), None)),
                PlayTarget::Catalog(_) => None,
            },
            Self::Catalog {
                chosen:
                    Some(Availability::ServerItem {
                        server,
                        item,
                        version,
                    }),
                ..
            } => Some((key(server, item), version.as_ref())),
            _ => None,
        }
    }
}

impl StreamTarget {
    pub fn new(
        app: &akaru_app::App,
        episode: &EpisodeCard,
        source: StreamingSource,
    ) -> Option<Self> {
        let TitleKey::AniList(title) = episode.title_key else {
            return None;
        };

        if !matches!(
            episode.reference,
            akaru_app::EpisodeRef::Main { number: 1.. } | akaru_app::EpisodeRef::Movie
        ) {
            return None;
        }
        Some(Self {
            owner: app.active_profile()?.id,
            title,
            episode: episode.reference.clone(),
            source,
        })
    }

    pub fn forget_online(
        &self,
        app: &akaru_app::App,
        provider: &akaru_app::streaming::StreamingProvider,
        dub: bool,
    ) {
        if self.available(app) && self.source == StreamingSource::Online {
            let number = match self.episode {
                akaru_app::EpisodeRef::Main { number } => number,
                akaru_app::EpisodeRef::Movie => 1,
                _ => return,
            };

            app.forget_online_streams(self.title, number, provider, dub);
        }
    }

    pub fn available(&self, app: &akaru_app::App) -> bool {
        !app.is_offline_mode() && app.active_profile().is_some_and(|p| p.id == self.owner)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayRequest {
    AnotherEdition(akaru_app::CopyRetry),
    Trailer(Box<akaru_app::Trailer>),
    Local(PathBuf),
    WebVideo(Box<akaru_app::WebPlayback>),
    SavedWebVideo(String),
    Catalog {
        episode: Box<EpisodeCard>,
        chosen: Option<Availability>,
        series: String,
    },
    Title {
        key: TitleKey,
        series: Option<String>,
        episode: Option<String>,
    },
    Link(PlayLink),
    Live(akaru_app::LiveLink),
    Streaming {
        episode: Box<EpisodeCard>,
        series: String,
        selection: StreamingPlay,
    },
    PeerFile {
        peer: akaru_app::link::EndpointId,
        file: akaru_app::link::SharedFile,
        party: Option<[u8; 16]>,
    },
    PartyLocal {
        file: akaru_app::link::SharedFile,
        party: [u8; 16],
    },
}
