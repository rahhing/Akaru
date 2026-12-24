use slint::{ComponentHandle, SharedString};

use super::row;
use crate::{AppWindow, Form, SettingRow, text::OWN_FOLDER};

const FOLDER: &str = "library.remove:";

const FILES: &[&str] = &[
    "library.add",
    "link.library",
    "downloads.folder",
    "downloads.folder-reset",
    "transfer.export",
    "transfer.import",
];
const DESKTOP: &[&str] = &[
    "discord",
    "discord.cover-art",
    "discord.reading",
    "player.opengl",
];
const PLACED_BAR: &[&str] = &[
    "navigation.position",
    "navigation.labels",
    "appearance.navigation-style",
    "appearance.navigation-transparency",
];

#[derive(Clone, Copy)]
pub(super) struct Device {
    pub(super) touch: bool,
    pub(super) phone: bool,
}

impl Device {
    pub(super) fn of(ui: &AppWindow) -> Self {
        let form = ui.global::<Form>();

        Self {
            touch: form.get_touch(),
            phone: form.get_phone(),
        }
    }

    fn offers(self, id: &str) -> bool {
        !(self.touch && (FILES.contains(&id) || DESKTOP.contains(&id) || concerns_keys(id))
            || self.phone && PLACED_BAR.contains(&id))
    }

    fn describe(self, setting: &mut SettingRow) {
        if self.touch && setting.id.starts_with(FOLDER) {
            *setting = row(
                "library.own-folder",
                &setting.section,
                OWN_FOLDER,
                "Films, shows, manga and books in it appear in Akaru. Put them there with the Files app or from a computer.",
            );
        }
    }

    pub(super) fn keep(self, rows: &mut Vec<SettingRow>) {
        let mut heading = SharedString::new();

        rows.retain_mut(|row| {
            if !row.section.is_empty() {
                heading = SharedString::new();
            }

            if !self.offers(&row.id) {
                if !row.section.is_empty() {
                    heading = row.section.clone();
                }
                return false;
            }

            if !heading.is_empty() {
                row.section = std::mem::take(&mut heading);
            }
            self.describe(row);
            true
        });
    }
}

fn concerns_keys(id: &str) -> bool {
    id.starts_with("shortcut") || id == "more:shortcuts"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::settings::button;

    #[test]
    fn a_group_keeps_its_heading_when_its_first_row_is_left_out() {
        let phone = Device {
            touch: true,
            phone: true,
        };
        let mut rows = vec![
            button("discord", "Discord", "", "", ""),
            button("downloads.folder", "Downloads", "", "", ""),
            button("downloads.concurrency", "", "", "", ""),
            button("downloads.free", "", "", "", ""),
            button("link.enabled", "Akaru Link", "", "", ""),
        ];

        phone.keep(&mut rows);

        let kept: Vec<_> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.section.as_str()))
            .collect();

        assert_eq!(
            kept,
            [
                ("downloads.concurrency", "Downloads"),
                ("downloads.free", ""),
                ("link.enabled", "Akaru Link"),
            ]
        );
    }

    #[test]
    fn a_phone_names_its_own_folder_and_keeps_it() {
        let phone = Device {
            touch: true,
            phone: true,
        };
        let mut rows = vec![button(
            "library.remove:0",
            "Folders",
            "/var/mobile/Documents",
            "",
            "Remove",
        )];

        phone.keep(&mut rows);

        assert_eq!(rows[0].section, "Folders");
        assert_eq!(rows[0].label, OWN_FOLDER);
        assert_eq!(rows[0].kind, crate::SettingControl::Information);
        assert!(rows[0].action.is_empty());
    }

    #[test]
    fn a_phone_leaves_out_what_only_a_computer_can_do() {
        let phone = Device {
            touch: true,
            phone: true,
        };
        let tablet = Device {
            touch: true,
            phone: false,
        };
        let computer = Device {
            touch: false,
            phone: false,
        };

        assert!(!phone.offers("library.add"));
        assert!(!phone.offers("discord"));
        assert!(!phone.offers("navigation.position"));
        assert!(!phone.offers("shortcut:Back"));
        assert!(phone.offers("player.pause-screen"));

        assert!(!tablet.offers("transfer.import"));
        assert!(!tablet.offers("shortcuts.reset"));
        assert!(tablet.offers("navigation.position"));

        assert!(
            FILES
                .iter()
                .chain(DESKTOP)
                .chain(PLACED_BAR)
                .chain(&["shortcut:Back", "shortcuts.reset", "more:shortcuts"])
                .all(|id| computer.offers(id))
        );
    }
}
