use satra_parse::habari;

use crate::TorrentFile;

pub trait FileSelector {
    fn select<'a>(&self, files: &'a [TorrentFile]) -> Option<&'a TorrentFile>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpisodeFileSelector {
    pub season: Option<u32>,
    pub episode: u32,
}

impl FileSelector for EpisodeFileSelector {
    fn select<'a>(&self, files: &'a [TorrentFile]) -> Option<&'a TorrentFile> {
        files
            .iter()
            .filter_map(|file| self.score(file).map(|score| (score, file)))
            .max_by(|(left_score, left), (right_score, right)| {
                left_score
                    .cmp(right_score)
                    .then_with(|| right.path.cmp(&left.path))
            })
            .map(|(_, file)| file)
    }
}

impl EpisodeFileSelector {
    fn score(&self, file: &TorrentFile) -> Option<(bool, bool, u64)> {
        let basename = file.path.rsplit(['/', '\\']).next()?;
        let (stem, extension) = basename.rsplit_once('.')?;

        if !matches!(
            extension.to_ascii_lowercase().as_str(),
            "avi" | "m2ts" | "m4v" | "mkv" | "mov" | "mp4" | "mpeg" | "mpg" | "ts" | "webm" | "wmv",
        ) || stem
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|part| part.eq_ignore_ascii_case("sample"))
        {
            return None;
        }

        let metadata = habari::parse(basename);
        let exact_episode = metadata
            .episode_number
            .iter()
            .any(|number| number.parse() == Ok(self.episode));

        if !exact_episode
            && !metadata
                .episode_number_alt
                .iter()
                .any(|number| number.parse() == Ok(self.episode))
        {
            return None;
        }

        let exact_season = self.season.is_some_and(|season| {
            metadata
                .season_number
                .iter()
                .any(|number| number.parse() == Ok(season))
        });

        if self.season.is_some() && !metadata.season_number.is_empty() && !exact_season {
            return None;
        }

        Some((exact_season, exact_episode, file.size))
    }
}
