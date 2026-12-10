use std::collections::{BTreeMap, BTreeSet};

use md5::{Digest, Md5};
use url::Url;

use crate::{
    import::{ImportError, Section},
    schema::{BridgeData, ConnectionConfig, OfflineAction, ProfileConfig, ScopedValue},
    settings::allowed,
};

pub fn download_tag(global_key: &str) -> String {
    let digest = Md5::digest(global_key.as_bytes());
    let [a, b, c, d, ..] = &digest[..] else {
        unreachable!()
    };

    format!("{a:02x}{b:02x}{c:02x}{d:02x}")
}

fn require(value: &str, section: Section, field: &'static str) -> Result<(), ImportError> {
    if value.trim().is_empty() {
        return Err(ImportError::Empty { section, field });
    }

    Ok(())
}

fn urls<'a>(
    values: impl IntoIterator<Item = &'a str>,
    section: Section,
    field: &'static str,
    allow_relative: bool,
) -> Result<(), ImportError> {
    for value in values {
        if allow_relative
            && value.starts_with('/')
            && !value.starts_with("//")
            && !value.contains(['?', '#', '\\', '\r', '\n', '\t'])
        {
            continue;
        }

        let safe = Url::parse(value).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });

        if !safe {
            return Err(ImportError::Url { section, field });
        }
    }

    Ok(())
}

pub(crate) fn validate(data: &BridgeData) -> Result<(), ImportError> {
    let profiles = data
        .profiles
        .iter()
        .map(|row| row.id.as_str())
        .collect::<BTreeSet<_>>();
    let connections = data
        .connections
        .iter()
        .map(|row| (row.id.as_str(), &row.config))
        .collect::<BTreeMap<_, _>>();
    let downloads = data
        .downloads
        .iter()
        .map(|row| row.global_key.as_str())
        .collect::<BTreeSet<_>>();
    let rules = data
        .sync_rules
        .iter()
        .map(|row| (row.id, row.profile_id.as_deref()))
        .collect::<BTreeSet<_>>();

    let profile = |id: &str, section| {
        if profiles.contains(id) {
            Ok(())
        } else {
            Err(ImportError::Profile {
                section,
                id: id.into(),
            })
        }
    };
    let download = |id: &str, section| {
        if downloads.contains(id) {
            Ok(())
        } else {
            Err(ImportError::Download {
                section,
                id: id.into(),
            })
        }
    };

    for row in &data.profiles {
        require(&row.id, Section::Profiles, "id")?;
        require(&row.display_name, Section::Profiles, "displayName")?;
        urls(
            row.avatar_thumb_url.as_deref(),
            Section::Profiles,
            "avatarThumbUrl",
            true,
        )?;

        if let ProfileConfig::PlexHome {
            parent_connection_id: Some(id),
            ..
        } = &row.config
            && !matches!(
                connections.get(id.as_str()),
                Some(ConnectionConfig::Plex { .. })
            )
        {
            return Err(ImportError::Connection {
                section: Section::Profiles,
                id: id.clone(),
            });
        }
    }

    for row in &data.connections {
        require(&row.id, Section::Connections, "id")?;

        match &row.config {
            ConnectionConfig::Plex { servers, .. } => {
                for server in servers {
                    require(
                        &server.machine_identifier,
                        Section::Connections,
                        "machineIdentifier",
                    )?;
                    urls(
                        server.base_urls.iter().map(String::as_str),
                        Section::Connections,
                        "baseUrls",
                        false,
                    )?;
                }
            }
            ConnectionConfig::Jellyfin(server) | ConnectionConfig::Emby(server) => {
                require(
                    &server.server_machine_id,
                    Section::Connections,
                    "serverMachineId",
                )?;
                require(&server.user_id, Section::Connections, "userId")?;
                urls(
                    [server.base_url.as_str()],
                    Section::Connections,
                    "baseUrl",
                    false,
                )?;
                urls(
                    server.base_urls.iter().map(String::as_str),
                    Section::Connections,
                    "baseUrls",
                    false,
                )?;
            }
        }
    }

    for row in &data.profile_connections {
        profile(&row.profile_id, Section::ProfileConnections)?;

        if !connections.contains_key(row.connection_id.as_str()) {
            return Err(ImportError::Connection {
                section: Section::ProfileConnections,
                id: row.connection_id.clone(),
            });
        }
    }

    for row in &data.settings {
        if let Some(id) = &row.profile_id {
            profile(id, Section::Settings)?;
        }
        if !allowed(row) {
            return Err(ImportError::Setting {
                key: row.key.clone(),
            });
        }
    }

    for row in &data.hidden_libraries {
        profile(&row.profile_id, Section::HiddenLibraries)?;
        require(
            &row.library_global_key,
            Section::HiddenLibraries,
            "libraryGlobalKey",
        )?;
    }

    for row in &data.scoped_player_preferences {
        let scope = row
            .scope_key
            .strip_prefix("library:")
            .or_else(|| row.scope_key.strip_prefix("title:"));
        let valid_value = match &row.value {
            ScopedValue::PlaybackSpeed(value) => (0.25..=8.0).contains(value),
            ScopedValue::VideoZoom(value) => (0.5..=2.0).contains(value),
            ScopedValue::BoxFitMode(value) => (0..=2).contains(value),
            ScopedValue::ShaderPreset(value) => !value.trim().is_empty(),
            ScopedValue::AudioSyncOffset(value) | ScopedValue::SubtitleSyncOffset(value) => {
                (-60_000..=60_000).contains(value)
            }
        };

        if scope.is_none_or(|key| key.trim().is_empty()) || !valid_value {
            return Err(ImportError::PlayerPreference {
                property: row.value.property(),
            });
        }
    }

    for row in &data.local_play_history {
        require(&row.global_key, Section::LocalPlayHistory, "globalKey")?;
    }

    for row in &data.offline_progress_queue {
        if let Some(id) = &row.profile_id {
            profile(id, Section::OfflineProgressQueue)?;
        }

        require(&row.global_key, Section::OfflineProgressQueue, "globalKey")?;

        if row.action_type == OfflineAction::Progress && row.view_offset.is_none() {
            return Err(ImportError::Empty {
                section: Section::OfflineProgressQueue,
                field: "viewOffset",
            });
        }
    }

    for row in &data.tracker_write_queues {
        profile(&row.profile_id, Section::TrackerWriteQueues)?;

        for item in &row.items {
            require(
                &item.coalesce_key,
                Section::TrackerWriteQueues,
                "coalesceKey",
            )?;
            require(
                &item.watched_at_iso,
                Section::TrackerWriteQueues,
                "watchedAtIso",
            )?;
        }
    }

    for row in &data.sync_rules {
        if let Some(id) = &row.profile_id {
            profile(id, Section::SyncRules)?;
        }

        require(&row.global_key, Section::SyncRules, "globalKey")?;
    }

    for row in &data.sync_rule_downloads {
        profile(&row.profile_id, Section::SyncRuleDownloads)?;
        download(&row.download_global_key, Section::SyncRuleDownloads)?;

        if !rules.contains(&(row.sync_rule_id, Some(row.profile_id.as_str()))) {
            return Err(ImportError::SyncRule {
                id: row.sync_rule_id,
            });
        }
    }

    for row in &data.downloads {
        require(&row.global_key, Section::Downloads, "globalKey")?;

        if row.status > 6 {
            return Err(ImportError::DownloadStatus { status: row.status });
        }
        if row.progress > 100 {
            return Err(ImportError::DownloadProgress {
                progress: row.progress,
            });
        }
        if row
            .md5_tag
            .as_ref()
            .is_some_and(|tag| !tag.eq_ignore_ascii_case(&download_tag(&row.global_key)))
        {
            return Err(ImportError::DownloadTag {
                global_key: row.global_key.clone(),
            });
        }
    }

    for row in &data.download_owners {
        profile(&row.profile_id, Section::DownloadOwners)?;
        download(&row.global_key, Section::DownloadOwners)?;
    }

    if let Some(palette) = data
        .theme
        .as_ref()
        .and_then(|theme| theme.custom_palette.as_ref())
    {
        for (field, hex) in [
            ("bg", &palette.bg),
            ("surface", &palette.surface),
            ("outline", &palette.outline),
            ("text", &palette.text),
            ("textMuted", &palette.text_muted),
            ("accent", &palette.accent),
        ] {
            if hex.strip_prefix('#').is_none_or(|hex| {
                hex.len() != 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) {
                return Err(ImportError::Palette { field });
            }
        }
    }

    Ok(())
}
