use std::{collections::BTreeMap, fs, path::PathBuf};

use akaru_library::{
    Assignment, Candidate, CandidateFormat, CandidateIndex, Library, LibraryRoot, LibraryRootId,
    MatchTier, NoEpisodeMetadata, ScanMode,
};
use akaru_store::Store;
use akaru_types::{AniListId, CreditlessKind, EpisodeRef, SpecialCode, TitleKey};

struct Label {
    tier: MatchTier,
    title: Option<TitleKey>,
    episodes: Option<Vec<EpisodeRef>>,
}

fn key(id: u32) -> TitleKey {
    TitleKey::AniList(AniListId::new(id))
}

fn number(text: &str) -> Option<u32> {
    text.parse().ok().filter(|&value| value != 0)
}

fn fixtures() -> (Vec<Candidate>, BTreeMap<PathBuf, Label>) {
    let mut candidates = include_str!("fixtures/catalog.tsv")
        .lines()
        .map(|line| {
            let columns: Vec<_> = line.split('\t').collect();
            let mut candidate = Candidate::new(key(columns[0].parse().unwrap()), columns[1]);

            candidate.format = match columns[2] {
                "tv" => CandidateFormat::Tv,
                "movie" => CandidateFormat::Movie,
                "ova" => CandidateFormat::Ova,
                "special" => CandidateFormat::Special,
                format => panic!("unknown fixture format {format}"),
            };
            candidate.episode_count = number(columns[3]);
            candidate.season = number(columns[4]);
            candidate.part = number(columns[5]);
            candidate.year = number(columns[6]);
            candidate.aliases = columns[7]
                .split('|')
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .collect();

            candidate
        })
        .collect::<Vec<_>>();
    let mut labels = include_str!("fixtures/corpus.tsv")
        .lines()
        .map(|line| {
            let columns: Vec<_> = line.split('\t').collect();
            let tier = match columns[0] {
                "A" => MatchTier::Automatic,
                "R" => MatchTier::Review,
                "U" => MatchTier::Unmatched,
                tier => panic!("unknown fixture tier {tier}"),
            };

            (
                PathBuf::from(columns[3]),
                Label {
                    tier,
                    title: number(columns[1]).map(key),
                    episodes: episodes(columns[2]),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();

    synthetic(&mut candidates, &mut labels);

    (candidates, labels)
}

fn episodes(label: &str) -> Option<Vec<EpisodeRef>> {
    if label == "?" {
        return None;
    }

    if label == "movie" {
        return Some(vec![EpisodeRef::Movie]);
    }

    for (prefix, kind) in [
        ("op", CreditlessKind::Opening),
        ("ed", CreditlessKind::Ending),
    ] {
        if let Some(index) = label.strip_prefix(prefix) {
            return Some(vec![EpisodeRef::Creditless {
                kind,
                index: index.parse().unwrap(),
            }]);
        }
    }

    if label.starts_with("ova") || label.starts_with("s00e") {
        return Some(vec![EpisodeRef::Special {
            code: SpecialCode::new(label),
        }]);
    }

    let (first, last) = label.split_once('-').unwrap_or((label, label));

    Some(
        (first.parse::<u32>().unwrap()..=last.parse().unwrap())
            .map(|number| EpisodeRef::Main { number })
            .collect(),
    )
}

fn synthetic(candidates: &mut Vec<Candidate>, labels: &mut BTreeMap<PathBuf, Label>) {
    for (index, name) in include_str!("fixtures/synthetic-series.txt")
        .lines()
        .enumerate()
    {
        let id = (index as u32) * 2 + 1000;
        let mut first = Candidate::new(key(id), name);
        let mut sequel = Candidate::new(key(id + 1), format!("{name} 2nd Season"));

        first.format = CandidateFormat::Tv;
        first.season = Some(1);
        first.episode_count = Some(12);
        sequel.format = CandidateFormat::Tv;
        sequel.season = Some(2);
        sequel.episode_count = Some(12);
        sequel.aliases.push(name.to_owned());

        candidates.extend([first, sequel]);

        for (path, title, references) in [
            (
                format!("[Studio] {name} - 01 (1080p) [010ABCD0].mkv"),
                id,
                "1",
            ),
            (
                format!("[Group]_{name}_-_02v2_[1280x720_H.264_FLAC].mkv").replace(' ', "_"),
                id,
                "2",
            ),
            (
                format!(
                    "{}.S01E03.1080p.WEB-DL.x264-GROUP.mkv",
                    name.replace(' ', ".")
                ),
                id,
                "3",
            ),
            ("Season 01/[Studio] E04 [720p].mkv".to_string(), id, "4"),
            ("Season 1/05.mp4".to_string(), id, "5"),
            ("Season 02/Episode 06.mkv".to_string(), id + 1, "6"),
            (format!("{name} - S02E07E08.mkv"), id + 1, "7-8"),
            (format!("{name} - 09-11 [BD 1080p].mkv"), id, "9-11"),
            (format!("Extras/{name} - S00E01.mkv"), id, "s00e1"),
            (format!("Extras/{name} - NCOP2.mkv"), id, "op2"),
            (format!("Extras/{name} - NCED.mkv"), id, "ed1"),
        ] {
            labels.insert(
                PathBuf::from(format!("Synthetic/{name}/{path}")),
                Label {
                    tier: MatchTier::Automatic,
                    title: Some(key(title)),
                    episodes: episodes(references),
                },
            );
        }

        for path in [
            format!("{name} - 10.5.mkv"),
            format!("{name} - 99.mkv"),
            format!("{name} - S04E03.mkv"),
        ] {
            labels.insert(
                PathBuf::from(format!("Synthetic/{name}/Needs review/{path}")),
                Label {
                    tier: MatchTier::Review,
                    title: Some(key(id)),
                    episodes: None,
                },
            );
        }
    }
}

fn tier_index(tier: MatchTier) -> usize {
    match tier {
        MatchTier::Automatic => 0,
        MatchTier::Review => 1,
        MatchTier::Unmatched => 2,
    }
}

#[derive(Default)]
struct Metrics {
    expected: usize,
    predicted: usize,
    correct: usize,
}

impl Metrics {
    fn precision(&self) -> f64 {
        self.correct as f64 / self.predicted as f64
    }

    fn recall(&self) -> f64 {
        self.correct as f64 / self.expected as f64
    }
}

#[test]
fn labeled_release_corpus_maintains_automatic_precision() {
    let fixture = tempfile::Builder::new()
        .prefix("library-corpus-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    let media = fixture.path().join("media");
    let (candidates, labels) = fixtures();

    for path in labels.keys() {
        let file = media.join(path);

        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::File::create(file).unwrap();
    }

    let root = LibraryRoot::new(LibraryRootId::new("quality"), &media);
    let library = Library::new(
        Store::in_memory().unwrap(),
        CandidateIndex::from_source(&candidates),
        NoEpisodeMetadata,
    );

    let scan = library.scan(&root, ScanMode::Incremental).unwrap();
    let mut metrics: [Metrics; 3] = Default::default();
    let mut drift = Vec::new();

    assert_eq!(scan.discovered, labels.len());

    for file in library.files_for_root(&root.id).unwrap() {
        let label = &labels[file.path.as_path()];
        let predicted = file.assignment.tier();
        let content_correct = match &file.assignment {
            Assignment::Matched {
                title, episodes, ..
            } => {
                label.title.as_ref() == Some(title)
                    && label
                        .episodes
                        .as_ref()
                        .is_none_or(|expected| expected == episodes.as_slice())
            }
            Assignment::NeedsReview { candidates, .. } => {
                label.title.as_ref().is_none_or(|expected| {
                    candidates
                        .iter()
                        .any(|candidate| &candidate.title == expected)
                })
            }
            Assignment::Unmatched { .. } => label.title.is_none(),
        };
        let observed = tier_index(predicted);

        metrics[tier_index(label.tier)].expected += 1;
        metrics[observed].predicted += 1;

        if predicted == label.tier && content_correct {
            metrics[observed].correct += 1;
        } else {
            drift.push(format!(
                "{:?}: labeled {:?} {:?} {:?}, got {:?}",
                file.path.as_path(),
                label.tier,
                label.title,
                label.episodes,
                file.assignment
            ));
        }
    }

    println!(
        "{} names across {} catalog records",
        labels.len(),
        candidates.len()
    );
    for (label, metric) in ["automatic", "review", "unmatched"]
        .into_iter()
        .zip(&metrics)
    {
        println!(
            "{label}: {:4} predicted, {:4} labeled, {:4} correct, precision {:.2}%, recall {:.2}%",
            metric.predicted,
            metric.expected,
            metric.correct,
            metric.precision() * 100.0,
            metric.recall() * 100.0
        );
    }
    for error in &drift {
        eprintln!("{error}");
    }

    assert!(
        metrics[0].precision() >= 0.995,
        "automatic precision must reach 99.5%"
    );
    assert!(
        metrics[0].recall() >= 0.85,
        "the precision gate needs meaningful automatic coverage"
    );
}
