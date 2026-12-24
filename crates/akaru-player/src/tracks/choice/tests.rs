use super::*;

fn track(id: i64, kind: TrackKind, language: Option<&str>, title: Option<&str>) -> Track {
    Track {
        id: TrackId(id),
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

fn audio(id: i64, language: &str, title: Option<&str>) -> Track {
    track(id, TrackKind::Audio, Some(language), title)
}

fn subtitle(id: i64, language: &str, title: Option<&str>) -> Track {
    track(id, TrackKind::Subtitle, Some(language), title)
}

fn dual_audio_release() -> Vec<Track> {
    let mut japanese = audio(1, "jpn", Some("FLAC"));
    let mut signs = subtitle(1, "eng", Some("Signs/Songs [GJM]"));

    japanese.is_default = true;
    signs.is_default = true;
    signs.is_forced = true;

    vec![
        japanese,
        audio(2, "eng", Some("AAC")),
        signs,
        subtitle(2, "eng", Some("Full Subtitles [GJM]")),
        subtitle(3, "eng", Some("Full Subtitles [CR w/GJM TS]")),
    ]
}

fn plan(audio: &[&str], subtitles: &[&str], mode: SubtitleMode) -> TrackPlan {
    let owned = |languages: &[&str]| languages.iter().map(|&code| code.to_owned()).collect();

    TrackPlan {
        preferences: TrackPreferences {
            audio_languages: owned(audio),
            subtitle_languages: owned(subtitles),
            subtitle_mode: mode,
        },
        ..TrackPlan::default()
    }
}

fn ids(selection: TrackSelection) -> (Option<i64>, Option<i64>) {
    let id = |choice| match choice {
        TrackChoice::Select(TrackId(id)) => Some(id),
        TrackChoice::Keep | TrackChoice::Off => None,
    };

    (id(selection.audio), id(selection.subtitle))
}

fn picked(tracks: &[Track], plan: &TrackPlan) -> (Option<i64>, Option<i64>) {
    ids(select_tracks(tracks, plan))
}

fn remembering(tracks: &[Track], audio: Option<i64>, subtitle: Option<i64>) -> TrackPlan {
    let saved = |id: Option<i64>, kind| id.and_then(|id| signature(tracks, TrackId(id), kind));

    TrackPlan {
        remembered: SeriesTracks {
            audio: saved(audio, TrackKind::Audio),
            subtitles: saved(subtitle, TrackKind::Subtitle),
            subtitles_off: false,
        },
        ..plan(&["en"], &["en"], SubtitleMode::Always)
    }
}

#[test]
fn english_defaults_choose_the_dub_and_whole_subtitles_instead_of_signs() {
    let tracks = dual_audio_release();

    let chosen = picked(&tracks, &plan(&["en"], &["en"], SubtitleMode::Always));

    assert_eq!(chosen, (Some(2), Some(2)));
}

#[test]
fn each_subtitle_mode_shows_what_its_name_says() {
    use SubtitleMode::{Always, ForeignAudio, Off, SignsOnly};

    let tracks = dual_audio_release();

    for (heard, mode, expected) in [
        ("en", Always, Some(2)),
        ("en", ForeignAudio, Some(1)),
        ("ja", ForeignAudio, Some(2)),
        ("ja", SignsOnly, Some(1)),
        ("ja", Off, None),
    ] {
        let (_, subtitle) = picked(&tracks, &plan(&[heard], &["en"], mode));

        assert_eq!(subtitle, expected, "{heard} {mode:?}");
    }
}

#[test]
fn a_language_nobody_has_leaves_the_file_as_it_was_made() {
    let mut tracks = dual_audio_release();

    let selection = select_tracks(&tracks, &plan(&["fr"], &["fr"], SubtitleMode::Always));

    assert_eq!(selection.audio, TrackChoice::Keep);
    assert_eq!(selection.subtitle, TrackChoice::Select(TrackId(1)));

    tracks.retain(|track| track.kind == TrackKind::Audio);
    tracks.push(subtitle(1, "ara", None));
    tracks.push(subtitle(2, "swe", None));

    let selection = select_tracks(&tracks, &plan(&["en"], &["en"], SubtitleMode::Always));

    assert_eq!(selection.subtitle, TrackChoice::Off);
}

#[test]
fn several_languages_are_tried_in_their_order() {
    let tracks = dual_audio_release();

    let chosen = picked(
        &tracks,
        &plan(&["de", "ja"], &["sv", "en"], SubtitleMode::Always),
    );

    assert_eq!(chosen, (Some(1), Some(2)));
}

#[test]
fn commentary_and_captions_for_deaf_people_are_the_last_resort() {
    let mut captions = subtitle(1, "en", None);

    captions.hearing_impaired = true;

    let tracks = [
        audio(1, "en", Some("Director's Commentary")),
        audio(2, "en", None),
        captions,
        subtitle(2, "en", None),
    ];
    let english = plan(&["en"], &["en"], SubtitleMode::Always);

    assert_eq!(picked(&tracks, &english), (Some(2), Some(2)));
    assert_eq!(picked(&tracks[..1], &english), (Some(1), None));
    assert_eq!(picked(&tracks[2..3], &english), (None, Some(1)));
}

#[test]
fn the_last_choice_beats_the_defaults() {
    let tracks = dual_audio_release();
    let mut without_subtitles = remembering(&tracks, Some(1), None);

    without_subtitles.remembered.subtitles_off = true;

    assert_eq!(
        picked(&tracks, &remembering(&tracks, Some(1), Some(3))),
        (Some(1), Some(3))
    );
    assert_eq!(
        picked(&tracks, &remembering(&tracks, None, Some(1))),
        (Some(2), Some(1))
    );
    assert_eq!(
        select_tracks(&tracks, &without_subtitles),
        TrackSelection {
            audio: TrackChoice::Select(TrackId(1)),
            subtitle: TrackChoice::Off,
        }
    );
}

#[test]
fn remembered_audio_decides_whether_it_is_foreign() {
    let tracks = dual_audio_release();
    let mut japanese = remembering(&tracks, Some(1), None);

    japanese.preferences.subtitle_mode = SubtitleMode::ForeignAudio;

    assert_eq!(picked(&tracks, &japanese), (Some(1), Some(2)));
}

#[test]
fn language_and_role_win_over_reused_ids_and_shuffled_tracks() {
    let saved = remembering(&[audio(1, "jpn", Some("Main"))], Some(1), None);
    let mut episode = [
        audio(1, "en", None),
        audio(2, "ja", Some("Commentary")),
        audio(4, "ja", Some("Main")),
    ];

    for _ in 0..3 {
        episode.rotate_left(1);

        assert_eq!(picked(&episode, &saved).0, Some(4));
    }

    let without_main: Vec<_> = episode
        .into_iter()
        .filter(|track| track.id != TrackId(4))
        .collect();

    assert_eq!(picked(&without_main, &saved).0, Some(1));
}

#[test]
fn tracks_without_a_name_are_told_apart_by_their_place() {
    let alike = [subtitle(1, "en", None), subtitle(2, "en", None)];
    let nameless = [
        track(1, TrackKind::Audio, None, None),
        track(2, TrackKind::Audio, Some("und"), None),
    ];

    assert_eq!(
        picked(&alike, &remembering(&alike, None, Some(2))).1,
        Some(2)
    );
    assert_eq!(
        picked(&nameless, &remembering(&nameless, Some(2), None)).0,
        Some(2)
    );
    assert_eq!(
        picked(&nameless[..1], &remembering(&nameless, Some(2), None)).0,
        None
    );
}

#[test]
fn two_equal_tracks_of_the_chosen_language_beat_another_language() {
    let saved = remembering(&[audio(1, "jpn", Some("Main"))], Some(1), None);
    let episode = [
        audio(1, "en", None),
        audio(2, "ja", None),
        audio(3, "ja", None),
    ];

    assert_eq!(picked(&episode, &saved).0, Some(2));
}

#[test]
fn region_specific_language_beats_same_title_in_another_region() {
    let saved = remembering(&[audio(1, "pt-BR", Some("Main"))], Some(1), None);
    let episode = [
        audio(1, "pt-PT", Some("Main")),
        audio(2, "pt-BR", Some("Brazilian dub")),
    ];

    assert_eq!(picked(&episode, &saved).0, Some(2));
}

#[test]
fn slashed_roles_do_not_become_dialogue() {
    let mut saved = remembering(&[subtitle(1, "eng", Some("Dialogue"))], None, Some(1));

    saved.preferences.subtitle_mode = SubtitleMode::Off;

    for title in ["English / Signs & Songs", "SDH / FX", "English/Commentary"] {
        let other = subtitle(2, "en", Some(title));

        assert_eq!(picked(&[other], &saved).1, None, "{title}");
    }

    let mut forced = subtitle(2, "en", Some("Dialogue"));

    forced.is_forced = true;

    assert_eq!(picked(&[forced], &saved).1, None);
}

#[test]
fn file_names_and_addresses_are_never_kept() {
    let name_of = |title: &str, external: bool| {
        let mut file = subtitle(2, "en", Some(title));

        file.is_external = external;
        signature(&[file], TrackId(2), TrackKind::Subtitle)
            .unwrap()
            .title
    };

    assert_eq!(name_of("Private.Show.Episode.02.ass", true), None);
    assert_eq!(name_of("/private/file.srt", false), None);
    assert_eq!(name_of("https://example.invalid/en", false), None);
    assert_eq!(
        name_of("Private.Show.SDH.srt", true).as_deref(),
        Some("sdh")
    );
    assert_eq!(name_of("Full", false).as_deref(), Some("full"));
}

#[test]
fn the_first_guess_starts_with_the_remembered_language() {
    let tracks = dual_audio_release();
    let japanese = remembering(&tracks, Some(1), None);
    let quiet = plan(&[], &["en"], SubtitleMode::Off);

    assert_eq!(
        japanese.first_guess(),
        [("alang".to_owned(), "jpn,en".to_owned())]
    );
    assert_eq!(quiet.first_guess(), [("sid".to_owned(), "no".to_owned())]);
    assert!(
        plan(&["en=1:x"], &["en"], SubtitleMode::Always)
            .first_guess()
            .is_empty()
    );
}
