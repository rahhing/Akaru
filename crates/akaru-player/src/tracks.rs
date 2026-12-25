mod choice;
mod language;
mod loaded;

pub use choice::{
    TrackChoice, TrackPlan, TrackPreferences, TrackSelection, select_tracks, signature,
};
pub use language::{language_matches, language_name, languages};
pub(crate) use loaded::LoadedTracks;

use crate::mpv::NodeValue;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct TrackId(pub i64);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

impl TrackKind {
    fn from_mpv(kind: &str) -> Option<Self> {
        match kind {
            "video" => Some(Self::Video),
            "audio" => Some(Self::Audio),
            "sub" => Some(Self::Subtitle),
            _ => None,
        }
    }

    pub(crate) fn selector_property(self) -> &'static str {
        match self {
            Self::Video => "vid",
            Self::Audio => "aid",
            Self::Subtitle => "sid",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub demux_index: Option<i32>,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
    pub is_selected: bool,
    pub hearing_impaired: bool,
    pub is_album_art: bool,
    pub external_uri: Option<String>,
    pub channels: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<f64>,
    pub rotation: u32,
}

fn text(entry: &NodeValue, key: &str) -> Option<String> {
    entry
        .get(key)
        .and_then(NodeValue::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn flag(entry: &NodeValue, key: &str) -> bool {
    entry.get(key).and_then(NodeValue::as_bool).unwrap_or(false)
}

fn count(entry: &NodeValue, key: &str) -> Option<u32> {
    entry
        .get(key)
        .and_then(NodeValue::as_i64)
        .and_then(|value| u32::try_from(value).ok())
}

pub(crate) fn parse_track_list(value: &NodeValue) -> Vec<Track> {
    value
        .as_array()
        .iter()
        .filter_map(|entry| {
            Some(Track {
                id: TrackId(entry.get("id")?.as_i64()?),
                demux_index: entry
                    .get("ff-index")
                    .and_then(NodeValue::as_i64)
                    .and_then(|index| i32::try_from(index).ok()),
                kind: TrackKind::from_mpv(entry.get("type")?.as_str()?)?,
                title: text(entry, "title"),
                language: text(entry, "lang"),
                codec: text(entry, "codec"),
                is_default: flag(entry, "default"),
                is_forced: flag(entry, "forced"),
                is_external: flag(entry, "external"),
                is_selected: flag(entry, "selected"),
                hearing_impaired: flag(entry, "hearing-impaired"),
                is_album_art: flag(entry, "albumart") || flag(entry, "image"),
                external_uri: text(entry, "external-filename"),
                channels: count(entry, "demux-channel-count"),
                width: count(entry, "demux-w"),
                height: count(entry, "demux-h"),
                frame_rate: entry.get("demux-fps").and_then(NodeValue::as_f64),
                rotation: count(entry, "demux-rotation").unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_track_list() {
        let list = NodeValue::Array(vec![NodeValue::Map(vec![
            ("id".into(), NodeValue::Int(2)),
            ("type".into(), NodeValue::String("audio".into())),
            ("lang".into(), NodeValue::String("jpn".into())),
            ("selected".into(), NodeValue::Flag(true)),
            ("demux-channel-count".into(), NodeValue::Int(6)),
        ])]);

        let tracks = parse_track_list(&list);

        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, TrackId(2));
        assert_eq!(tracks[0].kind, TrackKind::Audio);
        assert_eq!(tracks[0].channels, Some(6));
        assert!(tracks[0].is_selected);
    }
}
