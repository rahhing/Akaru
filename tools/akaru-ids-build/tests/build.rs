use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use akaru_ids::{CatalogId, CatalogQuery, Entry, SeriesEpisode, SeriesId, open_signed};
use minisign::{KeyAlgorithm, KeyPair, PublicKey};
use tempfile::tempdir;

fn build(key: &Path, path: &Path) {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let result = Command::new(env!("CARGO_BIN_EXE_akaru-ids-build"))
        .arg("--key")
        .arg(key)
        .arg("--sources-dir")
        .arg(fixtures)
        .arg("--output")
        .arg(path)
        .output()
        .unwrap();

    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn cli_merges_offline_fixtures_and_signs_canonical_payload() {
    let dir = tempdir().unwrap();
    let key = dir.path().join("signing.key");
    let payload = dir.path().join("dataset.bin");
    let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();

    fs::write(&key, keys.sk.to_box(None).unwrap().to_bytes()).unwrap();
    build(&key, &payload);

    let bytes = fs::read(&payload).unwrap();
    let signature = fs::read_to_string(dir.path().join("dataset.bin.minisig")).unwrap();

    let index = open_signed(&bytes, &signature, &keys.pk).unwrap().index();

    build(&key, &payload);

    assert_eq!(fs::read(&payload).unwrap(), bytes);

    let entry = index.lookup(&CatalogId::Kitsu(301)).next().unwrap();

    for id in [
        CatalogId::AniDb(11),
        CatalogId::AniList(101),
        CatalogId::MyAnimeList(201),
        CatalogId::AnimeNewsNetwork(401),
        CatalogId::AniSearch(501),
        CatalogId::LiveChart(601),
        CatalogId::Simkl(701),
        CatalogId::AnimeCountdown(701),
        CatalogId::AnimePlanet("synthetic-series".into()),
        CatalogId::Notify("synthetic-series".into()),
        CatalogId::TvdbSeries(1001),
        CatalogId::TmdbSeries(2001),
        CatalogId::Imdb("tt1000001".into()),
    ] {
        assert!(entry.ids.contains(&id), "{id:?}");
    }

    assert_eq!(
        index
            .lookup(&CatalogId::AniList(102))
            .next()
            .unwrap()
            .anidb(),
        Some(12)
    );
    assert_eq!(index.lookup(&CatalogId::TvdbSeries(1001)).count(), 2);
    assert_eq!(
        index
            .resolve(&CatalogQuery {
                movie: true,
                tmdb: Some(2001),
                ..CatalogQuery::default()
            })
            .entry
            .and_then(Entry::anidb),
        Some(13)
    );

    for (series, season, number, anime_id, anime_season, anime_number) in [
        (SeriesId::Tvdb(1001), 2, 15, 12, 1, 3),
        (SeriesId::Tmdb(2001), 2, 15, 12, 1, 3),
        (SeriesId::Tvdb(1001), 0, 3, 11, 0, 1),
        (SeriesId::Tvdb(1002), 4, 10, 14, 1, 1),
    ] {
        let series_episode = SeriesEpisode {
            series,
            season,
            number,
        };
        let found = index.to_anime_episode(series_episode).unwrap().anime;

        assert_eq!(
            (found.anidb, found.season, found.number),
            (anime_id, anime_season, anime_number)
        );
        assert!(index.to_series_episodes(found).contains(&series_episode));
    }

    assert_eq!(PublicKey::from_secret_key(&keys.sk).unwrap(), keys.pk);
}
