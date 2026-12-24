use akaru_anilist::{MediaFormat, MediaSeason, MediaSource, MediaStatus};
use serde::{Deserialize, Serialize};

use super::SearchScope;
use crate::{SearchFilters, SearchOrder, ServerId, TitleKind};

macro_rules! labelled {
    ($(#[$meta:meta])* $name:ident -> $wire:ty { $($variant:ident = $label:literal => $value:expr),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn label(self) -> &'static str {
                match self {
                    $(Self::$variant => $label),+
                }
            }

            pub(crate) fn wire(self) -> $wire {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }
    };
}

labelled!(ReleaseFormat -> MediaFormat {
    Tv = "TV" => MediaFormat::Tv,
    TvShort = "TV short" => MediaFormat::TvShort,
    Film = "Film" => MediaFormat::Movie,
    Special = "Special" => MediaFormat::Special,
    Ova = "OVA" => MediaFormat::Ova,
    Ona = "ONA" => MediaFormat::Ona,
    MusicVideo = "Music video" => MediaFormat::Music,
    Manga = "Manga" => MediaFormat::Manga,
    OneShot = "One-shot" => MediaFormat::OneShot,
    Novel = "Novel" => MediaFormat::Novel,
});

labelled!(ReleaseStatus -> MediaStatus {
    Finished = "Finished" => MediaStatus::Finished,
    Releasing = "Releasing" => MediaStatus::Releasing,
    Upcoming = "Upcoming" => MediaStatus::NotYetReleased,
    Paused = "On hiatus" => MediaStatus::Hiatus,
    Cancelled = "Cancelled" => MediaStatus::Cancelled,
});

labelled!(ReleaseSeason -> MediaSeason {
    Winter = "Winter" => MediaSeason::Winter,
    Spring = "Spring" => MediaSeason::Spring,
    Summer = "Summer" => MediaSeason::Summer,
    Fall = "Fall" => MediaSeason::Fall,
});

labelled!(SourceMaterial -> MediaSource {
    Original = "Original" => MediaSource::Original,
    Manga = "Manga" => MediaSource::Manga,
    LightNovel = "Light novel" => MediaSource::LightNovel,
    WebNovel = "Web novel" => MediaSource::WebNovel,
    Novel = "Novel" => MediaSource::Novel,
    VisualNovel = "Visual novel" => MediaSource::VisualNovel,
    VideoGame = "Video game" => MediaSource::VideoGame,
    Anime = "Anime" => MediaSource::Anime,
    Comic = "Comic" => MediaSource::Comic,
    LiveAction = "Live action" => MediaSource::LiveAction,
    Other = "Other" => MediaSource::Other,
});

labelled!(Country -> &'static str {
    Japan = "Japan" => "JP",
    SouthKorea = "South Korea" => "KR",
    China = "China" => "CN",
    Taiwan = "Taiwan" => "TW",
});

impl Country {
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|country| country.wire() == code)
    }
}

#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize,
)]
pub enum SearchArea {
    #[default]
    Everything,
    Anime,
    Films,
    Shows,
    Manga,
    Novels,
    Music,
    Requests,
    Extensions,
}

impl SearchArea {
    pub const ALL: &'static [Self] = &[
        Self::Everything,
        Self::Anime,
        Self::Films,
        Self::Shows,
        Self::Manga,
        Self::Novels,
        Self::Music,
        Self::Requests,
        Self::Extensions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Everything => "Everything",
            Self::Anime => "Anime",
            Self::Films => "Films",
            Self::Shows => "TV shows",
            Self::Manga => "Manga",
            Self::Novels => "Novels",
            Self::Music => "Music",
            Self::Requests => "Requests",
            Self::Extensions => "Extensions",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Span {
    pub from: Option<u16>,
    pub to: Option<u16>,
}

impl Span {
    pub fn is_open(self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    pub(super) fn holds(self, value: u16) -> bool {
        self.from.is_none_or(|from| value >= from) && self.to.is_none_or(|to| value <= to)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Wishes {
    pub with: Vec<String>,
    pub without: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wish {
    #[default]
    Any,
    With,
    Without,
}

impl Wishes {
    pub fn is_empty(&self) -> bool {
        self.with.is_empty() && self.without.is_empty()
    }

    pub fn of(&self, name: &str) -> Wish {
        if self.with.iter().any(|other| other == name) {
            Wish::With
        } else if self.without.iter().any(|other| other == name) {
            Wish::Without
        } else {
            Wish::Any
        }
    }

    pub fn set(&mut self, name: &str, wish: Wish) {
        self.with.retain(|other| other != name);
        self.without.retain(|other| other != name);

        match wish {
            Wish::Any => {}
            Wish::With => self.with.push(name.to_owned()),
            Wish::Without => self.without.push(name.to_owned()),
        }
    }

    pub fn turn(&mut self, name: &str) {
        let next = match self.of(name) {
            Wish::Any => Wish::With,
            Wish::With => Wish::Without,
            Wish::Without => Wish::Any,
        };

        self.set(name, next);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ListChoice {
    Planned,
    Watching,
    Finished,
    Listed,
    Unlisted,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum LibraryChoice {
    Owned,
    Missing,
    Device,
    Server(ServerId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SearchSort {
    #[default]
    Relevant,
    Score,
    Popular,
    Trending,
    Year,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum AdultChoice {
    Without,
    Only,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SearchConditions {
    pub query: String,
    pub area: SearchArea,
    pub genres: Wishes,
    pub tags: Wishes,
    pub years: Span,
    pub season: Option<ReleaseSeason>,
    pub formats: Vec<ReleaseFormat>,
    pub statuses: Vec<ReleaseStatus>,
    pub parts: Span,
    pub minutes: Span,
    pub score: Span,
    pub material: Vec<SourceMaterial>,
    pub countries: Vec<Country>,
    pub list: Option<ListChoice>,
    pub library: Option<LibraryChoice>,
    pub watched: Option<bool>,
    pub downloaded: Option<bool>,
    pub adult: Option<AdultChoice>,
    pub sort: SearchSort,
    pub reversed: bool,
}

impl SearchConditions {
    pub fn text(&self) -> &str {
        self.query.trim()
    }

    pub fn in_scope(query: &str, scope: &SearchScope) -> Self {
        let (area, library) = match scope {
            SearchScope::All => (SearchArea::Everything, None),
            SearchScope::Library => (SearchArea::Everything, Some(LibraryChoice::Device)),
            SearchScope::Servers => (SearchArea::Everything, Some(LibraryChoice::Owned)),
            SearchScope::Server(id) => (
                SearchArea::Everything,
                Some(LibraryChoice::Server(id.clone())),
            ),
            SearchScope::Anime => (SearchArea::Anime, None),
            SearchScope::Manga => (SearchArea::Manga, None),
            SearchScope::Extensions => (SearchArea::Extensions, None),
            SearchScope::Requests => (SearchArea::Requests, None),
        };

        Self {
            query: query.to_owned(),
            area,
            library,
            ..Default::default()
        }
    }
}

impl From<SearchFilters> for SearchConditions {
    fn from(filters: SearchFilters) -> Self {
        let area = match filters.kinds.as_slice() {
            [TitleKind::Anime] => SearchArea::Anime,
            [TitleKind::Movie] => SearchArea::Films,
            [TitleKind::Show] => SearchArea::Shows,
            [TitleKind::Manga] => SearchArea::Manga,
            _ => SearchArea::Everything,
        };
        let sort = match filters.order {
            SearchOrder::Relevant => SearchSort::Relevant,
            SearchOrder::Score => SearchSort::Score,
            SearchOrder::Popular => SearchSort::Popular,
            SearchOrder::Trending => SearchSort::Trending,
            SearchOrder::Newest => SearchSort::Year,
            SearchOrder::Title => SearchSort::Title,
        };

        Self {
            query: filters.query,
            area,
            genres: Wishes {
                with: filters.genres,
                without: Vec::new(),
            },
            tags: Wishes {
                with: filters.tag.into_iter().collect(),
                without: Vec::new(),
            },
            years: Span {
                from: filters.year,
                to: filters.year,
            },
            season: ReleaseSeason::ALL
                .iter()
                .copied()
                .find(|season| Some(season.wire()) == filters.season),
            formats: ReleaseFormat::ALL
                .iter()
                .copied()
                .filter(|format| Some(format.wire()) == filters.format)
                .collect(),
            statuses: ReleaseStatus::ALL
                .iter()
                .copied()
                .filter(|status| Some(status.wire()) == filters.release)
                .collect(),
            score: Span {
                from: filters.minimum_score.map(u16::from),
                to: None,
            },
            sort,
            ..Default::default()
        }
    }
}
