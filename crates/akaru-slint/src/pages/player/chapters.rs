//! Present provider marker intervals alongside embedded chapters without
//! altering mpv's chapter indices or deriving skip targets from free text.
use std::time::Duration;

use akaru_player::markers::{Marker, SeekSegment, active_marker};

#[derive(Debug)]
pub(super) struct Span {
    pub start: Duration,
    pub end: Duration,
    pub label: String,
    pub cue: bool,
}

pub(super) fn timeline(
    segments: &[SeekSegment],
    markers: &[Marker],
    duration: Duration,
) -> Vec<Span> {
    if duration.is_zero() {
        return vec![];
    }

    let mut edges = vec![Duration::ZERO, duration];

    edges.extend(segments.iter().map(|s| s.start).filter(|&t| t < duration));
    for marker in markers {
        if marker.start < marker.end && marker.start < duration {
            edges.extend([marker.start, marker.end.min(duration)]);
        }
    }
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .map(|pair| {
            let start = pair[0];
            let end = pair[1];
            let chapter = segments
                .partition_point(|s| s.start <= start)
                .checked_sub(1)
                .and_then(|i| segments.get(i))
                .filter(|s| start < s.end)
                .and_then(|s| s.title.as_deref())
                .map(str::trim)
                .unwrap_or_default();
            let marker = active_marker(markers, start);

            let label = match marker.map(|m| m.kind.segment_title()) {
                Some(name) if !chapter.is_empty() && !name.eq_ignore_ascii_case(chapter) => {
                    format!("{name} · {chapter}")
                }
                Some(name) => name.to_owned(),
                None => chapter.to_owned(),
            };
            Span {
                start,
                end,
                label,
                cue: marker.is_some(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use akaru_player::markers::MarkerKind;

    use super::*;

    #[test]
    fn embedded_chapters_retain_both_edges_of_real_markers() {
        let t = Duration::from_secs;
        let chapters = [
            SeekSegment {
                start: t(0),
                end: t(100),
                title: Some("Part A".into()),
            },
            SeekSegment {
                start: t(100),
                end: t(200),
                title: Some("Part B".into()),
            },
        ];
        let cues = [
            Marker::new(MarkerKind::Credits, t(180), t(220)),
            Marker::new(MarkerKind::Intro, t(20), t(30)),
            Marker::new(MarkerKind::Recap, t(0), t(20)),
            Marker::new(MarkerKind::Preview, t(140), t(130)),
        ];

        let spans = timeline(&chapters, &cues, t(200));

        assert_eq!(
            spans
                .iter()
                .map(|s| (s.start.as_secs(), s.end.as_secs(), s.label.as_str(), s.cue))
                .collect::<Vec<_>>(),
            [
                (0, 20, "Recap · Part A", true),
                (20, 30, "Intro · Part A", true),
                (30, 100, "Part A", false),
                (100, 180, "Part B", false),
                (180, 200, "Credits · Part B", true)
            ]
        );
    }

    #[test]
    fn chapter_titles_alone_never_enable_skipping() {
        let t = Duration::from_secs;
        let chapter = SeekSegment {
            start: t(0),
            end: t(60),
            title: Some("Intro".into()),
        };

        let spans = timeline(&[chapter], &[], t(60));

        assert!(!spans[0].cue);
        assert!(timeline(&[], &[], t(0)).is_empty());
    }
}
