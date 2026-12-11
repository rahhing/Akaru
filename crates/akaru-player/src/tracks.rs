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
            })
        })
        .collect()
}

const LANGUAGE_VARIANTS: &[&[&str]] = &[
    &["en", "eng"],
    &["ja", "jpn", "jp"],
    &["de", "deu", "ger"],
    &["fr", "fra", "fre"],
    &["es", "spa"],
    &["it", "ita"],
    &["pt", "por"],
    &["ru", "rus"],
    &["zh", "zho", "chi"],
    &["ko", "kor"],
    &["nl", "nld", "dut"],
    &["sv", "swe"],
    &["no", "nor", "nob", "nb"],
    &["da", "dan"],
    &["fi", "fin"],
    &["pl", "pol"],
    &["cs", "ces", "cze"],
    &["tr", "tur"],
    &["ar", "ara"],
    &["he", "heb"],
    &["hi", "hin"],
    &["th", "tha"],
    &["vi", "vie"],
    &["id", "ind"],
    &["uk", "ukr"],
    &["el", "ell", "gre"],
    &["hu", "hun"],
    &["ro", "ron", "rum"],
    &["fa", "fas", "per"],
    &["ms", "msa", "may"],
];

fn base_code(language: &str) -> String {
    language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn language_matches(track_language: Option<&str>, preferred: &str) -> bool {
    let Some(track_language) = track_language else {
        return false;
    };

    if track_language.eq_ignore_ascii_case(preferred) {
        return true;
    }

    let track = base_code(track_language);
    let wanted = base_code(preferred);
    track == wanted
        || LANGUAGE_VARIANTS
            .iter()
            .any(|group| group.contains(&track.as_str()) && group.contains(&wanted.as_str()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubtitleMode {
    ContainerDefault,
    Off,
    ForcedOnly,
    Always,
    Smart,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackPreferences {
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub subtitle_mode: SubtitleMode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CarriedTrack {
    pub kind: TrackKind,
    pub id: Option<TrackId>,
    pub title: Option<String>,
    pub language: Option<String>,
    pub disabled: bool,
}

impl CarriedTrack {
    pub fn from_track(track: &Track) -> Self {
        Self {
            kind: track.kind,
            id: Some(track.id),
            title: track.title.clone(),
            language: track.language.clone(),
            disabled: false,
        }
    }

    pub fn disabled(kind: TrackKind) -> Self {
        Self {
            kind,
            id: None,
            title: None,
            language: None,
            disabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackChoice {
    Keep,
    Select(TrackId),
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackSelection {
    pub audio: TrackChoice,
    pub subtitle: TrackChoice,
}

fn of_kind(tracks: &[Track], kind: TrackKind) -> Vec<&Track> {
    tracks
        .iter()
        .filter(|track| track.kind == kind && !track.is_album_art)
        .collect()
}

fn match_carried<'a>(candidates: &[&'a Track], carried: &CarriedTrack) -> Option<&'a Track> {
    let identical = candidates.iter().find(|track| {
        Some(track.id) == carried.id
            && track.title == carried.title
            && track.language == carried.language
    });

    if let Some(track) = identical {
        return Some(track);
    }

    let mut best: Option<&Track> = None;
    let mut best_tier = 0;

    for track in candidates {
        if track.language != carried.language {
            continue;
        }

        let tier = if track.title == carried.title { 2 } else { 1 };
        if tier > best_tier {
            best_tier = tier;
            best = Some(track);
        }
    }
    best
}

fn by_language<'a>(candidates: &[&'a Track], language: Option<&str>) -> Option<&'a Track> {
    let language = language?;
    candidates
        .iter()
        .copied()
        .find(|track| language_matches(track.language.as_deref(), language))
}

pub fn select_tracks(
    tracks: &[Track],
    preferences: &TrackPreferences,
    carried: &[CarriedTrack],
) -> TrackSelection {
    let audio_tracks = of_kind(tracks, TrackKind::Audio);
    let subtitle_tracks = of_kind(tracks, TrackKind::Subtitle);

    let carried_audio = carried.iter().find(|track| track.kind == TrackKind::Audio);
    let carried_subtitle = carried
        .iter()
        .find(|track| track.kind == TrackKind::Subtitle);

    let audio = carried_audio
        .and_then(|carried| match_carried(&audio_tracks, carried))
        .or_else(|| by_language(&audio_tracks, preferences.audio_language.as_deref()));
    let audio_choice = audio.map_or(TrackChoice::Keep, |track| TrackChoice::Select(track.id));

    let selected_audio =
        audio.or_else(|| audio_tracks.iter().copied().find(|track| track.is_selected));
    let subtitle_choice = match carried_subtitle {
        Some(carried) if carried.disabled => TrackChoice::Off,
        Some(carried) => match_carried(&subtitle_tracks, carried)
            .map(|track| TrackChoice::Select(track.id))
            .unwrap_or_else(|| subtitle_by_mode(&subtitle_tracks, preferences, selected_audio)),
        None => subtitle_by_mode(&subtitle_tracks, preferences, selected_audio),
    };

    TrackSelection {
        audio: audio_choice,
        subtitle: subtitle_choice,
    }
}

fn subtitle_by_mode(
    subtitles: &[&Track],
    preferences: &TrackPreferences,
    audio: Option<&Track>,
) -> TrackChoice {
    let language = preferences.subtitle_language.as_deref();
    let forced: Vec<&Track> = subtitles
        .iter()
        .copied()
        .filter(|track| track.is_forced)
        .collect();

    let forced_choice = || by_language(&forced, language).or_else(|| forced.first().copied());
    let full_choice = || {
        by_language(subtitles, language)
            .or_else(|| subtitles.iter().copied().find(|track| track.is_default))
            .or_else(|| subtitles.first().copied())
    };

    let chosen = match preferences.subtitle_mode {
        SubtitleMode::ContainerDefault => return TrackChoice::Keep,
        SubtitleMode::Off => None,
        SubtitleMode::ForcedOnly => forced_choice(),
        SubtitleMode::Always => full_choice(),
        SubtitleMode::Smart => {
            let audio_is_preferred = match (audio, preferences.audio_language.as_deref()) {
                (Some(track), Some(wanted)) => language_matches(track.language.as_deref(), wanted),
                _ => false,
            };
            if audio_is_preferred {
                forced_choice()
            } else {
                full_choice()
            }
        }
    };
    chosen.map_or(TrackChoice::Off, |track| TrackChoice::Select(track.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, kind: TrackKind, language: &str, title: Option<&str>) -> Track {
        Track {
            id: TrackId(id),
            demux_index: None,
            kind,
            title: title.map(str::to_owned),
            language: Some(language.to_owned()),
            codec: None,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_selected: false,
            hearing_impaired: false,
            is_album_art: false,
            external_uri: None,
            channels: None,
            width: None,
            height: None,
            frame_rate: None,
        }
    }

    fn anime_tracks() -> Vec<Track> {
        let mut signs = track(3, TrackKind::Subtitle, "eng", Some("Signs & Songs"));

        signs.is_forced = true;

        let mut full = track(4, TrackKind::Subtitle, "eng", Some("Full"));

        full.is_default = true;
        vec![
            track(1, TrackKind::Audio, "jpn", None),
            track(2, TrackKind::Audio, "eng", Some("Dub")),
            signs,
            full,
        ]
    }

    fn preferences(audio: &str, subtitle: &str, mode: SubtitleMode) -> TrackPreferences {
        TrackPreferences {
            audio_language: Some(audio.to_owned()),
            subtitle_language: Some(subtitle.to_owned()),
            subtitle_mode: mode,
        }
    }

    #[test]
    fn language_matching_bridges_iso_639_variants_without_prefixes() {
        assert!(language_matches(Some("jpn"), "ja"));
        assert!(language_matches(Some("en-US"), "eng"));
        assert!(language_matches(Some("ger"), "de"));
        assert!(!language_matches(Some("est"), "es"));
        assert!(!language_matches(None, "en"));
    }

    #[test]
    fn smart_mode_shows_forced_only_when_audio_matches() {
        let tracks = anime_tracks();

        let dub = select_tracks(&tracks, &preferences("en", "en", SubtitleMode::Smart), &[]);
        let sub = select_tracks(&tracks, &preferences("ja", "en", SubtitleMode::Smart), &[]);

        assert_eq!(dub.audio, TrackChoice::Select(TrackId(2)));
        assert_eq!(dub.subtitle, TrackChoice::Select(TrackId(3)));
        assert_eq!(sub.audio, TrackChoice::Select(TrackId(1)));
        assert_eq!(sub.subtitle, TrackChoice::Select(TrackId(3)));
    }

    #[test]
    fn always_mode_prefers_language_then_default() {
        let tracks = anime_tracks();

        let selection = select_tracks(&tracks, &preferences("ja", "fr", SubtitleMode::Always), &[]);

        assert_eq!(selection.subtitle, TrackChoice::Select(TrackId(4)));
    }

    #[test]
    fn carried_track_beats_profile_and_off_is_carried() {
        let tracks = anime_tracks();
        let carried_audio = CarriedTrack {
            kind: TrackKind::Audio,
            id: Some(TrackId(9)),
            title: Some("Dub".into()),
            language: Some("eng".into()),
            disabled: false,
        };

        let selection = select_tracks(
            &tracks,
            &preferences("ja", "en", SubtitleMode::Always),
            &[carried_audio, CarriedTrack::disabled(TrackKind::Subtitle)],
        );

        assert_eq!(selection.audio, TrackChoice::Select(TrackId(2)));
        assert_eq!(selection.subtitle, TrackChoice::Off);
    }

    #[test]
    fn container_default_mode_keeps_mpv_choice() {
        let tracks = anime_tracks();

        let selection = select_tracks(
            &tracks,
            &preferences("ja", "en", SubtitleMode::ContainerDefault),
            &[],
        );

        assert_eq!(selection.subtitle, TrackChoice::Keep);
    }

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
