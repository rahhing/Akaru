use akaru_app::{
    HomeSection, ProfileSettings,
    settings::{CardSize, MotionPreference},
};

use super::{HomeLibraryChoice, State, button, choice, row, toggle};
use crate::{SettingControl, SettingRow, appearance, styles};

const LABEL_CHOICES: [(&str, &str); 3] = [
    ("Icons only", "Icons only"),
    ("On hover", "Automatic"),
    ("Always", "Always"),
];

fn label_name(stored: &str) -> &str {
    LABEL_CHOICES
        .iter()
        .find(|(choice, _)| *choice == stored)
        .map_or(stored, |(_, name)| name)
}

pub(super) fn stored_label(name: &str) -> &str {
    LABEL_CHOICES
        .iter()
        .find(|(_, label)| *label == name)
        .map_or(name, |(choice, _)| choice)
}

pub(super) fn home_choices(state: &State) -> Vec<HomeLibraryChoice> {
    let mut choices = state.home_libraries.clone();

    for item in state.home.items() {
        let HomeSection::Library { source, name } = &item.section else {
            continue;
        };
        if !choices.iter().any(|library| library.source == *source) {
            choices.push(HomeLibraryChoice {
                source: source.clone(),
                name: name.clone(),
                detail: "Currently unavailable".to_owned(),
            });
        }
    }
    choices
}

pub(super) fn home_rows(state: &State) -> Vec<SettingRow> {
    let mut rows = vec![toggle(
        "home.backdrop",
        "Layout",
        "Featured backdrop",
        "Show a large picture and a featured title.",
        state.home.backdrop,
    )];

    rows.extend(
        state
            .home
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| SettingRow {
                kind: SettingControl::HomeItem,
                checked: item.visible,
                slot: state.home_slots.get(index).copied().unwrap_or(index) as i32,
                value: if item.visible {
                    format!("Position {}", index + 1).into()
                } else {
                    "Hidden".into()
                },
                ..row(
                    &format!("home.section:{index}"),
                    if index == 0 { "Home sections" } else { "" },
                    item.section.label(),
                    "",
                )
            }),
    );

    rows.push(row(
        "home.libraries",
        "Pin libraries",
        "Libraries on Home",
        "Change the order in Home sections above.",
    ));

    let choices = home_choices(state);

    if choices.is_empty() && !state.home_loading {
        rows.push(row(
            "home.no-libraries",
            "",
            "No libraries available",
            "Connect a media server or add a local media folder.",
        ));
    }
    if state.home_loading {
        rows.push(row("home.loading", "", "Finding libraries…", ""));
    }
    rows.extend(choices.iter().enumerate().map(|(index, library)| {
        toggle(
            &format!("home.pin:{index}"),
            "",
            &library.name,
            &library.detail,
            state.home.is_pinned(&library.source),
        )
    }));
    rows.push(button(
        "home.refresh",
        "",
        "Find libraries again",
        "",
        "Refresh",
    ));
    rows.push(button(
        "home.reset",
        "Reset",
        "Restore default Home",
        "Remove pinned rows and restore the original order.",
        "Reset layout",
    ));
    rows.push(button(
        "open.appearance",
        "",
        "Card sizes and colours",
        "Change how cards look on Home and in your library.",
        "Look and feel",
    ));
    rows
}

pub(crate) fn appearance_rows(settings: &ProfileSettings) -> Vec<SettingRow> {
    let labels = appearance::NAVIGATION_STYLES;
    let active = labels
        .iter()
        .find(|(style, _, _)| *style == settings.appearance.navigation_style)
        .map_or("Classic", |(_, label, _)| *label);

    let mut rows = vec![
        choice(
            "appearance.style",
            "Style",
            "Style",
            "Changes Home and the way you move through the app.",
            styles::of(&settings.appearance.style).name.to_owned(),
            styles::STYLES
                .iter()
                .map(|style| style.name.to_owned())
                .collect(),
        ),
        SettingRow {
            kind: SettingControl::Themes,
            ..row(
                "appearance.theme",
                "Theme",
                "Theme",
                "Choose a theme for this profile.",
            )
        },
        SettingRow {
            kind: SettingControl::Accents,
            ..row(
                "appearance.accent",
                "",
                "Accent",
                "Use the artwork colours or choose your own.",
            )
        },
        SettingRow {
            kind: SettingControl::Themes,
            ..row(
                "appearance.themes",
                "",
                "More themes",
                "All installed themes and palettes.",
            )
        },
        SettingRow {
            kind: SettingControl::CustomColour,
            ..row(
                "appearance.custom-accent",
                "",
                "Custom accent",
                "Choose a colour or enter its hex code.",
            )
        },
        SettingRow {
            kind: SettingControl::CustomColour,
            ..row(
                "appearance.background",
                "",
                "Custom background",
                "Choose a colour to create a theme.",
            )
        },
        SettingRow {
            kind: SettingControl::Position,
            ..row(
                "navigation.position",
                "Navigation",
                "Bar position",
                "Let the style of Home bring its own, or place the bar on any edge.",
            )
        },
        choice(
            "navigation.labels",
            "",
            "Names",
            "Automatic shows names when there is room, or when you point at a side bar.",
            label_name(settings.interface.navigation.label_choice()).to_owned(),
            LABEL_CHOICES.map(|(_, name)| name.to_owned()).to_vec(),
        ),
        choice(
            "appearance.navigation-transparency",
            "",
            "Transparency",
            "0% is solid.",
            settings.appearance.navigation_transparency.to_string(),
            (0..=100).map(|amount| amount.to_string()).collect(),
        ),
        choice(
            "appearance.navigation-style",
            "",
            "Bar style",
            "",
            active.to_owned(),
            labels
                .into_iter()
                .map(|(_, label, _)| label.to_owned())
                .collect(),
        ),
    ];

    rows.extend(card_size_rows(settings));
    rows.push(toggle(
        "appearance.hide-spoilers",
        "",
        "Hide spoilers",
        "Cover unwatched episode details until you reveal them.",
        settings.interface.content.hide_spoilers,
    ));
    rows.push(choice(
        "motion.reduce",
        "",
        "Animations",
        "",
        if settings.interface.accessibility.motion == MotionPreference::Reduce {
            "Reduced"
        } else {
            "Full"
        }
        .to_owned(),
        vec!["Full".to_owned(), "Reduced".to_owned()],
    ));
    rows
}

fn card_size_rows(settings: &ProfileSettings) -> Vec<SettingRow> {
    let choice_for = |id, label, detail, size| {
        let value = match size {
            CardSize::Compact => "Compact",
            CardSize::Default => "Default",
            CardSize::Large => "Large",
        };
        choice(
            id,
            if id == "appearance.continue-card-size" {
                "Cards and motion"
            } else {
                ""
            },
            label,
            detail,
            value.to_owned(),
            ["Compact", "Default", "Large"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
    };
    vec![
        choice_for(
            "appearance.continue-card-size",
            "Continue Watching cards",
            "Wide cards on Home and in your library.",
            settings.appearance.continue_watching_card_size,
        ),
        choice_for(
            "appearance.media-card-size",
            "Media cards",
            "Posters on shelves and in grids.",
            settings.appearance.media_card_size,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoiler_protection_follows_the_profile_and_defaults_off() {
        let mut settings = ProfileSettings::default();
        let enabled = |settings: &ProfileSettings| {
            appearance_rows(settings)
                .into_iter()
                .find(|row| row.id == "appearance.hide-spoilers")
                .unwrap()
                .checked
        };

        assert!(!enabled(&settings));

        settings.interface.content.hide_spoilers = true;

        assert!(enabled(&settings));
        assert!(!enabled(&ProfileSettings::default()));
    }

    #[test]
    fn layout_choices_keep_the_public_setting_ids() {
        let home = home_rows(&State::default());
        let appearance = appearance_rows(&ProfileSettings::default());

        for id in ["home.backdrop", "home.refresh", "home.reset"] {
            assert_eq!(home.iter().filter(|row| row.id == id).count(), 1);
        }
        for id in [
            "appearance.navigation-style",
            "appearance.navigation-transparency",
            "appearance.continue-card-size",
            "appearance.media-card-size",
            "appearance.hide-spoilers",
        ] {
            assert_eq!(appearance.iter().filter(|row| row.id == id).count(), 1);
        }
    }
}
