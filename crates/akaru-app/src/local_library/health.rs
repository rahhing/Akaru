//! Report gaps between known episode numbers and overlapping assignments.
//! Files can be legitimate alternate cuts or encodes, never auto-delete them.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct LibraryIssue {
    pub title: String,
    pub detail: String,
    pub advice: String,
    pub duplicate: Option<LocalFileId>,
}

#[derive(Default)]
pub(super) struct Inventory {
    titles: BTreeMap<TitleKey, Series>,
    duplicates: Vec<LibraryIssue>,
}

#[derive(Default)]
struct Series {
    name: String,
    numbers: BTreeSet<u32>,
    copies: HashMap<EpisodeRef, Arc<Coverage>>,
}

struct Coverage {
    path: PathBuf,
    episodes: akaru_library::EpisodeSpan,
}

impl Inventory {
    pub(super) fn observe(&mut self, file: &LocalFile, root: &Path) {
        let Assignment::Matched {
            title, episodes, ..
        } = &file.assignment
        else {
            return;
        };
        if !matches!(file.state, FileState::Active | FileState::Locked) {
            return;
        }
        let series = self.titles.entry(title.clone()).or_default();
        if series.name.is_empty() {
            series.name = file.parsed.title.clone();
            if series.name.trim().is_empty() {
                series.name = file.path.as_path().display().to_string();
            }
        }
        let current = Arc::new(Coverage {
            path: root.join(file.path.as_path()),
            episodes: episodes.clone(),
        });
        let mut overlap = None;
        for episode in episodes.as_slice() {
            if let EpisodeRef::Main { number } = episode
                && *number > 0
            {
                series.numbers.insert(*number);
            }
            let other = series
                .copies
                .entry(episode.clone())
                .or_insert_with(|| current.clone());
            if other.path != current.path {
                overlap = Some(other.clone());
            }
        }
        if let Some(other) = overlap {
            // Hiding a partially overlapping file can remove unique episodes.
            let same = other.episodes == current.episodes;
            let (label, advice) = if same {
                (
                    "Possible duplicate",
                    "Check for alternate versions before hiding the second file.",
                )
            } else {
                (
                    "Overlapping episodes",
                    "These files cover different episode ranges. Review the matches before hiding either file.",
                )
            };
            self.duplicates.push(LibraryIssue {
                title: format!("{label} · {}", series.name),
                detail: format!("{}\n{}", other.path.display(), current.path.display()),
                advice: advice.into(),
                duplicate: same.then(|| file.id.clone()),
            });
        }
    }

    pub(super) fn issues(mut self) -> Vec<LibraryIssue> {
        for series in self.titles.into_values() {
            let gaps = gaps(&series.numbers);
            if !gaps.is_empty() {
                self.duplicates.push(LibraryIssue {
                    title:format!("Missing episodes · {}",series.name),
                    detail: format!("Not in the local index: {}",gaps.join(", ")),
                    advice:"Check unmatched files first, then rescan Library folders after adding or correcting the missing episodes.".into(),
                    duplicate:None,
                });
            }
        }
        self.duplicates
    }
}

fn gaps(numbers: &BTreeSet<u32>) -> Vec<String> {
    let mut result = Vec::new();
    for (&left, &right) in numbers.iter().zip(numbers.iter().skip(1)) {
        match right - left {
            1 => (),
            2 => result.push((left + 1).to_string()),
            _ => result.push(format!("{}–{}", left + 1, right - 1)),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_observed_interior_gaps_are_reported_without_expanding_ranges() {
        assert_eq!(
            gaps(&BTreeSet::from([5, 6, 8, 12, u32::MAX])),
            ["7", "9–11", "13–4294967294"]
        );
        assert!(gaps(&BTreeSet::from([101, 102])).is_empty());
    }
}
