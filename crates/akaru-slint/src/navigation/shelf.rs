#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionShelf {
    Torrents,
    Online,
    Manga,
    Novels,
    Catalogs,
}

impl ExtensionShelf {
    pub const ALL: [Self; 5] = [
        Self::Torrents,
        Self::Online,
        Self::Manga,
        Self::Novels,
        Self::Catalogs,
    ];

    pub fn kind(self) -> &'static str {
        match self {
            Self::Torrents => "anime-torrent-provider",
            Self::Online => "onlinestream-provider",
            Self::Manga => "manga-provider",
            Self::Novels => "novel-provider",
            Self::Catalogs => "catalog-source",
        }
    }
}
