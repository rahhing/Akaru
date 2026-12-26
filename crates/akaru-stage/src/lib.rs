mod anilist;
mod debrid;
mod dubs;
mod hall;
mod market;
mod mediabrowser;
mod novels;
mod numbers;
#[cfg(feature = "link")]
mod peer;
mod plex;
mod popular;
mod props;
mod seerr;
mod statistics;
mod swarm;
mod trackers;
mod voices;
pub mod words;

use std::{
    error::Error,
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

use akaru_torrent::TorrentError;
use axum::Router;
use image::ImageError;
use tokio::{net::TcpListener, task::JoinHandle};
use url::Url;

pub use self::hall::Heard;
#[cfg(feature = "link")]
use self::peer::Computer;
#[cfg(feature = "link")]
pub use self::peer::{Invite, PeerError};
use self::{hall::Hall, props::Props, swarm::Swarm};

#[derive(Debug, thiserror::Error)]
pub enum StageError {
    #[error("a file of the made-up services can't be used")]
    File(#[from] io::Error),
    #[error("the made-up services have no address of their own")]
    Address(#[from] url::ParseError),
    #[error("ffmpeg didn't start; give a folder that already holds the film and the music")]
    Ffmpeg(#[source] io::Error),
    #[error("ffmpeg could not make {output}: {said}")]
    Clip { output: PathBuf, said: String },
    #[error("a picture could not be drawn")]
    Picture(#[from] ImageError),
    #[error("the torrent can't be shared")]
    Torrent(#[from] TorrentError),
    #[error("the torrent can't be described")]
    Description(#[source] Box<dyn Error + Send + Sync>),
    #[error("the torrent is shared without an address")]
    Unreachable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Service {
    AniList,
    Debrid,
    Dubs,
    Emby,
    Files,
    Jellyfin,
    Market,
    Novels,
    Numbers,
    Pages,
    Plex,
    Popular,
    Seerr,
    Swarm,
    Trackers,
    Voices,
}

impl Service {
    pub const ALL: [Self; 16] = [
        Self::AniList,
        Self::Debrid,
        Self::Dubs,
        Self::Emby,
        Self::Files,
        Self::Jellyfin,
        Self::Market,
        Self::Novels,
        Self::Numbers,
        Self::Pages,
        Self::Plex,
        Self::Popular,
        Self::Seerr,
        Self::Swarm,
        Self::Trackers,
        Self::Voices,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::AniList => "anilist",
            Self::Debrid => "debrid",
            Self::Dubs => "dubs",
            Self::Emby => "emby",
            Self::Files => "files",
            Self::Jellyfin => "jellyfin",
            Self::Market => "market",
            Self::Novels => "novels",
            Self::Numbers => "numbers",
            Self::Pages => "pages",
            Self::Plex => "plex",
            Self::Popular => "popular",
            Self::Seerr => "seerr",
            Self::Swarm => "swarm",
            Self::Trackers => "trackers",
            Self::Voices => "voices",
        }
    }

    pub fn address(self) -> String {
        format!("https://{}.example", self.name())
    }

    fn of(host: &str, path: &str) -> Option<Self> {
        Some(match host {
            "anilist.co" | "graphql.anilist.co" | "s4.anilist.co" => Self::AniList,
            "api.ani.zip" => Self::Numbers,
            "api.mangabaka.org" => Self::Novels,
            "api.real-debrid.com" => Self::Debrid,
            "app.plex.tv"
            | "clients.plex.tv"
            | "discover.provider.plex.tv"
            | "metadata.provider.plex.tv"
            | "plex.tv" => Self::Plex,
            "api.mdblist.com"
            | "api.myanimelist.net"
            | "api.simkl.com"
            | "api.trakt.tv"
            | "myanimelist.net" => Self::Trackers,
            "raw.githubusercontent.com" if path.starts_with("/RockinChaos/") => Self::Dubs,
            "huggingface.co" | "raw.githubusercontent.com" => Self::Voices,
            "v3-cinemeta.strem.io" => Self::Popular,
            _ => {
                let name = host.strip_suffix(".example")?;

                return Self::ALL.into_iter().find(|service| service.name() == name);
            }
        })
    }
}

pub struct Setting<'a> {
    pub props: &'a Path,
    pub voices: Option<PathBuf>,
    pub film_seconds: u64,
}

pub struct Stage {
    hall: Arc<Hall>,
    task: JoinHandle<()>,
    swarm: Option<Swarm>,
}

impl Stage {
    pub async fn open(address: SocketAddr, setting: Setting<'_>) -> Result<Self, StageError> {
        let props = Props::in_folder(setting.props, setting.film_seconds)?;
        let pages = market::draw_pages()?;
        let listener = TcpListener::bind(address).await?;
        let base = Url::parse(&format!("http://{}", listener.local_addr()?))?;

        let hall = Arc::new(Hall::new(base, props, pages, setting.voices));
        let router = Router::new()
            .fallback(hall::receive)
            .with_state(hall.clone());

        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        Ok(Self {
            hall,
            task,
            swarm: None,
        })
    }

    pub async fn share_a_torrent(&mut self, folder: &Path) -> Result<(), StageError> {
        let swarm = Swarm::start(&self.hall, folder).await?;

        self.hall.open(Service::Swarm);
        self.swarm = Some(swarm);

        Ok(())
    }

    #[cfg(feature = "link")]
    pub async fn bring_a_computer(&self) -> Result<(), PeerError> {
        let computer = Computer::start(&self.hall.props.clip.bytes).await?;

        *self.hall.computer.lock().await = Some(computer);

        Ok(())
    }

    #[cfg(feature = "link")]
    pub async fn at_the_computer<T>(
        &self,
        work: impl AsyncFnOnce(&akaru_app::App) -> T,
    ) -> Option<T> {
        match self.hall.computer.lock().await.as_ref() {
            Some(computer) => Some(work(&computer.app).await),
            None => None,
        }
    }

    #[cfg(feature = "link")]
    pub async fn invite(&self) -> Option<Result<Invite, PeerError>> {
        self.hall.invite().await
    }

    #[cfg(feature = "link")]
    pub async fn host_a_party(&self) -> Option<Result<(), PeerError>> {
        self.hall.host_a_party().await
    }

    #[cfg(feature = "link")]
    pub async fn play_for_the_party(&self, plays: bool) {
        self.hall.play_for_the_party(plays).await;
    }

    #[cfg(feature = "link")]
    pub async fn party(&self) -> Option<akaru_app::link::PartySnapshot> {
        self.hall.party().await
    }

    pub fn base(&self) -> &Url {
        &self.hall.base
    }

    pub fn welcome(&self, services: &[Service]) {
        for service in services {
            self.hall.open(*service);
        }
    }

    pub fn close(&self, service: Service) {
        self.hall.close(service);
    }

    pub fn send_slowly(&self, slow: bool) {
        self.hall.send_slowly(slow);
    }

    pub fn cut_the_line(&self, dead: bool) {
        self.hall.cut_the_line(dead);
    }

    pub fn add_a_season(&self) {
        self.hall.add_a_season();
    }

    pub fn forget(&self) {
        self.hall.forget();
    }

    pub fn heard_by_anyone(&self) -> Vec<Heard> {
        self.hall.heard()
    }

    pub fn heard(&self, service: Service) -> Vec<Heard> {
        self.heard_by_anyone()
            .into_iter()
            .filter(|heard| heard.service == Some(service))
            .collect()
    }

    pub fn misunderstood(&self, service: Service) -> Vec<Heard> {
        self.heard(service)
            .into_iter()
            .filter(|heard| !heard.known)
            .collect()
    }

    pub async fn until_closed(self) {
        let mut stage = self;

        let _ = (&mut stage.task).await;
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.task.abort();

        #[cfg(feature = "link")]
        if let Ok(mut computer) = self.hall.computer.try_lock() {
            computer.take();
        }
    }
}
