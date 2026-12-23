use akaru_app::HomeSection;

use super::{HomeLibraryChoice, State, button, row, table::Described, toggle};
use crate::{SettingControl, SettingRow};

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
    let mut rows = vec![
        toggle(
            "home.backdrop",
            "Layout",
            "Featured backdrop",
            "Show a large picture and a featured title.",
            state.home.backdrop,
        )
        .words("banner hero featured background artwork wallpaper"),
        button(
            "open.appearance",
            "",
            "Card sizes and colours",
            "Change how cards look on Home and in your library.",
            "Look and feel",
        )
        .words("poster size theme"),
    ];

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
                words: "home layout order reorder visibility show hide shelves rows".into(),
                ..row(
                    &format!("home.section:{index}"),
                    if index == 0 { "Home sections" } else { "" },
                    item.section.label(),
                    "",
                )
            }),
    );

    rows.push(
        row(
            "home.libraries",
            "Pin libraries",
            "Libraries on Home",
            "Turn a library on to add it, then move it under Home sections.",
        )
        .words("pin library shelf poster"),
    );

    let choices = home_choices(state);

    if choices.is_empty() && !state.home_loading {
        rows.push(row(
            "home.no-libraries",
            "",
            "No libraries available",
            "Connect a media server or add a folder first.",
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
        "Check your servers for new libraries.",
        "Refresh",
    ));
    rows.push(
        button(
            "home.reset",
            "Reset",
            "Restore default Home",
            "Removes pinned libraries and restores the original order.",
            "Reset layout",
        )
        .words("reset default original"),
    );
    rows
}

#[cfg(test)]
mod tests {
    use akaru_app::ProfileSettings;

    use super::{super::appearance_rows, *};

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
