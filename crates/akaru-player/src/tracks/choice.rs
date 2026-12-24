use std::cmp::Reverse;

use akaru_core::{
    records::{SeriesTracks, TrackPlace, TrackSignature},
    settings::SubtitleMode,
};

use super::{Track, TrackId, TrackKind, language_matches};

const LONGEST_NAME: usize = 160;
const UNKNOWN_LANGUAGES: [&str; 3] = ["und", "unknown", "zxx"];
const SUBTITLE_FILES: [&str; 7] = ["srt", "ssa", "ass", "sub", "idx", "vtt", "sup"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackPreferences {
    pub audio_languages: Vec<String>,
    pub subtitle_languages: Vec<String>,
    pub subtitle_mode: SubtitleMode,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackPlan {
    pub preferences: TrackPreferences,
    pub remembered: SeriesTracks,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Commentary,
    AudioDescription,
    Signs,
    HearingImpaired,
}

impl Role {
    fn of(title: &str) -> Option<Self> {
        let title = title.to_lowercase();
        let says = |word: &str| title.contains(word);

        if says("commentary") {
            Some(Self::Commentary)
        } else if says("description") || says("descriptive") {
            Some(Self::AudioDescription)
        } else if says("signs") || says("songs") {
            Some(Self::Signs)
        } else if says("sdh") || says("closed captions") {
            Some(Self::HearingImpaired)
        } else {
            None
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Commentary => "commentary",
            Self::AudioDescription => "audio description",
            Self::Signs => "signs & songs",
            Self::HearingImpaired => "sdh",
        }
    }
}

impl Track {
    fn role(&self) -> Option<Role> {
        self.title.as_deref().and_then(Role::of)
    }

    fn only_signs(&self) -> bool {
        self.is_forced || self.role() == Some(Role::Signs)
    }

    fn is_extra(&self) -> bool {
        matches!(self.role(), Some(Role::Commentary | Role::AudioDescription))
    }

    fn for_hearing_impaired(&self) -> bool {
        self.hearing_impaired || self.role() == Some(Role::HearingImpaired)
    }

    fn language_is_unknown(&self) -> bool {
        known_language(self.language.as_deref()).is_none()
    }
}

fn plain(value: Option<&str>) -> Option<String> {
    let value = value?.trim();

    (!value.is_empty()
        && value.len() <= LONGEST_NAME
        && !value.contains(['/', '\\'])
        && !value.contains("://"))
    .then(|| value.to_lowercase())
}

fn known_language(language: Option<&str>) -> Option<String> {
    plain(language).filter(|language| !UNKNOWN_LANGUAGES.contains(&language.as_str()))
}

fn plain_title(track: &Track) -> Option<String> {
    let title = track.title.as_deref()?.trim();
    let is_a_file = track.is_external
        && title.rsplit_once('.').is_some_and(|(_, extension)| {
            SUBTITLE_FILES.contains(&extension.to_ascii_lowercase().as_str())
        });

    if is_a_file || title.contains(['/', '\\']) {
        Role::of(title).map(|role| role.name().to_owned())
    } else {
        plain(Some(title))
    }
}

fn of_kind(tracks: &[Track], kind: TrackKind) -> impl Iterator<Item = &Track> + Clone {
    tracks
        .iter()
        .filter(move |track| track.kind == kind && !track.is_album_art)
}

pub fn signature(tracks: &[Track], id: TrackId, kind: TrackKind) -> Option<TrackSignature> {
    let same_kind = of_kind(tracks, kind);
    let index = same_kind.clone().position(|track| track.id == id)?;

    let track = same_kind.clone().nth(index)?;
    let place = u32::try_from(index)
        .ok()
        .zip(u32::try_from(same_kind.count()).ok())
        .map(|(index, of)| TrackPlace { index, of });

    Some(TrackSignature {
        language: known_language(track.language.as_deref()),
        title: plain_title(track),
        forced: track.is_forced,
        hearing_impaired: track.hearing_impaired,
        channels: track.channels,
        place,
    })
}

fn could_be(saved: &TrackSignature, candidate: &TrackSignature) -> bool {
    let role = |signature: &TrackSignature| signature.title.as_deref().and_then(Role::of);
    let named_alike = saved.title.is_some() && saved.title == candidate.title;
    let unnamed =
        |signature: &TrackSignature| signature.title.is_none() && signature.language.is_none();

    saved.forced == candidate.forced
        && saved.hearing_impaired == candidate.hearing_impaired
        && role(saved) == role(candidate)
        && match saved.language.as_deref() {
            Some(language) => language_matches(candidate.language.as_deref(), language),
            None if unnamed(saved) => unnamed(candidate) && saved.place == candidate.place,
            None => named_alike,
        }
}

fn remembered<'a>(
    tracks: &'a [Track],
    kind: TrackKind,
    saved: &TrackSignature,
) -> Option<&'a Track> {
    let regional = saved
        .language
        .as_deref()
        .is_some_and(|language| language.contains(['-', '_']));

    of_kind(tracks, kind)
        .filter_map(|track| {
            let candidate = signature(tracks, track.id, kind)?;

            could_be(saved, &candidate).then(|| {
                let same_language = saved.language == candidate.language;
                let score = (
                    regional && same_language,
                    saved.title.is_some() && saved.title == candidate.title,
                    same_language,
                    saved.channels == candidate.channels,
                    saved.place.is_some() && saved.place == candidate.place,
                    track.is_default,
                );

                (score, track)
            })
        })
        .min_by_key(|(score, _)| Reverse(*score))
        .map(|(_, track)| track)
}

fn in_language<'a>(
    candidates: impl Iterator<Item = &'a Track> + Clone,
    languages: &[String],
    unsuited: impl Fn(&Track) -> usize,
) -> Option<&'a Track> {
    languages.iter().find_map(|wanted| {
        candidates
            .clone()
            .filter(|track| language_matches(track.language.as_deref(), wanted))
            .min_by_key(|track| {
                let exact = track
                    .language
                    .as_deref()
                    .is_some_and(|language| language.eq_ignore_ascii_case(wanted));

                (unsuited(track), !exact, !track.is_default)
            })
    })
}

fn preferred_audio<'a>(tracks: &'a [Track], languages: &[String]) -> Option<&'a Track> {
    in_language(of_kind(tracks, TrackKind::Audio), languages, |track| {
        usize::from(track.is_extra())
    })
}

fn dialogue<'a>(tracks: &'a [Track], languages: &[String]) -> Option<&'a Track> {
    let unsuited = |track: &Track| {
        if track.is_extra() {
            3
        } else if track.only_signs() {
            2
        } else {
            usize::from(track.for_hearing_impaired())
        }
    };
    let subtitles = of_kind(tracks, TrackKind::Subtitle);

    in_language(subtitles.clone(), languages, unsuited)
        .or_else(|| {
            subtitles
                .clone()
                .filter(|track| track.language_is_unknown())
                .min_by_key(|track| (unsuited(track), !track.is_default))
        })
        .or_else(|| subtitles.clone().find(|track| track.is_default))
}

fn signs<'a>(tracks: &'a [Track], languages: &[String]) -> Option<&'a Track> {
    let subtitles = of_kind(tracks, TrackKind::Subtitle).filter(|track| track.only_signs());

    in_language(subtitles.clone(), languages, |_| 0)
        .or_else(|| subtitles.clone().find(|track| track.language_is_unknown()))
}

fn understood(audio: Option<&Track>, preferences: &TrackPreferences) -> bool {
    let read = if preferences.subtitle_languages.is_empty() {
        &preferences.audio_languages
    } else {
        &preferences.subtitle_languages
    };

    audio.is_some_and(|track| {
        read.iter()
            .any(|language| language_matches(track.language.as_deref(), language))
    })
}

fn preferred_subtitle<'a>(
    tracks: &'a [Track],
    preferences: &TrackPreferences,
    audio: Option<&Track>,
) -> Option<&'a Track> {
    let languages = &preferences.subtitle_languages;

    match preferences.subtitle_mode {
        SubtitleMode::Off => None,
        SubtitleMode::SignsOnly => signs(tracks, languages),
        SubtitleMode::ForeignAudio if understood(audio, preferences) => signs(tracks, languages),
        SubtitleMode::ForeignAudio | SubtitleMode::Always => dialogue(tracks, languages),
    }
}

pub fn select_tracks(tracks: &[Track], plan: &TrackPlan) -> TrackSelection {
    let TrackPlan {
        preferences,
        remembered: saved,
    } = plan;

    let chosen_audio = saved
        .audio
        .as_ref()
        .and_then(|audio| remembered(tracks, TrackKind::Audio, audio))
        .or_else(|| preferred_audio(tracks, &preferences.audio_languages));
    let heard =
        chosen_audio.or_else(|| of_kind(tracks, TrackKind::Audio).find(|track| track.is_selected));

    let chosen_subtitle = if saved.subtitles_off {
        None
    } else {
        saved
            .subtitles
            .as_ref()
            .and_then(|subtitle| remembered(tracks, TrackKind::Subtitle, subtitle))
            .or_else(|| preferred_subtitle(tracks, preferences, heard))
    };

    TrackSelection {
        audio: chosen_audio.map_or(TrackChoice::Keep, |track| TrackChoice::Select(track.id)),
        subtitle: chosen_subtitle.map_or(TrackChoice::Off, |track| TrackChoice::Select(track.id)),
    }
}

impl TrackSelection {
    pub(crate) const KEEP: Self = Self {
        audio: TrackChoice::Keep,
        subtitle: TrackChoice::Keep,
    };
}

impl TrackPlan {
    pub(crate) fn first_guess(&self) -> Vec<(String, String)> {
        let first = |saved: Option<&TrackSignature>, preferred: &[String]| {
            saved
                .and_then(|signature| signature.language.clone())
                .into_iter()
                .chain(preferred.iter().cloned())
                .filter(|language| {
                    language
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
                .collect::<Vec<_>>()
                .join(",")
        };

        let audio = first(
            self.remembered.audio.as_ref(),
            &self.preferences.audio_languages,
        );
        let silent = self.remembered.subtitles_off
            || (self.remembered.subtitles.is_none()
                && self.preferences.subtitle_mode == SubtitleMode::Off);

        let mut options = Vec::new();

        if !audio.is_empty() {
            options.push(("alang".to_owned(), audio));
        }
        if silent {
            options.push(("sid".to_owned(), "no".to_owned()));
        }
        options
    }
}

#[cfg(test)]
mod tests;
