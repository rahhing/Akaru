use akaru_app::{MatchInboxTab, SettingsTab};

use super::page::Page;

macro_rules! places {
    ($($place:ident = $key:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(i32)]
        pub enum Place {
            $($place = $key,)*
        }

        impl Place {
            pub const ALL: &[Self] = &[$(Self::$place,)*];
        }
    };
}

places! {
    Home = 0,
    Libraries = 1,
    LiveTv = 2,
    Music = 3,
    Schedule = 4,
    Lists = 5,
    Discover = 6,
    Search = 7,
    Refresh = 8,
    Manga = 9,
    Novels = 10,
    Extensions = 20,
    Downloads = 21,
    Settings = 22,
    MatchInbox = 23,
    AutoDownloader = 31,
    Link = 34,
    Stats = 35,
    Notices = 36,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Page(Page),
    Spotlight,
    Reload,
    Notices,
    Link,
}

impl Place {
    pub const fn key(self) -> i32 {
        self as i32
    }

    pub fn from_key(key: i32) -> Option<Self> {
        Self::ALL.iter().copied().find(|place| place.key() == key)
    }

    pub fn opens(self) -> Opens {
        Opens::Page(match self {
            Self::Search => return Opens::Spotlight,
            Self::Refresh => return Opens::Reload,
            Self::Notices => return Opens::Notices,
            Self::Link => return Opens::Link,
            Self::Home => Page::Home,
            Self::Libraries => Page::Libraries,
            Self::LiveTv => Page::LiveTv(Default::default()),
            Self::Music => Page::Music,
            Self::Schedule => Page::Schedule,
            Self::Lists => Page::MyLists(Default::default()),
            Self::Discover => Page::Discover,
            Self::Manga => Page::Manga,
            Self::Novels => Page::Novels,
            Self::Extensions => Page::Extensions(Default::default()),
            Self::Downloads => Page::Downloads(Default::default()),
            Self::Settings => Page::Settings(SettingsTab::App),
            Self::MatchInbox => Page::MatchInbox(MatchInboxTab::ToReview),
            Self::AutoDownloader => Page::AutoDownloader(Default::default()),
            Self::Stats => Page::Stats,
        })
    }
}
