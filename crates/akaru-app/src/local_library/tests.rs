use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_library::{CandidateFormat, MatchProvenance};
use tokio::time::timeout;

use crate::{
    AniListId, App, Assignment, Candidate, EpisodeRef, EpisodeSpan, FileState, InboxGroup,
    LibraryEvent, LibraryQuery, LocalFile, MatchDecision, MemorySecretStore, ScanMode,
    ScanProgress, StartConfig, TitleKey,
};

async fn start(path: &Path) -> App {
    App::start(
        StartConfig {
            database_path: path.join("library.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .await
    .unwrap()
}

fn episode_file(root: &Path, name: &str, episode: u32) -> PathBuf {
    fs::create_dir_all(root).unwrap();

    let path = root.join(format!("{name} - {episode:02} [1080p].mkv"));

    fs::write(&path, []).unwrap();

    path
}

fn candidate(id: u32, name: &str) -> Candidate {
    let mut candidate = Candidate::new(TitleKey::AniList(AniListId::new(id)), name);

    candidate.format = CandidateFormat::Tv;
    candidate.season = Some(1);
    candidate.episode_count = Some(100);

    candidate
}

fn files(groups: &[InboxGroup]) -> Vec<&LocalFile> {
    groups
        .iter()
        .flat_map(|group| &group.items)
        .map(|item| &item.file)
        .collect()
}

#[tokio::test]
async fn roots_persist_per_profile_and_the_restored_watcher_scans_new_files() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    let owner = app.active_profile().unwrap().id;
    let other = app.create_profile("Guest".into(), None).await.unwrap().id;

    episode_file(&media, "First Signal", 1);

    let (root, scan) = app.add_library_root(media.clone()).await.unwrap();

    assert_eq!(scan.root, root.id);
    assert_eq!((scan.discovered, scan.evaluated), (1, 1));
    assert_eq!(app.match_inbox().await.unwrap().scans, [scan]);

    app.switch_profile(other.clone(), None).await.unwrap();

    assert!(app.library_roots().unwrap().is_empty());
    assert!(app.match_inbox().await.unwrap().to_review.is_empty());

    app.shutdown().await;
    drop(app);

    let app = start(directory.path()).await;

    app.switch_profile(other, None).await.unwrap();

    assert!(app.library_roots().unwrap().is_empty());

    app.switch_profile(owner, None).await.unwrap();

    let progress = app.library_scan_progress().unwrap();
    let mut updates = progress.subscribe().unwrap();

    timeout(Duration::from_secs(8), async {
        while !matches!(progress.snapshot().front(), Some(ScanProgress::Finished(restored))
            if restored.root == root.id && restored.unchanged == 1)
        {
            updates.recv().await.unwrap();
        }
    })
    .await
    .unwrap();

    let restored = app.library_roots().unwrap();
    let events = app.library_events().unwrap();
    let mut changes = events.subscribe().unwrap();
    let added = episode_file(&media, "First Signal", 2);

    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].id, root.id);
    assert_eq!(restored[0].directory, media);

    timeout(Duration::from_secs(8), async {
        loop {
            let inbox = app.match_inbox().await.unwrap();

            if let Some(file) = files(&inbox.to_review)
                .iter()
                .find(|file| file.path.as_path().file_name() == added.file_name())
                && events.snapshot().iter().any(|event| {
                    matches!(
                        event,
                        LibraryEvent::FilesChanged { root: changed, files }
                            if changed == &root.id && files.contains(&file.id)
                    )
                })
            {
                break;
            }

            changes.recv().await.unwrap();
        }
    })
    .await
    .unwrap();

    app.shutdown().await;
}

#[tokio::test]
async fn match_inbox_decisions_round_trip_across_restart() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    let first = candidate(1, "Northern Signal");
    let second = candidate(2, "Northern Signal");

    let candidates = vec![first.clone(), second.clone()];

    app.replace_library_candidates(candidates.clone());

    let paths = (1..=5)
        .map(|episode| episode_file(&media, &first.name, episode))
        .collect::<Vec<_>>();
    let (root, _) = app.add_library_root(media).await.unwrap();
    let inbox = app.match_inbox().await.unwrap();
    let original = files(&inbox.to_review);

    let [accepted, fixed, ignored, hidden, locked] = paths
        .iter()
        .map(|path| {
            original
                .iter()
                .find(|file| file.path.as_path().file_name() == path.file_name())
                .unwrap()
                .id
                .clone()
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let corrected_episode = EpisodeRef::Main { number: 12 };

    let accepted_file = app
        .review_match(accepted.clone(), MatchDecision::Accept(first.key.clone()))
        .await
        .unwrap();
    let fixed_file = app
        .review_match(
            fixed.clone(),
            MatchDecision::Fix {
                title: second.key.clone(),
                episodes: Some(EpisodeSpan::single(corrected_episode.clone())),
            },
        )
        .await
        .unwrap();
    let ignored_file = app
        .review_match(ignored, MatchDecision::Ignore)
        .await
        .unwrap();
    let hidden_file = app
        .review_match(hidden.clone(), MatchDecision::Hide)
        .await
        .unwrap();

    app.review_match(locked.clone(), MatchDecision::Accept(first.key.clone()))
        .await
        .unwrap();

    let locked_file = app
        .review_match(locked.clone(), MatchDecision::Lock)
        .await
        .unwrap();
    let inbox = app.match_inbox().await.unwrap();

    assert!(
        matches!(&accepted_file.assignment, Assignment::Matched { title, episodes, provenance: MatchProvenance::Manual { .. } }
        if title == &first.key && episodes.as_slice() == [EpisodeRef::Main { number: 1 }])
    );
    assert!(
        matches!(&fixed_file.assignment, Assignment::Matched { title, episodes, provenance: MatchProvenance::Manual { .. } }
        if title == &second.key && episodes.as_slice() == [corrected_episode])
    );
    assert_eq!(locked_file.state, FileState::Locked);
    assert_eq!(ignored_file.state, FileState::Ignored);
    assert!(inbox.to_review.is_empty());
    assert_eq!(files(&inbox.ignored), [&ignored_file]);
    assert_eq!(files(&inbox.hidden), [&hidden_file]);

    app.shutdown().await;
    drop(app);

    let app = start(directory.path()).await;

    app.replace_library_candidates(candidates);
    app.scan_library_root(root.id, ScanMode::Reevaluate)
        .await
        .unwrap();

    let inbox = app.match_inbox().await.unwrap();

    assert!(inbox.to_review.is_empty());
    assert_eq!(files(&inbox.ignored), [&ignored_file]);
    assert_eq!(files(&inbox.hidden)[0].id, hidden_file.id);

    for expected in [accepted_file, fixed_file, locked_file] {
        let id = expected.id.clone();
        let stored = app
            .review_match(id.clone(), MatchDecision::Hide)
            .await
            .unwrap();

        assert_eq!(stored, expected);

        app.review_match(id, MatchDecision::Unhide).await.unwrap();
    }

    app.review_match(hidden.clone(), MatchDecision::Unhide)
        .await
        .unwrap();

    let inbox = app.match_inbox().await.unwrap();

    assert!(inbox.hidden.is_empty());
    assert_eq!(files(&inbox.to_review)[0].id, hidden);

    app.shutdown().await;
}

#[tokio::test]
#[ignore = "10,000-file disk-backed scan benchmark"]
async fn facade_scan_and_unchanged_rescan_fit_the_library_budget() {
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let directory = tempfile::tempdir_in(target).unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    let adjectives = [
        "Amber", "Blue", "Crimson", "Distant", "Ember", "Frost", "Glass", "Hidden", "Ivory",
        "Juniper",
    ];
    let subjects = [
        "Atlas",
        "Bridge",
        "Chronicle",
        "Dispatch",
        "Express",
        "Festival",
        "Garden",
        "Harbor",
        "Island",
        "Journey",
    ];

    let candidates = adjectives
        .into_iter()
        .flat_map(|adjective| subjects.map(|subject| format!("{adjective} {subject}")))
        .zip(1..)
        .map(|(name, id)| candidate(id, &name))
        .collect::<Vec<_>>();

    for title in &candidates {
        let season = media.join(&title.name).join("Season 01");

        for episode in 1..=100 {
            episode_file(&season, &title.name, episode);
        }
    }

    app.replace_library_candidates(candidates);

    let start = Instant::now();
    let (root, initial) = app.add_library_root(media).await.unwrap();
    let initial_wall = start.elapsed();
    let start = Instant::now();
    let rescan = app
        .scan_library_root(root.id, ScanMode::Incremental)
        .await
        .unwrap();
    let rescan_wall = start.elapsed();

    println!(
        "10,000 files, initial facade scan {initial_wall:.3?} (scan {} ms), unchanged facade rescan {rescan_wall:.3?} (scan {} ms)",
        initial.elapsed_ms, rescan.elapsed_ms
    );

    assert_eq!((initial.discovered, initial.evaluated), (10_000, 10_000));
    assert_eq!((rescan.discovered, rescan.unchanged), (10_000, 10_000));
    assert_eq!((rescan.evaluated, rescan.updated), (0, 0));

    let catalog = app
        .library(LibraryQuery {
            page_size: Some(100),
            ..LibraryQuery::default()
        })
        .view()
        .snapshot();

    assert_eq!(catalog.len(), 100);
    assert!(
        catalog
            .iter()
            .all(|card| card.playable_sources.len() == 100)
    );
    assert!(initial_wall <= Duration::from_secs(20));
    assert!(rescan_wall <= Duration::from_secs(1));

    app.shutdown().await;
}

#[tokio::test]
async fn inbox_groups_duplicates_and_gaps_without_mutating_the_library() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    app.replace_library_candidates(vec![candidate(4001, "First Signal")]);
    let first = episode_file(&media, "First Signal", 1);
    let other = episode_file(&media.join("Other"), "First Signal", 1);
    let third = episode_file(&media, "First Signal", 3);
    app.add_library_root(media).await.unwrap();
    let snapshot = app.match_inbox().await.unwrap();
    assert!(
        snapshot
            .issues
            .iter()
            .any(|issue| issue.detail.ends_with(": 2"))
    );
    let key = snapshot
        .issues
        .iter()
        .find_map(|issue| issue.duplicate.clone())
        .unwrap();
    assert_eq!(app.match_inbox().await.unwrap().issues.len(), 2);
    app.review_match(key.clone(), MatchDecision::Hide)
        .await
        .unwrap();
    assert_eq!(app.match_inbox().await.unwrap().issues.len(), 1);
    app.review_match(key, MatchDecision::Unhide).await.unwrap();
    assert_eq!(app.match_inbox().await.unwrap().issues.len(), 2);
    assert!(first.exists() && other.exists() && third.exists());
    app.shutdown().await;
}

#[tokio::test]
async fn smart_shelves_require_an_existing_visible_local_copy() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    let title = candidate(4001, "First Signal");
    app.replace_library_candidates(vec![title.clone()]);
    let first = episode_file(&media, "First Signal", 1);
    let other = episode_file(&media, "First Signal", 3);
    app.add_library_root(media).await.unwrap();
    let eligible = || {
        app.shelf_candidates(true)
            .iter()
            .any(|p| p.card.key == title.key && p.local)
    };
    assert!(eligible());
    fs::remove_file(first).unwrap();
    assert!(eligible(), "a second indexed episode still exists");
    let id = app
        .local_profile()
        .unwrap()
        .visible_files(Some(&title.key))
        .unwrap()
        .into_iter()
        .find(|f| f.path.as_path().file_name() == other.file_name())
        .unwrap()
        .id;
    app.review_match(id.clone(), MatchDecision::Hide)
        .await
        .unwrap();
    assert!(!eligible());
    app.review_match(id, MatchDecision::Unhide).await.unwrap();
    assert!(eligible());
    fs::remove_file(other).unwrap();
    assert!(!eligible());
    app.shutdown().await;
}

#[tokio::test]
async fn overlapping_episode_ranges_do_not_offer_to_hide_unique_episodes() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = start(directory.path()).await;
    let title = candidate(4001, "First Signal");
    app.replace_library_candidates(vec![title.clone()]);
    episode_file(&media, "First Signal", 1);
    episode_file(&media, "First Signal", 3);
    app.add_library_root(media).await.unwrap();
    let files = app
        .local_profile()
        .unwrap()
        .visible_files(Some(&title.key))
        .unwrap();
    assert_eq!(files.len(), 2);
    for (file, first) in files.into_iter().zip([1, 2]) {
        let span = EpisodeSpan::try_from(vec![
            EpisodeRef::Main { number: first },
            EpisodeRef::Main { number: first + 1 },
        ])
        .unwrap();
        app.review_match(
            file.id,
            MatchDecision::Fix {
                title: title.key.clone(),
                episodes: Some(span),
            },
        )
        .await
        .unwrap();
    }
    let snapshot = app.match_inbox().await.unwrap();
    assert_eq!(snapshot.issues.len(), 1);
    assert!(snapshot.issues[0].duplicate.is_none());
    assert!(snapshot.issues[0].title.starts_with("Overlapping episodes"));
    app.shutdown().await;
}
