use std::rc::Rc;

use akaru_app::{
    ProfileSettings,
    settings::{CardSize, MotionPreference, NavigationPosition, NavigationStyle},
};

use super::{
    SettingsHub, row,
    table::{Setting, label, labels, named, rows, store},
};
use crate::{AppWindow, SettingControl, SettingRow, appearance::NAVIGATION_STYLES, styles};

const STYLES: [(&str, NavigationStyle); 2] = [
    (NAVIGATION_STYLES[0].1, NAVIGATION_STYLES[0].0),
    (NAVIGATION_STYLES[1].1, NAVIGATION_STYLES[1].0),
];

const LABEL_CHOICES: [(&str, &str); 3] = [
    ("Icons only", "Icons only"),
    ("On hover", "Automatic"),
    ("Always", "Always"),
];

const SIZES: [(&str, CardSize); 3] = [
    ("Compact", CardSize::Compact),
    ("Default", CardSize::Default),
    ("Large", CardSize::Large),
];

const DEVICE_MOTION: &str = "Like this device";
const FULL_MOTION: &str = "Full";
const REDUCED_MOTION: &str = "Reduced";
const MOTIONS: &[&str] = if cfg!(mobile) {
    &[DEVICE_MOTION, FULL_MOTION, REDUCED_MOTION]
} else {
    &[FULL_MOTION, REDUCED_MOTION]
};

pub(super) const POSITION: &str = "navigation.position";

type Look = Setting<ProfileSettings>;

const LOOK: &[Look] = &[
    Look::choice(
        "appearance.style",
        "Style",
        |settings| styles::of(&settings.appearance.style).name.to_owned(),
        |_| {
            styles::STYLES
                .iter()
                .map(|style| style.name.to_owned())
                .collect()
        },
        |settings, value| {
            store(
                &mut settings.appearance.style,
                styles::by_name(value).map(|style| style.key.to_owned()),
            )
        },
    )
    .section("Style")
    .drawn_as(SettingControl::Styles)
    .words("home navigation look layout design floating poster cinema mosaic stage magazine compact today"),
    Look::choice(
        "navigation.labels",
        "Names in the bar",
        |settings| label_name(settings.interface.navigation.label_choice()).to_owned(),
        |_| LABEL_CHOICES.map(|(_, name)| name.to_owned()).to_vec(),
        |settings, value| {
            let choice = stored_label(value);

            settings.interface.navigation.set_label_choice(choice);
            true
        },
    )
    .detail("Automatic shows names when there is room, or when you point at a side bar. Always keeps a side bar open.")
    .words("labels text expand keep expanded sidebar side menu names icons only on hover room"),
    Look::amount(
        "appearance.navigation-transparency",
        "Bar transparency",
        |settings| settings.appearance.navigation_transparency.to_string(),
        |_| (0..=100).map(|amount| amount.to_string()).collect(),
        |settings, value| {
            let amount = value.parse().ok().filter(|amount| *amount <= 100);

            store(&mut settings.appearance.navigation_transparency, amount)
        },
    )
    .detail("0% is solid.")
    .words("background glass solid transparent transparency opacity opaque blur"),
    Look::choice(
        "appearance.navigation-style",
        "Bar style",
        |settings| label(&STYLES, &settings.appearance.navigation_style),
        |_| labels(&STYLES),
        |settings, value| {
            store(
                &mut settings.appearance.navigation_style,
                named(&STYLES, value),
            )
        },
    )
    .detail("Changes a bar on the left or right.")
    .belongs_to(POSITION)
    .width(248.0)
    .words("sidebar dock floating look shape"),
    Look::choice(
        "appearance.continue-card-size",
        "Continue Watching cards",
        |settings| label(&SIZES, &settings.appearance.continue_watching_card_size),
        |_| labels(&SIZES),
        |settings, value| {
            store(
                &mut settings.appearance.continue_watching_card_size,
                named(&SIZES, value),
            )
        },
    )
    .section("Cards and motion")
    .detail("Wide cards on Home and in your library.")
    .words("resume episode thumbnail size bigger smaller larger"),
    Look::choice(
        "appearance.media-card-size",
        "Media cards",
        |settings| label(&SIZES, &settings.appearance.media_card_size),
        |_| labels(&SIZES),
        |settings, value| {
            store(
                &mut settings.appearance.media_card_size,
                named(&SIZES, value),
            )
        },
    )
    .detail("Posters on shelves and in grids.")
    .words("poster posters cover covers size bigger smaller larger grid"),
    Look::switch(
        "appearance.hide-spoilers",
        "Hide spoilers",
        |settings| settings.interface.content.hide_spoilers,
        |settings, on| settings.interface.content.hide_spoilers = on,
    )
    .detail("Cover unwatched episode details until you reveal them.")
    .words("spoiler spoilers protection reveal thumbnail title description blur"),
    Look::choice(
        "motion.reduce",
        "Animations",
        |settings| motion_name(settings.interface.accessibility.motion).to_owned(),
        |_| MOTIONS.iter().map(|name| (*name).to_owned()).collect(),
        |settings, value| {
            settings.interface.accessibility.motion = motion_named(value);
            true
        },
    )
    .words("animation animations accessibility reduce reduced motion transitions fades effects"),
];

impl SettingsHub {
    pub(super) fn change_look(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        self.change_profile(ui, LOOK, id, value, |settings| settings)
    }
}

fn motion_name(chosen: MotionPreference) -> &'static str {
    match chosen {
        MotionPreference::Reduce => REDUCED_MOTION,
        MotionPreference::System if cfg!(mobile) => DEVICE_MOTION,
        MotionPreference::System | MotionPreference::Full => FULL_MOTION,
    }
}

fn motion_named(name: &str) -> MotionPreference {
    match name {
        "true" | REDUCED_MOTION => MotionPreference::Reduce,
        FULL_MOTION if cfg!(mobile) => MotionPreference::Full,
        _ => MotionPreference::System,
    }
}

fn label_name(stored: &str) -> &str {
    LABEL_CHOICES
        .iter()
        .find(|(choice, _)| *choice == stored)
        .map_or(stored, |(_, name)| name)
}

fn stored_label(name: &str) -> &str {
    LABEL_CHOICES
        .iter()
        .find(|(_, label)| *label == name)
        .map_or(name, |(choice, _)| choice)
}

pub(crate) fn appearance_rows(settings: &ProfileSettings) -> Vec<SettingRow> {
    let after_the_style = 1;
    let mut look = rows(LOOK, settings);

    let position = settings.appearance.navigation_position;

    look.splice(
        after_the_style..after_the_style,
        colour_and_position_rows(on_a_side(position)),
    );
    look
}

pub(super) fn on_a_side(position: NavigationPosition) -> bool {
    matches!(
        position,
        NavigationPosition::Left | NavigationPosition::Right
    )
}

fn colour_and_position_rows(on_a_side: bool) -> [SettingRow; 6] {
    [
        SettingRow {
            kind: SettingControl::Themes,
            words: "appearance dark mode light mode oled default palette preset midnight ember paper skin".into(),
            ..row(
                "appearance.theme",
                "Theme",
                "Theme",
                "Choose a theme for this profile.",
            )
        },
        SettingRow {
            kind: SettingControl::Accents,
            words: "accent color colour artwork swatch highlight".into(),
            ..row(
                "appearance.accent",
                "",
                "Accent",
                "Use the artwork colours or choose your own.",
            )
        },
        SettingRow {
            kind: SettingControl::Themes,
            belongs_to: "more:theme".into(),
            words: "appearance dark mode light mode oled default palette preset midnight ember paper skin".into(),
            ..row(
                "appearance.themes",
                "",
                "More themes",
                "All installed themes and palettes.",
            )
        },
        SettingRow {
            kind: SettingControl::CustomColour,
            words: "color hex picker".into(),
            ..row(
                "appearance.custom-accent",
                "",
                "Custom accent",
                "Choose a colour or enter its hex code.",
            )
        },
        SettingRow {
            kind: SettingControl::CustomColour,
            words: "background custom hex color colour picker".into(),
            ..row(
                "appearance.background",
                "",
                "Custom background",
                "Choose a colour to create a theme.",
            )
        },
        SettingRow {
            kind: SettingControl::Position,
            checked: on_a_side,
            words: "position sidebar side rail dock menu bar navigation top left right bottom".into(),
            ..row(
                POSITION,
                "Navigation",
                "Bar position",
                "Let the style decide, or place the bar on any edge.",
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_choices_reflect_the_saved_navigation_setting() {
        let mut settings = ProfileSettings::default();

        for (choice, name) in [
            ("Icons only", "Icons only"),
            ("On hover", "Automatic"),
            ("Always", "Always"),
        ] {
            settings.interface.navigation.set_label_choice(choice);

            let row = appearance_rows(&settings)
                .into_iter()
                .find(|row| row.id == "navigation.labels")
                .unwrap();

            assert_eq!(row.value, name);
            assert_eq!(stored_label(name), choice);
        }
    }
}
