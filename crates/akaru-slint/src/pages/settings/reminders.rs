use super::{SettingsHub, button, table::Described, toggle};
use crate::{
    SettingRow,
    reminders::{self, Standing},
};

const SWITCH: &str = "reminders.episodes";
pub(super) const OPEN_SETTINGS: &str = "reminders.allow";

const PLACE_OF_THE_PERMISSION: &str = if cfg!(target_os = "ios") {
    "Open Settings › Notifications › Akaru and turn on Allow Notifications."
} else {
    "Open the notification settings of Akaru and turn them on."
};

impl SettingsHub {
    pub(super) fn change_reminders(&self, id: &str, value: &str) -> bool {
        if id != SWITCH {
            return false;
        }

        reminders::choose(&self.ctx, value == "true");
        true
    }
}

pub(crate) fn reminder_rows(standing: Standing) -> Vec<SettingRow> {
    if standing == Standing::Impossible {
        return Vec::new();
    }

    let mut rows = vec![
        toggle(
            SWITCH,
            "Notifications",
            "New episodes",
            "Tells you when an episode of a title you follow is out.",
            standing != Standing::Off,
        )
        .words("notification notifications remind reminder reminders alert airing schedule"),
    ];

    if standing == Standing::Refused {
        rows.push(
            button(
                OPEN_SETTINGS,
                "",
                "This device doesn’t allow them yet",
                PLACE_OF_THE_PERMISSION,
                "Open settings",
            )
            .belongs_to(SWITCH)
            .words("notification notifications permission allow"),
        );
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(standing: Standing) -> Vec<(String, bool)> {
        reminder_rows(standing)
            .into_iter()
            .map(|row| (row.id.to_string(), row.checked))
            .collect()
    }

    #[test]
    fn the_switch_is_offered_only_where_the_system_can_remind() {
        assert!(shown(Standing::Impossible).is_empty());
        assert_eq!(shown(Standing::Off), [(SWITCH.to_owned(), false)]);
        assert_eq!(shown(Standing::On), [(SWITCH.to_owned(), true)]);
    }

    #[test]
    fn a_refused_permission_says_where_it_is_given() {
        assert_eq!(
            shown(Standing::Refused),
            [(SWITCH.to_owned(), true), (OPEN_SETTINGS.to_owned(), false)]
        );
    }
}
