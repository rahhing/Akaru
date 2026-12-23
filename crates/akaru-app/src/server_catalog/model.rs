use akaru_types::SeasonMetadata;

use crate::{EpisodeCard, LibraryId, ServerId, TitleKey, TitleView, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerLibraryKind {
    Movies,
    Shows,
    Mixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerLibrary {
    pub server: ServerId,
    pub id: LibraryId,
    pub name: String,
    pub kind: ServerLibraryKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerLibrarySort {
    #[default]
    CatalogOrder,
    Title,
    Newest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerLibraryQuery {
    pub page_size: Option<u32>,
    pub kind: Option<ServerLibraryKind>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub watched: Option<bool>,
    pub sort: ServerLibrarySort,
}

#[derive(Clone)]
pub struct ServerTitleView {
    pub title: TitleView,
    pub seasons: View<ServerSeason>,
}

#[derive(Clone)]
pub struct ServerSeason {
    pub key: TitleKey,
    pub number: Option<u32>,
    pub name: String,
    pub metadata: SeasonMetadata,
    pub episodes: View<EpisodeCard>,
}
