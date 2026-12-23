use std::rc::Rc;

use akaru_app::{
    ProfileSettings,
    settings::{BingeSettings, PlayerStyle},
};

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

const VIDEO: &[Video] = &[
    Video::switch(
        "player.opengl",
        "Use OpenGL for video",
        |settings| settings.player.force_opengl.unwrap_or_default(),
        |settings, on| settings.player.force_opengl = Some(on),
    )
    .section("Video output")
    .detail("Try this if videos stay black or stutter. Restart Akaru to use it.")
    .belongs_to("more:video")
    .words("graphics renderer hardware acceleration gpu black screen stutter flicker problem"),
    Video::switch(
        "player.details",
        "Show technical video details",
        |settings| settings.player.show_video_details,
        |settings, on| settings.player.show_video_details = on,
    )
    .detail("Adds them above the settings menu in the player.")
    .words("renderer diagnostics advanced output codec technical"),
];

impl SettingsHub {
    pub(super) fn change_playback(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        let Some(setting) = find(EPISODES, id) else {
            return [PLAYER, VIDEO]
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
