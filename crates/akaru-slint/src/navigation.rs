mod history;
mod launch;
#[cfg(test)]
mod launch_test;
mod page;
#[cfg(test)]
mod pages_test;
mod place;
mod play;
mod shelf;

pub use self::{
    history::History,
    launch::RouteName,
    page::{Page, SYNTHETIC_SERVER},
    place::{Opens, Place},
    play::{PlayRequest, StreamTarget, StreamingPlay},
    shelf::ExtensionShelf,
};

#[cfg(test)]
pub const RAIL_HOME: i32 = Place::Home.key();
#[cfg(test)]
pub const RAIL_LIBRARIES: i32 = Place::Libraries.key();
#[cfg(test)]
pub const RAIL_LIVE_TV: i32 = Place::LiveTv.key();
#[cfg(test)]
pub const RAIL_SCHEDULE: i32 = Place::Schedule.key();
#[cfg(test)]
pub const RAIL_LISTS: i32 = Place::Lists.key();
#[cfg(test)]
pub const RAIL_DISCOVER: i32 = Place::Discover.key();
#[cfg(test)]
pub const RAIL_SEARCH: i32 = Place::Search.key();
#[cfg(test)]
pub const RAIL_REFRESH: i32 = Place::Refresh.key();
#[cfg(test)]
pub const RAIL_EXTENSIONS: i32 = Place::Extensions.key();
#[cfg(test)]
pub const RAIL_DOWNLOADS: i32 = Place::Downloads.key();
#[cfg(test)]
pub const RAIL_SETTINGS: i32 = Place::Settings.key();
#[cfg(test)]
pub const RAIL_STATS: i32 = Place::Stats.key();

#[cfg(test)]
mod tests {
    use akaru_app::{
        AniListId, CustomItemId, EpisodeCard, ExtensionId, LibraryId, Route, ServerId, SettingsTab,
        TitleKey,
        streaming::{StreamSelection, StreamingSource},
    };

    use super::*;
    use crate::PageKind;

    fn title(item: &str) -> Page {
        Page::title(TitleKey::Custom {
            source: ExtensionId::new("akaru-synthetic"),
            item: CustomItemId::new(item),
        })
    }

    #[test]
    fn streaming_requests_are_never_replayed_by_back_or_forward() {
        let key = TitleKey::AniList(AniListId::new(72));
        let episode = EpisodeCard {
            title_key: key.clone(),
            reference: akaru_app::EpisodeRef::Main { number: 2 },
            season: None,
            title: "Fixture".into(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: Vec::new(),
        };
        let request = Page::Player(PlayRequest::Streaming {
            episode: Box::new(episode),
            series: "Series".into(),
            selection: StreamingPlay::new(
                StreamSelection::Automatic(StreamingSource::Torrent),
                Default::default(),
            ),
        });
        let mut history = History::new(Page::Title(key.clone()));

        history.push(request.clone(), 42);

        assert_eq!(history.back(1), Some(42));
        assert_eq!(history.forward(2), None);

        history.push(request, 9);
        history.push(Page::Home, 10);

        assert_eq!(history.back(11), Some(9));
        assert_eq!(history.current(), &Page::Title(key));
        assert_eq!(history.forward(12), Some(11));
    }

    #[test]
    fn stream_picker_restores_the_original_title_only_and_discards_forward() {
        let mut history = History::new(Page::Discover);

        history.push(title("show"), 1);
        history.push(Page::Player(PlayRequest::Local("clip".into())), 42);
        history.push(Page::Home, 3);

        assert_eq!(history.back(4), Some(3));
        assert_eq!(history.return_to_title(title("show")), Some(42));
        assert_eq!(history.forward(5), None);
        assert_eq!(history.back(6), Some(1));
        assert_eq!(history.current(), &Page::Discover);

        history.push(title("other"), 7);
        history.push(Page::Player(PlayRequest::Local("clip".into())), 8);

        assert_eq!(history.return_to_title(title("show")), None);
        assert_eq!(history.back(9), Some(8));
        assert_eq!(history.current(), &title("other"));
    }

    #[test]
    fn rail_items_resolve_through_routes() {
        let opened = [
            (Place::Home, Page::Home),
            (Place::Libraries, Page::Libraries),
            (Place::Discover, Page::Discover),
            (Place::Settings, Page::Settings(SettingsTab::App)),
            (Place::Lists, Page::MyLists(Default::default())),
            (Place::Schedule, Page::Schedule),
            (Place::Extensions, Page::Extensions(Default::default())),
            (Place::Music, Page::Music),
        ];

        for (place, page) in opened {
            assert_eq!(place.opens(), Opens::Page(page));
        }
    }

    #[test]
    fn only_another_item_on_the_same_kind_of_page_enters_again() {
        let settings = |tab| Page::Settings(tab);

        assert!(title("2").is_another_item_like(&title("1")));
        assert!(!title("1").is_another_item_like(&title("1")));
        assert!(!title("1").is_another_item_like(&Page::Home));
        assert!(
            !settings(SettingsTab::Appearance).is_another_item_like(&settings(SettingsTab::LiveTv))
        );
    }

    #[test]
    fn novels_and_stats_use_their_own_navigation_keys() {
        assert_eq!(Place::Novels.opens(), Opens::Page(Page::Novels));
        assert_eq!(Page::from_route(Route::Novels), Ok(Page::Novels));
        assert_eq!(Page::Novels.kind(), PageKind::Novels);
        assert_eq!(Place::Stats.opens(), Opens::Page(Page::Stats));
        assert_eq!(Page::Stats.place(), Some(Place::Stats));
        assert_eq!(Page::Novels.place(), Some(Place::Novels));
        assert_eq!(title("1").place(), None);
    }

    #[test]
    fn manga_search_results_open_the_reading_title_page() {
        let id = AniListId::new(71);
        let page = Page::from_route(Route::MangaTitle { id }).unwrap();

        assert_eq!(page, Page::MangaTitle(id));
        assert_eq!(page.kind(), PageKind::MangaTitle);
        assert_eq!(page.place(), Some(Place::Manga));
    }

    #[test]
    fn live_links_are_unavailable() {
        let route = Route::Tune {
            link: akaru_app::LiveLink {
                channel: "1".to_owned(),
                server: None,
                start: akaru_app::LiveStartPosition::Live,
                profile: None,
            },
        };

        assert!(matches!(
            Page::from_route(route),
            Ok(Page::Player(PlayRequest::Live(_)))
        ));
    }

    #[test]
    fn library_routes_keep_their_identity() {
        let page = Page::library("movies");

        assert_eq!(
            page,
            Page::Library {
                server: ServerId::new(SYNTHETIC_SERVER),
                library: LibraryId::new("movies"),
            }
        );
        assert_eq!(page.place(), Some(Place::Libraries));
    }

    #[test]
    fn back_restores_the_state_saved_when_leaving() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Libraries, 10);
        history.push(title("4"), 20);

        assert_eq!(history.back(30), Some(20));
        assert_eq!(history.current(), &Page::Libraries);
        assert_eq!(history.back(40), Some(10));
        assert_eq!(history.current(), &Page::Home);
        assert_eq!(history.back(50), None);
        assert_eq!(history.current(), &Page::Home);
    }

    #[test]
    fn forward_returns_to_pages_left_by_back() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Discover, 1);
        history.back(2);

        assert_eq!(history.forward(3), Some(2));
        assert_eq!(history.current(), &Page::Discover);
        assert_eq!(history.back(4), Some(3));
    }

    #[test]
    fn a_new_page_clears_the_forward_stack() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Discover, 1);
        history.back(2);
        history.push(Page::Libraries, 3);

        assert_eq!(history.forward(4), None);
        assert_eq!(history.current(), &Page::Libraries);
    }

    #[test]
    fn a_page_without_a_link_belongs_to_the_nearest_page_behind_it() {
        let mut history: History<u32> = History::new(title("0"));

        assert_eq!(history.place(), Place::Home);

        history.push(Page::Libraries, 0);
        history.push(title("1"), 0);

        assert_eq!(history.place(), Place::Libraries);

        history.push(Page::Settings(SettingsTab::App), 0);

        assert_eq!(history.place(), Place::Settings);

        history.back(0);

        assert_eq!(history.place(), Place::Libraries);

        history.forward(0);
        history.push(title("2"), 0);

        assert_eq!(history.place(), Place::Settings);
    }

    #[test]
    fn replacing_keeps_the_stack_below() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(title("1"), 5);
        history.replace(title("2"));

        assert_eq!(history.current(), &title("2"));
        assert_eq!(history.back(0), Some(5));
    }
}
