mod convert;

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use akaru_export::{BridgeData, Bundle, ImportError, ImportReport, ProfileConfig, Section};
use akaru_secrets::{SecretError, SecretId};
use akaru_store::{InsertOutcome, Store, StoreError, WriteTransaction};
use akaru_types::{ProfileId, Timestamp};
use parking_lot::Mutex;
use tempfile::Builder;

use crate::{
    ProfileDetails, ProfileKind, ProfileSettings,
    profiles::{PROFILES, ProfileRecord, SETTINGS},
    records::{RecordWriter, Theme, ThemeMode},
    settings::{Rgb, ThemePreset, ThemeScheme},
};

pub const BUNDLE_FILE: &str = "satra2-bridge.json";

static FIRST_LAUNCH: Mutex<()> = Mutex::new(());

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("could not read the Satra 2 bridge bundle")]
    Read(#[source] io::Error),
    #[error("could not import the Satra 2 bridge bundle")]
    Import(#[from] ImportError),
    #[error("bridge storage operation failed")]
    Store(#[from] StoreError),
    #[error("existing core record conflicts with a row in {0:?}")]
    Conflict(Section),
    #[error("could not derive the reference for an imported PIN")]
    PinReference(#[source] SecretError),
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("could not create the Satra 2 bridge archive directory")]
    Directory(#[source] io::Error),
    #[error("could not create a file for the Satra 2 bridge archive")]
    Create(#[source] io::Error),
    #[error("could not write the Satra 2 bridge archive")]
    Write(#[source] io::Error),
    #[error("could not preserve the Satra 2 bridge archive")]
    Persist(#[source] io::Error),
    #[error("could not sync the Satra 2 bridge archive")]
    Sync(#[source] io::Error),
    #[error("could not recheck the Satra 2 bridge source before removing it")]
    VerifySource(#[source] io::Error),
    #[error("a newer Satra 2 bridge bundle appeared during import")]
    SourceChanged { archived: PathBuf },
    #[error("could not remove the imported Satra 2 bridge bundle")]
    Remove(#[source] io::Error),
}

#[derive(Debug)]
pub struct FirstLaunchImport {
    pub report: ImportReport,
    pub archive: Result<PathBuf, ArchiveError>,
}

pub fn first_launch(
    store: &Store,
    data_directory: &Path,
) -> Result<Option<FirstLaunchImport>, BridgeError> {
    let _launch = FIRST_LAUNCH.lock();
    let source = data_directory.join(BUNDLE_FILE);
    let bytes = match fs::read(&source) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(BridgeError::Read(error)),
    };

    let report = import_bundle(store, Bundle::from_json(&bytes)?)?;
    let archive = archive(data_directory, &source, &bytes);

    Ok(Some(FirstLaunchImport { report, archive }))
}

fn archive(data_directory: &Path, source: &Path, bytes: &[u8]) -> Result<PathBuf, ArchiveError> {
    let directory = data_directory.join("bridge-archive");

    fs::create_dir_all(&directory).map_err(ArchiveError::Directory)?;

    let mut archived = Builder::new()
        .prefix("satra2-bridge-")
        .suffix(".json")
        .tempfile_in(&directory)
        .map_err(ArchiveError::Create)?;

    archived.write_all(bytes).map_err(ArchiveError::Write)?;
    archived.as_file().sync_all().map_err(ArchiveError::Sync)?;

    let (file, path) = archived
        .keep()
        .map_err(|error| ArchiveError::Persist(error.error))?;

    drop(file);
    File::open(&directory)
        .and_then(|directory| directory.sync_all())
        .map_err(ArchiveError::Sync)?;

    if fs::read(source).map_err(ArchiveError::VerifySource)? != bytes {
        return Err(ArchiveError::SourceChanged { archived: path });
    }

    fs::remove_file(source).map_err(ArchiveError::Remove)?;

    Ok(path)
}

pub fn import_bundle(store: &Store, bundle: Bundle) -> Result<ImportReport, BridgeError> {
    let tx = store.write()?;
    let report = import_in(&tx, bundle)?;

    tx.commit()?;

    Ok(report)
}

pub fn import_in(tx: &WriteTransaction, bundle: Bundle) -> Result<ImportReport, BridgeError> {
    let report = akaru_export::import_in(tx, &bundle)?;

    promote(tx, bundle.data)?;

    Ok(report)
}

pub fn promote_staged(store: &Store) -> Result<(), BridgeError> {
    let tx = store.write()?;
    let data = akaru_export::read_imported_in(&tx)?;

    promote(&tx, data)?;
    tx.commit()?;

    Ok(())
}

pub(crate) fn check(outcome: InsertOutcome, section: Section) -> Result<(), BridgeError> {
    match outcome {
        InsertOutcome::Inserted | InsertOutcome::Unchanged => Ok(()),
        InsertOutcome::Conflict => Err(BridgeError::Conflict(section)),
    }
}

fn promote(tx: &WriteTransaction, data: BridgeData) -> Result<(), BridgeError> {
    let theme = data.theme.map(Theme::from);
    let profile_settings = profile_settings(&data.settings, theme.as_ref());

    let preference_owner = {
        let mut profiles = tx.open(&PROFILES)?;
        let mut settings = tx.open(&SETTINGS)?;

        for row in data.profiles {
            let profile = profile_record(row)?;
            let id = profile.id.as_str();

            check(profiles.insert_or_compare(id, &profile)?, Section::Profiles)?;
            check(
                settings.insert_or_compare(id, &profile_settings)?,
                Section::Settings,
            )?;
        }

        profiles
            .range(..)?
            .map(|row| {
                row.map(|(_, profile)| (profile.pin.is_some(), profile.created_at, profile.id))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .min()
            .map(|(_, _, id)| id)
    };

    let writer = RecordWriter::new(tx);

    writer.connections(data.connections.into_iter().map(Into::into))?;
    writer.profile_connections(data.profile_connections.into_iter().map(Into::into))?;
    writer.preferences(data.settings.into_iter().map(Into::into))?;
    writer.hidden_libraries(data.hidden_libraries.into_iter().map(Into::into))?;
    writer.import_player_preferences(
        data.scoped_player_preferences.into_iter().map(Into::into),
        preference_owner,
    )?;
    writer.play_history(data.local_play_history.into_iter().map(Into::into))?;
    writer.offline_progress(data.offline_progress_queue.into_iter().map(Into::into))?;
    writer.tracker_queues(data.tracker_write_queues.into_iter().map(Into::into))?;
    writer.sync_rules(data.sync_rules.into_iter().map(Into::into))?;
    writer.sync_rule_downloads(data.sync_rule_downloads.into_iter().map(Into::into))?;
    writer.downloads(data.downloads.into_iter().map(Into::into))?;
    writer.download_owners(data.download_owners.into_iter().map(Into::into))?;
    writer.themes(theme)?;

    Ok(())
}

fn profile_record(row: akaru_export::Profile) -> Result<ProfileRecord, BridgeError> {
    let (kind, pin, plex_home_user_uuid) = match row.config {
        ProfileConfig::Local { has_local_pin } => {
            let pin = has_local_pin
                .then(|| SecretId::new(format!("profile-pin/{}", row.id)))
                .transpose()
                .map_err(BridgeError::PinReference)?;

            (ProfileKind::Local, pin, None)
        }
        ProfileConfig::PlexHome {
            parent_connection_id,
            plex_home_user_uuid,
            restricted,
            admin,
            protected,
        } => (
            ProfileKind::PlexHome {
                parent_connection_id,
                restricted,
                admin,
                protected,
            },
            None,
            plex_home_user_uuid,
        ),
    };

    Ok(ProfileRecord {
        id: ProfileId::new(row.id),
        display_name: row.display_name,
        plex_home_user_uuid,
        created_at: Timestamp::from_unix_millis(row.created_at),
        pin,
        details: ProfileDetails {
            avatar_thumb_url: row.avatar_thumb_url,
            sort_order: row.sort_order,
            last_used_at: row.last_used_at.map(Timestamp::from_unix_millis),
            kind,
            avatar: None,
            set_up_at: None,
        },
    })
}

fn profile_settings(
    preferences: &[akaru_export::Setting],
    theme: Option<&Theme>,
) -> ProfileSettings {
    let mut settings = ProfileSettings::default();

    if let Some(hide) = preferences.iter().find_map(|row| match row.value {
        akaru_export::PreferenceValue::Bool(value)
            if row.profile_id.is_none() && row.key == "hide_spoilers" =>
        {
            Some(value)
        }
        _ => None,
    }) {
        settings.interface.content.hide_spoilers = hide;
    }

    if let Some(theme) = theme {
        let interface = &mut settings.interface.theme;

        interface.scheme = match theme.mode {
            ThemeMode::Light | ThemeMode::Paper => ThemeScheme::Light,
            ThemeMode::System => ThemeScheme::System,
            _ => ThemeScheme::Dark,
        };
        interface.preset = match theme.mode {
            ThemeMode::Oled => ThemePreset::Oled,
            ThemeMode::Ember => ThemePreset::Ember,
            ThemeMode::Glacier => ThemePreset::Glacier,
            ThemeMode::Forest => ThemePreset::Forest,
            ThemeMode::Plum => ThemePreset::Plum,
            ThemeMode::Paper => ThemePreset::Paper,
            ThemeMode::Custom => ThemePreset::Custom,
            _ => ThemePreset::Default,
        };

        if theme.mode == ThemeMode::Custom
            && let Some(palette) = &theme.custom_palette
        {
            let rgb = |argb: &str| {
                let [_, r, g, b] = u32::from_str_radix(argb.trim_start_matches('#'), 16)
                    .ok()?
                    .to_be_bytes();

                Some(Rgb(r, g, b))
            };

            if let Some(background) = rgb(&palette.bg) {
                interface.palette.background = background;
            }

            if let Some(accent) = rgb(&palette.accent) {
                interface.palette.accent = accent;
            }
        }
    }

    settings
}
