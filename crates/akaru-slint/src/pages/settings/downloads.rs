use akaru_app::{EngineSettings, MobileData};

use super::{
    SettingsHub, button,
    table::{Described, Setting, find, rows, store},
    toggle,
};
use crate::{AppWindow, SettingRow};

const MOBILE_DATA: &str = "downloads.mobile-data";
const MEBIBYTE: u64 = 1024 * 1024;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;
const FREE_SPACE_CHOICES_GIB: [u64; 5] = [1, 5, 10, 20, 50];
const CONCURRENCY_CHOICES: [usize; 6] = [1, 2, 3, 4, 5, 6];
const SERVER_CONCURRENCY_CHOICES: [usize; 4] = [1, 2, 3, 4];

type Limit = Setting<EngineSettings>;

const LIMITS: &[Limit] = &[
    Limit::amount(
        "downloads.concurrency",
        "Simultaneous downloads",
        |engine| engine.global_concurrency.to_string(),
        |_| CONCURRENCY_CHOICES.map(|count| count.to_string()).to_vec(),
        |engine, value| store(&mut engine.global_concurrency, value.parse().ok()),
    )
    .words("speed concurrent limits parallel"),
    Limit::amount(
        "downloads.per-server",
        "Downloads per media server",
        |engine| engine.server_concurrency.to_string(),
        |_| {
            SERVER_CONCURRENCY_CHOICES
                .map(|count| count.to_string())
                .to_vec()
        },
        |engine, value| {
            let accepted = store(&mut engine.server_concurrency, value.parse().ok());

            engine.plex_concurrency = engine.plex_concurrency.min(engine.server_concurrency);
            accepted
        },
    )
    .detail("Plex always uses one at a time.")
    .belongs_to("more:downloads")
    .words("speed concurrent limits parallel"),
    Limit::amount(
        "downloads.free",
        "Keep free space",
        |engine| free_space_label(engine.min_free_bytes),
        reserves,
        |engine, value| store(&mut engine.min_free_bytes, parse_free_space(value)),
    )
    .detail("Downloads pause when less than this is left.")
    .width(112.0)
    .words("disk disc reserve storage minimum space full"),
];

impl SettingsHub {
    pub(super) fn change_downloads(&self, ui: &AppWindow, id: &str, value: &str) -> bool {
        if id == MOBILE_DATA {
            self.allow_mobile_data(ui, value == "true");
            return true;
        }

        let Some(setting) = find(LIMITS, id) else {
            return false;
        };
        let mut settings = self.ctx.app.download_settings();

        if setting.write(&mut settings, value) {
            self.save_downloads(ui, settings);
        }
        true
    }

    fn allow_mobile_data(&self, ui: &AppWindow, allowed: bool) {
        let rule = if allowed {
            MobileData::Allowed
        } else {
            MobileData::OnlyWifi
        };

        if let Err(error) = self.ctx.app.set_mobile_data(rule) {
            self.message(ui, &format!("Could not save download settings: {error}"));
        }

        self.render(ui);
    }
}

fn mobile_data_row(rule: MobileData) -> SettingRow {
    toggle(
        MOBILE_DATA,
        "",
        "Download over mobile data",
        "Automatic downloads always wait for Wi‑Fi.",
        rule == MobileData::Allowed,
    )
    .words("cellular wifi wi-fi metered roaming data")
}

fn free_space_label(bytes: u64) -> String {
    if bytes >= GIBIBYTE && bytes.is_multiple_of(GIBIBYTE) {
        format!("{} GB", bytes / GIBIBYTE)
    } else if bytes >= MEBIBYTE && bytes.is_multiple_of(MEBIBYTE) {
        format!("{} MB", bytes / MEBIBYTE)
    } else {
        format!("{bytes} B")
    }
}

fn parse_free_space(label: &str) -> Option<u64> {
    let (number, unit) = label.split_once(' ')?;
    let scale = match unit {
        "GB" => GIBIBYTE,
        "MB" => MEBIBYTE,
        "B" => 1,
        _ => return None,
    };
    number.parse::<u64>().ok()?.checked_mul(scale)
}

pub(crate) fn download_rows(
    settings: &EngineSettings,
    mobile_data: Option<MobileData>,
) -> Vec<SettingRow> {
    let folder = settings.custom_root.as_ref().map_or_else(
        || "Akaru’s own downloads folder".to_owned(),
        |root| root.display().to_string(),
    );
    let mut downloads = vec![
        button(
            "downloads.folder",
            "Downloads",
            "Download folder",
            &folder,
            "Change",
        )
        .words("location path directory save"),
    ];

    if settings.custom_root.is_some() {
        downloads.push(button(
            "downloads.folder-reset",
            "",
            "Use the default folder",
            "",
            "Reset",
        ));
    }

    downloads.extend(mobile_data.map(mobile_data_row));
    downloads.extend(rows(LIMITS, settings));
    downloads
}

fn reserves(settings: &EngineSettings) -> Vec<String> {
    let default_reserve = EngineSettings::default().min_free_bytes;
    let mut reserves = vec![default_reserve, settings.min_free_bytes];

    reserves.extend(FREE_SPACE_CHOICES_GIB.map(|size| size * GIBIBYTE));
    reserves.sort_unstable();
    reserves.dedup();
    reserves.into_iter().map(free_space_label).collect()
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn download_disk_reserve_shows_and_preserves_exact_values() {
        let defaults = EngineSettings::default();

        for (bytes, label) in [
            (defaults.min_free_bytes, "64 MB"),
            (3 * GIBIBYTE, "3 GB"),
            (7 * MEBIBYTE + 1, "7340033 B"),
            (0, "0 B"),
        ] {
            let settings = EngineSettings {
                min_free_bytes: bytes,
                ..defaults.clone()
            };
            let row = download_rows(&settings, None)
                .into_iter()
                .find(|row| row.id == "downloads.free")
                .unwrap();

            assert_eq!(row.value.as_str(), label);
            assert!(row.options.iter().any(|option| option == row.value));
            assert_eq!(parse_free_space(label), Some(bytes));
        }

        assert_eq!(parse_free_space("18446744073709551615 GB"), None);
        assert_eq!(parse_free_space("1 invalid"), None);
    }

    #[test]
    fn mobile_data_is_offered_in_the_open_on_a_phone_only() {
        let settings = EngineSettings::default();
        let place = |rows: &[SettingRow], id: &str| rows.iter().position(|row| row.id == id);

        let phone = download_rows(&settings, Some(MobileData::OnlyWifi));
        let computer = download_rows(&settings, None);
        let first_hidden = phone.iter().position(|row| !row.belongs_to.is_empty());

        assert!(place(&phone, MOBILE_DATA) < first_hidden);
        assert!(place(&phone, MOBILE_DATA).is_some());
        assert_eq!(place(&computer, MOBILE_DATA), None);
    }
}
