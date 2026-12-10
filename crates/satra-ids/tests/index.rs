use minisign::{KeyAlgorithm, KeyPair};
use satra_ids::{
    AnimeEpisode, CatalogId, CatalogQuery, Dataset, DatasetCache, DatasetError, Entry, EntryKind,
    EpisodeRule, EpisodeRuleKind, ProgressScope, REFRESH_INTERVAL, SeriesEpisode, SeriesId,
    open_signed, sign,
};

fn entry(anidb: u32, season: Option<u16>) -> Entry {
    Entry {
        ids: vec![
            CatalogId::AniDb(anidb),
            CatalogId::AniList(anidb + 100),
            CatalogId::TvdbSeries(55),
        ],
        kind: EntryKind::Tv,
        tvdb_season: season,
        ..Entry::default()
    }
}

fn rule(anidb: u32, anime_season: u16, kind: EpisodeRuleKind) -> EpisodeRule {
    EpisodeRule {
        series: SeriesId::Tvdb(55),
        series_season: 2,
        anidb,
        anidb_season: anime_season,
        kind,
    }
}

fn episode(number: u16) -> SeriesEpisode {
    SeriesEpisode {
        series: SeriesId::Tvdb(55),
        season: 2,
        number,
    }
}

#[test]
fn explicit_range_and_season_offsets_resolve_in_both_directions() {
    let index = Dataset::new(
        vec![entry(1, Some(2)), entry(2, Some(2))],
        vec![
            rule(1, 1, EpisodeRuleKind::SeasonDefault { offset: 0 }),
            rule(
                2,
                1,
                EpisodeRuleKind::Range {
                    start: 1,
                    end: Some(12),
                    offset: 12,
                },
            ),
            rule(2, 1, EpisodeRuleKind::Explicit { from: 6, to: 5 }),
        ],
    )
    .index();

    assert_eq!(
        index.to_anime_episode(episode(5)).unwrap().anime,
        AnimeEpisode {
            anidb: 2,
            season: 1,
            number: 6
        }
    );
    assert_eq!(
        index.to_anime_episode(episode(15)).unwrap().anime,
        AnimeEpisode {
            anidb: 2,
            season: 1,
            number: 3
        }
    );
    assert_eq!(
        index.to_anime_episode(episode(2)).unwrap().anime,
        AnimeEpisode {
            anidb: 1,
            season: 1,
            number: 2
        }
    );
    assert_eq!(
        index.to_series_episodes(AnimeEpisode {
            anidb: 2,
            season: 1,
            number: 6
        }),
        [episode(5)].into()
    );
    assert_eq!(
        index
            .lookup(&CatalogId::AniList(102))
            .next()
            .unwrap()
            .anidb(),
        Some(2)
    );
}

#[test]
fn ambiguous_same_priority_mappings_do_not_guess() {
    let index = Dataset::new(
        vec![entry(1, Some(2)), entry(2, Some(2))],
        vec![
            rule(1, 1, EpisodeRuleKind::Explicit { from: 3, to: 4 }),
            rule(2, 1, EpisodeRuleKind::Explicit { from: 1, to: 4 }),
        ],
    )
    .index();

    assert!(index.to_anime_episode(episode(4)).is_none());
    assert!(
        index
            .to_series_episodes(AnimeEpisode {
                anidb: 2,
                season: 1,
                number: 1
            })
            .is_empty()
    );
    assert!(
        index
            .resolve(&CatalogQuery {
                tvdb: Some(55),
                season: Some(2),
                episode: Some(4),
                ..CatalogQuery::default()
            })
            .entry
            .is_none()
    );
}

#[test]
fn hama_applies_in_season_one_and_unmapped_cours_remain_unmapped() {
    let index = Dataset::new(vec![entry(1, Some(1)), entry(2, Some(2))], vec![]).index();
    let mut query = CatalogQuery {
        hama_anidb: Some(1),
        tvdb: Some(55),
        season: Some(1),
        episode: Some(5),
        ..CatalogQuery::default()
    };

    assert_eq!(index.resolve(&query).entry.and_then(Entry::anidb), Some(1));

    query.season = Some(2);

    let second = index.resolve(&query);

    assert_eq!(second.entry.and_then(Entry::anidb), Some(2));
    assert_eq!(second.progress_scope, Some(ProgressScope::Season));

    query.season = Some(3);

    assert!(index.resolve(&query).entry.is_none());
}

#[test]
fn specials_stay_addressable_without_a_list_progress_claim() {
    let index = Dataset::new(
        vec![entry(1, Some(2))],
        vec![rule(1, 0, EpisodeRuleKind::Explicit { from: 1, to: 5 })],
    )
    .index();
    let result = index.resolve(&CatalogQuery {
        tvdb: Some(55),
        season: Some(2),
        episode: Some(5),
        ..CatalogQuery::default()
    });

    assert_eq!(result.episode.unwrap().anime.season, 0);
    assert_eq!(result.entry, None);
    assert_eq!(result.progress_scope, None);
}

#[test]
fn movie_lookup_uses_the_tmdb_movie_namespace() {
    let index = Dataset::new(
        vec![
            Entry {
                ids: vec![CatalogId::TmdbSeries(12), CatalogId::TvdbSeries(55)],
                kind: EntryKind::Tv,
                ..Entry::default()
            },
            Entry {
                ids: vec![CatalogId::TmdbMovie(12)],
                kind: EntryKind::Movie,
                ..Entry::default()
            },
        ],
        vec![],
    )
    .index();
    let result = index.resolve(&CatalogQuery {
        movie: true,
        tmdb: Some(12),
        tvdb: Some(55),
        ..CatalogQuery::default()
    });

    assert_eq!(result.entry.unwrap().kind, EntryKind::Movie);
}

#[test]
fn rejects_mutated_payload_and_wrong_key() {
    let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let wrong = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let dataset = Dataset::new(vec![entry(1, Some(2))], vec![]);

    let signed = sign(&dataset, &keys.sk).unwrap();
    let signature = std::str::from_utf8(&signed.signature).unwrap();

    assert_eq!(
        open_signed(&signed.payload, signature, &keys.pk).unwrap(),
        dataset
    );
    assert!(matches!(
        open_signed(&signed.payload, signature, &wrong.pk),
        Err(DatasetError::Verify(_))
    ));

    let mut mutated = signed.payload;

    mutated[0] ^= 1;

    assert!(matches!(
        open_signed(&mutated, signature, &keys.pk),
        Err(DatasetError::Verify(_))
    ));
}

#[test]
fn cache_keeps_the_last_verified_index_and_reuses_etags_daily() {
    let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let bundled = sign(&Dataset::new(vec![entry(1, Some(2))], vec![]), &keys.sk).unwrap();
    let refreshed = sign(&Dataset::new(vec![entry(2, Some(2))], vec![]), &keys.sk).unwrap();

    let mut cache = DatasetCache::from_snapshot(
        &bundled.payload,
        std::str::from_utf8(&bundled.signature).unwrap(),
        keys.pk,
    )
    .unwrap();
    let now = std::time::Instant::now();

    let refresh = cache.begin_refresh(now).unwrap();

    assert_eq!(refresh.if_none_match(), None);

    refresh
        .install(
            &refreshed.payload,
            std::str::from_utf8(&refreshed.signature).unwrap(),
            Some("v2".into()),
        )
        .unwrap();

    assert!(cache.begin_refresh(now).is_none());
    assert!(cache.index().lookup(&CatalogId::AniDb(2)).next().is_some());

    let refresh = cache.begin_refresh(now + REFRESH_INTERVAL).unwrap();

    assert_eq!(refresh.if_none_match(), Some("v2"));
    assert!(
        refresh
            .install(&bundled.payload, "malformed", Some("v3".into()))
            .is_err()
    );
    assert!(cache.index().lookup(&CatalogId::AniDb(2)).next().is_some());
    assert_eq!(
        cache
            .begin_refresh(now + 2 * REFRESH_INTERVAL)
            .unwrap()
            .if_none_match(),
        Some("v2")
    );
}
