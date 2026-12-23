use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct StreamingSettings {
    pub online_provider: String,
    pub torrent_provider: String,
    pub torrent_resolution: String,
    pub dub: bool,
    pub manual_torrent_selection: bool,
    pub torrent_client: TorrentClient,
    pub qbittorrent: Option<TorrentClientEndpoint>,
    pub transmission: Option<TorrentClientEndpoint>,
    pub debrid: Option<akaru_types::DebridProvider>,
    pub titles: TitleStreamingMap,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct TitleStreamingMap(pub BTreeMap<u32, TitleStreamingSettings>);

impl Deref for TitleStreamingMap {
    type Target = BTreeMap<u32, TitleStreamingSettings>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for TitleStreamingMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TorrentClient {
    #[default]
    BuiltIn,
    QBittorrent,
    Transmission,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TorrentClientEndpoint {
    pub url: String,
    pub username: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TitleStreamingSettings {
    pub online_provider: String,
    pub online_server: String,
    pub online_quality: String,
    pub dub: Option<bool>,
    pub source: Option<StreamingSource>,
    pub mappings: Vec<StreamingEpisodeMapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum StreamingSource {
    Online,
    Torrent,
    Debrid,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct StreamingEpisodeMapping {
    pub provider: String,
    pub dub: bool,
    pub series_id: String,
    pub episode_offset: i32,
}
