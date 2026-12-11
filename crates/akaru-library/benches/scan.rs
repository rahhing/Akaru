use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use akaru_library::{
    Candidate, CandidateFormat, CandidateIndex, Library, LibraryRoot, LibraryRootId,
    NoEpisodeMetadata, ScanMode,
};
use akaru_store::Store;
use akaru_types::{AniListId, TitleKey};

fn main() {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let workspace = tempfile::Builder::new()
        .prefix("library-bench-")
        .tempdir_in(target)
        .unwrap();
    let directory = workspace.path().join("media");
    let candidates = create_tree(&directory);
    let root = LibraryRoot::new(LibraryRootId::new("bench"), directory);
    let catalog = CandidateIndex::from_source(&candidates);

    let library = Library::new(
        Store::open(workspace.path().join("library.redb")).unwrap(),
        catalog,
        NoEpisodeMetadata,
    );
    let run = |first: bool| {
        let start = Instant::now();
        let scan = library.scan(&root, ScanMode::Incremental).unwrap();
        let elapsed = start.elapsed();

        assert_eq!(scan.discovered, 10_000);

        if first {
            assert_eq!(scan.evaluated, 10_000);
        } else {
            assert_eq!(
                (scan.evaluated, scan.updated, scan.unchanged),
                (0, 0, 10_000)
            );
        }

        elapsed
    };
    let initial = run(true);
    let mut rescans: Vec<Duration> = (0..5).map(|_| run(false)).collect();

    rescans.sort_unstable();
    println!(
        "10,000 files, disk-backed redb, initial scan {initial:.3?}, unchanged rescan median {:.3?} (range {:.3?}–{:.3?})",
        rescans[2], rescans[0], rescans[4]
    );
}

fn create_tree(directory: &Path) -> Vec<Candidate> {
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
    let mut candidates = Vec::new();

    for adjective in adjectives {
        for subject in subjects {
            let name = format!("{adjective} {subject}");
            let batch = directory.join(&name).join("Season 01");
            let id = AniListId::new(candidates.len() as u32 + 1);

            let mut candidate = Candidate::new(TitleKey::AniList(id), &name);

            candidate.format = CandidateFormat::Tv;
            candidate.season = Some(1);
            candidate.episode_count = Some(100);
            candidates.push(candidate);
            fs::create_dir_all(&batch).unwrap();

            for episode in 1..=100 {
                let name = format!(
                    "[Studio] {name} - {episode:03} [WEB 1080p HEVC AAC] [{episode:08X}].mkv"
                );

                fs::File::create(batch.join(name)).unwrap();
            }
        }
    }

    candidates
}
