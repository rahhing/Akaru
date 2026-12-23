use std::rc::Rc;

use akaru_app::{
    autodl::{Settings, Target},
    streaming::StreamingSettings,
};

use super::{
    SettingsHub, button,
    table::{Setting, find, rows},
};
use crate::{
    SettingRow,
    pages::autodl::{TARGETS, target, target_label},
};

type AutoDownload = Setting<Settings>;

const AUTO_DOWNLOADS: &[AutoDownload] = &[
    AutoDownload::switch(
        "autodl.enabled",
        "Check for new episodes",
        |settings| settings.enabled,
        |settings, on| settings.enabled = on,
    )
    .section("Auto downloader")
    .detail("Looks more often after a show you follow airs.")
    .words("automatic rss auto download"),
    AutoDownload::choice(
        "autodl.target",
        "Send downloads to",
        |settings| target_label(settings.target).to_owned(),
        |_| TARGETS.map(str::to_owned).to_vec(),
        |settings, value| {
            settings.target = target(value);
            true
        },
    )
    .width(472.0),
];

impl SettingsHub {
    pub(super) fn change_auto_downloads(self: &Rc<Self>, id: &str, value: &str) -> bool {
        let Some(setting) = find(AUTO_DOWNLOADS, id) else {
            return false;
        };
        let app = self.ctx.app.clone();
        let Some(owner) = app.active_profile().map(|profile| profile.id) else {
            return true;
        };
        let Ok(snapshot) = app.auto_download_snapshot() else {
            return true;
        };
        let mut settings = snapshot.settings;
        let weak = Rc::downgrade(self);

        setting.write(&mut settings, value);
        self.ctx.spawn(
            async move { app.set_auto_download_settings(owner, settings).await },
            move |result| {
                if let Some(hub) = weak.upgrade()
                    && let Some(ui) = hub.ctx.ui.upgrade()
                {
                    let message = result
                        .err()
                        .map_or_else(String::new, |error| error.to_string());

                    hub.message(&ui, &message);
                    hub.render(&ui);
                }
            },
        );
        true
    }
}

fn missing_target(target: Target, streaming: &StreamingSettings) -> &'static str {
    match target {
        Target::QBittorrent if streaming.qbittorrent.is_none() => {
            "Set up qBittorrent under Download app first."
        }
        Target::Transmission if streaming.transmission.is_none() => {
            "Set up Transmission under Download app first."
        }
        Target::Debrid if streaming.debrid.is_none() => {
            "Connect a debrid service under Media sources first."
        }
        _ => "",
    }
}

pub(crate) fn auto_download_rows(
    settings: &Settings,
    streaming: &StreamingSettings,
) -> Vec<SettingRow> {
    let mut downloads = rows(AUTO_DOWNLOADS, settings);

    for row in &mut downloads {
        if row.id == "autodl.target" {
            row.detail = missing_target(settings.target, streaming).into();
        }
    }

    downloads.push(button(
        "open.autodl",
        "",
        "RSS feeds and folders",
        "Choose where to look for releases and save files.",
        "Manage",
    ));
    downloads
}

#[cfg(test)]
mod tests {
    use akaru_app::DebridProvider;

    use super::*;

    #[test]
    fn new_episodes_say_what_is_missing_before_they_can_be_sent_on() {
        let mut streaming = StreamingSettings::default();

        assert_eq!(missing_target(Target::BuiltIn, &streaming), "");
        assert!(missing_target(Target::QBittorrent, &streaming).contains("qBittorrent"));
        assert!(missing_target(Target::Transmission, &streaming).contains("Transmission"));
        assert!(missing_target(Target::Debrid, &streaming).contains("debrid"));

        streaming.debrid = Some(DebridProvider::TorBox);

        assert_eq!(missing_target(Target::Debrid, &streaming), "");
    }
}
