use std::sync::Arc;

use akaru_anilist::{MediaKind as AniListKind, MediaSort};
use akaru_secrets::MemorySecretStore;

use super::{
    conditions::{
        Country, LibraryChoice, ReleaseFormat, ReleaseSeason, ReleaseStatus, SearchArea,
        SearchConditions, SearchSort, SourceMaterial, Span, Wish,
    },
    filters::{FILTERS, FilterId, SearchFacets},
    normalize, rank,
    stage::{HitIdentity, SearchShelf, SearchSlot, Stage, StageHit, arrange, title_stage_hit},
};
use crate::{
    AniListId, App, ArtworkSet, Availability, Card, LocalFileId, StartConfig, TitleKey, TitleKind,
    media::MediaOptions,
};

struct Title {
    id: u32,
    name: &'static str,
    aliases: &'static [&'static str],
    kind: TitleKind,
    owned: bool,
    popularity: u32,
}

const TITLES: &[Title] = &[
    title(1, "Attack on Titan", &["Shingeki no Kyojin"], 900_000),
    title(
        2,
        "Attack on Titan Season 2",
        &["Shingeki no Kyojin 2"],
        600_000,
    ),
    title(3, "Attack on Titan: Junior High", &[], 50_000),
    title(4, "Titania", &["Taitania"], 4_000),
    title(
        5,
        "Fullmetal Alchemist",
        &["Hagane no Renkinjutsushi"],
        400_000,
    ),
    title(6, "Fullmetal Alchemist: Brotherhood", &[], 800_000),
    title(7, "Spy x Family", &["SPY×FAMILY"], 500_000),
    title(8, "Your Name.", &["Kimi no Na wa."], 700_000),
    title(9, "Monster", &[], 300_000),
    title(10, "Monster Musume", &[], 350_000),
    title(
        11,
        "Interview with Monster Girls",
        &["Demi-chan wa Kataritai"],
        200_000,
    ),
];

const fn title(
    id: u32,
    name: &'static str,
    aliases: &'static [&'static str],
    popularity: u32,
) -> Title {
    Title {
        id,
        name,
        aliases,
        kind: TitleKind::Anime,
        owned: false,
        popularity,
    }
}

fn hit(query: &str, title: &Title) -> StageHit {
    let card = Card {
        key: TitleKey::AniList(AniListId::new(title.id)),
        title: title.name.to_owned(),
        kind: title.kind,
        year: 2020,
        score: Some(80),
        artwork: ArtworkSet::default(),
        genres: Vec::new(),
        episode_count: 12,
        watched: false,
        progress: None,
        playable_sources: if title.owned {
            vec![Availability::LocalFile(LocalFileId::new("episode"))]
        } else {
            Vec::new()
        },
        server_copy: None,
        episode: None,
    };
    let rank = rank(
        &normalize(query),
        title.name,
        title.aliases.iter().copied(),
        &mut String::new(),
    );

    StageHit {
        popularity: title.popularity,
        ..title_stage_hit(card, rank)
    }
}

fn found(query: &str, owned: &[u32]) -> Vec<StageHit> {
    TITLES
        .iter()
        .map(|title| {
            hit(
                query,
                &Title {
                    owned: owned.contains(&title.id),
                    ..*title
                },
            )
        })
        .filter(|hit| hit.rank < 4)
        .collect()
}

fn best(query: &str, owned: &[u32]) -> String {
    let answers = [(SearchSlot::Anime, Some(found(query, owned)))];

    Stage::compose(&answers, &Stage::default())
        .best
        .map(|hit| hit.hit.title().to_owned())
        .unwrap_or_default()
}

fn names(hits: &[StageHit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.hit.title()).collect()
}

fn facets() -> SearchFacets {
    SearchFacets {
        genres: ["Action", "Fantasy", "Horror", "Romance"]
            .map(str::to_owned)
            .to_vec(),
        tags: ["Magic", "School"].map(str::to_owned).to_vec(),
        areas: SearchArea::ALL.to_vec(),
        lists: true,
        this_year: 2026,
        ..Default::default()
    }
}

fn sentence(conditions: &SearchConditions) -> String {
    conditions
        .sentence(&facets())
        .into_iter()
        .map(|part| part.text)
        .collect()
}

#[test]
fn the_exact_title_wins_then_the_library_then_popularity() {
    assert_eq!(best("attack on titan", &[]), "Attack on Titan");
    assert_eq!(best("attack on titan", &[2]), "Attack on Titan");
    assert_eq!(best("shingeki no kyojin", &[]), "Attack on Titan");
    assert_eq!(best("attack on", &[]), "Attack on Titan");
    assert_eq!(best("attack on", &[2]), "Attack on Titan Season 2");
    assert_eq!(best("fullmetal alchemist", &[6]), "Fullmetal Alchemist");
    assert_eq!(best("fullmetal", &[]), "Fullmetal Alchemist: Brotherhood");
    assert_eq!(best("fullmetal", &[5]), "Fullmetal Alchemist");
    assert_eq!(best("monster", &[10, 11]), "Monster");
    assert_eq!(best("monster mu", &[11]), "Monster Musume");
    assert_eq!(best("your name", &[]), "Your Name.");
    assert_eq!(best("kimi no na wa", &[]), "Your Name.");
}

#[test]
fn late_answers_append_without_moving_what_is_shown() {
    let anime = found("monster", &[]);
    let owned = found("monster", &[11])
        .into_iter()
        .filter(|hit| hit.owned)
        .collect::<Vec<_>>();

    let first = Stage::compose(
        &[
            (SearchSlot::Library, Some(owned.clone())),
            (SearchSlot::Anime, None),
            (SearchSlot::Manga, None),
        ],
        &Stage::default(),
    );

    assert!(first.waiting);
    assert_eq!(
        first.best.as_ref().unwrap().hit.title(),
        "Interview with Monster Girls"
    );
    assert!(first.shelves.is_empty());

    let second = Stage::compose(
        &[
            (SearchSlot::Library, Some(owned)),
            (SearchSlot::Anime, Some(anime)),
            (SearchSlot::Manga, None),
        ],
        &first,
    );

    assert_eq!(second.best.as_ref().unwrap().hit.title(), "Monster");
    assert_eq!(names(&second.library), ["Interview with Monster Girls"]);
    assert_eq!(second.shelves.len(), 1);
    assert_eq!(second.shelves[0].shelf, SearchShelf::Anime);
    assert_eq!(names(&second.shelves[0].hits), ["Monster Musume"]);
}

#[test]
fn groups_wait_for_the_groups_above_them() {
    let book = Title {
        kind: TitleKind::Manga,
        ..title(70, "Monster", &[], 100_000)
    };
    let mut manga = hit("monster", &book);

    manga.identity = HitIdentity::Manga(AniListId::new(70));

    let stage = Stage::compose(
        &[
            (SearchSlot::Library, Some(Vec::new())),
            (SearchSlot::Anime, None),
            (SearchSlot::Manga, Some(vec![manga.clone(), manga])),
        ],
        &Stage::default(),
    );

    assert!(stage.shelves.is_empty());
    assert!(stage.waiting);
}

#[test]
fn one_title_from_two_places_becomes_one_card() {
    let owned = found("monster", &[9]);
    let popular = found("monster", &[]);

    let all = arrange(
        &SearchConditions {
            query: "monster".to_owned(),
            ..Default::default()
        },
        &[],
        owned.into_iter().chain(popular).collect(),
    );

    assert_eq!(all.len(), 3);
    assert!(all[0].owned);
    assert_eq!(all[0].popularity, 300_000);
}

#[test]
fn a_new_page_never_repeats_or_moves_shown_cards() {
    let conditions = SearchConditions {
        sort: SearchSort::Title,
        ..Default::default()
    };
    let shown = arrange(&conditions, &[], found("monster", &[]));

    let more = arrange(
        &conditions,
        &shown,
        found("monster", &[])
            .into_iter()
            .chain(found("titania", &[]))
            .collect(),
    );

    assert_eq!(
        names(&shown),
        ["Interview with Monster Girls", "Monster", "Monster Musume"]
    );
    assert_eq!(names(&more), ["Titania"]);
}

#[test]
fn the_sentence_reads_well_with_none_one_and_many_conditions() {
    let mut conditions = SearchConditions::default();

    assert_eq!(sentence(&conditions), "Everything");

    conditions.enter(SearchArea::Anime);

    assert_eq!(sentence(&conditions), "Anime");

    conditions.genres.set("Fantasy", Wish::With);

    assert_eq!(sentence(&conditions), "Anime with Fantasy");

    conditions.genres.set("Action", Wish::With);
    conditions.genres.set("Horror", Wish::Without);
    conditions.statuses = vec![ReleaseStatus::Finished];
    conditions.years = Span {
        from: Some(2018),
        to: Some(2024),
    };
    conditions.score.from = Some(80);
    conditions.library = Some(LibraryChoice::Missing);

    assert_eq!(
        sentence(&conditions),
        "Finished anime with Fantasy and Action, without Horror, from 2018 to 2024, scored 80 or more, not in my library"
    );
}

#[test]
fn every_condition_can_be_said_and_taken_away_again() {
    let mut conditions = SearchConditions {
        area: SearchArea::Anime,
        ..Default::default()
    };

    conditions.genres.set("Action", Wish::With);
    conditions.tags.set("Magic", Wish::Without);
    conditions.years.from = Some(2010);
    conditions.season = Some(ReleaseSeason::Fall);
    conditions.formats = vec![ReleaseFormat::Tv, ReleaseFormat::Ova];
    conditions.statuses = vec![ReleaseStatus::Finished, ReleaseStatus::Releasing];
    conditions.parts.to = Some(26);
    conditions.minutes.from = Some(20);
    conditions.score.from = Some(70);
    conditions.material = vec![SourceMaterial::LightNovel];
    conditions.countries = vec![Country::Japan];
    conditions.watched = Some(false);
    conditions.downloaded = Some(true);

    let active = conditions.active(&facets());
    let said = conditions.sentence(&facets());

    for chip in &active {
        assert!(
            said.iter()
                .any(|part| part.filter == Some(chip.id) && part.key.as_ref() == Some(&chip.key)),
            "{} is missing from the sentence",
            chip.label
        );
    }

    let count = active.len();

    for (index, chip) in active.into_iter().enumerate() {
        conditions.remove(chip.id, &chip.key);

        assert_eq!(conditions.active(&facets()).len(), count - index - 1);
    }

    assert!(!conditions.is_filtered());
    assert_eq!(conditions.area, SearchArea::Anime);
}

#[test]
fn filters_reach_the_request_or_stop_a_source_that_cannot_answer() {
    let mut conditions = SearchConditions {
        area: SearchArea::Anime,
        sort: SearchSort::Score,
        ..Default::default()
    };

    conditions.genres.set("Action", Wish::With);
    conditions.genres.set("Horror", Wish::Without);
    conditions.score.from = Some(75);
    conditions.minutes.to = Some(30);
    conditions.countries = vec![Country::Japan];

    let request = conditions.browse(AniListKind::Anime, false);

    assert_eq!(request.genres, ["Action"]);
    assert_eq!(request.excluded_genres, ["Horror"]);
    assert_eq!(request.minimum_score, Some(75));
    assert_eq!(request.minutes.most, Some(30));
    assert_eq!(request.countries, ["JP"]);
    assert_eq!(request.sort, [MediaSort::ScoreDesc]);
    assert!(!request.is_adult);

    assert!(conditions.unanswered(SearchSlot::Anime).is_none());
    assert_eq!(
        conditions.unanswered(SearchSlot::Library),
        Some("Episode length in minutes")
    );
}

#[tokio::test]
async fn a_chosen_format_only_asks_the_catalogs_that_have_it() {
    let directory = tempfile::tempdir().unwrap();
    let app = App::start_internal(
        StartConfig {
            database_path: directory.path().join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await
    .unwrap();

    let asked = |formats: &[ReleaseFormat]| {
        let conditions = SearchConditions {
            formats: formats.to_vec(),
            ..Default::default()
        };

        app.search_slots(&conditions)
    };

    let everything = asked(&[]);
    let series = asked(&[ReleaseFormat::Tv]);
    let comics = asked(&[ReleaseFormat::Manga]);
    let both = asked(&[ReleaseFormat::Tv, ReleaseFormat::Manga]);
    let query = |area| {
        app.search_slots(&SearchConditions {
            area,
            query: "A book of winter".into(),
            ..Default::default()
        })
    };

    assert!(everything.contains(&SearchSlot::Anime) && everything.contains(&SearchSlot::Manga));
    assert!(series.contains(&SearchSlot::Anime) && !series.contains(&SearchSlot::Manga));
    assert!(comics.contains(&SearchSlot::Manga) && !comics.contains(&SearchSlot::Anime));
    assert!(both.contains(&SearchSlot::Anime) && both.contains(&SearchSlot::Manga));

    assert!(!everything.contains(&SearchSlot::WebNovels));
    assert!(query(SearchArea::Everything).contains(&SearchSlot::WebNovels));
    assert!(query(SearchArea::Novels).contains(&SearchSlot::WebNovels));
    assert!(!query(SearchArea::Manga).contains(&SearchSlot::WebNovels));
    assert!(!query(SearchArea::Anime).contains(&SearchSlot::WebNovels));

    app.shutdown().await;
}

#[test]
fn filters_that_do_not_fit_a_kind_fold_away() {
    let fits = |area, id| {
        let conditions = SearchConditions {
            area,
            ..Default::default()
        };

        FILTERS
            .iter()
            .find(|spec| spec.id == id)
            .unwrap()
            .fits(&conditions, &facets())
    };

    assert!(fits(SearchArea::Anime, FilterId::Season));
    assert!(!fits(SearchArea::Manga, FilterId::Season));
    assert!(fits(SearchArea::Manga, FilterId::Parts));
    assert!(!fits(SearchArea::Films, FilterId::Parts));
    assert!(!fits(SearchArea::Music, FilterId::Genre));
    assert!(!fits(SearchArea::Anime, FilterId::Adult));
}

#[test]
fn a_library_title_counts_as_owned_before_its_episodes_are_known() {
    let found = found("monster", &[]).remove(0);
    let card = found.card().unwrap();

    assert!(card.playable_sources.is_empty());

    assert!(LibraryChoice::Owned.fits(card, true));
    assert!(!LibraryChoice::Missing.fits(card, true));
    assert!(!LibraryChoice::Device.fits(card, true));

    assert!(!LibraryChoice::Owned.fits(card, false));
    assert!(LibraryChoice::Missing.fits(card, false));
}
