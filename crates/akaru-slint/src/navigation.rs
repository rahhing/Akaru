mod history;
#[cfg(test)]
mod launch_test;
mod page;
#[cfg(test)]
mod pages_test;
mod place;
mod play;

pub use self::{
    history::History,
    page::{Page, SYNTHETIC_SERVER},
    place::*,
    play::{PlayRequest, StreamTarget, StreamingPlay},
};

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
        assert_eq!(Page::from_rail(RAIL_HOME), Ok(Page::Home));
        assert_eq!(Page::from_rail(RAIL_LIBRARIES), Ok(Page::Libraries));
        assert_eq!(Page::from_rail(RAIL_DISCOVER), Ok(Page::Discover));
        assert_eq!(
            Page::from_rail(RAIL_SETTINGS),
            Ok(Page::Settings(SettingsTab::App))
        );
        assert_eq!(
            Page::from_rail(RAIL_LISTS),
            Ok(Page::MyLists(Default::default()))
        );
        assert_eq!(Page::from_rail(RAIL_SCHEDULE), Ok(Page::Schedule));
        assert_eq!(
            Page::from_rail(RAIL_EXTENSIONS),
            Ok(Page::Extensions(Default::default()))
        );
        assert_eq!(Page::from_rail(RAIL_MUSIC), Ok(Page::Music));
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
        assert_eq!(Page::from_rail(RAIL_NOVELS), Ok(Page::Novels));
        assert_eq!(Page::from_route(Route::Novels), Ok(Page::Novels));
        assert_eq!(Page::Novels.kind(), PageKind::Novels);
        assert_eq!(Page::from_rail(RAIL_STATS), Ok(Page::Stats));
        assert_eq!(Page::Stats.rail_key(), RAIL_STATS);
        assert_eq!(Page::Novels.rail_key(), RAIL_NOVELS);
        assert_eq!(title("1").rail_key(), -1);
    }

    #[test]
    fn manga_search_results_open_the_reading_title_page() {
        let id = AniListId::new(71);
        let page = Page::from_route(Route::MangaTitle { id }).unwrap();

        assert_eq!(page, Page::MangaTitle(id));
        assert_eq!(page.kind(), PageKind::MangaTitle);
        assert_eq!(page.rail_key(), RAIL_MANGA);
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
        assert_eq!(page.rail_key(), RAIL_LIBRARIES);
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
    fn replacing_keeps_the_stack_below() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(title("1"), 5);
        history.replace(title("2"));

        assert_eq!(history.current(), &title("2"));
        assert_eq!(history.back(0), Some(5));
    }
}
