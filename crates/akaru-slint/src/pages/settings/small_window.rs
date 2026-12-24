use std::rc::Rc;

use akaru_app::{App, SmallWindowPreferences};
use slint::ComponentHandle;

use super::{SettingsHub, table::Described, toggle};
use crate::{AppWindow, SettingRow, SettingsData, mobile::small_window};

const OPENS_ON_LEAVING: &str = "player.small-window";
const ROW_ABOVE: &str = "player.pause-screen";

impl SettingsHub {
    pub(super) fn change_small_window(
        self: &Rc<Self>,
        ui: &AppWindow,
        id: &str,
        value: &str,
    ) -> bool {
        if id != OPENS_ON_LEAVING {
            return false;
        }

        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return true;
        };
        let weak = Rc::downgrade(self);
        let window = ui.as_weak();
        let preferences = SmallWindowPreferences {
            opens_on_leaving: value == "true",
        };

        self.ctx.spawn(
            async move {
                app.set_small_window_preferences(profile.id, preferences)
                    .await
            },
            move |result| {
                let (Some(hub), Some(ui)) = (weak.upgrade(), window.upgrade()) else {
                    return;
                };

                if let Err(error) = result {
                    ui.global::<SettingsData>()
                        .set_message(error.to_string().into());
                }

                hub.render(&ui);
            },
        );

        true
    }
}

pub(super) fn offered_among(mut rows: Vec<SettingRow>, app: &App) -> Vec<SettingRow> {
    if !small_window::is_known() {
        return rows;
    }

    let preferences = app.small_window_preferences().unwrap_or_default();
    let place = rows
        .iter()
        .position(|row| row.id == ROW_ABOVE)
        .map_or(rows.len(), |above| above + 1);

    rows.insert(
        place,
        toggle(
            OPENS_ON_LEAVING,
            "",
            "Small window when you leave Akaru",
            "What you watch goes on in front of other apps.",
            preferences.opens_on_leaving,
        )
        .words("picture in picture pip floating popup mini player background home"),
    );

    rows
}
