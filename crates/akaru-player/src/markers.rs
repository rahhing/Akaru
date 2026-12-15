use std::time::Duration;

use crate::mpv::NodeValue;

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub index: usize,
    pub title: Option<String>,
    pub start: Duration,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum MarkerKind {
    Intro,
    Recap,
    Credits,
    Preview,
    Commercial,
}

impl MarkerKind {
    pub fn skip_label(self) -> &'static str {
        match self {
            Self::Intro => "Skip intro",
            Self::Recap => "Skip recap",
            Self::Credits => "Skip credits",
            Self::Preview => "Skip preview",
            Self::Commercial => "Skip commercial",
        }
    }

    pub fn segment_title(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Recap => "Recap",
            Self::Credits => "Credits",
            Self::Preview => "Preview",
            Self::Commercial => "Commercial",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub kind: MarkerKind,
    pub start: Duration,
    pub end: Duration,
}

impl Marker {
    pub fn new(kind: MarkerKind, start: Duration, end: Duration) -> Self {
        Self { kind, start, end }
    }

    pub fn contains(&self, position: Duration) -> bool {
        position >= self.start && position < self.end
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeekSegment {
    pub start: Duration,
    pub end: Duration,
    pub title: Option<String>,
}

impl SeekSegment {
    pub fn fraction_of(&self, total: Duration) -> (f64, f64) {
        let total = total.as_secs_f64();

        if total <= 0.0 {
            return (0.0, 0.0);
        }
        (
            (self.start.as_secs_f64() / total).clamp(0.0, 1.0),
            (self.end.as_secs_f64() / total).clamp(0.0, 1.0),
        )
    }
}

pub(crate) fn parse_chapters(value: &NodeValue) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = value
        .as_array()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let start = entry.get("time")?.media_time()?;
            Some(Chapter {
                index,
                title: entry
                    .get("title")
                    .and_then(NodeValue::as_str)
                    .filter(|title| !title.is_empty())
                    .map(str::to_owned),
                start,
            })
        })
        .collect();

    chapters.sort_by_key(|chapter| chapter.start);
    chapters
}

pub fn seek_segments(
    duration: Duration,
    chapters: &[Chapter],
    markers: &[Marker],
) -> Vec<SeekSegment> {
    if duration.is_zero() {
        return Vec::new();
    }

    let mut boundaries: Vec<(Duration, Option<String>)> = if chapters.is_empty() {
        markers_as_boundaries(duration, markers)
    } else {
        chapters
            .iter()
            .map(|chapter| (chapter.start.min(duration), chapter.title.clone()))
            .collect()
    };

    if boundaries.first().is_none_or(|(start, _)| !start.is_zero()) {
        boundaries.insert(0, (Duration::ZERO, None));
    }
    boundaries.dedup_by(|later, earlier| later.0 == earlier.0);

    boundaries
        .iter()
        .enumerate()
        .map(|(index, (start, title))| SeekSegment {
            start: *start,
            end: boundaries
                .get(index + 1)
                .map_or(duration, |(next, _)| *next),
            title: title.clone(),
        })
        .filter(|segment| segment.end > segment.start)
        .collect()
}

fn markers_as_boundaries(
    duration: Duration,
    markers: &[Marker],
) -> Vec<(Duration, Option<String>)> {
    let mut sorted: Vec<&Marker> = markers
        .iter()
        .filter(|marker| marker.end > marker.start)
        .collect();

    sorted.sort_by_key(|marker| marker.start);

    let mut boundaries = Vec::new();
    let mut cursor = Duration::ZERO;

    for marker in sorted {
        let start = marker.start.max(cursor).min(duration);
        let end = marker.end.min(duration);

        if end <= start {
            continue;
        }
        if start > cursor {
            boundaries.push((cursor, None));
        }
        boundaries.push((start, Some(marker.kind.segment_title().to_owned())));
        cursor = end;
    }
    if cursor < duration && !boundaries.is_empty() {
        boundaries.push((cursor, None));
    }
    boundaries
}

pub fn active_marker(markers: &[Marker], position: Duration) -> Option<&Marker> {
    markers.iter().find(|marker| marker.contains(position))
}

pub fn next_segment_start(segments: &[SeekSegment], position: Duration) -> Option<Duration> {
    segments
        .iter()
        .map(|segment| segment.start)
        .find(|start| *start > position.saturating_add(CHAPTER_EPSILON))
}

pub fn previous_segment_start(segments: &[SeekSegment], position: Duration) -> Duration {
    segments
        .iter()
        .rev()
        .map(|segment| segment.start)
        .find(|start| start.saturating_add(PREVIOUS_CHAPTER_GRACE) < position)
        .unwrap_or(Duration::ZERO)
}

const CHAPTER_EPSILON: Duration = Duration::from_millis(250);
const PREVIOUS_CHAPTER_GRACE: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn chapter(index: usize, start: u64, title: &str) -> Chapter {
        Chapter {
            index,
            title: Some(title.into()),
            start: secs(start),
        }
    }

    #[test]
    fn invalid_chapter_times_are_skipped_without_renumbering_valid_chapters() {
        let rows = [-0.1, f64::NAN, f64::INFINITY, f64::MAX, 45.25]
            .into_iter()
            .map(|time| NodeValue::Map(vec![("time".into(), NodeValue::Double(time))]))
            .collect();
        let chapters = parse_chapters(&NodeValue::Array(rows));
        assert_eq!(chapters.len(), 2);
        assert_eq!((chapters[0].index, chapters[0].start), (0, Duration::ZERO));
        assert_eq!(
            (chapters[1].index, chapters[1].start),
            (4, Duration::from_millis(45250))
        );
    }

    #[test]
    fn chapters_become_segments_covering_the_whole_file() {
        let chapters = [
            chapter(0, 0, "Opening"),
            chapter(1, 90, "Part A"),
            chapter(2, 600, "Ending"),
        ];

        let segments = seek_segments(secs(700), &chapters, &[]);

        assert_eq!(segments.len(), 3);
        assert_eq!((segments[0].start, segments[0].end), (secs(0), secs(90)));
        assert_eq!((segments[2].start, segments[2].end), (secs(600), secs(700)));
        assert_eq!(segments[1].title.as_deref(), Some("Part A"));
    }

    #[test]
    fn a_first_chapter_after_zero_gets_a_leading_segment() {
        let segments = seek_segments(secs(100), &[chapter(0, 10, "Start")], &[]);

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].title, None);
        assert_eq!(segments[1].start, secs(10));
    }

    #[test]
    fn markers_become_chapters_when_the_file_has_none() {
        let markers = [
            Marker::new(MarkerKind::Intro, secs(30), secs(120)),
            Marker::new(MarkerKind::Credits, secs(1300), secs(1400)),
        ];

        let segments = seek_segments(secs(1420), &[], &markers);

        let starts: Vec<u64> = segments
            .iter()
            .map(|segment| segment.start.as_secs())
            .collect();
        let titles: Vec<Option<&str>> = segments
            .iter()
            .map(|segment| segment.title.as_deref())
            .collect();

        assert_eq!(starts, [0, 30, 120, 1300, 1400]);
        assert_eq!(titles, [None, Some("Intro"), None, Some("Credits"), None]);
    }

    #[test]
    fn no_chapters_and_no_markers_is_one_segment() {
        let segments = seek_segments(secs(60), &[], &[]);

        assert_eq!(
            segments,
            [SeekSegment {
                start: secs(0),
                end: secs(60),
                title: None
            }]
        );
    }

    #[test]
    fn chapter_navigation_uses_a_grace_period_backwards() {
        let segments = seek_segments(
            secs(300),
            &[
                chapter(0, 0, "A"),
                chapter(1, 100, "B"),
                chapter(2, 200, "C"),
            ],
            &[],
        );

        assert_eq!(next_segment_start(&segments, secs(100)), Some(secs(200)));
        assert_eq!(next_segment_start(&segments, secs(250)), None);
        assert_eq!(previous_segment_start(&segments, secs(101)), secs(0));
        assert_eq!(previous_segment_start(&segments, secs(150)), secs(100));
    }

    #[test]
    fn active_marker_is_half_open() {
        let markers = [Marker::new(MarkerKind::Intro, secs(30), secs(120))];

        assert!(active_marker(&markers, secs(30)).is_some());
        assert!(active_marker(&markers, secs(119)).is_some());
        assert!(active_marker(&markers, secs(120)).is_none());
    }
}
