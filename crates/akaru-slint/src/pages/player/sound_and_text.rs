use std::sync::Arc;

use akaru_player::{
    PlayerCommand, PlayerSnapshot, TrackTarget,
    command::SUBTITLE_SCALE_RANGE,
    tracks::{Track, TrackKind, language_name},
};
use slint::{ModelRc, SharedString, VecModel};

use super::PlayerController;
use crate::{TrackRow, VideoData, VideoMenuKind};

const SIZE_STEP: f64 = 0.1;
const DELAY_STEP: f64 = 0.1;
const DELAY_LIMIT: f64 = 60.0;
const OFF_ROW: i32 = 0;

pub(super) const TUNING_STEPS: [(Tuning, i32); 6] = [
    (Tuning::SubtitleSize, -1),
    (Tuning::SubtitleSize, 1),
    (Tuning::SubtitleDelay, -1),
    (Tuning::SubtitleDelay, 1),
    (Tuning::AudioDelay, -1),
    (Tuning::AudioDelay, 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tuning {
    SubtitleSize,
    SubtitleDelay,
    AudioDelay,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    name: String,
    detail: String,
    chosen: bool,
}

fn channels(count: u32) -> String {
    match count {
        1 => "Mono".to_owned(),
        2 => "Stereo".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        count => format!("{count} channels"),
    }
}

fn codec(name: &str) -> String {
    match name {
        "subrip" | "srt" => "SRT".to_owned(),
        "ass" | "ssa" => "ASS".to_owned(),
        "hdmv_pgs_subtitle" => "PGS".to_owned(),
        "dvd_subtitle" => "VobSub".to_owned(),
        "webvtt" => "WebVTT".to_owned(),
        "mov_text" => "Text".to_owned(),
        "truehd" => "TrueHD".to_owned(),
        "opus" => "Opus".to_owned(),
        "vorbis" => "Vorbis".to_owned(),
        name if name.starts_with("pcm") => "PCM".to_owned(),
        name => name.to_ascii_uppercase(),
    }
}

fn describe(track: &Track) -> Choice {
    let title = track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty());
    let language = track.language.as_deref().and_then(language_name);

    let name = language
        .clone()
        .or_else(|| title.map(str::to_owned))
        .or_else(|| track.language.clone().filter(|code| code != "und"))
        .unwrap_or_else(|| format!("Track {}", track.id.0));
    let kind = title
        .filter(|title| language.is_some() && !title.eq_ignore_ascii_case(&name))
        .map(|title| title.strip_prefix(&format!("{name} - ")).unwrap_or(title));

    let detail = [
        kind.map(str::to_owned),
        track.is_forced.then(|| "Forced".to_owned()),
        track
            .hearing_impaired
            .then(|| "For hard of hearing".to_owned()),
        track.codec.as_deref().map(codec),
        track.channels.map(channels),
        track.is_external.then(|| "Extra file".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    Choice {
        name,
        detail,
        chosen: track.is_selected,
    }
}

fn choices(snapshot: &PlayerSnapshot, kind: TrackKind) -> (Vec<Choice>, Vec<TrackTarget>) {
    let mut rows = Vec::new();
    let mut targets = Vec::new();

    if kind == TrackKind::Subtitle {
        rows.push(Choice {
            name: "Off".to_owned(),
            chosen: snapshot.selected_track(kind).is_none(),
            ..Choice::default()
        });
        targets.push(TrackTarget::Off);
    }

    for track in snapshot.tracks_of(kind) {
        rows.push(describe(track));
        targets.push(TrackTarget::Track(track.id));
    }

    (rows, targets)
}

fn rows(choices: Vec<Choice>) -> ModelRc<TrackRow> {
    ModelRc::new(VecModel::from(
        choices
            .into_iter()
            .enumerate()
            .map(|(index, choice)| TrackRow {
                id: i32::try_from(index).unwrap_or(OFF_ROW),
                name: choice.name.into(),
                detail: choice.detail.into(),
                chosen: choice.chosen,
            })
            .collect::<Vec<_>>(),
    ))
}

fn signed_seconds(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() as i64;

    match tenths {
        0 => "0.0 s".to_owned(),
        late if late > 0 => format!("+{}.{} s", late / 10, late % 10),
        early => format!("−{}.{} s", -early / 10, -early % 10),
    }
}

fn stepped(value: f64, steps: i32, step: f64, limits: (f64, f64)) -> f64 {
    let moved = value + f64::from(steps) * step;

    ((moved / step).round() * step).clamp(limits.0, limits.1)
}

fn tuned(snapshot: &PlayerSnapshot, tuning: Tuning, steps: i32) -> PlayerCommand {
    let delays = (-DELAY_LIMIT, DELAY_LIMIT);

    match tuning {
        Tuning::SubtitleSize => PlayerCommand::SetSubtitleScale(stepped(
            snapshot.subtitle_scale,
            steps,
            SIZE_STEP,
            SUBTITLE_SCALE_RANGE,
        )),
        Tuning::SubtitleDelay => PlayerCommand::SetSubtitleDelay(stepped(
            snapshot.subtitle_delay,
            steps,
            DELAY_STEP,
            delays,
        )),
        Tuning::AudioDelay => {
            PlayerCommand::SetAudioDelay(stepped(snapshot.audio_delay, steps, DELAY_STEP, delays))
        }
    }
}

fn put(current: SharedString, next: String, set: impl FnOnce(SharedString)) {
    if current != next.as_str() {
        set(next.into());
    }
}

impl PlayerController {
    pub(super) fn sync_tracks(&self, data: &VideoData<'_>, snapshot: &PlayerSnapshot) {
        put(
            data.get_subtitle_size(),
            format!("{:.0} %", snapshot.subtitle_scale * 100.0),
            |text| data.set_subtitle_size(text),
        );
        put(
            data.get_subtitle_delay(),
            signed_seconds(snapshot.subtitle_delay),
            |text| data.set_subtitle_delay(text),
        );
        put(
            data.get_audio_delay(),
            signed_seconds(snapshot.audio_delay),
            |text| data.set_audio_delay(text),
        );

        let mut shown = self.shown_tracks.borrow_mut();

        if shown
            .as_ref()
            .is_some_and(|tracks| Arc::ptr_eq(tracks, &snapshot.tracks))
        {
            return;
        }

        *shown = Some(Arc::clone(&snapshot.tracks));
        drop(shown);

        let (audio, audio_targets) = choices(snapshot, TrackKind::Audio);
        let (subtitles, subtitle_targets) = choices(snapshot, TrackKind::Subtitle);

        self.audio_targets.replace(audio_targets);
        self.subtitle_targets.replace(subtitle_targets);
        data.set_audio_tracks(rows(audio));
        data.set_subtitle_tracks(rows(subtitles));

        if self.tracks_open() {
            self.rebuild(true);
        }
    }

    pub(super) fn tracks_open(&self) -> bool {
        matches!(
            self.menu.get(),
            VideoMenuKind::Subtitles | VideoMenuKind::Audio
        )
    }

    pub(super) fn chosen_track(&self, data: &VideoData<'_>, kind: TrackKind) -> usize {
        use slint::Model;

        let rows = if kind == TrackKind::Audio {
            data.get_audio_tracks()
        } else {
            data.get_subtitle_tracks()
        };

        rows.iter().position(|row| row.chosen).unwrap_or_default()
    }

    pub(super) fn pick_track(&self, kind: TrackKind, row: i32) {
        let targets = if kind == TrackKind::Audio {
            &self.audio_targets
        } else {
            &self.subtitle_targets
        };
        let target = usize::try_from(row)
            .ok()
            .and_then(|row| targets.borrow().get(row).copied());

        if let Some(target) = target {
            self.remember_choice(kind, target, &self.session.snapshot());
            self.send(PlayerCommand::SelectTrack { kind, target });
        }

        self.disturb();
    }

    pub(super) fn tune(&self, tuning: Tuning, steps: i32) {
        self.send(tuned(&self.session.snapshot(), tuning, steps));
        self.disturb();
    }

    pub(super) fn tune_at(&self, item: i32) {
        let step = usize::try_from(item)
            .ok()
            .and_then(|item| TUNING_STEPS.get(item));

        if let Some((tuning, steps)) = step {
            self.tune(*tuning, *steps);
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_player::tracks::TrackId;

    use super::*;

    fn track(kind: TrackKind, language: Option<&str>, title: Option<&str>) -> Track {
        Track {
            id: TrackId(4),
            demux_index: None,
            kind,
            title: title.map(str::to_owned),
            language: language.map(str::to_owned),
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
            rotation: 0,
        }
    }

    #[test]
    fn a_track_says_its_language_first_and_its_kind_after_it() {
        let mut signs = track(TrackKind::Subtitle, Some("eng"), Some("Signs & Songs"));

        signs.codec = Some("ass".into());
        signs.is_forced = true;

        let mut sound = track(TrackKind::Audio, Some("jpn"), Some("Japanese"));

        sound.codec = Some("flac".into());
        sound.channels = Some(6);

        assert_eq!(describe(&signs).name, "English");
        assert_eq!(describe(&signs).detail, "Signs & Songs · Forced · ASS");
        assert_eq!(describe(&sound).name, "Japanese");
        assert_eq!(describe(&sound).detail, "FLAC · 5.1");
    }

    #[test]
    fn a_name_that_repeats_the_language_is_shortened() {
        let text = track(
            TrackKind::Subtitle,
            Some("fr-4FRWk5BldbA"),
            Some("French - Français"),
        );

        assert_eq!(describe(&text).name, "French");
        assert_eq!(describe(&text).detail, "Français");
    }

    #[test]
    fn a_track_without_a_known_language_uses_what_it_has() {
        let titled = track(TrackKind::Audio, Some("und"), Some("Commentary"));
        let bare = track(TrackKind::Audio, Some("und"), None);

        assert_eq!(describe(&titled).name, "Commentary");
        assert_eq!(describe(&titled).detail, "");
        assert_eq!(describe(&bare).name, "Track 4");
    }

    #[test]
    fn delays_read_with_their_direction() {
        assert_eq!(signed_seconds(0.0), "0.0 s");
        assert_eq!(signed_seconds(0.30000000000000004), "+0.3 s");
        assert_eq!(signed_seconds(-1.2), "−1.2 s");
        assert_eq!(signed_seconds(-0.04), "0.0 s");
    }

    #[test]
    fn steps_land_on_clean_values_and_stay_within_limits() {
        assert_eq!(stepped(0.1 + 0.2, 1, 0.1, (-60.0, 60.0)), 0.4);
        assert_eq!(stepped(2.0, 1, 0.1, (0.5, 2.0)), 2.0);
        assert_eq!(stepped(0.5, -1, 0.1, (0.5, 2.0)), 0.5);
        assert_eq!(stepped(-60.0, -1, 0.1, (-60.0, 60.0)), -60.0);
    }
}
