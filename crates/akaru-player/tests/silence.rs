use akaru_player::profile::{AudioOutput, StartupProfile, play_silently};

fn outputs(profile: &StartupProfile) -> Vec<(String, String)> {
    profile
        .options()
        .into_iter()
        .filter(|(name, _)| name == "ao" || name == "aid")
        .collect()
}

fn only(name: &str, value: &str) -> Vec<(String, String)> {
    vec![(name.to_owned(), value.to_owned())]
}

#[test]
fn nothing_can_be_heard_once_silence_is_asked_for() {
    let named = StartupProfile {
        audio_output: AudioOutput::Named("pcm".to_owned()),
        ..StartupProfile::audio_only()
    };
    let audible = [
        StartupProfile::render_api(),
        StartupProfile::audio_only(),
        named.clone(),
    ];

    assert!(outputs(&StartupProfile::render_api()).is_empty());
    assert_eq!(outputs(&named), only("ao", "pcm"));

    play_silently();

    for profile in &audible {
        assert_eq!(outputs(profile), only("ao", "null"), "{}", profile.name);
    }

    assert_eq!(outputs(&StartupProfile::thumbnail()), only("aid", "no"));
}
