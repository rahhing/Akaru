//! Presentation rows for Home layout and appearance preferences.

use akaru_app::{HomeSection, ProfileSettings, settings::CardSize};

use super::{HomeLibraryChoice, State, button, choice, row, toggle};
use crate::{SettingRow, appearance};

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
        "Show full-width artwork above the Home sections.",
        state.home.backdrop,
    )];
    let mut positions = (1..=state.home.items().len())
        .map(|index| format!("Position {index}"))
        .collect::<Vec<_>>();
    positions.push("Hidden".to_owned());

    rows.extend(state.home.items().iter().enumerate().map(|(index, item)| {
        choice(
            &format!("home.section:{index}"),
            if index == 0 {
                "Section order and visibility"
            } else {
                ""
            },
            item.section.label(),
            "",
            if item.visible {
                format!("Position {}", index + 1)
            } else {
                "Hidden".into()
            },
            positions.clone(),
        )
    }));

    rows.push(row(
        "home.libraries",
        "Pin libraries",
        "Libraries on Home",
        "Turn on any library to add a poster row. Its place can be changed above.",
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
        "Restore the built-in layout and remove pinned library rows.",
        "Reset layout",
    ));
    rows
}

pub(super) fn appearance_rows(settings: &ProfileSettings) -> Vec<SettingRow> {
    let labels = appearance::NAVIGATION_STYLES;
    let active = labels
        .iter()
        .find(|(style, _, _)| *style == settings.appearance.navigation_style)
        .map_or("Classic", |(_, label, _)| *label);
    let mut rows = vec![choice(
        "appearance.navigation-style",
        "Navigation",
        "Navigation style",
        "Choose how the navigation bar looks, independently of its position.",
        active.to_owned(),
        labels
            .into_iter()
            .map(|(_, label, _)| label.to_owned())
            .collect(),
    )];
    rows.push(SettingRow {
        kind: 5,
        ..row(
            "appearance.navigation-transparency",
            "Navigation",
            "Navigation transparency",
            "Let artwork show through the navigation surface without fading its controls.",
        )
    });
    rows.push(toggle(
        "appearance.navigation-blur",
        "Navigation",
        "Blur behind navigation",
        "Soften the page beneath a translucent navigation bar.",
        settings.appearance.navigation_blur,
    ));
    rows.extend(card_size_rows(settings));
    rows.push(toggle(
        "appearance.hide-spoilers",
        "Episode cards",
        "Spoiler protection",
        "Hide unwatched episode details until you choose Reveal. Applies to this profile.",
        settings.interface.content.hide_spoilers,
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
            "Card sizes",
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
            "Resize the wide resume cards on Home and in Libraries.",
            settings.appearance.continue_watching_card_size,
        ),
        choice_for(
            "appearance.media-card-size",
            "Media cards",
            "Resize poster cards in media shelves and grids.",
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
            "appearance.navigation-blur",
            "appearance.continue-card-size",
            "appearance.media-card-size",
            "appearance.hide-spoilers",
        ] {
            assert_eq!(appearance.iter().filter(|row| row.id == id).count(), 1);
        }
    }
}
