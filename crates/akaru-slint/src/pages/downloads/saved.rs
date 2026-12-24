use akaru_app::{App, DownloadItemMetadata, DownloadJob, DownloadMediaKind, Payload, TitleKey};

use super::place;
use crate::text;

pub(super) fn group_key(job: &DownloadJob) -> String {
    if is_web_video(job) || job.metadata.media_kind.is_reading() {
        return job.global_key.clone();
    }

    job.metadata
        .series_title
        .clone()
        .unwrap_or_else(|| job.global_key.clone())
}

pub(super) struct SavedEntry {
    pub(super) is_web_video: bool,
    pub(super) title: Option<TitleKey>,
    pub(super) cover: Option<String>,
}

impl SavedEntry {
    pub(super) fn of(jobs: &[DownloadJob], app: &App) -> Self {
        let first = &jobs[0];

        Self {
            is_web_video: is_web_video(first),
            title: first
                .metadata
                .server_item()
                .or_else(|| first.canonical_title.clone()),
            cover: jobs.iter().find_map(|job| app.saved_poster(job)),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Label {
    pub(super) title: String,
    pub(super) detail: String,
}

impl Label {
    pub(super) fn of(jobs: &[DownloadJob]) -> Self {
        let first = &jobs[0];

        if is_web_video(first) {
            Self::of_web_video(&first.metadata)
        } else {
            Self::of_group(&first.metadata, jobs.len())
        }
    }

    fn of_web_video(video: &DownloadItemMetadata) -> Self {
        Self::new(
            &video.title,
            text::joined([video.series_title.as_deref(), video.quality()]),
        )
    }

    fn of_group(first: &DownloadItemMetadata, count: usize) -> Self {
        let place = place(first);

        let detail = match first.media_kind {
            DownloadMediaKind::MangaChapter | DownloadMediaKind::Book => first.title.clone(),
            DownloadMediaKind::Episode if count > 1 => format!("{count} episodes"),
            _ if count > 1 => format!("{count} saved items"),
            _ => text::joined([Some(place.as_str()), first.quality()]),
        };

        Self::new(first.series_title.as_ref().unwrap_or(&first.title), detail)
    }

    fn new(title: &str, detail: String) -> Self {
        Self {
            title: title.to_owned(),
            detail: if detail.is_empty() {
                "Saved".to_owned()
            } else {
                detail
            },
        }
    }
}

fn is_web_video(job: &DownloadJob) -> bool {
    matches!(job.payload, Payload::WebVideo(_))
}

#[cfg(test)]
mod tests {
    use akaru_app::ServerItemId;

    use super::*;

    fn item(kind: DownloadMediaKind, title: &str, series: Option<&str>) -> DownloadItemMetadata {
        DownloadItemMetadata {
            title: title.to_owned(),
            series_title: series.map(str::to_owned),
            media_kind: kind,
            season: None,
            episode: None,
            chapter: None,
            year: None,
            duration_ms: None,
            server_id: None,
            server_item_id: None,
            library_id: None,
            library_title: None,
            media_source_id: None,
            quality_label: Some("720p · 720p".to_owned()),
        }
    }

    fn label(title: &str, detail: &str) -> Label {
        Label {
            title: title.to_owned(),
            detail: detail.to_owned(),
        }
    }

    #[test]
    fn a_saved_episode_says_which_one_it_is() {
        let episode = DownloadItemMetadata {
            season: Some(2),
            episode: Some(3),
            server_item_id: Some(ServerItemId::new("s2e3")),
            ..item(
                DownloadMediaKind::Episode,
                "Rust and Roses",
                Some("Lanterns"),
            )
        };

        let alone = Label::of_group(&episode, 1);
        let with_others = Label::of_group(&episode, 27);

        assert_eq!(alone, label("Lanterns", "Season 2 · Episode 3 · 720p"));
        assert_eq!(with_others, label("Lanterns", "27 episodes"));
    }

    #[test]
    fn only_a_server_knows_the_season() {
        let torrent = DownloadItemMetadata {
            season: Some(1),
            episode: Some(3),
            ..item(
                DownloadMediaKind::Episode,
                "Rust and Roses",
                Some("Lanterns Season 2"),
            )
        };

        assert_eq!(
            Label::of_group(&torrent, 1),
            label("Lanterns Season 2", "Episode 3 · 720p")
        );
    }

    #[test]
    fn a_film_a_chapter_and_a_web_video_have_their_own_labels() {
        let film = item(DownloadMediaKind::Movie, "Harbor", None);
        let unknown = DownloadItemMetadata {
            quality_label: None,
            ..film.clone()
        };
        let chapter = item(DownloadMediaKind::MangaChapter, "Chapter 4", Some("Ink"));
        let video = item(
            DownloadMediaKind::Movie,
            "How ink is made",
            Some("Paper Lab"),
        );

        assert_eq!(Label::of_group(&film, 1), label("Harbor", "720p"));
        assert_eq!(Label::of_group(&unknown, 1), label("Harbor", "Saved"));
        assert_eq!(Label::of_group(&chapter, 1), label("Ink", "Chapter 4"));
        assert_eq!(
            Label::of_web_video(&video),
            label("How ink is made", "Paper Lab · 720p")
        );
    }
}
