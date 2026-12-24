use std::{fs, path::Path, time::Duration};

use akaru_player::{
    ExternalSubtitle, MediaSource, PlaybackPhase, PlayerCommand, PlayerSnapshot, TrackTarget,
    contract::{HeadlessHarness, Probe},
    tracks::{TrackKind, TrackPlan, TrackPreferences},
};

const PATIENCE: Duration = Duration::from_secs(5);

fn film(directory: &Path, name: &str) -> MediaSource {
    let path = directory.join(name);
    let samples = 8000 * 20_u32;
    let mut file = Vec::new();

    file.extend(b"RIFF");
    file.extend((36 + samples).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(8000_u32.to_le_bytes());
    file.extend(8000_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(8_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(samples.to_le_bytes());
    file.resize(file.len() + samples as usize, 128);
    fs::write(&path, file).unwrap();

    MediaSource::new(path.display().to_string())
}

fn words(directory: &Path, language: &str) -> ExternalSubtitle {
    let path = directory.join(format!("{language}.srt"));

    fs::write(&path, "1\n00:00:00,000 --> 00:00:15,000\nHello\n").unwrap();

    ExternalSubtitle {
        uri: path.display().to_string(),
        title: Some(format!("In {language}")),
        language: Some(language.to_owned()),
        shown: false,
    }
}

fn languages(snapshot: &PlayerSnapshot) -> Vec<&str> {
    snapshot
        .tracks_of(TrackKind::Subtitle)
        .filter_map(|track| track.language.as_deref())
        .collect()
}

#[test]
fn every_subtitle_file_is_offered_in_its_order() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path();

    let missing = ExternalSubtitle {
        uri: place.join("missing.srt").display().to_string(),
        ..words(place, "xx")
    };
    let film = [
        words(place, "ja"),
        missing,
        words(place, "en"),
        words(place, "sv"),
    ]
    .into_iter()
    .fold(film(place, "film.wav"), MediaSource::with_subtitle);
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    probe.session.load(film).wait(PATIENCE).unwrap();

    let ready = probe
        .wait_for("all subtitles", |s| languages(s).len() == 3)
        .unwrap();

    assert_eq!(ready.phase, PlaybackPhase::Ready);
    assert_eq!(languages(&ready), ["ja", "en", "sv"]);
    assert!(ready.tracks_of(TrackKind::Subtitle).all(|track| {
        !track.is_selected
            && track
                .title
                .as_deref()
                .is_some_and(|title| title.starts_with("In "))
    }));
}

#[test]
fn the_subtitle_to_show_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path();

    let shown = ExternalSubtitle {
        shown: true,
        ..words(place, "en")
    };
    let film = film(place, "film.wav")
        .with_subtitle(shown)
        .with_subtitle(words(place, "ja"));
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    probe.session.load(film).wait(PATIENCE).unwrap();

    let ready = probe
        .wait_for("both subtitles", |s| languages(s).len() == 2)
        .unwrap();
    let selected = ready
        .tracks_of(TrackKind::Subtitle)
        .filter(|track| track.is_selected)
        .filter_map(|track| track.language.as_deref())
        .collect::<Vec<_>>();

    assert_eq!(selected, ["en"]);
}

#[test]
fn a_file_only_gets_its_own_subtitles() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path();

    let first = film(place, "first.wav").with_subtitle(words(place, "ja"));
    let second = film(place, "second.wav").with_subtitle(words(place, "en"));
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    for _ in 0..5 {
        drop(probe.session.load(first.clone()));
        probe.session.load(second.clone()).wait(PATIENCE).unwrap();

        probe
            .wait_for("the subtitle of the second film", |s| {
                s.path.as_deref() == Some(&second.uri) && !languages(s).is_empty()
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(150));

        assert_eq!(languages(&probe.session.snapshot()), ["en"]);
    }
}

fn chosen(snapshot: &PlayerSnapshot) -> Option<&str> {
    snapshot
        .selected_track(TrackKind::Subtitle)
        .and_then(|track| track.language.as_deref())
}

fn reading(languages: &[&str]) -> TrackPlan {
    TrackPlan {
        preferences: TrackPreferences {
            subtitle_languages: languages.iter().map(|&code| code.to_owned()).collect(),
            ..TrackPreferences::default()
        },
        ..TrackPlan::default()
    }
}

#[test]
fn a_preferred_subtitle_file_is_shown_and_a_pick_is_never_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path();
    let film = [words(place, "ja"), words(place, "en"), words(place, "sv")]
        .into_iter()
        .fold(film(place, "film.wav"), MediaSource::with_subtitle);
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    probe
        .session
        .load(film.clone().with_tracks(reading(&["en"])))
        .wait(PATIENCE)
        .unwrap();
    probe
        .wait_for("English words", |s| {
            languages(s).len() == 3 && chosen(s) == Some("en")
        })
        .unwrap();
    probe
        .run(PlayerCommand::SelectTrack {
            kind: TrackKind::Subtitle,
            target: TrackTarget::Off,
        })
        .unwrap();
    probe.wait_for("no words", |s| chosen(s).is_none()).unwrap();
    std::thread::sleep(Duration::from_millis(150));

    assert_eq!(chosen(&probe.session.snapshot()), None);

    probe
        .session
        .load(film.with_tracks(reading(&["fr", "sv"])))
        .wait(PATIENCE)
        .unwrap();
    probe
        .wait_for("Swedish words", |s| chosen(s) == Some("sv"))
        .unwrap();
}
