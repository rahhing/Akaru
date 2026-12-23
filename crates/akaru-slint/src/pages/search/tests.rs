use akaru_app::{
    HitIdentity, SearchArea, SearchConditions, SearchFacets, SearchHit, SearchShelf, SearchSkip,
    SearchSlot, SearchSort, StageHit, Wish,
};

use super::{Hits, MOOD_LABELS, Way, mode, sorts, view, ways};
use crate::SearchMode;

fn facets() -> SearchFacets {
    SearchFacets {
        areas: vec![SearchArea::Everything, SearchArea::Anime, SearchArea::Manga],
        ..SearchFacets::default()
    }
}

fn typed(query: &str) -> SearchConditions {
    SearchConditions {
        query: query.to_owned(),
        ..SearchConditions::default()
    }
}

fn extension(id: &str) -> StageHit {
    StageHit {
        hit: SearchHit::Extension {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "Source".to_owned(),
        },
        identity: HitIdentity::Extension(id.to_owned()),
        shelf: SearchShelf::Extensions,
        rank: 0,
        owned: false,
        popularity: 0,
        alternate_title: None,
        credit: None,
        season: None,
        releasing: false,
        tracked_progress: None,
    }
}

#[test]
fn reach_offers_what_can_be_searched_and_keeps_the_chosen_one() {
    let facets = facets();

    let offered = ways(&facets, Way::Everything);
    let chosen = ways(&facets, Way::Only(SearchArea::Films));

    assert_eq!(
        offered,
        [
            Way::Everything,
            Way::Library,
            Way::Only(SearchArea::Anime),
            Way::Only(SearchArea::Manga),
        ]
    );
    assert_eq!(chosen.last(), Some(&Way::Only(SearchArea::Films)));
}

#[test]
fn every_reach_can_be_entered_and_left() {
    let mut conditions = typed("orbit");

    for way in [
        Way::Library,
        Way::Only(SearchArea::Manga),
        Way::Library,
        Way::Everything,
    ] {
        way.enter(&mut conditions);

        assert_eq!(Way::of(&conditions), way);
        assert_eq!(conditions.query, "orbit");
    }

    assert_eq!(conditions, typed("orbit"));
}

#[test]
fn the_shape_follows_what_is_asked() {
    let facets = facets();
    let mut manga = typed("orbit");
    let mut genre = SearchConditions::default();
    let mut newest = SearchConditions::default();

    manga.enter(SearchArea::Manga);
    genre.genres.set("Drama", Wish::With);
    newest.sort = SearchSort::Year;

    assert_eq!(mode(&typed("  "), &facets, false), SearchMode::Idle);
    assert_eq!(mode(&typed("orbit"), &facets, false), SearchMode::Stage);
    assert_eq!(mode(&manga, &facets, false), SearchMode::Grid);
    assert_eq!(mode(&genre, &facets, false), SearchMode::Grid);
    assert_eq!(mode(&newest, &facets, false), SearchMode::Grid);
    assert_eq!(mode(&typed(""), &facets, true), SearchMode::Grid);
}

#[test]
fn popularity_is_offered_only_where_it_is_known() {
    let everywhere = sorts(SearchSlot::ALL);
    let shelves = sorts(&[SearchSlot::Library, SearchSlot::Servers]);

    assert!(everywhere.contains(&(SearchSort::Popular, true)));
    assert!(!everywhere.contains(&(SearchSort::Relevant, true)));
    assert!(
        shelves
            .iter()
            .all(|(sort, _)| !matches!(sort, SearchSort::Popular | SearchSort::Trending))
    );
}

#[test]
fn a_shown_card_keeps_its_place_when_an_answer_repeats_it() {
    let mut hits = Hits::default();

    let first = hits.keep(&extension("one"));
    let second = hits.keep(&extension("two"));
    let again = hits.keep(&extension("one"));

    assert_eq!((first, second, again), (0, 1, 0));
    assert_eq!(hits.all.len(), 2);
    assert!(hits.get(-1).is_none());
    assert!(hits.get(2).is_none());
}

#[test]
fn completion_offers_the_rest_of_the_first_title_that_starts_alike() {
    let titles = ["The Orbit", "Orbit of Ash", "Orbital"];

    assert_eq!(view::completion("orb", titles), "it of Ash");
    assert_eq!(view::completion("  ORBITA", titles), "l");
    assert_eq!(view::completion("o", titles), "");
    assert_eq!(view::completion("orbit of ash", titles), "");
    assert_eq!(view::completion("ast", titles), "");
    assert_eq!(view::completion("éto", ["Étoile"]), "ile");
}

#[test]
fn a_notice_names_what_failed_and_what_was_left_out() {
    let failures = ["AniList".to_owned(), "Seerr".to_owned()];
    let skips = [SearchSkip {
        slot: SearchSlot::Servers,
        filter: "Score",
    }];

    let failed = view::notice(&failures, &[]);
    let skipped = view::notice(&[], &skips);

    assert_eq!(failed, "Could not reach AniList and Seerr.");
    assert!(skipped.ends_with("cannot be searched by score."));
    assert!(skipped.starts_with(char::is_uppercase));
    assert_eq!(view::notice(&[], &[]), "");
}

#[test]
fn every_mood_is_a_genre() {
    assert!(
        MOOD_LABELS
            .iter()
            .all(|label| super::GENRES.contains(label))
    );
}
