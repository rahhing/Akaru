use std::rc::Rc;

use akaru_app::{LibraryRoot, PresencePreferences, link::LinkPreferences};
use slint::ComponentHandle;

use super::{
    SettingsHub, button, choice,
    table::{Described, Setting, find, named_width, rows},
};
use crate::{AppWindow, SettingRow, SettingsData, form::BUILT_FOR_TOUCH};

const TRACKERS: &str = "anilist myanimelist mal trakt simkl mdblist tracking tracker rewatch sign in log in login log out password token sync profile account";

type Discord = Setting<PresencePreferences>;

const DISCORD: &[Discord] = &[
    Discord::switch(
        "discord",
        "Share what I watch",
        |presence| presence.discord,
        |presence, on| presence.discord = on,
    )
    .section("Discord")
    .detail("Friends see the title, episode and time.")
    .words("rich presence status privacy activity"),
    Discord::switch(
        "discord.cover-art",
        "Show cover art",
        |presence| presence.cover_art,
        |presence, on| presence.cover_art = on,
    )
    .detail("Use the Akaru icon when no cover is available.")
    .belongs_to("discord")
    .words("rich presence poster picture"),
    Discord::switch(
        "discord.reading",
        "Share what I read",
        |presence| presence.reading,
        |presence, on| presence.reading = on,
    )
    .detail("Friends see the title and your progress.")
    .belongs_to("discord")
    .words("rich presence manga book"),
];

type Link = Setting<LinkPreferences>;

const LINK: &[Link] = &[
    Link::switch(
        "link.enabled",
        "Use Akaru Link",
        |link| link.enabled,
        |link, on| link.enabled = on,
    )
    .section("Akaru Link")
    .detail("Adds Akaru Link to the menu.")
    .words("pair phone devices share watch together"),
    Link::switch(
        "link.remote",
        "Allow remote control",
        |link| link.companion_remote,
        |link, on| link.companion_remote = on,
    )
    .detail("Allow paired devices you approve to play and pause this device.")
    .belongs_to("link.enabled")
    .words("companion remote control phone"),
    Link::switch(
        "link.host",
        "Akaru Host",
        |link| link.host,
        |link, on| link.host = on,
    )
    .detail("Read novels aloud for your paired devices, with the voices on this computer. Works while Akaru is open here.")
    .belongs_to("link.enabled")
    .words("read aloud voices listen novels phone tts speech"),
];
const NO_VOICE_TO_SHARE: &str =
    "There is no voice on this computer yet. Download one under Reading, Read aloud.";

impl SettingsHub {
    pub(super) fn change_sharing(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        if let Some(setting) = find(DISCORD, id) {
            if id == "discord" {
                self.fold(ui, id, value == "true");
            }

            self.set_presence(ui, |preferences| {
                setting.write(preferences, value);
            });
            return true;
        }

        let linked = id == "link.library" || find(LINK, id).is_some();

        if linked {
            self.change_link(ui, id, value);
        }
        linked
    }

    fn set_presence(&self, ui: &AppWindow, change: impl FnOnce(&mut PresencePreferences)) {
        let (preferences, profile) = {
            let mut state = self.state.borrow_mut();

            change(&mut state.presence);
            (state.presence, state.profile.clone())
        };

        self.ctx.configure_presence(ui, preferences);
        self.render(ui);

        let Some(profile) = profile else {
            return;
        };
        let app = self.ctx.app.clone();
        let window = self.ctx.ui.clone();

        self.ctx.runtime.spawn(async move {
            if let Err(error) = app.set_presence_preferences(profile, preferences).await {
                let text = format!("Could not save the Discord setting: {error}");
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>().set_message(text.into());
                });
            }
        });
    }

    fn change_link(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) {
        if ui.global::<SettingsData>().get_working() {
            return;
        }

        let Some(profile) = self.ctx.app.active_profile() else {
            return;
        };
        let Ok(mut preferences) = self.ctx.app.link_preferences() else {
            return;
        };

        if let Some(setting) = find(LINK, id) {
            setting.write(&mut preferences, value);
        } else {
            let roots = &self.state.borrow().roots;

            preferences.shared_root = roots
                .iter()
                .find(|root| folder_label(roots, root) == value)
                .map(|root| root.id.clone());
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let toggled = id == "link.enabled";
        let starts_hosting = id == "link.host" && preferences.host;

        self.working(ui, true, "");
        self.ctx.spawn(
            async move {
                let result = app.set_link_preferences(profile.id, preferences).await;
                let has_no_voice = starts_hosting && !app.has_voices_to_share().await;

                (result, has_no_voice)
            },
            move |(result, has_no_voice)| {
                let Some(hub) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = hub.ctx.ui.upgrade() else {
                    return;
                };
                let message = match result {
                    Err(error) => error.to_string(),
                    Ok(()) if has_no_voice => NO_VOICE_TO_SHARE.to_owned(),
                    Ok(()) => String::new(),
                };

                hub.working(&ui, false, &message);

                if toggled {
                    let enabled = hub
                        .ctx
                        .app
                        .link_preferences()
                        .is_ok_and(|preferences| preferences.enabled);

                    hub.fold(&ui, "link.enabled", enabled);
                }

                hub.render(&ui);
            },
        );
    }
}

pub(crate) fn app_rows(presence: PresencePreferences) -> Vec<SettingRow> {
    let shown = if presence.discord { DISCORD.len() } else { 1 };
    let mut sharing = vec![
        button(
            "open.accounts",
            "Profiles and trackers",
            "Profiles and accounts",
            "Connect AniList or check your other trackers.",
            "Manage",
        )
        .words(TRACKERS),
    ];

    sharing.extend(rows(&DISCORD[..shown], &presence));
    sharing
}

fn folder_label(roots: &[LibraryRoot], folder: &LibraryRoot) -> String {
    let name = folder.directory.file_name();
    let shared = roots
        .iter()
        .filter(|root| root.directory.file_name() == name)
        .count()
        > 1;

    match name {
        Some(name) if !shared => name.to_string_lossy().into_owned(),
        _ => folder.directory.to_string_lossy().into_owned(),
    }
}

fn shared_folder_row(preferences: &LinkPreferences, roots: &[LibraryRoot]) -> SettingRow {
    let id = "link.library";
    let label = "Shared folder";

    if roots.is_empty() {
        return button(
            id,
            "",
            label,
            "Add a media folder first to share it.",
            "Add folder",
        );
    }

    let none = "None".to_owned();
    let selected = roots
        .iter()
        .find(|root| Some(&root.id) == preferences.shared_root.as_ref())
        .map_or_else(|| none.clone(), |root| folder_label(roots, root));
    let options: Vec<_> = std::iter::once(none)
        .chain(roots.iter().map(|root| folder_label(roots, root)))
        .collect();
    let width = named_width(options.len());

    choice(
        id,
        "",
        label,
        "Paired devices can browse and play files from this folder.",
        selected,
        options,
    )
    .width(width)
}

pub(crate) fn link_rows(preferences: &LinkPreferences, roots: &[LibraryRoot]) -> Vec<SettingRow> {
    let mut link = rows(LINK, preferences);

    if BUILT_FOR_TOUCH {
        link.retain(|row| row.id != "link.host");
    }

    if !preferences.enabled {
        link.truncate(1);
        return link;
    }

    link.insert(
        1,
        shared_folder_row(preferences, roots)
            .belongs_to("link.enabled")
            .words("share files folder"),
    );
    link.push(
        button(
            "link.open",
            "",
            "Paired devices",
            "See your devices and what they may do.",
            "Open Akaru Link",
        )
        .belongs_to("link.enabled")
        .words("pair phone devices"),
    );
    link
}

#[cfg(test)]
mod tests {
    use akaru_app::LibraryRootId;

    use super::*;
    use crate::SettingControl;

    #[test]
    fn discord_cover_setting_follows_the_profile_and_requires_sharing() {
        let mut preferences = PresencePreferences::default();
        let cover = |preferences| {
            app_rows(preferences)
                .into_iter()
                .find(|row| row.id == "discord.cover-art")
                .map(|row| row.checked)
        };

        assert_eq!(cover(preferences), None);

        preferences.discord = true;

        assert_eq!(cover(preferences), Some(true));

        preferences.cover_art = false;

        assert_eq!(cover(preferences), Some(false));
    }

    #[test]
    fn shared_folders_show_their_name_unless_two_share_it() {
        let folder = |id: &str, path: &str| LibraryRoot::new(LibraryRootId::new(id), path);
        let roots = [
            folder("a", "/Media/Films"),
            folder("b", "/Backup/Films"),
            folder("c", "/Media/Shows"),
        ];
        let labels = roots
            .iter()
            .map(|root| folder_label(&roots, root))
            .collect::<Vec<_>>();

        assert_eq!(labels, ["/Media/Films", "/Backup/Films", "Shows"]);
        assert_eq!(
            shared_folder_row(&Default::default(), &[]).kind,
            SettingControl::Button
        );
    }
}
