use std::rc::Rc;

use akaru_app::{
    ProfileSettings,
    settings::{BingeSettings, PlayerStyle, SubtitleMode},
};
use akaru_player::tracks::{language_name, languages};

use super::{
    SettingsHub, State,
    table::{Setting, find, label, labels, named, rows, store},
};
use crate::{AppWindow, SettingRow};

const STYLES: [(&str, PlayerStyle); 4] = [
    ("Match the style", PlayerStyle::Match),
    ("Islands", PlayerStyle::Islands),
    ("Floating", PlayerStyle::Floating),
    ("Big type", PlayerStyle::BigType),
];

type Video = Setting<ProfileSettings>;

const PLAYER: &[Video] = &[
    Video::choice(
        "player.style",
        "Controls",
        |settings| label(&STYLES, &settings.player.style),
        |_| labels(&STYLES),
        |settings, value| store(&mut settings.player.style, named(&STYLES, value)),
    )
    .section("Player look")
    .detail("How the buttons are laid out over the video.")
    .width(520.0)
    .words("player look layout buttons islands floating big type"),
    Video::switch(
        "player.pause-screen",
        "Pause screen",
        |settings| settings.player.pause_screen,
        |settings, on| settings.player.pause_screen = on,
    )
    .detail("Show the story and the next episode when you pause.")
    .words("pause story next episode information"),
];

const SUBTITLES: [(&str, SubtitleMode); 4] = [
    ("Always", SubtitleMode::Always),
    ("Foreign audio", SubtitleMode::ForeignAudio),
    ("Signs and songs", SubtitleMode::SignsOnly),
    ("Off", SubtitleMode::Off),
];

const NO_PREFERENCE: &str = "No preference";
const FIRST_LANGUAGES: [&str; 2] = ["en", "ja"];
const SUBTITLE_SIZES: [u8; 9] = [50, 75, 90, 100, 110, 125, 150, 175, 200];

fn language_label(stored: &str) -> String {
    let names = stored
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .map(|code| language_name(code).unwrap_or_else(|| code.to_owned()))
        .collect::<Vec<_>>();

    if names.is_empty() {
        NO_PREFERENCE.to_owned()
    } else {
        names.join(", ")
    }
}

fn language_labels(stored: &str) -> Vec<String> {
    let first = FIRST_LANGUAGES
        .into_iter()
        .filter_map(language_name)
        .collect::<Vec<_>>();
    let mut others = languages()
        .map(|(_, name)| name.to_owned())
        .filter(|name| !first.contains(name))
        .collect::<Vec<_>>();
    let chosen = language_label(stored);

    others.sort_unstable();

    let mut labels = vec![NO_PREFERENCE.to_owned()];

    labels.extend(first);
    labels.extend(others);
    if !labels.contains(&chosen) {
        labels.insert(1, chosen);
    }
    labels
}

fn store_language(stored: &mut String, label: &str) -> bool {
    let code = if label == NO_PREFERENCE {
        Some("")
    } else {
        languages()
            .find(|(_, name)| *name == label)
            .map(|(code, _)| code)
    };

    if let Some(code) = code {
        code.clone_into(stored);
    }
    code.is_some() || language_label(stored) == label
}

fn size_label(percent: u8) -> String {
    format!("{percent} %")
}

fn size_labels(stored: u8) -> Vec<String> {
    let mut sizes = SUBTITLE_SIZES.to_vec();

    if let Err(place) = sizes.binary_search(&stored) {
        sizes.insert(place, stored);
    }
    sizes.into_iter().map(size_label).collect()
}

const TRACKS: &[Video] = &[
    Video::choice(
        "player.audio-language",
        "Audio language",
        |settings| language_label(&settings.player.audio_language),
        |settings| language_labels(&settings.player.audio_language),
        |settings, value| store_language(&mut settings.player.audio_language, value),
    )
    .section("Audio and subtitles")
    .words("default dub dubbed voice sound track english"),
    Video::choice(
        "player.subtitle-language",
        "Subtitle language",
        |settings| language_label(&settings.player.subtitle_language),
        |settings| language_labels(&settings.player.subtitle_language),
        |settings, value| store_language(&mut settings.player.subtitle_language, value),
    )
    .words("default captions text track english"),
    Video::choice(
        "player.subtitles",
        "Show subtitles",
        |settings| label(&SUBTITLES, &settings.player.subtitle_mode),
        |_| labels(&SUBTITLES),
        |settings, value| store(&mut settings.player.subtitle_mode, named(&SUBTITLES, value)),
    )
    .detail("“Foreign audio” shows them only when you hear another language.")
    .width(520.0)
    .words("default captions forced signs songs off on foreign"),
    Video::amount(
        "player.subtitle-size",
        "Subtitle size",
        |settings| size_label(settings.player.subtitle_scale_percent),
        |settings| size_labels(settings.player.subtitle_scale_percent),
        |settings, value| {
            let chosen = SUBTITLE_SIZES
                .into_iter()
                .find(|size| size_label(*size) == value);

            store(&mut settings.player.subtitle_scale_percent, chosen)
        },
    )
    .words("default captions bigger smaller text scale"),
];

type Episode = Setting<BingeSettings>;

const EPISODES: &[Episode] = &[
    Episode::switch(
        "binge.intro",
        "Skip intros",
        |binge| binge.auto_skip_intro,
        |binge, on| binge.auto_skip_intro = on,
    )
    .section("Episode playback")
    .words("auto skip opening op"),
    Episode::switch(
        "binge.recap",
        "Skip recaps",
        |binge| binge.auto_skip_recap,
        |binge, on| binge.auto_skip_recap = on,
    )
    .words("auto skip previously"),
    Episode::switch(
        "binge.credits",
        "Skip credits",
        |binge| binge.auto_skip_credits,
        |binge, on| binge.auto_skip_credits = on,
    )
    .words("auto skip outro ending ed"),
    Episode::switch(
        "binge.next",
        "Play the next episode automatically",
        |binge| binge.auto_play_next,
        |binge, on| binge.auto_play_next = on,
    )
    .words("autoplay auto play binge"),
];

const VIDEO: &[Video] = &[Video::switch(
    "player.opengl",
    "Use OpenGL for video",
    |settings| settings.player.force_opengl.unwrap_or_default(),
    |settings, on| settings.player.force_opengl = Some(on),
)
.section("Video output")
.detail("Try this if videos stay black or stutter. Restart Akaru to use it.")
.words("graphics renderer hardware acceleration gpu black screen stutter flicker problem")];

impl SettingsHub {
    pub(super) fn change_playback(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        let Some(setting) = find(EPISODES, id) else {
            return [PLAYER, TRACKS, VIDEO]
                .into_iter()
                .any(|table| self.change_profile(ui, table, id, value, |settings| settings));
        };

        self.refresh_stored();

        let initial = binge(&self.state.borrow());
        let value = value.to_owned();

        self.update(ui, move |settings| {
            setting.write(settings.player.binge.get_or_insert(initial), &value);
        });
        true
    }
}

pub(super) fn binge(state: &State) -> BingeSettings {
    state.settings.player.binge.unwrap_or(BingeSettings {
        auto_skip_intro: state.playback.auto_skip_intro,
        auto_skip_recap: state.playback.auto_skip_recap,
        auto_skip_credits: state.playback.auto_skip_credits,
        auto_play_next: state.playback.auto_play_next,
    })
}

pub(super) fn playback(state: &State) -> (BingeSettings, ProfileSettings) {
    let mut settings = state.settings.clone();

    settings
        .player
        .force_opengl
        .get_or_insert(state.playback.force_opengl);

    (binge(state), settings)
}

pub(crate) fn player_rows(binge: &BingeSettings, settings: &ProfileSettings) -> Vec<SettingRow> {
    let mut playback = rows(PLAYER, settings);

    playback.extend(rows(TRACKS, settings));
    playback.extend(rows(EPISODES, binge));
    playback.extend(rows(VIDEO, settings));
    playback
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn player_rows_show_the_saved_look_and_every_style_can_be_chosen() {
        let setting = find(PLAYER, "player.style").unwrap();

        for (name, style) in STYLES {
            let mut settings = ProfileSettings::default();

            settings.player.style = style;
            settings.player.pause_screen = false;

            let rows = player_rows(&Default::default(), &settings);
            let look = rows.iter().find(|row| row.id == "player.style").unwrap();
            let pause = rows
                .iter()
                .find(|row| row.id == "player.pause-screen")
                .unwrap();

            assert_eq!(look.options.row_data(look.selected as usize).unwrap(), name);
            assert!(!pause.checked);

            let mut chosen = ProfileSettings::default();

            assert!(setting.write(&mut chosen, name));
            assert_eq!(chosen.player.style, style);
            assert!(!setting.write(&mut chosen, "Unknown"));
            assert_eq!(chosen.player.style, style);
        }
    }
}
