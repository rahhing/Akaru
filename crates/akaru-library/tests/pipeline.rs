use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_ids::CatalogId;
use akaru_library::{
    Assignment, Candidate, CandidateFormat, CandidateIndex, CandidateRelation, EpisodeFormula,
    EpisodeMetadata, EpisodeNumbering, EpisodeSpan, FileFingerprint, FileState, FileStateKind,
    HintSource, JournalState, Library, LibraryRoot, LibraryRootId, MatchProvenance, MatchRule,
    MatchRuleId, NoEpisodeMetadata, OrganizeError, OrganizeTemplate, PollingReason, RelationKind,
    ReviewAction, ReviewReason, RuleAction, RuleTarget, ScanMode, WatchMode, WatchSettings,
};
use akaru_store::Store;
use akaru_types::{AniListId, CreditlessKind, EpisodeRef, SpecialCode, TitleKey};
use tempfile::TempDir;

fn fixture() -> TempDir {
    let tests = Path::new(env!("CARGO_TARGET_TMPDIR")).join("library-tests");

    fs::create_dir_all(&tests).unwrap();

    let tests = fs::canonicalize(tests).unwrap();

    tempfile::Builder::new()
        .prefix("test-")
        .tempdir_in(tests)
        .unwrap()
}

fn write(root: &Path, path: &str, data: impl AsRef<[u8]>) -> PathBuf {
    let destination = root.join(path);

    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&destination, data).unwrap();

    destination
}

fn root(directory: &Path) -> LibraryRoot {
    LibraryRoot::new(LibraryRootId::new("anime"), directory)
}

fn title(id: u32) -> TitleKey {
    TitleKey::AniList(AniListId::new(id))
}

fn series(id: u32, name: &str, count: u32) -> Candidate {
    let mut candidate = Candidate::new(title(id), name);

    candidate.format = CandidateFormat::Tv;
    candidate.episode_count = Some(count);

    candidate
}

fn engine(candidates: Vec<Candidate>) -> Library {
    Library::new(
        Store::in_memory().unwrap(),
        CandidateIndex::from_source(&candidates),
        NoEpisodeMetadata,
    )
}

fn assert_match(assignment: &Assignment, key: TitleKey, expected: &[EpisodeRef]) {
    match assignment {
        Assignment::Matched {
            title, episodes, ..
        } => {
            assert_eq!(title, &key);
            assert_eq!(episodes.as_slice(), expected);
        }
        other => panic!("expected match for {key:?}, got {other:?}"),
    }
}

fn file_named<'a>(
    files: &'a [akaru_library::LocalFile],
    path: &str,
) -> &'a akaru_library::LocalFile {
    files
        .iter()
        .find(|file| file.path.as_path() == Path::new(path))
        .unwrap()
}

#[test]
fn discovery_diff_and_persistence_across_reopen() {
    let temp = fixture();
    let folder = temp.path().join("anime");

    write(&folder, ".akaruignore", "excluded/\n*.tmp.mkv\n");
    write(&folder, ".seaignore", "skip.mkv\n");
    write(&folder, "excluded/Lantern Atlas - 03.mkv", []);
    write(&folder, "skip.mkv", []);
    write(&folder, ".hidden/Lantern Atlas - 02.mkv", []);
    write(&folder, ".hidden-file.mp4", []);
    write(&folder, "Lantern Atlas - 03.tmp.mkv", []);
    write(&folder, "Lantern Atlas - 02.srt", []);

    let film = write(&folder, "Lantern Atlas - 01.MKV", []);

    #[cfg(unix)]
    std::os::unix::fs::symlink(&film, folder.join("linked.mkv")).unwrap();

    let root = root(&folder);
    let db = temp.path().join("library.redb");
    let candidates = || CandidateIndex::from_source(&vec![series(1, "Lantern Atlas", 12)]);

    let id = {
        let library = Library::new(Store::open(&db).unwrap(), candidates(), NoEpisodeMetadata);
        let changes = library.subscribe();
        let report = library.scan(&root, ScanMode::Incremental).unwrap();

        assert_eq!(
            (report.discovered, report.evaluated, report.updated),
            (1, 1, 1)
        );

        let files = library.files_for_title(&title(1)).unwrap();

        assert_match(
            &files[0].assignment,
            title(1),
            &[EpisodeRef::Main { number: 1 }],
        );

        assert!(matches!(
            changes.try_recv().unwrap(),
            akaru_library::LibraryEvent::FilesChanged { files: ids, .. } if ids.as_ref() == [files[0].id.clone()]
        ));

        files[0].id.clone()
    };
    let library = Library::new(Store::open(&db).unwrap(), candidates(), NoEpisodeMetadata);
    let report = library.scan(&root, ScanMode::Incremental).unwrap();

    assert_eq!(
        (report.unchanged, report.evaluated, report.updated),
        (1, 0, 0)
    );

    fs::write(&film, "changed fingerprint").unwrap();

    assert_eq!(
        library
            .scan(&root, ScanMode::Incremental)
            .unwrap()
            .evaluated,
        1
    );
    assert_eq!(library.file(&id).unwrap().unwrap().fingerprint.size, 19);

    library.review(&id, ReviewAction::Lock).unwrap();
    fs::rename(&folder, temp.path().join("offline")).unwrap();

    let report = library.scan(&root, ScanMode::Incremental).unwrap();

    assert!(report.offline);
    assert_eq!(report.newly_missing, 1);
    assert_eq!(
        library.files_in_state(FileStateKind::Missing).unwrap()[0].id,
        id
    );

    fs::rename(temp.path().join("offline"), &folder).unwrap();
    library.scan(&root, ScanMode::Incremental).unwrap();

    assert_eq!(library.file(&id).unwrap().unwrap().state, FileState::Locked);
    assert!(
        library
            .files_in_state(FileStateKind::Missing)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn extensions_and_non_utf_filenames_are_preserved() {
    let temp = fixture();
    let directory = temp.path();
    #[cfg(target_os = "linux")]
    let name = {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        Path::new(OsStr::from_bytes(b"Lantern Atlas - 01 [\xff].mkv"))
    };
    #[cfg(not(target_os = "linux"))]
    let name = Path::new("Lantern Atlas - 01 [å].mkv");

    fs::write(directory.join(name), []).unwrap();

    let root = root(directory);
    let library = engine(vec![series(1, "Lantern Atlas", 12)]);

    library.scan(&root, ScanMode::Incremental).unwrap();

    let files = library.files_for_root(&root.id).unwrap();

    assert_eq!(files[0].path.as_path(), name);
    assert_eq!(
        library
            .scan(&root, ScanMode::Incremental)
            .unwrap()
            .unchanged,
        1
    );
}

#[test]
fn episode_spans_extras_movies_and_inherited_seasons() {
    let temp = fixture();
    let root = root(temp.path());
    let mut first = series(1, "Lantern Atlas", 12);
    let mut second = series(2, "Lantern Atlas 2nd Season", 12);
    let mut movie = Candidate::new(title(3), "Summer Wars");
    let mut ova = Candidate::new(title(4), "Crimson Archive");

    first.season = Some(1);
    second.season = Some(2);
    movie.format = CandidateFormat::Movie;
    ova.format = CandidateFormat::Ova;

    let cases: [(&str, u32, Vec<EpisodeRef>); 7] = [
        (
            "Lantern Atlas/Season 02/04.mkv",
            2,
            vec![EpisodeRef::Main { number: 4 }],
        ),
        (
            "Lantern Atlas - S01E01-E03.mkv",
            1,
            (1..=3).map(|number| EpisodeRef::Main { number }).collect(),
        ),
        (
            "Lantern Atlas - S00E05.mkv",
            1,
            vec![EpisodeRef::Special {
                code: SpecialCode::new("s00e5"),
            }],
        ),
        (
            "Lantern Atlas - 00.mkv",
            1,
            vec![EpisodeRef::Main { number: 0 }],
        ),
        (
            "Lantern Atlas/Extras/NCED 2.mkv",
            1,
            vec![EpisodeRef::Creditless {
                kind: CreditlessKind::Ending,
                index: 2,
            }],
        ),
        ("Summer Wars [BD 1080p].mkv", 3, vec![EpisodeRef::Movie]),
        (
            "Crimson Archive - OVA 2.mkv",
            4,
            vec![EpisodeRef::Special {
                code: SpecialCode::new("ova2"),
            }],
        ),
    ];

    for (path, _, _) in &cases {
        write(temp.path(), path, []);
    }
    write(temp.path(), "Lantern Atlas - 02.5.mkv", []);
    write(temp.path(), "Lantern Atlas - 999.mkv", []);

    let library = engine(vec![first, second, movie, ova]);

    library.scan(&root, ScanMode::Incremental).unwrap();

    let files = library.files_for_root(&root.id).unwrap();

    for (path, expected_title, episodes) in cases {
        let file = file_named(&files, path);

        assert_match(&file.assignment, title(expected_title), &episodes);
    }

    assert!(matches!(
        file_named(&files, "Lantern Atlas - 02.5.mkv").assignment,
        Assignment::NeedsReview {
            reason: ReviewReason::InvalidEpisodeNumber,
            ..
        }
    ));
    assert!(matches!(
        file_named(&files, "Lantern Atlas - 999.mkv").assignment,
        Assignment::NeedsReview {
            reason: ReviewReason::EpisodeOutsideLayout,
            ..
        }
    ));
}

struct FixtureNumbering;

impl EpisodeMetadata for FixtureNumbering {
    fn numbering(&self, key: &TitleKey) -> Option<EpisodeNumbering> {
        if *key == title(2) {
            return Some(EpisodeNumbering {
                episode_count: Some(12),
                absolute_offset: Some(12),
                sequel: None,
            });
        }

        None
    }
}

#[test]
fn absolute_episodes_follow_cours_but_spans_crossing_titles_need_review() {
    let temp = fixture();
    let root = root(temp.path());
    let mut first = series(1, "Eighty-Six Lanterns", 12);
    let second = series(2, "Eighty-Six Lanterns Part 2", 12);

    first.relations.push(CandidateRelation {
        kind: RelationKind::Sequel,
        title: title(2),
    });

    let library = Library::new(
        Store::in_memory().unwrap(),
        CandidateIndex::from_source(&vec![first, second]),
        FixtureNumbering,
    );

    write(temp.path(), "Main/Eighty-Six Lanterns - 15-17.mkv", []);
    write(temp.path(), "Split/Eighty-Six Lanterns - 12-13.mkv", []);
    write(
        temp.path(),
        "Sequel/Eighty-Six Lanterns Part 2 - 20.mkv",
        [],
    );
    library.scan(&root, ScanMode::Incremental).unwrap();

    let files = library.files_for_root(&root.id).unwrap();

    assert_match(
        &file_named(&files, "Main/Eighty-Six Lanterns - 15-17.mkv").assignment,
        title(2),
        &(3..=5)
            .map(|number| EpisodeRef::Main { number })
            .collect::<Vec<_>>(),
    );
    assert_match(
        &file_named(&files, "Sequel/Eighty-Six Lanterns Part 2 - 20.mkv").assignment,
        title(2),
        &[EpisodeRef::Main { number: 8 }],
    );

    assert!(matches!(
        file_named(&files, "Split/Eighty-Six Lanterns - 12-13.mkv").assignment,
        Assignment::NeedsReview {
            reason: ReviewReason::CrossTitleSpan,
            ..
        }
    ));
}

#[test]
fn hints_rules_and_manual_protection_have_defined_priority() {
    let temp = fixture();
    let root = root(temp.path());
    let mut tvdb = series(3, "Other Name", 12);

    tvdb.ids.push(CatalogId::TvdbSeries(123));

    let mut imdb = series(5, "Rare Name", 12);

    imdb.ids.push(CatalogId::Imdb("tt123456".to_owned()));

    let library = engine(vec![series(1, "Lantern Atlas", 12), tvdb, imdb]);

    let download = write(temp.path(), "download/Lantern Atlas - 01.mkv", []);

    write(
        temp.path(),
        "download/.akaru.toml",
        "[title]\nanilist = 4\n",
    );
    write(temp.path(), "pinned/.akaru.toml", "[title]\nanilist = 70\n");
    write(temp.path(), "pinned/Subfolder/02.mkv", []);
    write(temp.path(), "plex/.plexmatch", "TVDBID: 123\n");
    write(temp.path(), "plex/Other Name - 03.mkv", []);
    write(temp.path(), "nfo/arc.mkv", []);
    write(
        temp.path(),
        "nfo/arc.nfo",
        "<episodedetails><uniqueid type=\"imdb\">tt123456</uniqueid><season>1</season><episode>4</episode><endepisode>5</endepisode></episodedetails>",
    );
    write(temp.path(), "rule/Lantern Atlas - 01.mkv", []);

    library
        .record_download_hint(
            FileFingerprint::read(download).unwrap(),
            title(2),
            EpisodeSpan::single(EpisodeRef::Main { number: 7 }),
        )
        .unwrap();

    let ignore = MatchRule {
        id: MatchRuleId(1),
        target: RuleTarget::Path,
        pattern: "rule/**".to_owned(),
        action: RuleAction::Ignore,
    };
    let assign = MatchRule {
        id: MatchRuleId(2),
        target: RuleTarget::Name,
        pattern: "Lantern Atlas - 01.mkv".to_owned(),
        action: RuleAction::Match {
            title: title(1),
            episodes: EpisodeFormula::Offset(2),
        },
    };

    library.insert_rule(0, ignore.clone()).unwrap();

    let rule = MatchRule {
        pattern: "rule/**".to_owned(),
        target: RuleTarget::Path,
        ..assign
    };

    library.insert_rule(1, rule.clone()).unwrap();
    library.scan(&root, ScanMode::Incremental).unwrap();

    let files = library.files_for_root(&root.id).unwrap();

    let hints = [
        (
            "download/Lantern Atlas - 01.mkv",
            2,
            7,
            HintSource::Download,
        ),
        ("pinned/Subfolder/02.mkv", 70, 2, HintSource::FolderPin),
        ("plex/Other Name - 03.mkv", 3, 3, HintSource::PlexMatch),
        ("nfo/arc.mkv", 5, 4, HintSource::Nfo),
    ];

    for (path, key, number, source) in hints {
        let file = file_named(&files, path);
        let expected = if source == HintSource::Nfo {
            vec![
                EpisodeRef::Main { number },
                EpisodeRef::Main { number: number + 1 },
            ]
        } else {
            vec![EpisodeRef::Main { number }]
        };

        assert_match(&file.assignment, title(key), &expected);

        assert!(
            matches!(file.assignment, Assignment::Matched { provenance: MatchProvenance::Hint { source: found }, .. } if found == source)
        );
    }

    let rule_file = file_named(&files, "rule/Lantern Atlas - 01.mkv");

    assert_eq!(rule_file.state, FileState::Ignored);

    library.replace_rules(vec![rule, ignore]).unwrap();
    library.scan(&root, ScanMode::Incremental).unwrap();

    let rule_file = library.file(&rule_file.id).unwrap().unwrap();

    assert_match(
        &rule_file.assignment,
        title(1),
        &[EpisodeRef::Main { number: 3 }],
    );

    let pinned = file_named(&files, "pinned/Subfolder/02.mkv");

    library.review(&pinned.id, ReviewAction::Lock).unwrap();
    write(
        temp.path(),
        "pinned/.akaru.toml",
        "[title]\nanilist = 700\n",
    );

    library.scan(&root, ScanMode::Incremental).unwrap();

    assert_eq!(
        library
            .file(&pinned.id)
            .unwrap()
            .unwrap()
            .assignment
            .title(),
        Some(&title(70))
    );

    library.review(&pinned.id, ReviewAction::Reopen).unwrap();

    assert_eq!(
        library
            .file(&pinned.id)
            .unwrap()
            .unwrap()
            .assignment
            .title(),
        Some(&title(700))
    );
}

#[test]
fn inbox_accept_choose_and_ignore_update_indexes() {
    let temp = fixture();
    let root = root(temp.path());
    let library = engine(vec![
        series(1, "Lantern Atlas", 12),
        series(2, "Lantern Atlas", 12),
    ]);

    write(temp.path(), "folder/Lantern Atlas - 01.mkv", []);
    write(temp.path(), "folder/Unknown Show - 02.mkv", []);
    library.scan(&root, ScanMode::Incremental).unwrap();

    let inbox = library.inbox(&root.id).unwrap();
    let items = &inbox[Path::new("folder")];
    let files: Vec<_> = items.iter().map(|item| item.file.clone()).collect();
    let uncertain = file_named(&files, "folder/Lantern Atlas - 01.mkv");
    let unknown = file_named(&files, "folder/Unknown Show - 02.mkv");

    let Assignment::NeedsReview { candidates, .. } = &uncertain.assignment else {
        panic!("{uncertain:?}");
    };

    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.title.clone())
            .collect::<Vec<_>>(),
        vec![title(1), title(2)]
    );

    let accepted = library
        .review(&uncertain.id, ReviewAction::Accept { title: title(2) })
        .unwrap();

    assert_match(
        &accepted.assignment,
        title(2),
        &[EpisodeRef::Main { number: 1 }],
    );

    library
        .review(
            &unknown.id,
            ReviewAction::Choose {
                title: title(8),
                episodes: Some(EpisodeSpan::single(EpisodeRef::Main { number: 9 })),
            },
        )
        .unwrap();
    library.review(&unknown.id, ReviewAction::Ignore).unwrap();

    assert!(library.inbox(&root.id).unwrap().is_empty());
    assert_eq!(
        library.files_for_title(&title(2)).unwrap()[0].id,
        uncertain.id
    );
    assert_eq!(
        library.files_in_state(FileStateKind::Ignored).unwrap()[0].id,
        unknown.id
    );
}

#[test]
fn organize_previews_relocates_and_undoes_the_same_record() {
    let temp = fixture();
    let folder = temp.path().join("anime");
    let destination = temp.path().join("organized");
    let root = root(&folder);
    let target_root = LibraryRoot::new(LibraryRootId::new("archive"), &destination);
    let library = engine(vec![series(1, "Lantern Atlas", 12)]);
    let original = write(&folder, "[Studio] Lantern Atlas - 01.mkv", "payload");

    fs::create_dir(&destination).unwrap();
    library.scan(&root, ScanMode::Incremental).unwrap();

    let file = library.files_for_root(&root.id).unwrap().remove(0);
    let template = OrganizeTemplate::new(
        "{title}/Season {season}/{title} - S{season:02}E{episode:02} [{group}].{ext}",
    )
    .unwrap();

    let preview = library
        .preview_organize(&file.id, &target_root, "Lantern Atlas", &template)
        .unwrap();
    let target = destination.join("Lantern Atlas/Season 1/Lantern Atlas - S01E01 [Studio].mkv");

    assert_eq!(preview.source(), original);
    assert_eq!(preview.destination(), target);
    assert!(!target.parent().unwrap().exists());

    let journal = library.organize(&preview).unwrap();

    assert_eq!(journal.state, JournalState::Applied);
    assert_eq!(journal.blake3, *blake3::hash(b"payload").as_bytes());
    assert_eq!(fs::read(&target).unwrap(), b"payload");
    assert!(!original.exists());
    assert!(library.files_for_root(&root.id).unwrap().is_empty());
    assert_eq!(
        library.files_for_root(&target_root.id).unwrap()[0].id,
        file.id
    );

    assert_eq!(
        library.undo_organize(journal.id).unwrap().state,
        JournalState::Undone
    );
    assert_eq!(
        library.undo_organize(journal.id).unwrap().state,
        JournalState::Undone
    );
    assert_eq!(fs::read(&original).unwrap(), b"payload");
    assert!(!target.exists());
    assert_eq!(library.files_for_title(&title(1)).unwrap()[0].id, file.id);
}

#[test]
fn organize_rejects_stale_preview_and_existing_targets() {
    let temp = fixture();
    let root = root(temp.path());
    let library = engine(vec![series(1, "Lantern Atlas", 12)]);
    let original = write(temp.path(), "Lantern Atlas - 01.mkv", b"before");

    library.scan(&root, ScanMode::Incremental).unwrap();

    let file = library.files_for_root(&root.id).unwrap().remove(0);
    let template = OrganizeTemplate::new("Sorted/{title} - {episode:02}.{ext}").unwrap();

    let preview = library
        .preview_organize(&file.id, &root, "Lantern Atlas", &template)
        .unwrap();

    let collision = write(temp.path(), "Sorted/Lantern Atlas - 01.mkv", b"existing");

    assert!(
        matches!(library.organize(&preview), Err(OrganizeError::DestinationExists(path)) if path == collision)
    );
    assert_eq!(fs::read(&collision).unwrap(), b"existing");

    fs::remove_file(collision).unwrap();

    fs::write(&original, b"changed media").unwrap();

    assert!(
        matches!(library.organize(&preview), Err(OrganizeError::StaleFile(id)) if id == file.id)
    );
    assert!(library.organize_journal().unwrap().is_empty());
}

fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);

    while !ready() {
        assert!(
            Instant::now() < deadline,
            "watch did not reach expected state"
        );

        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn recursive_watch_handles_new_folders() {
    let temp = fixture();
    let root = root(temp.path());
    let library = Arc::new(engine(vec![series(1, "Lantern Atlas", 12)]));

    let watch = library
        .watch(
            root.clone(),
            WatchSettings {
                debounce: Duration::from_millis(40),
                poll_interval: Duration::from_secs(30),
                polling_only: false,
            },
        )
        .unwrap();

    until(|| watch.mode() == WatchMode::Events);

    fs::create_dir(temp.path().join("new")).unwrap();
    until(|| library.files_for_root(&root.id).unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(150));

    write(temp.path(), "new/Lantern Atlas - 01.mkv", []);
    until(|| library.files_for_title(&title(1)).unwrap().len() == 1);
}

#[test]
fn a_resting_watch_notices_nothing_until_it_is_refreshed() {
    let temp = fixture();
    let root = root(temp.path());
    let library = Arc::new(engine(vec![series(1, "Lantern Atlas", 12)]));

    let watch = library
        .watch(
            root,
            WatchSettings {
                debounce: Duration::from_millis(40),
                poll_interval: Duration::from_millis(70),
                polling_only: false,
            },
        )
        .unwrap();

    until(|| watch.mode() == WatchMode::Events);

    assert!(watch.rest());

    std::thread::sleep(Duration::from_millis(300));
    write(temp.path(), "Lantern Atlas - 01.mkv", []);
    std::thread::sleep(Duration::from_millis(400));

    assert!(library.files_for_title(&title(1)).unwrap().is_empty());
    assert!(watch.refresh());

    until(|| library.files_for_title(&title(1)).unwrap().len() == 1);
}

#[test]
fn polling_tracks_offline_and_reconnected_shares() {
    let temp = fixture();
    let share = temp.path().join("share");

    fs::create_dir(&share).unwrap();

    let root = root(&share);
    let library = Arc::new(engine(vec![series(1, "Lantern Atlas", 12)]));

    let watch = library
        .watch(
            root.clone(),
            WatchSettings {
                debounce: Duration::from_millis(40),
                poll_interval: Duration::from_millis(70),
                polling_only: true,
            },
        )
        .unwrap();

    until(|| {
        watch.mode()
            == WatchMode::Polling {
                reason: PollingReason::ConfiguredShare,
            }
    });

    write(&share, "Lantern Atlas - 01.mkv", []);
    until(|| library.files_for_title(&title(1)).unwrap().len() == 1);

    let away = temp.path().join("away");

    fs::rename(&share, &away).unwrap();
    until(|| {
        watch.mode()
            == WatchMode::Polling {
                reason: PollingReason::RootUnavailable,
            }
            && library
                .files_in_state(FileStateKind::Missing)
                .unwrap()
                .len()
                == 1
    });

    fs::rename(&away, &share).unwrap();

    assert!(watch.refresh());

    until(|| {
        watch.mode()
            == WatchMode::Polling {
                reason: PollingReason::ConfiguredShare,
            }
            && library.files_in_state(FileStateKind::Active).unwrap().len() == 1
    });
}

#[test]
fn incremental_consensus_rechecks_only_the_changed_file_and_retracts_conflicts() {
    let temp = fixture();
    let root = root(temp.path());
    let mut original = series(1, "The Blue Hour", 12);
    let mut remake = series(2, "The Blue Hour", 12);

    original.year = Some(2004);
    remake.year = Some(2024);

    let library = engine(vec![original, remake]);

    write(temp.path(), "Mixed/The Blue Hour (2004) - 01.mkv", []);
    write(temp.path(), "Mixed/The Blue Hour (2004) - 02.mkv", []);
    write(temp.path(), "Mixed/The Blue Hour - 03.mkv", []);

    library.scan(&root, ScanMode::Incremental).unwrap();

    let files = library.files_for_root(&root.id).unwrap();
    let doubtful = file_named(&files, "Mixed/The Blue Hour - 03.mkv");

    assert!(matches!(
        doubtful.assignment,
        Assignment::Matched { provenance: MatchProvenance::Automatic { ref breakdown, .. }, .. }
            if breakdown.folder_consensus == 4
    ));

    let conflict = write(temp.path(), "Mixed/The Blue Hour (2024) - 04.mkv", []);
    let report = library.scan(&root, ScanMode::Incremental).unwrap();

    assert_eq!(
        (report.evaluated, report.unchanged, report.updated),
        (1, 3, 4)
    );
    assert!(matches!(
        library.file(&doubtful.id).unwrap().unwrap().assignment,
        Assignment::NeedsReview {
            reason: ReviewReason::FolderConflict,
            ..
        }
    ));

    fs::remove_file(conflict).unwrap();

    let report = library.scan(&root, ScanMode::Incremental).unwrap();

    assert_eq!((report.evaluated, report.newly_missing), (0, 1));
    assert_eq!(
        library
            .file(&doubtful.id)
            .unwrap()
            .unwrap()
            .assignment
            .title(),
        Some(&title(1))
    );
}
