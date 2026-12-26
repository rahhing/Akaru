use std::{rc::Rc, time::Duration};

use akaru_player::{
    PlayerSnapshot,
    display::DynamicRange,
    tracks::{Track, TrackKind},
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{PlayerController, PlayerHost, PresentationPath};
use crate::{PlayerFact, VideoData};

type Fact = (&'static str, String);

pub(super) fn joined(parts: impl IntoIterator<Item = Option<String>>) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn chosen(snapshot: &PlayerSnapshot, kind: TrackKind) -> Option<&Track> {
    snapshot.tracks_of(kind).find(|track| track.is_selected)
}

fn codec(track: Option<&Track>) -> Option<String> {
    let codec = track?.codec.as_deref()?;

    Some(match codec {
        "hevc" => "H.265".to_owned(),
        "h264" => "H.264".to_owned(),
        "eac3" => "Dolby Digital Plus".to_owned(),
        "ac3" => "Dolby Digital".to_owned(),
        "truehd" => "Dolby TrueHD".to_owned(),
        "opus" => "Opus".to_owned(),
        "vorbis" => "Vorbis".to_owned(),
        other => other.to_uppercase(),
    })
}

fn range(range: DynamicRange) -> String {
    match range {
        DynamicRange::Sdr => "SDR".to_owned(),
        DynamicRange::Hdr10 => "HDR10".to_owned(),
        DynamicRange::Hdr10Plus => "HDR10+".to_owned(),
        DynamicRange::Hlg => "HLG".to_owned(),
        DynamicRange::DolbyVision { profile } => format!("Dolby Vision, profile {profile}"),
    }
}

fn channels(count: u32) -> String {
    match count {
        1 => "mono".to_owned(),
        2 => "stereo".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        count => format!("{count} channels"),
    }
}

fn frame_rate(rate: f64) -> String {
    let rounded = (rate * 1000.0).round() / 1000.0;

    format!("{rounded} fps")
}

fn bit_rate(bits: f64) -> Option<String> {
    (bits > 0.0).then(|| {
        if bits >= 1_000_000.0 {
            format!("{:.1} Mbit/s", bits / 1_000_000.0)
        } else {
            format!("{:.0} kbit/s", bits / 1000.0)
        }
    })
}

fn ahead(snapshot: &PlayerSnapshot) -> Option<Duration> {
    snapshot
        .buffered_until
        .and_then(|until| until.checked_sub(snapshot.position))
}

fn facts(snapshot: &PlayerSnapshot, output: String) -> Vec<Fact> {
    let statistics = &snapshot.statistics;
    let video = snapshot.video.as_ref();
    let sound = chosen(snapshot, TrackKind::Audio);

    let decoder = video.map(|_| match snapshot.hardware_decoder.as_deref() {
        None | Some("" | "no") => "Processor".to_owned(),
        Some(name) => format!("Graphics card ({name})"),
    });
    let lost = statistics.dropped_frames + statistics.decoder_dropped_frames;

    [
        (
            "Video",
            joined([
                video.and_then(|_| codec(chosen(snapshot, TrackKind::Video))),
                video.map(|video| format!("{} × {}", video.width, video.height)),
                video.and_then(|_| statistics.container_fps.map(frame_rate)),
            ]),
        ),
        (
            "Colours",
            joined([
                video.map(|video| range(video.dynamic_range)),
                video.and_then(|video| video.pixel_format.clone()),
            ]),
        ),
        ("Decoded by", joined([decoder])),
        ("Shown by", joined([video.map(|_| output)])),
        (
            "Sound",
            joined([
                codec(sound),
                sound.and_then(|track| track.channels).map(channels),
            ]),
        ),
        (
            "Video data",
            joined([statistics.video_bitrate.and_then(bit_rate)]),
        ),
        (
            "Sound data",
            joined([statistics.audio_bitrate.and_then(bit_rate)]),
        ),
        (
            "Loaded ahead",
            joined([ahead(snapshot)
                .map(|ahead| crate::text::count(ahead.as_secs() as usize, "second", "seconds"))]),
        ),
        (
            "Frames lost",
            joined([video.map(|_| {
                if statistics.delayed_frames > 0 {
                    format!("{lost}, {} late", statistics.delayed_frames)
                } else {
                    lost.to_string()
                }
            })]),
        ),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

fn makings(snapshot: &PlayerSnapshot) -> Vec<Fact> {
    let video = snapshot.video.as_ref();
    let sound = chosen(snapshot, TrackKind::Audio);

    [
        (
            "Picture",
            joined([
                video.map(|video| format!("{} × {}", video.width, video.height)),
                video.and_then(|_| codec(chosen(snapshot, TrackKind::Video))),
                video
                    .map(|video| video.dynamic_range)
                    .filter(|range| *range != DynamicRange::Sdr)
                    .map(range),
            ]),
        ),
        (
            "Sound",
            joined([
                codec(sound),
                sound.and_then(|track| track.channels).map(channels),
            ]),
        ),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

fn listed(facts: Vec<Fact>) -> Vec<PlayerFact> {
    facts
        .into_iter()
        .map(|(label, value)| PlayerFact {
            label: label.into(),
            value: value.into(),
        })
        .collect()
}

impl PlayerHost {
    fn output(&self) -> String {
        let Some(presenter) = self.presenter() else {
            return String::new();
        };
        let path = match presenter.path() {
            PresentationPath::WaylandSubsurface => "The desktop (Wayland)",
            PresentationPath::AndroidSurfaceView => "The system (Android)",
            PresentationPath::OpenGlUnderlay => "The app window (OpenGL)",
            PresentationPath::AvFoundationLayer => "The system (AVFoundation)",
            PresentationPath::Software => "The processor",
            _ => "The desktop",
        };

        #[cfg(target_os = "linux")]
        if let Some(reason) = presenter.fallback() {
            return format!("{path}: {reason}");
        }

        path.to_owned()
    }
}

impl PlayerController {
    pub(super) fn statistics_open(&self) -> bool {
        self.ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<VideoData>().get_facts_open())
    }

    pub(super) fn toggle_statistics(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let open = !data.get_facts_open();

        if open {
            self.close_cast();
            self.show_statistics(&data);
        }
        data.set_facts_open(open);
    }

    pub(super) fn refresh_statistics(&self) {
        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<VideoData>().get_facts_open()
        {
            self.show_statistics(&ui.global::<VideoData>());
        }
    }

    fn show_statistics(&self, data: &VideoData<'_>) {
        let output = self
            .host
            .as_ref()
            .map(|host| host.output())
            .unwrap_or_default();
        let rows = listed(facts(&self.session.snapshot(), output));

        if data.get_facts().iter().ne(rows.iter().cloned()) {
            data.set_facts(ModelRc::from(Rc::new(VecModel::from(rows))));
        }
    }

    pub(super) fn show_makings(&self, data: &VideoData<'_>, snapshot: &PlayerSnapshot) {
        let rows = listed(makings(snapshot));

        if data.get_makings().iter().ne(rows.iter().cloned()) {
            data.set_makings(ModelRc::from(Rc::new(VecModel::from(rows))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_like_a_person_would_say_them() {
        assert_eq!(frame_rate(24_000.0 / 1001.0), "23.976 fps");
        assert_eq!(frame_rate(25.0), "25 fps");

        assert_eq!(bit_rate(14_240_000.0).as_deref(), Some("14.2 Mbit/s"));
        assert_eq!(bit_rate(640_000.0).as_deref(), Some("640 kbit/s"));
        assert_eq!(bit_rate(0.0), None);

        assert_eq!(channels(6), "5.1");
        assert_eq!(channels(3), "3 channels");
    }

    #[test]
    fn unknown_parts_leave_no_empty_separators() {
        assert_eq!(
            joined([Some("H.265".to_owned()), None, Some(String::new())]),
            "H.265"
        );
        assert_eq!(joined([None, None]), "");
    }
}
